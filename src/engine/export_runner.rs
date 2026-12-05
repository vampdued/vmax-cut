//! Hybrid CLI export & black-bar `cropdetect` runner powered by `ffmpeg` in `PATH` via `cli_tools`.
//!
//! - `ExportMode::SmartCut`: external `smart-media-cutter` / `smartcut` CLI (`crate::engine::smart_cut`).
//! - `ExportMode::Copy`: fast keyframe-aligned stream copy + FFmpeg `concat` demuxer merge.
//! - `ExportMode::ReEncode`: frame-accurate H.264 (CPU/NVENC/QSV/VAAPI/VideoToolbox) + AAC 192k +
//!   `filter_complex` (`trim`/`atrim`/`aresample=async=1`/`concat`) for freeze-free merged cuts.
//! - `ExportMode::Ffv1`: archival lossless FFV1 (level 3, GOP=1) + lossless FLAC.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crossbeam_channel::Sender;
use uuid::Uuid;

use crate::core::models::{ExportJobConfig, ExportMode, TrackInfo, VideoEncoder};
use crate::core::timecode::{SnapDirection, snap_to_nearest_keyframe};
use crate::engine::WorkerMessage;
use crate::engine::cli_tools::run_ffmpeg_with_progress;
use crate::engine::export_plan::{
    TempChapterFile, is_mp4_like_path, plan_export_jobs, push_common_remux_flags,
    resolve_selected_tracks,
};
use crate::engine::probe::{
    CropRect, detect_black_bars_cancellable, query_keyframes_near_cancellable,
};
use crate::engine::smart_cut::{run_smart_cut_job, validate_smart_cut};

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
/// RAII sibling `.part` output staging guard.
/// Writes to `.<stem>.<uuid>.part.<ext>` in the target directory (preserving container extension
/// for FFmpeg auto-detection) and atomically renames into `final_path` only on success, so
/// canceling or failing in `ConflictPolicy::Overwrite` mode never destroys an existing file.
struct StagedOutput {
    final_path: PathBuf,
    part_path: PathBuf,
    committed: bool,
}

impl StagedOutput {
    fn new(final_path: &Path) -> Self {
        let parent = final_path.parent().unwrap_or_else(|| Path::new("."));
        let stem = final_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let ext = final_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let tag = &Uuid::new_v4().simple().to_string()[..8];
        let part_path = parent.join(format!(".{stem}.{tag}.part{ext}"));
        Self {
            final_path: final_path.to_path_buf(),
            part_path,
            committed: false,
        }
    }

    fn part_path(&self) -> &Path {
        &self.part_path
    }

    fn commit(mut self) -> Result<PathBuf, String> {
        let mut delay_ms = 20u64;
        for attempt in 0..6 {
            match fs::rename(&self.part_path, &self.final_path) {
                Ok(()) => {
                    self.committed = true;
                    return Ok(self.final_path.clone());
                }
                Err(err) => {
                    let retryable = err.kind() == io::ErrorKind::PermissionDenied
                        || err.raw_os_error() == Some(32)
                        || err.raw_os_error() == Some(5);
                    if retryable && attempt < 5 {
                        thread::sleep(Duration::from_millis(delay_ms));
                        delay_ms *= 2;
                        continue;
                    }
                    return Err(format!(
                        "Export finished but could not move output to {}: {err}",
                        self.final_path.display()
                    ));
                }
            }
        }
        Err(format!(
            "Export finished but could not move output to {}.",
            self.final_path.display()
        ))
    }
}

impl Drop for StagedOutput {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.part_path);
        }
    }
}

