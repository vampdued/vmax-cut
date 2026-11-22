//! Streaming in-process waveform peak reducer (`rsmpeg::ffi` + `libswresample`) with OS disk cache.
//!
//! Decodes audio packets directly in memory (zero `ffmpeg.exe` subprocesses), resamples to 4 kHz
//! mono `S16` via `swr_alloc_set_opts2` + `swr_convert`, folds samples incrementally into 900 peak
//! buckets, and caches the resulting 3.6 KB `f32` peak array on disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use rsmpeg::ffi;

use crate::config::waveform_cache_dir;
use crate::core::models::MediaGenerationId;
use crate::engine::av_util::{AvFrm, AvPkt, CodecCtx, InputCtx, ff_err, is_eagain};
use crate::engine::{WorkerMessage, media_cache_key};

pub const WAVEFORM_BUCKETS: usize = 900;
const OUT_SAMPLE_RATE: i32 = 4000;

pub fn spawn_waveform_worker(
    video_path: PathBuf,
    duration: f64,
    generation: MediaGenerationId,
    cancel: Arc<AtomicBool>,
    tx: Sender<WorkerMessage>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        if duration <= 0.1 || cancel.load(Ordering::Acquire) {
            return;
        }

        let cache_file =
            waveform_cache_dir().join(format!("{}.peaks", media_cache_key(&video_path)));
        if let Some(cached) = load_cached_peaks(&cache_file) {
            if !cancel.load(Ordering::Acquire) {
                let _ = tx.send(WorkerMessage::WaveformProgress {
                    generation,
                    peaks: cached,
                    finished: true,
                });
                egui_ctx.request_repaint();
            }
            return;
        }

        if let Ok(peaks) =
            stream_waveform_peaks(&video_path, duration, generation, &cancel, &tx, &egui_ctx)
            && !cancel.load(Ordering::Acquire)
        {
            let _ = save_cached_peaks(&cache_file, &peaks);
            let _ = tx.send(WorkerMessage::WaveformProgress {
                generation,
                peaks,
                finished: true,
            });
            egui_ctx.request_repaint();
        }
    });
}

