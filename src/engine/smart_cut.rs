//! Smart Cut Export Tier adapter powered by the external `smart-media-cutter` (or `smartcut`) CLI.
//!
//! Shared job planning, folder creation, Track Selection resolution, cancellation, progress
//! scaling, and partial-file cleanup live in `crate::engine::export_runner`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use uuid::Uuid;

use crate::core::models::{AvoidNegativeTs, ExportJobConfig, TrackInfo};
use crate::engine::cli_tools::{
    resolve_smartcut, run_cancellable_command, run_ffmpeg_with_progress, tail_error,
};
use crate::engine::export_plan::{TempChapterFile, is_mp4_like_path, push_common_remux_flags};

/// Validate codec compatibility and resolve the `smart-media-cutter` / `smartcut` binary once.
pub fn validate_smart_cut(cfg: &ExportJobConfig) -> Result<PathBuf, String> {
    if !cfg.media.smart_cut_supported() {
        return Err(
            "Smart Cut does not support VP9 Profile 2/3. Switch to Lossless Copy or Re-encode."
                .to_string(),
        );
    }
    resolve_smartcut().ok_or_else(|| {
        "Smart Cut tool not found. Place smart-media-cutter in the app's bin/ folder or system PATH, or switch to Lossless Copy or Re-encode.".to_string()
    })
}

/// Execute a single planned output job through the Smart Cut adapter, with an optional
/// lossless `ffmpeg -c copy -map` post-pass when track filtering, metadata/chapter changes,
/// or merged segment chapters are requested.
#[allow(clippy::too_many_arguments)]
pub fn run_smart_cut_job(
    binary: &PathBuf,
    cfg: &ExportJobConfig,
    output_path: &Path,
    ranges: &[(f64, f64)],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let is_mp4 = is_mp4_like_path(output_path);
    let total_dur: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.01)).sum();
    let write_merged_chapters = cfg.merge && cfg.segments_to_chapters && ranges.len() > 1;
    let needs_track_remux = cfg.audio_only
        || !cfg.preserve_metadata
        || !cfg.preserve_chapters
        || write_merged_chapters
        || (is_mp4 && cfg.mov_faststart)
        || cfg.avoid_negative_ts != AvoidNegativeTs::Disabled
        || track_selection_differs_from_source(&cfg.media.tracks, selected_audio, selected_subs);

    on_progress(0.05, "Smart Cut: processing...".to_string());

    let keep_arg = ranges
        .iter()
        .map(|(s, e)| format!("{s:.6},{e:.6}"))
        .collect::<Vec<_>>()
        .join(",");

    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    let _sc_temp_guard: Option<TempFileGuard>;
    let sc_target = if needs_track_remux {
        let ext_src = if cfg.audio_only {
            cfg.media.path.as_path()
        } else {
            output_path
        };
        let ext = ext_src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mkv");
        let tmp = crate::config::export_temp_dir()
            .join(format!("vmax_sc_tmp_{}.{ext}", Uuid::new_v4().simple()));
        _sc_temp_guard = Some(TempFileGuard(tmp.clone()));
        tmp
    } else {
        _sc_temp_guard = None;
        output_path.to_path_buf()
    };

    let args = vec![
        cfg.media.path.to_string_lossy().into_owned(),
        sc_target.to_string_lossy().into_owned(),
        "--keep".to_string(),
        keep_arg,
    ];

    let out = run_cancellable_command(binary, &args, cancel, "Export canceled.")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Smart Cut failed: {}", tail_error(&err)));
    }

    if needs_track_remux {
        on_progress(0.85, "Smart Cut: applying track selection...".to_string());
        let chapter_file = if write_merged_chapters {
            Some(TempChapterFile::create(ranges, &cfg.segment_names)?)
        } else {
            None
        };
        remux_selected_tracks(
            cfg,
            &sc_target,
            output_path,
            selected_audio,
            selected_subs,
            chapter_file.as_ref().map(TempChapterFile::path),
            total_dur,
            cancel,
            &|frac| {
                on_progress(
                    0.85 + 0.14 * frac.clamp(0.0, 1.0),
                    "Smart Cut: applying track selection...".to_string(),
                );
            },
        )?;
    }

    on_progress(1.0, "Smart Cut segment complete.".to_string());
    Ok(())
}

fn track_selection_differs_from_source(
    all_tracks: &[TrackInfo],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
) -> bool {
    let src_audio: Vec<usize> = all_tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .map(|t| t.stream_index)
        .collect();
    let sel_audio: Vec<usize> = selected_audio.iter().map(|t| t.stream_index).collect();
    let src_subs: Vec<usize> = all_tracks
        .iter()
        .filter(|t| t.codec_type == "subtitle")
        .map(|t| t.stream_index)
        .collect();
    let sel_subs: Vec<usize> = selected_subs.iter().map(|t| t.stream_index).collect();
    src_audio != sel_audio || src_subs != sel_subs
}

#[allow(clippy::too_many_arguments)]
fn remux_selected_tracks(
    cfg: &ExportJobConfig,
    input: &Path,
    output: &Path,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    chapter_meta: Option<&Path>,
    expected_duration_sec: f64,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32),
) -> Result<(), String> {
    let is_mp4 = is_mp4_like_path(output);
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().into_owned(),
    ];
    let chapter_idx = if let Some(ch_path) = chapter_meta {
        args.push("-i".to_string());
        args.push(ch_path.to_string_lossy().into_owned());
        Some(1usize)
    } else {
        None
    };
    if cfg.audio_only {
        args.push("-vn".to_string());
    } else {
        args.push("-map".to_string());
        args.push("0:v:0?".to_string());
    }
    for (i, t) in selected_audio.iter().enumerate() {
        args.push("-map".to_string());
        args.push(format!("0:a:{}?", t.track_id));
        args.push(format!("-disposition:a:{i}"));
        args.push(if i == 0 {
            "default".to_string()
        } else {
            "0".to_string()
        });
    }
    if !cfg.audio_only {
        for (i, t) in selected_subs.iter().enumerate() {
            args.push("-map".to_string());
            args.push(format!("0:s:{}?", t.track_id));
            args.push(format!("-disposition:s:{i}"));
            args.push(if i == 0 {
                "default".to_string()
            } else {
                "0".to_string()
            });
        }
    }
    args.push("-c".to_string());
    args.push("copy".to_string());
    push_common_remux_flags(&mut args, cfg, is_mp4, true, chapter_idx);
    args.push(output.to_string_lossy().into_owned());
    run_ffmpeg_with_progress(&args, expected_duration_sec.max(0.1), cancel, on_progress)
}
