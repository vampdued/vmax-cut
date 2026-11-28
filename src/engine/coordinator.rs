//! Deep `MediaCoordinator` module owning background worker channels, `MediaGenerationId` fencing,
//! cancellation tokens, Zero-Full-Scan header probing, and on-demand local keyframe stepping.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::core::models::{ExportJobConfig, MediaGenerationId, MediaInfo};
use crate::engine::WorkerMessage;
use crate::engine::content_detect::{
    DetectedSegment, DetectionKind, SceneDetectParams, detect_content_with_progress,
    detect_scene_cuts_with_progress,
};
use crate::engine::export_runner::spawn_export_worker;
use crate::engine::probe::{
    DecodedGopFrame, FrameMeta, decode_gop_frames_cancellable,
    extract_single_frame_rgba_cancellable, query_keyframes_near_cancellable,
    query_local_frame_window_cancellable, spawn_probe_worker,
};
use crate::engine::waveform::{WaveformWindow, extract_waveform_window_cancellable};

/// Generation-verified events delivered from `MediaCoordinator::poll` to the UI shell.
#[derive(Debug)]
pub enum CoordinatorEvent {
    ProbeLoaded(Arc<MediaInfo>),
    ProbeFailed(String),
    KeyframeStepped(f64),
    KeyframeWindowLoaded,
    FrameWindowLoaded(Vec<FrameMeta>),
    AnchorFrameLoaded {
        pts_sec: f64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    GopBatchLoaded(Vec<DecodedGopFrame>),
    ContentDetectionProgress {
        kind: DetectionKind,
        fraction: f32,
    },
    ContentDetected {
        kind: DetectionKind,
        result: Result<Vec<DetectedSegment>, String>,
    },
    WaveformWindowLoaded(WaveformWindow),
    ExportProgress {
        fraction: f32,
        status: String,
    },
    ExportFinished(Result<Vec<PathBuf>, String>),
}

#[derive(Default)]
struct KeyframeWindowCache {
    windows: Vec<(f64, f64)>,
    keyframes: Vec<f64>,
}

impl KeyframeWindowCache {
    fn clear(&mut self) {
        self.windows.clear();
        self.keyframes.clear();
    }

    fn covers(&self, start: f64, end: f64) -> bool {
        self.windows
            .iter()
            .any(|&(ws, we)| ws <= start && we >= end)
    }

    fn insert(&mut self, start: f64, end: f64, mut kfs: Vec<f64>) {
        self.windows.push((start, end));
        self.windows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::with_capacity(self.windows.len());
        for (ws, we) in self.windows.drain(..) {
            if let Some(last) = merged.last_mut()
                && ws <= last.1 + 0.1
            {
                last.1 = last.1.max(we);
                continue;
            }
            merged.push((ws, we));
        }
        self.windows = merged;
        self.keyframes.append(&mut kfs);
        self.keyframes.sort_by(|a, b| a.total_cmp(b));
        self.keyframes.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    }

    fn find_next(&self, from_sec: f64) -> Option<f64> {
        self.keyframes
            .iter()
            .copied()
            .find(|&kf| kf > from_sec + 0.02)
    }

    fn find_prev(&self, from_sec: f64) -> Option<f64> {
        let target = (from_sec - 0.05).max(0.0);
        if target <= 0.01 {
            return Some(0.0);
        }
        self.keyframes
            .iter()
            .rev()
            .copied()
            .find(|&kf| kf <= target + 1e-3)
    }
}

#[derive(Default)]
struct WaveformCache {
    track_id: Option<usize>,
    windows: Vec<WaveformWindow>,
}

impl WaveformCache {
    fn clear(&mut self) {
        self.track_id = None;
        self.windows.clear();
    }

    fn covers(&self, start: f64, end: f64, track_id: Option<usize>) -> bool {
        self.track_id == track_id
            && self
                .windows
                .iter()
                .any(|w| w.start_sec <= start && w.end_sec >= end)
    }

