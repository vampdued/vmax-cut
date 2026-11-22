//! 100% Native in-process export & black-bar `cropdetect` runner (`rsmpeg::ffi`).
//!
//! Zero external `ffmpeg.exe`, `ffprobe.exe`, or `smartcut.exe` subprocesses:
//! - `ExportMode::SmartCut`: native GOP-aware smart cut (`crate::engine::smart_cut`).
//! - `ExportMode::Copy`: native single-pass keyframe-aligned stream copy & merge.
//! - `ExportMode::ReEncode`: native H.264 (CPU/NVENC/QSV/VAAPI/VideoToolbox) + AAC 192k + autocrop.
//! - `ExportMode::Ffv1`: native archival lossless FFV1 (level 3, GOP=1) + lossless FLAC + autocrop.

use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use rsmpeg::ffi;

use crate::core::models::{ExportJobConfig, ExportMode, TrackInfo, VideoEncoder};
use crate::engine::WorkerMessage;
use crate::engine::av_util::{
    AvFrm, AvPkt, CodecCtx, InputCtx, OutputCtx, av_rational_to_f64, ff_err, is_eagain,
};
use crate::engine::export_plan::{plan_export_jobs, resolve_selected_tracks};
use crate::engine::smart_cut::run_smart_cut_export;
use crate::engine::smart_cut_plan::{
    PacketTimestampFixer, clamp_subtitle_duration, pts_to_seconds, rescale_offset_ts,
    seconds_to_ticks, secs_to_ratio,
};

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

/// Headless entrypoint for executing any export mode (`Copy`, `SmartCut`, `ReEncode`, `Ffv1`)
/// without requiring an `egui::Context` or channel—the primary integration test surface.
pub fn run_export_job_headless(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    send_progress: &impl Fn(f32, String),
) -> Result<Vec<PathBuf>, String> {
    if cfg.segments.is_empty() {
        return Err("No clips to export.".to_string());
    }

    // 1. Native in-process Smart Cut
    if cfg.video_mode == ExportMode::SmartCut {
        return run_smart_cut_export(cfg, cancel, &send_progress);
    }

    // 2. Optional native in-process black-bar cropdetect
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
    let selected_audio = selected.audio;
    let selected_subs = selected.subtitles;
    let jobs: Vec<(PathBuf, Vec<(f64, f64)>)> = planned_jobs
        .into_iter()
        .map(|j| (j.output_path, j.ranges))
        .collect();

    let mut produced = Vec::with_capacity(jobs.len());
    let total_jobs = jobs.len().max(1);

    for (job_idx, (out_path, ranges)) in jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".to_string());
        }

        let job_progress = |frac: f32, msg: String| {
            let overall = 0.05 + 0.95 * ((job_idx as f32 + frac) / (total_jobs as f32));
            send_progress(overall.clamp(0.0, 0.99), msg);
        };

        let res = match cfg.video_mode {
            ExportMode::Copy => run_native_copy_file(
                &cfg.media.path,
                &out_path,
                &ranges,
                &selected_audio,
                &selected_subs,
                cancel,
                &job_progress,
            ),
            ExportMode::ReEncode | ExportMode::Ffv1 => run_native_transcode_file(
                &cfg.media.path,
                &out_path,
                &ranges,
                cfg.video_mode,
                cfg.video_encoder,
                cfg.crf,
                crop_rect,
                &selected_audio,
                &selected_subs,
                cancel,
                &job_progress,
            ),
            ExportMode::SmartCut => unreachable!(),
        };

        if let Err(err) = res {
            let _ = fs::remove_file(&out_path);
            return Err(err);
        }
        produced.push(out_path);
    }

    send_progress(1.0, "Export complete.".to_string());
    Ok(produced)
}

// ---------------------------------------------------------------------------
// Native Single-Pass Lossless Stream Copy (with Multi-Clip Stitching)
// ---------------------------------------------------------------------------

struct CopyStreamMap {
    out_idx: usize,
    in_tb: (i64, i64),
    out_tb: (i64, i64),
    is_video: bool,
    is_subtitle: bool,
    fixer: PacketTimestampFixer,
}

