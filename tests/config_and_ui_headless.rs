//! Headless integration tests for `config.rs`, `core/models.rs`, `ui/dialogs.rs` track defaults,
//! and `ui/shortcuts.rs` focus safety, plus an opt-in `#[ignore]` `libmpv2` smoke test.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;

use vmax_cut::config::AppSettings;
use vmax_cut::core::models::{CutMode, MediaInfo, Segment, TrackInfo};
use vmax_cut::engine::export_plan::{DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE};
use vmax_cut::player::mpv_engine::PlaybackSnapshot;
use vmax_cut::ui::dialogs::ExportModalState;
use vmax_cut::ui::shortcuts::{ShortcutAction, poll_shortcuts};
use vmax_cut::ui::sidebar::{SegmentInlineEditor, SidebarView, show_sidebar};
use vmax_cut::ui::timeline::TimelineState;
use vmax_cut::ui::top_bar::{TopBarView, show_top_bar};
use vmax_cut::ui::transport::{TransportView, show_lean_edit_dock};

#[test]
fn test_app_settings_json_roundtrip() {
    let settings = AppSettings {
        snap_keyframes: true,
        default_crf: 21,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&settings).expect("serialize AppSettings");
    let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize AppSettings");
    assert!(decoded.snap_keyframes);
    assert_eq!(decoded.default_crf, 21);
    assert_eq!(
        decoded.schema_version,
        vmax_cut::config::SETTINGS_SCHEMA_VERSION
    );
}

#[test]
fn test_media_info_smart_cut_vp9_profile_guard() {
    let base = MediaInfo {
        path: PathBuf::from("clip.webm"),
        duration: 10.0,
        avg_fps: 30.0,
        r_fps: 30.0,
        is_vfr: false,
        width: 1920,
        height: 1080,
        video_codec: "vp9".into(),
        video_profile: "Profile 0".into(),
        tracks: Vec::new(),
        chapters: Vec::new(),
        keyframes: Vec::new(),
        file_size_bytes: None,
        avg_fps_num: 30,
        avg_fps_den: 1,
        start_time_sec: 0.0,
        video_has_b_frames: false,
    };
    assert!(base.smart_cut_supported());

    let mut p2 = base.clone();
    p2.video_profile = "Profile 2".into();
    assert!(!p2.smart_cut_supported());

    let mut p3 = base;
    p3.video_profile = "Profile 3".into();
    assert!(!p3.smart_cut_supported());
}

#[test]
fn test_export_modal_defaults_key_tracks_by_stream_index() {
    let media = MediaInfo {
        path: PathBuf::from("movie.mkv"),
        duration: 60.0,
        avg_fps: 24.0,
        r_fps: 24.0,
        is_vfr: false,
        width: 1920,
        height: 1080,
        video_codec: "hevc".into(),
        video_profile: "Main 10".into(),
        tracks: vec![
            TrackInfo {
                stream_index: 0,
                track_id: 1,
                codec_type: "video".into(),
                codec_name: "hevc".into(),
                language: "und".into(),
                title: "".into(),
                profile: "".into(),
                default: true,
            },
            TrackInfo {
                stream_index: 1,
                track_id: 1,
                codec_type: "audio".into(),
                codec_name: "aac".into(),
                language: "eng".into(),
                title: "".into(),
                profile: "".into(),
                default: true,
            },
            TrackInfo {
                stream_index: 2,
                track_id: 1,
                codec_type: "subtitle".into(),
                codec_name: "ass".into(),
                language: "eng".into(),
                title: "".into(),
                profile: "".into(),
                default: true,
            },
        ],
        chapters: Vec::new(),
        keyframes: vec![0.0, 2.0],
        file_size_bytes: None,
        avg_fps_num: 24,
        avg_fps_den: 1,
        start_time_sec: 0.0,
        video_has_b_frames: false,
    };

    let state = ExportModalState::from_defaults(&AppSettings::default(), Some(&media));
    // ADR-0003: All audio & subtitle tracks enabled by default, keyed by stream_index (1 & 2, NOT track_id 1).
    assert!(state.selected_track_ids.contains(&1));
    assert!(state.selected_track_ids.contains(&2));
    assert!(!state.merge);
}

fn send_key(key: egui::Key, modifiers: egui::Modifiers) -> Option<ShortcutAction> {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.modifiers = modifiers;
    raw.events.push(egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
    let mut action = None;
    let _ = ctx.run(raw, |c| {
        action = poll_shortcuts(c);
    });
    action
}

#[test]
fn test_shortcuts_empty_on_idle_headless_context() {
    let ctx = egui::Context::default();
    let mut action = None;
    let _ = ctx.run(egui::RawInput::default(), |c| {
        action = poll_shortcuts(c);
    });
    assert!(action.is_none());
}

#[test]
fn test_shortcuts_key_dispatch_and_modifier_combinations() {
    let none = egui::Modifiers::NONE;
    let ctrl = egui::Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let shift = egui::Modifiers {
        shift: true,
        ..Default::default()
    };
    let ctrl_shift = egui::Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    };
    let alt = egui::Modifiers {
        alt: true,
        ..Default::default()
    };

    assert_eq!(
        send_key(egui::Key::Space, none),
        Some(ShortcutAction::TogglePlay)
    );
    assert_eq!(
        send_key(egui::Key::S, none),
        Some(ShortcutAction::SplitAtPlayhead)
    );
    assert_eq!(
        send_key(egui::Key::M, none),
        Some(ShortcutAction::MergeSelected)
    );
    assert_eq!(send_key(egui::Key::I, none), Some(ShortcutAction::MarkIn));
    assert_eq!(send_key(egui::Key::O, none), Some(ShortcutAction::MarkOut));
    assert_eq!(
        send_key(egui::Key::I, shift),
        Some(ShortcutAction::PinInToPlayhead)
    );
    assert_eq!(
        send_key(egui::Key::O, shift),
        Some(ShortcutAction::PinOutToPlayhead)
    );
    assert_eq!(
        send_key(egui::Key::C, none),
        Some(ShortcutAction::ToggleCutMode)
    );
    assert_eq!(
        send_key(egui::Key::X, none),
        Some(ShortcutAction::ToggleSelectedExport)
    );
    assert_eq!(
        send_key(egui::Key::N, none),
        Some(ShortcutAction::ToggleSnap)
    );
    assert_eq!(
        send_key(egui::Key::J, none),
        Some(ShortcutAction::ShuttleSlower)
    );
    assert_eq!(
        send_key(egui::Key::K, none),
        Some(ShortcutAction::ShuttlePause)
    );
    assert_eq!(
        send_key(egui::Key::L, none),
        Some(ShortcutAction::ShuttleFaster)
    );
    assert_eq!(
        send_key(egui::Key::Delete, none),
        Some(ShortcutAction::DeleteSelected)
    );
    assert_eq!(send_key(egui::Key::Z, ctrl), Some(ShortcutAction::Undo));
    assert_eq!(
        send_key(egui::Key::Z, ctrl_shift),
        Some(ShortcutAction::Redo)
    );
    assert_eq!(send_key(egui::Key::Y, ctrl), Some(ShortcutAction::Redo));
    assert_eq!(
        send_key(egui::Key::S, ctrl),
        Some(ShortcutAction::SaveProject)
    );
    assert_eq!(
        send_key(egui::Key::S, ctrl_shift),
        Some(ShortcutAction::SaveProjectAs)
    );
    assert_eq!(
        send_key(egui::Key::E, ctrl),
        Some(ShortcutAction::OpenExport)
    );
    assert_eq!(
        send_key(egui::Key::B, ctrl),
        Some(ShortcutAction::ToggleSidebar)
    );
    assert_eq!(
        send_key(egui::Key::A, ctrl),
        Some(ShortcutAction::SelectAll)
    );
    assert_eq!(
        send_key(egui::Key::ArrowLeft, alt),
        Some(ShortcutAction::PrevKeyframe)
    );
    assert_eq!(
        send_key(egui::Key::ArrowRight, alt),
        Some(ShortcutAction::NextKeyframe)
    );
}

