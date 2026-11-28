//! Opt-in, viewport-lazy audio waveform peak extractor (T3.3).
//!
//! Fetches only the visible detail window (never scans the full file on open), routes all
//! `ffmpeg` subprocess invocations through `cli_tools.rs`, and caches quantized peak buffers
//! under `config::waveform_cache_dir()`.

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::config::waveform_cache_dir;
use crate::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command, tail_error};
use crate::engine::media_cache_key;

pub const WAVEFORM_BUCKETS_PER_SEC: f32 = 40.0;
pub const WAVEFORM_MAX_WINDOW_SEC: f64 = 180.0;
const WAVEFORM_SAMPLE_RATE: u32 = 4000;
const SAMPLES_PER_BUCKET: usize =
    (WAVEFORM_SAMPLE_RATE as usize) / (WAVEFORM_BUCKETS_PER_SEC as usize);

#[derive(Debug, Clone)]
pub struct WaveformWindow {
    pub start_sec: f64,
    pub end_sec: f64,
    pub buckets_per_sec: f32,
    pub peaks: Vec<u8>,
}

impl WaveformWindow {
    /// Return the maximum normalized peak (`0..=255`) across `[t0, t1]` if covered by this window.
    pub fn sample_range_max(&self, t0: f64, t1: f64) -> Option<u8> {
        if self.peaks.is_empty() || t1 < self.start_sec || t0 > self.end_sec {
            return None;
        }
        let lo_t = t0.max(self.start_sec);
        let hi_t = t1.min(self.end_sec);
        if hi_t < lo_t {
            return None;
        }
        let bps = f64::from(self.buckets_per_sec);
        let max_idx = self.peaks.len() - 1;
        let i0 = (((lo_t - self.start_sec) * bps).floor() as usize).min(max_idx);
        let i1 = (((hi_t - self.start_sec) * bps).ceil() as usize).min(max_idx);
        let mut peak = 0u8;
        for &v in &self.peaks[i0..=i1] {
            peak = peak.max(v);
        }
        Some(peak)
    }
}

/// Fold mono `s16le` PCM samples into `0..=255u8` peak buckets of `samples_per_bucket` samples.
pub fn fold_s16le_to_peaks(pcm: &[u8], samples_per_bucket: usize) -> Vec<u8> {
    let bucket_len = samples_per_bucket.max(1);
    let total_samples = pcm.len() / 2;
    if total_samples == 0 {
        return Vec::new();
    }
    let mut peaks = Vec::with_capacity(total_samples.div_ceil(bucket_len));
    let mut cur_max: u16 = 0;
    let mut count: usize = 0;

    for pair in pcm.chunks_exact(2) {
        let sample = i16::from_le_bytes([pair[0], pair[1]]);
        cur_max = cur_max.max(sample.unsigned_abs());
        count += 1;
        if count == bucket_len {
            let scaled = ((u32::from(cur_max) * 255) / 32767).min(255) as u8;
            peaks.push(scaled);
            cur_max = 0;
            count = 0;
        }
    }
    if count > 0 {
        let scaled = ((u32::from(cur_max) * 255) / 32767).min(255) as u8;
        peaks.push(scaled);
    }
    peaks
}

/// Extract (or load from disk cache) mono audio peak amplitudes for `[start_sec, end_sec]`.
pub fn extract_waveform_window_cancellable(
    path: &Path,
    start_sec: f64,
    end_sec: f64,
    audio_track_id: Option<usize>,
    cancel: &AtomicBool,
) -> Result<WaveformWindow, String> {
    let start_s = start_sec.max(0.0).floor() as u64;
    let max_span_s = (WAVEFORM_MAX_WINDOW_SEC + 20.0).round() as u64;
    let raw_end_s = end_sec.max(start_sec + 1.0).ceil() as u64;
    let end_s = raw_end_s
        .min(start_s.saturating_add(max_span_s))
        .max(start_s + 1);
    let q_start = start_s as f64;
    let q_end = end_s as f64;
    let track = audio_track_id.unwrap_or(0);

    let cache_path = waveform_cache_dir().join(format!(
        "{}_a{track}_{start_s}_{end_s}.peaks",
        media_cache_key(path)
    ));
    if let Ok(cached) = fs::read(&cache_path)
        && !cached.is_empty()
    {
        return Ok(WaveformWindow {
            start_sec: q_start,
            end_sec: q_end,
            buckets_per_sec: WAVEFORM_BUCKETS_PER_SEC,
            peaks: cached,
        });
    }

    let dur = (q_end - q_start).max(1.0);
    let ffmpeg = resolve_ffmpeg();
    let args = vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-ss".to_string(),
        format!("{q_start:.3}"),
        "-t".to_string(),
        format!("{dur:.3}"),
        "-i".to_string(),
        path.to_string_lossy().into_owned(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-map".to_string(),
        format!("0:a:{track}?"),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        WAVEFORM_SAMPLE_RATE.to_string(),
        "-f".to_string(),
        "s16le".to_string(),
        "pipe:1".to_string(),
    ];

    let out = run_cancellable_command(&ffmpeg, &args, cancel, "Waveform extraction canceled.")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Waveform extraction failed: {}",
            tail_error(&stderr)
        ));
    }

    let peaks = fold_s16le_to_peaks(&out.stdout, SAMPLES_PER_BUCKET);
    if !peaks.is_empty() {
        let _ = fs::write(&cache_path, &peaks);
    }

    Ok(WaveformWindow {
        start_sec: q_start,
        end_sec: q_end,
        buckets_per_sec: WAVEFORM_BUCKETS_PER_SEC,
        peaks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fold_s16le_to_peaks_silence_full_scale_and_partial_tail() {
        // Silence -> all zeros
        let silence = vec![0u8; 400]; // 200 samples = 2 buckets of 100
        assert_eq!(fold_s16le_to_peaks(&silence, 100), vec![0, 0]);

        // Full-scale positive & negative square wave + partial trailing chunk
        let mut pcm = Vec::new();
        for _ in 0..100 {
            pcm.extend_from_slice(&i16::MAX.to_le_bytes());
        }
        for _ in 0..100 {
            pcm.extend_from_slice(&i16::MIN.to_le_bytes());
        }
        // Partial trailing chunk of 3 samples peaking at ~50%
        pcm.extend_from_slice(&0i16.to_le_bytes());
        pcm.extend_from_slice(&16384i16.to_le_bytes());
        pcm.extend_from_slice(&(-100i16).to_le_bytes());

        let peaks = fold_s16le_to_peaks(&pcm, 100);
        assert_eq!(peaks.len(), 3);
        assert_eq!(peaks[0], 255);
        assert_eq!(peaks[1], 255);
        assert!((126..=129).contains(&peaks[2]), "got {}", peaks[2]);
    }
}
