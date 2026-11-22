//! Hybrid CLI export & black-bar `cropdetect` runner powered by `ffmpeg` in `PATH` via `cli_tools`.
//!
//! - `ExportMode::SmartCut`: external `smart-media-cutter` / `smartcut` CLI (`crate::engine::smart_cut`).
//! - `ExportMode::Copy`: fast keyframe-aligned stream copy + FFmpeg `concat` demuxer merge.
//! - `ExportMode::ReEncode`: frame-accurate H.264 (CPU/NVENC/QSV/VAAPI/VideoToolbox) + AAC 192k +
//!   `filter_complex` (`trim`/`atrim`/`aresample=async=1`/`concat`) for freeze-free merged cuts.
//! - `ExportMode::Ffv1`: archival lossless FFV1 (level 3, GOP=1) + lossless FLAC.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use uuid::Uuid;

use crate::core::models::{ExportJobConfig, ExportMode, TrackInfo, VideoEncoder};
use crate::engine::WorkerMessage;
use crate::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command, run_ffmpeg_with_progress};
use crate::engine::export_plan::{plan_export_jobs, resolve_selected_tracks};
use crate::engine::smart_cut::run_smart_cut_export;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CropRect {
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
}

pub fn spawn_export_worker(
    config: ExportJobConfig,
    cancel: Arc<AtomicBool>,
    tx: Sender<WorkerMessage>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        let result = run_export_job(&config, &cancel, &tx, &egui_ctx);
        let _ = tx.send(WorkerMessage::ExportFinished { result });
        egui_ctx.request_repaint();
    });
}

fn run_export_job(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    tx: &Sender<WorkerMessage>,
    egui_ctx: &egui::Context,
) -> Result<Vec<PathBuf>, String> {
    let send_progress = |fraction: f32, status: String| {
        let _ = tx.send(WorkerMessage::ExportProgress { fraction, status });
        egui_ctx.request_repaint();
    };
    run_export_job_headless(cfg, cancel, &send_progress)
}

/// Headless entrypoint for executing any export mode (`Copy`, `SmartCut`, `ReEncode`, `Ffv1`).
pub fn run_export_job_headless(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    send_progress: &impl Fn(f32, String),
) -> Result<Vec<PathBuf>, String> {
    if cfg.segments.is_empty() {
        return Err("No clips to export.".to_string());
    }

    if cfg.video_mode == ExportMode::SmartCut {
        return run_smart_cut_export(cfg, cancel, &send_progress);
    }

    let crop_rect =
        if cfg.autocrop && matches!(cfg.video_mode, ExportMode::ReEncode | ExportMode::Ffv1) {
            send_progress(0.03, "Detecting black bars...".to_string());
            detect_black_bars_cancellable(&cfg.media.path, cfg.media.duration, cancel)?
        } else {
            None
        };

    let (out_dir, planned_jobs) = plan_export_jobs(cfg)?;
    fs::create_dir_all(&out_dir).map_err(|e| format!("Couldn't create output folder: {e}"))?;

    let selected = resolve_selected_tracks(
        &cfg.media.tracks,
        &cfg.selected_track_ids,
        &cfg.lang_priority,
    );
    let total_jobs = planned_jobs.len().max(1);
    let mut produced = Vec::with_capacity(planned_jobs.len());

    for (job_idx, job) in planned_jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".to_string());
        }
        let job_progress = |frac: f32, msg: String| {
            let overall = 0.05 + 0.95 * ((job_idx as f32 + frac) / (total_jobs as f32));
            send_progress(overall.clamp(0.0, 0.99), msg);
        };

        let res = match cfg.video_mode {
            ExportMode::Copy => run_cli_copy_file(
                &cfg.media.path,
                &job.output_path,
                &job.ranges,
                &selected.audio,
                &selected.subtitles,
                cancel,
                &job_progress,
            ),
            ExportMode::ReEncode | ExportMode::Ffv1 => run_cli_transcode_file(
                &cfg.media.path,
                &job.output_path,
                &job.ranges,
                cfg.video_mode,
                cfg.video_encoder,
                cfg.crf,
                crop_rect,
                &selected.audio,
                &selected.subtitles,
                cancel,
                &job_progress,
            ),
            ExportMode::SmartCut => unreachable!(),
        };

        if let Err(err) = res {
            let _ = fs::remove_file(&job.output_path);
            return Err(err);
        }
        produced.push(job.output_path);
    }

    send_progress(1.0, "Export complete.".to_string());
    Ok(produced)
}

fn push_track_maps(
    args: &mut Vec<String>,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
) {
    args.push("-map".to_string());
    args.push("0:v:0?".to_string());
    for (i, t) in selected_audio.iter().enumerate() {
        args.push("-map".to_string());
        args.push(format!("0:{}", t.stream_index));
        args.push(format!("-disposition:a:{i}"));
        args.push(if i == 0 {
            "default".to_string()
        } else {
            "0".to_string()
        });
    }
    for (i, t) in selected_subs.iter().enumerate() {
        args.push("-map".to_string());
        args.push(format!("0:{}", t.stream_index));
        args.push(format!("-disposition:s:{i}"));
        args.push(if i == 0 {
            "default".to_string()
        } else {
            "0".to_string()
        });
    }
}