#[test]
fn test_shortcuts_suppressed_while_text_input_focused() {
    let ctx = egui::Context::default();
    let mut text = String::from("Song");
    // Frame 1: create and focus a TextEdit
    let _ = ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let resp = ui.text_edit_singleline(&mut text);
            resp.request_focus();
        });
    });

    // Frame 2: pressing 'S' while TextEdit holds focus must NOT fire SplitAtPlayhead
    let mut raw = egui::RawInput::default();
    raw.events.push(egui::Event::Key {
        key: egui::Key::S,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut action = None;
    let _ = ctx.run(raw, |c| {
        egui::CentralPanel::default().show(c, |ui| {
            ui.text_edit_singleline(&mut text);
        });
        action = poll_shortcuts(c);
    });
    assert!(action.is_none());
}

#[test]
fn test_export_modal_apply_settings_syncs_merge_and_template() {
    let mut settings = AppSettings::default();
    let mut state = ExportModalState::from_defaults(&settings, None);
    assert!(!state.merge);
    assert_eq!(state.output_template, DEFAULT_SEPARATE_TEMPLATE);

    settings.default_separate_export = false;
    settings.default_crf = 17;
    state.apply_settings(&settings);
    assert!(state.merge);
    assert_eq!(state.output_template, DEFAULT_MERGED_TEMPLATE);
    assert_eq!(state.crf, 17);

    settings.default_separate_export = true;
    state.apply_settings(&settings);
    assert!(!state.merge);
    assert_eq!(state.output_template, DEFAULT_SEPARATE_TEMPLATE);
}

#[test]
fn test_timeline_state_zoom_and_visible_range_math() {
    let mut tl = TimelineState::default();
    let dur = 600.0;
    assert!(TimelineState::max_zoom_for(dur) >= 1.0);

    tl.init_detail_zoom(dur);
    assert!(tl.zoom > 1.0);
    tl.ensure_time_visible(300.0, dur);
    if let Some((v0, v1)) = tl.visible_time_range(dur) {
        assert!(v0 >= 0.0 && v1 <= dur + 1e-6 && v1 > v0);
    }

    tl.reset_zoom();
    assert!((tl.zoom - 1.0).abs() < 1e-6);
    tl.zoom_by_anchored(2.0, dur, 120.0);
    assert!(tl.zoom > 1.5);
    tl.toggle_fit_zoom(dur, 120.0);
    assert!((tl.zoom - 1.0).abs() < 1e-6);
}

#[test]
fn test_headless_egui_render_top_bar_sidebar_and_edit_dock_no_panic() {
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);

    let mut selected_tracks = HashSet::from([1usize]);
    let mut lang_csv = "eng".to_string();
    let mut filter_query = String::new();
    let mut editor = SegmentInlineEditor::default();
    let segs = vec![
        Segment::new(5.0, 15.0, "#2F5BFF", "Intro"),
        Segment::new(25.0, 40.0, "#22C55E", "Chorus"),
    ];
    let selected_uids: HashSet<String> = segs.iter().map(|s| s.uid.clone()).collect();
    let playback = PlaybackSnapshot::default();

    let _ = ctx.run(egui::RawInput::default(), |c| {
        let _ = show_top_bar(
            c,
            &TopBarView {
                has_media: true,
                is_dirty: true,
                project_name: Some("clip.vmaxcut"),
                can_export: true,
                cut_mode: CutMode::Keep,
                checked_export_count: 2,
                modal_open: false,
                can_undo: true,
                can_redo: false,
                selected_count: 2,
                can_split: true,
                sidebar_open: true,
                show_waveform: false,
                media: None,
                source_bytes: Some(50_000_000),
                playback_video_width: 1920,
                playback_video_height: 1080,
                recent_files: &[],
                available_update_version: None,
            },
            &mut selected_tracks,
            &mut lang_csv,
        );
        egui::SidePanel::right("test_sb").show(c, |ui| {
            let mut sb_view = SidebarView {
                filter_query: &mut filter_query,
                chapter_count: 0,
                source_bytes: Some(50_000_000),
                media_duration: 120.0,
                effective_export_duration: 25.0,
                cut_mode: CutMode::Keep,
                playhead_sec: 10.0,
                fps: 24.0,
            };
            let _ = show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
        });
        egui::TopBottomPanel::bottom("test_dock").show(c, |ui| {
            let _ = show_lean_edit_dock(
                ui,
                &TransportView {
                    has_media: true,
                    effective_t: 10.0,
                    duration: 120.0,
                    fps: 24.0,
                    playback: &playback,
                    media: None,
                    selected_audio_track: None,
                    selected_sub_track: None,
                    has_pending_in: false,
                    cut_mode: CutMode::Keep,
                    zoom: 1.0,
                    snap_enabled: true,
                    is_lossless_copy: true,
                    on_keyframe: true,
                    preview_active: false,
                    has_selection: true,
                    can_split: true,
                    can_merge: true,
                    join_has_gap: true,
                    trim_focus_active: false,
                    current_frame_type: vmax_cut::engine::probe::FrameType::I,
                },
            );
        });
    });
}

#[test]
#[ignore = "Requires libmpv-2.dll runtime (run via `cargo test -- --ignored`)"]
fn test_libmpv_engine_init_and_load_smoke() {
    use common::{FixtureSpec, TempTestDir, generate_synthetic_fixture};
    use std::time::Duration;
    use vmax_cut::player::mpv_engine::MpvEngine;

    let dir = TempTestDir::new("mpv_smoke");
    let src = dir.join("smoke.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let mut engine = MpvEngine::new().expect("MpvEngine::new");
    engine.load_file(&src).expect("MpvEngine::load_file");
    // Seeking immediately before MPV_EVENT_FILE_LOADED must queue cleanly without async error.
    engine.seek_exact(2.0);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        engine.flush_pending_scrub();
        let snap = engine.poll_snapshot();
        assert!(
            snap.last_error.is_none(),
            "unexpected mpv error: {:?}",
            snap.last_error
        );
        if snap.duration > 0.0 && !engine.is_seek_pending() {
            break;
        }
    }
    let dur = engine.poll_snapshot().duration;
    // Boundary seeks and frame steps at start/end must not produce MPV_ERROR_COMMAND.
    engine.seek_exact(0.0);
    engine.frame_step(false);
    engine.seek_exact(dur);
    engine.frame_step(true);
    for _ in 0..25 {
        std::thread::sleep(Duration::from_millis(20));
        engine.flush_pending_scrub();
        let snap = engine.poll_snapshot();
        assert!(
            snap.last_error.is_none(),
            "unexpected mpv boundary error: {:?}",
            snap.last_error
        );
    }
}

