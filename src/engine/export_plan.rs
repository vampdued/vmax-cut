//! Pure-Rust Export Planning module: track selection & language priority, keyframe snapping,
//! output path/filename rendering with trim timestamps, container & conflict resolution, and
//! merge-vs-separate job expansion.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportJobConfig, ExportMode, MediaInfo,
    TrackInfo, VideoEncoder,
};
use crate::core::timecode::{SnapDirection, snap_to_nearest_keyframe};

pub const DEFAULT_SEPARATE_TEMPLATE: &str = "{filename} - {segment_name} [{start}-{end}]";
pub const DEFAULT_MERGED_TEMPLATE: &str = "{filename}_merged";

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

/// Format seconds as Windows-safe `HH.MM.SS` for filenames.
pub fn format_filename_timecode(seconds: f64) -> String {
    let total = (seconds.max(0.0) + 1e-6).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}.{m:02}.{s:02}")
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

/// Render legacy `{filename}` / `{num}` placeholders in output templates.
pub fn format_output_filename(
    template: &str,
    filename: &str,
    num: usize,
) -> Result<String, String> {
    format_segment_output_filename(template, filename, num, "", 0.0, 0.0)
}

/// Render `{filename}`, `{segment_name}`, `{index}`/`{num}`, `{start}`, and `{end}` tokens.
/// Unnamed segments automatically fall back to `Segment {num:02}`.
pub fn format_segment_output_filename(
    template: &str,
    filename: &str,
    num: usize,
    segment_name: &str,
    start_sec: f64,
    end_sec: f64,
) -> Result<String, String> {
    let seg_label = if segment_name.trim().is_empty() {
        format!("Segment {num:02}")
    } else {
        segment_name.trim().to_string()
    };
    // Validate template placeholders before substituting user-controlled names
    // so literal `{` / `}` in filenames or segment labels never fail export.
    let mut stripped = template.to_string();
    for token in [
        "{filename}",
        "{segment_name}",
        "{index:03d}",
        "{index:02d}",
        "{index}",
        "{num:03d}",
        "{num:02d}",
        "{num}",
        "{start}",
        "{end}",
    ] {
        stripped = stripped.replace(token, "");
    }
    if stripped.contains('{') || stripped.contains('}') {
        return Err(format!(
            "Unsupported placeholder in output template: '{template}'"
        ));
    }

    let mut rendered = template.replace("{filename}", filename);
    rendered = rendered.replace("{segment_name}", &seg_label);
    rendered = rendered.replace("{index:03d}", &format!("{num:03}"));
    rendered = rendered.replace("{index:02d}", &format!("{num:02}"));
    rendered = rendered.replace("{index}", &format!("{num:02}"));
    rendered = rendered.replace("{num:03d}", &format!("{num:03}"));
    rendered = rendered.replace("{num:02d}", &format!("{num:02}"));
    rendered = rendered.replace("{num}", &num.to_string());
    rendered = rendered.replace("{start}", &format_filename_timecode(start_sec));
    rendered = rendered.replace("{end}", &format_filename_timecode(end_sec));
    Ok(sanitize_filename(&rendered))
}

/// Container file extension selected for each export mode (legacy helper).
pub fn output_extension_for_mode(video_mode: ExportMode, input_suffix: &str) -> String {
    match video_mode {
        ExportMode::Ffv1 => ".mkv".to_string(),
        ExportMode::ReEncode => ".mp4".to_string(),
        ExportMode::Copy | ExportMode::SmartCut => {
            if input_suffix.is_empty() {
                ".mkv".to_string()
            } else {
                input_suffix.to_string()
            }
        }
    }
}

