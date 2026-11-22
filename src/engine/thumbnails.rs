//! Fast progressive in-process parallel thumbnail extractor (`rsmpeg::ffi`) with OS disk cache & LRU cap.
//!
//! Each of the 4 worker threads opens the media container and video decoder ONCE (zero `ffmpeg.exe`
//! subprocess spawns), seeks directly to keyframes, decodes a single frame, scales to 56px height
//! RGBA via `libswscale`, streams progressive updates to the UI, and persists JPEGs to the OS cache.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::SystemTime;

use crossbeam_channel::Sender;
use rsmpeg::ffi;

use crate::config::thumbnail_cache_dir;
use crate::core::models::MediaGenerationId;
use crate::engine::av_util::{
    AvFrm, AvPkt, CodecCtx, InputCtx, av_rational_to_f64, is_eagain,
};
use crate::engine::{WorkerMessage, media_cache_key};

const THUMB_HEIGHT: i32 = 56;

/// Choose a sensible thumbnail budget based on video duration.
fn target_thumb_count(duration: f64) -> usize {
    if duration <= 300.0 {
        40
    } else if duration <= 1800.0 {
        60
    } else {
        80
    }
}

/// Build progressive extraction order: coarse evenly-spaced pass first, then remaining indices.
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
        let key = format!("{}_{count}", media_cache_key(&video_path));
        let dir = thumbnail_cache_dir().join(&key);
        let _ = fs::create_dir_all(&dir);

        // Fast path: full cache hit on disk
        let cached = collect_cached_jpgs(&dir);
        if cached.len() >= count {
            let mut frames = Vec::with_capacity(cached.len());
            for (i, path) in cached.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                if let Some((rgba, w, h)) = decode_jpg_rgba(&path) {
                    let ts = (i as f64 + 0.5) * (duration / count as f64);
                    frames.push((ts, rgba, w, h));
                }
            }
            if !cancel.load(Ordering::Acquire) && !frames.is_empty() {
                let _ = tx.send(WorkerMessage::ThumbnailsReady { generation, frames });
                egui_ctx.request_repaint();
            }
            return;
        }

        // Progressive parallel in-process extraction (4 persistent decoder workers)
        let order = Arc::new(progressive_indices(count));
        let next_job = Arc::new(AtomicUsize::new(0));
        let completed_count = Arc::new(AtomicUsize::new(0));
        let results: Arc<Mutex<BTreeMap<usize, (f64, Vec<u8>, u32, u32)>>> =
            Arc::new(Mutex::new(BTreeMap::new()));
        let video_arc = Arc::new(video_path);
        let dir_arc = Arc::new(dir);

        let worker_count = 4usize.min(count).max(1);
        let mut handles = Vec::with_capacity(worker_count);

        for _ in 0..worker_count {
            let order = Arc::clone(&order);
            let next_job = Arc::clone(&next_job);
            let completed_count = Arc::clone(&completed_count);
            let results = Arc::clone(&results);
            let cancel = Arc::clone(&cancel);
            let video_arc = Arc::clone(&video_arc);
            let dir_arc = Arc::clone(&dir_arc);
            let tx = tx.clone();
            let egui_ctx = egui_ctx.clone();

            handles.push(thread::spawn(move || {
                let Ok(mut decoder_worker) = NativeThumbDecoder::open(&video_arc) else {
                    return;
                };

                while !cancel.load(Ordering::Acquire) {
                    let pos = next_job.fetch_add(1, Ordering::AcqRel);
                    if pos >= order.len() {
                        break;
                    }
                    let idx = order[pos];
                    let ts = ((idx as f64 + 0.5) * (duration / count as f64))
                        .clamp(0.0, (duration - 0.05).max(0.0));
                    let out_path = dir_arc.join(format!("thumb_{idx:04}.jpg"));

                    let decoded = if out_path.exists() {
                        decode_jpg_rgba(&out_path)
                    } else if let Some((rgba, w, h)) = decoder_worker.decode_thumb_at(ts, &cancel) {
                        save_rgba_jpg(&rgba, w, h, &out_path);
                        Some((rgba, w, h))
                    } else {
                        None
                    };

                    if cancel.load(Ordering::Acquire) {
                        break;
                    }

                    if let Some((rgba, w, h)) = decoded {
                        let done = {
                            let mut map = results.lock().unwrap();
                            map.insert(idx, (ts, rgba, w, h));
                            completed_count.fetch_add(1, Ordering::AcqRel) + 1
                        };

                        let should_emit = done == 4
                            || done == 8
                            || done == 16
                            || done % 12 == 0
                            || done == count;
                        if should_emit && !cancel.load(Ordering::Acquire) {
                            let snapshot: Vec<(f64, Vec<u8>, u32, u32)> = {
                                let map = results.lock().unwrap();
                                map.values().cloned().collect()
                            };
                            if !snapshot.is_empty() {
                                let _ = tx.send(WorkerMessage::ThumbnailsReady {
                                    generation,
                                    frames: snapshot,
                                });
                                egui_ctx.request_repaint();
                            }
                        }
                    }
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }

        if !cancel.load(Ordering::Acquire) {
            let final_frames: Vec<(f64, Vec<u8>, u32, u32)> = {
                let map = results.lock().unwrap();
                map.values().cloned().collect()
            };
            if !final_frames.is_empty() {
                let _ = tx.send(WorkerMessage::ThumbnailsReady {
                    generation,
                    frames: final_frames,
                });
                egui_ctx.request_repaint();
            }
            enforce_lru_cap(&thumbnail_cache_dir(), cache_max_bytes);
        }
    });
}

struct NativeThumbDecoder {
    input: InputCtx,
    video_idx: usize,
    tb_sec: f64,
    decoder: CodecCtx,
    pkt: AvPkt,
    frm: AvFrm,
}

impl NativeThumbDecoder {
    fn open(path: &Path) -> Result<Self, String> {
        let input = InputCtx::open(path)?;
        let mut video_idx = None;
        for i in 0..input.nb_streams() {
            let st = unsafe { input.stream(i) };
            let par = unsafe { (*st).codecpar };
            if unsafe { (*par).codec_type } == ffi::AVMEDIA_TYPE_VIDEO {
                video_idx = Some(i);
                break;
            }
        }
        let video_idx = video_idx.ok_or_else(|| "No video stream found.".to_string())?;
        let st = unsafe { input.stream(video_idx) };
        let tb_sec = av_rational_to_f64(unsafe { (*st).time_base });
        let decoder = CodecCtx::open_decoder_for_stream(st)?;
        let pkt = AvPkt::new()?;
        let frm = AvFrm::new()?;
        Ok(Self {
            input,
            video_idx,
            tb_sec,
            decoder,
            pkt,
            frm,
        })
    }

    fn decode_thumb_at(&mut self, ts_sec: f64, cancel: &AtomicBool) -> Option<(Vec<u8>, u32, u32)> {
        if self.tb_sec > 0.0 {
            let target_ts = (ts_sec / self.tb_sec) as i64;
            let _ = self.input.seek_stream(self.video_idx as i32, target_ts);
        }
        self.decoder.flush_buffers();

        // Decode until the first valid frame after the seek keyframe (capped at 120 packets for safety)
        for _ in 0..120 {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            match self.input.read_packet(&mut self.pkt) {
                Ok(true) => {}
                _ => break,
            }
            if self.pkt.stream_index() as usize != self.video_idx {
                continue;
            }
            let send_ret = unsafe { ffi::avcodec_send_packet(self.decoder.ptr, self.pkt.ptr) };
            if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
                continue;
            }
            self.frm.unref();
            let recv_ret = unsafe { ffi::avcodec_receive_frame(self.decoder.ptr, self.frm.ptr) };
            if recv_ret == 0 {
                return scale_frame_to_rgba(&self.frm, THUMB_HEIGHT);
            }
        }

        // Flush decoder in case the seek landed right at EOF
        let _ = unsafe { ffi::avcodec_send_packet(self.decoder.ptr, ptr::null()) };
        self.frm.unref();
        if unsafe { ffi::avcodec_receive_frame(self.decoder.ptr, self.frm.ptr) } == 0 {
            return scale_frame_to_rgba(&self.frm, THUMB_HEIGHT);
        }
        None
    }
}