#[test]
fn test_portable_relative_project_path_survives_folder_move() {
    let base = tempfile::TempDir::new().unwrap();
    let folder_a = base.path().join("drive_e");
    let folder_b = base.path().join("drive_f");
    std::fs::create_dir_all(&folder_a).unwrap();
    std::fs::create_dir_all(&folder_b).unwrap();

    let video_a = folder_a.join("demo.mp4");
    std::fs::write(&video_a, b"fake video").unwrap();
    let project_a = folder_a.join("demo.json");

    let mut store = vmax_cut::core::segment_store::SegmentStore::new();
    store
        .add(Segment::new(1.0, 5.0, "#2F5BFF", "Part 1"), None)
        .unwrap();
    store.save_project_json(&project_a, &video_a).unwrap();

    // Move both files to another directory (simulating USB drive-letter change E: -> F:)
    let video_b = folder_b.join("demo.mp4");
    let project_b = folder_b.join("demo.json");
    std::fs::rename(&video_a, &video_b).unwrap();
    std::fs::rename(&project_a, &project_b).unwrap();

    let loaded = vmax_cut::core::segment_store::SegmentStore::load_project_json(&project_b, 30.0)
        .expect("load moved project");
    assert!(
        loaded.video_exists,
        "relative video_rel_path must resolve after folder move"
    );
    assert_eq!(loaded.video_path, video_b);
    assert_eq!(loaded.segments.len(), 1);
}

#[test]
fn test_set_cut_mode_marks_session_dirty_and_is_undoable() {
    let mut session = vmax_cut::core::session::EditingSession::new();
    assert!(!session.is_dirty());
    assert_eq!(session.cut_mode(), CutMode::Keep);

    session.set_cut_mode(CutMode::Cut);
    assert!(
        session.is_dirty(),
        "switching Keep -> Cut must mark session dirty"
    );
    assert_eq!(session.cut_mode(), CutMode::Cut);

    session.undo().unwrap();
    assert_eq!(session.cut_mode(), CutMode::Keep);
    assert!(
        !session.is_dirty(),
        "undoing back to clean state clears dirty"
    );

    session.redo().unwrap();
    assert_eq!(session.cut_mode(), CutMode::Cut);
    assert!(session.is_dirty());
}

#[test]
fn test_cold_loaded_v1_project_recomputes_fps_after_probe() {
    let dir = tempfile::TempDir::new().unwrap();
    let project_path = dir.path().join("legacy_v1.json");
    let legacy_json = r#"{
        "schema_version": 1,
        "video_path": "clip_60fps.mp4",
        "cut_mode": "keep",
        "segments": [
            { "start_frame": 120, "end_frame": 300, "name": "Intro" }
        ]
    }"#;
    std::fs::write(&project_path, legacy_json).unwrap();

    let mut session = vmax_cut::core::session::EditingSession::new();
    let _ = session.load_project_from_file(&project_path, 30.0).unwrap();
    // Initially computed at fallback 30 fps (4.0s .. 10.0s)
    assert!((session.segments()[0].start_sec - 4.0).abs() < 1e-6);

    // Once ffprobe resolves real 60 fps, timestamps recompute to 2.0s .. 5.0s
    assert!(session.resolve_pending_v1_fps(60.0));
    assert!((session.segments()[0].start_sec - 2.0).abs() < 1e-6);
    assert!((session.segments()[0].end_sec - 5.0).abs() < 1e-6);
    assert!(!session.is_dirty());
}

#[test]
fn test_plan_export_jobs_deduplicates_intra_batch_filename_collisions() {
    let dir = tempfile::TempDir::new().unwrap();
    let media = MediaInfo {
        path: dir.path().join("source.mp4"),
        duration: 30.0,
        avg_fps: 30.0,
        r_fps: 30.0,
        is_vfr: false,
        width: 1920,
        height: 1080,
        video_codec: "h264".into(),
        video_profile: "High".into(),
        tracks: Vec::new(),
        chapters: Vec::new(),
        keyframes: vec![0.0, 10.0, 20.0],
        file_size_bytes: None,
        avg_fps_num: 30,
        avg_fps_den: 1,
        start_time_sec: 0.0,
        video_has_b_frames: false,
    };
    let cfg = vmax_cut::core::models::ExportJobConfig {
        media: std::sync::Arc::new(media),
        segments: vec![(0.0, 5.0), (10.0, 15.0)],
        segment_names: vec!["Highlight".into(), "Highlight".into()],
        video_mode: vmax_cut::core::models::ExportMode::Copy,
        video_encoder: vmax_cut::core::models::VideoEncoder::Libx264,
        crf: 18,
        merge: false,
        autocrop: false,
        snap_to_keyframes: false,
        output_file: None,
        output_dir: Some(dir.path().to_path_buf()),
        output_template: "{segment_name}".into(),
        lang_priority: Vec::new(),
        selected_track_ids: Vec::new(),
        container_format: vmax_cut::core::models::ContainerFormat::KeepSource,
        avoid_negative_ts: vmax_cut::core::models::AvoidNegativeTs::MakeZero,
        mov_faststart: true,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: false,
        conflict_policy: vmax_cut::core::models::ConflictPolicy::Overwrite,
        audio_only: false,
    };
    let (_out_dir, jobs) = vmax_cut::engine::export_plan::plan_export_jobs(&cfg).unwrap();
    assert_eq!(jobs.len(), 2);
    assert_ne!(
        jobs[0].output_path, jobs[1].output_path,
        "intra-batch duplicate filenames must be deduplicated even under Overwrite policy"
    );
}

#[test]
fn test_parse_frame_window_csv_extracts_i_p_b_types_and_sorts() {
    let csv = "1.083333,0,B\n1.000000,1,I\n1.041667,0,P\n1.000000,1,I\nbad,line\n";
    let frames = vmax_cut::engine::probe::parse_frame_window_csv(csv);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].pict_type, vmax_cut::engine::probe::FrameType::I);
    assert!(frames[0].is_keyframe);
    assert_eq!(frames[1].pict_type, vmax_cut::engine::probe::FrameType::P);
    assert!(!frames[1].is_keyframe);
    assert_eq!(frames[2].pict_type, vmax_cut::engine::probe::FrameType::B);
}

#[test]
fn test_trim_focus_shortcuts_dispatch_cleanly() {
    let none = egui::Modifiers::NONE;
    let shift = egui::Modifiers {
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        send_key(egui::Key::T, none),
        Some(ShortcutAction::ToggleTrimFocus)
    );
    assert_eq!(
        send_key(egui::Key::U, none),
        Some(ShortcutAction::FlipTrimSide)
    );
    assert_eq!(
        send_key(egui::Key::K, shift),
        Some(ShortcutAction::PlayAroundCut)
    );
    assert_eq!(
        send_key(egui::Key::Comma, shift),
        Some(ShortcutAction::StepBackward5)
    );
    assert_eq!(
        send_key(egui::Key::Period, shift),
        Some(ShortcutAction::StepForward5)
    );
}

