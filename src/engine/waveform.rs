//! Streaming waveform peak reducer powered by `ffmpeg` stdout PCM pipe (4 kHz mono S16LE)
//! with progressive UI updates and binary `.peaks` OS disk cache.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;

use crate::config::waveform_cache_dir;
use crate::core::models::MediaGenerationId;
use crate::engine::cli_tools::{resolve_ffmpeg, spawn_hidden};
use crate::engine::{WorkerMessage, media_cache_key};

pub const WAVEFORM_BUCKETS: usize = 900;
const OUT_SAMPLE_RATE: usize = 4000;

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
    let ffmpeg = resolve_ffmpeg();
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
        "-map".to_string(),
        "0:a:0?".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        OUT_SAMPLE_RATE.to_string(),
        "-f".to_string(),
        "s16le".to_string(),
        "pipe:1".to_string(),
    ];

    let mut child = spawn_hidden(&ffmpeg, &args)?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture ffmpeg waveform stdout.".to_string())?;

    let expected_samples = (duration * (OUT_SAMPLE_RATE as f64)).max(1.0);
    let samples_per_bucket = (expected_samples / (WAVEFORM_BUCKETS as f64)).max(1.0);

    let mut peaks = vec![0.0_f32; WAVEFORM_BUCKETS];
    let mut sample_index: u64 = 0;
    let mut buf = [0u8; 8192];
    let mut carry: Option<u8> = None;
    let mut chunks_read = 0usize;

    loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Waveform canceled.".to_string());
        }
        let n = stdout
            .read(&mut buf)
            .map_err(|e| format!("Waveform read error: {e}"))?;
        if n == 0 {
            break;
        }

        let mut offset = 0usize;
        if let Some(prev_byte) = carry.take() {
            let sample = i16::from_le_bytes([prev_byte, buf[0]]);
            fold_sample(sample, samples_per_bucket, &mut sample_index, &mut peaks);
            offset = 1;
        }
        while offset + 1 < n {
            let sample = i16::from_le_bytes([buf[offset], buf[offset + 1]]);
            fold_sample(sample, samples_per_bucket, &mut sample_index, &mut peaks);
            offset += 2;
        }
        if offset < n {
            carry = Some(buf[offset]);
        }

        chunks_read += 1;
        if chunks_read.is_multiple_of(8) {
            let _ = tx.send(WorkerMessage::WaveformProgress {
                generation,
                peaks: peaks.clone(),
                finished: false,
            });
            egui_ctx.request_repaint();
        }
    }

    let _ = child.wait();
    Ok(peaks)
}

#[inline]
fn fold_sample(sample: i16, samples_per_bucket: f64, sample_index: &mut u64, peaks: &mut [f32]) {
    let amp = f32::from(sample.saturating_abs()) / 32768.0;
    let bucket = ((*sample_index as f64 / samples_per_bucket) as usize).min(WAVEFORM_BUCKETS - 1);
    if amp > peaks[bucket] {
        peaks[bucket] = amp;
    }
    *sample_index += 1;
}

fn load_cached_peaks(path: &Path) -> Option<Vec<f32>> {
    let raw = fs::read(path).ok()?;
    if raw.len() != WAVEFORM_BUCKETS * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(WAVEFORM_BUCKETS);
    for chunk in raw.chunks_exact(4) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Some(out)
}

fn save_cached_peaks(path: &Path, peaks: &[f32]) -> Result<(), String> {
    let mut raw = Vec::with_capacity(peaks.len() * 4);
    for &p in peaks {
        raw.extend_from_slice(&p.to_le_bytes());
    }
    fs::write(path, raw).map_err(|e| format!("Failed to save waveform cache: {e}"))
}
