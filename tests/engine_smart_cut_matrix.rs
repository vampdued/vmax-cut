//! Dedicated frame-precision integration test matrix for native Smart Cut (`smart_cut.rs`):
//! Exercises H.264 closed-GOP non-keyframe cuts, multi-clip single-pass merges, split mode +
//! track filtering, and open-GOP HEVC (`libx265` CRA + RASL/RADL leading pictures).

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use vmax_cut::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportJobConfig, ExportMode, MediaInfo,
    VideoEncoder,
};
use vmax_cut::engine::cli_tools::resolve_smartcut;
use vmax_cut::engine::export_runner::run_export_job_headless;
use vmax_cut::engine::probe::probe_media_cancellable;

use common::{
    FixtureSpec, OracleExpectation, TempTestDir, expected_luma_for_second,
    generate_synthetic_fixture, verify_media_output,
};

fn smart_cut_cfg(
    media: Arc<MediaInfo>,
    segments: Vec<(f64, f64)>,
    out_dir: PathBuf,
    merge: bool,
) -> ExportJobConfig {
    let audio_ids: Vec<usize> = media
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .map(|t| t.stream_index)
        .collect();
    ExportJobConfig {
        media,
        segments,
        segment_names: Vec::new(),
        video_mode: ExportMode::SmartCut,
        video_encoder: VideoEncoder::Libx264,
        crf: 20,
        merge,
        autocrop: false,
        output_template: "{filename}_sc_{num:02d}".to_string(),
        output_file: None,
        output_dir: Some(out_dir),
        selected_track_ids: audio_ids,
        lang_priority: vec!["eng".to_string(), "jpn".to_string()],
        snap_to_keyframes: false,
        container_format: ContainerFormat::KeepSource,
        avoid_negative_ts: AvoidNegativeTs::MakeZero,
        mov_faststart: true,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: false,
        conflict_policy: ConflictPolicy::Overwrite,
        audio_only: false,
    }
}

#[test]
fn test_smart_cut_h264_non_keyframe_edges_and_interior_remux() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_h264_edges");
    let src = dir.join("h264_source.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    // GOPs are 1.0s each; cutting [1.35..4.65] forces recode on GOP 1 & GOP 4 and remux on GOP 2 & GOP 3
    let cfg = smart_cut_cfg(media, vec![(1.35, 4.65)], dir.join("out"), true);

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut H.264");
    assert_eq!(outputs.len(), 1);

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.30,
            duration_tolerance_sec: 0.20,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(4)),
        },
    );
}

#[test]
fn test_smart_cut_h264_multi_clip_single_pass_merge() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_h264_merge");
    let src = dir.join("h264_source.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    // Two non-adjacent segments stitched in a single mux pass: 1.7s + 1.6s = 3.3s
    let cfg = smart_cut_cfg(
        media,
        vec![(0.50, 2.20), (3.70, 5.30)],
        dir.join("out"),
        true,
    );

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut H.264 merge");
    assert_eq!(outputs.len(), 1);

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.30,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(0)),
            expected_last_y: Some(expected_luma_for_second(5)),
        },
    );
}

#[test]
fn test_smart_cut_h264_split_mode_and_single_track_selection() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_h264_split");
    let src = dir.join("h264_source.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let eng_stream_idx = media
        .tracks
        .iter()
        .find(|t| t.codec_type == "audio" && t.language == "eng")
        .map(|t| t.stream_index)
        .expect("eng audio track");

    let mut cfg = smart_cut_cfg(
        media,
        vec![(0.40, 2.40), (3.40, 5.40)],
        dir.join("out"),
        false,
    );
    cfg.selected_track_ids = vec![eng_stream_idx];

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut split");
    assert_eq!(outputs.len(), 2);

    for (out, (start_sec_idx, end_sec_idx)) in outputs.iter().zip([(0, 2), (3, 5)]) {
        let report = verify_media_output(
            out,
            &OracleExpectation {
                expected_duration_sec: 2.0,
                duration_tolerance_sec: 0.20,
                expected_audio_tracks: 1,
                expected_video_codec: Some("h264"),
                expected_dims: Some((320, 240)),
                expected_first_y: Some(expected_luma_for_second(start_sec_idx)),
                expected_last_y: Some(expected_luma_for_second(end_sec_idx)),
            },
        );
        let audio: Vec<_> = report
            .info
            .tracks
            .iter()
            .filter(|t| t.codec_type == "audio")
            .collect();
        assert_eq!(audio[0].language, "eng");
    }
}

#[test]
fn test_smart_cut_hevc_open_gop_cra_rasl_non_keyframe_cut() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_hevc_open_gop");
    let src = dir.join("hevc_open_gop.mkv");
    generate_synthetic_fixture(&src, &FixtureSpec::hevc_open_gop_mkv()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let cfg = smart_cut_cfg(media, vec![(1.40, 4.60)], dir.join("out"), true);

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut HEVC");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].extension().and_then(|e| e.to_str()), Some("mkv"));

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.20,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 1,
            expected_video_codec: Some("hevc"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(4)),
        },
    );
}

#[test]
fn test_smart_cut_hevc_open_gop_multi_clip_discontinuity() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_hevc_cra_disc");
    let src = dir.join("hevc_open_gop.mkv");
    generate_synthetic_fixture(&src, &FixtureSpec::hevc_open_gop_mkv()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    // Skip middle GOPs so second clip hits a CRA discontinuity (exercises hybrid CRA/RASL recode)
    let cfg = smart_cut_cfg(
        media,
        vec![(0.40, 1.80), (3.20, 5.10)],
        dir.join("out"),
        true,
    );

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut HEVC multi");
    assert_eq!(outputs.len(), 1);

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.30,
            duration_tolerance_sec: 0.30,
            expected_audio_tracks: 1,
            expected_video_codec: Some("hevc"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(0)),
            expected_last_y: Some(expected_luma_for_second(5)),
        },
    );
}

#[test]
fn test_smart_cut_same_gop_multi_cut_no_still_frames() {
    if resolve_smartcut().is_none() {
        eprintln!(
            "Skipping Smart Cut integration test: smart-media-cutter / smartcut binary not in PATH or bin/"
        );
        return;
    }
    let dir = TempTestDir::new("sc_same_gop_multi");
    let src = dir.join("h264_source.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    // Two non-adjacent clips inside the SAME 1.0s GOP (GOP 1: [1.0..2.0]) plus a third clip in GOP 4.
    // Previously caused fetch_frames early-return packet drop -> 0 video frames / still frame on clip 2.
    let cfg = smart_cut_cfg(
        media,
        vec![(1.10, 1.45), (1.60, 1.95), (4.20, 4.90)],
        dir.join("out"),
        true,
    );

    let outputs =
        run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut same-GOP multi");
    assert_eq!(outputs.len(), 1);

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 1.40,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(4)),
        },
    );
}