/// Container file extension honoring Audio-Only extraction, ProRes `.mov`, FFV1 `.mkv`,
/// Resolve the final output extension from raw export parameters (shared by live UI preview
/// and `output_extension_for_config` so preview and actual export paths never drift).
pub fn output_extension_for_parts(
    video_mode: ExportMode,
    container_format: ContainerFormat,
    video_encoder: VideoEncoder,
    audio_only: bool,
    first_audio_codec: Option<&str>,
    input_suffix: &str,
) -> String {
    if audio_only {
        return match video_mode {
            ExportMode::ReEncode => ".m4a",
            ExportMode::Ffv1 => ".flac",
            ExportMode::Copy | ExportMode::SmartCut => {
                let codec = first_audio_codec
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                match codec.as_str() {
                    "aac" | "alac" => ".m4a",
                    "opus" => ".opus",
                    "flac" => ".flac",
                    "mp3" => ".mp3",
                    _ => ".mka",
                }
            }
        }
        .to_string();
    }
    if video_mode == ExportMode::Ffv1 {
        return ".mkv".to_string();
    }
    if video_mode == ExportMode::ReEncode && video_encoder == VideoEncoder::ProRes422Hq {
        return ".mov".to_string();
    }
    if let Some(ext) = container_format.extension() {
        return ext.to_string();
    }
    output_extension_for_mode(video_mode, input_suffix)
}

/// and user-selected `ContainerFormat`.
pub fn output_extension_for_config(
    cfg: &ExportJobConfig,
    selected_audio: &[&TrackInfo],
    input_suffix: &str,
) -> String {
    output_extension_for_parts(
        cfg.video_mode,
        cfg.container_format,
        cfg.video_encoder,
        cfg.audio_only,
        selected_audio.first().map(|t| t.codec_name.as_str()),
        input_suffix,
    )
}

/// Append common FFmpeg remux/container flags (`avoid_negative_ts`, `movflags +faststart`,
/// metadata & chapter preservation) from raw flag parameters (shared by live command preview
/// and `push_common_remux_flags`).
#[allow(clippy::too_many_arguments)]
pub fn push_remux_flags_parts(
    args: &mut Vec<String>,
    avoid_negative_ts: AvoidNegativeTs,
    preserve_metadata: bool,
    preserve_chapters: bool,
    mov_faststart: bool,
    is_mp4: bool,
    include_avoid_negative_ts: bool,
    chapter_metadata_input_idx: Option<usize>,
) {
    if include_avoid_negative_ts && avoid_negative_ts != AvoidNegativeTs::Disabled {
        args.push("-avoid_negative_ts".to_string());
        args.push(avoid_negative_ts.ffmpeg_arg().to_string());
    }
    if !preserve_metadata {
        args.push("-map_metadata".to_string());
        args.push("-1".to_string());
    }
    if let Some(meta_idx) = chapter_metadata_input_idx {
        args.push("-map_chapters".to_string());
        args.push(meta_idx.to_string());
    } else if !preserve_chapters {
        args.push("-map_chapters".to_string());
        args.push("-1".to_string());
    }
    if is_mp4 && mov_faststart {
        args.push("-movflags".to_string());
        args.push("+faststart".to_string());
    }
}

/// Append common FFmpeg remux/container flags (`avoid_negative_ts`, `movflags +faststart`,
/// metadata & chapter preservation) honoring all `ExportJobConfig` options.
pub fn push_common_remux_flags(
    args: &mut Vec<String>,
    cfg: &ExportJobConfig,
    is_mp4: bool,
    include_avoid_negative_ts: bool,
    chapter_metadata_input_idx: Option<usize>,
) {
    push_remux_flags_parts(
        args,
        cfg.avoid_negative_ts,
        cfg.preserve_metadata,
        cfg.preserve_chapters,
        cfg.mov_faststart,
        is_mp4,
        include_avoid_negative_ts,
        chapter_metadata_input_idx,
    );
}

/// Return true if `path` uses an MP4/QuickTime container that supports `-movflags +faststart`.
pub fn is_mp4_like_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("mp4")
            || e.eq_ignore_ascii_case("mov")
            || e.eq_ignore_ascii_case("m4a")
    })
}

/// RAII temporary `FFMETADATA1` chapter manifest file that cleans itself up on drop.
pub struct TempChapterFile {
    path: PathBuf,
}

