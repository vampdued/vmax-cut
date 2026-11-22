//! Deep pure-Rust `EditingSession` module encapsulating clip editing state, undo orchestration,
//! selection invariants, project persistence, and clip playback queueing.
//!
//! Extracted from `VmaxCutApp` so multi-step editing workflows are 100% headless testable
//! through one small interface without booting `eframe` or `egui`.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::core::models::{CutMode, Segment};
use crate::core::segment_store::SegmentStore;
use crate::core::timecode::{SnapDirection, clamp_time, snap_to_nearest_keyframe};
use crate::core::undo::{UndoCommand, UndoStack};

/// Playback action requested by `EditingSession::tick_playback_queue`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QueueStep {
    None,
    SeekAndPlay(f64),
    Pause,
}

/// Complete non-UI editing state for an open VMAX Cut project.
#[derive(Debug, Default)]
pub struct EditingSession {
    pub store: SegmentStore,
    pub undo: UndoStack,
    pub selected_uids: HashSet<String>,
    pub pending_in: Option<f64>,
    pub playback_queue: VecDeque<(f64, f64)>,
    pub current_project_path: Option<PathBuf>,
}

impl EditingSession {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reset transient playback/in-point state for a newly loaded media file, optionally clearing
    /// segments, undo history, selection, and current project path.
    pub fn reset_for_new_media(&mut self, clear_segments: bool) {
        self.pending_in = None;
        self.playback_queue.clear();
        if clear_segments {
            self.current_project_path = None;
            self.store.clear();
            self.undo.clear();
            self.selected_uids.clear();
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.undo.is_dirty()
    }

    pub fn set_cut_mode(&mut self, mode: CutMode) {
        self.store.cut_mode = mode;
    }

    /// Load a VMAX Cut JSON project file, replacing segments and returning the referenced video path.
    pub fn load_project_from_file(
        &mut self,
        path: &Path,
        fallback_fps: f64,
    ) -> Result<PathBuf, String> {
        let (video_path, cut_mode, segments) = SegmentStore::load_project_json(path, fallback_fps)?;
        self.current_project_path = Some(path.to_path_buf());
        self.pending_in = None;
        self.playback_queue.clear();
        self.store.cut_mode = cut_mode;
        self.store.replace_all(segments);
        self.undo.clear();
        self.undo.mark_clean();
        self.selected_uids.clear();
        Ok(PathBuf::from(video_path))
    }

    /// Save the current project JSON and mark the undo stack clean.
    pub fn save_project_to_file(&mut self, path: &Path, video_path: &Path) -> Result<(), String> {
        self.store.save_project_json(path, video_path)?;
        self.current_project_path = Some(path.to_path_buf());
        self.undo.mark_clean();
        Ok(())
    }

    /// Import segments from CSV via an undoable `Replace` command.
    pub fn import_csv_from_file(&mut self, path: &Path, fps: f64) -> Result<usize, String> {
        let imported = SegmentStore::parse_csv(path, fps)?;
        let count = imported.len();
        let clip_word = if count == 1 { "Clip" } else { "Clips" };
        let cmd = UndoCommand::Replace {
            label: format!("Import {count} CSV {clip_word}"),
            new_segments: imported,
            old_segments: Vec::new(),
        };
        self.undo.push(cmd, &mut self.store)?;
        self.selected_uids.clear();
        Ok(self.store.len())
    }

    /// Mark an In point (optionally snapped to the nearest preceding keyframe).
    pub fn mark_in(
        &mut self,
        time_sec: f64,
        duration: f64,
        snap_keyframes: bool,
        keyframes: &[f64],
    ) -> f64 {
        let mut t = clamp_time(time_sec, duration);
        if snap_keyframes && !keyframes.is_empty() {
            t = snap_to_nearest_keyframe(t, keyframes, None, SnapDirection::Before);
        }
        self.pending_in = Some(t);
        t
    }

    /// Complete the pending In point into a new clip segment and select it.
    pub fn mark_out(&mut self, time_sec: f64, duration: f64) -> Result<String, String> {
        let Some(in_sec) = self.pending_in.take() else {
            return Err("Press I to mark In point first.".to_string());
        };
        let out_sec = clamp_time(time_sec, duration);
        let (s, e) = if out_sec >= in_sec {
            (in_sec, out_sec)
        } else {
            (out_sec, in_sec)
        };
        let color = self.store.next_color();
        let seg = Segment::new(s, e, color, "");
        let uid = seg.uid.clone();
        self.undo.push(
            UndoCommand::Add {
                segment: seg,
                index: None,
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        self.selected_uids.insert(uid.clone());
        Ok(uid)
    }

    /// Split the single selected clip at `at_sec`.
    pub fn split_selected(&mut self, at_sec: f64) -> Result<(), String> {
        if self.selected_uids.len() != 1 {
            return Ok(());
        }
        let uid = self.selected_uids.iter().next().unwrap().clone();
        let (left, right) = self.store.compute_split(&uid, at_sec)?;
        self.undo.push(
            UndoCommand::Split {
                uid,
                left,
                right,
                removed: Vec::new(),
            },
            &mut self.store,
        )
    }

    /// Merge all selected adjacent/overlapping clips and select the merged result.
    pub fn merge_selected(&mut self) -> Result<String, String> {
        let uids: Vec<String> = self.selected_uids.iter().cloned().collect();
        let merged = self.store.compute_merge(&uids, 0.05)?;
        let merged_uid = merged.uid.clone();
        self.undo.push(
            UndoCommand::Merge {
                uids,
                merged,
                removed: Vec::new(),
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        self.selected_uids.insert(merged_uid.clone());
        Ok(merged_uid)
    }

    /// Delete all currently selected clips and clear the selection.
    pub fn delete_selected(&mut self) -> Result<usize, String> {
        if self.selected_uids.is_empty() {
            return Ok(0);
        }
        let uids: Vec<String> = self.selected_uids.iter().cloned().collect();
        let count = uids.len();
        self.undo.push(
            UndoCommand::Delete {
                uids,
                removed: Vec::new(),
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        Ok(count)
    }

    /// Recolor all selected clips in a single atomic undo batch.
    pub fn recolor_selected(&mut self, color: &str) -> Result<usize, String> {
        let mut cmds = Vec::new();
        for uid in &self.selected_uids {
            if let Some((_, seg)) = self.store.get_by_uid(uid) {
                let mut updated = seg.clone();
                updated.color = color.to_string();
                cmds.push(UndoCommand::Update {
                    uid: uid.clone(),
                    new_segment: updated,
                    old_segment: None,
                });
            }
        }
        if cmds.is_empty() {
            return Ok(0);
        }
        let count = cmds.len();
        let label = format!(
            "Recolor {count} {}",
            if count == 1 { "Clip" } else { "Clips" }
        );
        self.undo.push(
            UndoCommand::Batch {
                label,
                commands: cmds,
            },
            &mut self.store,
        )?;
        Ok(count)
    }

    pub fn undo(&mut self) -> Result<Option<String>, String> {
        self.undo.undo(&mut self.store)
    }

    pub fn redo(&mut self) -> Result<Option<String>, String> {
        self.undo.redo(&mut self.store)
    }

    /// Queue a single clip for playback and return its start timestamp.
    pub fn queue_clip(&mut self, uid: &str) -> Option<f64> {
        let (_, seg) = self.store.get_by_uid(uid)?;
        let (s, e) = (seg.start_sec, seg.end_sec);
        self.playback_queue.clear();
        self.playback_queue.push_back((s, e));
        Some(s)
    }

    /// Queue all active export ranges for sequential preview and return the first start timestamp.
    pub fn queue_preview_all(&mut self, duration: f64) -> Option<f64> {
        let ranges = self.store.export_ranges(duration);
        if ranges.is_empty() {
            return None;
        }
        self.playback_queue = ranges.into();
        self.playback_queue.front().map(|&(s, _)| s)
    }

    /// Advance or loop the active clip playback queue based on current `time_pos`.
    pub fn tick_playback_queue(&mut self, time_pos: f64, loop_clip: bool) -> QueueStep {
        let Some(&(start, end)) = self.playback_queue.front() else {
            return QueueStep::None;
        };
        if time_pos >= end - 0.03 {
            if loop_clip && self.playback_queue.len() == 1 {
                return QueueStep::SeekAndPlay(start);
            }
            self.playback_queue.pop_front();
            if let Some(&(next_start, _)) = self.playback_queue.front() {
                QueueStep::SeekAndPlay(next_start)
            } else {
                QueueStep::Pause
            }
        } else if time_pos < start - 0.25 {
            QueueStep::SeekAndPlay(start)
        } else {
            QueueStep::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mark_in_out_split_merge_delete_and_undo_redo_workflow() {
        let mut session = EditingSession::new();
        assert!(session.mark_out(5.0, 60.0).is_err());

        session.mark_in(2.0, 60.0, false, &[]);
        let uid = session.mark_out(10.0, 60.0).unwrap();
        assert_eq!(session.store.len(), 1);
        assert!(session.selected_uids.contains(&uid));
        assert!(session.is_dirty());

        // Split at 6.0s -> 2 clips
        session.split_selected(6.0).unwrap();
        assert_eq!(session.store.len(), 2);

        // Select both and merge -> back to 1 clip [2..10]
        session.selected_uids = session
            .store
            .segments()
            .iter()
            .map(|s| s.uid.clone())
            .collect();
        let merged_uid = session.merge_selected().unwrap();
        assert_eq!(session.store.len(), 1);
        assert!(session.selected_uids.contains(&merged_uid));

        // Delete and undo -> clip restored
        assert_eq!(session.delete_selected().unwrap(), 1);
        assert!(session.store.is_empty());
        assert!(session.selected_uids.is_empty());

        session.undo().unwrap();
        assert_eq!(session.store.len(), 1);
        session.redo().unwrap();
        assert!(session.store.is_empty());
    }

    #[test]
    fn test_mark_in_snaps_to_keyframe_when_enabled() {
        let mut session = EditingSession::new();
        let kfs = vec![0.0, 2.5, 5.0, 7.5];
        let snapped = session.mark_in(4.2, 30.0, true, &kfs);
        assert!((snapped - 2.5).abs() < 1e-6);
        assert_eq!(session.pending_in, Some(snapped));
    }

    #[test]
    fn test_recolor_selected_batches_undo_cleanly() {
        let mut session = EditingSession::new();
        session.mark_in(1.0, 60.0, false, &[]);
        let u1 = session.mark_out(4.0, 60.0).unwrap();
        session.mark_in(6.0, 60.0, false, &[]);
        let u2 = session.mark_out(9.0, 60.0).unwrap();
        session.selected_uids = [u1.clone(), u2.clone()].into_iter().collect();

        assert_eq!(session.recolor_selected("#FF453A").unwrap(), 2);
        assert_eq!(session.store.get_by_uid(&u1).unwrap().1.color, "#FF453A");
        assert_eq!(session.store.get_by_uid(&u2).unwrap().1.color, "#FF453A");

        // Single undo reverts both clips
        session.undo().unwrap();
        assert_ne!(session.store.get_by_uid(&u1).unwrap().1.color, "#FF453A");
        assert_ne!(session.store.get_by_uid(&u2).unwrap().1.color, "#FF453A");
    }

    #[test]
    fn test_playback_queue_advances_and_loops() {
        let mut session = EditingSession::new();
        session.mark_in(2.0, 60.0, false, &[]);
        let u1 = session.mark_out(5.0, 60.0).unwrap();
        session.mark_in(10.0, 60.0, false, &[]);
        let _u2 = session.mark_out(14.0, 60.0).unwrap();

        // Single clip loop
        assert_eq!(session.queue_clip(&u1), Some(2.0));
        assert_eq!(
            session.tick_playback_queue(4.98, true),
            QueueStep::SeekAndPlay(2.0)
        );
        assert_eq!(session.tick_playback_queue(4.98, false), QueueStep::Pause);

        // Multi-clip preview_all
        assert_eq!(session.queue_preview_all(60.0), Some(2.0));
        assert_eq!(
            session.tick_playback_queue(4.99, false),
            QueueStep::SeekAndPlay(10.0)
        );
        assert_eq!(session.tick_playback_queue(13.99, false), QueueStep::Pause);
    }
}
