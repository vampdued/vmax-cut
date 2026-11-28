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

#[test]
fn test_waveform_window_extraction_and_cache() {
    use vmax_cut::config::waveform_cache_dir;
    use vmax_cut::engine::media_cache_key;
    use vmax_cut::engine::waveform::{
        WAVEFORM_BUCKETS_PER_SEC, extract_waveform_window_cancellable,
    };

    let dir = TempTestDir::new("waveform_window");
    let path = dir.join("sample_h264.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::h264_mp4_dual_audio())
        .expect("generate h264 fixture");

    let cache_file =
        waveform_cache_dir().join(format!("{}_a0_0_10_db48.peaks", media_cache_key(&path)));
    let _ = std::fs::remove_file(&cache_file);

    let cancel = AtomicBool::new(false);
    let w1 = extract_waveform_window_cancellable(&path, 0.0, 3.0, Some(0), &cancel)
        .expect("extract waveform window [0..3]");
    assert_eq!(w1.buckets_per_sec, WAVEFORM_BUCKETS_PER_SEC);
    assert!(
        w1.peaks.len() >= 100,
        "expected >= 100 peak buckets for 3s at 40 Hz, got {}",
        w1.peaks.len()
    );
    let max_peak = w1.peaks.iter().copied().max().unwrap_or(0);
    assert!(
        max_peak >= 120,
        "expected perceptual log-dB peak >= 120 on synthetic sine audio, got {max_peak}"
    );
    assert!(
        cache_file.exists(),
        "expected disk cache file to be written at {}",
        cache_file.display()
    );

    let mtime_before = std::fs::metadata(&cache_file)
        .and_then(|m| m.modified())
        .expect("cache mtime");
    let w2 = extract_waveform_window_cancellable(&path, 0.0, 3.0, Some(0), &cancel)
        .expect("read cached waveform window [0..3]");
    let mtime_after = std::fs::metadata(&cache_file)
        .and_then(|m| m.modified())
        .expect("cache mtime after");
    assert_eq!(w1.peaks, w2.peaks);
    assert_eq!(
        mtime_before, mtime_after,
        "second call should hit disk cache"
    );

    let _ = std::fs::remove_file(&cache_file);
}

#[test]
fn test_waveform_51_surround_center_dialogue_preserves_visibility() {
    use vmax_cut::config::waveform_cache_dir;
    use vmax_cut::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command};
    use vmax_cut::engine::media_cache_key;
    use vmax_cut::engine::waveform::extract_waveform_window_cancellable;

    let dir = TempTestDir::new("waveform_51");
    let path = dir.join("surround_51.mkv");
    let ffmpeg = resolve_ffmpeg();
    let cancel = AtomicBool::new(false);

    // 2s 5.1 AC-3: Center channel (FC) has -18 dBFS dialogue while LFE/surrounds are silent.
    let args: Vec<String> = [
        "-y",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "aevalsrc=0|0|0.125*sin(2*PI*350*t)|0|0|0:s=48000:c=5.1:d=2",
        "-c:a",
        "ac3",
        "-b:a",
        "384k",
    ]
    .into_iter()
    .map(String::from)
    .chain([path.to_string_lossy().into_owned()])
    .collect();
    let out =
        run_cancellable_command(&ffmpeg, &args, &cancel, "canceled").expect("generate 5.1 mkv");
    assert!(out.status.success(), "ffmpeg 5.1 generation failed");

    let cache_file =
        waveform_cache_dir().join(format!("{}_a0_0_10_db48.peaks", media_cache_key(&path)));
    let _ = std::fs::remove_file(&cache_file);

    let win = extract_waveform_window_cancellable(&path, 0.0, 2.0, Some(0), &cancel)
        .expect("extract 5.1 waveform");
    let max_peak = win.peaks.iter().copied().max().unwrap_or(0);
    // Previously -ac 1 + linear produced ~11..15/255 (flat 1.5px line); now >= 140/255.
    assert!(
        max_peak >= 140,
        "expected 5.1 -18dB center dialogue peak >= 140, got {max_peak}"
    );
    let _ = std::fs::remove_file(&cache_file);
}

#[test]
fn test_scene_cut_detection_with_progress_end_to_end() {
    use std::sync::Mutex;
    use vmax_cut::engine::cli_tools::{resolve_ffmpeg, run_cancellable_command};
    use vmax_cut::engine::content_detect::{DetectionKind, detect_content_with_progress};

    let dir = TempTestDir::new("scene_cut_progress");
    let path = dir.join("cuts.mp4");
    let ffmpeg = resolve_ffmpeg();
    let cancel = AtomicBool::new(false);

    // 4s clip: first 2s testsrc2, next 2s inverted/blue solid -> clear cut at 2.0s
    let args: Vec<String> = [
        "-y",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=640x360:r=24:d=2",
        "-f",
        "lavfi",
        "-i",
        "smptebars=s=640x360:r=24:d=2",
        "-filter_complex",
        "[0:v][1:v]concat=n=2:v=1:a=0",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
    ]
    .into_iter()
    .map(String::from)
    .chain([path.to_string_lossy().into_owned()])
    .collect();

    let out = run_cancellable_command(&ffmpeg, &args, &cancel, "canceled")
        .expect("generate scene cut fixture");
    assert!(out.status.success(), "ffmpeg scene cut fixture failed");

    let seen_progress = Mutex::new(Vec::new());
    let segs = detect_content_with_progress(&path, DetectionKind::SceneCuts, 4.0, &cancel, &|p| {
        if let Ok(mut guard) = seen_progress.lock() {
            guard.push(p);
        }
    })
    .expect("scene cut detection");

    assert_eq!(
        segs.len(),
        2,
        "expected 2 shots split at 2.0s, got {segs:?}"
    );
    assert!((segs[0].end_sec - 2.0).abs() < 0.25);
    assert!((segs[1].start_sec - 2.0).abs() < 0.25);
    let last_p = seen_progress.lock().unwrap().last().copied().unwrap_or(0.0);
    assert!(
        (last_p - 1.0).abs() < 1e-4,
        "expected final progress 1.0, got {last_p}"
    );
}
