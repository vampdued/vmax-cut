//! Pure-Rust undo/redo stack with atomic `Batch` transactions (Audit Fix #10).

use crate::core::models::{CutMode, Segment};
use crate::core::segment_store::SegmentStore;

#[derive(Debug, Clone)]
pub enum UndoCommand {
    Add {
        segment: Segment,
        index: Option<usize>,
    },
    Delete {
        uids: Vec<String>,
        removed: Vec<(usize, Segment)>,
    },
    Update {
        uid: String,
        new_segment: Segment,
        old_segment: Option<Segment>,
    },
    Split {
        uid: String,
        left: Segment,
        right: Segment,
        removed: Vec<(usize, Segment)>,
    },
    Merge {
        uids: Vec<String>,
        merged: Segment,
        removed: Vec<(usize, Segment)>,
    },
    Replace {
        label: String,
        new_segments: Vec<Segment>,
        old_segments: Vec<Segment>,
    },
    /// Toggles `Segment::enabled` for one or more clips atomically in a single undo/redo step.
    SetEnabled {
        label: String,
        states: Vec<(String, bool)>,
        previous: Vec<(String, bool)>,
    },
    /// Switches between Keep and Cut export modes so mode changes are undoable and mark dirty.
    SetCutMode {
        new_mode: CutMode,
        old_mode: CutMode,
    },
    /// Executes/reverses multiple commands atomically in a single undo/redo step (fixes N-entry multi-color undo).
    Batch {
        label: String,
        commands: Vec<UndoCommand>,
    },
}

impl UndoCommand {
    pub fn label(&self) -> &str {
        match self {
            Self::Add { .. } => "Add segment",
            Self::Delete { .. } => "Delete segments",
            Self::Update { .. } => "Update segment",
            Self::Split { .. } => "Split segment",
            Self::Merge { .. } => "Join segments",
            Self::Replace { label, .. } => label,
            Self::SetEnabled { label, .. } => label,
            Self::SetCutMode { .. } => "Switch Keep/Cut mode",
            Self::Batch { label, .. } => label,
        }
    }

    pub fn redo(&mut self, store: &mut SegmentStore) -> Result<(), String> {
        match self {
            Self::Add { segment, index } => {
                store.add(segment.clone(), *index)?;
            }
            Self::Delete { uids, removed } => {
                *removed = store.remove_by_uids(uids);
            }
            Self::Update {
                uid,
                new_segment,
                old_segment,
            } => {
                *old_segment = store.update(uid, new_segment.clone())?;
            }
            Self::Split {
                uid,
                left,
                right,
                removed,
            } => {
                *removed = store.remove_by_uids(&[uid.clone()]);
                let insert_idx = removed.first().map(|(i, _)| *i);
                if let Some(idx) = insert_idx {
                    store.add(left.clone(), Some(idx))?;
                    store.add(right.clone(), Some(idx + 1))?;
                } else {
                    store.add(left.clone(), None)?;
                    store.add(right.clone(), None)?;
                }
            }
            Self::Merge {
                uids,
                merged,
                removed,
            } => {
                *removed = store.remove_by_uids(uids);
                let insert_idx = removed.iter().map(|(i, _)| *i).min();
                store.add(merged.clone(), insert_idx)?;
            }
            Self::Replace {
                new_segments,
                old_segments,
                ..
            } => {
                *old_segments = store.replace_all(new_segments.clone());
            }
            Self::SetEnabled {
                states, previous, ..
            } => {
                *previous = store.apply_enabled_states(states);
            }
            Self::SetCutMode { new_mode, .. } => {
                store.cut_mode = *new_mode;
            }
            Self::Batch { commands, .. } => {
                for cmd in commands.iter_mut() {
                    cmd.redo(store)?;
                }
            }
        }
        Ok(())
    }

    pub fn undo(&mut self, store: &mut SegmentStore) -> Result<(), String> {
        match self {
            Self::Add { segment, .. } => {
                store.remove_by_uids(&[segment.uid.clone()]);
            }
            Self::Delete { removed, .. } => {
                store.restore_removed(removed.clone());
            }
            Self::Update {
                uid, old_segment, ..
            } => {
                if let Some(old) = old_segment {
                    store.update(uid, old.clone())?;
                }
            }
            Self::Split {
                left,
                right,
                removed,
                ..
            } => {
                store.remove_by_uids(&[left.uid.clone(), right.uid.clone()]);
                store.restore_removed(removed.clone());
            }
            Self::Merge {
                merged, removed, ..
            } => {
                store.remove_by_uids(&[merged.uid.clone()]);
                store.restore_removed(removed.clone());
            }
            Self::Replace { old_segments, .. } => {
                store.replace_all(old_segments.clone());
            }
            Self::SetEnabled { previous, .. } => {
                store.apply_enabled_states(previous);
            }
            Self::SetCutMode { old_mode, .. } => {
                store.cut_mode = *old_mode;
            }
            Self::Batch { commands, .. } => {
                for cmd in commands.iter_mut().rev() {
                    cmd.undo(store)?;
                }
            }
        }
        Ok(())
    }
}

/// Maximum undo commands retained per editing session to bound memory usage.
pub const MAX_UNDO_DEPTH: usize = 200;