    fn insert(&mut self, track_id: Option<usize>, window: WaveformWindow) {
        if self.track_id != track_id {
            self.windows.clear();
            self.track_id = track_id;
        }
        self.windows.push(window);
        if self.windows.len() > 24 {
            let excess = self.windows.len() - 24;
            self.windows.drain(0..excess);
        }
    }
}

/// Owns background media worker orchestration under Zero-Full-Scan (ADR-0004):
/// opening a file triggers only a header+chapters probe, never full-file scans.
pub struct MediaCoordinator {
    generation: MediaGenerationId,
    media_cancel: Arc<AtomicBool>,
    keyframe_cancel: Mutex<Arc<AtomicBool>>,
    window_cancel: Mutex<Arc<AtomicBool>>,
    frame_window_cancel: Mutex<Arc<AtomicBool>>,
    anchor_frame_cancel: Mutex<Arc<AtomicBool>>,
    gop_batch_cancel: Mutex<Arc<AtomicBool>>,
    detect_cancel: Mutex<Arc<AtomicBool>>,
    waveform_cancel: Mutex<Arc<AtomicBool>>,
    keyframe_cache: Arc<Mutex<KeyframeWindowCache>>,
    waveform_cache: Arc<Mutex<WaveformCache>>,
    export_cancel: Arc<AtomicBool>,
    worker_tx: Sender<WorkerMessage>,
    worker_rx: Receiver<WorkerMessage>,
}

impl Default for MediaCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaCoordinator {
    pub fn new() -> Self {
        let (worker_tx, worker_rx) = bounded(64);
        Self {
            generation: MediaGenerationId(0),
            media_cancel: Arc::new(AtomicBool::new(false)),
            keyframe_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            window_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            frame_window_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            anchor_frame_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            gop_batch_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            detect_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            waveform_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            keyframe_cache: Arc::new(Mutex::new(KeyframeWindowCache::default())),
            waveform_cache: Arc::new(Mutex::new(WaveformCache::default())),
            export_cancel: Arc::new(AtomicBool::new(false)),
            worker_tx,
            worker_rx,
        }
    }

    pub fn current_generation(&self) -> MediaGenerationId {
        self.generation
    }

    /// Cancel any in-flight media workers, bump `MediaGenerationId`, and spawn a header-only probe.
    pub fn begin_media_load(&mut self, path: PathBuf, ctx: egui::Context) -> MediaGenerationId {
        self.media_cancel.store(true, Ordering::Release);
        if let Ok(mut kf_cancel) = self.keyframe_cancel.lock() {
            kf_cancel.store(true, Ordering::Release);
            *kf_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut win_cancel) = self.window_cancel.lock() {
            win_cancel.store(true, Ordering::Release);
            *win_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut fw_cancel) = self.frame_window_cancel.lock() {
            fw_cancel.store(true, Ordering::Release);
            *fw_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut af_cancel) = self.anchor_frame_cancel.lock() {
            af_cancel.store(true, Ordering::Release);
            *af_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut gop_cancel) = self.gop_batch_cancel.lock() {
            gop_cancel.store(true, Ordering::Release);
            *gop_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut det_cancel) = self.detect_cancel.lock() {
            det_cancel.store(true, Ordering::Release);
            *det_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut wf_cancel) = self.waveform_cancel.lock() {
            wf_cancel.store(true, Ordering::Release);
            *wf_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut cache) = self.keyframe_cache.lock() {
            cache.clear();
        }
        if let Ok(mut wf_cache) = self.waveform_cache.lock() {
            wf_cache.clear();
        }
        self.generation = self.generation.next();
        self.media_cancel = Arc::new(AtomicBool::new(false));

        spawn_probe_worker(
            path,
            self.generation,
            Arc::clone(&self.media_cancel),
            self.worker_tx.clone(),
            ctx,
        );
        self.generation
    }

