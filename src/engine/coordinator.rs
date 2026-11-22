//! Deep `MediaCoordinator` module owning background worker channels, `MediaGenerationId` fencing,
//! cancellation tokens, and probe-to-thumbnail/waveform fan-out.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::core::models::{ExportJobConfig, MediaGenerationId, MediaInfo};
use crate::engine::WorkerMessage;
use crate::engine::export_runner::spawn_export_worker;
use crate::engine::probe::spawn_probe_worker;
use crate::engine::thumbnails::spawn_thumbnail_worker;
use crate::engine::waveform::spawn_waveform_worker;

/// Generation-verified events delivered from `MediaCoordinator::poll` to the UI shell.
#[derive(Debug)]
pub enum CoordinatorEvent {
    ProbeLoaded(Arc<MediaInfo>),
    ProbeFailed(String),
    ThumbnailsReady {
        generation: MediaGenerationId,
        frames: Vec<(f64, Vec<u8>, u32, u32)>,
    },
    WaveformProgress {
        peaks: Vec<f32>,
        finished: bool,
    },
    ExportProgress {
        fraction: f32,
        status: String,
    },
    ExportFinished(Result<Vec<PathBuf>, String>),
}

/// Owns background media worker orchestration so `VmaxCutApp` never touches channels,
/// generation numbers, or `AtomicBool` cancellation flags directly.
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

    /// Cancel any in-flight media workers, bump `MediaGenerationId`, and spawn a new probe worker.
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

    /// Drain worker messages, drop stale-generation results, automatically fan out thumbnail &
    /// waveform workers after a successful probe, and return clean UI events.
    pub fn poll(&mut self, cache_max_bytes: u64, ctx: &egui::Context) -> Vec<CoordinatorEvent> {
        let mut events = Vec::new();
        while let Ok(msg) = self.worker_rx.try_recv() {
            match msg {
                WorkerMessage::ProbeComplete { generation, result } => {
                    if generation != self.generation {
                        continue;
                    }
                    match result {
                        Ok(info) => {
                            let path = info.path.clone();
                            let dur = info.duration;
                            spawn_thumbnail_worker(
                                path.clone(),
                                dur,
                                cache_max_bytes,
                                generation,
                                Arc::clone(&self.media_cancel),
                                self.worker_tx.clone(),
                                ctx.clone(),
                            );
                            spawn_waveform_worker(
                                path,
                                dur,
                                generation,
                                Arc::clone(&self.media_cancel),
                                self.worker_tx.clone(),
                                ctx.clone(),
                            );
                            events.push(CoordinatorEvent::ProbeLoaded(info));
                        }
                        Err(e) => events.push(CoordinatorEvent::ProbeFailed(e)),
                    }
                }
                WorkerMessage::ThumbnailsReady { generation, frames } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::ThumbnailsReady { generation, frames });
                }
                WorkerMessage::WaveformProgress {
                    generation,
                    peaks,
                    finished,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    events.push(CoordinatorEvent::WaveformProgress { peaks, finished });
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

        // Stale generation 1 waveform & probe error must be dropped
        coord
            .worker_tx
            .send(WorkerMessage::WaveformProgress {
                generation: MediaGenerationId(1),
                peaks: vec![0.5],
                finished: true,
            })
            .unwrap();
        coord
            .worker_tx
            .send(WorkerMessage::ProbeComplete {
                generation: MediaGenerationId(1),
                result: Err("stale error".to_string()),
            })
            .unwrap();
        // Current generation 2 waveform must pass through
        coord
            .worker_tx
            .send(WorkerMessage::WaveformProgress {
                generation: MediaGenerationId(2),
                peaks: vec![0.8],
                finished: false,
            })
            .unwrap();

        let ctx = egui::Context::default();
        let events = coord.poll(64 * 1024 * 1024, &ctx);
        assert_eq!(events.len(), 1);
        match &events[0] {
            CoordinatorEvent::WaveformProgress { peaks, finished } => {
                assert_eq!(peaks, &vec![0.8]);
                assert!(!finished);
            }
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
