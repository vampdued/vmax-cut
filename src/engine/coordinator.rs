//! Deep `MediaCoordinator` module owning background worker channels, `MediaGenerationId` fencing,
//! cancellation tokens, Zero-Full-Scan header probing, and on-demand local keyframe stepping.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::core::models::{ExportJobConfig, MediaGenerationId, MediaInfo};
use crate::engine::WorkerMessage;
use crate::engine::export_runner::spawn_export_worker;
use crate::engine::probe::{
    find_next_keyframe_cancellable, find_preceding_keyframe_cancellable, spawn_probe_worker,
};

/// Generation-verified events delivered from `MediaCoordinator::poll` to the UI shell.
#[derive(Debug)]
pub enum CoordinatorEvent {
    ProbeLoaded(Arc<MediaInfo>),
    ProbeFailed(String),
    KeyframeStepped(f64),
    ExportProgress { fraction: f32, status: String },
    ExportFinished(Result<Vec<PathBuf>, String>),
}

/// Owns background media worker orchestration under Zero-Full-Scan (ADR-0004):
/// opening a file triggers only a header+chapters probe, never full-file scans.
pub struct MediaCoordinator {
    generation: MediaGenerationId,
    media_cancel: Arc<AtomicBool>,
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
        let cancel = Arc::clone(&self.media_cancel);
        let tx = self.worker_tx.clone();
        thread::spawn(move || {
            let found = if forward {
                find_next_keyframe_cancellable(&path, from_sec, &cancel)
            } else {
                find_preceding_keyframe_cancellable(&path, (from_sec - 0.05).max(0.0), &cancel)
            };
            if let Ok(Some(target_sec)) = found
                && !cancel.load(Ordering::Acquire)
            {
                let _ = tx.send(WorkerMessage::KeyframeStepped {
                    generation,
                    target_sec,
                });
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
    pub fn cancel_export(&self) {
        self.export_cancel.store(true, Ordering::Release);
    }

    /// Request cancellation of all active media and export workers (called on app exit).
    pub fn cancel_all(&self) {
        self.media_cancel.store(true, Ordering::Release);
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
                        Ok(info) => events.push(CoordinatorEvent::ProbeLoaded(info)),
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
