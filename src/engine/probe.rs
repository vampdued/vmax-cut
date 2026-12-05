//! Zero-Full-Scan media header & chapter probe + on-demand local keyframe & black-bar queries
//! powered by `ffprobe` / `ffmpeg` via `cli_tools`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use serde::Deserialize;

use crate::core::models::{ChapterInfo, MediaGenerationId, MediaInfo, TrackInfo};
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

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    format: FfprobeFormat,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    chapters: Vec<FfprobeChapter>,
}

#[derive(Debug, Default, Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
    start_time: Option<String>,
}

#[derive(Debug, Deserialize)]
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
    start_time: Option<String>,
    has_b_frames: Option<i64>,
    #[serde(default)]
    tags: HashMap<String, String>,
    #[serde(default)]
    disposition: HashMap<String, i64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeChapter {
    start_time: Option<String>,
    end_time: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

fn parse_rate(raw: Option<&str>) -> f64 {
    let Some(s) = raw else { return 0.0 };
    if let Some((num, den)) = s.split_once('/') {
        let n: f64 = num.trim().parse().unwrap_or(0.0);
        let d: f64 = den.trim().parse().unwrap_or(0.0);
        if d > 0.0 && n > 0.0 {
            return n / d;
        }
        return 0.0;
    }
    s.trim().parse::<f64>().unwrap_or(0.0)
}

fn parse_rate_rational(raw: Option<&str>) -> (i64, i64) {
    let Some(s) = raw else { return (0, 0) };
    if let Some((num, den)) = s.split_once('/') {
        let n: i64 = num.trim().parse().unwrap_or(0);
        let d: i64 = den.trim().parse().unwrap_or(0);
        if n > 0 && d > 0 {
            return (n, d);
        }
        return (0, 0);
    }
    if let Ok(v) = s.trim().parse::<i64>()
        && v > 0
    {
        return (v, 1);
    }
    (0, 0)
}

/// Zero-Full-Scan probe: reads ONLY container headers, stream metadata, and embedded chapters
/// (~few KB even on 20 GB remote movies). Never scans video packets on open.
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
        "-show_chapters".to_string(),
        path_str,
    ];

    let out = run_cancellable_command(&ffprobe, &meta_args, cancel, "Probe canceled.")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        eprintln!("[VMAX Cut] ffprobe failed: {}", tail_error(&err));
        return Err("Could not read video metadata.".to_string());
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&out.stdout).map_err(|e| {
        eprintln!("[VMAX Cut] Failed to parse ffprobe JSON: {e}");
        "Unrecognized video header format.".to_string()
    })?;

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
    let mut avg_fps_num = 0i64;
    let mut avg_fps_den = 0i64;
    let mut r_fps = 0.0f64;
    let mut start_time_sec = parsed
        .format
        .start_time
        .as_deref()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|t| t.is_finite())
        .unwrap_or(0.0);
    let mut video_codec = String::new();
    let mut video_profile = String::new();
    let mut video_has_b_frames = false;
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
            let (rn, rd) = parse_rate_rational(st.avg_frame_rate.as_deref());
            avg_fps_num = rn;
            avg_fps_den = rd;
            r_fps = parse_rate(st.r_frame_rate.as_deref());
            if start_time_sec == 0.0
                && let Some(st_start) = st.start_time.as_deref().and_then(|s| s.parse::<f64>().ok())
                && st_start.is_finite()
            {
                start_time_sec = st_start;
            }
            video_codec = codec_name.clone();
            video_profile = profile.clone();
            video_has_b_frames = st.has_b_frames.unwrap_or(0) > 0;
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

    let mut chapters = Vec::new();
    for (idx, ch) in parsed.chapters.iter().enumerate() {
        let start_sec = ch
            .start_time
            .as_deref()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|t| t.is_finite() && *t >= 0.0);
        let end_sec = ch
            .end_time
            .as_deref()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|t| t.is_finite() && *t > 0.0);
        if let (Some(s), Some(e)) = (start_sec, end_sec)
            && e > s + 0.01
        {
            let title = ch
                .tags
                .get("title")
                .or_else(|| ch.tags.get("TITLE"))
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Chapter {}", idx + 1));
            chapters.push(ChapterInfo {
                title,
                start_sec: s,
                end_sec: e,
            });
        }
    }

    let is_vfr = avg_fps > 0.0 && r_fps > 0.0 && (avg_fps - r_fps).abs() > 0.05;

    Ok(MediaInfo {
        path: path.to_path_buf(),
        duration,
        avg_fps: if avg_fps > 0.0 { avg_fps } else { 30.0 },
        r_fps: if r_fps > 0.0 { r_fps } else { 30.0 },
        is_vfr,
        width,
        height,
        video_codec,
        video_profile,
        tracks,
        chapters,
        keyframes: crate::engine::container_index::extract_keyframes_fast(path)
            .ok()
            .flatten()
            .unwrap_or_default(),
        file_size_bytes: std::fs::metadata(path).ok().map(|md| md.len()),
        avg_fps_num,
        avg_fps_den,
        start_time_sec,
        video_has_b_frames,
    })
}