/// RAII temporary directory guard that always removes the directory on drop (including cancel/error).
struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run_export_job_headless(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    send_progress: &impl Fn(f32, String),
) -> Result<Vec<PathBuf>, String> {
    if cfg.segments.is_empty() {
        return Err("No segments to export.".to_string());
    }

    let smart_cut_bin = if cfg.video_mode == ExportMode::SmartCut {
        Some(validate_smart_cut(cfg)?)
    } else {
        None
    };

    let crop_rect =
        if cfg.autocrop && matches!(cfg.video_mode, ExportMode::ReEncode | ExportMode::Ffv1) {
            send_progress(0.03, "Detecting black bars...".to_string());
            detect_black_bars_cancellable(&cfg.media.path, cfg.media.duration, cancel)?
        } else {
            None
        };

    let mut effective_cfg = cfg.clone();
    if effective_cfg.video_mode == ExportMode::Copy
        && effective_cfg.snap_to_keyframes
        && !effective_cfg.audio_only
        && effective_cfg.media.keyframes.is_empty()
    {
        for (s, _) in &mut effective_cfg.segments {
            if cancel.load(Ordering::Acquire) {
                return Err("Export canceled.".to_string());
            }
            if let Ok(kfs) = query_keyframes_near_cancellable(
                &effective_cfg.media.path,
                (*s - 15.0).max(0.0),
                *s + 0.5,
                cancel,
            ) && !kfs.is_empty()
            {
                *s = snap_to_nearest_keyframe(*s, &kfs, None, SnapDirection::Before);
            }
        }
    }
    let cfg = &effective_cfg;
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

        let staged = StagedOutput::new(&job.output_path);
        let res = match cfg.video_mode {
            ExportMode::Copy => run_cli_copy_file(
                cfg,
                staged.part_path(),
                &job.ranges,
                &selected.audio,
                &selected.subtitles,
                cancel,
                &job_progress,
            ),
            ExportMode::ReEncode | ExportMode::Ffv1 => run_cli_transcode_file(
                cfg,
                staged.part_path(),
                &job.ranges,
                crop_rect,
                &selected.audio,
                &selected.subtitles,
                cancel,
                &job_progress,
            ),
            ExportMode::SmartCut => run_smart_cut_job(
                smart_cut_bin.as_ref().expect("validated smart cut binary"),
                cfg,
                staged.part_path(),
                &job.ranges,
                &selected.audio,
                &selected.subtitles,
                cancel,
                &job_progress,
            ),
        };

        res?;
        let final_path = staged.commit()?;
        produced.push(final_path);
    }

    send_progress(1.0, "Export complete.".to_string());
    Ok(produced)
}

fn push_track_maps(
    args: &mut Vec<String>,
    audio_only: bool,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
) {
    if audio_only {
        args.push("-vn".to_string());
    } else {
        args.push("-map".to_string());
        args.push("0:v:0?".to_string());
    }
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
    if !audio_only {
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
}

fn is_matroska_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("mkv")
            || e.eq_ignore_ascii_case("webm")
            || e.eq_ignore_ascii_case("mka")
            || e.eq_ignore_ascii_case("mk3d")
    })
}

/// Compute FFmpeg input `-ss` and `-t` for Lossless Copy so `avformat_seek_file` lands on
/// the intended keyframe rather than jumping backward to the preceding GOP.
fn copy_seek_and_duration(cfg: &ExportJobConfig, raw_s: f64, e: f64) -> (f64, f64) {
    if raw_s <= 1e-4 {
        return (0.0, e.max(0.01));
    }
    if cfg.audio_only {
        return (raw_s, (e - raw_s).max(0.01));
    }
    // FFmpeg's Matroska demuxer exhibits a ~130 ms seek bias when B-frames are present
    // (seeking to `-ss <keyframe_pts>` jumps backward to the previous keyframe unless nudged
    // past ~130 ms). Other containers/streams only need a tiny positive nudge so float or
    // 1 ms container rounding never lands slightly before the target keyframe.
    let seek_nudge = if is_matroska_path(&cfg.media.path) && cfg.media.video_has_b_frames {
        let kfs = &cfg.media.keyframes;
        let next_pos = kfs.partition_point(|&kf| kf <= raw_s + 1e-4);
        if let Some(&next_kf) = kfs.get(next_pos)
            && next_kf - raw_s < 0.01
        {
            ((next_kf - raw_s) * 0.5).max(5e-4)
        } else {
            0.135
        }
    } else {
        5e-4
    };
    let s = raw_s + seek_nudge;
    let dur = (e - s).max(0.01);
    (s, dur)
}

fn build_copy_segment_args(
    cfg: &ExportJobConfig,
    input_str: &str,
    s: f64,
    dur: f64,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-ss".to_string(),
        format!("{s:.6}"),
        "-i".to_string(),
        input_str.to_string(),
        "-t".to_string(),
        format!("{dur:.6}"),
    ];
    push_track_maps(&mut args, cfg.audio_only, selected_audio, selected_subs);
    args.extend(["-c".to_string(), "copy".to_string()]);
    args
}