fn run_native_copy_file(
    input_path: &Path,
    output_path: &Path,
    ranges: &[(f64, f64)],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let mut input = InputCtx::open(input_path)?;
    let mut out_ctx = OutputCtx::create(output_path)?;
    out_ctx.set_metadata("ENCODED_BY", "VMAX Cut v3");

    let mut stream_map: HashMap<i32, CopyStreamMap> = HashMap::new();
    let mut primary_video_idx: Option<i32> = None;

    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        let par = unsafe { (*st).codecpar };
        if unsafe { (*par).codec_type } == ffi::AVMEDIA_TYPE_VIDEO {
            let out_idx = out_ctx.new_stream_from_template(st, None)?;
            let tb = unsafe { (*st).time_base };
            if primary_video_idx.is_none() {
                primary_video_idx = Some(i as i32);
            }
            stream_map.insert(
                i as i32,
                CopyStreamMap {
                    out_idx,
                    in_tb: (tb.num as i64, tb.den as i64),
                    out_tb: (tb.num as i64, tb.den as i64),
                    is_video: true,
                    is_subtitle: false,
                    fixer: PacketTimestampFixer::default(),
                },
            );
        }
    }

    for (i, t) in selected_audio.iter().enumerate() {
        if t.stream_index >= input.nb_streams() {
            continue;
        }
        let st = unsafe { input.stream(t.stream_index) };
        let tb = unsafe { (*st).time_base };
        let disp = if i == 0 {
            ffi::AV_DISPOSITION_DEFAULT as i32
        } else {
            0
        };
        let out_idx = out_ctx.new_stream_from_template(st, Some(disp))?;
        stream_map.insert(
            t.stream_index as i32,
            CopyStreamMap {
                out_idx,
                in_tb: (tb.num as i64, tb.den as i64),
                out_tb: (tb.num as i64, tb.den as i64),
                is_video: false,
                is_subtitle: false,
                fixer: PacketTimestampFixer::default(),
            },
        );
    }

    for (i, t) in selected_subs.iter().enumerate() {
        if t.stream_index >= input.nb_streams() {
            continue;
        }
        let st = unsafe { input.stream(t.stream_index) };
        let tb = unsafe { (*st).time_base };
        let disp = if i == 0 {
            ffi::AV_DISPOSITION_DEFAULT as i32
        } else {
            0
        };
        let out_idx = out_ctx.new_stream_from_template(st, Some(disp))?;
        stream_map.insert(
            t.stream_index as i32,
            CopyStreamMap {
                out_idx,
                in_tb: (tb.num as i64, tb.den as i64),
                out_tb: (tb.num as i64, tb.den as i64),
                is_video: false,
                is_subtitle: true,
                fixer: PacketTimestampFixer::default(),
            },
        );
    }

    out_ctx.write_header()?;
    for m in stream_map.values_mut() {
        let out_st = unsafe { out_ctx.stream(m.out_idx) };
        let tb = unsafe { (*out_st).time_base };
        if tb.num > 0 && tb.den > 0 {
            m.out_tb = (tb.num as i64, tb.den as i64);
        }
    }

    let mut pkt = AvPkt::new()?;
    let mut output_offset_sec = 0.0f64;
    let total_dur: f64 = ranges
        .iter()
        .map(|(s, e)| (e - s).max(0.01))
        .sum::<f64>()
        .max(0.01);

    for (seg_idx, &(start_sec, end_sec)) in ranges.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".to_string());
        }
        on_progress(
            (output_offset_sec / total_dur) as f32,
            format!("Copying clip {} of {}...", seg_idx + 1, ranges.len()),
        );

        let seek_ts = (start_sec * (ffi::AV_TIME_BASE as f64)) as i64;
        let _ = input.seek_stream(-1, seek_ts.max(0));

        let mut video_started = primary_video_idx.is_none();
        let mut video_done = false;
        let mut actual_seg_start: Option<f64> = None;
        let mut pkt_count = 0usize;

        while input.read_packet(&mut pkt)? {
            pkt_count += 1;
            if pkt_count.is_multiple_of(1024) && cancel.load(Ordering::Acquire) {
                return Err("Export canceled.".to_string());
            }

            let st_idx = pkt.stream_index();
            let Some(m) = stream_map.get_mut(&st_idx) else {
                continue;
            };
            let Some(orig_pts) = pkt.pts().or_else(|| pkt.dts()) else {
                continue;
            };
            let pts_sec = (orig_pts as f64) * (m.in_tb.0 as f64) / (m.in_tb.1.max(1) as f64);

            if !video_started {
                if m.is_video && pkt.is_keyframe() && pts_sec >= start_sec - 15.0 {
                    video_started = true;
                    actual_seg_start = Some(pts_sec);
                } else {
                    continue;
                }
            }

            let seg_origin = actual_seg_start.unwrap_or(start_sec);
            if pts_sec < seg_origin - 0.05 {
                continue;
            }
            if pts_sec >= end_sec {
                if m.is_video {
                    video_done = true;
                }
                continue;
            }

            // Once video is done, allow audio/subs up to end_sec to finish, then break once demuxer passes end_sec + 0.5s
            if video_done && pts_sec > end_sec + 0.5 {
                break;
            }

            let mut out_pkt = pkt.clone_clean()?;
            let origin_ticks = seconds_to_ticks(secs_to_ratio(seg_origin), m.in_tb.0, m.in_tb.1);
            let out_offset_ratio = secs_to_ratio(output_offset_sec);

            let new_pts =
                rescale_offset_ts(orig_pts, origin_ticks, m.in_tb, m.out_tb, out_offset_ratio);
            let orig_dts = pkt.dts().unwrap_or(orig_pts);
            let new_dts =
                rescale_offset_ts(orig_dts, origin_ticks, m.in_tb, m.out_tb, out_offset_ratio);

            let mut out_dur = if m.is_subtitle {
                let end_ticks = seconds_to_ticks(secs_to_ratio(end_sec), m.in_tb.0, m.in_tb.1);
                clamp_subtitle_duration(orig_pts, pkt.duration(), end_ticks)
            } else {
                pkt.duration()
            };
            if out_dur > 0 && m.in_tb != m.out_tb {
                let dur_sec = pts_to_seconds(out_dur, m.in_tb.0, m.in_tb.1);
                out_dur = seconds_to_ticks(dur_sec, m.out_tb.0, m.out_tb.1).max(1);
            }

            let (fixed_pts, fixed_dts, fixed_dur) = if m.is_subtitle {
                m.fixer.fix_subtitle(Some(new_pts), Some(new_dts), out_dur)
            } else {
                m.fixer.fix(Some(new_pts), Some(new_dts), out_dur)
            };
            out_pkt.set_stream_index(m.out_idx as i32);
            out_pkt.set_pts(fixed_pts);
            out_pkt.set_dts(Some(fixed_dts));
            out_pkt.set_duration(fixed_dur);
            out_ctx.write_packet(&mut out_pkt)?;
        }

        let seg_actual_dur = (end_sec - actual_seg_start.unwrap_or(start_sec)).max(0.01);
        output_offset_sec += seg_actual_dur;
    }

    out_ctx.write_trailer()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Native Single-Pass Transcode (`ReEncode` H.264/AAC & `Ffv1` FFV1/FLAC)
// ---------------------------------------------------------------------------

struct AudioTranscoder {
    in_stream_idx: usize,
    out_stream_idx: usize,
    in_tb: f64,
    decoder: CodecCtx,
    encoder: CodecCtx,
    swr: *mut ffi::SwrContext,
    fifo: *mut ffi::AVAudioFifo,
    next_pts: i64,
    out_channels: i32,
    out_sample_fmt: ffi::AVSampleFormat,
    out_sample_rate: i32,
    frame_size: i32,
    seg_start_sec: f64,
    seg_end_sec: f64,
    seg_target_samples: usize,
    seg_samples_pushed: usize,
}