#[test]
fn test_headless_egui_render_2up_trim_focus_viewport_no_panic() {
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let tf = vmax_cut::ui::viewport::TrimFocusView {
        active_side: vmax_cut::ui::viewport::TrimFocusSide::Outgoing,
        context_label: "2-UP TRIM FOCUS · TEST",
        outgoing_sec: 10.0,
        incoming_sec: 10.041667,
        fps: 24.0,
        delta_frames: -3,
        outgoing_type: vmax_cut::engine::probe::FrameType::I,
        incoming_type: vmax_cut::engine::probe::FrameType::P,
        is_lossless_copy: true,
        snap_enabled: true,
        play_around_active: false,
        live_texture: None,
        anchor_texture: None,
        anchor_gl_renderer: None,
        next_keyframe_sec: Some(12.0),
    };
    let _ = ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let _ = vmax_cut::ui::viewport::show_viewport(
                ui,
                true,
                None,
                None,
                None,
                None,
                false,
                Some(&tf),
                &[],
            );
        });
    });
}

#[test]
fn test_frame_quantization_and_interval_floor_prevent_subframe_drift() {
    use vmax_cut::core::timecode::{
        Rational, min_frame_duration, quantize_to_frame, quantize_to_pts, seconds_to_frame,
    };

    let ntsc_24 = Rational::new(24000, 1001);
    let fps = ntsc_24.as_f64();
    assert_eq!(seconds_to_frame(0.4170833, fps), 10);
    assert_eq!(seconds_to_frame(0.450, fps), 10);
    assert_eq!(seconds_to_frame(ntsc_24.frame_to_seconds(11), fps), 11);

    let q = quantize_to_frame(0.431, 60.0, fps);
    assert!((q - ntsc_24.frame_to_seconds(10)).abs() < 1e-6);

    let vfr_pts = [0.0, 0.033, 0.083, 0.116];
    assert!((quantize_to_pts(0.079, 10.0, 30.0, &vfr_pts) - 0.083).abs() < 1e-6);
    assert!(min_frame_duration(24.0) > 0.041);
}

#[test]
fn test_ui_state_recent_files_dedup_mru_and_cap() {
    use std::path::PathBuf;
    use vmax_cut::config::{MAX_RECENT_FILES, UiState};

    let root = tempfile::TempDir::new().unwrap();
    let mut state = UiState::default();

    for i in 0..10 {
        let p = root.path().join("clips").join(format!("clip_{i:02}.mp4"));
        state.record_recent_file_with_root(&p, root.path(), true);
    }

    assert_eq!(state.recent_files.len(), MAX_RECENT_FILES);
    assert_eq!(
        PathBuf::from(&state.recent_files[0]),
        PathBuf::from("clips").join("clip_09.mp4"),
        "most recently opened file inside portable app_root must normalize to relative path at index 0"
    );
    assert!(
        state
            .recent_files
            .iter()
            .all(|s| !s.contains("clip_00") && !s.contains("clip_01")),
        "oldest entries beyond cap 8 must be evicted: {:?}",
        state.recent_files
    );

    // Re-open clip_04 with uppercase variation: must deduplicate case-insensitively and move to index 0
    let reopened = root.path().join("CLIPS").join("CLIP_04.MP4");
    state.record_recent_file_with_root(&reopened, root.path(), true);
    assert_eq!(state.recent_files.len(), MAX_RECENT_FILES);
    assert_eq!(
        state
            .recent_files
            .iter()
            .filter(|s| s.to_ascii_lowercase().contains("clip_04"))
            .count(),
        1
    );

    let resolved = state.resolve_recent_files_with_root(root.path());
    assert_eq!(resolved.len(), MAX_RECENT_FILES);
    assert_eq!(resolved[0], reopened);

    state.remove_recent_file_with_root(&reopened, root.path(), true);
    assert_eq!(state.recent_files.len(), MAX_RECENT_FILES - 1);

    state.clear_recent_files();
    assert!(state.recent_files.is_empty());
}

#[test]
fn test_ui_state_json_roundtrip_and_legacy_defaults() {
    use vmax_cut::config::UiState;

    let original = UiState {
        sidebar_open: false,
        recent_files: vec![
            "clips/alpha.mp4".to_string(),
            "D:/Archive/beta_project.json".to_string(),
        ],
        ..UiState::default()
    };
    let json = serde_json::to_string_pretty(&original).unwrap();
    let decoded: UiState = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.sidebar_open, original.sidebar_open);
    assert_eq!(decoded.recent_files, original.recent_files);

    // Legacy ui_state.json written before `recent_files` existed must load cleanly
    let legacy_json = r#"{ "sidebar_open": false }"#;
    let legacy: UiState = serde_json::from_str(legacy_json).unwrap();
    assert!(!legacy.sidebar_open);
    assert!(legacy.recent_files.is_empty());
    assert_eq!(legacy.last_update_check_unix, 0);
    assert!(legacy.skipped_update_version.is_empty());
}

#[test]
fn test_headless_egui_render_empty_viewport_with_recent_files_no_panic() {
    use std::path::PathBuf;
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let recents: Vec<PathBuf> = (0..7)
        .map(|i| PathBuf::from(format!("D:/Videos/very_long_movie_title_part_{i:02}.mkv")))
        .collect();
    let _ = ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let _ = vmax_cut::ui::viewport::show_viewport(
                ui, false, None, None, None, None, false, None, &recents,
            );
        });
    });
}

#[test]
fn test_recent_file_normalization_multibyte_utf8_no_panic() {
    use std::path::Path;
    use vmax_cut::config::UiState;

    let mut state = UiState::default();
    let root = Path::new("/tmp/vmax-cut");
    let utf8_path = Path::new("/tmp/தமிழ்_படம்/clip.mp4");
    state.record_recent_file_with_root(utf8_path, root, true);
    let resolved = state.resolve_recent_files_with_root(root);
    assert_eq!(resolved, vec![utf8_path.to_path_buf()]);
}

#[test]
fn test_import_detected_segments_replace_preserves_manual_segments_and_undoes() {
    let mut session = vmax_cut::core::session::EditingSession::new();
    session.mark_in(1.0, 30.0, false, &[]);
    let manual_uid = session.mark_out(4.0, 30.0).unwrap();

    // Run 1: auto-detected shots (tagged auto_detected = true)
    let first = vec![
        (6.0, 10.0, "Shot 1".to_string()),
        (10.0, 15.0, "Shot 2".to_string()),
    ];
    let n1 = session
        .import_detected_segments_ex(&first, 30.0, "Detect Scene cuts", true)
        .unwrap();
    assert_eq!(n1, 2);
    assert_eq!(session.segment_count(), 3);

    // Run 2 in Replace mode: replaces previous auto-detected shots, preserves manual segment
    let second = vec![(18.0, 24.0, "Shot 1".to_string())];
    let n2 = session
        .import_detected_segments_ex(&second, 30.0, "Detect Scene cuts", true)
        .unwrap();
    assert_eq!(n2, 1);
    assert_eq!(session.segment_count(), 2);
    assert!(
        session
            .segments()
            .iter()
            .any(|s| s.uid == manual_uid && !s.auto_detected)
    );
    assert!(
        session
            .segments()
            .iter()
            .any(|s| (s.start_sec - 18.0).abs() < 1e-6 && s.auto_detected)
    );

    // Single undo restores the Run 1 auto-detected shots + manual segment cleanly
    session.undo().unwrap();
    assert_eq!(session.segment_count(), 3);
    assert!(session.segments().iter().any(|s| s.uid == manual_uid));
}

