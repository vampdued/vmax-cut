//! Integration tests for native in-process media workers:
//! `probe.rs`, `thumbnails.rs`, `waveform.rs`, `cropdetect`, and `av_util::is_eagain`.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::unbounded;

use vmax_cut::core::models::MediaGenerationId;
use vmax_cut::engine::WorkerMessage;
use vmax_cut::engine::av_util::is_eagain;
use vmax_cut::engine::export_runner::detect_black_bars_cancellable;
use vmax_cut::engine::probe::probe_media_cancellable;
use vmax_cut::engine::thumbnails::spawn_thumbnail_worker;
use vmax_cut::engine::waveform::{WAVEFORM_BUCKETS, spawn_waveform_worker};

use common::{FixtureSpec, TempTestDir, generate_synthetic_fixture};

#[test]
fn test_av_util_is_eagain_handles_windows_and_posix() {
    assert!(is_eagain(-11), "Windows MinGW/MSVC AVERROR(EAGAIN) == -11");
    assert!(is_eagain(-35), "POSIX AVERROR(EAGAIN) == -35");
    assert!(!is_eagain(0));
    assert!(!is_eagain(-1));
}

#[test]
fn test_probe_h264_mp4_tracks_duration_and_keyframes() {
    let dir = TempTestDir::new("probe_h264");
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
        "got fps {}",
        info.avg_fps
    );
    assert!(
        info.keyframes.len() >= 5,
        "expected >= 5 keyframes, got {}",
        info.keyframes.len()
    );

    let audio: Vec<_> = info
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .collect();
    assert_eq!(audio.len(), 2);
    assert_eq!(audio[0].language, "jpn");
    assert_eq!(audio[1].language, "eng");

    // Pre-cancelled probe must fail cleanly
    let cancelled = AtomicBool::new(true);
    assert!(probe_media_cancellable(&path, &cancelled).is_err());
}

#[test]
fn test_probe_hevc_open_gop_mkv() {
    let dir = TempTestDir::new("probe_hevc");
    let path = dir.join("sample_hevc.mkv");
    generate_synthetic_fixture(&path, &FixtureSpec::hevc_open_gop_mkv())
        .expect("generate hevc fixture");

    let cancel = AtomicBool::new(false);
    let info = probe_media_cancellable(&path, &cancel).expect("probe hevc fixture");
    assert!(
        info.video_codec.eq_ignore_ascii_case("hevc")
            || info.video_codec.eq_ignore_ascii_case("h265"),
        "got codec {}",
        info.video_codec
    );
    assert_eq!((info.width, info.height), (320, 240));
    assert!((info.duration - 6.0).abs() < 0.4);
    assert!(!info.keyframes.is_empty());
}

#[test]
fn test_thumbnails_worker_produces_aspect_locked_rgba() {
    let dir = TempTestDir::new("thumbs");
    let path = dir.join("sample_thumbs.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::h264_mp4_dual_audio())
        .expect("generate fixture");

    let (tx, rx) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let gen_id = MediaGenerationId(42);
    let ctx = egui::Context::default();

    spawn_thumbnail_worker(
        path,
        6.0,
        64 * 1024 * 1024,
        gen_id,
        Arc::clone(&cancel),
        tx,
        ctx,
    );

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut latest_frames = Vec::new();
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(WorkerMessage::ThumbnailsReady { generation, frames }) => {
                assert_eq!(generation, gen_id);
                latest_frames = frames;
                if latest_frames.len() >= 16 {
                    cancel.store(true, Ordering::Release);
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => {
                if !latest_frames.is_empty() {
                    break;
                }
            }
        }
    }

    assert!(
        !latest_frames.is_empty(),
        "Expected progressive thumbnail frames"
    );
    for (_ts, rgba, w, h) in &latest_frames {
        assert_eq!(*h, 56, "Thumbnails must be 56px tall");
        assert!(
            *w > 0 && *w % 2 == 0,
            "Thumbnail width must be positive even integer, got {w}"
        );
        assert_eq!(rgba.len(), (*w as usize) * (*h as usize) * 4);
    }
}

#[test]
fn test_waveform_worker_streams_900_nonzero_peaks() {
    let dir = TempTestDir::new("waveform");
    let path = dir.join("sample_wave.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::h264_mp4_dual_audio())
        .expect("generate fixture");

    let (tx, rx) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let gen_id = MediaGenerationId(7);
    let ctx = egui::Context::default();

    spawn_waveform_worker(path, 6.0, gen_id, Arc::clone(&cancel), tx, ctx);

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut final_peaks = None;
    while Instant::now() < deadline {
        if let Ok(WorkerMessage::WaveformProgress {
            generation,
            peaks,
            finished,
        }) = rx.recv_timeout(Duration::from_millis(100))
        {
            assert_eq!(generation, gen_id);
            if finished {
                final_peaks = Some(peaks);
                break;
            }
        }
    }

    let peaks = final_peaks.expect("Waveform worker did not finish in time");
    assert_eq!(peaks.len(), WAVEFORM_BUCKETS);
    let max_peak = peaks.iter().copied().fold(0.0f32, f32::max);
    assert!(
        max_peak > 0.1,
        "Expected non-zero sine-wave peaks, got max={max_peak}"
    );
}

#[test]
fn test_cropdetect_finds_exact_letterbox_bars() {
    let dir = TempTestDir::new("cropdetect");
    let path = dir.join("letterbox.mp4");
    generate_synthetic_fixture(&path, &FixtureSpec::letterboxed_h264_mp4())
        .expect("generate letterbox fixture");

    let cancel = AtomicBool::new(false);
    let rect = detect_black_bars_cancellable(&path, 4.0, &cancel)
        .expect("cropdetect succeeded")
        .expect("expected letterbox crop rect");

    assert_eq!(rect.w, 640);
    assert!(
        rect.h <= 240 && rect.h >= 208,
        "expected cropped height ~224, got {}",
        rect.h
    );
    assert!(
        rect.y >= 56 && rect.y <= 72,
        "expected top offset ~64, got {}",
        rect.y
    );
}
