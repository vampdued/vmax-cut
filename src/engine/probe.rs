//! Generation-tagged, cancellable media probe & keyframe indexer powered by `ffprobe` via `cli_tools`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use serde::Deserialize;

use crate::core::models::{MediaGenerationId, MediaInfo, TrackInfo};
use crate::engine::WorkerMessage;
use crate::engine::cli_tools::{
    resolve_ffmpeg, resolve_ffprobe, run_cancellable_command, tail_error,
};

pub fn spawn_probe_worker(
    path: PathBuf,
    generation: MediaGenerationId,
    cancel: Arc<AtomicBool>,
    tx: Sender<WorkerMessage>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        let res = probe_media_cancellable(&path, &cancel).map(Arc::new);
        if !cancel.load(Ordering::Acquire) {
            let _ = tx.send(WorkerMessage::ProbeComplete {
                generation,
                result: res,
            });
            egui_ctx.request_repaint();
        }
    });
}

#[derive(Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    format: FfprobeFormat,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
}

#[derive(Default, Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    index: usize,
    codec_type: Option<String>,
    codec_name: Option<String>,
    profile: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
    #[serde(default)]
    disposition: HashMap<String, i64>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

fn parse_rate(raw: Option<&str>) -> f64 {
    let Some(s) = raw else {
        return 0.0;
    };
    if let Some((n, d)) = s.split_once('/') {
        let num = n.trim().parse::<f64>().unwrap_or(0.0);
        let den = d.trim().parse::<f64>().unwrap_or(0.0);
        if den > 0.0 {
            return num / den;
        }
    }
    s.trim().parse::<f64>().unwrap_or(0.0)
}

/// Probe media container metadata and primary video keyframes via `ffprobe`.
pub fn probe_media_cancellable(path: &Path, cancel: &AtomicBool) -> Result<MediaInfo, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Probe canceled.".to_string());
    }

    let ffprobe = resolve_ffprobe();
    let path_str = path.to_string_lossy().into_owned();
    let meta_args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path_str.clone(),
    ];

    let out = run_cancellable_command(&ffprobe, &meta_args, cancel, "Probe canceled.")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffprobe failed: {}", tail_error(&err)));
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Failed to parse ffprobe JSON: {e}"))?;

    let mut duration = parsed
        .format
        .duration
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);

    let mut width = 0u32;
    let mut height = 0u32;
    let mut avg_fps = 0.0f64;
    let mut r_fps = 0.0f64;
    let mut video_codec = String::new();
    let mut video_profile = String::new();
    let mut has_video = false;
    let mut tracks = Vec::new();
    let mut type_counts: HashMap<String, usize> = HashMap::new();

    for st in &parsed.streams {
        let ctype = st.codec_type.as_deref().unwrap_or("");
        if !matches!(ctype, "video" | "audio" | "subtitle") {
            continue;
        }
        let codec_name = st.codec_name.clone().unwrap_or_default();
        let profile = st.profile.clone().unwrap_or_default();
        let track_id = {
            let entry = type_counts.entry(ctype.to_string()).or_insert(0);
            let id = *entry;
            *entry += 1;
            id
        };

        if ctype == "video" && !has_video {
            has_video = true;
            width = st.width.unwrap_or(0);
            height = st.height.unwrap_or(0);
            avg_fps = parse_rate(st.avg_frame_rate.as_deref());
            r_fps = parse_rate(st.r_frame_rate.as_deref());
            video_codec = codec_name.clone();
            video_profile = profile.clone();
            if duration <= 0.0
                && let Some(st_dur) = st.duration.as_deref().and_then(|s| s.parse::<f64>().ok())
                && st_dur.is_finite()
                && st_dur > 0.0
            {
                duration = st_dur;
            }
        }

        let language = st
            .tags
            .get("language")
            .or_else(|| st.tags.get("LANGUAGE"))
            .cloned()
            .unwrap_or_else(|| "und".to_string());
        let title = st
            .tags
            .get("title")
            .or_else(|| st.tags.get("TITLE"))
            .cloned()
            .unwrap_or_default();
        let is_default = st.disposition.get("default").copied().unwrap_or(0) != 0;

        tracks.push(TrackInfo {
            stream_index: st.index,
            track_id,
            codec_type: ctype.to_string(),
            codec_name,
            language,
            title,
            profile,
            default: is_default,
        });
    }

    let is_vfr = avg_fps > 0.0 && r_fps > 0.0 && (avg_fps - r_fps).abs() > 0.05;

    // Fast keyframe PTS scan via ffprobe (`-skip_frame nokey` skips non-keyframes)
    let mut keyframes = Vec::new();
    if has_video {
        let kf_args = vec![
            "-v".to_string(),
            "error".to_string(),
            "-select_streams".to_string(),
            "v:0".to_string(),
            "-skip_frame".to_string(),
            "nokey".to_string(),
            "-show_entries".to_string(),
            "packet=pts_time,flags".to_string(),
            "-of".to_string(),
            "csv=p=0".to_string(),
            path_str,
        ];
        if let Ok(kf_out) = run_cancellable_command(&ffprobe, &kf_args, cancel, "Probe canceled.")
            && kf_out.status.success()
        {
            let text = String::from_utf8_lossy(&kf_out.stdout);
            for line in text.lines() {
                let mut parts = line.split(',');
                let pts_str = parts.next().unwrap_or("").trim();
                let flags = parts.next().unwrap_or("").trim();
                if !flags.is_empty() && !flags.contains('K') {
                    continue;
                }
                if let Ok(ts) = pts_str.parse::<f64>()
                    && ts.is_finite()
                    && ts >= 0.0
                {
                    keyframes.push(ts);
                }
            }
            keyframes.sort_by(|a, b| a.total_cmp(b));
            keyframes.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        }
    }

    Ok(MediaInfo {
        path: path.to_path_buf(),
        duration,
        avg_fps: if avg_fps > 0.0 { avg_fps } else { r_fps },
        r_fps,
        is_vfr,
        width,
        height,
        video_codec,
        video_profile,
        tracks,
        keyframes,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CropRect {
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
}

/// Detect letterbox/pillarbox black bars via `ffmpeg -vf cropdetect=24:16:0`.
pub fn detect_black_bars_cancellable(
    video_path: &Path,
    duration: f64,
    cancel: &AtomicBool,
) -> Result<Option<CropRect>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Black-bar detection canceled.".to_string());
    }
    let ffmpeg = resolve_ffmpeg();
    let probe_start = (duration * 0.25).max(0.0);
    let args = vec![
        "-ss".to_string(),
        format!("{probe_start:.3}"),
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
        "-t".to_string(),
        "3".to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-vf".to_string(),
        "cropdetect=24:16:0".to_string(),
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ];

    let out = run_cancellable_command(&ffmpeg, &args, cancel, "Black-bar detection canceled.")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut counts: HashMap<CropRect, usize> = HashMap::new();
    for line in stderr.lines() {
        if let Some(pos) = line.find("crop=") {
            let token = line[pos + 5..].split_whitespace().next().unwrap_or("");
            let nums: Vec<u32> = token.split(':').filter_map(|p| p.parse().ok()).collect();
            if nums.len() == 4 && nums[0] >= 32 && nums[1] >= 32 {
                let rect = CropRect {
                    w: nums[0],
                    h: nums[1],
                    x: nums[2],
                    y: nums[3],
                };
                *counts.entry(rect).or_insert(0) += 1;
            }
        }
    }

    Ok(counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(rect, _)| rect))
}
