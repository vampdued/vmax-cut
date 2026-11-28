//! Opt-in, viewport-lazy audio waveform peak extractor (T3.3).
//!
//! Fetches only the visible detail window (never scans the full file on open), routes all
//! `ffmpeg` subprocess invocations through `cli_tools.rs`, and caches quantized peak buffers
//! under `config::waveform_cache_dir()`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::config::waveform_cache_dir;
use crate::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command, tail_error};
use crate::engine::media_cache_key;

pub const WAVEFORM_BUCKETS_PER_SEC: f32 = 40.0;
pub const WAVEFORM_MAX_WINDOW_SEC: f64 = 180.0;
const WAVEFORM_SAMPLE_RATE: u32 = 4000;
const SAMPLES_PER_BUCKET: usize =
    (WAVEFORM_SAMPLE_RATE as usize) / (WAVEFORM_BUCKETS_PER_SEC as usize);
const WAVEFORM_MIN_DB: f64 = -48.0;
const MONO_DOWNMIX_PAN: &str = "pan=mono|c0=0.5*FL+0.5*FR+1.0*FC+0.35*BL+0.35*BR+0.35*SL+0.35*SR";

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
        let raw_i0 = ((lo_t - self.start_sec) * bps).floor() as isize;
        let raw_i1 = ((hi_t - self.start_sec) * bps).ceil() as isize;
        if raw_i1 < 0 || raw_i0 >= self.peaks.len() as isize {
            return Some(0);
        }
        let i0 = raw_i0.max(0) as usize;
        let i1 = (raw_i1 as usize).min(self.peaks.len() - 1);
        let mut peak = 0u8;
        for &v in &self.peaks[i0..=i1] {
            peak = peak.max(v);
        }
        Some(peak)
    }
}

/// Convert raw 16-bit absolute peak amplitude into a perceptually spaced `0..=255` level
/// (`0` = digital silence, `1..=255` = `WAVEFORM_MIN_DB .. 0 dBFS`), so normal speech and
/// 5.1 center-channel dialogue stay clearly visible instead of collapsing onto a baseline.
pub fn amplitude_to_perceptual_u8(cur_max: u16) -> u8 {
    if cur_max == 0 {
        return 0;
    }
    let norm = (f64::from(cur_max) / 32767.0).clamp(1e-6, 1.0);
    let db = (20.0 * norm.log10()).clamp(WAVEFORM_MIN_DB, 0.0);
    let frac = ((db - WAVEFORM_MIN_DB) / (-WAVEFORM_MIN_DB)).clamp(0.0, 1.0);
    ((frac * 254.0).round() as u8).saturating_add(1)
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
            peaks.push(amplitude_to_perceptual_u8(cur_max));
            cur_max = 0;
            count = 0;
        }
    }
    if count > 0 {
        peaks.push(amplitude_to_perceptual_u8(cur_max));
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
    // Quantize to a 10-second grid so panning/zooming reuses cached tiles cleanly.
    const GRID_SEC: u64 = 10;
    let start_s = ((start_sec.max(0.0).floor() as u64) / GRID_SEC) * GRID_SEC;
    let max_span_s = (WAVEFORM_MAX_WINDOW_SEC + 20.0).round() as u64;
    let raw_end_s = (end_sec.max(start_sec + 1.0).ceil() as u64).div_ceil(GRID_SEC) * GRID_SEC;
    let end_s = raw_end_s
        .min(start_s.saturating_add(max_span_s))
        .max(start_s + GRID_SEC);
    let q_start = start_s as f64;
    let q_end = end_s as f64;
    let track = audio_track_id.unwrap_or(0);

    let cache_dir = waveform_cache_dir();
    let cache_path = cache_dir.join(format!(
        "{}_a{track}_{start_s}_{end_s}_db48.peaks",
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
        "-i".to_string(),
        path.to_string_lossy().into_owned(),
        "-t".to_string(),
        format!("{dur:.3}"),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-map".to_string(),
        format!("0:a:{track}?"),
        "-af".to_string(),
        MONO_DOWNMIX_PAN.to_string(),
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
        write_peaks_atomic(&cache_dir, &cache_path, &peaks);
        prune_waveform_cache(&cache_dir, 256, 32 * 1024 * 1024);
    }

    Ok(WaveformWindow {
        start_sec: q_start,
        end_sec: q_end,
        buckets_per_sec: WAVEFORM_BUCKETS_PER_SEC,
        peaks,
    })
}

fn write_peaks_atomic(cache_dir: &Path, cache_path: &Path, peaks: &[u8]) {
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(cache_dir)
        && tmp.write_all(peaks).is_ok()
    {
        let _ = tmp.persist(cache_path);
    }
}

fn prune_waveform_cache(cache_dir: &Path, max_files: usize, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("peaks") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(len);
            files.push((path, len, mtime));
        }
    }
    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    let mut count = files.len();
    for (path, len, _) in files {
        if count <= max_files && total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            count = count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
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
        // Partial trailing chunk of 3 samples peaking at -6 dBFS (50% linear -> ~223 perceptual)
        pcm.extend_from_slice(&0i16.to_le_bytes());
        pcm.extend_from_slice(&16384i16.to_le_bytes());
        pcm.extend_from_slice(&(-100i16).to_le_bytes());

        let peaks = fold_s16le_to_peaks(&pcm, 100);
        assert_eq!(peaks.len(), 3);
        assert_eq!(peaks[0], 255);
        assert_eq!(peaks[1], 255);
        assert!((220..=226).contains(&peaks[2]), "got {}", peaks[2]);

        // -24 dBFS (~1/16 full scale = 2067) must still render near ~50% height (~128) rather than baseline
        let quiet = amplitude_to_perceptual_u8(2067);
        assert!((120..=136).contains(&quiet), "got {quiet}");
    }

    #[test]
    fn test_sample_range_max_returns_silence_past_audio_eof() {
        let win = WaveformWindow {
            start_sec: 0.0,
            end_sec: 10.0,
            buckets_per_sec: 10.0,
            peaks: vec![200; 20], // audio ended at 2.0s
        };
        assert_eq!(win.sample_range_max(0.5, 1.0), Some(200));
        assert_eq!(win.sample_range_max(3.0, 4.0), Some(0));
    }
}
