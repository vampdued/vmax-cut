//! End-to-end integration test matrix for native `export_runner.rs`:
//! Lossless Copy, Re-encode (CPU + `#[ignore]` NVENC/QSV), Archival FFV1/FLAC,
//! Cut Mode inversion, Autocrop, track language priority, apostrophe paths, and cancellation.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use vmax_cut::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, CutMode, ExportJobConfig, ExportMode,
    MediaInfo, Segment, VideoEncoder,
};
use vmax_cut::core::segment_store::SegmentStore;
use vmax_cut::engine::export_runner::run_export_job_headless;
use vmax_cut::engine::probe::{extract_single_frame_rgba_cancellable, probe_media_cancellable};

use common::{
    FixtureSpec, OracleExpectation, TempTestDir, expected_luma_for_second,
    generate_synthetic_fixture, verify_media_output,
};

fn build_cfg(
    media: Arc<MediaInfo>,
    segments: Vec<(f64, f64)>,
    mode: ExportMode,
    out_dir: PathBuf,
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
        video_mode: mode,
        video_encoder: VideoEncoder::Libx264,
        crf: 20,
        merge: true,
        autocrop: false,
        output_template: "{filename}_out".to_string(),
        output_file: None,
        output_dir: Some(out_dir),
        selected_track_ids: audio_ids,
        lang_priority: vec!["eng".to_string(), "jpn".to_string()],
        snap_to_keyframes: true,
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
fn test_copy_multi_clip_merge_and_language_priority() {
    let dir = TempTestDir::new("copy_merge");
    let src = dir.join("input_h264.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let cfg = build_cfg(
        media,
        vec![(1.0, 3.0), (4.0, 6.0)],
        ExportMode::Copy,
        dir.join("out"),
    );

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("Copy merge export");
    assert_eq!(outputs.len(), 1);

    let report = verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 4.0,
            duration_tolerance_sec: 0.6,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: None,
            expected_last_y: None,
        },
    );
    let audio: Vec<_> = report
        .info
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .collect();
    assert_eq!(
        audio[0].language, "eng",
        "Language priority must put 'eng' first"
    );
    assert_eq!(audio[1].language, "jpn");
}

#[test]
fn test_copy_split_individual_files_with_apostrophe_filename() {
    let dir = TempTestDir::new("copy_split_quote");
    let src = dir.join("director's cut.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let mut cfg = build_cfg(
        media,
        vec![(0.0, 2.0), (3.0, 5.0)],
        ExportMode::Copy,
        dir.join("out"),
    );
    cfg.merge = false;
    cfg.output_template = "{filename}_{num:02d}".to_string();

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("Copy split export");
    assert_eq!(outputs.len(), 2);
    for out in &outputs {
        verify_media_output(
            out,
            &OracleExpectation {
                expected_duration_sec: 2.0,
                duration_tolerance_sec: 0.6,
                expected_audio_tracks: 2,
                expected_video_codec: Some("h264"),
                expected_dims: Some((320, 240)),
                expected_first_y: None,
                expected_last_y: None,
            },
        );
    }
}

#[test]
fn test_reencode_libx264_aac_frame_exact_merged() {
    let dir = TempTestDir::new("reencode_merged");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    // Keep sec 1.25..2.75 (1.5s) + sec 4.25..5.75 (1.5s) => 3.0s total
    let cfg = build_cfg(
        media,
        vec![(1.25, 2.75), (4.25, 5.75)],
        ExportMode::ReEncode,
        dir.join("out"),
    );

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("ReEncode export");
    assert_eq!(outputs.len(), 1);

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.0,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(5)),
        },
    );
}

