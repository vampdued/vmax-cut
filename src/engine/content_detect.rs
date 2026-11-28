//! Single-pass FFmpeg content detection worker (T3.2):
//! silence, black-frame, and scene-cut boundary detection routed through `cli_tools.rs`.
//!
//! Strictly opt-in (invoked from the `Tools` menu) so Zero-Full-Scan on open (ADR-0004)
//! remains untouched. All subprocess execution goes through `crate::engine::cli_tools`.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command, tail_error};

/// Minimum duration (seconds) for an auto-detected candidate segment.
const MIN_DETECTED_SEGMENT_SEC: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionKind {
    Silence,
    BlackFrames,
    SceneCuts,
}

impl DetectionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Silence => "Silence",
            Self::BlackFrames => "Black frames",
            Self::SceneCuts => "Scene cuts",
        }
    }

    fn segment_prefix(self) -> &'static str {
        match self {
            Self::Silence => "Segment",
            Self::BlackFrames => "Scene",
            Self::SceneCuts => "Shot",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectedSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    pub label: String,
}

/// Run a single-pass, cancellable FFmpeg null-sink filtergraph to detect candidate segments.
pub fn detect_content_cancellable(
    path: &Path,
    kind: DetectionKind,
    duration_sec: f64,
    cancel: &AtomicBool,
) -> Result<Vec<DetectedSegment>, String> {
    if duration_sec <= MIN_DETECTED_SEGMENT_SEC {
        return Ok(Vec::new());
    }

    let ffmpeg = resolve_ffmpeg();
    let input = path.to_string_lossy().into_owned();
    let mut args = vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-i".to_string(),
        input,
    ];

    match kind {
        DetectionKind::Silence => {
            args.extend([
                "-vn".to_string(),
                "-af".to_string(),
                "silencedetect=noise=-35dB:d=0.6".to_string(),
                "-f".to_string(),
                "null".to_string(),
                "-".to_string(),
            ]);
        }
        DetectionKind::BlackFrames => {
            args.extend([
                "-an".to_string(),
                "-vf".to_string(),
                "blackdetect=d=0.4:pix_th=0.10".to_string(),
                "-f".to_string(),
                "null".to_string(),
                "-".to_string(),
            ]);
        }
        DetectionKind::SceneCuts => {
            args.extend([
                "-an".to_string(),
                "-vf".to_string(),
                "select='gt(scene,0.35)',showinfo".to_string(),
                "-f".to_string(),
                "null".to_string(),
                "-".to_string(),
            ]);
        }
    }

    let out = run_cancellable_command(&ffmpeg, &args, cancel, "Detection canceled.")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(format!(
            "{} detection failed: {}",
            kind.label(),
            tail_error(&stderr)
        ));
    }

    let segments = match kind {
        DetectionKind::Silence => parse_silencedetect_stderr(&stderr, duration_sec),
        DetectionKind::BlackFrames => parse_blackdetect_stderr(&stderr, duration_sec),
        DetectionKind::SceneCuts => parse_scene_cuts_stderr(&stderr, duration_sec),
    };

    Ok(segments)
}