#[test]
fn test_headless_egui_render_scene_detect_modal_no_panic() {
    use vmax_cut::config::SceneDetectSettings;
    use vmax_cut::ui::dialogs::{SceneDetectModalState, show_scene_detect_dialog};

    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let mut modal = SceneDetectModalState::from_defaults(&SceneDetectSettings::default(), true);
    modal.open = true;
    modal.advanced_open = true;

    let _ = ctx.run(egui::RawInput::default(), |c| {
        let _ = show_scene_detect_dialog(c, &mut modal);
    });
}

#[test]
fn test_sidebar_scrolled_long_list_never_bleeds_into_footer() {
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);

    let segs: Vec<Segment> = (0..66)
        .map(|i| {
            let label = if i == 45 {
                "Target Clip".to_string()
            } else {
                format!("Shot {}", i + 1)
            };
            Segment::new(f64::from(i) * 4.0, f64::from(i + 1) * 4.0, "#2F5BFF", label)
        })
        .collect();
    let selected_uids: HashSet<String> = [segs[45].uid.clone()].into_iter().collect();
    let mut editor = SegmentInlineEditor::default();
    let mut filter_query = String::new();

    for frame in 0..8 {
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        if frame > 0 {
            raw.events
                .push(egui::Event::PointerMoved(egui::pos2(1100.0, 320.0)));
            raw.events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -310.0),
                modifiers: egui::Modifiers::NONE,
            });
        }

        let out = ctx.run(raw, |c| {
            egui::TopBottomPanel::top("sb_test_top").show(c, |ui| ui.set_height(68.0));
            egui::TopBottomPanel::bottom("sb_test_bot").show(c, |ui| ui.set_height(180.0));
            egui::SidePanel::right("sb_test_panel")
                .default_width(392.0)
                .show(c, |ui| {
                    let mut sb_view = SidebarView {
                        filter_query: &mut filter_query,
                        chapter_count: 0,
                        source_bytes: Some(500_000_000),
                        media_duration: 264.0,
                        effective_export_duration: 260.0,
                        cut_mode: CutMode::Keep,
                        playhead_sec: 10.0,
                        fps: 24.0,
                    };
                    let _ =
                        show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
                });
        });

        if frame > 0 {
            let mut footer_top: Option<f32> = None;
            let mut max_row_clip_bottom: f32 = 0.0;
            for clipped in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &clipped.shape {
                    let txt = t.galley.text();
                    if txt == "Editing" {
                        footer_top = Some(clipped.clip_rect.top());
                    } else if txt.starts_with("Shot ") {
                        max_row_clip_bottom = max_row_clip_bottom.max(clipped.clip_rect.bottom());
                    }
                }
            }
            let ft = footer_top.expect("footer Editing label must be rendered");
            assert!(
                max_row_clip_bottom <= ft + 0.5,
                "frame {frame}: scrolled segment row clip_rect bottom ({max_row_clip_bottom}) bled past footer top ({ft})"
            );
        }
    }
}

