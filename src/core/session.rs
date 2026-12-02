//! Deep pure-Rust `EditingSession` module encapsulating clip editing state, undo orchestration,
//! selection invariants, project persistence, and clip playback queueing.
//!
//! Extracted from `VmaxCutApp` so multi-step editing workflows are 100% headless testable
//! through one small interface without booting `eframe` or `egui`.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::core::models::{ChapterInfo, CutMode, ProjectExtras, Segment, SegmentRecord};
use crate::core::segment_store::{LoadedProject, MIN_SEGMENT_DURATION, SegmentStore};

const DURATION_EPSILON: f64 = 1e-6;
use crate::core::timecode::{
    SnapDirection, clamp_time, min_frame_duration, quantize_to_frame, snap_to_nearest_keyframe,
};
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
    store: SegmentStore,
    undo: UndoStack,
    selected_uids: HashSet<String>,
    selection_anchor_uid: Option<String>,
    pending_in: Option<f64>,
    playback_queue: VecDeque<(f64, f64)>,
    current_project_path: Option<PathBuf>,
    pending_v1_records: Option<Vec<SegmentRecord>>,
    media_fps: f64,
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
        self.media_fps = 0.0;
        if clear_segments {
            self.current_project_path = None;
            self.pending_v1_records = None;
            self.store.clear();
            self.undo.clear();
            self.selected_uids.clear();
            self.selection_anchor_uid = None;
        }
    }

    pub fn set_media_fps(&mut self, fps: f64) {
        self.media_fps = if fps.is_finite() && fps > 0.0 {
            fps
        } else {
            0.0
        };
    }

    pub fn quantize_for_media(&self, sec: f64, duration: f64) -> f64 {
        quantize_to_frame(sec, duration, self.media_fps)
    }

    pub fn min_segment_duration(&self) -> f64 {
        min_frame_duration(self.media_fps)
    }

    pub fn is_dirty(&self) -> bool {
        self.undo.is_dirty()
    }

    pub fn edit_revision(&self) -> u64 {
        self.undo.revision()
    }

    pub fn set_cut_mode(&mut self, mode: CutMode) {
        let old_mode = self.store.cut_mode;
        if old_mode == mode {
            return;
        }
        let _ = self.undo.push(
            UndoCommand::SetCutMode {
                new_mode: mode,
                old_mode,
            },
            &mut self.store,
        );
    }

    pub fn segments(&self) -> &[Segment] {
        self.store.segments()
    }

    pub fn segment_count(&self) -> usize {
        self.store.len()
    }

    pub fn is_empty(&self) -> bool {
        self.store.is_empty()
    }

    pub fn enabled_count(&self) -> usize {
        self.store.enabled_count()
    }

    pub fn enabled_duration(&self) -> f64 {
        self.store.enabled_duration()
    }

    pub fn cut_mode(&self) -> CutMode {
        self.store.cut_mode
    }

    pub fn selected_uids(&self) -> &HashSet<String> {
        &self.selected_uids
    }

    pub fn selected_count(&self) -> usize {
        self.selected_uids.len()
    }

    pub fn is_selected(&self, uid: &str) -> bool {
        self.selected_uids.contains(uid)
    }

    pub fn first_selected_uid(&self) -> Option<&str> {
        self.selected_uids.iter().next().map(String::as_str)
    }

    pub fn get_segment(&self, uid: &str) -> Option<&Segment> {
        self.store.get_by_uid(uid).map(|(_, s)| s)
    }

    pub fn pending_in(&self) -> Option<f64> {
        self.pending_in
    }

    pub fn cancel_pending_in(&mut self) {
        self.pending_in = None;
    }

    pub fn set_pending_in(&mut self, value: Option<f64>) {
        self.pending_in = value;
    }

    pub fn current_project_path(&self) -> Option<&Path> {
        self.current_project_path.as_deref()
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    pub fn export_ranges(&self, media_duration: f64) -> Vec<(f64, f64)> {
        self.store.export_ranges(media_duration)
    }

    pub fn export_ranges_with_scope(
        &self,
        media_duration: f64,
        checked_only: bool,
    ) -> Vec<(f64, f64)> {
        self.store
            .export_ranges_with_scope(media_duration, checked_only)
    }

    pub fn export_ranges_with_names(
        &self,
        media_duration: f64,
        checked_only: bool,
    ) -> Vec<(f64, f64, String)> {
        self.store
            .export_ranges_with_names(media_duration, checked_only)
    }

    /// Return the nearest segment boundary strictly before `time_pos`.
    pub fn prev_boundary(&self, time_pos: f64) -> Option<f64> {
        self.store
            .sorted_boundaries()
            .into_iter()
            .rev()
            .find(|&b| b < time_pos - 0.05)
    }

    /// Return the nearest segment boundary strictly after `time_pos`.
    pub fn next_boundary(&self, time_pos: f64) -> Option<f64> {
        self.store
            .sorted_boundaries()
            .into_iter()
            .find(|&b| b > time_pos + 0.05)
    }

    /// Replace segments and select the first clip (used by automated screenshot/demo harness).
    pub fn load_demo_segments(&mut self, segments: Vec<Segment>) {
        self.store.replace_all(segments);
        self.undo.clear();
        self.selected_uids.clear();
        self.selection_anchor_uid = None;
        if let Some(first) = self.store.segments().first() {
            self.selected_uids.insert(first.uid.clone());
            self.selection_anchor_uid = Some(first.uid.clone());
        }
    }

    /// Undoably trim an existing segment's `[start_sec, end_sec]` bounds.
    pub fn trim_segment(&mut self, uid: &str, start_sec: f64, end_sec: f64) -> Result<(), String> {
        let (_, existing) = self
            .store
            .get_by_uid(uid)
            .ok_or_else(|| "Segment not found.".to_string())?;
        let mut updated = existing.clone();
        let q_start = if self.media_fps > 0.0 {
            quantize_to_frame(start_sec, f64::MAX, self.media_fps)
        } else {
            start_sec
        };
        let q_end = if self.media_fps > 0.0 {
            quantize_to_frame(end_sec, f64::MAX, self.media_fps)
                .max(q_start + self.min_segment_duration())
        } else {
            end_sec
        };
        updated.start_sec = q_start;
        updated.end_sec = q_end;
        self.undo.push(
            UndoCommand::Update {
                uid: uid.to_string(),
                new_segment: updated,
                old_segment: None,
            },
            &mut self.store,
        )
    }

    /// Undoably update a segment's name and `[start_sec, end_sec]` bounds from the Inspector.
    pub fn update_segment(
        &mut self,
        uid: &str,
        name: String,
        start_sec: f64,
        end_sec: f64,
    ) -> Result<(f64, f64), String> {
        let (_, existing) = self
            .store
            .get_by_uid(uid)
            .ok_or_else(|| "Segment not found.".to_string())?;
        let mut updated = existing.clone();
        updated.name = name;
        updated.start_sec = start_sec;
        updated.end_sec = end_sec;
        self.undo.push(
            UndoCommand::Update {
                uid: uid.to_string(),
                new_segment: updated,
                old_segment: None,
            },
            &mut self.store,
        )?;
        Ok((start_sec, end_sec))
    }

    /// Undoably pin a segment's In point to `playhead_sec`, preserving `MIN_SEGMENT_DURATION`.
    pub fn pin_start_to_playhead(&mut self, uid: &str, playhead_sec: f64) -> Result<(), String> {
        let (_, existing) = self
            .store
            .get_by_uid(uid)
            .ok_or_else(|| "Segment not found.".to_string())?;
        let mut updated = existing.clone();
        let min_dur = self.min_segment_duration();
        let q = self.quantize_for_media(playhead_sec, updated.end_sec);
        updated.start_sec = q.min(updated.end_sec - min_dur).max(0.0);
        self.undo.push(
            UndoCommand::Update {
                uid: uid.to_string(),
                new_segment: updated,
                old_segment: None,
            },
            &mut self.store,
        )
    }

    /// Undoably pin a segment's Out point to `playhead_sec`, clamped to `duration`.
    pub fn pin_end_to_playhead(
        &mut self,
        uid: &str,
        playhead_sec: f64,
        duration: f64,
    ) -> Result<(), String> {
        let (_, existing) = self
            .store
            .get_by_uid(uid)
            .ok_or_else(|| "Segment not found.".to_string())?;
        let mut updated = existing.clone();
        let min_dur = self.min_segment_duration();
        let q = self.quantize_for_media(playhead_sec, duration);
        updated.end_sec = q.max(updated.start_sec + min_dur).min(duration);
        self.undo.push(
            UndoCommand::Update {
                uid: uid.to_string(),
                new_segment: updated,
                old_segment: None,
            },
            &mut self.store,
        )
    }

    /// Load a VMAX Cut `.vmaxcut` or legacy `.json` project file, returning the full
    /// `LoadedProject` (resolved video path, v3 editor/export extras, and legacy v1 metadata).
    pub fn load_project_from_file_with_extras(
        &mut self,
        path: &Path,
        fallback_fps: f64,
    ) -> Result<LoadedProject, String> {
        let loaded = SegmentStore::load_project_json(path, fallback_fps)?;
        self.current_project_path = Some(path.to_path_buf());
        self.pending_v1_records = loaded.v1_frame_records.clone();
        self.pending_in = None;
        self.playback_queue.clear();
        self.store.cut_mode = loaded.cut_mode;
        self.store.replace_all(loaded.segments.clone());
        self.undo.clear();
        self.undo.mark_clean();
        self.selected_uids.clear();
        self.selection_anchor_uid = None;
        Ok(loaded)
    }

    /// Load a VMAX Cut project file, replacing segments and returning `(video_path, video_exists)`.
    pub fn load_project_from_file(
        &mut self,
        path: &Path,
        fallback_fps: f64,
    ) -> Result<(PathBuf, bool), String> {
        let loaded = self.load_project_from_file_with_extras(path, fallback_fps)?;
        Ok((loaded.video_path, loaded.video_exists))
    }

    /// Restore an uncleaned crash-recovery snapshot, keeping the session dirty and pointing
    /// `current_project_path` back to any previously saved project path.
    pub fn load_recovery_snapshot(
        &mut self,
        recovery_path: &Path,
        fallback_fps: f64,
    ) -> Result<LoadedProject, String> {
        let loaded = SegmentStore::load_project_json(recovery_path, fallback_fps)?;
        self.current_project_path = loaded.extras.recovery_source_project.clone();
        self.pending_v1_records = loaded.v1_frame_records.clone();
        self.pending_in = None;
        self.playback_queue.clear();
        self.store.cut_mode = loaded.cut_mode;
        self.store.replace_all(loaded.segments.clone());
        self.undo.clear();
        self.undo.mark_dirty();
        self.selected_uids.clear();
        self.selection_anchor_uid = None;
        Ok(loaded)
    }

    /// Recompute timestamps for cold-loaded legacy v1 frame-based projects once `ffprobe` returns
    /// the real average FPS of the source video.
    pub fn resolve_pending_v1_fps(&mut self, probed_fps: f64) -> bool {
        let Some(records) = self.pending_v1_records.take() else {
            return false;
        };
        if !probed_fps.is_finite() || probed_fps <= 0.0 {
            return false;
        }
        let mut recomputed = Vec::with_capacity(records.len());
        for rec in &records {
            if let Ok(seg) = Segment::from_record(rec, probed_fps) {
                recomputed.push(seg);
            }
        }
        if recomputed.len() == records.len() {
            self.store.replace_all(recomputed);
            self.undo.clear();
            self.undo.mark_clean();
            return true;
        }
        false
    }

    /// Save the current project file with full v3 extras and mark the undo stack clean.
    pub fn save_project_to_file_with_extras(
        &mut self,
        path: &Path,
        video_path: &Path,
        extras: &ProjectExtras,
    ) -> Result<(), String> {
        self.store
            .save_project_json_with_extras(path, video_path, extras)?;
        self.current_project_path = Some(path.to_path_buf());
        self.undo.mark_clean();
        Ok(())
    }

    /// Save the current project JSON and mark the undo stack clean.
    pub fn save_project_to_file(&mut self, path: &Path, video_path: &Path) -> Result<(), String> {
        self.save_project_to_file_with_extras(path, video_path, &ProjectExtras::default())
    }

    /// Write a crash-recovery snapshot without altering `current_project_path` or clean state.
    pub fn save_recovery_snapshot(
        &self,
        recovery_path: &Path,
        video_path: &Path,
        extras: &ProjectExtras,
    ) -> Result<(), String> {
        let mut recovery_extras = extras.clone();
        recovery_extras.recovery_source_project = self.current_project_path.clone();
        self.store
            .save_project_json_with_extras(recovery_path, video_path, &recovery_extras)
    }

    /// Import container chapters as named Segments via one undoable batch command,
    /// skipping any chapter whose start timestamp already exists within 0.5s.
    pub fn import_chapters(
        &mut self,
        chapters: &[ChapterInfo],
        duration: f64,
    ) -> Result<usize, String> {
        let mut cmds = Vec::new();
        for ch in chapters {
            let s = clamp_time(ch.start_sec, duration);
            let e = clamp_time(ch.end_sec, duration);
            if e - s < MIN_SEGMENT_DURATION {
                continue;
            }
            let already_present = self
                .store
                .segments()
                .iter()
                .any(|seg| (seg.start_sec - s).abs() < 0.5);
            if already_present {
                continue;
            }
            let color = self.store.next_color();
            let seg = Segment::new(s, e, color, &ch.title);
            cmds.push(UndoCommand::Add {
                segment: seg,
                index: None,
            });
        }
        let added = cmds.len();
        if added == 0 {
            return Ok(0);
        }
        let label = if added == 1 {
            "Import 1 chapter".to_string()
        } else {
            format!("Import {added} chapters")
        };
        self.undo.push(
            UndoCommand::Batch {
                label,
                commands: cmds,
            },
            &mut self.store,
        )?;
        Ok(added)
    }

    /// Import auto-detected candidate segments as a single undoable batch (append mode).
    pub fn import_detected_segments(
        &mut self,
        items: &[(f64, f64, String)],
        duration: f64,
        batch_label: &str,
    ) -> Result<usize, String> {
        self.import_detected_segments_ex(items, duration, batch_label, false)
    }

    /// Import auto-detected candidate segments as a single undoable batch, optionally replacing
    /// previously auto-detected segments while preserving all user-created segments.
    pub fn import_detected_segments_ex(
        &mut self,
        items: &[(f64, f64, String)],
        duration: f64,
        batch_label: &str,
        replace_previous: bool,
    ) -> Result<usize, String> {
        let mut cmds = Vec::new();

        if replace_previous {
            let remove_uids: Vec<String> = self
                .store
                .segments()
                .iter()
                .filter(|seg| seg.auto_detected)
                .map(|seg| seg.uid.clone())
                .collect();
            if !remove_uids.is_empty() {
                cmds.push(UndoCommand::Delete {
                    uids: remove_uids,
                    removed: Vec::new(),
                });
            }
        }

        let mut added = 0usize;
        for (start_sec, end_sec, name) in items {
            let s = clamp_time(*start_sec, duration);
            let e = clamp_time(*end_sec, duration);
            if e - s < MIN_SEGMENT_DURATION {
                continue;
            }
            let already_present = self.store.segments().iter().any(|seg| {
                (!replace_previous || !seg.auto_detected)
                    && (seg.start_sec - s).abs() < 0.25
                    && (seg.end_sec - e).abs() < 0.25
            });
            if already_present {
                continue;
            }
            let color = self.store.next_color();
            let mut seg = Segment::new(s, e, color, name);
            seg.auto_detected = true;
            cmds.push(UndoCommand::Add {
                segment: seg,
                index: None,
            });
            added += 1;
        }
        if cmds.is_empty() {
            return Ok(0);
        }
        self.undo.push(
            UndoCommand::Batch {
                label: batch_label.to_string(),
                commands: cmds,
            },
            &mut self.store,
        )?;
        self.prune_stale_selection();
        Ok(added)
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
        self.selection_anchor_uid = Some(uid.clone());
        Ok(uid)
    }

    /// Return true if splitting at `at_sec` is valid (either inside an existing segment,
    /// or inside the source video when no segments exist yet).
    pub fn can_split_at(&self, at_sec: f64, media_duration: f64) -> bool {
        if media_duration <= 2.0 * MIN_SEGMENT_DURATION {
            return false;
        }
        if self.store.is_empty() {
            return at_sec > MIN_SEGMENT_DURATION - DURATION_EPSILON
                && at_sec < media_duration - MIN_SEGMENT_DURATION + DURATION_EPSILON;
        }
        self.store.segments().iter().any(|seg| {
            at_sec > seg.start_sec + MIN_SEGMENT_DURATION - DURATION_EPSILON
                && at_sec < seg.end_sec - MIN_SEGMENT_DURATION + DURATION_EPSILON
        })
    }

    /// Split the single selected clip at `at_sec` and move selection to the right child.
    pub fn split_selected(&mut self, at_sec: f64) -> Result<(), String> {
        if self.selected_uids.len() != 1 {
            return Ok(());
        }
        let uid = self.selected_uids.iter().next().unwrap().clone();
        let (left, right) = self.store.compute_split(&uid, at_sec)?;
        let right_uid = right.uid.clone();
        self.undo.push(
            UndoCommand::Split {
                uid,
                left,
                right,
                removed: Vec::new(),
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        self.selected_uids.insert(right_uid.clone());
        self.selection_anchor_uid = Some(right_uid);
        Ok(())
    }

    /// Playhead-first split:
    /// - Optionally snaps `at_sec` to the nearest preceding keyframe when `snap_keyframes` is true.
    /// - If no segments exist yet, splits `[0..media_duration]` into `[0..t]` and `[t..media_duration]`.
    /// - Otherwise splits the single selected segment if it contains `t`, or auto-targets the
    ///   segment under the playhead.
    /// - Always moves selection to the right child so consecutive forward splits flow seamlessly.
    pub fn split_at_playhead(
        &mut self,
        at_sec: f64,
        media_duration: f64,
        snap_keyframes: bool,
        keyframes: &[f64],
    ) -> Result<String, String> {
        let mut split_t = clamp_time(at_sec, media_duration);
        if snap_keyframes && !keyframes.is_empty() {
            split_t = snap_to_nearest_keyframe(split_t, keyframes, None, SnapDirection::Before);
        }

        if self.store.is_empty() {
            if split_t <= MIN_SEGMENT_DURATION - DURATION_EPSILON
                || split_t >= media_duration - MIN_SEGMENT_DURATION + DURATION_EPSILON
            {
                return Err("Playhead must be inside the video to split.".to_string());
            }
            let color = self.store.next_color();
            let left = Segment::new(0.0, split_t, color.clone(), "");
            let right = Segment::new(split_t, media_duration, color, "");
            let right_uid = right.uid.clone();
            self.undo.push(
                UndoCommand::Batch {
                    label: "Split video".to_string(),
                    commands: vec![
                        UndoCommand::Add {
                            segment: left,
                            index: None,
                        },
                        UndoCommand::Add {
                            segment: right,
                            index: None,
                        },
                    ],
                },
                &mut self.store,
            )?;
            self.selected_uids.clear();
            self.selected_uids.insert(right_uid.clone());
            self.selection_anchor_uid = Some(right_uid.clone());
            return Ok(right_uid);
        }

        let contains = |seg: &Segment| {
            split_t > seg.start_sec + MIN_SEGMENT_DURATION - DURATION_EPSILON
                && split_t < seg.end_sec - MIN_SEGMENT_DURATION + DURATION_EPSILON
        };

        let target_uid = if self.selected_uids.len() == 1 {
            let sel_uid = self.selected_uids.iter().next().unwrap();
            if self
                .store
                .get_by_uid(sel_uid)
                .is_some_and(|(_, seg)| contains(seg))
            {
                Some(sel_uid.clone())
            } else {
                self.store
                    .segments()
                    .iter()
                    .find(|seg| contains(seg))
                    .map(|seg| seg.uid.clone())
            }
        } else {
            self.store
                .segments()
                .iter()
                .find(|seg| contains(seg))
                .map(|seg| seg.uid.clone())
        };

        let Some(uid) = target_uid else {
            return Err("Move playhead inside a segment to split.".to_string());
        };

        let (left, right) = self.store.compute_split(&uid, split_t)?;
        let right_uid = right.uid.clone();
        self.undo.push(
            UndoCommand::Split {
                uid,
                left,
                right,
                removed: Vec::new(),
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        self.selected_uids.insert(right_uid.clone());
        self.selection_anchor_uid = Some(right_uid.clone());
        Ok(right_uid)
    }

    /// Return true if joining the current selection would bridge a gap (> 50 ms).
    pub fn selected_join_has_gap(&self) -> bool {
        let uids: Vec<String> = self.selected_uids.iter().cloned().collect();
        self.store.selection_has_gap(&uids, 0.05)
    }

    /// Join all selected segments into one span `[earliest_start..latest_end]` (bridging gaps
    /// when non-adjacent) and select the resulting segment.
    pub fn merge_selected(&mut self) -> Result<String, String> {
        let uids: Vec<String> = self.selected_uids.iter().cloned().collect();
        let merged = self.store.compute_join(&uids, true, 0.05)?;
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
        self.selection_anchor_uid = Some(merged_uid.clone());
        Ok(merged_uid)
    }

    /// Undoably delete a single segment by UID.
    /// Clone an existing segment `[start, end]` as a new manual segment (`"{name} (copy)"`).
    pub fn duplicate_segment(&mut self, uid: &str) -> Result<String, String> {
        let Some(orig) = self.store.get_by_uid(uid).map(|(_, s)| s.clone()) else {
            return Err("Segment not found.".to_string());
        };
        let copy_name = format!("{} (copy)", orig.name);
        let color = self.store.next_color();
        let seg = Segment::new(orig.start_sec, orig.end_sec, color, copy_name);
        let new_uid = seg.uid.clone();
        self.undo.push(
            UndoCommand::Add {
                segment: seg,
                index: None,
            },
            &mut self.store,
        )?;
        self.selected_uids.clear();
        self.selected_uids.insert(new_uid.clone());
        self.selection_anchor_uid = Some(new_uid.clone());
        Ok(new_uid)
    }

    pub fn delete_segment_by_uid(&mut self, uid: &str) -> Result<(), String> {
        self.undo.push(
            UndoCommand::Delete {
                uids: vec![uid.to_string()],
                removed: Vec::new(),
            },
            &mut self.store,
        )?;
        self.selected_uids.remove(uid);
        Ok(())
    }

    /// Undoably enable export checkboxes for the given UIDs (`Check shown` filter action).
    pub fn enable_segments(&mut self, uids: &[String]) -> Result<usize, String> {
        let mut states = Vec::new();
        for uid in uids {
            if let Some((_, seg)) = self.store.get_by_uid(uid)
                && !seg.enabled
            {
                states.push((uid.clone(), true));
            }
        }
        let n = states.len();
        if n == 0 {
            return Ok(0);
        }
        let noun = if n == 1 { "segment" } else { "segments" };
        self.undo.push(
            UndoCommand::SetEnabled {
                label: format!("Check {n} filtered {noun}"),
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )?;
        Ok(n)
    }

    /// Undoably disable export checkboxes for the given UIDs (`Uncheck shown` filter action).
    pub fn disable_segments(&mut self, uids: &[String]) -> Result<usize, String> {
        let mut states = Vec::new();
        for uid in uids {
            if let Some((_, seg)) = self.store.get_by_uid(uid)
                && seg.enabled
            {
                states.push((uid.clone(), false));
            }
        }
        let n = states.len();
        if n == 0 {
            return Ok(0);
        }
        let noun = if n == 1 { "segment" } else { "segments" };
        self.undo.push(
            UndoCommand::SetEnabled {
                label: format!("Uncheck {n} filtered {noun}"),
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )?;
        Ok(n)
    }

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
        self.selection_anchor_uid = None;
        Ok(count)
    }

    /// Select a clip with plain click, `Ctrl+Click` additive toggle, or `Shift+Click` contiguous range select.
    pub fn select_segment(&mut self, uid: &str, additive: bool, range: bool) {
        if range {
            let segs = self.store.segments();
            if let Some(target_idx) = segs.iter().position(|s| s.uid == uid) {
                let anchor_idx = self
                    .selection_anchor_uid
                    .as_deref()
                    .and_then(|a| segs.iter().position(|s| s.uid == a))
                    .unwrap_or(target_idx);
                let (lo, hi) = if anchor_idx <= target_idx {
                    (anchor_idx, target_idx)
                } else {
                    (target_idx, anchor_idx)
                };
                if !additive {
                    self.selected_uids.clear();
                }
                for seg in &segs[lo..=hi] {
                    self.selected_uids.insert(seg.uid.clone());
                }
                if self.selection_anchor_uid.is_none() {
                    self.selection_anchor_uid = Some(uid.to_string());
                }
                return;
            }
        }

        if additive {
            if self.selected_uids.contains(uid) {
                self.selected_uids.remove(uid);
            } else {
                self.selected_uids.insert(uid.to_string());
            }
            self.selection_anchor_uid = Some(uid.to_string());
        } else {
            self.selected_uids.clear();
            self.selected_uids.insert(uid.to_string());
            self.selection_anchor_uid = Some(uid.to_string());
        }
    }

    /// Select every clip in the current project (`Ctrl+A`).
    pub fn select_all(&mut self) {
        self.selected_uids = self
            .store
            .segments()
            .iter()
            .map(|s| s.uid.clone())
            .collect();
        if self.selection_anchor_uid.is_none() {
            self.selection_anchor_uid = self.store.segments().first().map(|s| s.uid.clone());
        }
    }

    /// Toggle export inclusion (`Segment::enabled`) for a single clip via an undoable command.
    pub fn toggle_segment_enabled(&mut self, uid: &str) -> Result<(), String> {
        let Some((_, seg)) = self.store.get_by_uid(uid) else {
            return Ok(());
        };
        let next = !seg.enabled;
        let label = match (self.cut_mode(), next) {
            (CutMode::Cut, true) => "Mark segment to cut".to_string(),
            (CutMode::Cut, false) => "Keep segment intact".to_string(),
            (CutMode::Keep, true) => "Include segment in export".to_string(),
            (CutMode::Keep, false) => "Exclude segment from export".to_string(),
        };
        self.undo.push(
            UndoCommand::SetEnabled {
                label,
                states: vec![(uid.to_string(), next)],
                previous: Vec::new(),
            },
            &mut self.store,
        )
    }

    /// Toggle export inclusion for all currently selected clips (`X` shortcut):
    /// if all selected clips are enabled, disables them; otherwise enables them all.
    pub fn toggle_selected_enabled(&mut self) -> Result<usize, String> {
        let selected: Vec<(String, bool)> = self
            .store
            .segments()
            .iter()
            .filter(|s| self.selected_uids.contains(&s.uid))
            .map(|s| (s.uid.clone(), s.enabled))
            .collect();
        if selected.is_empty() {
            return Ok(0);
        }
        let target = !selected.iter().all(|(_, en)| *en);
        let states: Vec<(String, bool)> = selected.into_iter().map(|(u, _)| (u, target)).collect();
        let count = states.len();
        let noun = if count == 1 { "segment" } else { "segments" };
        let label = match (self.cut_mode(), target) {
            (CutMode::Cut, true) => format!("Mark {count} {noun} to cut"),
            (CutMode::Cut, false) => format!("Keep {count} {noun} intact"),
            (CutMode::Keep, true) => format!("Include {count} {noun}"),
            (CutMode::Keep, false) => format!("Exclude {count} {noun}"),
        };
        self.undo.push(
            UndoCommand::SetEnabled {
                label,
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )?;
        Ok(count)
    }

    /// Enable or disable every clip for export in a single undoable step.
    pub fn set_all_enabled(&mut self, enabled: bool) -> Result<usize, String> {
        let states: Vec<(String, bool)> = self
            .store
            .segments()
            .iter()
            .filter(|s| s.enabled != enabled)
            .map(|s| (s.uid.clone(), enabled))
            .collect();
        if states.is_empty() {
            return Ok(0);
        }
        let count = states.len();
        let label = match (self.cut_mode(), enabled) {
            (CutMode::Cut, true) => "Mark all segments to cut".to_string(),
            (CutMode::Cut, false) => "Keep all segments intact".to_string(),
            (CutMode::Keep, true) => "Include all segments".to_string(),
            (CutMode::Keep, false) => "Exclude all segments".to_string(),
        };
        self.undo.push(
            UndoCommand::SetEnabled {
                label,
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )?;
        Ok(count)
    }

    /// Invert export checkboxes across all clips in a single undoable step.
    pub fn invert_enabled(&mut self) -> Result<usize, String> {
        let states: Vec<(String, bool)> = self
            .store
            .segments()
            .iter()
            .map(|s| (s.uid.clone(), !s.enabled))
            .collect();
        if states.is_empty() {
            return Ok(0);
        }
        let count = states.len();
        self.undo.push(
            UndoCommand::SetEnabled {
                label: "Invert export selection".to_string(),
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )?;
        Ok(count)
    }

    /// Check only `uid` for export and uncheck all other clips in a single undoable step.
    pub fn enable_only_segment(&mut self, uid: &str) -> Result<(), String> {
        let states: Vec<(String, bool)> = self
            .store
            .segments()
            .iter()
            .filter_map(|s| {
                let target = s.uid == uid;
                (s.enabled != target).then(|| (s.uid.clone(), target))
            })
            .collect();
        if states.is_empty() {
            return Ok(());
        }
        let label = if self.cut_mode() == CutMode::Cut {
            "Cut only this segment".to_string()
        } else {
            "Export only this segment".to_string()
        };
        self.undo.push(
            UndoCommand::SetEnabled {
                label,
                states,
                previous: Vec::new(),
            },
            &mut self.store,
        )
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
            if count == 1 { "segment" } else { "segments" }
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

    fn prune_stale_selection(&mut self) {
        self.selected_uids
            .retain(|uid| self.store.get_by_uid(uid).is_some());
        if let Some(ref anchor) = self.selection_anchor_uid
            && self.store.get_by_uid(anchor).is_none()
        {
            self.selection_anchor_uid = self.selected_uids.iter().next().cloned();
        }
    }

    pub fn undo(&mut self) -> Result<Option<String>, String> {
        let res = self.undo.undo(&mut self.store)?;
        self.prune_stale_selection();
        Ok(res)
    }

    pub fn redo(&mut self) -> Result<Option<String>, String> {
        let res = self.undo.redo(&mut self.store)?;
        self.prune_stale_selection();
        Ok(res)
    }

    /// Queue a single clip for playback and return its start timestamp.
    pub fn clear_playback_queue(&mut self) {
        self.playback_queue.clear();
    }

    pub fn queue_clip(&mut self, uid: &str) -> Option<f64> {
        let (_, seg) = self.store.get_by_uid(uid)?;
        let (s, e) = (seg.start_sec, seg.end_sec);
        self.playback_queue.clear();
        self.playback_queue.push_back((s, e));
        Some(s)
    }

    /// Returns true while a single-clip or Preview All playback queue is active.
    pub fn is_preview_active(&self) -> bool {
        !self.playback_queue.is_empty()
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

        // Split at 6.0s -> 2 clips, right half selected (no stale ghost UID)
        session.split_selected(6.0).unwrap();
        assert_eq!(session.store.len(), 2);
        assert_eq!(session.selected_count(), 1);
        assert!(session.is_selected(&session.segments()[1].uid));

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
    fn test_split_at_playhead_empty_auto_target_snap_and_undo() {
        let mut session = EditingSession::new();
        assert!(session.can_split_at(15.0, 60.0));
        assert!(!session.can_split_at(0.0, 60.0));

        // Splitting an empty session splits [0..60] into [0..15] and [15..60] and selects right half
        let right_uid = session.split_at_playhead(15.0, 60.0, false, &[]).unwrap();
        assert_eq!(session.segment_count(), 2);
        assert!(session.is_selected(&right_uid));
        assert!((session.segments()[0].end_sec - 15.0).abs() < 1e-6);
        assert!((session.segments()[1].start_sec - 15.0).abs() < 1e-6);

        // Consecutive split on right half with keyframe snap enabled (33.7 -> 30.0)
        let kfs = vec![0.0, 15.0, 30.0, 45.0];
        let right2 = session.split_at_playhead(33.7, 60.0, true, &kfs).unwrap();
        assert_eq!(session.segment_count(), 3);
        assert!(session.is_selected(&right2));
        assert!((session.segments()[2].start_sec - 30.0).abs() < 1e-6);

        // Clear selection and split inside first segment without pre-selecting
        session.selected_uids.clear();
        let mid_right = session.split_at_playhead(7.5, 60.0, false, &[]).unwrap();
        assert_eq!(session.segment_count(), 4);
        assert!(session.is_selected(&mid_right));

        // Undo prunes deleted child UID from selection
        session.undo().unwrap();
        assert_eq!(session.segment_count(), 3);
        assert!(!session.is_selected(&mid_right));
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

    #[test]
    fn test_shift_click_range_selection_and_select_all() {
        let mut session = EditingSession::new();
        let mut uids = Vec::new();
        for i in 0..4 {
            session.mark_in((i * 5) as f64, 60.0, false, &[]);
            uids.push(session.mark_out((i * 5 + 3) as f64, 60.0).unwrap());
        }

        // Plain click clip 0 -> anchor = 0
        session.select_segment(&uids[0], false, false);
        assert_eq!(session.selected_uids.len(), 1);

        // Shift+Click clip 2 -> contiguous range [0, 1, 2]
        session.select_segment(&uids[2], false, true);
        assert_eq!(session.selected_uids.len(), 3);
        assert!(session.selected_uids.contains(&uids[0]));
        assert!(session.selected_uids.contains(&uids[1]));
        assert!(session.selected_uids.contains(&uids[2]));
        assert!(!session.selected_uids.contains(&uids[3]));

        // Ctrl+A selects all 4
        session.select_all();
        assert_eq!(session.selected_uids.len(), 4);
    }

    #[test]
    fn test_export_checkbox_toggle_invert_all_none_and_undo() {
        let mut session = EditingSession::new();
        session.mark_in(0.0, 60.0, false, &[]);
        let u1 = session.mark_out(5.0, 60.0).unwrap();
        session.mark_in(10.0, 60.0, false, &[]);
        let u2 = session.mark_out(15.0, 60.0).unwrap();
        session.mark_in(20.0, 60.0, false, &[]);
        let u3 = session.mark_out(25.0, 60.0).unwrap();

        assert_eq!(session.store.enabled_count(), 3);

        // Uncheck u2 -> only u1 and u3 exported
        session.toggle_segment_enabled(&u2).unwrap();
        assert_eq!(session.store.enabled_count(), 2);
        assert_eq!(
            session.store.export_ranges(60.0),
            vec![(0.0, 5.0), (20.0, 25.0)]
        );

        // Invert -> only u2 exported
        session.invert_enabled().unwrap();
        assert_eq!(session.store.enabled_count(), 1);
        assert_eq!(session.store.export_ranges(60.0), vec![(10.0, 15.0)]);

        // Export only u3
        session.enable_only_segment(&u3).unwrap();
        assert_eq!(session.store.export_ranges(60.0), vec![(20.0, 25.0)]);

        // Set all enabled -> back to 3
        session.set_all_enabled(true).unwrap();
        assert_eq!(session.store.enabled_count(), 3);

        // Batch toggle selected [u1, u2] -> both disabled, undo restores both
        session.selected_uids = [u1, u2].into_iter().collect();
        assert_eq!(session.toggle_selected_enabled().unwrap(), 2);
        assert_eq!(session.store.enabled_count(), 1);
        session.undo().unwrap();
        assert_eq!(session.store.enabled_count(), 3);
    }

    #[test]
    fn test_sealed_trim_pin_and_boundary_navigation() {
        let mut session = EditingSession::new();
        session.mark_in(5.0, 60.0, false, &[]);
        let u1 = session.mark_out(15.0, 60.0).unwrap();

        // Trim via sealed seam
        session.trim_segment(&u1, 6.0, 14.0).unwrap();
        assert!((session.get_segment(&u1).unwrap().start_sec - 6.0).abs() < 1e-6);
        assert!((session.get_segment(&u1).unwrap().end_sec - 14.0).abs() < 1e-6);

        // Pin start past end -> clamped to end - MIN_SEGMENT_DURATION
        session.pin_start_to_playhead(&u1, 20.0).unwrap();
        assert!(
            (session.get_segment(&u1).unwrap().start_sec - (14.0 - MIN_SEGMENT_DURATION)).abs()
                < 1e-6
        );

        // Undo restores [6.0, 14.0]
        session.undo().unwrap();
        assert!((session.get_segment(&u1).unwrap().start_sec - 6.0).abs() < 1e-6);

        // Pin end past duration -> clamped to duration
        session.pin_end_to_playhead(&u1, 90.0, 60.0).unwrap();
        assert!((session.get_segment(&u1).unwrap().end_sec - 60.0).abs() < 1e-6);

        // Boundary navigation
        assert_eq!(session.prev_boundary(10.0), Some(6.0));
        assert_eq!(session.next_boundary(10.0), Some(60.0));
    }

    #[test]
    fn test_session_duplicate_segment_and_undo() {
        let mut session = EditingSession::new();
        session.mark_in(2.0, 60.0, false, &[]);
        let u1 = session.mark_out(8.0, 60.0).unwrap();
        let orig_name = session.get_segment(&u1).unwrap().name.clone();

        let copy_uid = session.duplicate_segment(&u1).unwrap();
        assert_ne!(copy_uid, u1);
        assert_eq!(session.segment_count(), 2);
        let copy = session.get_segment(&copy_uid).unwrap();
        assert_eq!(copy.name, format!("{orig_name} (copy)"));
        assert!((copy.start_sec - 2.0).abs() < 1e-6);
        assert!((copy.end_sec - 8.0).abs() < 1e-6);
        assert!(session.is_selected(&copy_uid));
        assert!(!session.is_selected(&u1));

        session.undo().unwrap();
        assert_eq!(session.segment_count(), 1);
        assert!(session.get_segment(&copy_uid).is_none());
    }

    #[test]
    fn test_import_chapters_adds_unique_and_is_undoable() {
        let mut session = EditingSession::new();
        let chapters = vec![
            ChapterInfo {
                title: "Opening".into(),
                start_sec: 0.0,
                end_sec: 120.0,
            },
            ChapterInfo {
                title: "Song 1".into(),
                start_sec: 120.0,
                end_sec: 360.0,
            },
        ];
        assert_eq!(session.import_chapters(&chapters, 600.0).unwrap(), 2);
        assert_eq!(session.segment_count(), 2);
        assert_eq!(session.segments()[1].name, "Song 1");

        assert_eq!(session.import_chapters(&chapters, 600.0).unwrap(), 0);

        session.undo().unwrap();
        assert_eq!(session.segment_count(), 0);
    }
}
