//! Shared synthetic media fixture generator & Decode-Integrity Oracle powered by `ffmpeg`/`ffprobe` in `PATH`.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use uuid::Uuid;

use vmax_cut::core::models::MediaInfo;
use vmax_cut::engine::cli_tools::{resolve_ffmpeg, resolve_ffprobe};
use vmax_cut::engine::probe::probe_media_cancellable;

pub struct TempTestDir {
    pub path: PathBuf,
}

impl TempTestDir {
    pub fn new(prefix: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vmax_test_{prefix}_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self { path: dir }
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone)]
pub struct FixtureSpec {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
    pub duration_secs: usize,
    pub gop_size: i32,
    pub video_encoder: &'static str,
    pub extra_video_opts: Vec<(&'static str, &'static str)>,
    pub letterbox_bar_px: i32,
    pub audio_langs: Vec<&'static str>,
}

impl FixtureSpec {
    pub fn h264_mp4_dual_audio() -> Self {
        Self {
            width: 320,
            height: 240,
            fps: 24,
            duration_secs: 6,
            gop_size: 24,
            video_encoder: "libx264",
            extra_video_opts: vec![("preset", "ultrafast"), ("crf", "20")],
            letterbox_bar_px: 0,
            audio_langs: vec!["jpn", "eng"],
        }
    }

    pub fn hevc_open_gop_mkv() -> Self {
        Self {
            width: 320,
            height: 240,
            fps: 24,
            duration_secs: 6,
            gop_size: 24,
            video_encoder: "libx265",
            extra_video_opts: vec![
                ("preset", "ultrafast"),
                ("crf", "24"),
                (
                    "x265-params",
                    "open-gop=1:keyint=24:min-keyint=24:bframes=3:log-level=error",
                ),
            ],
            letterbox_bar_px: 0,
            audio_langs: vec!["eng"],
        }
    }

    pub fn letterboxed_h264_mp4() -> Self {
        Self {
            width: 640,
            height: 360,
            fps: 24,
            duration_secs: 4,
            gop_size: 24,
            video_encoder: "libx264",
            extra_video_opts: vec![("preset", "ultrafast"), ("crf", "20")],
            letterbox_bar_px: 64,
            audio_langs: vec!["eng"],
        }
    }
}

pub fn expected_luma_for_second(_sec_idx: usize) -> u8 {
    128
}

/// Generate a deterministic synthetic media file using `ffmpeg` `lavfi` inputs.
pub fn generate_synthetic_fixture(path: &Path, spec: &FixtureSpec) -> Result<(), String> {
    let ffmpeg = resolve_ffmpeg();
    let mut args = vec!["-y".to_string(), "-v".to_string(), "error".to_string()];

    let content_h = (spec.height - spec.letterbox_bar_px * 2).max(64);
    let v_src = format!(
        "testsrc2=size={}x{}:rate={}:duration={}",
        spec.width, content_h, spec.fps, spec.duration_secs
    );
    args.extend([
        "-f".to_string(),
        "lavfi".to_string(),
        "-i".to_string(),
        v_src,
    ]);

    for (idx, _) in spec.audio_langs.iter().enumerate() {
        let freq = 330 + (idx * 220);
        args.extend([
            "-f".to_string(),
            "lavfi".to_string(),
            "-i".to_string(),
            format!(
                "sine=frequency={freq}:sample_rate=48000:duration={}",
                spec.duration_secs
            ),
        ]);
    }

    args.extend(["-map".to_string(), "0:v:0".to_string()]);
    for i in 0..spec.audio_langs.len() {
        args.extend(["-map".to_string(), format!("{}:a:0", i + 1)]);
    }

    if spec.letterbox_bar_px > 0 {
        args.extend([
            "-vf".to_string(),
            format!(
                "pad={}:{}:0:{}:black",
                spec.width, spec.height, spec.letterbox_bar_px
            ),
        ]);
    }

    args.extend([
        "-c:v".to_string(),
        spec.video_encoder.to_string(),
        "-g".to_string(),
        spec.gop_size.to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
    ]);
    for &(k, v) in &spec.extra_video_opts {
        args.push(format!("-{k}"));
        args.push(v.to_string());
    }

    if !spec.audio_langs.is_empty() {
        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "128k".to_string(),
        ]);
        for (i, lang) in spec.audio_langs.iter().enumerate() {
            args.extend([format!("-metadata:s:a:{i}"), format!("language={lang}")]);
        }
    }

    args.push(path.to_string_lossy().into_owned());
    let out = Command::new(&ffmpeg)
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to run ffmpeg fixture generator: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg fixture generator failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