impl TempChapterFile {
    pub fn create(ranges: &[(f64, f64)], names: &[String]) -> Result<Self, String> {
        let meta = build_ffmetadata_chapters(ranges, names);
        let path = crate::config::export_temp_dir()
            .join(format!("vmax_ch_{}.ffmeta", Uuid::new_v4().simple()));
        fs::write(&path, meta).map_err(|e| format!("Couldn't prepare merged chapter list: {e}"))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempChapterFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Generate an FFmpeg `FFMETADATA1` chapter manifest for merged multi-segment exports.
pub fn build_ffmetadata_chapters(ranges: &[(f64, f64)], names: &[String]) -> String {
    let mut out = String::from(";FFMETADATA1\n");
    let mut cursor_ms: u64 = 0;
    for (i, &(s, e)) in ranges.iter().enumerate() {
        let dur_ms = ((e - s).max(0.01) * 1000.0).round() as u64;
        let end_ms = cursor_ms.saturating_add(dur_ms.max(1));
        let raw_title = names
            .get(i)
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Segment {:02}", i + 1));
        let title = raw_title
            .replace('\\', "\\\\")
            .replace('=', "\\=")
            .replace(';', "\\;")
            .replace('#', "\\#")
            .replace('\n', " ");
        out.push_str(&format!(
            "\n[CHAPTER]\nTIMEBASE=1/1000\nSTART={cursor_ms}\nEND={end_ms}\ntitle={title}\n"
        ));
        cursor_ms = end_ms;
    }
    out
}

/// Resolve output path conflicts: `AutoRename` appends `_1`, `_2`, ... when a file exists.
pub fn resolve_non_conflicting_path(path: PathBuf, policy: ConflictPolicy) -> PathBuf {
    let mut empty = HashSet::new();
    resolve_non_conflicting_path_with_reserved(path, policy, &mut empty)
}

/// Resolve both on-disk conflicts (according to `policy`) and intra-batch collisions against
/// `reserved` paths already claimed by earlier jobs in the same export batch.
fn resolve_non_conflicting_path_with_reserved(
    path: PathBuf,
    policy: ConflictPolicy,
    reserved: &mut HashSet<String>,
) -> PathBuf {
    let key_for = |p: &Path| p.to_string_lossy().to_ascii_lowercase();
    let blocked = |p: &Path, reserved: &HashSet<String>| {
        reserved.contains(&key_for(p)) || (policy != ConflictPolicy::Overwrite && p.exists())
    };
    if !blocked(&path, reserved) {
        reserved.insert(key_for(&path));
        return path;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for n in 1..10_000 {
        let candidate = parent.join(format!("{stem}_{n}{ext}"));
        if !blocked(&candidate, reserved) {
            reserved.insert(key_for(&candidate));
            return candidate;
        }
    }
    reserved.insert(key_for(&path));
    path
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

/// Prevent duplicate frames in Merged Lossless Copy exports when snapping segment `i+1`'s
/// start backwards to a preceding keyframe pushes it before segment `i`'s end.
fn normalize_merged_copy_ranges(ranges: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(ranges.len());
    for (s, e) in ranges {
        if let Some(prev) = out.last_mut()
            && s < prev.1
        {
            if s > prev.0 + 0.01 {
                prev.1 = s;
                out.push((s, e.max(s + 0.01)));
            } else {
                prev.1 = prev.1.max(e);
            }
        } else {
            out.push((s, e));
        }
    }
    out
}

/// Plan the output directory and concrete file jobs for an `ExportJobConfig`.
pub fn plan_export_jobs(cfg: &ExportJobConfig) -> Result<(PathBuf, Vec<PlannedOutputJob>), String> {
    if cfg.segments.is_empty() {
        return Err("No segments to export.".to_string());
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

    let selected = resolve_selected_tracks(
        &cfg.media.tracks,
        &cfg.selected_track_ids,
        &cfg.lang_priority,
    );
    let out_ext = output_extension_for_config(cfg, &selected.audio, &input_ext);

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

    let mut resolved_segments: Vec<(f64, f64)> = cfg
        .segments
        .iter()
        .map(|&(s, e)| {
            let start =
                if cfg.snap_to_keyframes && cfg.video_mode == ExportMode::Copy && !cfg.audio_only {
                    snap_to_nearest_keyframe(s, &cfg.media.keyframes, None, SnapDirection::Before)
                } else {
                    s
                };
            (start, e.max(start + 0.01))
        })
        .collect();

    if cfg.merge
        && cfg.video_mode == ExportMode::Copy
        && cfg.snap_to_keyframes
        && resolved_segments.len() > 1
    {
        resolved_segments = normalize_merged_copy_ranges(resolved_segments);
    }

    let jobs = if cfg.merge {
        let final_out = if let Some(explicit) = &cfg.output_file {
            explicit.clone()
        } else {
            let first_s = resolved_segments.first().map(|&(s, _)| s).unwrap_or(0.0);
            let last_e = resolved_segments.last().map(|&(_, e)| e).unwrap_or(0.0);
            let tmpl = if cfg.output_template.trim().is_empty() {
                DEFAULT_MERGED_TEMPLATE
            } else {
                &cfg.output_template
            };
            let stem =
                format_segment_output_filename(tmpl, input_stem, 1, "merged", first_s, last_e)?;
            resolve_non_conflicting_path(
                out_dir.join(format!("{stem}{out_ext}")),
                cfg.conflict_policy,
            )
        };
        vec![PlannedOutputJob {
            output_path: final_out,
            ranges: resolved_segments,
        }]
    } else {
        let mut list = Vec::with_capacity(resolved_segments.len());
        let mut reserved_paths: HashSet<String> = HashSet::with_capacity(resolved_segments.len());
        let tmpl = if cfg.output_template.trim().is_empty() {
            DEFAULT_SEPARATE_TEMPLATE
        } else {
            &cfg.output_template
        };
        for (idx, &(s, e)) in resolved_segments.iter().enumerate() {
            let seg_name = cfg.segment_names.get(idx).map(String::as_str).unwrap_or("");
            let stem = format_segment_output_filename(tmpl, input_stem, idx + 1, seg_name, s, e)?;
            let out_path = resolve_non_conflicting_path_with_reserved(
                out_dir.join(format!("{stem}{out_ext}")),
                cfg.conflict_policy,
                &mut reserved_paths,
            );
            list.push(PlannedOutputJob {
                output_path: out_path,
                ranges: vec![(s, e)],
            });
        }
        list
    };

    Ok((out_dir, jobs))
}

/// Parse comma-separated language priority string (e.g. `"tam, hin, eng"`) into normalized tags.
pub fn parse_lang_priority(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Estimate output byte size proportionally from known source byte length and exported duration.
pub fn estimate_bytes_proportional(
    source_bytes: Option<u64>,
    media_duration: f64,
    export_duration: f64,
) -> Option<u64> {
    let src_bytes = source_bytes?;
    if media_duration <= 0.0 || export_duration <= 0.0 {
        return None;
    }
    let ratio = (export_duration / media_duration).clamp(0.0, 1.0);
    Some((src_bytes as f64 * ratio).round() as u64)
}

/// Format an estimated byte count as human-readable `~X.XX GB` or `~X MB`.
pub fn format_estimated_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("~{:.2} GB", b / 1e9)
    } else {
        format!("~{} MB", (b / 1e6).round() as u64)
    }
}

/// Estimate output byte size proportionally from source file size and exported duration.
pub fn estimate_output_bytes(
    input_path: &Path,
    media_duration: f64,
    export_duration: f64,
) -> Option<u64> {
    let src_bytes = std::fs::metadata(input_path).ok()?.len();
    estimate_bytes_proportional(Some(src_bytes), media_duration, export_duration)
}

/// Live preview of concrete output filenames, durations, and estimated sizes shared by UI & export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportPreview {
    pub extension: String,
    pub files: Vec<(String, f64, Option<u64>)>,
}

/// Build an exact live export preview using the same Language Priority, extension, and filename
/// template rules as `plan_export_jobs` so UI previews never drift from actual exports.
#[allow(clippy::too_many_arguments)]
pub fn build_export_preview(
    media: &MediaInfo,
    ranges_with_names: &[(f64, f64, String)],
    video_mode: ExportMode,
    container_format: ContainerFormat,
    video_encoder: VideoEncoder,
    audio_only: bool,
    merge: bool,
    output_template: &str,
    selected_track_ids: &[usize],
    lang_order_csv: &str,
    total_duration_sec: f64,
    estimated_bytes: Option<u64>,
    max_separate_items: usize,
) -> ExportPreview {
    let stem = media
        .path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let in_ext = media
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_else(|| ".mkv".to_string());
    let lang_prio = parse_lang_priority(lang_order_csv);
    let selected = resolve_selected_tracks(&media.tracks, selected_track_ids, &lang_prio);
    let extension = output_extension_for_parts(
        video_mode,
        container_format,
        video_encoder,
        audio_only,
        selected.audio.first().map(|t| t.codec_name.as_str()),
        &in_ext,
    );

    let mut files = Vec::new();
    if merge && !ranges_with_names.is_empty() {
        let s0 = ranges_with_names[0].0;
        let e_last = ranges_with_names[ranges_with_names.len() - 1].1;
        let tmpl = if output_template.trim().is_empty() {
            DEFAULT_MERGED_TEMPLATE
        } else {
            output_template
        };
        let name = format_segment_output_filename(tmpl, stem, 1, "merged", s0, e_last)
            .map(|n| format!("{n}{extension}"))
            .unwrap_or_else(|err| err);
        files.push((name, total_duration_sec, estimated_bytes));
    } else {
        let tmpl = if output_template.trim().is_empty() {
            DEFAULT_SEPARATE_TEMPLATE
        } else {
            output_template
        };
        for (i, (s, e, seg_name)) in ranges_with_names
            .iter()
            .take(max_separate_items)
            .enumerate()
        {
            let seg_dur = (*e - *s).max(0.0);
            let name = format_segment_output_filename(tmpl, stem, i + 1, seg_name, *s, *e)
                .map(|n| format!("{n}{extension}"))
                .unwrap_or_else(|err| err);
            let est = estimated_bytes.and_then(|tot| {
                if total_duration_sec > 0.0 {
                    Some(((tot as f64) * (seg_dur / total_duration_sec)).round() as u64)
                } else {
                    None
                }
            });
            files.push((name, seg_dur, est));
        }
    }
    ExportPreview { extension, files }
}

/// Parameters for generating a representative FFmpeg command preview in the Export dialog.
pub struct FfmpegPreviewInput<'a> {
    pub media: &'a MediaInfo,
    pub ranges: &'a [(f64, f64)],
    pub sample_out_name: &'a str,
    pub video_mode: ExportMode,
    pub video_encoder: VideoEncoder,
    pub crf: u8,
    pub merge: bool,
    pub autocrop: bool,
    pub audio_only: bool,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
}

/// Build a representative FFmpeg command preview directly from `export_plan` rules so remux,
/// faststart, and codec flags stay in sync with execution.
pub fn build_ffmpeg_preview_command(input: FfmpegPreviewInput<'_>) -> String {
    let in_name = input
        .media
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("input.mkv");
    let is_mp4 = is_mp4_like_path(Path::new(input.sample_out_name));
    let mut parts = if input.merge && input.ranges.len() > 1 {
        vec![
            format!(
                "# Cut {} segments from \"{in_name}\" &&",
                input.ranges.len()
            ),
            "ffmpeg".to_string(),
            "-f".to_string(),
            "concat".to_string(),
            "-safe".to_string(),
            "0".to_string(),
            "-i".to_string(),
            "concat_list.txt".to_string(),
        ]
    } else {
        let (s, e) = input
            .ranges
            .first()
            .copied()
            .unwrap_or((0.0, input.media.duration.min(10.0)));
        let dur = (e - s).max(0.01);
        vec![
            "ffmpeg".to_string(),
            "-ss".to_string(),
            format!("{s:.2}"),
            "-i".to_string(),
            format!("\"{in_name}\""),
            "-t".to_string(),
            format!("{dur:.2}"),
        ]
    };
    if input.audio_only {
        parts.push("-vn".to_string());
    } else {
        match input.video_mode {
            ExportMode::Copy => parts.extend(["-c".to_string(), "copy".to_string()]),
            ExportMode::SmartCut => parts.push("[smartcut boundary + -c copy]".to_string()),
            ExportMode::ReEncode => {
                parts.extend([
                    "-c:v".to_string(),
                    input.video_encoder.ffmpeg_name().to_string(),
                ]);
                if input.video_encoder != VideoEncoder::ProRes422Hq {
                    parts.extend(["-crf".to_string(), input.crf.to_string()]);
                }
                if input.autocrop {
                    parts.extend(["-vf".to_string(), "crop=...".to_string()]);
                }
            }
            ExportMode::Ffv1 => {
                parts.extend([
                    "-c:v".to_string(),
                    "ffv1".to_string(),
                    "-c:a".to_string(),
                    "flac".to_string(),
                ]);
            }
        }
    }
    push_remux_flags_parts(
        &mut parts,
        input.avoid_negative_ts,
        input.preserve_metadata,
        input.preserve_chapters,
        input.mov_faststart && !input.audio_only,
        is_mp4,
        true,
        None,
    );
    parts.push(format!("\"{}\"", input.sample_out_name));
    parts.join(" ")
}

/// Inputs collected from the Export Media modal (or CLI) to build a validated `ExportJobConfig`.
pub struct ExportConfigInput<'a> {
    pub media: Arc<MediaInfo>,
    pub ranges: Vec<(f64, f64)>,
    pub segment_names: Vec<String>,
    pub video_mode: ExportMode,
    pub video_encoder: VideoEncoder,
    pub crf: u8,
    pub merge: bool,
    pub autocrop: bool,
    pub snap_to_keyframes: bool,
    pub output_template: &'a str,
    pub output_dir: &'a str,
    pub lang_order_csv: &'a str,
    pub selected_track_ids: Vec<usize>,
    pub container_format: ContainerFormat,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
    pub segments_to_chapters: bool,
    pub conflict_policy: ConflictPolicy,
    pub audio_only: bool,
}

/// Validate export inputs and assemble a ready-to-run `ExportJobConfig`.
pub fn build_export_job_config(input: ExportConfigInput<'_>) -> Result<ExportJobConfig, String> {
    if input.ranges.is_empty() {
        return Err("No segments to export.".to_string());
    }
    let output_dir = if input.output_dir.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(input.output_dir.trim()))
    };
    Ok(ExportJobConfig {
        media: input.media,
        segments: input.ranges,
        segment_names: input.segment_names,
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
        container_format: input.container_format,
        avoid_negative_ts: input.avoid_negative_ts,
        mov_faststart: input.mov_faststart,
        preserve_metadata: input.preserve_metadata,
        preserve_chapters: input.preserve_chapters,
        segments_to_chapters: input.segments_to_chapters,
        conflict_policy: input.conflict_policy,
        audio_only: input.audio_only,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_media() -> Arc<MediaInfo> {
        Arc::new(MediaInfo {
            path: PathBuf::from("/videos/director's cut.mkv"),
            duration: 120.0,
            avg_fps: 24.0,
            r_fps: 24.0,
            is_vfr: false,
            width: 1920,
            height: 1080,
            video_codec: "hevc".into(),
            video_profile: "Main 10".into(),
            tracks: vec![
                TrackInfo {
                    stream_index: 0,
                    track_id: 0,
                    codec_type: "video".into(),
                    codec_name: "hevc".into(),
                    language: "und".into(),
                    title: "".into(),
                    profile: "Main 10".into(),
                    default: true,
                },
                TrackInfo {
                    stream_index: 1,
                    track_id: 0,
                    codec_type: "audio".into(),
                    codec_name: "aac".into(),
                    language: "eng".into(),
                    title: "English".into(),
                    profile: "".into(),
                    default: true,
                },
                TrackInfo {
                    stream_index: 2,
                    track_id: 1,
                    codec_type: "audio".into(),
                    codec_name: "flac".into(),
                    language: "jpn".into(),
                    title: "Japanese".into(),
                    profile: "".into(),
                    default: false,
                },
                TrackInfo {
                    stream_index: 3,
                    track_id: 0,
                    codec_type: "subtitle".into(),
                    codec_name: "ass".into(),
                    language: "eng".into(),
                    title: "English".into(),
                    profile: "".into(),
                    default: true,
                },
            ],
            chapters: Vec::new(),
            keyframes: vec![0.0, 2.0, 4.0, 10.0, 20.0],
            file_size_bytes: None,
            avg_fps_num: 24,
            avg_fps_den: 1,
            start_time_sec: 0.0,
            video_has_b_frames: false,
        })
    }

    #[test]
    fn test_sanitize_and_format_segment_template_with_timestamps() {
        assert_eq!(sanitize_filename("a:b/c*d?"), "a_b_c_d_");
        let named = format_segment_output_filename(
            DEFAULT_SEPARATE_TEMPLATE,
            "Vikram_4K",
            1,
            "Pathala Pathala",
            862.4,
            1099.1,
        )
        .unwrap();
        assert_eq!(named, "Vikram_4K - Pathala Pathala [00.14.22-00.18.19]");

        let unnamed = format_segment_output_filename(
            DEFAULT_SEPARATE_TEMPLATE,
            "Vikram_4K",
            2,
            "",
            10.0,
            75.0,
        )
        .unwrap();
        assert_eq!(unnamed, "Vikram_4K - Segment 02 [00.00.10-00.01.15]");
        assert!(format_output_filename("{filename}_{bad}", "clip", 1).is_err());
    }

    #[test]
    fn test_normalize_merged_copy_ranges_prevents_keyframe_overlap() {
        let clamped = normalize_merged_copy_ranges(vec![(0.0, 30.5), (28.0, 60.0)]);
        assert_eq!(clamped, vec![(0.0, 28.0), (28.0, 60.0)]);

        let coalesced = normalize_merged_copy_ranges(vec![(10.0, 12.0), (10.0, 18.0)]);
        assert_eq!(coalesced, vec![(10.0, 18.0)]);
    }

    #[test]
    fn test_resolve_selected_tracks_honors_language_priority() {
        let media = sample_media();
        let selected = resolve_selected_tracks(
            &media.tracks,
            &[1, 2, 3],
            &["jpn".to_string(), "eng".to_string()],
        );
        assert_eq!(selected.audio.len(), 2);
        assert_eq!(selected.audio[0].stream_index, 2);
        assert_eq!(selected.audio[1].stream_index, 1);
        assert_eq!(selected.subtitles.len(), 1);
        assert_eq!(selected.subtitles[0].stream_index, 3);
    }

    #[test]
    fn test_plan_export_jobs_separate_and_keyframe_snapping() {
        let media = sample_media();
        let cfg = ExportJobConfig {
            media: Arc::clone(&media),
            segments: vec![(3.2, 8.0), (11.5, 18.0)],
            segment_names: vec!["Song 1".into(), "".into()],
            video_mode: ExportMode::Copy,
            video_encoder: VideoEncoder::Libx264,
            crf: 18,
            merge: true,
            autocrop: false,
            output_template: DEFAULT_MERGED_TEMPLATE.to_string(),
            output_file: None,
            output_dir: Some(PathBuf::from("/out")),
            selected_track_ids: vec![1],
            lang_priority: vec!["eng".into()],
            snap_to_keyframes: true,
            container_format: ContainerFormat::KeepSource,
            avoid_negative_ts: AvoidNegativeTs::MakeZero,
            mov_faststart: true,
            preserve_metadata: true,
            preserve_chapters: true,
            segments_to_chapters: false,
            conflict_policy: ConflictPolicy::Overwrite,
            audio_only: false,
        };
        let (dir, jobs) = plan_export_jobs(&cfg).unwrap();
        assert_eq!(dir, PathBuf::from("/out"));
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].ranges, vec![(2.0, 8.0), (10.0, 18.0)]);

        let mut sep = cfg;
        sep.merge = false;
        sep.video_mode = ExportMode::SmartCut;
        sep.output_template = DEFAULT_SEPARATE_TEMPLATE.to_string();
        let (_, sep_jobs) = plan_export_jobs(&sep).unwrap();
        assert_eq!(sep_jobs.len(), 2);
        assert_eq!(sep_jobs[0].ranges, vec![(3.2, 8.0)]);
        assert!(
            sep_jobs[0]
                .output_path
                .to_string_lossy()
                .contains("Song 1 [00.00.03-00.00.08].mkv")
        );
        assert!(
            sep_jobs[1]
                .output_path
                .to_string_lossy()
                .contains("Segment 02 [00.00.11-00.00.18].mkv")
        );
    }

    #[test]
    fn test_container_prores_and_audio_only_extensions() {
        let media = sample_media();
        let mut cfg = build_export_job_config(ExportConfigInput {
            media: Arc::clone(&media),
            ranges: vec![(1.0, 5.0)],
            segment_names: vec!["Song".into()],
            video_mode: ExportMode::ReEncode,
            video_encoder: VideoEncoder::ProRes422Hq,
            crf: 18,
            merge: false,
            autocrop: false,
            snap_to_keyframes: false,
            output_template: DEFAULT_SEPARATE_TEMPLATE,
            output_dir: "out",
            lang_order_csv: "jpn, eng",
            selected_track_ids: vec![1, 2],
            container_format: ContainerFormat::KeepSource,
            avoid_negative_ts: AvoidNegativeTs::MakeZero,
            mov_faststart: true,
            preserve_metadata: true,
            preserve_chapters: true,
            segments_to_chapters: false,
            conflict_policy: ConflictPolicy::Overwrite,
            audio_only: false,
        })
        .unwrap();
        let sel =
            resolve_selected_tracks(&media.tracks, &cfg.selected_track_ids, &cfg.lang_priority);
        assert_eq!(
            output_extension_for_config(&cfg, &sel.audio, ".mkv"),
            ".mov"
        );

        cfg.audio_only = true;
        assert_eq!(
            output_extension_for_config(&cfg, &sel.audio, ".mkv"),
            ".m4a"
        );

        cfg.video_mode = ExportMode::Ffv1;
        assert_eq!(
            output_extension_for_config(&cfg, &sel.audio, ".mkv"),
            ".flac"
        );

        cfg.video_mode = ExportMode::Copy;
        assert_eq!(
            output_extension_for_config(&cfg, &sel.audio, ".mkv"),
            ".flac"
        );
    }

    #[test]
    fn test_resolve_non_conflicting_path_auto_renames() {
        let tmp = std::env::temp_dir().join(format!("vmax_conflict_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let p = tmp.join("song.mkv");
        std::fs::write(&p, b"x").unwrap();

        assert_eq!(
            resolve_non_conflicting_path(p.clone(), ConflictPolicy::Overwrite),
            p
        );
        assert_eq!(
            resolve_non_conflicting_path(p.clone(), ConflictPolicy::AutoRename),
            tmp.join("song_1.mkv")
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_build_ffmetadata_chapters_escapes_and_accumulates_ms() {
        let meta = build_ffmetadata_chapters(
            &[(10.0, 22.5), (40.0, 45.0)],
            &["Intro = #1".to_string(), "".to_string()],
        );
        assert!(meta.starts_with(";FFMETADATA1\n"));
        assert!(meta.contains("START=0\nEND=12500\ntitle=Intro \\= \\#1"));
        assert!(meta.contains("START=12500\nEND=17500\ntitle=Segment 02"));
    }

    #[test]
    fn test_push_common_remux_flags_honors_all_toggles() {
        let media = sample_media();
        let cfg = ExportJobConfig {
            media,
            segments: vec![(0.0, 5.0)],
            segment_names: vec!["S1".into()],
            video_mode: ExportMode::Copy,
            video_encoder: VideoEncoder::Libx264,
            crf: 18,
            merge: false,
            autocrop: false,
            output_template: DEFAULT_SEPARATE_TEMPLATE.into(),
            output_file: None,
            output_dir: None,
            selected_track_ids: vec![1],
            lang_priority: vec![],
            snap_to_keyframes: true,
            container_format: ContainerFormat::Mp4,
            avoid_negative_ts: AvoidNegativeTs::Auto,
            mov_faststart: false,
            preserve_metadata: false,
            preserve_chapters: false,
            segments_to_chapters: false,
            conflict_policy: ConflictPolicy::AutoRename,
            audio_only: false,
        };
        let mut args = Vec::new();
        push_common_remux_flags(&mut args, &cfg, true, true, None);
        assert!(args.windows(2).any(|w| w == ["-avoid_negative_ts", "auto"]));
        assert!(args.windows(2).any(|w| w == ["-map_metadata", "-1"]));
        assert!(args.windows(2).any(|w| w == ["-map_chapters", "-1"]));
        assert!(!args.iter().any(|a| a == "+faststart"));
    }
}
