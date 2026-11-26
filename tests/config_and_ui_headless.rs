//! Headless integration tests for `config.rs`, `core/models.rs`, `ui/dialogs.rs` track defaults,
//! and `ui/shortcuts.rs` focus safety, plus an opt-in `#[ignore]` `libmpv2` smoke test.

mod common;

use std::path::PathBuf;

use vmax_cut::config::AppSettings;
use vmax_cut::core::models::{MediaInfo, TrackInfo};
use std::collections::HashSet;
use vmax_cut::core::models::{CutMode, Segment};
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

    assert_eq!(send_key(egui::Key::Space, none), Some(ShortcutAction::TogglePlay));
    assert_eq!(send_key(egui::Key::S, none), Some(ShortcutAction::SplitAtPlayhead));
    assert_eq!(send_key(egui::Key::M, none), Some(ShortcutAction::MergeSelected));
    assert_eq!(send_key(egui::Key::I, none), Some(ShortcutAction::MarkIn));
    assert_eq!(send_key(egui::Key::O, none), Some(ShortcutAction::MarkOut));
    assert_eq!(send_key(egui::Key::I, shift), Some(ShortcutAction::PinInToPlayhead));
    assert_eq!(send_key(egui::Key::O, shift), Some(ShortcutAction::PinOutToPlayhead));
    assert_eq!(send_key(egui::Key::C, none), Some(ShortcutAction::ToggleCutMode));
    assert_eq!(send_key(egui::Key::X, none), Some(ShortcutAction::ToggleSelectedExport));
    assert_eq!(send_key(egui::Key::N, none), Some(ShortcutAction::ToggleSnap));
    assert_eq!(send_key(egui::Key::J, none), Some(ShortcutAction::ShuttleSlower));
    assert_eq!(send_key(egui::Key::K, none), Some(ShortcutAction::ShuttlePause));
    assert_eq!(send_key(egui::Key::L, none), Some(ShortcutAction::ShuttleFaster));
    assert_eq!(send_key(egui::Key::Delete, none), Some(ShortcutAction::DeleteSelected));
    assert_eq!(send_key(egui::Key::Z, ctrl), Some(ShortcutAction::Undo));
    assert_eq!(send_key(egui::Key::Z, ctrl_shift), Some(ShortcutAction::Redo));
    assert_eq!(send_key(egui::Key::Y, ctrl), Some(ShortcutAction::Redo));
    assert_eq!(send_key(egui::Key::S, ctrl), Some(ShortcutAction::SaveProject));
    assert_eq!(send_key(egui::Key::E, ctrl), Some(ShortcutAction::OpenExport));
    assert_eq!(send_key(egui::Key::B, ctrl), Some(ShortcutAction::ToggleSidebar));
    assert_eq!(send_key(egui::Key::A, ctrl), Some(ShortcutAction::SelectAll));
    assert_eq!(send_key(egui::Key::ArrowLeft, alt), Some(ShortcutAction::PrevKeyframe));
    assert_eq!(send_key(egui::Key::ArrowRight, alt), Some(ShortcutAction::NextKeyframe));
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
    let mut tl = TimelineState::new();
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
    vmax_cut::theme::install_fonts(&ctx);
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
                can_export: true,
                checked_export_count: 2,
                can_undo: true,
                can_redo: false,
                selected_count: 2,
                can_split: true,
                sidebar_open: true,
                media: None,
                source_bytes: Some(50_000_000),
                playback_video_width: 1920,
                playback_video_height: 1080,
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
                },
            );
        });
    });
}

#[test]
#[ignore = "Requires libmpv-2.dll runtime (run via `cargo test -- --ignored`)"]
fn test_libmpv_engine_init_and_load_smoke() {
    use common::{FixtureSpec, TempTestDir, generate_synthetic_fixture};
    use vmax_cut::player::mpv_engine::MpvEngine;

    let dir = TempTestDir::new("mpv_smoke");
    let src = dir.join("smoke.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let mut engine = MpvEngine::new().expect("MpvEngine::new");
    engine.load_file(&src).expect("MpvEngine::load_file");
    engine.seek_exact(2.0);
    engine.drain_events();
}