#[test]
fn test_reencode_with_autocrop_removes_letterbox_bars() {
    let dir = TempTestDir::new("reencode_autocrop");
    let src = dir.join("letterbox.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::letterboxed_h264_mp4()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let mut cfg = build_cfg(
        media,
        vec![(0.5, 3.0)],
        ExportMode::ReEncode,
        dir.join("out"),
    );
    cfg.autocrop = true;

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("Autocrop export");
    let report = verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 2.5,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 1,
            expected_video_codec: Some("h264"),
            expected_dims: None,
            expected_first_y: None,
            expected_last_y: None,
        },
    );
    assert_eq!(report.info.width, 640);
    assert!(
        report.info.height <= 240 && report.info.height >= 208,
        "Autocrop should reduce 360px letterboxed height to ~224px, got {}",
        report.info.height
    );
}

#[test]
fn test_reencode_cut_mode_inversion() {
    let dir = TempTestDir::new("cut_mode");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());

    let mut store = SegmentStore::new();
    store.cut_mode = CutMode::Cut;
    store
        .add(Segment::new(2.0, 4.0, "#FF453A", "Remove Middle"), None)
        .unwrap();
    let ranges = store.export_ranges(media.duration);
    assert_eq!(ranges.len(), 2);

    let cfg = build_cfg(media, ranges, ExportMode::ReEncode, dir.join("out"));
    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("Cut mode export");

    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 4.0,
            duration_tolerance_sec: 0.3,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(0)),
            expected_last_y: Some(expected_luma_for_second(5)),
        },
    );
}

#[test]
fn test_ffv1_lossless_mkv_with_flac_audio() {
    let dir = TempTestDir::new("ffv1_flac");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let cfg = build_cfg(media, vec![(1.2, 3.8)], ExportMode::Ffv1, dir.join("out"));

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("FFV1 export");
    assert_eq!(outputs[0].extension().and_then(|e| e.to_str()), Some("mkv"));

    let report = verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 2.6,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("ffv1"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(3)),
        },
    );
    assert!(
        report
            .info
            .tracks
            .iter()
            .any(|t| t.codec_type == "audio" && t.codec_name == "flac"),
        "Expected FLAC audio stream in FFV1 MKV"
    );
}

#[test]
fn test_copy_at_keyframe_with_bframes_mkv_does_not_jump_back_a_gop() {
    let dir = TempTestDir::new("copy_mkv_bframe_kf");
    let src = dir.join("bframe_source.mkv");
    let spec = FixtureSpec {
        width: 320,
        height: 240,
        fps: 24,
        duration_secs: 8,
        gop_size: 48,
        video_encoder: "libx264",
        extra_video_opts: vec![
            ("preset", "ultrafast"),
            ("crf", "20"),
            ("keyint_min", "48"),
            ("sc_threshold", "0"),
            ("bf", "2"),
        ],
        letterbox_bar_px: 0,
        audio_langs: vec!["eng"],
    };
    generate_synthetic_fixture(&src, &spec).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    assert!(
        media.video_has_b_frames,
        "Expected ffprobe to detect B-frames on H.264 bf=2 MKV"
    );

    let (_, _, expected_4s) =
        extract_single_frame_rgba_cancellable(&src, 4.0, 320, &cancel).unwrap();
    let (_, _, wrong_2s) = extract_single_frame_rgba_cancellable(&src, 2.0, 320, &cancel).unwrap();

    // Test both exact 4.0s and 3.99s (within KEYFRAME_HIT_TOLERANCE_SEC before the 4.0s keyframe)
    for (label, start_t) in [("exact", 4.0), ("within_tol", 3.99)] {
        let out_dir = dir.join(&format!("out_{label}"));
        let cfg = build_cfg(
            Arc::clone(&media),
            vec![(start_t, 6.0)],
            ExportMode::Copy,
            out_dir,
        );
        let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("Copy MKV export");
        assert_eq!(outputs.len(), 1);

        verify_media_output(
            &outputs[0],
            &OracleExpectation {
                expected_duration_sec: 2.0,
                duration_tolerance_sec: 0.45,
                expected_audio_tracks: 1,
                expected_video_codec: Some("h264"),
                expected_dims: Some((320, 240)),
                expected_first_y: None,
                expected_last_y: None,
            },
        );

        let (_, _, actual_first) =
            extract_single_frame_rgba_cancellable(&outputs[0], 0.0, 320, &cancel).unwrap();
        let diff_4s: u64 = actual_first
            .iter()
            .zip(expected_4s.iter())
            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
            .sum();
        let diff_2s: u64 = actual_first
            .iter()
            .zip(wrong_2s.iter())
            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
            .sum();
        assert!(
            diff_4s < diff_2s / 4,
            "{label}: Exported MKV first frame did not start at 4.0s keyframe (diff_4s={diff_4s}, diff_2s={diff_2s})"
        );
    }
}

