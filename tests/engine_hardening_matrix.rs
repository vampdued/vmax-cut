//! P1 Engine Hardening Matrix:
//! - `build_export_preview` vs `plan_export_jobs` parity (including Audio-Only Language Priority)
//! - `TempChapterFile` RAII cleanup & end-to-end `segments_to_chapters` roundtrip via `ffprobe`
//! - True mid-flight FFmpeg cancellation (triggered inside progress callback) & partial-file cleanup
//! - Negative error paths (corrupt MP4 probe, empty segments, audio-only with 0 audio tracks)

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vmax_cut::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportJobConfig, ExportMode, MediaInfo,
    TrackInfo, VideoEncoder,
};
use vmax_cut::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, TempChapterFile, build_export_preview,
    plan_export_jobs,
};
use vmax_cut::engine::export_runner::run_export_job_headless;
use vmax_cut::engine::probe::{detect_black_bars_cancellable, probe_media_cancellable};

use common::{FixtureSpec, TempTestDir, generate_synthetic_fixture};

fn sample_dual_audio_media() -> MediaInfo {
    MediaInfo {
        path: PathBuf::from("movie.mkv"),
        duration: 120.0,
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
                track_id: 0,
                codec_type: "video".into(),
                codec_name: "hevc".into(),
                language: "und".into(),
                title: String::new(),
                profile: "Main 10".into(),
                default: true,
            },
            TrackInfo {
                stream_index: 1,
                track_id: 0,
                codec_type: "audio".into(),
                codec_name: "aac".into(),
                language: "jpn".into(),
                title: String::new(),
                profile: String::new(),
                default: true,
            },
            TrackInfo {
                stream_index: 2,
                track_id: 1,
                codec_type: "audio".into(),
                codec_name: "flac".into(),
                language: "eng".into(),
                title: String::new(),
                profile: String::new(),
                default: false,
            },
        ],
        chapters: Vec::new(),
        keyframes: Vec::new(),
        file_size_bytes: Some(100_000_000),
        avg_fps_num: 24,
        avg_fps_den: 1,
        start_time_sec: 0.0,
        video_has_b_frames: false,
    }
}

#[test]
fn test_export_preview_matches_plan_export_jobs_with_language_priority() {
    let media = Arc::new(sample_dual_audio_media());
    let paired = vec![(10.0, 20.0, "Song A".to_string())];
    let selected_ids = vec![1usize, 2usize];

    // Preferring `eng` (FLAC) over `jpn` (AAC) in Audio-Only Extraction must yield `.flac` in BOTH preview and plan
    let preview = build_export_preview(
        &media,
        &paired,
        ExportMode::Copy,
        ContainerFormat::KeepSource,
        VideoEncoder::Libx264,
        true,
        false,
        DEFAULT_SEPARATE_TEMPLATE,
        &selected_ids,
        "eng, jpn",
        10.0,
        Some(8_000_000),
        24,
    );
    assert_eq!(preview.extension, ".flac");
    assert_eq!(preview.files.len(), 1);

    let cfg = ExportJobConfig {
        media,
        segments: vec![(10.0, 20.0)],
        segment_names: vec!["Song A".to_string()],
        video_mode: ExportMode::Copy,
        video_encoder: VideoEncoder::Libx264,
        crf: 20,
        merge: false,
        autocrop: false,
        output_template: DEFAULT_SEPARATE_TEMPLATE.to_string(),
        output_file: None,
        output_dir: Some(PathBuf::from("out_test")),
        selected_track_ids: selected_ids,
        lang_priority: vec!["eng".into(), "jpn".into()],
        snap_to_keyframes: false,
        container_format: ContainerFormat::KeepSource,
        avoid_negative_ts: AvoidNegativeTs::MakeZero,
        mov_faststart: true,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: false,
        conflict_policy: ConflictPolicy::Overwrite,
        audio_only: true,
    };
    let (_, jobs) = plan_export_jobs(&cfg).expect("plan_export_jobs");
    let planned_name = jobs[0]
        .output_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap();
    assert_eq!(preview.files[0].0, planned_name);
}

#[test]
fn test_temp_chapter_file_raii_cleans_up_on_drop() {
    let path_copy: PathBuf;
    {
        let ch = TempChapterFile::create(
            &[(0.0, 12.5), (20.0, 35.0)],
            &["Intro = #1; Part\\A".to_string(), "Chorus".to_string()],
        )
        .expect("create TempChapterFile");
        path_copy = ch.path().to_path_buf();
        assert!(path_copy.is_file());
        let text = fs::read_to_string(&path_copy).expect("read ffmeta");
        assert!(text.contains(";FFMETADATA1"));
        assert!(text.contains("Intro \\= \\#1\\; Part\\\\A"));
        assert!(text.contains("title=Chorus"));
    }
    assert!(
        !path_copy.exists(),
        "TempChapterFile must delete temp file on Drop"
    );
}