fn run_cli_copy_file(
    cfg: &ExportJobConfig,
    output_path: &Path,
    ranges: &[(f64, f64)],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let input_str = cfg.media.path.to_string_lossy().into_owned();
    let is_mp4 = is_mp4_like_path(output_path);

    if ranges.len() == 1 {
        let (raw_s, e) = ranges[0];
        let (s, dur) = copy_seek_and_duration(cfg, raw_s, e);
        let mut args =
            build_copy_segment_args(cfg, &input_str, s, dur, selected_audio, selected_subs);
        push_common_remux_flags(&mut args, cfg, is_mp4, true, None);
        args.push(output_path.to_string_lossy().into_owned());
        return run_ffmpeg_with_progress(&args, dur, cancel, &|f| {
            on_progress(f, "Copying segment 1 of 1...".to_string());
        });
    }

    // Multi-segment merge via isolated temp dir + FFmpeg concat demuxer (RAII cleanup on drop)
    let tmp_guard = TempDirGuard(
        crate::config::export_temp_dir().join(format!("vmax_concat_{}", Uuid::new_v4().simple())),
    );
    let tmp_dir = tmp_guard.path();
    fs::create_dir_all(tmp_dir).map_err(|e| format!("Couldn't create temp folder: {e}"))?;
    let ext = output_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mkv");

    let mut concat_list = String::new();
    let total_clips = ranges.len();
    let run_res = (|| -> Result<(), String> {
        for (i, &(raw_s, e)) in ranges.iter().enumerate() {
            let (s, dur) = copy_seek_and_duration(cfg, raw_s, e);
            let seg_path = tmp_dir.join(format!("seg_{i:03}.{ext}"));
            let mut args =
                build_copy_segment_args(cfg, &input_str, s, dur, selected_audio, selected_subs);
            if cfg.avoid_negative_ts != crate::core::models::AvoidNegativeTs::Disabled {
                args.extend([
                    "-avoid_negative_ts".to_string(),
                    cfg.avoid_negative_ts.ffmpeg_arg().to_string(),
                ]);
            }
            args.push(seg_path.to_string_lossy().into_owned());
            run_ffmpeg_with_progress(&args, dur, cancel, &|f| {
                let overall = ((i as f32 + f) / (total_clips as f32 + 0.5)).clamp(0.0, 0.9);
                on_progress(
                    overall,
                    format!("Copying segment {} of {}...", i + 1, total_clips),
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
            .map_err(|e| format!("Couldn't prepare merged export file list: {e}"))?;

        let chapter_file = if cfg.merge && cfg.segments_to_chapters {
            Some(TempChapterFile::create(ranges, &cfg.segment_names)?)
        } else {
            None
        };

        let total_dur: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.01)).sum();
        let mut concat_args = vec![
            "-y".to_string(),
            "-f".to_string(),
            "concat".to_string(),
            "-safe".to_string(),
            "0".to_string(),
            "-i".to_string(),
            list_path.to_string_lossy().into_owned(),
        ];
        let chapter_idx = if let Some(ref ch) = chapter_file {
            concat_args.push("-i".to_string());
            concat_args.push(ch.path().to_string_lossy().into_owned());
            Some(1usize)
        } else {
            None
        };
        concat_args.extend([
            "-map".to_string(),
            "0".to_string(),
            "-c".to_string(),
            "copy".to_string(),
        ]);
        push_common_remux_flags(&mut concat_args, cfg, is_mp4, false, chapter_idx);
        concat_args.push(output_path.to_string_lossy().into_owned());
        run_ffmpeg_with_progress(&concat_args, total_dur, cancel, &|f| {
            on_progress(0.9 + f * 0.1, "Merging copied segments...".to_string());
        })
    })();

    drop(tmp_guard);
    run_res
}

#[allow(clippy::too_many_arguments)]
fn run_cli_transcode_file(
    cfg: &ExportJobConfig,
    output_path: &Path,
    ranges: &[(f64, f64)],
    crop: Option<CropRect>,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let mode = cfg.video_mode;
    let encoder = cfg.video_encoder;
    let crf = cfg.crf;
    let audio_only = cfg.audio_only;
    let input_str = cfg.media.path.to_string_lossy().into_owned();
    let is_mp4 = is_mp4_like_path(output_path);
    let total_dur: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.01)).sum();
    let n = ranges.len();
    let a_count = selected_audio.len();
    if audio_only && a_count == 0 {
        return Err("No audio tracks selected for Audio-only export.".to_string());
    }

    // Fast input-level seeking (`-ss` / `-t` before each `-i`) avoids decoding from 00:00:00
    // on large local and cloud-mounted movies (ADR-0004).
    let mut args = vec!["-y".to_string()];
    for &(s, e) in ranges {
        let dur = (e - s).max(0.01);
        args.push("-ss".to_string());
        args.push(format!("{s:.6}"));
        args.push("-t".to_string());
        args.push(format!("{dur:.6}"));
        args.push("-i".to_string());
        args.push(input_str.clone());
    }

    let chapter_file = if cfg.merge && cfg.segments_to_chapters && n > 1 {
        let ch = TempChapterFile::create(ranges, &cfg.segment_names)?;
        args.push("-i".to_string());
        args.push(ch.path().to_string_lossy().into_owned());
        Some(ch)
    } else {
        None
    };
    let chapter_idx = chapter_file.as_ref().map(|_| n);

    let mut fg = String::new();
    let crop_expr = crop
        .map(|c| format!(",crop={}:{}:{}:{}", c.w, c.h, c.x, c.y))
        .unwrap_or_default();

    for i in 0..n {
        if !audio_only {
            fg.push_str(&format!("[{i}:v:0]setpts=PTS-STARTPTS{crop_expr}[v{i}];"));
        }
        for (ai, t) in selected_audio.iter().enumerate() {
            fg.push_str(&format!(
                "[{i}:{}]asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0[a{i}_{ai}];",
                t.stream_index
            ));
        }
    }

    if n == 1 {
        if !audio_only {
            fg.push_str("[v0]null[vout]");
            for ai in 0..a_count {
                fg.push_str(&format!(";[a0_{ai}]anull[aout{ai}]"));
            }
        } else {
            for ai in 0..a_count {
                if ai > 0 {
                    fg.push(';');
                }
                fg.push_str(&format!("[a0_{ai}]anull[aout{ai}]"));
            }
        }
    } else {
        for i in 0..n {
            if !audio_only {
                fg.push_str(&format!("[v{i}]"));
            }
            for ai in 0..a_count {
                fg.push_str(&format!("[a{i}_{ai}]"));
            }
        }
        let v_flag = if audio_only { 0 } else { 1 };
        fg.push_str(&format!("concat=n={n}:v={v_flag}:a={a_count}"));
        if !audio_only {
            fg.push_str("[vout]");
        }
        for ai in 0..a_count {
            fg.push_str(&format!("[aout{ai}]"));
        }
    }

    args.push("-filter_complex".to_string());
    args.push(fg);
    if audio_only {
        args.push("-vn".to_string());
    } else {
        args.push("-map".to_string());
        args.push("[vout]".to_string());
    }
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

    // Preserve selected subtitle tracks on single-segment transcodes.
    if !audio_only && n == 1 && !selected_subs.is_empty() {
        let mut mapped_subs = 0usize;
        for t in selected_subs {
            let is_bitmap = matches!(
                t.codec_name.as_str(),
                "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle"
            );
            if is_mp4 && is_bitmap {
                continue;
            }
            args.push("-map".to_string());
            args.push(format!("0:{}?", t.stream_index));
            args.push(format!("-disposition:s:{mapped_subs}"));
            args.push(if mapped_subs == 0 {
                "default".to_string()
            } else {
                "0".to_string()
            });
            mapped_subs += 1;
        }
        if mapped_subs > 0 {
            args.extend([
                "-c:s".to_string(),
                if is_mp4 { "mov_text" } else { "copy" }.to_string(),
            ]);
        }
    }

    let is_10bit_source = cfg.media.video_profile.contains("10");

    if mode == ExportMode::Ffv1 {
        if !audio_only {
            args.extend([
                "-c:v".to_string(),
                "ffv1".to_string(),
                "-level".to_string(),
                "3".to_string(),
                "-g".to_string(),
                "1".to_string(),
            ]);
            if !is_10bit_source {
                args.extend(["-pix_fmt".to_string(), "yuv420p".to_string()]);
            }
        }
        if a_count > 0 {
            args.extend(["-c:a".to_string(), "flac".to_string()]);
        }
    } else {
        if !audio_only {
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
                VideoEncoder::ProRes422Hq => {
                    args.extend([
                        "-profile:v".to_string(),
                        "3".to_string(),
                        "-pix_fmt".to_string(),
                        "yuv422p10le".to_string(),
                    ]);
                }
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
    }

    push_common_remux_flags(&mut args, cfg, is_mp4, false, chapter_idx);
    args.push(output_path.to_string_lossy().into_owned());
    let label = if mode == ExportMode::Ffv1 {
        "Encoding archival FFV1..."
    } else {
        "Re-encoding segments..."
    };
    run_ffmpeg_with_progress(&args, total_dur, cancel, &|f| {
        on_progress(f, label.to_string());
    })
}
