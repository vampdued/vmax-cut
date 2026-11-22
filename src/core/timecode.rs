//! Exact PTS timecode formatting, parsing, keyframe snapping, and VFR-safe helpers.

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapDirection {
    Nearest,
    Before,
    After,
}

/// Clamp a timestamp cleanly within `[0.0, duration]`.
pub fn clamp_time(seconds: f64, duration: f64) -> f64 {
    if duration <= 0.0 || !seconds.is_finite() {
        return 0.0;
    }
    seconds.clamp(0.0, duration)
}

/// Format PTS seconds into `HH:MM:SS.mmm` (or `HH:MM:SS`) without negative-zero glitches.
pub fn format_timecode(seconds: f64, include_ms: bool) -> String {
    let sec = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_ms = (sec * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_sec = total_ms / 1000;
    let s = total_sec % 60;
    let total_min = total_sec / 60;
    let m = total_min % 60;
    let h = total_min / 60;
    if include_ms {
        format!("{h:02}:{m:02}:{s:02}.{ms:03}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// Parse `HH:MM:SS.mmm`, `MM:SS.mmm`, or raw float seconds into PTS seconds.
pub fn parse_timecode(text: &str) -> Result<f64, String> {
    let stripped = text.trim();
    if stripped.is_empty() {
        return Err("Empty timecode.".to_string());
    }
    if let Ok(val) = stripped.parse::<f64>() {
        if !val.is_finite() || val < 0.0 {
            return Err("Timecode cannot be negative or non-finite.".to_string());
        }
        return Ok(val);
    }

    let parts: Vec<&str> = stripped.split(':').collect();
    let (hours, minutes, secs) = match parts.as_slice() {
        [m_str, s_str] => {
            let m: u64 = m_str
                .parse()
                .map_err(|_| format!("Invalid minutes in '{text}'"))?;
            let s: f64 = s_str
                .parse()
                .map_err(|_| format!("Invalid seconds in '{text}'"))?;
            (0u64, m, s)
        }
        [h_str, m_str, s_str] => {
            let h: u64 = h_str
                .parse()
                .map_err(|_| format!("Invalid hours in '{text}'"))?;
            let m: u64 = m_str
                .parse()
                .map_err(|_| format!("Invalid minutes in '{text}'"))?;
            let s: f64 = s_str
                .parse()
                .map_err(|_| format!("Invalid seconds in '{text}'"))?;
            (h, m, s)
        }
        _ => return Err(format!("Invalid timecode format: '{text}'")),
    };

    if minutes >= 60 || !secs.is_finite() || secs < 0.0 || secs >= 60.0 {
        return Err(format!("Timecode components out of range: '{text}'"));
    }
    Ok(hours as f64 * 3600.0 + minutes as f64 * 60.0 + secs)
}

/// Convert PTS seconds to nearest display frame index using `round()` (never floor truncation).
pub fn seconds_to_frame(seconds: f64, fps: f64) -> u64 {
    if fps <= 0.0 || !seconds.is_finite() {
        return 0;
    }
    (seconds.max(0.0) * fps).round() as u64
}

/// Convert a frame index to PTS seconds.
#[allow(dead_code)]
pub fn frame_to_seconds(frame: u64, fps: f64) -> f64 {
    if fps <= 0.0 {
        return 0.0;
    }
    frame as f64 / fps
}

/// Snap a PTS timestamp to an I-frame keyframe (`keyframes` must be sorted ascending).
pub fn snap_to_nearest_keyframe(
    seconds: f64,
    keyframes: &[f64],
    max_distance_sec: Option<f64>,
    direction: SnapDirection,
) -> f64 {
    if keyframes.is_empty() {
        return seconds;
    }

    let pos = keyframes.partition_point(|&kf| kf < seconds);
    let mut candidates = Vec::with_capacity(2);

    match direction {
        SnapDirection::Before => {
            if pos < keyframes.len() && (keyframes[pos] - seconds).abs() < 1e-6 {
                return keyframes[pos];
            }
            if pos > 0 {
                candidates.push(keyframes[pos - 1]);
            }
        }
        SnapDirection::After => {
            if pos < keyframes.len() {
                candidates.push(keyframes[pos]);
            }
        }
        SnapDirection::Nearest => {
            if pos < keyframes.len() {
                candidates.push(keyframes[pos]);
            }
            if pos > 0 {
                candidates.push(keyframes[pos - 1]);
            }
        }
    }

    let Some(&best) = candidates
        .iter()
        .min_by(|a, b| (*a - seconds).abs().total_cmp(&(*b - seconds).abs()))
    else {
        return seconds;
    };

    if let Some(max_dist) = max_distance_sec
        && (best - seconds).abs() > max_dist
    {
        return seconds;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_and_parse_roundtrip() {
        assert_eq!(format_timecode(0.0, true), "00:00:00.000");
        assert_eq!(format_timecode(3661.257, true), "01:01:01.257");
        assert_eq!(format_timecode(3661.257, false), "01:01:01");
        assert!((parse_timecode("01:01:01.257").unwrap() - 3661.257).abs() < 1e-6);
        assert!((parse_timecode("02:30.5").unwrap() - 150.5).abs() < 1e-6);
        assert!((parse_timecode("42.125").unwrap() - 42.125).abs() < 1e-6);
    }

    #[test]
    fn test_ntsc_rounding_avoids_floor_drift() {
        let ntsc_fps = 24000.0 / 1001.0;
        let t = frame_to_seconds(100, ntsc_fps);
        assert_eq!(seconds_to_frame(t, ntsc_fps), 100);
    }

    #[test]
    fn test_keyframe_snapping_directions() {
        let kfs = [0.0, 2.0, 4.0, 6.0, 8.0];
        assert_eq!(
            snap_to_nearest_keyframe(3.7, &kfs, None, SnapDirection::Nearest),
            4.0
        );
        assert_eq!(
            snap_to_nearest_keyframe(3.7, &kfs, None, SnapDirection::Before),
            2.0
        );
        assert_eq!(
            snap_to_nearest_keyframe(3.7, &kfs, None, SnapDirection::After),
            4.0
        );
        assert_eq!(
            snap_to_nearest_keyframe(3.7, &kfs, Some(0.1), SnapDirection::Nearest),
            3.7
        );
    }

    #[test]
    fn test_clamp_time() {
        assert_eq!(clamp_time(-5.0, 100.0), 0.0);
        assert_eq!(clamp_time(120.0, 100.0), 100.0);
    }
}
