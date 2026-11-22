//! Pure-Rust Export Planning module: track selection & language priority, keyframe snapping,
//! output path/filename rendering, and merge-vs-split job expansion.
//!
//! Replaces the legacy CLI `ffmpeg_builder.rs` module after Phase 2 eliminated external
//! `ffmpeg.exe` / `ffprobe.exe` / `smartcut.exe` subprocesses.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::core::models::{ExportJobConfig, ExportMode, MediaInfo, TrackInfo};
use crate::core::timecode::{SnapDirection, snap_to_nearest_keyframe};

/// Ordered audio and subtitle tracks chosen for an export job.
#[derive(Debug, Clone)]
pub struct SelectedTracks<'a> {
    pub audio: Vec<&'a TrackInfo>,
    pub subtitles: Vec<&'a TrackInfo>,
}

/// One concrete output file to produce and the chronological `(start_sec, end_sec)` ranges inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedOutputJob {
    pub output_path: PathBuf,
    pub ranges: Vec<(f64, f64)>,
}

/// Replace filesystem-unsafe characters while preserving readability.
pub fn sanitize_filename(name: &str) -> String {
    let normalized = name.replace('｜', "-").replace('：', ":");
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        let is_bad = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || (ch as u32) <= 0x1F;
        if is_bad {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c| c == ' ' || c == '.');
    if trimmed.is_empty() {
        "vmax_cut_output".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Render `{filename}` and `{num}` / `{num:02d}` / `{num:03d}` placeholders in output templates.
pub fn format_output_filename(
    template: &str,
    filename: &str,
    num: usize,
) -> Result<String, String> {
    let mut rendered = template.replace("{filename}", filename);
    rendered = rendered.replace("{num:03d}", &format!("{num:03}"));
    rendered = rendered.replace("{num:02d}", &format!("{num:02}"));
    rendered = rendered.replace("{num}", &num.to_string());
    if rendered.contains('{') || rendered.contains('}') {
        return Err(format!(
            "Unsupported placeholder in output template: '{template}'"
        ));
    }
    Ok(sanitize_filename(&rendered))
}

/// Container file extension selected for each export mode.
pub fn output_extension_for_mode(video_mode: ExportMode, input_suffix: &str) -> String {
    match video_mode {
        ExportMode::Ffv1 => ".mkv".to_string(),
        ExportMode::ReEncode => ".mp4".to_string(),
        ExportMode::Copy | ExportMode::SmartCut => {
            if input_suffix.is_empty() {
                ".mp4".to_string()
            } else {
                input_suffix.to_string()
            }
        }
    }
}

/// Filter and sort selected audio and subtitle tracks honoring `selected_track_ids` (keyed by
/// globally unique `stream_index`) and `lang_priority`.
pub fn resolve_selected_tracks<'a>(
    tracks: &'a [TrackInfo],
    selected_track_ids: &[usize],
    lang_priority: &[String],
) -> SelectedTracks<'a> {
    let selected: HashSet<usize> = selected_track_ids.iter().copied().collect();
    let normalized_langs: Vec<String> = lang_priority
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let sort_key = |track: &&TrackInfo| -> (usize, usize) {
        let prio = normalized_langs
            .iter()
            .position(|l| l.eq_ignore_ascii_case(&track.language))
            .unwrap_or(normalized_langs.len());
        (prio, track.track_id)
    };

    let mut audio: Vec<&TrackInfo> = tracks
        .iter()
        .filter(|t| t.codec_type == "audio" && selected.contains(&t.stream_index))
        .collect();
    audio.sort_by_key(sort_key);

    let mut subtitles: Vec<&TrackInfo> = tracks
        .iter()
        .filter(|t| t.codec_type == "subtitle" && selected.contains(&t.stream_index))
        .collect();
    subtitles.sort_by_key(sort_key);

    SelectedTracks { audio, subtitles }
}