    /// Spawn an on-demand local keyframe lookup around `from_sec` without scanning the whole file.
    pub fn request_keyframe_step(
        &self,
        path: PathBuf,
        from_sec: f64,
        forward: bool,
        ctx: egui::Context,
    ) {
        let generation = self.generation;
        let (win_start, win_end) = if forward {
            ((from_sec - 0.5).max(0.0), from_sec + 15.0)
        } else {
            let target = (from_sec - 0.05).max(0.0);
            ((target - 15.0).max(0.0), target + 0.5)
        };

        // Fast path: reuse cached local keyframe window in RAM (0 ffprobe spawns)
        if let Ok(cache) = self.keyframe_cache.lock()
            && cache.covers(win_start, win_end)
        {
            let hit = if forward {
                cache.find_next(from_sec)
            } else {
                cache.find_prev(from_sec)
            };
            if let Some(target_sec) = hit {
                let _ = self.worker_tx.send(WorkerMessage::KeyframeStepped {
                    generation,
                    target_sec,
                });
                ctx.request_repaint();
            }
            return;
        }

        // Cancel any previous in-flight keyframe step so rapid taps never pile up
        let step_cancel = if let Ok(mut guard) = self.keyframe_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let cache_arc = Arc::clone(&self.keyframe_cache);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok(kfs) =
                query_keyframes_near_cancellable(&path, win_start, win_end, &step_cancel)
                && !step_cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                let found = if let Ok(mut cache) = cache_arc.lock() {
                    cache.insert(win_start, win_end, kfs);
                    if forward {
                        cache.find_next(from_sec)
                    } else {
                        cache.find_prev(from_sec)
                    }
                } else {
                    None
                };
                if let Some(target_sec) = found {
                    let _ = tx.send(WorkerMessage::KeyframeStepped {
                        generation,
                        target_sec,
                    });
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Returns `true` if `[start_sec .. end_sec]` is already covered by the local keyframe cache.
    pub fn covers_keyframe_window(&self, start_sec: f64, end_sec: f64) -> bool {
        self.keyframe_cache
            .lock()
            .is_ok_and(|c| c.covers(start_sec.max(0.0), end_sec.max(start_sec)))
    }

    /// Returns a sorted snapshot of all cached local keyframes for the current media generation.
    pub fn cached_keyframes_snapshot(&self) -> Vec<f64> {
        self.keyframe_cache
            .lock()
            .map(|c| c.keyframes.clone())
            .unwrap_or_default()
    }

    /// Spawn a debounced, cancellable local keyframe window query for the visible zoomed timeline.
    pub fn request_keyframe_window(
        &self,
        path: PathBuf,
        start_sec: f64,
        end_sec: f64,
        ctx: egui::Context,
    ) {
        let win_start = start_sec.max(0.0);
        let win_end = end_sec.max(win_start + 1.0);
        if self.covers_keyframe_window(win_start, win_end) {
            return;
        }
        let generation = self.generation;
        let win_cancel = if let Ok(mut guard) = self.window_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let cache_arc = Arc::clone(&self.keyframe_cache);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok(kfs) =
                query_keyframes_near_cancellable(&path, win_start, win_end, &win_cancel)
                && !win_cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                if let Ok(mut cache) = cache_arc.lock() {
                    cache.insert(win_start, win_end, kfs);
                }
                let _ = tx.send(WorkerMessage::KeyframeWindowLoaded { generation });
                ctx.request_repaint();
            }
        });
    }

