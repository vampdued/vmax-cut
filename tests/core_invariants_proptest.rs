//! Property-based (`proptest`) & exhaustive invariant tests for the pure-Rust `src/core/` domain:
//! - Randomized `EditingSession` action sequences (ghost-UID freedom, bounds, Cut Mode complement, full undo)
//! - Exhaustive 8-variant `UndoCommand` redo/undo/redo roundtrips & redo-tail truncation
//! - `timecode` roundtrips & malformed-input guards, plus `models::Segment::from_record` error paths

use proptest::prelude::*;

use vmax_cut::core::models::{CutMode, ExportMode, Segment, SegmentRecord};
use vmax_cut::core::segment_store::{MIN_SEGMENT_DURATION, SegmentStore};
use vmax_cut::core::session::EditingSession;
use vmax_cut::core::timecode::{
    KeyframeIndex, SnapDirection, clamp_time, format_timecode, parse_timecode,
    snap_to_nearest_keyframe,
};
use vmax_cut::core::undo::{UndoCommand, UndoStack};

#[derive(Debug, Clone)]
enum SessionOp {
    MarkInOut(f64, f64),
    SplitAt(f64),
    JoinAll,
    ToggleSelectedExport,
    DeleteSelected,
    ToggleCutMode,
    Undo,
    Redo,
}

fn op_strategy() -> impl Strategy<Value = SessionOp> {
    prop_oneof![
        (0.0_f64..120.0, 0.0_f64..120.0).prop_map(|(a, b)| SessionOp::MarkInOut(a, b)),
        (0.0_f64..120.0).prop_map(SessionOp::SplitAt),
        Just(SessionOp::JoinAll),
        Just(SessionOp::ToggleSelectedExport),
        Just(SessionOp::DeleteSelected),
        Just(SessionOp::ToggleCutMode),
        Just(SessionOp::Undo),
        Just(SessionOp::Redo),
    ]
}