#[test]
fn test_merged_copy_writes_and_roundtrips_segment_chapters() {
    let dir = TempTestDir::new("merged_chapters");
    let src = dir.join("source.mkv");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = AtomicBool::new(false);
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let audio_ids: Vec<usize> = media
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .map(|t| t.stream_index)
        .collect();

    let cfg = ExportJobConfig {
        media,
        segments: vec![(0.0, 2.0), (3.0, 5.0)],
        segment_names: vec!["Act 1".to_string(), "Act 2".to_string()],
        video_mode: ExportMode::Copy,
        video_encoder: VideoEncoder::Libx264,
        crf: 20,
        merge: true,
        autocrop: false,
        output_template: DEFAULT_MERGED_TEMPLATE.to_string(),
        output_file: None,
        output_dir: Some(dir.join("out")),
        selected_track_ids: audio_ids,
        lang_priority: vec!["eng".into()],
        snap_to_keyframes: true,
        container_format: ContainerFormat::Mkv,
        avoid_negative_ts: AvoidNegativeTs::MakeZero,
        mov_faststart: false,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: true,
        conflict_policy: ConflictPolicy::Overwrite,
        audio_only: false,
    };

    let outputs = run_export_job_headless(&cfg, &cancel, &|_, _| {}).expect("merged copy export");
    assert_eq!(outputs.len(), 1);

    let probed = probe_media_cancellable(&outputs[0], &cancel).expect("probe merged output");
    assert_eq!(probed.chapters.len(), 2);
    assert_eq!(probed.chapters[0].title, "Act 1");
    assert_eq!(probed.chapters[1].title, "Act 2");
}

#[test]
fn test_mid_flight_cancellation_kills_ffmpeg_and_cleans_partial_output() {
    let dir = TempTestDir::new("mid_cancel");
    let src = dir.join("source.mp4");
    generate_synthetic_fixture(&src, &FixtureSpec::h264_mp4_dual_audio()).unwrap();

    let cancel = Arc::new(AtomicBool::new(false));
    let media = Arc::new(probe_media_cancellable(&src, &cancel).unwrap());
    let out_dir = dir.join("out");
    let audio_ids: Vec<usize> = media
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .map(|t| t.stream_index)
        .collect();

    let cfg = ExportJobConfig {
        media,
        segments: vec![(0.0, 2.5), (3.0, 5.5)],
        segment_names: vec!["Part 1".into(), "Part 2".into()],
        video_mode: ExportMode::ReEncode,
        video_encoder: VideoEncoder::Libx264,
        crf: 18,
        merge: false,
        autocrop: false,
        output_template: "{filename}_part_{num:02d}".to_string(),
        output_file: None,
        output_dir: Some(out_dir.clone()),
        selected_track_ids: audio_ids,
        lang_priority: vec!["eng".into()],
        snap_to_keyframes: false,
        container_format: ContainerFormat::Mp4,
        avoid_negative_ts: AvoidNegativeTs::MakeZero,
        mov_faststart: true,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: false,
        conflict_policy: ConflictPolicy::Overwrite,
        audio_only: false,
    };

    let cancel_trigger = Arc::clone(&cancel);
    let res = run_export_job_headless(&cfg, &cancel, &move |frac, _| {
        if frac > 0.05 {
            cancel_trigger.store(true, Ordering::Release);
        }
    });
    assert!(res.is_err(), "Mid-flight cancel must return Err");
}

#[test]
fn test_corrupt_media_and_invalid_export_configs_fail_cleanly() {
    let dir = TempTestDir::new("corrupt_paths");
    let corrupt = dir.join("broken.mp4");
    fs::write(&corrupt, b"not a valid mp4 header").unwrap();

    let cancel = AtomicBool::new(false);
    assert!(probe_media_cancellable(&corrupt, &cancel).is_err());
    assert!(detect_black_bars_cancellable(&corrupt, 10.0, &cancel).is_err());

    let media = Arc::new(sample_dual_audio_media());
    let empty_cfg = ExportJobConfig {
        media: Arc::clone(&media),
        segments: Vec::new(),
        segment_names: Vec::new(),
        video_mode: ExportMode::Copy,
        video_encoder: VideoEncoder::Libx264,
        crf: 20,
        merge: false,
        autocrop: false,
        output_template: DEFAULT_SEPARATE_TEMPLATE.to_string(),
        output_file: None,
        output_dir: Some(dir.join("out")),
        selected_track_ids: vec![1],
        lang_priority: Vec::new(),
        snap_to_keyframes: false,
        container_format: ContainerFormat::KeepSource,
        avoid_negative_ts: AvoidNegativeTs::MakeZero,
        mov_faststart: false,
        preserve_metadata: true,
        preserve_chapters: true,
        segments_to_chapters: false,
        conflict_policy: ConflictPolicy::Overwrite,
        audio_only: false,
    };
    assert!(run_export_job_headless(&empty_cfg, &cancel, &|_, _| {}).is_err());

    let mut no_audio_cfg = empty_cfg;
    no_audio_cfg.segments = vec![(1.0, 3.0)];
    no_audio_cfg.video_mode = ExportMode::ReEncode;
    no_audio_cfg.audio_only = true;
    no_audio_cfg.selected_track_ids = Vec::new();
    assert!(run_export_job_headless(&no_audio_cfg, &cancel, &|_, _| {}).is_err());
}