/// Convert `[exclude_start, exclude_end]` gap intervals (silence or black frames) into
/// candidate content segments spanning `[0.0 .. duration_sec]`.
fn gaps_to_content_segments(
    mut gaps: Vec<(f64, f64)>,
    duration_sec: f64,
    prefix: &str,
) -> Vec<DetectedSegment> {
    if gaps.is_empty() || duration_sec <= MIN_DETECTED_SEGMENT_SEC {
        return Vec::new();
    }
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(gaps.len());
    for (s, e) in gaps {
        let s = s.clamp(0.0, duration_sec);
        let e = e.clamp(s, duration_sec);
        if let Some(last) = merged.last_mut() {
            if s <= last.1 + 0.05 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    let mut out = Vec::new();
    let mut cursor = 0.0f64;
    for (gs, ge) in merged {
        if gs - cursor >= MIN_DETECTED_SEGMENT_SEC {
            let idx = out.len() + 1;
            out.push(DetectedSegment {
                start_sec: cursor,
                end_sec: gs,
                label: format!("{prefix} {idx}"),
            });
        }
        cursor = cursor.max(ge);
    }
    if duration_sec - cursor >= MIN_DETECTED_SEGMENT_SEC {
        let idx = out.len() + 1;
        out.push(DetectedSegment {
            start_sec: cursor,
            end_sec: duration_sec,
            label: format!("{prefix} {idx}"),
        });
    }
    out
}

fn parse_float_after(line: &str, needle: &str) -> Option<f64> {
    let idx = line.find(needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+')
        .collect();
    token.parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn parse_silencedetect_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut gaps = Vec::new();
    let mut open_start: Option<f64> = None;

    for line in stderr.lines() {
        if let Some(s) = parse_float_after(line, "silence_start:") {
            open_start = Some(s.max(0.0));
        } else if let Some(e) = parse_float_after(line, "silence_end:") {
            let start = open_start.take().unwrap_or(0.0);
            if e > start {
                gaps.push((start, e));
            }
        }
    }
    if let Some(s) = open_start {
        if duration_sec > s {
            gaps.push((s, duration_sec));
        }
    }

    gaps_to_content_segments(gaps, duration_sec, DetectionKind::Silence.segment_prefix())
}

pub fn parse_blackdetect_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut gaps = Vec::new();
    for line in stderr.lines() {
        if let (Some(s), Some(e)) = (
            parse_float_after(line, "black_start:"),
            parse_float_after(line, "black_end:"),
        ) {
            if e > s {
                gaps.push((s.max(0.0), e));
            }
        }
    }

    gaps_to_content_segments(
        gaps,
        duration_sec,
        DetectionKind::BlackFrames.segment_prefix(),
    )
}

pub fn parse_scene_cuts_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut cuts: Vec<f64> = Vec::new();
    for line in stderr.lines() {
        if !line.contains("showinfo") {
            continue;
        }
        if let Some(t) = parse_float_after(line, "pts_time:") {
            if t > MIN_DETECTED_SEGMENT_SEC && t < duration_sec - MIN_DETECTED_SEGMENT_SEC {
                cuts.push(t);
            }
        }
    }
    if cuts.is_empty() {
        return Vec::new();
    }
    cuts.sort_by(|a, b| a.total_cmp(b));
    cuts.dedup_by(|a, b| (*a - *b).abs() < MIN_DETECTED_SEGMENT_SEC);

    let mut out = Vec::new();
    let mut cursor = 0.0f64;
    let prefix = DetectionKind::SceneCuts.segment_prefix();
    for cut in cuts {
        if cut - cursor >= MIN_DETECTED_SEGMENT_SEC {
            let idx = out.len() + 1;
            out.push(DetectedSegment {
                start_sec: cursor,
                end_sec: cut,
                label: format!("{prefix} {idx}"),
            });
            cursor = cut;
        }
    }
    if duration_sec - cursor >= MIN_DETECTED_SEGMENT_SEC {
        let idx = out.len() + 1;
        out.push(DetectedSegment {
            start_sec: cursor,
            end_sec: duration_sec,
            label: format!("{prefix} {idx}"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_silencedetect_stderr() {
        let log = "\
[silencedetect @ 0x1] silence_start: 10.0
[silencedetect @ 0x1] silence_end: 12.5 | silence_duration: 2.5
[silencedetect @ 0x1] silence_start: 28.0
";
        let segs = parse_silencedetect_stderr(log, 30.0);
        assert_eq!(segs.len(), 2);
        assert!((segs[0].start_sec - 0.0).abs() < 1e-6);
        assert!((segs[0].end_sec - 10.0).abs() < 1e-6);
        assert!((segs[1].start_sec - 12.5).abs() < 1e-6);
        assert!((segs[1].end_sec - 28.0).abs() < 1e-6);
    }

    #[test]
    fn test_parse_blackdetect_stderr() {
        let log = "[blackdetect @ 0x2] black_start:1.5 black_end:2.5 black_duration:1.0\n";
        let segs = parse_blackdetect_stderr(log, 4.0);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].label, "Scene 1");
        assert!((segs[0].end_sec - 1.5).abs() < 1e-6);
        assert_eq!(segs[1].label, "Scene 2");
        assert!((segs[1].start_sec - 2.5).abs() < 1e-6);
    }

    #[test]
    fn test_parse_scene_cuts_stderr() {
        let log = "\
[Parsed_showinfo_1 @ 0x3] n:0 pts:48000 pts_time:2.000 pos:1234
[Parsed_showinfo_1 @ 0x3] n:1 pts:120000 pts_time:5.000 pos:5678
";
        let segs = parse_scene_cuts_stderr(log, 8.0);
        assert_eq!(segs.len(), 3);
        assert!((segs[0].end_sec - 2.0).abs() < 1e-6);
        assert!((segs[1].start_sec - 2.0).abs() < 1e-6);
        assert!((segs[1].end_sec - 5.0).abs() < 1e-6);
        assert!((segs[2].start_sec - 5.0).abs() < 1e-6);
        assert!((segs[2].end_sec - 8.0).abs() < 1e-6);
    }
}