impl AudioTranscoder {
    fn new(
        in_st: *mut ffi::AVStream,
        in_stream_idx: usize,
        out_ctx: &mut OutputCtx,
        lossless_flac: bool,
        is_default: bool,
    ) -> Result<Self, String> {
        let decoder = CodecCtx::open_decoder_for_stream(in_st)?;
        let enc_name = if lossless_flac { "flac" } else { "aac" };
        let c_enc = CString::new(enc_name).unwrap();
        let enc_codec = unsafe { ffi::avcodec_find_encoder_by_name(c_enc.as_ptr()) };
        if enc_codec.is_null() {
            return Err(format!("FFmpeg audio encoder '{enc_name}' not found."));
        }
        let mut encoder = CodecCtx::alloc(enc_codec)?;
        let out_sample_fmt = if lossless_flac {
            ffi::AV_SAMPLE_FMT_S16
        } else {
            ffi::AV_SAMPLE_FMT_FLTP
        };
        let in_rate = unsafe { (*decoder.ptr).sample_rate };
        let out_sample_rate = if in_rate > 0 { in_rate } else { 48_000 };

        unsafe {
            let in_ch = (*decoder.ptr).ch_layout.nb_channels;
            if in_ch > 0 {
                ffi::av_channel_layout_copy(
                    &mut (*encoder.ptr).ch_layout,
                    &(*decoder.ptr).ch_layout,
                );
            } else {
                ffi::av_channel_layout_default(&mut (*encoder.ptr).ch_layout, 2);
            }
            (*encoder.ptr).sample_rate = out_sample_rate;
            (*encoder.ptr).sample_fmt = out_sample_fmt;
            (*encoder.ptr).time_base = ffi::AVRational {
                num: 1,
                den: out_sample_rate,
            };
            if !lossless_flac {
                (*encoder.ptr).bit_rate = 192_000;
            }
            if out_ctx.needs_global_header() {
                (*encoder.ptr).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
        }
        encoder.open(enc_codec, &[])?;

        let disp = if is_default {
            ffi::AV_DISPOSITION_DEFAULT as i32
        } else {
            0
        };
        let out_stream_idx = out_ctx.new_stream_from_encoder(&encoder, Some(in_st), Some(disp))?;

        let mut swr: *mut ffi::SwrContext = ptr::null_mut();
        let swr_ret = unsafe {
            ffi::swr_alloc_set_opts2(
                &mut swr,
                &(*encoder.ptr).ch_layout,
                out_sample_fmt,
                out_sample_rate,
                &(*decoder.ptr).ch_layout,
                (*decoder.ptr).sample_fmt,
                out_sample_rate,
                0,
                ptr::null_mut(),
            )
        };
        if swr_ret < 0 || swr.is_null() {
            return Err(ff_err(
                swr_ret,
                "swr_alloc_set_opts2 failed for audio export",
            ));
        }
        let init_ret = unsafe { ffi::swr_init(swr) };
        if init_ret < 0 {
            unsafe { ffi::swr_free(&mut swr) };
            return Err(ff_err(init_ret, "swr_init failed for audio export"));
        }

        let out_channels = unsafe { (*encoder.ptr).ch_layout.nb_channels.max(1) };
        let enc_fs = unsafe { (*encoder.ptr).frame_size };
        let frame_size = if enc_fs > 0 { enc_fs } else { 1024 };
        let fifo =
            unsafe { ffi::av_audio_fifo_alloc(out_sample_fmt, out_channels, frame_size * 4) };
        if fifo.is_null() {
            unsafe { ffi::swr_free(&mut swr) };
            return Err("av_audio_fifo_alloc failed.".to_string());
        }

        Ok(Self {
            in_stream_idx,
            out_stream_idx,
            in_tb: av_rational_to_f64(unsafe { (*in_st).time_base }),
            decoder,
            encoder,
            swr,
            fifo,
            next_pts: 0,
            out_channels,
            out_sample_fmt,
            out_sample_rate,
            frame_size,
            seg_start_sec: 0.0,
            seg_end_sec: 0.0,
            seg_target_samples: 0,
            seg_samples_pushed: 0,
        })
    }

    fn start_segment(&mut self, start_sec: f64, end_sec: f64, output_offset_sec: f64) {
        self.seg_start_sec = start_sec;
        self.seg_end_sec = end_sec;
        self.seg_target_samples =
            ((end_sec - start_sec).max(0.0) * (self.out_sample_rate as f64)).round() as usize;
        self.seg_samples_pushed = 0;
        let expected_pts = (output_offset_sec * (self.out_sample_rate as f64)).round() as i64;
        if self.next_pts < expected_pts {
            self.next_pts = expected_pts;
        }
    }

    fn push_decoded_frame(&mut self, frm: &AvFrm, out_ctx: &mut OutputCtx) -> Result<(), String> {
        let in_samples = unsafe { (*frm.ptr).nb_samples };
        if in_samples <= 0 || self.seg_samples_pushed >= self.seg_target_samples {
            return Ok(());
        }

        let Some(frm_pts) = frm.pts() else {
            return Ok(());
        };
        let f_start = (frm_pts as f64) * self.in_tb;
        let f_dur = (in_samples as f64) / (self.out_sample_rate as f64);
        let f_end = f_start + f_dur;

        // Discard frames completely outside segment range
        if f_end <= self.seg_start_sec || f_start >= self.seg_end_sec {
            return Ok(());
        }

        let trim_lead = if f_start < self.seg_start_sec {
            ((self.seg_start_sec - f_start) * (self.out_sample_rate as f64)).round() as usize
        } else {
            0
        }
        .min(in_samples as usize);

        let max_out = unsafe { ffi::swr_get_out_samples(self.swr, in_samples) }.max(0);
        if max_out == 0 {
            return Ok(());
        }

        let mut dst_data: *mut *mut u8 = ptr::null_mut();
        let mut dst_linesize = 0i32;
        let alloc_ret = unsafe {
            ffi::av_samples_alloc_array_and_samples(
                &mut dst_data,
                &mut dst_linesize,
                self.out_channels,
                max_out,
                self.out_sample_fmt,
                0,
            )
        };
        if alloc_ret < 0 || dst_data.is_null() {
            return Err(ff_err(
                alloc_ret,
                "av_samples_alloc_array_and_samples failed",
            ));
        }

        let converted = unsafe {
            ffi::swr_convert(
                self.swr,
                dst_data,
                max_out,
                (*frm.ptr).extended_data as *mut *const u8,
                in_samples,
            )
        };
        if converted > 0 {
            unsafe {
                let cur = ffi::av_audio_fifo_size(self.fifo);
                if ffi::av_audio_fifo_realloc(self.fifo, cur + converted) >= 0 {
                    ffi::av_audio_fifo_write(self.fifo, dst_data as *mut *mut c_void, converted);
                }
            }
        }
        unsafe {
            ffi::av_freep(dst_data as *mut c_void);
            ffi::av_freep(&mut dst_data as *mut _ as *mut c_void);
        }

        if converted > 0 {
            // Discard leading samples that fell before seg_start_sec
            if trim_lead > 0 {
                let to_drain = (trim_lead as i32).min(converted);
                unsafe { ffi::av_audio_fifo_drain(self.fifo, to_drain) };
            }
            let valid_added = (converted as usize).saturating_sub(trim_lead);
            let remaining_needed = self
                .seg_target_samples
                .saturating_sub(self.seg_samples_pushed);
            if valid_added > remaining_needed {
                let excess = (valid_added - remaining_needed) as i32;
                // Drain excess trailing samples that fall beyond seg_end_sec
                unsafe { ffi::av_audio_fifo_drain(self.fifo, excess) };
                self.seg_samples_pushed += remaining_needed;
            } else {
                self.seg_samples_pushed += valid_added;
            }
        }

        self.drain_fifo(out_ctx, false)
    }

    fn end_segment(&mut self, out_ctx: &mut OutputCtx) -> Result<(), String> {
        let shortfall = self
            .seg_target_samples
            .saturating_sub(self.seg_samples_pushed);
        if shortfall > 0 {
            let mut silence_data: *mut *mut u8 = ptr::null_mut();
            let mut silence_linesize = 0i32;
            let alloc_ret = unsafe {
                ffi::av_samples_alloc_array_and_samples(
                    &mut silence_data,
                    &mut silence_linesize,
                    self.out_channels,
                    shortfall as i32,
                    self.out_sample_fmt,
                    0,
                )
            };
            if alloc_ret >= 0 && !silence_data.is_null() {
                unsafe {
                    ffi::av_samples_set_silence(
                        silence_data,
                        0,
                        shortfall as i32,
                        self.out_channels,
                        self.out_sample_fmt,
                    );
                    let cur = ffi::av_audio_fifo_size(self.fifo);
                    if ffi::av_audio_fifo_realloc(self.fifo, cur + shortfall as i32) >= 0 {
                        ffi::av_audio_fifo_write(
                            self.fifo,
                            silence_data as *mut *mut c_void,
                            shortfall as i32,
                        );
                    }
                    ffi::av_freep(silence_data as *mut c_void);
                    ffi::av_freep(&mut silence_data as *mut _ as *mut c_void);
                }
                self.seg_samples_pushed += shortfall;
            }
        }
        self.drain_fifo(out_ctx, false)
    }

    fn drain_fifo(&mut self, out_ctx: &mut OutputCtx, flush_partial: bool) -> Result<(), String> {
        loop {
            let avail = unsafe { ffi::av_audio_fifo_size(self.fifo) };
            if avail < self.frame_size && (!flush_partial || avail == 0) {
                break;
            }
            let chunk = avail.min(self.frame_size);
            let out_frm = AvFrm::new()?;
            unsafe {
                (*out_frm.ptr).nb_samples = chunk;
                ffi::av_channel_layout_copy(
                    &mut (*out_frm.ptr).ch_layout,
                    &(*self.encoder.ptr).ch_layout,
                );
                (*out_frm.ptr).format = self.out_sample_fmt as i32;
                (*out_frm.ptr).sample_rate = self.out_sample_rate;
                let buf_ret = ffi::av_frame_get_buffer(out_frm.ptr, 0);
                if buf_ret < 0 {
                    return Err(ff_err(buf_ret, "av_frame_get_buffer (audio) failed"));
                }
                ffi::av_audio_fifo_read(
                    self.fifo,
                    (*out_frm.ptr).data.as_mut_ptr() as *mut *mut c_void,
                    chunk,
                );
                (*out_frm.ptr).pts = self.next_pts;
            }
            self.next_pts += chunk as i64;
            let mut send_ret = unsafe { ffi::avcodec_send_frame(self.encoder.ptr, out_frm.ptr) };
            if is_eagain(send_ret) {
                write_encoded_packets(&mut self.encoder, self.out_stream_idx, out_ctx)?;
                send_ret = unsafe { ffi::avcodec_send_frame(self.encoder.ptr, out_frm.ptr) };
            }
            if send_ret < 0 {
                return Err(ff_err(send_ret, "avcodec_send_frame (audio) failed"));
            }
            write_encoded_packets(&mut self.encoder, self.out_stream_idx, out_ctx)?;
        }
        Ok(())
    }

    fn finish(&mut self, out_ctx: &mut OutputCtx) -> Result<(), String> {
        self.drain_fifo(out_ctx, false)?;
        let avail = unsafe { ffi::av_audio_fifo_size(self.fifo) };
        if avail > 0 {
            let out_frm = AvFrm::new()?;
            unsafe {
                (*out_frm.ptr).nb_samples = self.frame_size;
                ffi::av_channel_layout_copy(
                    &mut (*out_frm.ptr).ch_layout,
                    &(*self.encoder.ptr).ch_layout,
                );
                (*out_frm.ptr).format = self.out_sample_fmt as i32;
                (*out_frm.ptr).sample_rate = self.out_sample_rate;
                let buf_ret = ffi::av_frame_get_buffer(out_frm.ptr, 0);
                if buf_ret >= 0 {
                    let chunk = avail.min(self.frame_size);
                    ffi::av_audio_fifo_read(
                        self.fifo,
                        (*out_frm.ptr).data.as_mut_ptr() as *mut *mut c_void,
                        chunk,
                    );
                    if chunk < self.frame_size {
                        ffi::av_samples_set_silence(
                            (*out_frm.ptr).extended_data,
                            chunk,
                            self.frame_size - chunk,
                            self.out_channels,
                            self.out_sample_fmt,
                        );
                    }
                    (*out_frm.ptr).pts = self.next_pts;
                    self.next_pts += self.frame_size as i64;
                    let _ = ffi::avcodec_send_frame(self.encoder.ptr, out_frm.ptr);
                    write_encoded_packets(&mut self.encoder, self.out_stream_idx, out_ctx)?;
                }
            }
        }
        let _ = unsafe { ffi::avcodec_send_frame(self.encoder.ptr, ptr::null()) };
        write_encoded_packets(&mut self.encoder, self.out_stream_idx, out_ctx)
    }
}

impl Drop for AudioTranscoder {
    fn drop(&mut self) {
        unsafe {
            if !self.fifo.is_null() {
                ffi::av_audio_fifo_free(self.fifo);
            }
            if !self.swr.is_null() {
                ffi::swr_free(&mut self.swr);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_native_transcode_file(
    input_path: &Path,
    output_path: &Path,
    ranges: &[(f64, f64)],
    mode: ExportMode,
    video_encoder: VideoEncoder,
    crf: u8,
    crop_rect: Option<CropRect>,
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<(), String> {
    let mut input = InputCtx::open(input_path)?;
    let mut out_ctx = OutputCtx::create(output_path)?;
    out_ctx.set_metadata("ENCODED_BY", "VMAX Cut v3");

    // 1. Primary video stream + decoder + encoder
    let mut video_in_idx = None;
    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        if unsafe { (*(*st).codecpar).codec_type } == ffi::AVMEDIA_TYPE_VIDEO {
            video_in_idx = Some(i);
            break;
        }
    }
    let video_in_idx =
        video_in_idx.ok_or_else(|| "Input media has no video stream.".to_string())?;
    let v_in_st = unsafe { input.stream(video_in_idx) };
    let v_in_tb = av_rational_to_f64(unsafe { (*v_in_st).time_base });
    let mut v_decoder = CodecCtx::open_decoder_for_stream(v_in_st)?;

    let src_w = unsafe { (*v_decoder.ptr).width };
    let src_h = unsafe { (*v_decoder.ptr).height };
    let (out_w, out_h) = match crop_rect {
        Some(c) if c.w > 0 && c.h > 0 && c.x + c.w <= src_w as u32 && c.y + c.h <= src_h as u32 => {
            (c.w as i32, c.h as i32)
        }
        _ => (src_w, src_h),
    };

    let (enc_name, enc_opts) = build_video_encoder_spec(mode, video_encoder, crf);
    let c_enc_name = CString::new(enc_name).unwrap();
    let v_enc_codec = unsafe { ffi::avcodec_find_encoder_by_name(c_enc_name.as_ptr()) };
    if v_enc_codec.is_null() {
        return Err(format!("FFmpeg video encoder '{enc_name}' not available."));
    }
    let guessed_rate = unsafe { ffi::av_guess_frame_rate(input.ptr, v_in_st, ptr::null_mut()) };
    let enc_tb = ffi::AVRational {
        num: 1,
        den: 90_000,
    };
    let enc_pix_fmt = if video_encoder == VideoEncoder::H264Qsv {
        ffi::AV_PIX_FMT_NV12
    } else {
        ffi::AV_PIX_FMT_YUV420P
    };
    let opt_refs: Vec<(&str, &str)> = enc_opts
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let needs_global_hdr = out_ctx.needs_global_header();

    let create_video_encoder = || -> Result<CodecCtx, String> {
        let mut enc = CodecCtx::alloc(v_enc_codec)?;
        unsafe {
            (*enc.ptr).width = out_w;
            (*enc.ptr).height = out_h;
            (*enc.ptr).pix_fmt = enc_pix_fmt;
            (*enc.ptr).time_base = enc_tb;
            if guessed_rate.num > 0 && guessed_rate.den > 0 {
                (*enc.ptr).framerate = guessed_rate;
            }
            if mode == ExportMode::Ffv1 {
                (*enc.ptr).gop_size = 1;
            }
            (*enc.ptr).thread_type = ffi::FF_THREAD_FRAME as i32;
            if needs_global_hdr {
                (*enc.ptr).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
        }
        enc.open(v_enc_codec, &opt_refs)?;
        Ok(enc)
    };

    let mut v_encoder = create_video_encoder()?;
    let v_out_idx = out_ctx.new_stream_from_encoder(&v_encoder, Some(v_in_st), None)?;

    // 2. Audio transcoders (AAC 192k for ReEncode, lossless FLAC for FFV1)
    let lossless_audio = mode == ExportMode::Ffv1;
    let mut audio_map: HashMap<i32, AudioTranscoder> = HashMap::new();
    for (i, t) in selected_audio.iter().enumerate() {
        if t.stream_index >= input.nb_streams() {
            continue;
        }
        let in_st = unsafe { input.stream(t.stream_index) };
        let at = AudioTranscoder::new(in_st, t.stream_index, &mut out_ctx, lossless_audio, i == 0)?;
        audio_map.insert(t.stream_index as i32, at);
    }

    // 3. Subtitles (MKV FFV1 copies all selected; MP4 ReEncode copies mov_text-compatible streams)
    let mut sub_map: HashMap<i32, CopyStreamMap> = HashMap::new();
    for (i, t) in selected_subs.iter().enumerate() {
        if t.stream_index >= input.nb_streams() {
            continue;
        }
        if mode == ExportMode::ReEncode && !t.codec_name.eq_ignore_ascii_case("mov_text") {
            continue;
        }
        let in_st = unsafe { input.stream(t.stream_index) };
        let tb = unsafe { (*in_st).time_base };
        let disp = if i == 0 {
            ffi::AV_DISPOSITION_DEFAULT as i32
        } else {
            0
        };
        let out_idx = out_ctx.new_stream_from_template(in_st, Some(disp))?;
        sub_map.insert(
            t.stream_index as i32,
            CopyStreamMap {
                out_idx,
                in_tb: (tb.num as i64, tb.den as i64),
                out_tb: (tb.num as i64, tb.den as i64),
                is_video: false,
                is_subtitle: true,
                fixer: PacketTimestampFixer::default(),
            },
        );
    }

    out_ctx.write_header()?;
    for sm in sub_map.values_mut() {
        let out_st = unsafe { out_ctx.stream(sm.out_idx) };
        let tb = unsafe { (*out_st).time_base };
        if tb.num > 0 && tb.den > 0 {
            sm.out_tb = (tb.num as i64, tb.den as i64);
        }
    }

    let mut pkt = AvPkt::new()?;
    let mut frm = AvFrm::new()?;
    let mut output_offset_sec = 0.0f64;
    let mut last_v_pts: i64 = -1;
    let total_dur: f64 = ranges
        .iter()
        .map(|(s, e)| (e - s).max(0.01))
        .sum::<f64>()
        .max(0.01);

    for (seg_idx, &(start_sec, end_sec)) in ranges.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export canceled.".to_string());
        }

        // Seek slightly before start_sec so keyframe priming reaches frame-exact start_sec
        let seek_sec = (start_sec - 1.5).max(0.0);
        let seek_ts = (seek_sec * (ffi::AV_TIME_BASE as f64)) as i64;
        let _ = input.seek_stream(-1, seek_ts);
        v_decoder.flush_buffers();
        for at in audio_map.values_mut() {
            at.decoder.flush_buffers();
            at.start_segment(start_sec, end_sec, output_offset_sec);
        }

        let mut video_done = false;
        let mut is_first_seg_frame = true;
        let mut pkt_seen = 0usize;

        while input.read_packet(&mut pkt)? {
            pkt_seen += 1;
            if pkt_seen.is_multiple_of(512) && cancel.load(Ordering::Acquire) {
                return Err("Export canceled.".to_string());
            }

            let st_idx = pkt.stream_index();
            if st_idx as usize == video_in_idx {
                if video_done {
                    continue;
                }
                let send_ret = unsafe { ffi::avcodec_send_packet(v_decoder.ptr, pkt.ptr) };
                if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
                    continue;
                }
                loop {
                    frm.unref();
                    let r = unsafe { ffi::avcodec_receive_frame(v_decoder.ptr, frm.ptr) };
                    if is_eagain(r) || r == ffi::AVERROR_EOF || r < 0 {
                        break;
                    }
                    let Some(f_pts) = frm.pts() else {
                        continue;
                    };
                    let f_sec = (f_pts as f64) * v_in_tb;
                    if f_sec < start_sec - 0.001 {
                        continue;
                    }
                    if f_sec >= end_sec {
                        video_done = true;
                        break;
                    }

                    let rel_sec = (f_sec - start_sec).max(0.0) + output_offset_sec;
                    let mut out_pts = (rel_sec * 90_000.0).round() as i64;
                    if out_pts <= last_v_pts {
                        out_pts = last_v_pts + 1;
                    }
                    last_v_pts = out_pts;

                    let mut yuv_frm = convert_and_crop_to_yuv420p(&frm, crop_rect, out_w, out_h)?;
                    let enc_frm = if enc_pix_fmt == ffi::AV_PIX_FMT_NV12 {
                        let mut nv12 = convert_yuv420p_to_nv12(&yuv_frm)?;
                        nv12.set_pts(out_pts);
                        if is_first_seg_frame {
                            nv12.set_pict_type_i();
                        } else {
                            nv12.set_pict_type_none();
                        }
                        nv12
                    } else {
                        yuv_frm.set_pts(out_pts);
                        if is_first_seg_frame {
                            yuv_frm.set_pict_type_i();
                        } else {
                            yuv_frm.set_pict_type_none();
                        }
                        yuv_frm
                    };
                    is_first_seg_frame = false;
                    let mut enc_ret =
                        unsafe { ffi::avcodec_send_frame(v_encoder.ptr, enc_frm.ptr) };
                    if is_eagain(enc_ret) {
                        write_encoded_packets(&mut v_encoder, v_out_idx, &mut out_ctx)?;
                        enc_ret = unsafe { ffi::avcodec_send_frame(v_encoder.ptr, enc_frm.ptr) };
                    }
                    if enc_ret < 0 {
                        return Err(ff_err(enc_ret, "avcodec_send_frame (video) failed"));
                    }
                    write_encoded_packets(&mut v_encoder, v_out_idx, &mut out_ctx)?;

                    let frac = (rel_sec / total_dur).clamp(0.0, 0.99) as f32;
                    on_progress(
                        frac,
                        format!("Encoding clip {} of {}...", seg_idx + 1, ranges.len()),
                    );
                }
            } else if let Some(at) = audio_map.get_mut(&st_idx) {
                let send_ret = unsafe { ffi::avcodec_send_packet(at.decoder.ptr, pkt.ptr) };
                if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
                    continue;
                }
                loop {
                    frm.unref();
                    let r = unsafe { ffi::avcodec_receive_frame(at.decoder.ptr, frm.ptr) };
                    if is_eagain(r) || r == ffi::AVERROR_EOF || r < 0 {
                        break;
                    }
                    at.push_decoded_frame(&frm, &mut out_ctx)?;
                }
            } else if let Some(sm) = sub_map.get_mut(&st_idx) {
                let Some(orig_pts) = pkt.pts() else {
                    continue;
                };
                let pts_sec = (orig_pts as f64) * (sm.in_tb.0 as f64) / (sm.in_tb.1.max(1) as f64);
                if pts_sec < start_sec || pts_sec >= end_sec {
                    continue;
                }
                let mut out_pkt = pkt.clone_clean()?;
                let origin_ticks =
                    seconds_to_ticks(secs_to_ratio(start_sec), sm.in_tb.0, sm.in_tb.1);
                let new_pts = rescale_offset_ts(
                    orig_pts,
                    origin_ticks,
                    sm.in_tb,
                    sm.out_tb,
                    secs_to_ratio(output_offset_sec),
                );
                let end_ticks = seconds_to_ticks(secs_to_ratio(end_sec), sm.in_tb.0, sm.in_tb.1);
                let mut out_dur = clamp_subtitle_duration(orig_pts, pkt.duration(), end_ticks);
                if out_dur > 0 && sm.in_tb != sm.out_tb {
                    let dur_sec = pts_to_seconds(out_dur, sm.in_tb.0, sm.in_tb.1);
                    out_dur = seconds_to_ticks(dur_sec, sm.out_tb.0, sm.out_tb.1).max(1);
                }
                let (fixed_pts, fixed_dts, fixed_dur) =
                    sm.fixer.fix_subtitle(Some(new_pts), Some(new_pts), out_dur);
                out_pkt.set_stream_index(sm.out_idx as i32);
                out_pkt.set_pts(fixed_pts);
                out_pkt.set_dts(Some(fixed_dts));
                out_pkt.set_duration(fixed_dur);
                out_ctx.write_packet(&mut out_pkt)?;
            }

            // Stop scanning once past end_sec + 1s buffer for audio catch-up
            if video_done
                && let Some(p_pts) = pkt.pts()
                && st_idx >= 0
                && (st_idx as usize) < input.nb_streams()
            {
                let st = unsafe { input.stream(st_idx as usize) };
                let p_sec = (p_pts as f64) * av_rational_to_f64(unsafe { (*st).time_base });
                if p_sec > end_sec + 0.5 {
                    break;
                }
            }
        }

        // Flush all delayed B-frames and lookahead for this segment to disk
        let _ = unsafe { ffi::avcodec_send_frame(v_encoder.ptr, ptr::null()) };
        write_encoded_packets(&mut v_encoder, v_out_idx, &mut out_ctx)?;

        // Ensure audio transcoders meet exact sample target for this segment
        for at in audio_map.values_mut() {
            at.end_segment(&mut out_ctx)?;
        }

        // If there are more segments to transcode, recreate a fresh encoder so that the next
        // segment starts with a clean closed GOP beginning with an IDR keyframe and has zero
        // cross-clip lookahead/B-frame leakage.
        if seg_idx + 1 < ranges.len() {
            v_encoder = create_video_encoder()?;
        }

        output_offset_sec += (end_sec - start_sec).max(0.01);
    }

    // Audio encoders flush and finish
    for at in audio_map.values_mut() {
        at.finish(&mut out_ctx)?;
    }
    let _ = audio_map.values().map(|a| a.in_stream_idx).count();

    out_ctx.write_trailer()?;
    Ok(())
}

fn build_video_encoder_spec(
    mode: ExportMode,
    encoder: VideoEncoder,
    crf: u8,
) -> (&'static str, Vec<(String, String)>) {
    if mode == ExportMode::Ffv1 {
        return ("ffv1", vec![("level".to_string(), "3".to_string())]);
    }
    let name = encoder.ffmpeg_name();
    let opts = match encoder {
        VideoEncoder::Libx264 => vec![
            ("crf".to_string(), crf.to_string()),
            ("preset".to_string(), "medium".to_string()),
        ],
        VideoEncoder::H264Nvenc => vec![
            ("rc".to_string(), "vbr".to_string()),
            ("cq".to_string(), crf.to_string()),
            ("preset".to_string(), "p5".to_string()),
        ],
        VideoEncoder::H264Qsv => vec![("global_quality".to_string(), crf.to_string())],
        VideoEncoder::H264Vaapi => vec![("qp".to_string(), crf.to_string())],
        VideoEncoder::H264VideoToolbox => {
            let q = (100u8.saturating_sub(crf.saturating_mul(2))).clamp(30, 90);
            vec![("q:v".to_string(), q.to_string())]
        }
    };
    (name, opts)
}

fn write_encoded_packets(
    enc: &mut CodecCtx,
    out_stream_idx: usize,
    out_ctx: &mut OutputCtx,
) -> Result<(), String> {
    let enc_tb = unsafe { (*enc.ptr).time_base };
    let out_tb = unsafe { (*out_ctx.stream(out_stream_idx)).time_base };
    for mut pkt in enc.drain_packets()? {
        unsafe { ffi::av_packet_rescale_ts(pkt.ptr, enc_tb, out_tb) };
        pkt.set_stream_index(out_stream_idx as i32);
        out_ctx.write_packet(&mut pkt)?;
    }
    Ok(())
}

/// Convert any decoded frame to `YUV420P` and optionally crop `(x, y, w, h)` cleanly in memory.
fn convert_and_crop_to_yuv420p(
    src: &AvFrm,
    crop: Option<CropRect>,
    out_w: i32,
    out_h: i32,
) -> Result<AvFrm, String> {
    let src_w = src.width();
    let src_h = src.height();
    let src_fmt = unsafe { std::mem::transmute::<i32, ffi::AVPixelFormat>((*src.ptr).format) };

    // First ensure we have a full-size YUV420P frame
    let full_yuv = if src_fmt == ffi::AV_PIX_FMT_YUV420P {
        let cloned = unsafe { ffi::av_frame_clone(src.ptr) };
        if cloned.is_null() {
            return Err("av_frame_clone failed.".to_string());
        }
        AvFrm { ptr: cloned }
    } else {
        let sws = unsafe {
            ffi::sws_getContext(
                src_w,
                src_h,
                src_fmt,
                src_w,
                src_h,
                ffi::AV_PIX_FMT_YUV420P,
                ffi::SWS_BILINEAR as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if sws.is_null() {
            return Err("sws_getContext failed converting to YUV420P.".to_string());
        }
        let dst = AvFrm::new()?;
        unsafe {
            (*dst.ptr).format = ffi::AV_PIX_FMT_YUV420P as i32;
            (*dst.ptr).width = src_w;
            (*dst.ptr).height = src_h;
            let buf_ret = ffi::av_frame_get_buffer(dst.ptr, 0);
            if buf_ret < 0 {
                ffi::sws_freeContext(sws);
                return Err(ff_err(buf_ret, "av_frame_get_buffer (yuv420p) failed"));
            }
            ffi::sws_scale(
                sws,
                (*src.ptr).data.as_ptr() as *const *const u8,
                (*src.ptr).linesize.as_ptr(),
                0,
                src_h,
                (*dst.ptr).data.as_mut_ptr(),
                (*dst.ptr).linesize.as_mut_ptr(),
            );
            ffi::sws_freeContext(sws);
        }
        dst
    };

    let Some(c) = crop else {
        return Ok(full_yuv);
    };
    if c.x == 0 && c.y == 0 && out_w == src_w && out_h == src_h {
        return Ok(full_yuv);
    }

    let cx = (c.x & !1) as usize;
    let cy = (c.y & !1) as usize;
    let cw = (out_w as usize) & !1;
    let ch = (out_h as usize) & !1;

    let cropped = AvFrm::new()?;
    unsafe {
        (*cropped.ptr).format = ffi::AV_PIX_FMT_YUV420P as i32;
        (*cropped.ptr).width = cw as i32;
        (*cropped.ptr).height = ch as i32;
        let buf_ret = ffi::av_frame_get_buffer(cropped.ptr, 0);
        if buf_ret < 0 {
            return Err(ff_err(buf_ret, "av_frame_get_buffer (cropped) failed"));
        }
        // Copy Y plane
        let src_y = (*full_yuv.ptr).data[0];
        let src_ys = (*full_yuv.ptr).linesize[0] as usize;
        let dst_y = (*cropped.ptr).data[0];
        let dst_ys = (*cropped.ptr).linesize[0] as usize;
        for row in 0..ch {
            ptr::copy_nonoverlapping(
                src_y.add((cy + row) * src_ys + cx),
                dst_y.add(row * dst_ys),
                cw,
            );
        }
        // Copy U and V planes (half resolution)
        for plane in 1..=2 {
            let sp = (*full_yuv.ptr).data[plane];
            let ss = (*full_yuv.ptr).linesize[plane] as usize;
            let dp = (*cropped.ptr).data[plane];
            let ds = (*cropped.ptr).linesize[plane] as usize;
            for row in 0..(ch / 2) {
                ptr::copy_nonoverlapping(
                    sp.add((cy / 2 + row) * ss + (cx / 2)),
                    dp.add(row * ds),
                    cw / 2,
                );
            }
        }
    }
    Ok(cropped)
}

/// Convert a `YUV420P` frame to `NV12` (required by Intel QuickSync `h264_qsv` / `hevc_qsv` encoders).
fn convert_yuv420p_to_nv12(src: &AvFrm) -> Result<AvFrm, String> {
    let w = src.width();
    let h = src.height();
    let sws = unsafe {
        ffi::sws_getContext(
            w,
            h,
            ffi::AV_PIX_FMT_YUV420P,
            w,
            h,
            ffi::AV_PIX_FMT_NV12,
            ffi::SWS_BILINEAR as i32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    if sws.is_null() {
        return Err("sws_getContext failed converting to NV12.".to_string());
    }
    let dst = AvFrm::new()?;
    unsafe {
        (*dst.ptr).format = ffi::AV_PIX_FMT_NV12 as i32;
        (*dst.ptr).width = w;
        (*dst.ptr).height = h;
        let buf_ret = ffi::av_frame_get_buffer(dst.ptr, 0);
        if buf_ret < 0 {
            ffi::sws_freeContext(sws);
            return Err(ff_err(buf_ret, "av_frame_get_buffer (nv12) failed"));
        }
        ffi::sws_scale(
            sws,
            (*src.ptr).data.as_ptr() as *const *const u8,
            (*src.ptr).linesize.as_ptr(),
            0,
            h,
            (*dst.ptr).data.as_mut_ptr(),
            (*dst.ptr).linesize.as_mut_ptr(),
        );
        ffi::sws_freeContext(sws);
    }
    Ok(dst)
}

// ---------------------------------------------------------------------------
// Native In-Process Black-Bar `cropdetect` (matches FFmpeg `cropdetect=24:16:0`)
// ---------------------------------------------------------------------------

pub fn detect_black_bars_cancellable(
    video_path: &Path,
    duration: f64,
    cancel: &AtomicBool,
) -> Result<Option<CropRect>, String> {
    let mut input = InputCtx::open(video_path)?;
    let mut v_idx = None;
    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        if unsafe { (*(*st).codecpar).codec_type } == ffi::AVMEDIA_TYPE_VIDEO {
            v_idx = Some(i);
            break;
        }
    }
    let Some(v_idx) = v_idx else {
        return Ok(None);
    };

    let st = unsafe { input.stream(v_idx) };
    let decoder = CodecCtx::open_decoder_for_stream(st)?;
    let probe_start = (duration * 0.25).max(0.0);
    let seek_ts = (probe_start * (ffi::AV_TIME_BASE as f64)) as i64;
    let _ = input.seek_stream(-1, seek_ts);

    let mut pkt = AvPkt::new()?;
    let mut frm = AvFrm::new()?;
    let mut counts: HashMap<CropRect, usize> = HashMap::new();
    let mut sampled = 0usize;

    while sampled < 48 && input.read_packet(&mut pkt)? {
        if cancel.load(Ordering::Acquire) {
            return Err("Black-bar detection canceled.".to_string());
        }
        if pkt.stream_index() as usize != v_idx {
            continue;
        }
        let send_ret = unsafe { ffi::avcodec_send_packet(decoder.ptr, pkt.ptr) };
        if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
            continue;
        }
        loop {
            frm.unref();
            let r = unsafe { ffi::avcodec_receive_frame(decoder.ptr, frm.ptr) };
            if is_eagain(r) || r == ffi::AVERROR_EOF || r < 0 {
                break;
            }
            if let Ok(yuv) = convert_and_crop_to_yuv420p(&frm, None, frm.width(), frm.height()) {
                let w = yuv.width() as usize;
                let h = yuv.height() as usize;
                let y_ptr = unsafe { (*yuv.ptr).data[0] };
                let y_stride = unsafe { (*yuv.ptr).linesize[0] as usize };
                if let Some(rect) = measure_luma_crop(y_ptr, y_stride, w, h, 24, 16) {
                    *counts.entry(rect).or_insert(0) += 1;
                }
            }
            sampled += 1;
            if sampled >= 48 {
                break;
            }
        }
    }

    Ok(counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(rect, _)| rect))
}

fn measure_luma_crop(
    y_ptr: *const u8,
    stride: usize,
    w: usize,
    h: usize,
    limit: u8,
    round: usize,
) -> Option<CropRect> {
    if y_ptr.is_null() || w < 32 || h < 32 {
        return None;
    }
    let row_active = |row: usize| -> bool {
        let line = unsafe { std::slice::from_raw_parts(y_ptr.add(row * stride), w) };
        let sum: u64 = line.iter().map(|&b| u64::from(b)).sum();
        (sum / (w as u64)) > u64::from(limit)
    };
    let col_active = |col: usize, top: usize, bot: usize| -> bool {
        let mut sum = 0u64;
        let span = (bot - top + 1).max(1);
        for row in top..=bot {
            let v = unsafe { *y_ptr.add(row * stride + col) };
            sum += u64::from(v);
        }
        (sum / (span as u64)) > u64::from(limit)
    };

    let top = (0..h).find(|&r| row_active(r))?;
    let bot = (0..h).rev().find(|&r| row_active(r))?;
    if bot <= top {
        return None;
    }
    let left = (0..w).find(|&c| col_active(c, top, bot))?;
    let right = (0..w).rev().find(|&c| col_active(c, top, bot))?;
    if right <= left {
        return None;
    }

    let raw_w = right - left + 1;
    let raw_h = bot - top + 1;
    let crop_w = ((raw_w / round) * round).max(round).min(w);
    let crop_h = ((raw_h / round) * round).max(round).min(h);
    let crop_x = ((left + (raw_w - crop_w) / 2) & !1).min(w - crop_w);
    let crop_y = ((top + (raw_h - crop_h) / 2) & !1).min(h - crop_h);

    if crop_w == w && crop_h == h {
        return None;
    }
    Some(CropRect {
        w: crop_w as u32,
        h: crop_h as u32,
        x: crop_x as u32,
        y: crop_y as u32,
    })
}