fn assert_session_invariants(session: &EditingSession, duration: f64) {
    // 1. Zero ghost UIDs in selection
    for uid in session.selected_uids() {
        assert!(
            session.get_segment(uid).is_some(),
            "Ghost UID '{uid}' remained in selected_uids"
        );
    }

    // 2. Every segment has valid non-negative bounds >= MIN_SEGMENT_DURATION
    for seg in session.segments() {
        assert!(seg.start_sec >= 0.0);
        assert!(seg.end_sec >= seg.start_sec);
        assert!(seg.duration() + 1e-6 >= MIN_SEGMENT_DURATION);
    }

    // 3. Export ranges are strictly within [0..duration] and valid
    let ranges = session.export_ranges(duration);
    for &(s, e) in &ranges {
        assert!(s >= -1e-6 && e <= duration + 1e-6);
        assert!(e - s + 1e-6 >= MIN_SEGMENT_DURATION);
    }

    // 4. In Cut Mode, kept complement ranges are strictly sorted and disjoint
    if session.cut_mode() == CutMode::Cut {
        for pair in ranges.windows(2) {
            assert!(
                pair[0].1 <= pair[1].0 + 1e-6,
                "Cut Mode complement ranges overlapped: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_editing_session_invariants_hold_across_arbitrary_edits(
        ops in prop::collection::vec(op_strategy(), 1..40)
    ) {
        let duration = 120.0_f64;
        let mut session = EditingSession::new();

        for op in ops {
            match op {
                SessionOp::MarkInOut(a, b) => {
                    session.mark_in(a, duration, false, &[]);
                    let _ = session.mark_out(b, duration);
                }
                SessionOp::SplitAt(t) => {
                    let _ = session.split_at_playhead(t, duration, false, &[]);
                }
                SessionOp::JoinAll => {
                    session.select_all();
                    let _ = session.merge_selected();
                }
                SessionOp::ToggleSelectedExport => {
                    let _ = session.toggle_selected_enabled();
                }
                SessionOp::DeleteSelected => {
                    let _ = session.delete_selected();
                }
                SessionOp::ToggleCutMode => {
                    let next = match session.cut_mode() {
                        CutMode::Keep => CutMode::Cut,
                        CutMode::Cut => CutMode::Keep,
                    };
                    session.set_cut_mode(next);
                }
                SessionOp::Undo => {
                    let _ = session.undo();
                }
                SessionOp::Redo => {
                    let _ = session.redo();
                }
            }
            assert_session_invariants(&session, duration);
        }

        // Unwinding the entire undo stack must always return to an empty store with zero ghost selection
        while session.can_undo() {
            session.undo().expect("undo must succeed");
            assert_session_invariants(&session, duration);
        }
        assert!(session.is_empty());
        assert_eq!(session.selected_count(), 0);
    }

    #[test]
    fn prop_timecode_format_parse_roundtrip(secs in 0.0_f64..36_000.0) {
        let formatted = format_timecode(secs, true);
        let parsed = parse_timecode(&formatted).expect("parse formatted timecode");
        prop_assert!((parsed - secs).abs() <= 0.002);
    }

    #[test]
    fn prop_clamp_time_always_bounded(val in -1000.0_f64..1000.0, dur in 0.1_f64..500.0) {
        let clamped = clamp_time(val, dur);
        prop_assert!(clamped >= 0.0 && clamped <= dur);
    }
}

#[test]
fn test_all_eight_undo_command_variants_roundtrip_and_redo_truncation() {
    let mut store = SegmentStore::new();
    let mut stack = UndoStack::new();

    // 1. Add
    let s1 = Segment::new(0.0, 10.0, "#2F5BFF", "Intro");
    let uid1 = s1.uid.clone();
    stack
        .push(
            UndoCommand::Add {
                segment: s1.clone(),
                index: None,
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.len(), 1);

    // 2. Update
    let mut updated = s1;
    updated.name = "Opening".to_string();
    stack
        .push(
            UndoCommand::Update {
                uid: uid1.clone(),
                new_segment: updated,
                old_segment: None,
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.segments()[0].name, "Opening");

    // 3. Split
    let (left, right) = store.compute_split(&uid1, 4.0).unwrap();
    let left_uid = left.uid.clone();
    let right_uid = right.uid.clone();
    stack
        .push(
            UndoCommand::Split {
                uid: uid1,
                left,
                right,
                removed: Vec::new(),
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.len(), 2);

    // 4. SetEnabled
    stack
        .push(
            UndoCommand::SetEnabled {
                label: "Disable left".to_string(),
                states: vec![(left_uid.clone(), false)],
                previous: Vec::new(),
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.enabled_count(), 1);

    // 5. Merge (Join)
    let joined = store
        .compute_join(&[left_uid.clone(), right_uid.clone()], true, 0.05)
        .unwrap();
    let joined_uid = joined.uid.clone();
    stack
        .push(
            UndoCommand::Merge {
                uids: vec![left_uid, right_uid],
                merged: joined,
                removed: Vec::new(),
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.len(), 1);
    assert_eq!(store.segments()[0].name, "Opening");

    // 6. Delete
    stack
        .push(
            UndoCommand::Delete {
                uids: vec![joined_uid],
                removed: Vec::new(),
            },
            &mut store,
        )
        .unwrap();
    assert!(store.is_empty());

    // 7. Replace
    let rep = Segment::new(5.0, 15.0, "#22C55E", "Replaced");
    stack
        .push(
            UndoCommand::Replace {
                label: "Replace all".to_string(),
                new_segments: vec![rep],
                old_segments: Vec::new(),
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.len(), 1);

    // 8. Batch
    let b1 = Segment::new(20.0, 25.0, "#F59E0B", "B1");
    let b2 = Segment::new(30.0, 35.0, "#F59E0B", "B2");
    stack
        .push(
            UndoCommand::Batch {
                label: "Add two".to_string(),
                commands: vec![
                    UndoCommand::Add {
                        segment: b1,
                        index: None,
                    },
                    UndoCommand::Add {
                        segment: b2,
                        index: None,
                    },
                ],
            },
            &mut store,
        )
        .unwrap();
    assert_eq!(store.len(), 3);

    // Full undo all 8 steps -> empty store
    for _ in 0..8 {
        assert!(stack.undo(&mut store).unwrap().is_some());
    }
    assert!(store.is_empty());
    assert!(!stack.can_undo());

    // Full redo all 8 steps -> back to 3 segments
    for _ in 0..8 {
        assert!(stack.redo(&mut store).unwrap().is_some());
    }
    assert_eq!(store.len(), 3);

    // Undo 1 step, push new command -> redo tail must truncate cleanly
    stack.undo(&mut store).unwrap();
    assert!(stack.can_redo());
    stack
        .push(
            UndoCommand::Add {
                segment: Segment::new(40.0, 45.0, "#2F5BFF", "Branch"),
                index: None,
            },
            &mut store,
        )
        .unwrap();
    assert!(!stack.can_redo());
}

#[test]
fn test_timecode_and_model_error_edge_cases() {
    assert!(parse_timecode("").is_err());
    assert!(parse_timecode("not-a-timecode").is_err());
    assert!(parse_timecode("-00:00:05").is_err());
    assert_eq!(
        snap_to_nearest_keyframe(10.0, &[], None, SnapDirection::Before),
        10.0
    );

    let idx = KeyframeIndex::new();
    let fallback = vec![0.0, 4.0, 8.0];
    assert!(idx.is_on_keyframe(4.01, &fallback));
    assert!((idx.snap_cut_start(6.2, 20.0, true, ExportMode::Copy, &fallback) - 4.0).abs() < 1e-6);

    // Segment::from_record missing timestamps or invalid legacy fallback_fps
    let bad_rec = SegmentRecord {
        uid: None,
        start_sec: None,
        end_sec: None,
        start_frame: None,
        end_frame: None,
        color: None,
        name: None,
        enabled: true,
        auto_detected: false,
    };
    assert!(Segment::from_record(&bad_rec, 24.0).is_err());

    let legacy_zero_fps = SegmentRecord {
        uid: None,
        start_sec: None,
        end_sec: None,
        start_frame: Some(24),
        end_frame: Some(48),
        color: None,
        name: None,
        enabled: true,
        auto_detected: false,
    };
    assert!(Segment::from_record(&legacy_zero_fps, 0.0).is_err());
}
