//! Smart Cut adapter powered by the external `smart-media-cutter` (or `smartcut`) CLI binary.
//!
//! Delegates GOP-aware edge re-encoding, HEVC CRA-to-BLA conversion, and multi-clip stitching
//! to the pre-built binary, and runs a fast (< 1s) lossless `ffmpeg -c copy -map` post-pass
//! only when the user deselected tracks or customized language priority.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use uuid::Uuid;

use crate::core::models::{ExportJobConfig, TrackInfo};
use crate::engine::cli_tools::{
    resolve_smartcut, run_cancellable_command, run_ffmpeg_with_progress, tail_error,
};
use crate::engine::export_plan::{plan_export_jobs, resolve_selected_tracks};

/// Run Smart Cut export via `smart-media-cutter` (or `smartcut`) CLI for all planned jobs.
pub fn run_smart_cut_export(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<Vec<PathBuf>, String> {
    if cfg.segments.is_empty() {
        return Err("No clips to export.".to_string());
    }
    if !cfg.media.smart_cut_supported() {
        return Err(
            "Smart Cut does not support VP9 Profile 2/3. Switch to Lossless Copy or Re-encode."
                .to_string(),
        );
    }

    let binary = resolve_smartcut().ok_or_else(|| {
        "Smart Cut binary not found. Put 'smart-media-cutter.exe' (or 'smartcut.exe') in your PATH or bin/ folder, or switch to Lossless Copy / Re-encode.".to_string()
    })?;

    let (out_dir, planned_jobs) = plan_export_jobs(cfg)?;
    fs::create_dir_all(&out_dir).map_err(|e| format!("Couldn't create output folder: {e}"))?;

    let selected = resolve_selected_tracks(
        &cfg.media.tracks,
        &cfg.selected_track_ids,
        &cfg.lang_priority,
    );
    let needs_track_remux = track_selection_differs_from_source(
        &cfg.media.tracks,
        &selected.audio,
        &selected.subtitles,
    );

    let total_jobs = planned_jobs.len().max(1);
    let mut produced = Vec::with_capacity(planned_jobs.len());

    for (idx, job) in planned_jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".to_string());
        }
        let base_frac = (idx as f32) / (total_jobs as f32);
        on_progress(
            (base_frac + 0.05).clamp(0.0, 0.95),
            format!(
                "Smart Cut: processing file {} of {}...",
                idx + 1,
                total_jobs
            ),
        );

        let keep_arg = job
            .ranges
            .iter()
            .map(|(s, e)| format!("{s:.6},{e:.6}"))
            .collect::<Vec<_>>()
            .join(",");

        let sc_target = if needs_track_remux {
            let ext = job
                .output_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mkv");
            out_dir.join(format!(".vmax_sc_tmp_{}.{ext}", Uuid::new_v4().simple()))
        } else {
            job.output_path.clone()
        };

        let args = vec![
            cfg.media.path.to_string_lossy().into_owned(),
            sc_target.to_string_lossy().into_owned(),
            "--keep".to_string(),
            keep_arg,
        ];

        let out = run_cancellable_command(&binary, &args, cancel, "Export canceled.")?;
        if !out.status.success() {
            let _ = fs::remove_file(&sc_target);
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Smart Cut failed: {}", tail_error(&err)));
        }

        if needs_track_remux {
            on_progress(
                ((idx as f32 + 0.85) / (total_jobs as f32)).clamp(0.0, 0.98),
                format!(
                    "Smart Cut: applying track selection {} of {}...",
                    idx + 1,
                    total_jobs
                ),
            );
            let remux_res = remux_selected_tracks(
                &sc_target,
                &job.output_path,
                &selected.audio,
                &selected.subtitles,
                cancel,
            );
            let _ = fs::remove_file(&sc_target);
            if let Err(e) = remux_res {
                let _ = fs::remove_file(&job.output_path);
                return Err(e);
            }
        }

        produced.push(job.output_path);
    }

    on_progress(1.0, "Smart Cut export complete.".to_string());
    Ok(produced)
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

fn remux_selected_tracks(
    input: &Path,
    output: &Path,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().into_owned(),
        "-map".to_string(),
        "0:v:0?".to_string(),
    ];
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
    args.push("-c".to_string());
    args.push("copy".to_string());
    args.push(output.to_string_lossy().into_owned());
    run_ffmpeg_with_progress(&args, 1.0, cancel, &|_| {})
}