#[derive(Debug)]
pub struct UndoStack {
    commands: Vec<UndoCommand>,
    cursor: usize,
    clean_cursor: Option<usize>,
    revision: u64,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            cursor: 0,
            clean_cursor: Some(0),
            revision: 0,
        }
    }
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, mut cmd: UndoCommand, store: &mut SegmentStore) -> Result<(), String> {
        cmd.redo(store)?;
        self.commands.truncate(self.cursor);
        if let Some(clean) = self.clean_cursor
            && clean > self.cursor
        {
            self.clean_cursor = None;
        }
        self.commands.push(cmd);
        if self.commands.len() > MAX_UNDO_DEPTH {
            let overflow = self.commands.len() - MAX_UNDO_DEPTH;
            self.commands.drain(0..overflow);
            self.clean_cursor = self.clean_cursor.and_then(|c| c.checked_sub(overflow));
        }
        self.cursor = self.commands.len();
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.commands.len()
    }

    pub fn undo(&mut self, store: &mut SegmentStore) -> Result<Option<String>, String> {
        if !self.can_undo() {
            return Ok(None);
        }
        self.cursor -= 1;
        self.commands[self.cursor].undo(store)?;
        self.revision = self.revision.wrapping_add(1);
        Ok(Some(self.commands[self.cursor].label().to_string()))
    }

    pub fn redo(&mut self, store: &mut SegmentStore) -> Result<Option<String>, String> {
        if !self.can_redo() {
            return Ok(None);
        }
        self.commands[self.cursor].redo(store)?;
        let label = self.commands[self.cursor].label().to_string();
        self.cursor += 1;
        self.revision = self.revision.wrapping_add(1);
        Ok(Some(label))
    }

    pub fn mark_clean(&mut self) {
        self.clean_cursor = Some(self.cursor);
    }

    /// Force the stack dirty (e.g. after restoring an unsaved crash-recovery snapshot).
    pub fn mark_dirty(&mut self) {
        self.clean_cursor = None;
    }

    pub fn is_dirty(&self) -> bool {
        self.clean_cursor != Some(self.cursor)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn clear(&mut self) {
        self.commands.clear();
        self.cursor = 0;
        self.clean_cursor = Some(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_batch_multi_color_undoes_in_single_step() {
        let mut store = SegmentStore::new();
        let mut stack = UndoStack::new();
        let s1 = Segment::new(0.0, 5.0, "#2F5BFF", "One");
        let s2 = Segment::new(6.0, 12.0, "#00B4D8", "Two");
        let uid1 = s1.uid.clone();
        let uid2 = s2.uid.clone();
        store.add(s1.clone(), None).unwrap();
        store.add(s2.clone(), None).unwrap();

        let mut u1 = s1;
        u1.color = "#EC4899".to_string();
        let mut u2 = s2;
        u2.color = "#EC4899".to_string();

        let batch = UndoCommand::Batch {
            label: "Recolor 2 Segments".to_string(),
            commands: vec![
                UndoCommand::Update {
                    uid: uid1,
                    new_segment: u1,
                    old_segment: None,
                },
                UndoCommand::Update {
                    uid: uid2,
                    new_segment: u2,
                    old_segment: None,
                },
            ],
        };
        stack.push(batch, &mut store).unwrap();
        assert_eq!(store.segments()[0].color, "#EC4899");
        assert_eq!(store.segments()[1].color, "#EC4899");

        // Single undo restores both segments at once
        stack.undo(&mut store).unwrap();
        assert_eq!(store.segments()[0].color, "#2F5BFF");
        assert_eq!(store.segments()[1].color, "#00B4D8");
        assert!(!stack.can_undo());
    }

    #[test]
    fn test_set_enabled_undo_redo_atomic() {
        let mut store = SegmentStore::new();
        let mut stack = UndoStack::new();
        let s1 = Segment::new(0.0, 4.0, "#2F5BFF", "One");
        let s2 = Segment::new(5.0, 9.0, "#2F5BFF", "Two");
        let uid1 = s1.uid.clone();
        let uid2 = s2.uid.clone();
        store.add(s1, None).unwrap();
        store.add(s2, None).unwrap();

        stack
            .push(
                UndoCommand::SetEnabled {
                    label: "Exclude 2 Segments".to_string(),
                    states: vec![(uid1.clone(), false), (uid2.clone(), false)],
                    previous: Vec::new(),
                },
                &mut store,
            )
            .unwrap();
        assert_eq!(store.enabled_count(), 0);

        stack.undo(&mut store).unwrap();
        assert_eq!(store.enabled_count(), 2);

        stack.redo(&mut store).unwrap();
        assert_eq!(store.enabled_count(), 0);
    }

    #[test]
    fn test_undo_stack_caps_history_and_tracks_dirty() {
        let mut store = SegmentStore::new();
        let mut stack = UndoStack::new();
        assert!(!stack.is_dirty());
        for i in 0..(MAX_UNDO_DEPTH + 25) {
            let seg = Segment::new(i as f64, (i as f64) + 0.5, "#2F5BFF", "");
            stack
                .push(
                    UndoCommand::Add {
                        segment: seg,
                        index: None,
                    },
                    &mut store,
                )
                .unwrap();
        }
        assert_eq!(stack.commands.len(), MAX_UNDO_DEPTH);
        assert!(stack.is_dirty());
        stack.mark_clean();
        assert!(!stack.is_dirty());
    }
}