/// Plan the output directory and concrete file jobs for an `ExportJobConfig`.
/// Handles keyframe snapping (for `ExportMode::Copy`), filename templating, and merge-vs-split layout.
pub fn plan_export_jobs(cfg: &ExportJobConfig) -> Result<(PathBuf, Vec<PlannedOutputJob>), String> {
    if cfg.segments.is_empty() {
        return Err("No clips to export.".to_string());
    }

    let input_stem = cfg
        .media
        .path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let input_ext = cfg
        .media
        .path
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let out_ext = output_extension_for_mode(cfg.video_mode, &input_ext);

    let out_dir = cfg
        .output_dir
        .clone()
        .or_else(|| {
            cfg.output_file
                .as_ref()
                .and_then(|p| p.parent().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| {
            cfg.media
                .path
                .parent()
                .unwrap_or(Path::new("."))
                .to_path_buf()
        });

    let resolved_segments: Vec<(f64, f64)> = cfg
        .segments
        .iter()
        .map(|&(s, e)| {
            let start = if cfg.snap_to_keyframes && cfg.video_mode == ExportMode::Copy {
                snap_to_nearest_keyframe(s, &cfg.media.keyframes, None, SnapDirection::Before)
            } else {
                s
            };
            (start, e.max(start + 0.01))
        })
        .collect();

    let jobs = if cfg.merge {
        let final_out = if let Some(explicit) = &cfg.output_file {
            explicit.clone()
        } else {
            let stem = format_output_filename(&cfg.output_template, input_stem, 1)?;
            out_dir.join(format!("{stem}{out_ext}"))
        };
        vec![PlannedOutputJob {
            output_path: final_out,
            ranges: resolved_segments,
        }]
    } else {
        let mut list = Vec::with_capacity(resolved_segments.len());
        for (idx, &(s, e)) in resolved_segments.iter().enumerate() {
            let stem = format_output_filename(&cfg.output_template, input_stem, idx + 1)?;
            list.push(PlannedOutputJob {
                output_path: out_dir.join(format!("{stem}{out_ext}")),
                ranges: vec![(s, e)],
            });
        }
        list
    };

    Ok((out_dir, jobs))
}

/// Parse comma-separated language priority string (e.g. `"eng, jpn, hin"`) into normalized tags.
pub fn parse_lang_priority(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Estimate output byte size proportionally from source file size and exported duration.
pub fn estimate_output_bytes(
    input_path: &Path,
    media_duration: f64,
    export_duration: f64,
) -> Option<u64> {
    if media_duration <= 0.0 || export_duration <= 0.0 {
        return None;
    }
    let src_bytes = std::fs::metadata(input_path).ok()?.len();
    let ratio = (export_duration / media_duration).clamp(0.0, 1.0);
    Some((src_bytes as f64 * ratio).round() as u64)
}

/// Inputs collected from the Export Media modal (or CLI) to build a validated `ExportJobConfig`.
pub struct ExportConfigInput<'a> {
    pub media: std::sync::Arc<MediaInfo>,
    pub ranges: Vec<(f64, f64)>,
    pub video_mode: ExportMode,
    pub video_encoder: crate::core::models::VideoEncoder,
    pub crf: u8,
    pub merge: bool,
    pub autocrop: bool,
    pub snap_to_keyframes: bool,
    pub output_template: &'a str,
    pub output_dir: &'a str,
    pub lang_order_csv: &'a str,
    pub selected_track_ids: Vec<usize>,
}

/// Validate export inputs and assemble a ready-to-run `ExportJobConfig`.
pub fn build_export_job_config(input: ExportConfigInput<'_>) -> Result<ExportJobConfig, String> {
    if input.ranges.is_empty() {
        return Err("No clips to export.".to_string());
    }
    let output_dir = if input.output_dir.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(input.output_dir.trim()))
    };
    Ok(ExportJobConfig {
        media: input.media,
        segments: input.ranges,
        video_mode: input.video_mode,
        video_encoder: input.video_encoder,
        crf: input.crf,
        merge: input.merge,
        autocrop: input.autocrop,
        output_template: input.output_template.to_string(),
        output_file: None,
        output_dir,
        selected_track_ids: input.selected_track_ids,
        lang_priority: parse_lang_priority(input.lang_order_csv),
        snap_to_keyframes: input.snap_to_keyframes,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::core::models::VideoEncoder;

    fn sample_media() -> Arc<MediaInfo> {
        Arc::new(MediaInfo {
            path: PathBuf::from("/videos/director's cut.mkv"),
            duration: 120.0,
            avg_fps: 24.0,
            r_fps: 24.0,
            is_vfr: false,
            width: 3840,
            height: 2160,
            video_codec: "hevc".into(),
            video_profile: "Main 10".into(),
            tracks: vec![
                TrackInfo {
                    stream_index: 0,
                    track_id: 1,
                    codec_type: "video".into(),
                    codec_name: "hevc".into(),
                    language: "und".into(),
                    title: "".into(),
                    profile: "".into(),
                    default: true,
                },
                TrackInfo {
                    stream_index: 1,
                    track_id: 1,
                    codec_type: "audio".into(),
                    codec_name: "aac".into(),
                    language: "jpn".into(),
                    title: "".into(),
                    profile: "".into(),
                    default: false,
                },
                TrackInfo {
                    stream_index: 2,
                    track_id: 2,
                    codec_type: "audio".into(),
                    codec_name: "aac".into(),
                    language: "eng".into(),
                    title: "".into(),
                    profile: "".into(),
                    default: false,
                },
                TrackInfo {
                    stream_index: 3,
                    track_id: 1,
                    codec_type: "subtitle".into(),
                    codec_name: "ass".into(),
                    language: "eng".into(),
                    title: "".into(),
                    profile: "".into(),
                    default: false,
                },
            ],
            keyframes: vec![0.0, 2.0, 4.0, 10.0, 20.0],
        })
    }

    #[test]
    fn test_sanitize_and_template_rendering() {
        assert_eq!(
            sanitize_filename(r#"clip: "test" | 1/2?"#),
            "clip_ _test_ _ 1_2_"
        );
        assert_eq!(output_extension_for_mode(ExportMode::Ffv1, ".mp4"), ".mkv");
        assert_eq!(
            output_extension_for_mode(ExportMode::ReEncode, ".mkv"),
            ".mp4"
        );
        assert_eq!(output_extension_for_mode(ExportMode::Copy, ".mov"), ".mov");
        assert_eq!(
            output_extension_for_mode(ExportMode::SmartCut, ".mkv"),
            ".mkv"
        );
        assert_eq!(
            format_output_filename("{filename}_{num:03d}", "a:b", 3).unwrap(),
            "a_b_003"
        );
        assert!(format_output_filename("{filename}_{bad}", "clip", 1).is_err());
    }

    #[test]
    fn test_resolve_selected_tracks_uses_stream_index_and_lang_priority() {
        let media = sample_media();
        let sel = resolve_selected_tracks(&media.tracks, &[1, 2], &["eng".into(), "jpn".into()]);
        assert_eq!(sel.audio.len(), 2);
        assert_eq!(sel.audio[0].stream_index, 2); // eng first
        assert_eq!(sel.audio[1].stream_index, 1); // jpn second
        assert!(sel.subtitles.is_empty()); // stream_index 3 was not selected even though track_id == 1
    }

    #[test]
    fn test_plan_export_jobs_merge_vs_split_and_keyframe_snap() {
        let media = sample_media();
        let cfg = ExportJobConfig {
            media: Arc::clone(&media),
            segments: vec![(3.2, 8.0), (11.5, 18.0)],
            video_mode: ExportMode::Copy,
            video_encoder: VideoEncoder::Libx264,
            crf: 18,
            merge: true,
            autocrop: false,
            output_template: "{filename}_cut".into(),
            output_file: None,
            output_dir: Some(PathBuf::from("/out")),
            selected_track_ids: vec![2],
            lang_priority: vec!["eng".into()],
            snap_to_keyframes: true,
        };
        let (dir, jobs) = plan_export_jobs(&cfg).unwrap();
        assert_eq!(dir, PathBuf::from("/out"));
        assert_eq!(jobs.len(), 1);
        assert_eq!(
            jobs[0].output_path,
            PathBuf::from("/out/director's cut_cut.mkv")
        );
        // Copy + snap_to_keyframes snaps 3.2 -> 2.0 and 11.5 -> 10.0
        assert_eq!(jobs[0].ranges, vec![(2.0, 8.0), (10.0, 18.0)]);

        // Split mode with SmartCut does NOT snap start times to keyframes
        let mut split_cfg = cfg;
        split_cfg.merge = false;
        split_cfg.video_mode = ExportMode::SmartCut;
        split_cfg.output_template = "{filename}_{num:02d}".into();
        let (_, split_jobs) = plan_export_jobs(&split_cfg).unwrap();
        assert_eq!(split_jobs.len(), 2);
        assert_eq!(
            split_jobs[0].output_path,
            PathBuf::from("/out/director's cut_01.mkv")
        );
        assert_eq!(
            split_jobs[1].output_path,
            PathBuf::from("/out/director's cut_02.mkv")
        );
        assert_eq!(split_jobs[0].ranges, vec![(3.2, 8.0)]);
    }

    #[test]
    fn test_parse_lang_priority_and_build_export_job_config() {
        assert_eq!(
            parse_lang_priority(" ENG, jpn , , Hin "),
            vec!["eng".to_string(), "jpn".to_string(), "hin".to_string()]
        );

        let media = sample_media();
        let empty_err = build_export_job_config(ExportConfigInput {
            media: std::sync::Arc::clone(&media),
            ranges: Vec::new(),
            video_mode: ExportMode::Copy,
            video_encoder: crate::core::models::VideoEncoder::Libx264,
            crf: 18,
            merge: true,
            autocrop: false,
            snap_to_keyframes: true,
            output_template: "{filename}_cut",
            output_dir: "",
            lang_order_csv: "eng,jpn",
            selected_track_ids: vec![1],
        });
        assert!(empty_err.is_err());

        let cfg = build_export_job_config(ExportConfigInput {
            media,
            ranges: vec![(1.0, 5.0)],
            video_mode: ExportMode::SmartCut,
            video_encoder: crate::core::models::VideoEncoder::Libx264,
            crf: 18,
            merge: true,
            autocrop: false,
            snap_to_keyframes: false,
            output_template: "{filename}_cut",
            output_dir: "out",
            lang_order_csv: "jpn, eng",
            selected_track_ids: vec![1, 2],
        })
        .unwrap();
        assert_eq!(cfg.lang_priority, vec!["jpn", "eng"]);
        assert_eq!(cfg.output_dir, Some(PathBuf::from("out")));
    }
}
