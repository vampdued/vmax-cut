//! Background media workers (Zero-Full-Scan probe, on-demand local keyframe queries, export,
//! and Smart Cut) powered by external `ffmpeg`/`ffprobe` in `PATH` and `smart-media-cutter`.

pub mod cli_tools;
pub mod container_index;
pub mod content_detect;
pub mod coordinator;
pub mod export_plan;
pub mod export_runner;
pub mod probe;
pub mod smart_cut;
pub mod updater;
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
    KeyframeStepped {
        generation: MediaGenerationId,
        target_sec: f64,
    },
    KeyframeWindowLoaded {
        generation: MediaGenerationId,
    },
    FrameWindowLoaded {
        generation: MediaGenerationId,
        frames: Vec<probe::FrameMeta>,
    },
    AnchorFrameLoaded {
        generation: MediaGenerationId,
        pts_sec: f64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    GopBatchLoaded {
        generation: MediaGenerationId,
        frames: Vec<probe::DecodedGopFrame>,
    },
    ContentDetectionProgress {
        generation: MediaGenerationId,
        kind: content_detect::DetectionKind,
        fraction: f32,
    },
    ContentDetected {
        generation: MediaGenerationId,
        kind: content_detect::DetectionKind,
        result: Result<Vec<content_detect::DetectedSegment>, String>,
    },
    WaveformWindowLoaded {
        generation: MediaGenerationId,
        window: waveform::WaveformWindow,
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
