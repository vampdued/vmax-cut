//! Progressive parallel thumbnail extractor powered by `ffmpeg` via `cli_tools` with OS JPEG cache & LRU cap.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::SystemTime;

use crossbeam_channel::Sender;

use crate::config::thumbnail_cache_dir;
use crate::core::models::MediaGenerationId;
use crate::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command};
use crate::engine::{WorkerMessage, media_cache_key};

const THUMB_HEIGHT: i32 = 56;

fn target_thumb_count(duration: f64) -> usize {
    if duration <= 300.0 {
        40
    } else if duration <= 1800.0 {
        60
    } else {
        80
    }
}

fn progressive_indices(count: usize) -> Vec<usize> {
    if count <= 16 {
        return (0..count).collect();
    }
    let mut order = Vec::with_capacity(count);
    let mut seen = vec![false; count];
    let coarse = 16usize;
    for k in 0..coarse {
        let idx = ((k as f64 + 0.5) * (count as f64 / coarse as f64))
            .floor()
            .clamp(0.0, (count - 1) as f64) as usize;
        if !seen[idx] {
            seen[idx] = true;
            order.push(idx);
        }
    }
    for (idx, was_seen) in seen.iter().enumerate() {
        if !was_seen {
            order.push(idx);
        }
    }
    order
}

pub fn spawn_thumbnail_worker(
    video_path: PathBuf,
    duration: f64,
    cache_max_bytes: u64,
    generation: MediaGenerationId,
    cancel: Arc<AtomicBool>,
    tx: Sender<WorkerMessage>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        if duration <= 0.1 || cancel.load(Ordering::Acquire) {
            return;
        }

        let count = target_thumb_count(duration);
        let cache_dir = thumbnail_cache_dir().join(media_cache_key(&video_path));
        let _ = fs::create_dir_all(&cache_dir);

        let timestamps: Vec<(usize, f64)> = (0..count)
            .map(|i| {
                let t = ((i as f64 + 0.5) * (duration / count as f64))
                    .clamp(0.0, (duration - 0.05).max(0.0));
                (i, t)
            })
            .collect();

        let results: Arc<Mutex<BTreeMap<usize, (f64, Vec<u8>, u32, u32)>>> =
            Arc::new(Mutex::new(BTreeMap::new()));
        let mut missing = Vec::new();

        // 1. Load any already-cached JPEGs from disk immediately
        for &(idx, t) in &timestamps {
            let jpg_path = cache_dir.join(format!("t_{idx:03}.jpg"));
            if let Ok(bytes) = fs::read(&jpg_path)
                && let Ok(img) = image::load_from_memory(&bytes)
            {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                if let Ok(mut guard) = results.lock() {
                    guard.insert(idx, (t, rgba.into_raw(), w, h));
                }
            } else {
                missing.push((idx, t));
            }
        }

        emit_snapshot(&results, generation, &cancel, &tx, &egui_ctx);
        if missing.is_empty() {
            return;
        }

        // Order missing indices progressively (coarse 16-frame pass first)
        let prog = progressive_indices(count);
        let mut ordered_missing = Vec::with_capacity(missing.len());
        for idx in prog {
            if let Some(&item) = missing.iter().find(|&&(i, _)| i == idx) {
                ordered_missing.push(item);
            }
        }

        let queue = Arc::new(ordered_missing);
        let cursor = Arc::new(AtomicUsize::new(0));
        let done_counter = Arc::new(AtomicUsize::new(0));
        let workers = 4usize.min(queue.len()).max(1);
        let mut handles = Vec::with_capacity(workers);

        for _ in 0..workers {
            let vpath = video_path.clone();
            let cdir = cache_dir.clone();
            let q = Arc::clone(&queue);
            let cur = Arc::clone(&cursor);
            let done = Arc::clone(&done_counter);
            let res_map = Arc::clone(&results);
            let can = Arc::clone(&cancel);
            let tx_c = tx.clone();
            let ctx_c = egui_ctx.clone();

            handles.push(thread::spawn(move || {
                let ffmpeg = resolve_ffmpeg();
                let vpath_str = vpath.to_string_lossy().into_owned();
                loop {
                    if can.load(Ordering::Acquire) {
                        break;
                    }
                    let pos = cur.fetch_add(1, Ordering::Relaxed);
                    if pos >= q.len() {
                        break;
                    }
                    let (idx, t) = q[pos];
                    let args = vec![
                        "-v".to_string(),
                        "error".to_string(),
                        "-ss".to_string(),
                        format!("{t:.3}"),
                        "-i".to_string(),
                        vpath_str.clone(),
                        "-frames:v".to_string(),
                        "1".to_string(),
                        "-vf".to_string(),
                        format!("scale=-2:{THUMB_HEIGHT}"),
                        "-f".to_string(),
                        "image2pipe".to_string(),
                        "-vcodec".to_string(),
                        "mjpeg".to_string(),
                        "-q:v".to_string(),
                        "6".to_string(),
                        "pipe:1".to_string(),
                    ];
                    if let Ok(out) =
                        run_cancellable_command(&ffmpeg, &args, &can, "Thumbnails canceled.")
                        && out.status.success()
                        && !out.stdout.is_empty()
                        && let Ok(img) = image::load_from_memory(&out.stdout)
                    {
                        let jpg_path = cdir.join(format!("t_{idx:03}.jpg"));
                        let _ = fs::write(&jpg_path, &out.stdout);
                        let rgba = img.to_rgba8();
                        let (w, h) = rgba.dimensions();
                        if let Ok(mut guard) = res_map.lock() {
                            guard.insert(idx, (t, rgba.into_raw(), w, h));
                        }
                        let completed = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if completed <= 8 || completed.is_multiple_of(4) || completed == q.len() {
                            emit_snapshot(&res_map, generation, &can, &tx_c, &ctx_c);
                        }
                    }
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }
        emit_snapshot(&results, generation, &cancel, &tx, &egui_ctx);
        prune_cache_lru(&thumbnail_cache_dir(), cache_max_bytes);
    });
}

fn emit_snapshot(
    results: &Arc<Mutex<BTreeMap<usize, (f64, Vec<u8>, u32, u32)>>>,
    generation: MediaGenerationId,
    cancel: &AtomicBool,
    tx: &Sender<WorkerMessage>,
    egui_ctx: &egui::Context,
) {
    if cancel.load(Ordering::Acquire) {
        return;
    }
    let frames: Vec<(f64, Vec<u8>, u32, u32)> = results
        .lock()
        .map(|g| g.values().cloned().collect())
        .unwrap_or_default();
    if !frames.is_empty() {
        let _ = tx.send(WorkerMessage::ThumbnailsReady { generation, frames });
        egui_ctx.request_repaint();
    }
}

fn prune_cache_lru(root: &Path, max_bytes: u64) {
    if max_bytes == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut dirs_info: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let mut size = 0u64;
        let mut latest = SystemTime::UNIX_EPOCH;
        if let Ok(files) = fs::read_dir(&path) {
            for f in files.flatten() {
                if let Ok(m) = f.metadata() {
                    size = size.saturating_add(m.len());
                    if let Ok(mt) = m.modified()
                        && mt > latest
                    {
                        latest = mt;
                    }
                }
            }
        }
        total = total.saturating_add(size);
        dirs_info.push((path, latest, size));
    }
    if total <= max_bytes {
        return;
    }
    dirs_info.sort_by_key(|(_, mt, _)| *mt);
    for (dir, _, size) in dirs_info {
        if total <= max_bytes {
            break;
        }
        let _ = fs::remove_dir_all(dir);
        total = total.saturating_sub(size);
    }
}