    /// Spawn a cancellable local GOP `I/P/B` frame metadata query around `center_sec`.
    pub fn request_local_frame_window(&self, path: PathBuf, center_sec: f64, ctx: egui::Context) {
        let generation = self.generation;
        let cancel = if let Ok(mut guard) = self.frame_window_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok(frames) = query_local_frame_window_cancellable(&path, center_sec, &cancel)
                && !cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                let _ = tx.send(WorkerMessage::FrameWindowLoaded { generation, frames });
                ctx.request_repaint();
            }
        });
    }

    /// Spawn a cancellable single-frame RGBA decode for the stationary side of the 2-Up viewer.
    pub fn request_anchor_frame(
        &self,
        path: PathBuf,
        pts_sec: f64,
        max_width: u32,
        ctx: egui::Context,
    ) {
        let generation = self.generation;
        let cancel = if let Ok(mut guard) = self.anchor_frame_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok((width, height, rgba)) =
                extract_single_frame_rgba_cancellable(&path, pts_sec, max_width, &cancel)
                && !cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                let _ = tx.send(WorkerMessage::AnchorFrameLoaded {
                    generation,
                    pts_sec,
                    width,
                    height,
                    rgba,
                });
                ctx.request_repaint();
            }
        });
    }

    /// Spawn a cancellable intra-GOP batch RGBA decode for the UI ring buffer.
    pub fn request_gop_batch(
        &self,
        path: PathBuf,
        start_sec: f64,
        max_frames: usize,
        src_w: u32,
        src_h: u32,
        ctx: egui::Context,
    ) {
        let generation = self.generation;
        let cancel = if let Ok(mut guard) = self.gop_batch_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok(frames) =
                decode_gop_frames_cancellable(&path, start_sec, max_frames, src_w, src_h, &cancel)
                && !cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                let _ = tx.send(WorkerMessage::GopBatchLoaded { generation, frames });
                ctx.request_repaint();
            }
        });
    }

    /// Start a new background export job with a fresh cancellation token.
    pub fn start_export(&mut self, cfg: ExportJobConfig, ctx: egui::Context) {
        self.export_cancel = Arc::new(AtomicBool::new(false));
        spawn_export_worker(
            cfg,
            Arc::clone(&self.export_cancel),
            self.worker_tx.clone(),
            ctx,
        );
    }

    /// Request cancellation of the active export job.
    /// Spawn an opt-in single-pass FFmpeg content detection worker (silence, black frames, or scene cuts).
    /// Spawn an opt-in multi-signal scene-cut detection worker with custom settings.
    pub fn request_scene_detection(
        &self,
        path: PathBuf,
        duration_sec: f64,
        params: SceneDetectParams,
        ctx: egui::Context,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.detect_cancel.lock() {
            guard.store(true, Ordering::Release);
            *guard = Arc::clone(&cancel);
        }
        let gen_id = self.generation;
        let tx = self.worker_tx.clone();
        let kind = DetectionKind::SceneCuts;
        thread::spawn(move || {
            let result = detect_scene_cuts_with_progress(
                &path,
                duration_sec,
                &params,
                &cancel,
                &|fraction| {
                    if !cancel.load(Ordering::Acquire) {
                        let _ = tx.send(WorkerMessage::ContentDetectionProgress {
                            generation: gen_id,
                            kind,
                            fraction,
                        });
                        ctx.request_repaint();
                    }
                },
            );
            if !cancel.load(Ordering::Acquire) {
                let _ = tx.send(WorkerMessage::ContentDetected {
                    generation: gen_id,
                    kind,
                    result,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn request_content_detection(
        &self,
        path: PathBuf,
        kind: DetectionKind,
        duration_sec: f64,
        ctx: egui::Context,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.detect_cancel.lock() {
            guard.store(true, Ordering::Release);
            *guard = Arc::clone(&cancel);
        }
        let gen_id = self.generation;
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            let result =
                detect_content_with_progress(&path, kind, duration_sec, &cancel, &|fraction| {
                    if !cancel.load(Ordering::Acquire) {
                        let _ = tx.send(WorkerMessage::ContentDetectionProgress {
                            generation: gen_id,
                            kind,
                            fraction,
                        });
                        ctx.request_repaint();
                    }
                });
            if !cancel.load(Ordering::Acquire) {
                let _ = tx.send(WorkerMessage::ContentDetected {
                    generation: gen_id,
                    kind,
                    result,
                });
                ctx.request_repaint();
            }
        });
    }

    /// Returns `true` if `[start_sec .. end_sec]` for `audio_track_id` is already covered in RAM.
    pub fn covers_waveform_window(
        &self,
        start_sec: f64,
        end_sec: f64,
        audio_track_id: Option<usize>,
    ) -> bool {
        self.waveform_cache
            .lock()
            .is_ok_and(|c| c.covers(start_sec.max(0.0), end_sec.max(start_sec), audio_track_id))
    }

    /// Clear in-RAM waveform peaks (e.g. when switching preview audio track).
    pub fn clear_waveform_cache(&self) {
        if let Ok(mut wf_cancel) = self.waveform_cancel.lock() {
            wf_cancel.store(true, Ordering::Release);
            *wf_cancel = Arc::new(AtomicBool::new(false));
        }
        if let Ok(mut cache) = self.waveform_cache.lock() {
            cache.clear();
        }
    }

    /// Return a snapshot of cached waveform windows for timeline rendering.
    pub fn cached_waveforms_snapshot(&self) -> Vec<WaveformWindow> {
        self.waveform_cache
            .lock()
            .map(|c| c.windows.clone())
            .unwrap_or_default()
    }

    /// Spawn a cancellable, windowed audio waveform extraction for the visible timeline range.
    pub fn request_waveform_window(
        &self,
        path: PathBuf,
        start_sec: f64,
        end_sec: f64,
        audio_track_id: Option<usize>,
        ctx: egui::Context,
    ) {
        let win_start = start_sec.max(0.0);
        let win_end = end_sec.max(win_start + 1.0);
        if self.covers_waveform_window(win_start, win_end, audio_track_id) {
            return;
        }
        let generation = self.generation;
        let wf_cancel = if let Ok(mut guard) = self.waveform_cancel.lock() {
            guard.store(true, Ordering::Release);
            let next = Arc::new(AtomicBool::new(false));
            *guard = Arc::clone(&next);
            next
        } else {
            Arc::clone(&self.media_cancel)
        };
        let media_cancel = Arc::clone(&self.media_cancel);
        let cache_arc = Arc::clone(&self.waveform_cache);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            if let Ok(window) = extract_waveform_window_cancellable(
                &path,
                win_start,
                win_end,
                audio_track_id,
                &wf_cancel,
            ) && !wf_cancel.load(Ordering::Acquire)
                && !media_cancel.load(Ordering::Acquire)
            {
                if let Ok(mut cache) = cache_arc.lock() {
                    cache.insert(audio_track_id, window.clone());
                }
                let _ = tx.send(WorkerMessage::WaveformWindowLoaded { generation, window });
                ctx.request_repaint();
            }
        });
    }

    pub fn cancel_content_detection(&self) {
        if let Ok(mut guard) = self.detect_cancel.lock() {
            guard.store(true, Ordering::Release);
            *guard = Arc::new(AtomicBool::new(false));
        }
    }

    pub fn cancel_export(&self) {
        self.export_cancel.store(true, Ordering::Release);
    }

    /// Request cancellation of all active media and export workers (called on app exit).
    pub fn cancel_all(&self) {
        self.media_cancel.store(true, Ordering::Release);
        if let Ok(kf_cancel) = self.keyframe_cancel.lock() {
            kf_cancel.store(true, Ordering::Release);
        }
        if let Ok(win_cancel) = self.window_cancel.lock() {
            win_cancel.store(true, Ordering::Release);
        }
        if let Ok(fw_cancel) = self.frame_window_cancel.lock() {
            fw_cancel.store(true, Ordering::Release);
        }
        if let Ok(af_cancel) = self.anchor_frame_cancel.lock() {
            af_cancel.store(true, Ordering::Release);
        }
        if let Ok(gop_cancel) = self.gop_batch_cancel.lock() {
            gop_cancel.store(true, Ordering::Release);
        }
        if let Ok(det_cancel) = self.detect_cancel.lock() {
            det_cancel.store(true, Ordering::Release);
        }
        if let Ok(wf_cancel) = self.waveform_cancel.lock() {
            wf_cancel.store(true, Ordering::Release);
        }
        self.export_cancel.store(true, Ordering::Release);
    }

    /// Drain worker messages, drop stale-generation results, and return clean UI events.
    pub fn poll(&mut self) -> Vec<CoordinatorEvent> {
        let mut events = Vec::new();
        while let Ok(msg) = self.worker_rx.try_recv() {
            match msg {
                WorkerMessage::ProbeComplete { generation, result } => {
                    if generation != self.generation {
                        continue;
                    }
                    match result {
                        Ok(info) => {
                            if !info.keyframes.is_empty()
                                && let Ok(mut cache) = self.keyframe_cache.lock()
                            {
                                cache.insert(0.0, f64::INFINITY, info.keyframes.clone());
                            }
                            events.push(CoordinatorEvent::ProbeLoaded(info));
                        }
                        Err(e) => events.push(CoordinatorEvent::ProbeFailed(e)),
                    }
                }
                WorkerMessage::KeyframeStepped {
                    generation,
                    target_sec,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::KeyframeStepped(target_sec));
                }
                WorkerMessage::KeyframeWindowLoaded { generation } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::KeyframeWindowLoaded);
                }
                WorkerMessage::FrameWindowLoaded { generation, frames } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::FrameWindowLoaded(frames));
                }
                WorkerMessage::AnchorFrameLoaded {
                    generation,
                    pts_sec,
                    width,
                    height,
                    rgba,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::AnchorFrameLoaded {
                        pts_sec,
                        width,
                        height,
                        rgba,
                    });
                }
                WorkerMessage::GopBatchLoaded { generation, frames } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::GopBatchLoaded(frames));
                }
                WorkerMessage::ContentDetectionProgress {
                    generation,
                    kind,
                    fraction,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::ContentDetectionProgress { kind, fraction });
                }
                WorkerMessage::ContentDetected {
                    generation,
                    kind,
                    result,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::ContentDetected { kind, result });
                }
                WorkerMessage::WaveformWindowLoaded { generation, window } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::WaveformWindowLoaded(window));
                }
                WorkerMessage::ExportProgress { fraction, status } => {
                    events.push(CoordinatorEvent::ExportProgress { fraction, status });
                }
                WorkerMessage::ExportFinished { result } => {
                    events.push(CoordinatorEvent::ExportFinished(result));
                }
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stale_generation_messages_are_fenced() {
        let mut coord = MediaCoordinator::new();
        coord.generation = MediaGenerationId(2);

        coord
            .worker_tx
            .send(WorkerMessage::KeyframeStepped {
                generation: MediaGenerationId(1),
                target_sec: 10.0,
            })
            .unwrap();
        coord
            .worker_tx
            .send(WorkerMessage::ProbeComplete {
                generation: MediaGenerationId(1),
                result: Err("stale error".to_string()),
            })
            .unwrap();
        coord
            .worker_tx
            .send(WorkerMessage::KeyframeStepped {
                generation: MediaGenerationId(2),
                target_sec: 42.5,
            })
            .unwrap();

        let events = coord.poll();
        assert_eq!(events.len(), 1);
        match &events[0] {
            CoordinatorEvent::KeyframeStepped(t) => assert!((*t - 42.5).abs() < 1e-6),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn test_cancel_all_sets_both_tokens() {
        let coord = MediaCoordinator::new();
        assert!(!coord.media_cancel.load(Ordering::Acquire));
        assert!(!coord.export_cancel.load(Ordering::Acquire));

        coord.cancel_export();
        assert!(!coord.media_cancel.load(Ordering::Acquire));
        assert!(coord.export_cancel.load(Ordering::Acquire));

        coord.cancel_all();
        assert!(coord.media_cancel.load(Ordering::Acquire));
        assert!(coord.export_cancel.load(Ordering::Acquire));
    }
}
