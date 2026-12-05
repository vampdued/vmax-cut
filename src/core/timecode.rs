//! Exact PTS timecode formatting, parsing, keyframe snapping, and VFR-safe helpers.

#[allow(dead_code)]
use crate::core::models::ExportMode;

/// Step down playback speed on the J/K/L shuttle ladder.
pub fn shuttle_slower_speed(current: f64) -> f64 {
    match current {
        s if s > 2.5 => 2.0,
        s if s > 1.75 => 1.5,
        s if s > 1.25 => 1.0,
        s if s > 0.75 => 0.5,
        _ => 0.25,
    }
}

/// Step up playback speed on the J/K/L shuttle ladder.
pub fn shuttle_faster_speed(current: f64) -> f64 {
    match current {
        s if s < 0.75 => 1.0,
        s if s < 1.25 => 1.5,
        s if s < 1.75 => 2.0,
        s if s < 2.5 => 3.0,
        _ => 4.0,
    }
}

/// Tolerance (seconds) for considering the playhead aligned on a keyframe.
pub const KEYFRAME_HIT_TOLERANCE_SEC: f64 = 0.025;

/// Deep, pure-Rust Keyframe Index & Snap Policy shared across timeline, marking, and export.
#[derive(Debug, Default, Clone)]
pub struct KeyframeIndex {
    cached: Vec<f64>,
}

impl KeyframeIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn replace(&mut self, keyframes: Vec<f64>) {
        self.cached = keyframes;
    }

    pub fn clear(&mut self) {
        self.cached.clear();
    }

    /// Return cached local-window keyframes if present, otherwise fall back to `fallback`.
    pub fn effective<'a>(&'a self, fallback: &'a [f64]) -> &'a [f64] {
        if !self.cached.is_empty() {
            &self.cached
        } else {
            fallback
        }
    }

    /// Merge full-file `base` keyframes with on-demand `local` keyframes, preferring `local`
    /// timestamps whenever both represent the same keyframe (within 5 ms).
    pub fn replace_merged(&mut self, base: &[f64], local: &[f64]) {
        self.cached = merge_keyframe_lists(base, local);
    }

    /// Keyframe Snap applies strictly when enabled in Settings and Export Tier is Lossless Copy.
    pub fn is_snap_active(snap_enabled: bool, mode: ExportMode) -> bool {
        snap_enabled && mode == ExportMode::Copy
    }

    /// Return true when `time_sec` sits within `KEYFRAME_HIT_TOLERANCE_SEC` of a known keyframe.
    pub fn is_on_keyframe(&self, time_sec: f64, fallback: &[f64]) -> bool {
        self.effective(fallback)
            .iter()
            .any(|&kf| (kf - time_sec).abs() <= KEYFRAME_HIT_TOLERANCE_SEC)
    }

    /// Snap a cut start timestamp to the nearest preceding keyframe when Lossless Copy snap is active.
    pub fn snap_cut_start(
        &self,
        time_sec: f64,
        duration: f64,
        snap_enabled: bool,
        mode: ExportMode,
        fallback: &[f64],
    ) -> f64 {
        let t = clamp_time(time_sec, duration);
        let kfs = self.effective(fallback);
        if Self::is_snap_active(snap_enabled, mode) && !kfs.is_empty() {
            snap_to_nearest_keyframe(t, kfs, None, SnapDirection::Before)
        } else {
            t
        }
    }
}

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

/// Exact rational rate (`num / den` Hz) avoiding NTSC `24000/1001` & `30000/1001` float drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    pub num: i64,
    pub den: i64,
}

impl Rational {
    pub const fn new(num: i64, den: i64) -> Self {
        Self { num, den }
    }

    pub fn is_valid(self) -> bool {
        self.num > 0 && self.den > 0
    }

    pub fn as_f64(self) -> f64 {
        if self.is_valid() {
            self.num as f64 / self.den as f64
        } else {
            0.0
        }
    }

    pub fn frame_to_seconds(self, frame: u64) -> f64 {
        if !self.is_valid() {
            return 0.0;
        }
        (frame as f64 * self.den as f64) / self.num as f64
    }
}

/// Convert PTS seconds to frame index using interval floor `[N/fps, (N+1)/fps)` with
/// millisecond-quantization tolerance `(0.1 / fps).min(0.001)` so MKV `1 ms` rounding
/// never drops a frame boundary back to `N-1`.
pub fn seconds_to_frame(seconds: f64, fps: f64) -> u64 {
    if fps <= 0.0 || !seconds.is_finite() {
        return 0;
    }
    let tol = (0.1 / fps).min(0.001);
    ((seconds.max(0.0) + tol) * fps).floor() as u64
}

/// Convert a frame index to PTS seconds.
pub fn frame_to_seconds(frame: u64, fps: f64) -> f64 {
    if fps <= 0.0 {
        return 0.0;
    }
    frame as f64 / fps
}

/// Quantize an arbitrary timestamp `seconds` to the nearest discrete frame boundary at `fps`
/// (clamped to `[0.0, duration]`).
pub fn quantize_to_frame(seconds: f64, duration: f64, fps: f64) -> f64 {
    let clamped = clamp_time(seconds, duration);
    if fps <= 0.0 || !fps.is_finite() {
        return clamped;
    }
    let idx = (clamped * fps).round().max(0.0) as u64;
    clamp_time(frame_to_seconds(idx, fps), duration)
}