fn run_cli_copy_file(
    input_path: &Path,
    output_path: &Path,
    ranges: &[(f64, f64)],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let input_str = input_path.to_string_lossy().into_owned();
    let is_mp4 = output_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("mov"));

    if ranges.len() == 1 {
        let (s, e) = ranges[0];
        let dur = (e - s).max(0.01);
        let mut args = vec![
            "-y".to_string(),
            "-ss".to_string(),
            format!("{s:.6}"),
            "-i".to_string(),
            input_str,
            "-t".to_string(),
            format!("{dur:.6}"),
        ];
        push_track_maps(&mut args, selected_audio, selected_subs);
        args.extend([
            "-c".to_string(),
            "copy".to_string(),
            "-avoid_negative_ts".to_string(),
            "make_zero".to_string(),
        ]);
        if is_mp4 {
            args.extend(["-movflags".to_string(), "+faststart".to_string()]);
        }
        args.push(output_path.to_string_lossy().into_owned());
        return run_ffmpeg_with_progress(&args, dur, cancel, &|f| {
            on_progress(f, "Copying clip 1 of 1...".to_string());
        });
    }

    // Multi-clip merge via temp segments + FFmpeg concat demuxer
    let parent = output_path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_dir = parent.join(format!(".vmax_concat_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Couldn't create temp folder: {e}"))?;
    let ext = output_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mkv");

    let mut concat_list = String::new();
    let total_clips = ranges.len();
    let run_res = (|| -> Result<(), String> {
        for (i, &(s, e)) in ranges.iter().enumerate() {
            let dur = (e - s).max(0.01);
            let seg_path = tmp_dir.join(format!("seg_{i:03}.{ext}"));
            let mut args = vec![
                "-y".to_string(),
                "-ss".to_string(),
                format!("{s:.6}"),
                "-i".to_string(),
                input_str.clone(),
                "-t".to_string(),
                format!("{dur:.6}"),
            ];
            push_track_maps(&mut args, selected_audio, selected_subs);
            args.extend([
                "-c".to_string(),
                "copy".to_string(),
                "-avoid_negative_ts".to_string(),
                "make_zero".to_string(),
                seg_path.to_string_lossy().into_owned(),
            ]);
            run_ffmpeg_with_progress(&args, dur, cancel, &|f| {
                let overall = ((i as f32 + f) / (total_clips as f32 + 0.5)).clamp(0.0, 0.9);
                on_progress(
                    overall,
                    format!("Copying clip {} of {}...", i + 1, total_clips),
                );
            })?;
            let escaped = seg_path
                .to_string_lossy()
                .replace('\\', "/")
                .replace('\'', "'\\''");
            concat_list.push_str(&format!("file '{escaped}'\n"));
        }

        let list_path = tmp_dir.join("list.txt");
        fs::write(&list_path, &concat_list)
            .map_err(|e| format!("Couldn't write concat manifest: {e}"))?;

        let total_dur: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.01)).sum();
        let mut concat_args = vec![
            "-y".to_string(),
            "-f".to_string(),
            "concat".to_string(),
            "-safe".to_string(),
            "0".to_string(),
            "-i".to_string(),
            list_path.to_string_lossy().into_owned(),
            "-map".to_string(),
            "0".to_string(),
            "-c".to_string(),
            "copy".to_string(),
        ];
        if is_mp4 {
            concat_args.extend(["-movflags".to_string(), "+faststart".to_string()]);
        }
        concat_args.push(output_path.to_string_lossy().into_owned());
        run_ffmpeg_with_progress(&concat_args, total_dur, cancel, &|f| {
            on_progress(0.9 + f * 0.1, "Merging copied clips...".to_string());
        })
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    run_res
}

