//! Headless integration tests for `config.rs`, `core/models.rs`, `ui/dialogs.rs` track defaults,
//! and `ui/shortcuts.rs` focus safety, plus an opt-in `#[ignore]` `libmpv2` smoke test.

mod common;

use std::path::PathBuf;

use vmax_cut::config::{AppSettings, TimelineScrollMode};
use vmax_cut::core::models::{MediaInfo, TrackInfo};
use vmax_cut::ui::dialogs::ExportModalState;
use vmax_cut::ui::shortcuts::poll_shortcuts;

#[test]
fn test_app_settings_json_roundtrip_and_scroll_mode_cycle() {
    let mut mode = TimelineScrollMode::Page;
    assert_eq!(mode.label(), "Paged");
    mode = mode.next();
    assert_eq!(mode, TimelineScrollMode::Smooth);
    assert_eq!(mode.label(), "Smooth");
    mode = mode.next();
    assert_eq!(mode, TimelineScrollMode::Off);
    assert_eq!(mode.label(), "Off");
    assert_eq!(mode.next(), TimelineScrollMode::Page);

    let settings = AppSettings {
        hover_scrub: true,
        snap_keyframes: true,
        timeline_scroll_mode: TimelineScrollMode::Smooth,
        default_crf: 21,
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&settings).expect("serialize AppSettings");
    let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize AppSettings");
    assert!(decoded.hover_scrub);
    assert!(decoded.snap_keyframes);
    assert_eq!(decoded.timeline_scroll_mode, TimelineScrollMode::Smooth);
    assert_eq!(decoded.default_crf, 21);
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