/// On-demand local keyframe query around `[start_sec .. end_sec]` via `ffprobe -read_intervals`.
/// Reads only a narrow local byte range instead of scanning the entire file.
pub fn query_keyframes_near_cancellable(
    path: &Path,
    start_sec: f64,
    end_sec: f64,
    cancel: &AtomicBool,
) -> Result<Vec<f64>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Keyframe query canceled.".to_string());
    }
    let ffprobe = resolve_ffprobe();
    let s = start_sec.max(0.0);
    let e = end_sec.max(s + 0.5);
    let interval = format!("{s:.3}%{e:.3}");
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-read_intervals".to_string(),
        interval,
        "-select_streams".to_string(),
        "v:0".to_string(),
        "-skip_frame".to_string(),
        "nokey".to_string(),
        "-show_entries".to_string(),
        "packet=pts_time,flags".to_string(),
        "-of".to_string(),
        "csv=p=0".to_string(),
        path.to_string_lossy().into_owned(),
    ];

    let out = run_cancellable_command(&ffprobe, &args, cancel, "Keyframe query canceled.")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        eprintln!(
            "[VMAX Cut] ffprobe keyframe query failed: {}",
            tail_error(&err)
        );
        return Err("Could not read nearby keyframes.".to_string());
    }

    let mut keyframes = Vec::new();
    let text = String::from_utf8_lossy(&out.stdout);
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
    Ok(keyframes)
}

/// Find the nearest video keyframe at or before `target_sec` using an on-demand local window.
pub fn find_preceding_keyframe_cancellable(
    path: &Path,
    target_sec: f64,
    cancel: &AtomicBool,
) -> Result<Option<f64>, String> {
    if target_sec <= 0.01 {
        return Ok(Some(0.0));
    }
    let kfs = query_keyframes_near_cancellable(
        path,
        (target_sec - 15.0).max(0.0),
        target_sec + 0.5,
        cancel,
    )?;
    Ok(kfs.into_iter().rev().find(|&kf| kf <= target_sec + 1e-3))
}

/// Find the nearest video keyframe strictly after `target_sec` using an on-demand local window.
pub fn find_next_keyframe_cancellable(
    path: &Path,
    target_sec: f64,
    cancel: &AtomicBool,
) -> Result<Option<f64>, String> {
    let kfs = query_keyframes_near_cancellable(
        path,
        (target_sec - 0.5).max(0.0),
        target_sec + 15.0,
        cancel,
    )?;
    Ok(kfs.into_iter().find(|&kf| kf > target_sec + 0.02))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CropRect {
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
}

/// Detect letterbox/pillarbox black bars via `ffmpeg -vf cropdetect=24:16:0` (Tier 3 Re-encode only).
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
    if !out.status.success() {
        return Err(format!(
            "Black-bar detection failed: {}",
            crate::engine::cli_tools::tail_error(&stderr)
        ));
    }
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

/// Decoded video picture type (`I` keyframe, `P` predicted, `B` bi-directional).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameType {
    I,
    P,
    B,
    #[default]
    Unknown,
}