/// Quantize `seconds` to an exact decoded local PTS if within 1.5 frames of `local_pts`
/// (VFR-safe), otherwise fall back to rational/CFR frame quantization.
pub fn quantize_to_pts(seconds: f64, duration: f64, fps: f64, local_pts: &[f64]) -> f64 {
    let clamped = clamp_time(seconds, duration);
    if !local_pts.is_empty() {
        let max_snap = if fps > 0.0 { 1.5 / fps } else { 0.08 };
        let pos = local_pts.partition_point(|&t| t < clamped);
        let mut best: Option<f64> = None;
        let mut best_dist = max_snap;
        for idx in [pos.saturating_sub(1), pos] {
            if let Some(&cand) = local_pts.get(idx) {
                let d = (cand - clamped).abs();
                if d <= best_dist {
                    best_dist = d;
                    best = Some(cand);
                }
            }
        }
        if let Some(hit) = best {
            return clamp_time(hit, duration);
        }
    }
    quantize_to_frame(clamped, duration, fps)
}

/// Minimum frame-aligned segment duration (>= 1 frame when `fps > 0.0`, else 10 ms).
pub fn min_frame_duration(fps: f64) -> f64 {
    if fps > 0.0 && fps.is_finite() {
        (1.0 / fps).max(0.01)
    } else {
        0.01
    }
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
            if pos < keyframes.len()
                && (keyframes[pos] - seconds).abs() <= KEYFRAME_HIT_TOLERANCE_SEC
            {
                candidates.push(keyframes[pos]);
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

/// Merge full-file container keyframes (`base`) with `ffprobe` local keyframes (`local`),
/// preferring `local` timestamps when a `base` entry sits within 5 ms of a `local` entry.
pub fn merge_keyframe_lists(base: &[f64], local: &[f64]) -> Vec<f64> {
    if local.is_empty() {
        return base.to_vec();
    }
    if base.is_empty() {
        return local.to_vec();
    }
    let mut local_sorted: Vec<f64> = local.iter().copied().filter(|t| t.is_finite()).collect();
    local_sorted.sort_by(|a, b| a.total_cmp(b));
    let mut out = local_sorted.clone();
    for &b in base {
        if !b.is_finite() {
            continue;
        }
        let pos = local_sorted.partition_point(|&l| l < b);
        let near_prev = pos > 0 && (b - local_sorted[pos - 1]).abs() <= 0.005;
        let near_next = pos < local_sorted.len() && (local_sorted[pos] - b).abs() <= 0.005;
        if !near_prev && !near_next {
            out.push(b);
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_shuttle_speed_ladders() {
        assert!((shuttle_slower_speed(3.0) - 2.0).abs() < 1e-6);
        assert!((shuttle_slower_speed(1.0) - 0.5).abs() < 1e-6);
        assert!((shuttle_slower_speed(0.25) - 0.25).abs() < 1e-6);
        assert!((shuttle_faster_speed(1.0) - 1.5).abs() < 1e-6);
        assert!((shuttle_faster_speed(2.0) - 3.0).abs() < 1e-6);
        assert!((shuttle_faster_speed(4.0) - 4.0).abs() < 1e-6);
    }

    #[test]
    fn test_keyframe_index_snap_policy_and_hit_detection() {
        let mut idx = KeyframeIndex::new();
        idx.replace(vec![0.0, 2.5, 5.0, 7.5]);
        assert!(idx.is_on_keyframe(2.51, &[]));
        assert!(!idx.is_on_keyframe(3.0, &[]));
        assert!((idx.snap_cut_start(4.2, 30.0, true, ExportMode::Copy, &[]) - 2.5).abs() < 1e-6);
        // SmartCut / ReEncode never snaps cut starts
        assert!(
            (idx.snap_cut_start(4.2, 30.0, true, ExportMode::SmartCut, &[]) - 4.2).abs() < 1e-6
        );
    }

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
        // MKV 1 ms container quantization at 24 fps: 3599/24 = 149.958333... stored as 149.958
        assert_eq!(seconds_to_frame(149.958, 24.0), 3599);
        assert_eq!(seconds_to_frame(9.958, 24.0), 239);
        // High-fps boundary safety (120 fps frame duration = 8.33 ms, tol <= 0.833 ms)
        assert_eq!(seconds_to_frame(frame_to_seconds(50, 120.0), 120.0), 50);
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
        // Within KEYFRAME_HIT_TOLERANCE_SEC (25 ms) before a keyframe stays on that keyframe
        assert_eq!(
            snap_to_nearest_keyframe(3.99, &kfs, None, SnapDirection::Before),
            4.0
        );
        assert_eq!(
            snap_to_nearest_keyframe(3.999990, &kfs, None, SnapDirection::Before),
            4.0
        );
        // Close keyframes pick the closer candidate
        assert_eq!(
            snap_to_nearest_keyframe(2.002, &[0.0, 2.0, 2.01, 4.0], None, SnapDirection::Before),
            2.0
        );
    }

    #[test]
    fn test_merge_keyframe_lists_prefers_local_and_keeps_full_range() {
        let base = [0.0, 2.0, 4.004, 10.0];
        let local = [2.001, 4.0045];
        let merged = merge_keyframe_lists(&base, &local);
        assert_eq!(merged, vec![0.0, 2.001, 4.0045, 10.0]);
    }

    #[test]
    fn test_clamp_time() {
        assert_eq!(clamp_time(-5.0, 100.0), 0.0);
        assert_eq!(clamp_time(120.0, 100.0), 100.0);
    }
}