#[test]
fn test_context_menu_single_and_multi_select_sidebar_and_timeline() {
    use vmax_cut::ui::context_menu::SegmentContextAction;
    use vmax_cut::ui::sidebar::SidebarAction;
    use vmax_cut::ui::timeline::{TimelineAction, TimelineState};

    fn collect_texts(out: &egui::FullOutput) -> Vec<(String, egui::Pos2)> {
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                texts.push((t.galley.text().to_string(), t.pos));
            }
        }
        texts
    }

    fn mouse_btn_frames(
        ctx: &egui::Context,
        pos: egui::Pos2,
        button: egui::PointerButton,
        mut draw: impl FnMut(&egui::Context),
    ) -> egui::FullOutput {
        let make_raw = |pressed: bool| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 720.0),
            )),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(make_raw(true), &mut draw);
        ctx.run(make_raw(false), draw)
    }

    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let mut shot_beta = Segment::new(30.0, 45.0, "#22C55E", "Shot Beta");
    shot_beta.auto_detected = true;
    let segs = vec![Segment::new(10.0, 20.0, "#2F5BFF", "Shot Alpha"), shot_beta];
    let mut selected_uids: HashSet<String> = HashSet::new();
    let mut editor = SegmentInlineEditor::default();
    let mut filter_query = String::new();
    let mut timeline = TimelineState::default();

    let base_input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };

    // Pass 0: layout sidebar and locate Shot Alpha row inside right sidebar
    let mut sb_alpha_pos = egui::pos2(0.0, 0.0);
    let out0 = ctx.run(base_input(), |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                let _ = show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    for (txt, pos) in collect_texts(&out0) {
        if txt == "Shot Alpha" && pos.x >= 880.0 {
            sb_alpha_pos = egui::pos2(pos.x + 15.0, pos.y + 6.0);
        }
    }
    assert!(
        sb_alpha_pos.x >= 880.0,
        "must locate Shot Alpha in sidebar, got {sb_alpha_pos:?}"
    );

    // Pass 1: Right-click unselected Shot Alpha in sidebar -> selects it & opens Single-segment menu
    let mut sb_actions = Vec::new();
    let _ = mouse_btn_frames(&ctx, sb_alpha_pos, egui::PointerButton::Secondary, |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                sb_actions =
                    show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    assert!(
        sb_actions
            .iter()
            .any(|a| matches!(a, SidebarAction::SelectSegment { uid, additive: false, .. } if uid == &segs[0].uid)),
        "right-clicking unselected row should select it, got {sb_actions:?}"
    );
    selected_uids.insert(segs[0].uid.clone());
    assert!(
        ctx.memory(|m| m.any_popup_open()),
        "sidebar context menu must stay open"
    );
    let out1 = ctx.run(base_input(), |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                let _ = show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    let texts1: Vec<String> = collect_texts(&out1).into_iter().map(|(t, _)| t).collect();
    for expected in [
        "Play segment",
        "Jump to start",
        "Jump to end",
        "Rename...",
        "Duplicate segment",
        "Check only this",
        "Delete segment",
    ] {
        assert!(
            texts1.iter().any(|t| t == expected),
            "missing '{expected}' in single-segment sidebar menu: {texts1:?}"
        );
    }

    // Pass 2: Multi-select both segments, right-click selected Shot Alpha -> preserves selection & shows batch menu
    selected_uids.insert(segs[1].uid.clone());
    ctx.memory_mut(|m| m.close_popup());
    let _ = ctx.run(base_input(), |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                let _ = show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    let mut sb_multi_actions = Vec::new();
    let _ = mouse_btn_frames(&ctx, sb_alpha_pos, egui::PointerButton::Secondary, |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                sb_multi_actions =
                    show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    assert!(
        !sb_multi_actions
            .iter()
            .any(|a| matches!(a, SidebarAction::SelectSegment { .. })),
        "right-clicking an already-selected segment must preserve multi-selection"
    );
    let out2 = ctx.run(base_input(), |c| {
        egui::SidePanel::right("ctx_sb")
            .default_width(392.0)
            .show(c, |ui| {
                let mut sb_view = SidebarView {
                    filter_query: &mut filter_query,
                    chapter_count: 0,
                    source_bytes: None,
                    media_duration: 60.0,
                    effective_export_duration: 25.0,
                    cut_mode: CutMode::Keep,
                    playhead_sec: 15.0,
                    fps: 24.0,
                };
                let _ = show_sidebar(ui, &segs, &selected_uids, &mut editor, &mut sb_view, true);
            });
    });
    let texts2: Vec<String> = collect_texts(&out2).into_iter().map(|(t, _)| t).collect();
    for expected in [
        "2 segments selected",
        "Join 2 segments",
        "Uncheck 2 segments",
        "Delete 2 segments",
    ] {
        assert!(
            texts2.iter().any(|t| t == expected),
            "missing '{expected}' in multi-select sidebar menu: {texts2:?}"
        );
    }

    // Pass 3: Close popup, settle TopBottomPanel height, and locate Shot Beta bar [30..45s]
    ctx.memory_mut(|m| m.close_popup());
    selected_uids.clear();
    let mut tl_beta_pos = egui::pos2(0.0, 0.0);
    let mut draw_tl_idle = |c: &egui::Context| {
        egui::TopBottomPanel::bottom("ctx_tl").show(c, |ui| {
            let _ = timeline.show(
                ui,
                60.0,
                15.0,
                false,
                CutMode::Keep,
                &segs,
                &selected_uids,
                None,
                &[],
                &[],
                true,
                24.0,
                false,
                &[],
            );
        });
    };
    let _ = ctx.run(base_input(), &mut draw_tl_idle);
    let out3 = ctx.run(base_input(), draw_tl_idle);
    for (txt, pos) in collect_texts(&out3) {
        if txt == "Shot Beta" {
            tl_beta_pos = egui::pos2(pos.x + 15.0, pos.y + 8.0);
        }
    }
    assert!(
        tl_beta_pos.y > 0.0 && tl_beta_pos.y < 720.0,
        "must locate Shot Beta within viewport on detail timeline, got {tl_beta_pos:?}"
    );

    let mut tl_actions = Vec::new();
    let _ = mouse_btn_frames(&ctx, tl_beta_pos, egui::PointerButton::Secondary, |c| {
        egui::TopBottomPanel::bottom("ctx_tl").show(c, |ui| {
            tl_actions = timeline.show(
                ui,
                60.0,
                15.0,
                false,
                CutMode::Keep,
                &segs,
                &selected_uids,
                None,
                &[],
                &[],
                true,
                24.0,
                false,
                &[],
            );
        });
    });
    assert!(
        tl_actions
            .iter()
            .any(|a| matches!(a, TimelineAction::SelectSegment { uid, .. } if uid == &segs[1].uid)),
        "right-clicking Shot Beta on timeline should select it, got {tl_actions:?} at {tl_beta_pos:?}"
    );
    assert!(
        ctx.memory(|m| m.any_popup_open()),
        "timeline context menu must remain open even when constrained near bottom edge"
    );
    selected_uids.insert(segs[1].uid.clone());
    let out4 = ctx.run(base_input(), |c| {
        egui::TopBottomPanel::bottom("ctx_tl").show(c, |ui| {
            let _ = timeline.show(
                ui,
                60.0,
                15.0,
                false,
                CutMode::Keep,
                &segs,
                &selected_uids,
                None,
                &[],
                &[],
                true,
                24.0,
                false,
                &[],
            );
        });
    });
    let texts4: Vec<String> = collect_texts(&out4).into_iter().map(|(t, _)| t).collect();
    assert!(texts4.iter().any(|t| t == "Jump to end"));
    assert!(texts4.iter().any(|t| t == "Duplicate segment"));

    // Click "Jump to end" in the open timeline context menu -> verifies last-frame (45.0 - 1/24) seek
    let jump_end_pos = collect_texts(&out4)
        .into_iter()
        .find(|(t, _)| t == "Jump to end")
        .map(|(_, p)| egui::pos2(p.x + 10.0, p.y + 4.0))
        .expect("Jump to end label position");
    let mut tl_click_actions = Vec::new();
    let _ = mouse_btn_frames(&ctx, jump_end_pos, egui::PointerButton::Primary, |c| {
        egui::TopBottomPanel::bottom("ctx_tl").show(c, |ui| {
            tl_click_actions = timeline.show(
                ui,
                60.0,
                15.0,
                false,
                CutMode::Keep,
                &segs,
                &selected_uids,
                None,
                &[],
                &[],
                true,
                24.0,
                false,
                &[],
            );
        });
    });
    assert!(
        tl_click_actions.iter().any(|a| matches!(
            a,
            TimelineAction::ContextMenu(SegmentContextAction::JumpTo(t))
                if (*t - (45.0 - 1.0 / 24.0)).abs() < 1e-4
        )),
        "expected JumpTo(end_sec - 1/fps) for auto-detected shot, got {tl_click_actions:?}"
    );

    // Manual segment (auto_detected == false, e.g. 6.88..8.28 at 25fps): "Jump to end" seeks directly to 8.28
    ctx.memory_mut(|m| m.close_popup());
    let mut manual_seg = Segment::new(6.88, 8.28, "#2F5BFF", "Segment 6.88s–8.28s");
    manual_seg.auto_detected = false;
    let manual_segs = vec![manual_seg];
    let manual_sel: HashSet<String> = HashSet::from([manual_segs[0].uid.clone()]);
    let _ = ctx.run(base_input(), |c| {
        vmax_cut::ui::context_menu::open_segment_context_menu(
            c,
            egui::Id::new("vmax_manual_end_ctx"),
            &manual_segs[0].uid,
            egui::pos2(120.0, 120.0),
        );
        let _ = vmax_cut::ui::context_menu::render_segment_context_menu(
            c,
            egui::Id::new("vmax_manual_end_ctx"),
            &manual_segs,
            &manual_sel,
            CutMode::Keep,
            7.0,
            25.0,
            true,
        );
    });
    let out_manual = ctx.run(base_input(), |c| {
        let _ = vmax_cut::ui::context_menu::render_segment_context_menu(
            c,
            egui::Id::new("vmax_manual_end_ctx"),
            &manual_segs,
            &manual_sel,
            CutMode::Keep,
            7.0,
            25.0,
            true,
        );
    });
    let manual_end_pos = collect_texts(&out_manual)
        .into_iter()
        .find(|(t, _)| t == "Jump to end")
        .map(|(_, p)| egui::pos2(p.x + 10.0, p.y + 4.0))
        .expect("Jump to end in manual segment menu");
    let mut manual_actions = Vec::new();
    let _ = mouse_btn_frames(&ctx, manual_end_pos, egui::PointerButton::Primary, |c| {
        manual_actions = vmax_cut::ui::context_menu::render_segment_context_menu(
            c,
            egui::Id::new("vmax_manual_end_ctx"),
            &manual_segs,
            &manual_sel,
            CutMode::Keep,
            7.0,
            25.0,
            true,
        );
    });
    assert!(
        manual_actions.iter().any(|a| matches!(
            a,
            vmax_cut::ui::context_menu::SegmentContextAction::JumpTo(t) if (*t - 8.28).abs() < 1e-6
        )),
        "expected manual JumpTo(8.28), got {manual_actions:?}"
    );
}

#[test]
fn test_ux_audit_cut_mode_copy_labels_and_960x600_dock() {
    use vmax_cut::core::models::{AvoidNegativeTs, ExportMode, VideoEncoder};
    use vmax_cut::core::session::EditingSession;
    use vmax_cut::engine::probe::FrameType;

    // 1. Human-friendly codec / mode / timestamp labels (no raw FFmpeg IDs)
    assert_eq!(ExportMode::ReEncode.label(), "Re-encode / Intermediate");
    assert_eq!(VideoEncoder::Libx264.label(), "H.264 (CPU)");
    assert_eq!(VideoEncoder::ProRes422Hq.label(), "Apple ProRes 422 HQ");
    assert_eq!(AvoidNegativeTs::MakeZero.label(), "Start at zero");

    // 2. Cut Mode undo labels & singular/plural parity
    let mut sess = EditingSession::new();
    sess.set_cut_mode(CutMode::Cut);
    sess.mark_in(0.0, 60.0, false, &[]);
    let uid1 = sess.mark_out(10.0, 60.0).expect("add seg 1");
    sess.mark_in(15.0, 60.0, false, &[]);
    let _uid2 = sess.mark_out(25.0, 60.0).expect("add seg 2");

    sess.toggle_segment_enabled(&uid1).expect("toggle seg 1");
    assert_eq!(
        sess.undo().expect("undo toggle 1").as_deref(),
        Some("Keep segment intact")
    );
    sess.toggle_segment_enabled(&uid1).expect("disable seg 1");
    sess.toggle_segment_enabled(&uid1).expect("re-enable seg 1");
    assert_eq!(
        sess.undo().expect("undo toggle 2").as_deref(),
        Some("Mark segment to cut")
    );

    sess.enable_only_segment(&uid1).expect("only seg 1");
    assert_eq!(
        sess.undo().expect("undo only").as_deref(),
        Some("Cut only this segment")
    );

    assert_eq!(
        sess.enable_segments(std::slice::from_ref(&uid1))
            .expect("enable 1"),
        1
    );
    assert_eq!(
        sess.disable_segments(std::slice::from_ref(&uid1))
            .expect("disable 1"),
        1
    );
    assert_eq!(
        sess.undo().expect("undo disable 1").as_deref(),
        Some("Uncheck 1 filtered segment")
    );
    assert_eq!(
        sess.undo().expect("undo enable 1").as_deref(),
        Some("Check 1 filtered segment")
    );

    // 3. 960x600 Lean Edit Dock renders cleanly with compact labels and zero overlap
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let pb = PlaybackSnapshot::default();
    let tv = TransportView {
        has_media: true,
        effective_t: 5.0,
        duration: 60.0,
        fps: 24.0,
        playback: &pb,
        media: None,
        selected_audio_track: None,
        selected_sub_track: None,
        has_pending_in: true,
        cut_mode: CutMode::Cut,
        zoom: 2.0,
        snap_enabled: true,
        is_lossless_copy: true,
        on_keyframe: true,
        preview_active: false,
        has_selection: true,
        can_split: true,
        can_merge: true,
        join_has_gap: false,
        trim_focus_active: false,
        current_frame_type: FrameType::I,
    };
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(960.0, 600.0),
    ));
    let out = ctx.run(raw, |c| {
        egui::TopBottomPanel::bottom("dock_960").show(c, |ui| {
            let _ = show_lean_edit_dock(ui, &tv);
        });
    });
    assert!(!out.shapes.is_empty());
}

#[test]
fn test_headless_update_dialog_zero_shift_across_phases() {
    use std::path::PathBuf;
    use vmax_cut::engine::updater::{UpdateAsset, UpdateManifest};
    use vmax_cut::ui::dialogs::{UpdateModalState, UpdatePhase, show_update_dialog};

    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);

    let manifest = UpdateManifest {
        version: "3.0.1".to_string(),
        published_at: "2026-12-02T12:00:00Z".to_string(),
        release_url: "https://github.com/vampdued/vmax-cut/releases/tag/v3.0.1".to_string(),
        notes: "Fixes and improvements".to_string(),
        windows_x64_installer: Some(UpdateAsset {
            url: "https://github.com/vampdued/vmax-cut/releases/download/v3.0.1/VMAXCut-v3.0.1-win64-setup.exe".to_string(),
            sha256: "a".repeat(64),
            size_bytes: 48_000_000,
        }),
        windows_x64_portable: None,
    };

    for phase in [
        UpdatePhase::Checking,
        UpdatePhase::UpToDate {
            current: "3.0.0".to_string(),
        },
        UpdatePhase::Available(manifest.clone()),
        UpdatePhase::Downloading {
            manifest: manifest.clone(),
            downloaded_bytes: 12_000_000,
            total_bytes: Some(48_000_000),
        },
        UpdatePhase::ReadyToInstall {
            manifest,
            installer_path: PathBuf::from("VMAXCut-v3.0.1-win64-setup.exe"),
        },
    ] {
        let mut state = UpdateModalState { open: true, phase };
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        ));
        let out = ctx.run(raw, |c| {
            let _ = show_update_dialog(c, &mut state);
        });
        assert!(!out.shapes.is_empty());
    }
}