impl FrameType {
    pub fn from_pict_str(s: &str) -> Self {
        match s.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
            Some('I') => Self::I,
            Some('P') => Self::P,
            Some('B') => Self::B,
            _ => Self::Unknown,
        }
    }

    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::I => "I-FRM",
            Self::P => "P-FRM",
            Self::B => "B-FRM",
            Self::Unknown => "FRM",
        }
    }
}

/// Exact per-frame metadata decoded from a narrow ADR-0004 local GOP window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMeta {
    pub pts_sec: f64,
    pub is_keyframe: bool,
    pub pict_type: FrameType,
}

/// Parse `ffprobe -show_entries frame=pts_time,key_frame,pict_type -of csv=p=0` output.
pub fn parse_frame_window_csv(csv: &str) -> Vec<FrameMeta> {
    let mut frames = Vec::new();
    for line in csv.lines() {
        let mut parts = line.split(',');
        let pts_str = parts.next().unwrap_or("").trim();
        let kf_str = parts.next().unwrap_or("").trim();
        let pict_str = parts.next().unwrap_or("").trim();
        let Ok(pts_sec) = pts_str.parse::<f64>() else {
            continue;
        };
        if !pts_sec.is_finite() || pts_sec < 0.0 {
            continue;
        }
        let pict_type = FrameType::from_pict_str(pict_str);
        let is_keyframe = kf_str == "1" || pict_type == FrameType::I;
        frames.push(FrameMeta {
            pts_sec,
            is_keyframe,
            pict_type,
        });
    }
    frames.sort_by(|a, b| a.pts_sec.total_cmp(&b.pts_sec));
    frames.dedup_by(|a, b| (a.pts_sec - b.pts_sec).abs() < 1e-4);
    frames
}

/// On-demand local GOP frame-type query around `center_sec` (max ~48 frames, ADR-0004 compliant).
pub fn query_local_frame_window_cancellable(
    path: &Path,
    center_sec: f64,
    cancel: &AtomicBool,
) -> Result<Vec<FrameMeta>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Frame metadata query canceled.".to_string());
    }
    let ffprobe = resolve_ffprobe();
    let start = (center_sec - 0.5).max(0.0);
    let interval = format!("{start:.3}%+#48");
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-read_intervals".to_string(),
        interval,
        "-select_streams".to_string(),
        "v:0".to_string(),
        "-show_entries".to_string(),
        "frame=pts_time,key_frame,pict_type".to_string(),
        "-of".to_string(),
        "csv=p=0".to_string(),
        path.to_string_lossy().into_owned(),
    ];
    let out = run_cancellable_command(&ffprobe, &args, cancel, "Frame metadata query canceled.")?;
    if !out.status.success() {
        return Err("Could not read local frame metadata.".to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_frame_window_csv(&text))
}

/// Decode a single aspect-preserving RGBA preview frame at `pts_sec` via `ffmpeg` for the
/// stationary side of the 2-Up Trim & Split viewer.
pub fn extract_single_frame_rgba_cancellable(
    path: &Path,
    pts_sec: f64,
    max_width: u32,
    cancel: &AtomicBool,
) -> Result<(u32, u32, Vec<u8>), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Anchor frame decode canceled.".to_string());
    }
    let ffmpeg = resolve_ffmpeg();
    let t = pts_sec.max(0.0);
    let w = max_width.clamp(160, 960);
    let scale_filter = format!("scale='min({w},iw)':-2");
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-ss".to_string(),
        format!("{t:.6}"),
        "-i".to_string(),
        path.to_string_lossy().into_owned(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-vf".to_string(),
        scale_filter,
        "-an".to_string(),
        "-sn".to_string(),
        "-f".to_string(),
        "image2pipe".to_string(),
        "-vcodec".to_string(),
        "png".to_string(),
        "pipe:1".to_string(),
    ];
    let out = run_cancellable_command(&ffmpeg, &args, cancel, "Anchor frame decode canceled.")?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("Could not decode adjacent preview frame.".to_string());
    }
    let img = image::load_from_memory(&out.stdout)
        .map_err(|e| format!("Failed to decode preview frame PNG: {e}"))?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Ok((width, height, img.into_raw()))
}

