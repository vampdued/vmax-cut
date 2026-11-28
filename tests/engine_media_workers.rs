//! Integration tests for Zero-Full-Scan Hybrid CLI media workers:
//! header-only `probe_media_cancellable`, on-demand local keyframe queries, and `detect_black_bars_cancellable`.

mod common;

use std::sync::atomic::AtomicBool;

use vmax_cut::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command};
use vmax_cut::engine::content_detect::{DetectionKind, detect_content_cancellable};
use vmax_cut::engine::probe::{
    detect_black_bars_cancellable, find_next_keyframe_cancellable,
    find_preceding_keyframe_cancellable, probe_media_cancellable, query_keyframes_near_cancellable,
};

use common::{FixtureSpec, TempTestDir, generate_synthetic_fixture};

#[test]
fn test_probe_zero_full_scan_header_streams_and_empty_keyframes() {
    let dir = TempTestDir::new("probe_h264_zfc");
    let path = dir.join("sample_h264.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::h264_mp4_dual_audio())
        .expect("generate h264 fixture");

    let cancel = AtomicBool::new(false);
    let info = probe_media_cancellable(&path, &cancel).expect("probe h264 fixture");

    assert_eq!(info.width, 320);
    assert_eq!(info.height, 240);
    assert!(info.video_codec.eq_ignore_ascii_case("h264"));
    assert!(
        (info.duration - 6.0).abs() < 0.35,
        "got duration {}",
        info.duration
    );
    assert!(
        (info.avg_fps - 24.0).abs() < 0.5,
        "got avg_fps {}",
        info.avg_fps
    );
    assert!(
        info.keyframes.len() >= 4,
        "Zero-Full-Scan MP4 container index should populate keyframes on open, got {}",
        info.keyframes.len()
    );
    let ffprobe_kfs =
        query_keyframes_near_cancellable(&path, 0.0, 6.0, &cancel).expect("ffprobe keyframes");
    assert_eq!(
        info.keyframes.len(),
        ffprobe_kfs.len(),
        "MP4 container index keyframe count must match ffprobe"
    );
    for (fast_t, probe_t) in info.keyframes.iter().zip(ffprobe_kfs.iter()) {
        assert!(
            (fast_t - probe_t).abs() <= 0.02,
            "MP4 keyframe mismatch: container={fast_t:.4}s vs ffprobe={probe_t:.4}s"
        );
    }

    let audio_tracks: Vec<_> = info
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .collect();
    assert_eq!(audio_tracks.len(), 2, "expected 2 audio tracks");
    assert_eq!(audio_tracks[0].language, "jpn");
    assert_eq!(audio_tracks[1].language, "eng");
}

#[test]
fn test_on_demand_local_keyframe_queries() {
    let dir = TempTestDir::new("probe_local_kf");
    let path = dir.join("sample_h264.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::h264_mp4_dual_audio())
        .expect("generate h264 fixture");

    let cancel = AtomicBool::new(false);
    let kfs =
        query_keyframes_near_cancellable(&path, 0.0, 6.0, &cancel).expect("local keyframe query");
    assert!(
        kfs.len() >= 4,
        "expected >= 4 keyframes in 6s fixture, got {}",
        kfs.len()
    );

    let prev = find_preceding_keyframe_cancellable(&path, 3.2, &cancel)
        .expect("find preceding keyframe")
        .expect("should find preceding keyframe");
    assert!(prev <= 3.201, "preceding keyframe {prev} must be <= 3.2");

    let next = find_next_keyframe_cancellable(&path, 2.0, &cancel)
        .expect("find next keyframe")
        .expect("should find next keyframe");
    assert!(next > 2.02, "next keyframe {next} must be > 2.0");
}

#[test]
fn test_probe_hevc_mkv_open_gop_header() {
    let dir = TempTestDir::new("probe_hevc");
    let path = dir.join("sample_hevc.mkv");
    generate_synthetic_fixture(&path, &FixtureSpec::hevc_open_gop_mkv())
        .expect("generate hevc fixture");

    let cancel = AtomicBool::new(false);
    let info = probe_media_cancellable(&path, &cancel).expect("probe hevc fixture");
    assert!(info.video_codec.eq_ignore_ascii_case("hevc"));
    assert_eq!(info.width, 320);
    assert_eq!(info.height, 240);
    assert!(
        !info.keyframes.is_empty(),
        "Zero-Full-Scan MKV Cues index should populate keyframes on open"
    );
    let ffprobe_kfs =
        query_keyframes_near_cancellable(&path, 0.0, 6.0, &cancel).expect("ffprobe mkv keyframes");
    assert_eq!(
        info.keyframes.len(),
        ffprobe_kfs.len(),
        "MKV Cues keyframe count must match ffprobe"
    );
    for (fast_t, probe_t) in info.keyframes.iter().zip(ffprobe_kfs.iter()) {
        assert!(
            (fast_t - probe_t).abs() <= 0.02,
            "MKV keyframe mismatch: cues={fast_t:.4}s vs ffprobe={probe_t:.4}s"
        );
    }
}

#[test]
fn test_cropdetect_finds_letterbox_bars() {
    let dir = TempTestDir::new("cropdetect");
    let path = dir.join("letterboxed.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::letterboxed_h264_mp4())
        .expect("generate letterboxed fixture");

    let cancel = AtomicBool::new(false);
    let rect = detect_black_bars_cancellable(&path, 4.0, &cancel)
        .expect("cropdetect")
        .expect("should detect letterbox crop rect");

    assert_eq!(rect.w, 640);
    assert!(
        (216..=248).contains(&rect.h),
        "expected ~232px inner height, got {}",
        rect.h
    );
    assert!(
        (52..=76).contains(&rect.y),
        "expected ~64px top bar, got {}",
        rect.y
    );
}

#[test]
fn test_content_detection_black_frames_and_silence() {
    let dir = TempTestDir::new("detect_black_silence");
    let path = dir.join("black_silence_gap.mp4");
    let cancel = AtomicBool::new(false);

    // 4s synthetic clip: [0..1.5s] content+tone, [1.5..2.5s] black+silence, [2.5..4.0s] content+tone
    let ffmpeg = resolve_ffmpeg();
    let args: Vec<String> = vec![
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=24:duration=1.5",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=1.5",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x240:r=24:d=1.0",
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=48000:cl=mono:d=1.0",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=24:duration=1.5",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=660:sample_rate=48000:duration=1.5",
        "-filter_complex",
        "[0:v][1:a][2:v][3:a][4:v][5:a]concat=n=3:v=1:a=1[v][a]",
        "-map",
        "[v]",
        "-map",
        "[a]",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        path.to_str().expect("utf8 path"),
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let out = run_cancellable_command(&ffmpeg, &args, &cancel, "canceled")
        .expect("generate black+silence fixture");
    assert!(out.status.success(), "ffmpeg fixture failed");

    let black_segs = detect_content_cancellable(&path, DetectionKind::BlackFrames, 4.0, &cancel)
        .expect("blackdetect");
    assert_eq!(
        black_segs.len(),
        2,
        "expected 2 non-black segments, got {black_segs:?}"
    );
    assert!((black_segs[0].end_sec - 1.5).abs() < 0.25);
    assert!((black_segs[1].start_sec - 2.5).abs() < 0.25);

    let silence_segs = detect_content_cancellable(&path, DetectionKind::Silence, 4.0, &cancel)
        .expect("silencedetect");
    assert_eq!(
        silence_segs.len(),
        2,
        "expected 2 non-silent segments, got {silence_segs:?}"
    );
    assert!((silence_segs[0].end_sec - 1.5).abs() < 0.25);
    assert!((silence_segs[1].start_sec - 2.5).abs() < 0.25);
}