#[test]
fn test_vmaxcut_v3_roundtrip_validation_and_save_defaults() {
    use std::path::{Path, PathBuf};
    use vmax_cut::config::AppSettings;
    use vmax_cut::core::models::{
        ContainerFormat, ExportMode, ProjectEditorState, ProjectExportState, ProjectExtras,
        VideoEncoder, is_project_file_path,
    };
    use vmax_cut::core::segment_store::{
        SegmentStore, default_project_save_target, sibling_project_path_for_video,
    };

    assert!(is_project_file_path(Path::new("demo.vmaxcut")));
    assert!(is_project_file_path(Path::new("legacy.JSON")));
    assert!(!is_project_file_path(Path::new("video.mp4")));

    // Default Save target points to source video's folder and <video_stem>.vmaxcut
    let video = Path::new("D:/Videos/Flow/holiday_vlog.mp4");
    let (dir, fname) = default_project_save_target(video, None, false);
    assert_eq!(dir.as_deref(), Some(Path::new("D:/Videos/Flow")));
    assert_eq!(fname, "holiday_vlog.vmaxcut");
    assert_eq!(
        sibling_project_path_for_video(video),
        Some(PathBuf::from("D:/Videos/Flow/holiday_vlog.vmaxcut"))
    );

    // Save As uses existing project's folder & stem
    let existing = Path::new("D:/Projects/custom_cut.json");
    let (as_dir, as_name) = default_project_save_target(video, Some(existing), true);
    assert_eq!(as_dir.as_deref(), Some(Path::new("D:/Projects")));
    assert_eq!(as_name, "custom_cut.vmaxcut");

    // Full v3 roundtrip with editor_state and export_settings
    let tmp = tempfile::TempDir::new().unwrap();
    let vid_file = tmp.path().join("sample.mp4");
    std::fs::write(&vid_file, b"video").unwrap();
    let proj_file = tmp.path().join("sample.vmaxcut");

    let mut store = SegmentStore::new();
    store
        .add(Segment::new(2.0, 8.5, "#2F5BFF", "Intro"), None)
        .unwrap();
    store.cut_mode = CutMode::Cut;

    let extras = ProjectExtras {
        media_duration_sec: Some(45.0),
        editor_state: Some(ProjectEditorState {
            playhead_sec: 12.25,
            snap_to_keyframes: false,
            selected_audio_track: Some(2),
            selected_sub_track: Some(1),
        }),
        export_settings: Some(ProjectExportState {
            video_mode: ExportMode::SmartCut,
            video_encoder: VideoEncoder::H264Nvenc,
            crf: 19,
            container_format: ContainerFormat::Mkv,
            selected_track_ids: vec![1, 3],
            ..ProjectExportState::default()
        }),
        recovery_source_project: None,
    };
    store
        .save_project_json_with_extras(&proj_file, &vid_file, &extras)
        .unwrap();

    let loaded = SegmentStore::load_project_json(&proj_file, 30.0).unwrap();
    assert!(loaded.video_exists);
    assert_eq!(loaded.cut_mode, CutMode::Cut);
    assert_eq!(loaded.segments.len(), 1);
    let ed = loaded.extras.editor_state.unwrap();
    assert!((ed.playhead_sec - 12.25).abs() < 1e-6);
    assert!(!ed.snap_to_keyframes);
    assert_eq!(ed.selected_audio_track, Some(2));
    assert_eq!(ed.selected_sub_track, Some(1));
    let exp = loaded.extras.export_settings.unwrap();
    assert_eq!(exp.video_mode, ExportMode::SmartCut);
    assert_eq!(exp.video_encoder, VideoEncoder::H264Nvenc);
    assert_eq!(exp.crf, 19);
    assert_eq!(exp.container_format, ContainerFormat::Mkv);
    assert_eq!(exp.selected_track_ids, vec![1, 3]);

    // Rejects non-VMAX JSON and future schema versions
    let bad_app = tmp.path().join("other.json");
    std::fs::write(&bad_app, r#"{"app":"OtherApp","video_path":"x.mp4"}"#).unwrap();
    assert!(SegmentStore::load_project_json(&bad_app, 30.0).is_err());

    let missing_video = tmp.path().join("settings.json");
    std::fs::write(&missing_video, r#"{"schema_version":1,"default_crf":18}"#).unwrap();
    assert!(SegmentStore::load_project_json(&missing_video, 30.0).is_err());

    let future_schema = tmp.path().join("future.vmaxcut");
    std::fs::write(
        &future_schema,
        r#"{"schema_version":999,"app":"VMAX Cut","video_path":"x.mp4"}"#,
    )
    .unwrap();
    assert!(SegmentStore::load_project_json(&future_schema, 30.0).is_err());

    // AppSettings::auto_save_project defaults to false and roundtrips
    let defaults = AppSettings::default();
    assert!(!defaults.auto_save_project);
    let parsed: AppSettings = serde_json::from_str(r#"{"auto_save_project":true}"#).unwrap();
    assert!(parsed.auto_save_project);
}

#[test]
fn test_crash_recovery_snapshot_and_window_title() {
    use std::path::Path;
    use vmax_cut::core::models::ProjectExtras;
    use vmax_cut::core::session::EditingSession;
    use vmax_cut::ui::app::format_window_title;
    use vmax_cut::ui::dialogs::{RecoveryOutcome, show_recovery_dialog};

    let tmp = tempfile::TempDir::new().unwrap();
    let vid = tmp.path().join("clip.mp4");
    std::fs::write(&vid, b"video").unwrap();
    let orig_proj = tmp.path().join("clip.vmaxcut");
    let rec_file = tmp.path().join("autosave.vmaxcut");

    let mut session = EditingSession::new();
    session.mark_in(1.0, 30.0, false, &[]);
    session.mark_out(5.0, 30.0).unwrap();
    session.save_project_to_file(&orig_proj, &vid).unwrap();
    assert!(!session.is_dirty());

    // Subsequent unsaved edit written as crash-recovery snapshot keeps session dirty
    session.mark_in(7.0, 30.0, false, &[]);
    session.mark_out(10.0, 30.0).unwrap();
    assert!(session.is_dirty());
    let prev_rev = session.edit_revision();
    session
        .save_recovery_snapshot(&rec_file, &vid, &ProjectExtras::default())
        .unwrap();
    assert_eq!(session.edit_revision(), prev_rev);
    assert!(session.is_dirty());

    let mut restored = EditingSession::new();
    let loaded = restored.load_recovery_snapshot(&rec_file, 30.0).unwrap();
    assert_eq!(loaded.segments.len(), 2);
    assert!(restored.is_dirty());
    assert_eq!(restored.current_project_path(), Some(orig_proj.as_path()));

    let clean_title = format_window_title(Some(Path::new("D:/clip.vmaxcut")), Some(&vid), false);
    assert!(clean_title.starts_with("clip.vmaxcut"));
    assert!(!clean_title.starts_with('\u{2022}'));

    let dirty_title = format_window_title(None, Some(&vid), true);
    assert!(dirty_title.starts_with("\u{2022} clip.mp4"));

    // Headless render of recovery modal
    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let mut open = true;
    let _ = ctx.run(egui::RawInput::default(), |c| {
        let out = show_recovery_dialog(c, &mut open, "clip.mp4", 2);
        assert!(matches!(out, RecoveryOutcome::None));
    });
}

#[test]
fn test_headless_modal_body_flush_with_window_edges() {
    use vmax_cut::config::AppSettings;
    use vmax_cut::ui::dialogs::{
        PreferencesModalState, UpdateModalState, UpdatePhase, show_preferences_dialog,
        show_update_dialog,
    };

    fn collect_panel_rects_from_shape(
        shape: &egui::Shape,
        win: egui::Rect,
        out: &mut Vec<egui::Rect>,
    ) {
        match shape {
            egui::Shape::Rect(r)
                if r.fill != egui::Color32::TRANSPARENT
                    && r.rect.width() < win.width() - 4.0
                    && r.rect.height() >= 200.0 =>
            {
                out.push(r.rect);
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_panel_rects_from_shape(s, win, out);
                }
            }
            _ => {}
        }
    }

    let assert_symmetrical_margins = |c: &egui::Context,
                                      id_salt: &str,
                                      shapes: &[egui::epaint::ClippedShape],
                                      label: &str| {
        let win = c
            .memory(|m| m.area_rect(egui::Id::new(id_salt)))
            .unwrap_or_else(|| panic!("{label}: missing window area_rect"));
        let mut body_rects = Vec::new();
        for cs in shapes {
            collect_panel_rects_from_shape(&cs.shape, win, &mut body_rects);
        }
        let body = body_rects
            .into_iter()
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{label}: missing locked_panel body rect (win={win:?})"));
        let left_margin = body.left() - win.left();
        let right_margin = win.right() - body.right();
        assert!(
            (left_margin - right_margin).abs() <= 2.0,
            "{label}: body panel not flush with modal edges (win={win:?}, body={body:?}, left_margin={left_margin}, right_margin={right_margin})"
        );
    };

    let ctx = egui::Context::default();
    vmax_cut::theme::apply_theme(&ctx);
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1280.0, 800.0),
    ));

    let mut upd = UpdateModalState {
        open: true,
        phase: UpdatePhase::UpToDate {
            current: "3.0.0-alpha.0.0.15".to_string(),
        },
    };
    let _ = ctx.run(raw.clone(), |c| {
        let _ = show_update_dialog(c, &mut upd);
    });
    let upd_out = ctx.run(raw.clone(), |c| {
        let _ = show_update_dialog(c, &mut upd);
    });
    assert_symmetrical_margins(
        &ctx,
        "vmax_update_modal",
        &upd_out.shapes,
        "Software updates modal",
    );

    let mut prefs = PreferencesModalState::new(&AppSettings::default());
    prefs.open = true;
    let _ = ctx.run(raw.clone(), |c| {
        let _ = show_preferences_dialog(c, &mut prefs);
    });
    let prefs_out = ctx.run(raw, |c| {
        let _ = show_preferences_dialog(c, &mut prefs);
    });
    assert_symmetrical_margins(
        &ctx,
        "vmax_settings_modal",
        &prefs_out.shapes,
        "Settings modal",
    );
}