/// A single pre-decoded RGBA frame in an intra-GOP ring buffer batch.
#[derive(Debug, Clone)]
pub struct DecodedGopFrame {
    pub pts_sec: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn parse_showinfo_pts(stderr: &str) -> Vec<f64> {
    let mut pts_list = Vec::new();
    for line in stderr.lines() {
        if let Some(pos) = line.find("pts_time:") {
            let rest = &line[pos + "pts_time:".len()..];
            let token = rest.split_whitespace().next().unwrap_or("");
            if let Ok(v) = token.parse::<f64>()
                && v.is_finite()
            {
                pts_list.push(v);
            }
        }
    }
    pts_list
}

/// Decode up to `max_frames` consecutive aspect-preserving RGBA preview frames starting at
/// `start_sec` via a single `ffmpeg` rawvideo pass for instant (<1 ms) intra-GOP trim scrubbing.
pub fn decode_gop_frames_cancellable(
    path: &Path,
    start_sec: f64,
    max_frames: usize,
    src_w: u32,
    src_h: u32,
    cancel: &AtomicBool,
) -> Result<Vec<DecodedGopFrame>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("GOP batch decode canceled.".to_string());
    }
    let count = max_frames.clamp(1, 64);
    let t = start_sec.max(0.0);
    let (tw, th) = if src_w > 0 && src_h > 0 {
        let target_w = src_w.clamp(160, 480);
        let scaled_h = ((u64::from(src_h) * u64::from(target_w)) / u64::from(src_w)) as u32;
        let even_w = (target_w & !1).max(2);
        let even_h = (scaled_h.clamp(90, 480) & !1).max(2);
        (even_w, even_h)
    } else {
        (480, 270)
    };

    let ffmpeg = resolve_ffmpeg();
    let vf = format!("scale={tw}:{th},showinfo");
    let args = vec![
        "-v".to_string(),
        "info".to_string(),
        "-ss".to_string(),
        format!("{t:.6}"),
        "-i".to_string(),
        path.to_string_lossy().into_owned(),
        "-frames:v".to_string(),
        count.to_string(),
        "-vf".to_string(),
        vf,
        "-pix_fmt".to_string(),
        "rgba".to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "pipe:1".to_string(),
    ];
    let out = run_cancellable_command(&ffmpeg, &args, cancel, "GOP batch decode canceled.")?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("Could not decode GOP preview batch.".to_string());
    }

    let frame_bytes = (tw as usize) * (th as usize) * 4;
    if frame_bytes == 0 {
        return Ok(Vec::new());
    }
    let stderr_text = String::from_utf8_lossy(&out.stderr);
    let rel_pts = parse_showinfo_pts(&stderr_text);
    let n_frames = (out.stdout.len() / frame_bytes).min(count);
    let mut frames = Vec::with_capacity(n_frames);
    for i in 0..n_frames {
        let pts_sec = rel_pts
            .get(i)
            .copied()
            .map(|rel| t + rel.max(0.0))
            .unwrap_or_else(|| t + (i as f64) / 30.0);
        let start = i * frame_bytes;
        let end = start + frame_bytes;
        frames.push(DecodedGopFrame {
            pts_sec,
            width: tw,
            height: th,
            rgba: out.stdout[start..end].to_vec(),
        });
    }
    Ok(frames)
}