#[test]
fn test_export_cancellation_cleans_up_partial_output() {
    let dir = TempTestDir::new("export_cancel");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let probe_cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &probe_cancel).unwrap());
    let out_dir = dir.join("out");
    let cfg = build_cfg(
        media,
        vec![(0.0, 5.0)],
        ExportMode::ReEncode,
        out_dir.clone(),
    );

    let cancel = AtomicBool::new(true);
    let res = run_export_job_headless(&cfg, &cancel, &|_, _| {});
    assert!(res.is_err(), "Pre-cancelled export must return Err");
    let expected_file = out_dir.join("src_out.mp4");
    assert!(
        !expected_file.exists(),
        "Cancelled export must not leave partial output"
    );
}

#[test]
#[ignore = "Requires NVIDIA GPU with NVENC support (run via `cargo test -- --ignored`)"]
fn test_gpu_nvenc_reencode() {
    let dir = TempTestDir::new("gpu_nvenc");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let mut cfg = build_cfg(
        media,
        vec![(1.0, 4.0)],
        ExportMode::ReEncode,
        dir.join("out"),
    );
    cfg.video_encoder = VideoEncoder::H264Nvenc;

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("NVENC export");
    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.0,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(3)),
        },
    );
}

#[test]
#[ignore = "Requires Intel QuickSync GPU (run via `cargo test -- --ignored`)"]
fn test_gpu_qsv_reencode() {
    let dir = TempTestDir::new("gpu_qsv");
    let src = dir.join("src.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let mut cfg = build_cfg(
        media,
        vec![(1.0, 4.0)],
        ExportMode::ReEncode,
        dir.join("out"),
    );
    cfg.video_encoder = VideoEncoder::H264Qsv;

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("QSV export");
    verify_media_output(
        &outputs[0],
        &OracleExpectation {
            expected_duration_sec: 3.0,
            duration_tolerance_sec: 0.25,
            expected_audio_tracks: 2,
            expected_video_codec: Some("h264"),
            expected_dims: Some((320, 240)),
            expected_first_y: Some(expected_luma_for_second(1)),
            expected_last_y: Some(expected_luma_for_second(3)),
        },
    );
}

#[test]
#[ignore = "Optional local real-media smoke test; set VMAX_TEST_MEDIA_DIR to a folder of real videos"]
fn test_real_world_media_dir_smoke() {
    let Ok(media_dir) = std::env::var("VMAX_TEST_MEDIA_DIR") else {
        return;
    };
    let out_dir = TempTestDir::new("real_media_out");
    let cancel = AtomicBool::new(false);
    for entry in std::fs::read_dir(media_dir)
        .expect("read VMAX_TEST_MEDIA_DIR")
        .flatten()
    {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let media = Arc::new(probe_media_cancellable(&p, &cancel).expect("probe real video"));
        if media.duration < 5.0 || !media.smart_cut_supported() {
            continue;
        }
        let cfg = build_cfg(
            media,
            vec![(1.3, 4.2)],
            ExportMode::SmartCut,
            out_dir.path.clone(),
        );
        let outputs =
            run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("SmartCut real video");
        assert_eq!(outputs.len(), 1);
    }
}