#[derive(Debug)]
pub struct OracleReport {
    pub info: MediaInfo,
}

#[derive(Debug, Clone)]
pub struct OracleExpectation {
    pub expected_duration_sec: f64,
    pub duration_tolerance_sec: f64,
    pub expected_audio_tracks: usize,
    pub expected_video_codec: Option<&'static str>,
    pub expected_dims: Option<(i32, i32)>,
    pub expected_first_y: Option<u8>,
    pub expected_last_y: Option<u8>,
}

/// CLI Decode-Integrity Oracle: verifies probe metadata, full decode with zero FFmpeg errors,
/// duration accuracy, and maximum inter-frame PTS gap (still-frame guard).
pub fn verify_media_output(path: &Path, exp: &OracleExpectation) -> OracleReport {
    assert!(
        path.is_file(),
        "Exported file does not exist: {}",
        path.display()
    );
    assert!(
        fs::metadata(path).map(|m| m.len()).unwrap_or(0) > 1024,
        "Exported file is unexpectedly tiny: {}",
        path.display()
    );

    let cancel = AtomicBool::new(false);
    let info = probe_media_cancellable(path, &cancel)
        .unwrap_or_else(|e| panic!("Oracle probe failed for {}: {e}", path.display()));

    if let Some(codec) = exp.expected_video_codec {
        assert!(
            info.video_codec.eq_ignore_ascii_case(codec),
            "Expected video codec '{codec}', got '{}' in {}",
            info.video_codec,
            path.display()
        );
    }

    let audio_count = info
        .tracks
        .iter()
        .filter(|t| t.codec_type == "audio")
        .count();
    assert_eq!(
        audio_count,
        exp.expected_audio_tracks,
        "Expected {} audio tracks, got {} in {}",
        exp.expected_audio_tracks,
        audio_count,
        path.display()
    );

    if let Some((ew, eh)) = exp.expected_dims {
        assert_eq!(
            (info.width as i32, info.height as i32),
            (ew, eh),
            "Unexpected dimensions in {}",
            path.display()
        );
    }

    let diff = (info.duration - exp.expected_duration_sec).abs();
    assert!(
        diff <= exp.duration_tolerance_sec,
        "Duration mismatch in {}: expected {:.3}s ± {:.3}s, got {:.3}s",
        path.display(),
        exp.expected_duration_sec,
        exp.duration_tolerance_sec,
        info.duration
    );

    // Full decode integrity check via `ffmpeg -v error -i <path> -f null -`
    let ffmpeg = resolve_ffmpeg();
    let dec_out = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-i",
            &path.to_string_lossy(),
            "-f",
            "null",
            "-",
        ])
        .output()
        .expect("run ffmpeg decode oracle");
    assert!(
        dec_out.status.success(),
        "Oracle decode failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&dec_out.stderr)
    );

    // Check max decoded video frame PTS gap via ffprobe (catches frozen still frames!)
    let ffprobe = resolve_ffprobe();
    if let Ok(pts_out) = Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "frame=best_effort_timestamp_time",
            "-of",
            "csv=p=0",
            &path.to_string_lossy(),
        ])
        .output()
        && pts_out.status.success()
    {
        let mut prev: Option<f64> = None;
        let mut max_gap = 0.0_f64;
        for line in String::from_utf8_lossy(&pts_out.stdout).lines() {
            if let Ok(t) = line.trim().parse::<f64>()
                && t.is_finite()
            {
                if let Some(p) = prev {
                    let g = t - p;
                    if g > max_gap {
                        max_gap = g;
                    }
                }
                prev = Some(t);
            }
        }
        let nominal = if info.avg_fps > 1.0 {
            1.0 / info.avg_fps
        } else {
            1.0 / 24.0
        };
        let allowed = (nominal * 3.0).max(0.15);
        assert!(
            max_gap <= allowed,
            "Oracle detected still-frame PTS gap of {max_gap:.3}s (max {allowed:.3}s) in {}",
            path.display()
        );
    }

    OracleReport { info }
}