fn scale_frame_to_rgba(frm: &AvFrm, dst_h: i32) -> Option<(Vec<u8>, u32, u32)> {
    let src_w = frm.width();
    let src_h = frm.height();
    if src_w <= 0 || src_h <= 0 || dst_h <= 0 {
        return None;
    }
    // Preserve aspect ratio, round width to even integer
    let raw_w = ((src_w as f64) * (dst_h as f64) / (src_h as f64)).round() as i32;
    let dst_w = (raw_w & !1).max(2);
    let src_fmt = unsafe { std::mem::transmute::<i32, ffi::AVPixelFormat>((*frm.ptr).format) };

    let sws = unsafe {
        ffi::sws_getContext(
            src_w,
            src_h,
            src_fmt,
            dst_w,
            dst_h,
            ffi::AV_PIX_FMT_RGBA,
            ffi::SWS_BILINEAR as i32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
        )
    };
    if sws.is_null() {
        return None;
    }

    let stride = dst_w * 4;
    let mut rgba = vec![0u8; (stride as usize) * (dst_h as usize)];
    let mut dst_data = [rgba.as_mut_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()];
    let dst_linesize = [stride, 0, 0, 0];

    unsafe {
        ffi::sws_scale(
            sws,
            (*frm.ptr).data.as_ptr() as *const *const u8,
            (*frm.ptr).linesize.as_ptr(),
            0,
            src_h,
            dst_data.as_mut_ptr(),
            dst_linesize.as_ptr(),
        );
        ffi::sws_freeContext(sws);
    }

    Some((rgba, dst_w as u32, dst_h as u32))
}

fn save_rgba_jpg(rgba: &[u8], w: u32, h: u32, path: &Path) {
    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba.to_vec()) {
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        let _ = rgb.save_with_format(path, image::ImageFormat::Jpeg);
    }
}

fn decode_jpg_rgba(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let img = image::open(path).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn collect_cached_jpgs(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jpg"))
        .collect();
    paths.sort();
    paths
}

fn enforce_lru_cap(cache_root: &Path, max_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_root) else {
        return;
    };
    let mut folders: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    let mut total = 0u64;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let size = dir_size(&path);
        total = total.saturating_add(size);
        folders.push((path, mtime, size));
    }

    if total <= max_bytes {
        return;
    }
    folders.sort_by_key(|(_, mtime, _)| *mtime);
    for (path, _, size) in folders {
        if total <= max_bytes {
            break;
        }
        let _ = fs::remove_dir_all(&path);
        total = total.saturating_sub(size);
    }
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progressive_indices_covers_all_frames_without_duplicates() {
        for count in [8usize, 40, 60, 80] {
            let order = progressive_indices(count);
            assert_eq!(order.len(), count);
            let mut sorted = order.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), count);
        }
        assert_eq!(target_thumb_count(120.0), 40);
        assert_eq!(target_thumb_count(900.0), 60);
        assert_eq!(target_thumb_count(7200.0), 80);
    }
}