fn stream_waveform_peaks(
    video_path: &Path,
    duration: f64,
    generation: MediaGenerationId,
    cancel: &AtomicBool,
    tx: &Sender<WorkerMessage>,
    egui_ctx: &egui::Context,
) -> Result<Vec<f32>, String> {
    let mut input = InputCtx::open(video_path)?;

    let mut audio_idx = None;
    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        let par = unsafe { (*st).codecpar };
        if unsafe { (*par).codec_type } == ffi::AVMEDIA_TYPE_AUDIO {
            audio_idx = Some(i);
            break;
        }
    }
    let Some(audio_idx) = audio_idx else {
        return Ok(vec![0.0; WAVEFORM_BUCKETS]);
    };

    let audio_st = unsafe { input.stream(audio_idx) };
    let decoder = CodecCtx::open_decoder_for_stream(audio_st)?;

    let mut out_ch_layout: ffi::AVChannelLayout = unsafe { std::mem::zeroed() };
    unsafe { ffi::av_channel_layout_default(&mut out_ch_layout, 1) };

    let mut swr: *mut ffi::SwrContext = ptr::null_mut();
    let swr_ret = unsafe {
        ffi::swr_alloc_set_opts2(
            &mut swr,
            &out_ch_layout,
            ffi::AV_SAMPLE_FMT_S16,
            OUT_SAMPLE_RATE,
            &(*decoder.ptr).ch_layout,
            (*decoder.ptr).sample_fmt,
            (*decoder.ptr).sample_rate,
            0,
            ptr::null_mut(),
        )
    };
    unsafe { ffi::av_channel_layout_uninit(&mut out_ch_layout) };
    if swr_ret < 0 || swr.is_null() {
        return Err(ff_err(swr_ret, "swr_alloc_set_opts2 failed"));
    }
    let init_ret = unsafe { ffi::swr_init(swr) };
    if init_ret < 0 {
        unsafe { ffi::swr_free(&mut swr) };
        return Err(ff_err(init_ret, "swr_init failed"));
    }

    let expected_samples = (duration * (OUT_SAMPLE_RATE as f64)).max(WAVEFORM_BUCKETS as f64);
    let samples_per_bucket = (expected_samples / WAVEFORM_BUCKETS as f64).max(1.0);
    let mut peaks = vec![0.0f32; WAVEFORM_BUCKETS];
    let mut sample_index: u64 = 0;
    let mut scratch: Vec<i16> = Vec::new();
    let mut frames_seen: usize = 0;

    let mut pkt = AvPkt::new()?;
    let mut frm = AvFrm::new()?;

    let fold_frame =
        |frm: &AvFrm, peaks: &mut [f32], sample_index: &mut u64, scratch: &mut Vec<i16>| {
            let in_samples = unsafe { (*frm.ptr).nb_samples };
            if in_samples <= 0 {
                return;
            }
            let max_out = unsafe { ffi::swr_get_out_samples(swr, in_samples) }.max(0) as usize;
            if max_out == 0 {
                return;
            }
            if scratch.len() < max_out {
                scratch.resize(max_out, 0);
            }
            let mut out_ptr = scratch.as_mut_ptr() as *mut u8;
            let converted = unsafe {
                ffi::swr_convert(
                    swr,
                    &mut out_ptr,
                    max_out as i32,
                    (*frm.ptr).extended_data as *mut *const u8,
                    in_samples,
                )
            };
            if converted <= 0 {
                return;
            }
            for &s in &scratch[..converted as usize] {
                let amp = (f32::from(s.saturating_abs())) / 32768.0;
                let bucket = ((*sample_index as f64 / samples_per_bucket) as usize)
                    .min(WAVEFORM_BUCKETS - 1);
                if amp > peaks[bucket] {
                    peaks[bucket] = amp;
                }
                *sample_index += 1;
            }
        };

    let mut res = Ok(());
    while input.read_packet(&mut pkt)? {
        if cancel.load(Ordering::Acquire) {
            res = Err("Waveform cancelled.".to_string());
            break;
        }
        if pkt.stream_index() as usize != audio_idx {
            continue;
        }
        let send_ret = unsafe { ffi::avcodec_send_packet(decoder.ptr, pkt.ptr) };
        if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
            continue;
        }
        loop {
            frm.unref();
            let recv_ret = unsafe { ffi::avcodec_receive_frame(decoder.ptr, frm.ptr) };
            if is_eagain(recv_ret) || recv_ret == ffi::AVERROR_EOF || recv_ret < 0 {
                break;
            }
            fold_frame(&frm, &mut peaks, &mut sample_index, &mut scratch);
            frames_seen += 1;
            if frames_seen.is_multiple_of(128) {
                let _ = tx.send(WorkerMessage::WaveformProgress {
                    generation,
                    peaks: peaks.clone(),
                    finished: false,
                });
                egui_ctx.request_repaint();
            }
        }
    }

    if res.is_ok() {
        // Flush decoder & resampler
        let _ = unsafe { ffi::avcodec_send_packet(decoder.ptr, ptr::null()) };
        loop {
            frm.unref();
            let recv_ret = unsafe { ffi::avcodec_receive_frame(decoder.ptr, frm.ptr) };
            if is_eagain(recv_ret) || recv_ret == ffi::AVERROR_EOF || recv_ret < 0 {
                break;
            }
            fold_frame(&frm, &mut peaks, &mut sample_index, &mut scratch);
        }
    }

    unsafe { ffi::swr_free(&mut swr) };
    res.map(|()| peaks)
}

fn load_cached_peaks(path: &Path) -> Option<Vec<f32>> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() != WAVEFORM_BUCKETS * 4 {
        return None;
    }
    let peaks = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    Some(peaks)
}

fn save_cached_peaks(path: &Path, peaks: &[f32]) -> Result<(), std::io::Error> {
    let mut bytes = Vec::with_capacity(peaks.len() * 4);
    for &p in peaks {
        bytes.extend_from_slice(&p.to_le_bytes());
    }
    fs::write(path, bytes)
}
