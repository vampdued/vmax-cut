//! Background media workers (probe, thumbnails, streaming waveform, export, Smart Cut) powered by
//! external `ffmpeg`/`ffprobe` in `PATH` and `smart-media-cutter`/`smartcut` via `cli_tools`.

pub mod cli_tools;
pub mod coordinator;
pub mod export_plan;
pub mod export_runner;
pub mod probe;
pub mod smart_cut;
pub mod thumbnails;
pub mod waveform;

use std::path::PathBuf;
use std::sync::Arc;

use crate::core::models::{MediaGenerationId, MediaInfo};

/// Messages emitted by background worker threads to the UI over `crossbeam_channel`.
#[derive(Debug)]
pub enum WorkerMessage {
    ProbeComplete {
        generation: MediaGenerationId,
        result: Result<Arc<MediaInfo>, String>,
    },
    ThumbnailsReady {
        generation: MediaGenerationId,
        /// `(timestamp_sec, decoded RGBA bytes, width, height)`
        frames: Vec<(f64, Vec<u8>, u32, u32)>,
    },
    WaveformProgress {
        generation: MediaGenerationId,
        peaks: Vec<f32>,
        finished: bool,
    },
    ExportProgress {
        fraction: f32,
        status: String,
    },
    ExportFinished {
        result: Result<Vec<PathBuf>, String>,
    },
}

/// Stable 64-bit FNV-1a hash of `(canonical path, file_len, mtime)` for cache keys.
pub fn media_cache_key(path: &std::path::Path) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    mix(path.to_string_lossy().as_bytes());
    if let Ok(meta) = std::fs::metadata(path) {
        mix(&meta.len().to_le_bytes());
        if let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH)
        {
            mix(&dur.as_secs().to_le_bytes());
        }
    }
    format!("{hash:016x}")
}