#[allow(clippy::too_many_arguments)]
fn run_cli_transcode_file(
    input_path: &Path,
    output_path: &Path,
    ranges: &[(f64, f64)],
    mode: ExportMode,
    encoder: VideoEncoder,
    crf: u8,
    crop: Option<CropRect>,
    selected_audio: &[&TrackInfo],
    _selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let total_dur: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.01)).sum();
    let n = ranges.len();
    let a_count = selected_audio.len();

    // Build frame-accurate filter_complex (`trim` + `setpts` + `atrim` + `aresample=async=1` + `concat`)
    let mut fg = String::new();
    let crop_expr = crop
        .map(|c| format!(",crop={}:{}:{}:{}", c.w, c.h, c.x, c.y))
        .unwrap_or_default();

    for (i, &(s, e)) in ranges.iter().enumerate() {
        fg.push_str(&format!(
            "[0:v:0]trim=start={s:.6}:end={e:.6},setpts=PTS-STARTPTS{crop_expr}[v{i}];"
        ));
        for (ai, t) in selected_audio.iter().enumerate() {
            fg.push_str(&format!(
                "[0:{}]atrim=start={s:.6}:end={e:.6},asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0[a{i}_{ai}];",
                t.stream_index
            ));
        }
    }

    if n == 1 {
        fg.push_str("[v0]null[vout]");
        for ai in 0..a_count {
            fg.push_str(&format!(";[a0_{ai}]anull[aout{ai}]"));
        }
    } else {
        for i in 0..n {
            fg.push_str(&format!("[v{i}]"));
            for ai in 0..a_count {
                fg.push_str(&format!("[a{i}_{ai}]"));
            }
        }
        fg.push_str(&format!("concat=n={n}:v=1:a={a_count}[vout]"));
        for ai in 0..a_count {
            fg.push_str(&format!("[aout{ai}]"));
        }
    }

    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input_path.to_string_lossy().into_owned(),
        "-filter_complex".to_string(),
        fg,
        "-map".to_string(),
        "[vout]".to_string(),
    ];
    for ai in 0..a_count {
        args.push("-map".to_string());
        args.push(format!("[aout{ai}]"));
        args.push(format!("-disposition:a:{ai}"));
        args.push(if ai == 0 {
            "default".to_string()
        } else {
            "0".to_string()
        });
    }

    if mode == ExportMode::Ffv1 {
        args.extend([
            "-c:v".to_string(),
            "ffv1".to_string(),
            "-level".to_string(),
            "3".to_string(),
            "-g".to_string(),
            "1".to_string(),
            "-pix_fmt".to_string(),
            "yuv420p".to_string(),
            "-c:a".to_string(),
            "flac".to_string(),
        ]);
    } else {
        args.extend(["-c:v".to_string(), encoder.ffmpeg_name().to_string()]);
        match encoder {
            VideoEncoder::Libx264 => {
                args.extend([
                    "-preset".to_string(),
                    "fast".to_string(),
                    "-crf".to_string(),
                    crf.to_string(),
                    "-pix_fmt".to_string(),
                    "yuv420p".to_string(),
                ]);
            }
            VideoEncoder::H264Nvenc => {
                args.extend([
                    "-rc".to_string(),
                    "vbr".to_string(),
                    "-cq".to_string(),
                    crf.to_string(),
                    "-preset".to_string(),
                    "p5".to_string(),
                    "-pix_fmt".to_string(),
                    "yuv420p".to_string(),
                ]);
            }
            VideoEncoder::H264Qsv => {
                args.extend([
                    "-global_quality".to_string(),
                    crf.to_string(),
                    "-pix_fmt".to_string(),
                    "nv12".to_string(),
                ]);
            }
            VideoEncoder::H264Vaapi => {
                args.extend(["-qp".to_string(), crf.to_string()]);
            }
            VideoEncoder::H264VideoToolbox => {
                let q = (100u8.saturating_sub(crf.saturating_mul(2))).clamp(30, 90);
                args.extend(["-q:v".to_string(), q.to_string()]);
            }
        }
        if a_count > 0 {
            args.extend([
                "-c:a".to_string(),
                "aac".to_string(),
                "-b:a".to_string(),
                "192k".to_string(),
            ]);
        }
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }

    args.push(output_path.to_string_lossy().into_owned());
    let label = if mode == ExportMode::Ffv1 {
        "Encoding archival FFV1..."
    } else {
        "Re-encoding clips..."
    };
    run_ffmpeg_with_progress(&args, total_dur, cancel, &|f| {
        on_progress(f, label.to_string());
    })
}

/// Detect letterbox/pillarbox black bars via `ffmpeg -vf cropdetect=24:16:0`.
pub fn detect_black_bars_cancellable(
    video_path: &Path,
    duration: f64,
    cancel: &AtomicBool,
) -> Result<Option<CropRect>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Black-bar detection canceled.".to_string());
    }
    let ffmpeg = resolve_ffmpeg();
    let probe_start = (duration * 0.25).max(0.0);
    let args = vec![
        "-ss".to_string(),
        format!("{probe_start:.3}"),
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
        "-t".to_string(),
        "3".to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-vf".to_string(),
        "cropdetect=24:16:0".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];

    let out = run_cancellable_command(&ffmpeg, &args, cancel, "Black-bar detection canceled.")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut counts: HashMap<CropRect, usize> = HashMap::new();
    for line in stderr.lines() {
        if let Some(pos) = line.find("crop=") {
            let token = line[pos + 5..].split_whitespace().next().unwrap_or("");
            let nums: Vec<u32> = token.split(':').filter_map(|p| p.parse().ok()).collect();
            if nums.len() == 4 && nums[0] >= 32 && nums[1] >= 32 {
                let rect = CropRect {
                    w: nums[0],
                    h: nums[1],
                    x: nums[2],
                    y: nums[3],
                };
                *counts.entry(rect).or_insert(0) += 1;
            }
        }
    }

    Ok(counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(rect, _)| rect))
}
