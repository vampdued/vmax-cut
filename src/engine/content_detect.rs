//! Single-pass FFmpeg content detection worker (T3.2 + Scene Detection v2):
//! - Silence (`silencedetect`) & Black frames (`blackdetect`) via `cli_tools.rs`
//! - Scene cuts via GPU-decoded aspect-preserving `160×H` `yuv420p` streaming pipe into a
//!   multi-signal Rust detector (relative luma MAD, chroma MAD, 4×4 spatial block deltas,
//!   48-bin soft Y/U/V histogram, adaptive local baseline, flash suppression, and optional
//!   dissolve/fade detection) with exact `showinfo` VFR PTS alignment and smooth progress.
//!
//! Strictly opt-in (invoked from the `Tools` menu) so Zero-Full-Scan on open (ADR-0004)
//! remains untouched. Zero `unsafe`; all subprocess execution routes through `cli_tools.rs`.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::config::SceneDetectSettings;
use crate::engine::cli_tools::{
    probe_hwaccels_cached, run_ffmpeg_capture_with_progress, run_ffmpeg_raw_video_stream,
};

/// Minimum duration (seconds) for silence/black-frame auto-detected candidate segments.
const MIN_DETECTED_SEGMENT_SEC: f64 = 0.25;
/// Target scaled width for the GPU-piped multi-signal scene detector.
const SCENE_PIPE_WIDTH: u32 = 160;
/// Number of histogram bins per Y/U/V channel (16 * 3 = 48 soft bins).
const HIST_BINS_PER_CH: usize = 16;
const HIST_TOTAL_BINS: usize = HIST_BINS_PER_CH * 3;
/// 4×4 spatial grid for continuity / same-backdrop cut detection.
const GRID_DIM: usize = 4;
const GRID_BLOCKS: usize = GRID_DIM * GRID_DIM;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionKind {
    Silence,
    BlackFrames,
    SceneCuts,
}

impl DetectionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Silence => "Silence",
            Self::BlackFrames => "Black frames",
            Self::SceneCuts => "Scene cuts",
        }
    }

    pub fn label_lower(self) -> &'static str {
        match self {
            Self::Silence => "silence",
            Self::BlackFrames => "black frames",
            Self::SceneCuts => "scene cuts",
        }
    }

    fn segment_prefix(self) -> &'static str {
        match self {
            Self::Silence => "Segment",
            Self::BlackFrames => "Scene",
            Self::SceneCuts => "Shot",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectedSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    pub label: String,
}

/// Optional source geometry & keyframe metadata for scene-cut detection.
#[derive(Debug, Clone)]
pub struct SceneDetectParams {
    pub settings: SceneDetectSettings,
    pub src_width: u32,
    pub src_height: u32,
    pub fps: f64,
    pub keyframes: Vec<f64>,
}

impl Default for SceneDetectParams {
    fn default() -> Self {
        Self {
            settings: SceneDetectSettings::default(),
            src_width: 1920,
            src_height: 1080,
            fps: 24.0,
            keyframes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectBackend {
    Cuda,
    Qsv,
    Cpu,
}

fn available_video_backends() -> Vec<DetectBackend> {
    let hw = probe_hwaccels_cached();
    let mut backends = Vec::with_capacity(3);
    if hw.iter().any(|h| h == "cuda") {
        backends.push(DetectBackend::Cuda);
    }
    if hw.iter().any(|h| h == "qsv") {
        backends.push(DetectBackend::Qsv);
    }
    backends.push(DetectBackend::Cpu);
    backends
}

fn throttled_cpu_threads() -> usize {
    let cores = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(4);
    (cores / 2).clamp(2, 4)
}

/// Compute an aspect-preserving even height for `target_w` so QSV/CUDA/CPU scalers never
/// squash vertical or ultrawide video.
pub fn scaled_even_height(target_w: u32, src_w: u32, src_h: u32) -> u32 {
    if src_w == 0 || src_h == 0 {
        return ((target_w * 9) / 16) & !1;
    }
    let raw = ((u64::from(target_w) * u64::from(src_h)) / u64::from(src_w)) as u32;
    let clamped = raw.clamp(32, 240);
    let even = (clamped + 1) & !1;
    even.clamp(32, 240)
}

pub fn build_video_detect_args(
    input: &str,
    detector_filter: &str,
    backend: DetectBackend,
    cpu_threads: usize,
) -> Vec<String> {
    build_video_detect_args_with_size(input, detector_filter, backend, cpu_threads, 256, 144)
}

pub fn build_video_detect_args_with_size(
    input: &str,
    detector_filter: &str,
    backend: DetectBackend,
    cpu_threads: usize,
    scaled_w: u32,
    scaled_h: u32,
) -> Vec<String> {
    let mut args = vec!["-an".to_string(), "-sn".to_string(), "-dn".to_string()];
    let vf = match backend {
        DetectBackend::Cuda => {
            args.extend([
                "-hwaccel".to_string(),
                "cuda".to_string(),
                "-hwaccel_output_format".to_string(),
                "cuda".to_string(),
            ]);
            format!(
                "scale_cuda={scaled_w}:{scaled_h}:format=nv12,hwdownload,format=nv12,{detector_filter}"
            )
        }
        DetectBackend::Qsv => {
            args.extend([
                "-hwaccel".to_string(),
                "qsv".to_string(),
                "-hwaccel_output_format".to_string(),
                "qsv".to_string(),
            ]);
            format!(
                "vpp_qsv=w={scaled_w}:h={scaled_h}:format=nv12,hwdownload,format=nv12,{detector_filter}"
            )
        }
        DetectBackend::Cpu => {
            args.extend(["-threads".to_string(), cpu_threads.max(1).to_string()]);
            format!("scale={scaled_w}:{scaled_h}:flags=fast_bilinear,{detector_filter}")
        }
    };
    args.extend([
        "-i".to_string(),
        input.to_string(),
        "-vf".to_string(),
        vf,
        "-f".to_string(),
        "null".to_string(),
        "-".to_string(),
    ]);
    args
}

/// Build FFmpeg args for streaming raw `yuv420p` frames (`scaled_w × scaled_h`) to `stdout`
/// while logging exact per-frame `pts_time` via `showinfo` on `stderr`.
pub fn build_raw_scene_pipe_args(
    input: &str,
    scaled_w: u32,
    scaled_h: u32,
    backend: DetectBackend,
    cpu_threads: usize,
) -> Vec<String> {
    let mut args = vec!["-an".to_string(), "-sn".to_string(), "-dn".to_string()];
    let vf = match backend {
        DetectBackend::Cuda => {
            args.extend([
                "-hwaccel".to_string(),
                "cuda".to_string(),
                "-hwaccel_output_format".to_string(),
                "cuda".to_string(),
            ]);
            format!(
                "scale_cuda={scaled_w}:{scaled_h}:format=nv12,hwdownload,format=nv12,format=yuv420p,showinfo"
            )
        }
        DetectBackend::Qsv => {
            args.extend([
                "-hwaccel".to_string(),
                "qsv".to_string(),
                "-hwaccel_output_format".to_string(),
                "qsv".to_string(),
            ]);
            format!(
                "vpp_qsv=w={scaled_w}:h={scaled_h}:format=nv12,hwdownload,format=nv12,format=yuv420p,showinfo"
            )
        }
        DetectBackend::Cpu => {
            args.extend(["-threads".to_string(), cpu_threads.max(1).to_string()]);
            format!("scale={scaled_w}:{scaled_h}:flags=fast_bilinear,format=yuv420p,showinfo")
        }
    };
    args.extend([
        "-i".to_string(),
        input.to_string(),
        "-vf".to_string(),
        vf,
        "-fps_mode".to_string(),
        "passthrough".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "pipe:1".to_string(),
    ]);
    args
}

/// Run a single-pass, cancellable FFmpeg content detection job with default parameters.
pub fn detect_content_cancellable(
    path: &Path,
    kind: DetectionKind,
    duration_sec: f64,
    cancel: &AtomicBool,
) -> Result<Vec<DetectedSegment>, String> {
    detect_content_with_progress(path, kind, duration_sec, cancel, &|_| {})
}

/// Run single-pass content detection with live `[0.0..1.0]` progress callbacks.
pub fn detect_content_with_progress(
    path: &Path,
    kind: DetectionKind,
    duration_sec: f64,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32),
) -> Result<Vec<DetectedSegment>, String> {
    match kind {
        DetectionKind::SceneCuts => detect_scene_cuts_with_progress(
            path,
            duration_sec,
            &SceneDetectParams::default(),
            cancel,
            on_progress,
        ),
        DetectionKind::Silence | DetectionKind::BlackFrames => {
            if duration_sec <= MIN_DETECTED_SEGMENT_SEC {
                return Ok(Vec::new());
            }
            let input = path.to_string_lossy().into_owned();
            let stderr = match kind {
                DetectionKind::Silence => {
                    let args = vec![
                        "-vn".to_string(),
                        "-sn".to_string(),
                        "-dn".to_string(),
                        "-i".to_string(),
                        input,
                        "-af".to_string(),
                        "silencedetect=noise=-35dB:d=0.6".to_string(),
                        "-f".to_string(),
                        "null".to_string(),
                        "-".to_string(),
                    ];
                    run_ffmpeg_capture_with_progress(&args, duration_sec, cancel, on_progress)
                        .map_err(|e| format!("{} detection failed: {e}", kind.label()))?
                }
                DetectionKind::BlackFrames => {
                    let cpu_threads = throttled_cpu_threads();
                    let mut last_err = String::new();
                    let mut captured = None;
                    for backend in available_video_backends() {
                        if cancel.load(Ordering::Acquire) {
                            return Err("Detection canceled.".to_string());
                        }
                        let args = build_video_detect_args(
                            &input,
                            "blackdetect=d=0.4:pix_th=0.10",
                            backend,
                            cpu_threads,
                        );
                        match run_ffmpeg_capture_with_progress(
                            &args,
                            duration_sec,
                            cancel,
                            on_progress,
                        ) {
                            Ok(out_err) => {
                                captured = Some(out_err);
                                break;
                            }
                            Err(e) => {
                                if cancel.load(Ordering::Acquire) {
                                    return Err("Detection canceled.".to_string());
                                }
                                last_err = e;
                            }
                        }
                    }
                    captured
                        .ok_or_else(|| format!("{} detection failed: {last_err}", kind.label()))?
                }
                DetectionKind::SceneCuts => unreachable!(),
            };
            Ok(match kind {
                DetectionKind::Silence => parse_silencedetect_stderr(&stderr, duration_sec),
                DetectionKind::BlackFrames => parse_blackdetect_stderr(&stderr, duration_sec),
                DetectionKind::SceneCuts => unreachable!(),
            })
        }
    }
}

/// GPU-piped multi-signal scene cut detector with smooth progress and exact VFR PTS alignment.
pub fn detect_scene_cuts_with_progress(
    path: &Path,
    duration_sec: f64,
    params: &SceneDetectParams,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32),
) -> Result<Vec<DetectedSegment>, String> {
    if duration_sec <= MIN_DETECTED_SEGMENT_SEC {
        return Ok(Vec::new());
    }

    let w = SCENE_PIPE_WIDTH;
    let h = scaled_even_height(w, params.src_width, params.src_height);
    let frame_bytes = ((w as usize) * (h as usize) * 3) / 2;
    let est_fps = if params.fps.is_finite() && params.fps > 1.0 {
        params.fps
    } else {
        24.0
    };
    let est_frames = (duration_sec * est_fps).max(1.0);

    let input = path.to_string_lossy().into_owned();
    let cpu_threads = throttled_cpu_threads();
    let mut last_err = String::new();

    for backend in available_video_backends() {
        if cancel.load(Ordering::Acquire) {
            return Err("Detection canceled.".to_string());
        }
        let args = build_raw_scene_pipe_args(&input, w, h, backend, cpu_threads);
        let mut analyzer = StreamingSceneAnalyzer::new(w as usize, h as usize);
        let mut last_pct = -1.0f32;

        match run_ffmpeg_raw_video_stream(&args, frame_bytes, cancel, &mut |frame_idx, frame| {
            analyzer.push_frame(frame);
            if frame_idx.is_multiple_of(8) {
                let frac = ((frame_idx as f64) / est_frames).clamp(0.0, 0.96) as f32;
                if frac - last_pct >= 0.01 {
                    last_pct = frac;
                    on_progress(frac);
                }
            }
        }) {
            Ok(stderr_text) => {
                let pts_list = parse_showinfo_pts_times(&stderr_text);
                let segments = analyzer.finish(
                    &pts_list,
                    est_fps,
                    duration_sec,
                    &params.settings,
                    &params.keyframes,
                );
                on_progress(1.0);
                return Ok(segments);
            }
            Err(e) => {
                if cancel.load(Ordering::Acquire) {
                    return Err("Detection canceled.".to_string());
                }
                last_err = e;
            }
        }
    }

    Err(format!("Scene cuts detection failed: {last_err}"))
}

// ============================================================================
// Multi-Signal Streaming Scene Analyzer (Pure Rust)
// ============================================================================

#[derive(Debug, Clone)]
struct FrameFeatures {
    pts_sec: f64,
    mean_y: f32,
    hist: [f32; HIST_TOTAL_BINS],
    blocks: [f32; GRID_BLOCKS * 3],
    score: f32,
    hist_diff: f32,
    block_diff: f32,
}

struct StreamingSceneAnalyzer {
    w: usize,
    h: usize,
    features: Vec<FrameFeatures>,
    /// Compact 6-frame ring buffer for streaming pixel-level comparison (zero full-movie RAM).
    prev_y: Vec<u8>,
    prev_u: Vec<u8>,
    prev_v: Vec<u8>,
    recent_ring: VecDeque<(f32, [f32; HIST_TOTAL_BINS])>,
}

impl StreamingSceneAnalyzer {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            features: Vec::new(),
            prev_y: Vec::new(),
            prev_u: Vec::new(),
            prev_v: Vec::new(),
            recent_ring: VecDeque::with_capacity(6),
        }
    }

    fn push_frame(&mut self, yuv420p: &[u8]) {
        let y_len = self.w * self.h;
        let uv_len = y_len / 4;
        if yuv420p.len() < y_len + uv_len * 2 {
            return;
        }
        let y_plane = &yuv420p[..y_len];
        let u_plane = &yuv420p[y_len..y_len + uv_len];
        let v_plane = &yuv420p[y_len + uv_len..y_len + uv_len * 2];

        let mean_y = plane_mean(y_plane);
        let hist = compute_soft_yuv_hist(y_plane, u_plane, v_plane);
        let blocks = compute_spatial_blocks(y_plane, u_plane, v_plane, self.w, self.h);

        let (score, hist_diff, block_diff) = if let Some(prev) = self.features.last() {
            let mad_y = plane_mad(&self.prev_y, y_plane);
            let mad_uv =
                0.5 * (plane_mad(&self.prev_u, u_plane) + plane_mad(&self.prev_v, v_plane));
            let dark_scale = 64.0 / prev.mean_y.min(mean_y).max(28.0);
            let rel_mad_y = mad_y * dark_scale;
            let h_diff = hist_l1_distance(&prev.hist, &hist);
            let b_diff = blocks_l1_mean(&prev.blocks, &blocks);
            let composite = 0.42 * rel_mad_y + 0.28 * mad_uv + 0.55 * b_diff + 120.0 * h_diff;
            (composite, h_diff, b_diff)
        } else {
            (0.0, 0.0, 0.0)
        };

        self.prev_y.clear();
        self.prev_y.extend_from_slice(y_plane);
        self.prev_u.clear();
        self.prev_u.extend_from_slice(u_plane);
        self.prev_v.clear();
        self.prev_v.extend_from_slice(v_plane);

        if self.recent_ring.len() == 6 {
            self.recent_ring.pop_front();
        }
        self.recent_ring.push_back((mean_y, hist));

        self.features.push(FrameFeatures {
            pts_sec: 0.0,
            mean_y,
            hist,
            blocks,
            score,
            hist_diff,
            block_diff,
        });
    }

    fn finish(
        mut self,
        showinfo_pts: &[f64],
        fallback_fps: f64,
        duration_sec: f64,
        settings: &SceneDetectSettings,
        keyframes: &[f64],
    ) -> Vec<DetectedSegment> {
        let n = self.features.len();
        if n < 3 {
            return Vec::new();
        }

        // Attach exact VFR pts_time from showinfo (fallback to frame_idx / fps if missing).
        for (i, feat) in self.features.iter_mut().enumerate() {
            feat.pts_sec = showinfo_pts
                .get(i)
                .copied()
                .filter(|t| t.is_finite() && *t >= 0.0)
                .unwrap_or_else(|| (i as f64) / fallback_fps.max(1.0));
        }

        // Map sensitivity (1..=100, default 50) to adaptive ratio & absolute/signal floors.
        // Higher sensitivity -> lower thresholds -> catches subtler dark/continuity cuts.
        let sens = f32::from(settings.sensitivity.clamp(1, 100));
        let t_norm = (sens - 1.0) / 99.0; // 0.0 (strict) .. 1.0 (very sensitive)
        let ratio_thresh = 6.2 - 3.6 * t_norm; // ~6.2 (strict) -> ~4.4 (balanced) -> ~2.6 (sensitive)
        let abs_score_floor = 44.0 - 28.0 * t_norm; // ~44 -> ~30 -> ~16
        let hist_floor = 0.14 - 0.095 * t_norm; // ~0.14 -> ~0.092 -> ~0.045
        let block_floor = 16.0 - 10.5 * t_norm; // ~16 -> ~10.7 -> ~5.5

        let min_shot = settings.min_shot_sec.clamp(0.25, 5.0);
        let half_win = ((fallback_fps * 0.5).round() as usize).clamp(5, 24);

        // Pass 2a: Camera flash / strobe suppression (1–3 frame recovery check).
        let mut suppressed = vec![false; n];
        if settings.suppress_flashes {
            for f in 1..n.saturating_sub(1) {
                if self.features[f].score < abs_score_floor * 0.75 {
                    continue;
                }
                let prev = &self.features[f - 1];
                let max_k = 3.min(n - 1 - f);
                for k in 1..=max_k {
                    let after = &self.features[f + k];
                    let recover_hist = hist_l1_distance(&prev.hist, &after.hist);
                    let recover_luma = (prev.mean_y - after.mean_y).abs();
                    let recover_blocks = blocks_l1_mean(&prev.blocks, &after.blocks);
                    if recover_hist < 0.16 && recover_luma < 14.0 && recover_blocks < 10.0 {
                        for item in suppressed.iter_mut().take(f + k + 1).skip(f) {
                            *item = true;
                        }
                        break;
                    }
                }
            }
        }

        // Pass 2b: Hard-cut adaptive peak detection.
        let mut raw_cuts: Vec<(f64, f32)> = Vec::new();
        for f in 1..n {
            if suppressed[f] {
                continue;
            }
            let cur = &self.features[f];
            if cur.score < abs_score_floor {
                continue;
            }
            if cur.hist_diff < hist_floor && cur.block_diff < block_floor {
                continue;
            }

            // Local baseline over ±half_win excluding ±1 frame around `f`.
            let lo = f.saturating_sub(half_win);
            let hi = (f + half_win).min(n - 1);
            let mut sum = 0.0f32;
            let mut cnt = 0u32;
            for j in lo..=hi {
                if j + 1 >= f && j <= f + 1 {
                    continue;
                }
                if suppressed[j] {
                    continue;
                }
                sum += self.features[j].score;
                cnt += 1;
            }
            let baseline = if cnt > 0 { sum / (cnt as f32) } else { 0.0 };
            let ratio = cur.score / baseline.max(2.0);
            if ratio < ratio_thresh {
                continue;
            }

            // Local maximum check within ±2 frames so multi-frame ramps trigger once.
            let is_local_max = (f.saturating_sub(2)..=(f + 2).min(n - 1))
                .all(|j| j == f || suppressed[j] || self.features[j].score <= cur.score);
            if is_local_max {
                raw_cuts.push((cur.pts_sec, cur.score));
            }
        }

        // Pass 2c: Optional gradual transition detection (cross-dissolves & fade-through-black).
        if settings.detect_fades {
            let fade_win = ((fallback_fps * 0.7).round() as usize).clamp(8, 30);
            let near_hard_or_flash = |t: f64, cuts: &[(f64, f32)]| -> bool {
                cuts.iter().any(|&(ct, _)| (ct - t).abs() < 0.85)
            };

            // 1. Fade-through-black troughs (luma minimum < 24 flanked by brighter shots > 38).
            let mut i = 1usize;
            while i + 1 < n {
                if !suppressed[i] && self.features[i].mean_y < 24.0 {
                    let start_i = i;
                    let mut min_i = i;
                    while i + 1 < n && self.features[i].mean_y < 24.0 {
                        if self.features[i].mean_y < self.features[min_i].mean_y {
                            min_i = i;
                        }
                        i += 1;
                    }
                    let end_i = i;
                    let pre_bright = start_i >= 4
                        && self.features[start_i.saturating_sub(fade_win)..start_i]
                            .iter()
                            .any(|f| f.mean_y > 38.0);
                    let post_bright = end_i + 4 < n
                        && self.features[end_i..(end_i + fade_win).min(n)]
                            .iter()
                            .any(|f| f.mean_y > 38.0);
                    let t = self.features[min_i].pts_sec;
                    if pre_bright && post_bright && !near_hard_or_flash(t, &raw_cuts) {
                        raw_cuts.push((t, 50.0));
                    }
                } else {
                    i += 1;
                }
            }

            // 2. Cross-dissolves via long-window histogram shift (`f` vs `f - fade_win`).
            if n > fade_win + 2 {
                let dissolve_hist_thresh = (0.42 - 0.16 * t_norm).max(0.22);
                let mut long_diffs = vec![0.0f32; n];
                for f in fade_win..n {
                    if !suppressed[f] && !suppressed[f - fade_win] {
                        long_diffs[f] = hist_l1_distance(
                            &self.features[f - fade_win].hist,
                            &self.features[f].hist,
                        );
                    }
                }
                for f in fade_win..n {
                    let d = long_diffs[f];
                    if d < dissolve_hist_thresh {
                        continue;
                    }
                    let lo = f.saturating_sub(fade_win / 2);
                    let hi = (f + fade_win / 2).min(n - 1);
                    let is_peak = (lo..=hi).all(|j| j == f || long_diffs[j] <= d);
                    if is_peak {
                        // Place the cut at the dissolve midpoint (`f - fade_win / 2`).
                        let mid = f - fade_win / 2;
                        let t = self.features[mid].pts_sec;
                        if !near_hard_or_flash(t, &raw_cuts) {
                            raw_cuts.push((t, d * 100.0));
                        }
                    }
                }
            }
        }

        // Sort cuts by timestamp and enforce `min_shot_sec` (keeping stronger cut on collision).
        raw_cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut kept_cuts: Vec<(f64, f32)> = Vec::new();
        for (t, strength) in raw_cuts {
            if t < min_shot || t > duration_sec - min_shot {
                continue;
            }
            if let Some(last) = kept_cuts.last_mut()
                && t - last.0 < min_shot
            {
                if strength > last.1 {
                    *last = (t, strength);
                }
                continue;
            }
            kept_cuts.push((t, strength));
        }

        // Optional keyframe snapping for Lossless Copy alignment.
        let mut final_cuts: Vec<f64> = kept_cuts
            .into_iter()
            .map(|(t, _)| {
                if settings.snap_to_keyframes && !keyframes.is_empty() {
                    snap_cut_to_keyframe(t, keyframes, (min_shot * 0.5).min(1.5))
                } else {
                    t
                }
            })
            .collect();
        final_cuts.sort_by(|a, b| a.total_cmp(b));
        final_cuts.dedup_by(|a, b| (*a - *b).abs() < min_shot.min(0.25));

        if final_cuts.is_empty() {
            return Vec::new();
        }

        let mut out = Vec::with_capacity(final_cuts.len() + 1);
        let mut cursor = 0.0f64;
        let prefix = DetectionKind::SceneCuts.segment_prefix();
        for cut in final_cuts {
            if cut - cursor >= MIN_DETECTED_SEGMENT_SEC {
                let idx = out.len() + 1;
                out.push(DetectedSegment {
                    start_sec: cursor,
                    end_sec: cut,
                    label: format!("{prefix} {idx}"),
                });
                cursor = cut;
            }
        }
        if duration_sec - cursor >= MIN_DETECTED_SEGMENT_SEC {
            let idx = out.len() + 1;
            out.push(DetectedSegment {
                start_sec: cursor,
                end_sec: duration_sec,
                label: format!("{prefix} {idx}"),
            });
        }
        out
    }
}

fn snap_cut_to_keyframe(t: f64, keyframes: &[f64], max_snap_sec: f64) -> f64 {
    let idx = keyframes.partition_point(|&kf| kf <= t + 1e-4);
    if idx == 0 {
        return t;
    }
    let prev_kf = keyframes[idx - 1];
    if (t - prev_kf).abs() <= max_snap_sec {
        prev_kf
    } else {
        t
    }
}

fn plane_mean(plane: &[u8]) -> f32 {
    if plane.is_empty() {
        return 0.0;
    }
    let sum: u64 = plane.iter().map(|&b| u64::from(b)).sum();
    (sum as f32) / (plane.len() as f32)
}

fn plane_mad(a: &[u8], b: &[u8]) -> f32 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let mut sum = 0u64;
    for i in 0..n {
        sum += u64::from(a[i].abs_diff(b[i]));
    }
    (sum as f32) / (n as f32)
}

fn accumulate_soft_hist(plane: &[u8], dst: &mut [f32]) {
    if plane.is_empty() || dst.is_empty() {
        return;
    }
    let bins = dst.len();
    let max_bin = (bins - 1) as f32;
    let inv_255 = max_bin / 255.0;
    for &px in plane {
        let pos = f32::from(px) * inv_255;
        let lo = (pos.floor() as usize).min(bins - 1);
        let hi = (lo + 1).min(bins - 1);
        let frac = pos - (lo as f32);
        dst[lo] += 1.0 - frac;
        dst[hi] += frac;
    }
    let inv_n = 1.0 / (plane.len() as f32);
    for v in dst.iter_mut() {
        *v *= inv_n;
    }
}

fn compute_soft_yuv_hist(y: &[u8], u: &[u8], v: &[u8]) -> [f32; HIST_TOTAL_BINS] {
    let mut hist = [0.0f32; HIST_TOTAL_BINS];
    accumulate_soft_hist(y, &mut hist[0..HIST_BINS_PER_CH]);
    accumulate_soft_hist(u, &mut hist[HIST_BINS_PER_CH..HIST_BINS_PER_CH * 2]);
    accumulate_soft_hist(v, &mut hist[HIST_BINS_PER_CH * 2..HIST_TOTAL_BINS]);
    hist
}

fn compute_spatial_blocks(
    y: &[u8],
    u: &[u8],
    v: &[u8],
    w: usize,
    h: usize,
) -> [f32; GRID_BLOCKS * 3] {
    let mut out = [0.0f32; GRID_BLOCKS * 3];
    let mut y_sum = [0u64; GRID_BLOCKS];
    let mut y_cnt = [0u32; GRID_BLOCKS];
    for row in 0..h {
        let by = (row * GRID_DIM / h).min(GRID_DIM - 1);
        let row_off = row * w;
        for col in 0..w {
            let bx = (col * GRID_DIM / w).min(GRID_DIM - 1);
            let bi = by * GRID_DIM + bx;
            y_sum[bi] += u64::from(y[row_off + col]);
            y_cnt[bi] += 1;
        }
    }

    let cw = (w / 2).max(1);
    let ch = (h / 2).max(1);
    let mut u_sum = [0u64; GRID_BLOCKS];
    let mut v_sum = [0u64; GRID_BLOCKS];
    let mut uv_cnt = [0u32; GRID_BLOCKS];
    for row in 0..ch {
        let by = (row * GRID_DIM / ch).min(GRID_DIM - 1);
        let row_off = row * cw;
        for col in 0..cw {
            let bx = (col * GRID_DIM / cw).min(GRID_DIM - 1);
            let bi = by * GRID_DIM + bx;
            let idx = row_off + col;
            if idx < u.len() && idx < v.len() {
                u_sum[bi] += u64::from(u[idx]);
                v_sum[bi] += u64::from(v[idx]);
                uv_cnt[bi] += 1;
            }
        }
    }

    for bi in 0..GRID_BLOCKS {
        if y_cnt[bi] > 0 {
            out[bi * 3] = (y_sum[bi] as f32) / (y_cnt[bi] as f32);
        }
        if uv_cnt[bi] > 0 {
            let c = uv_cnt[bi] as f32;
            out[bi * 3 + 1] = (u_sum[bi] as f32) / c;
            out[bi * 3 + 2] = (v_sum[bi] as f32) / c;
        }
    }
    out
}

fn hist_l1_distance(a: &[f32; HIST_TOTAL_BINS], b: &[f32; HIST_TOTAL_BINS]) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..HIST_TOTAL_BINS {
        sum += (a[i] - b[i]).abs();
    }
    sum * 0.5 / 3.0 // Normalized to [0.0 .. 1.0] across Y, U, V
}

fn blocks_l1_mean(a: &[f32; GRID_BLOCKS * 3], b: &[f32; GRID_BLOCKS * 3]) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..GRID_BLOCKS {
        let dy = (a[i * 3] - b[i * 3]).abs();
        let du = (a[i * 3 + 1] - b[i * 3 + 1]).abs();
        let dv = (a[i * 3 + 2] - b[i * 3 + 2]).abs();
        sum += dy + 0.5 * (du + dv);
    }
    sum / (GRID_BLOCKS as f32)
}

/// Extract ordered frame PTS timestamps emitted by FFmpeg's `showinfo` filter on `stderr`.
/// Uses `time_base:<num>/<den>` + integer `pts:` when present so `%g` `pts_time:` truncation
/// never drops sub-millisecond precision, falling back to `pts_time:` otherwise.
pub fn parse_showinfo_pts_times(stderr: &str) -> Vec<f64> {
    let mut pts = Vec::new();
    let mut time_base: Option<(i64, i64)> = None;
    for line in stderr.lines() {
        if !line.contains("showinfo") {
            continue;
        }
        if let Some((num, den)) = parse_rational_after(line, "time_base:")
            && num > 0
            && den > 0
        {
            time_base = Some((num, den));
        }
        let exact = time_base.and_then(|(num, den)| {
            parse_i64_after(line, "pts:")
                .filter(|&raw_pts| raw_pts >= 0)
                .map(|raw_pts| (raw_pts as f64) * (num as f64) / (den as f64))
        });
        if let Some(t) = exact.or_else(|| parse_float_after(line, "pts_time:")) {
            pts.push(t.max(0.0));
        }
    }
    pts
}

// ============================================================================
// Silence & Black-Frame Parsers
// ============================================================================

/// Convert `[exclude_start, exclude_end]` gap intervals (silence or black frames) into
/// candidate content segments spanning `[0.0 .. duration_sec]`.
fn gaps_to_content_segments(
    mut gaps: Vec<(f64, f64)>,
    duration_sec: f64,
    prefix: &str,
) -> Vec<DetectedSegment> {
    if gaps.is_empty() || duration_sec <= MIN_DETECTED_SEGMENT_SEC {
        return Vec::new();
    }
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(gaps.len());
    for (s, e) in gaps {
        let s = s.clamp(0.0, duration_sec);
        let e = e.clamp(s, duration_sec);
        if let Some(last) = merged.last_mut()
            && s <= last.1 + 0.05
        {
            last.1 = last.1.max(e);
            continue;
        }
        merged.push((s, e));
    }

    let mut out = Vec::new();
    let mut cursor = 0.0f64;
    for (gs, ge) in merged {
        if gs - cursor >= MIN_DETECTED_SEGMENT_SEC {
            let idx = out.len() + 1;
            out.push(DetectedSegment {
                start_sec: cursor,
                end_sec: gs,
                label: format!("{prefix} {idx}"),
            });
        }
        cursor = cursor.max(ge);
    }
    if duration_sec - cursor >= MIN_DETECTED_SEGMENT_SEC {
        let idx = out.len() + 1;
        out.push(DetectedSegment {
            start_sec: cursor,
            end_sec: duration_sec,
            label: format!("{prefix} {idx}"),
        });
    }
    out
}

fn parse_float_after(line: &str, needle: &str) -> Option<f64> {
    let idx = line.find(needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(*c, '.' | '-' | '+' | 'e' | 'E'))
        .collect();
    token.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_i64_after(line: &str, needle: &str) -> Option<i64> {
    let idx = line.find(needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let token: String = rest
        .chars()
        .enumerate()
        .take_while(|&(i, c)| c.is_ascii_digit() || (i == 0 && c == '-'))
        .map(|(_, c)| c)
        .collect();
    token.parse::<i64>().ok()
}

fn parse_rational_after(line: &str, needle: &str) -> Option<(i64, i64)> {
    let idx = line.find(needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '/')
        .collect();
    let (n_str, d_str) = token.split_once('/')?;
    let num = n_str.parse::<i64>().ok()?;
    let den = d_str.parse::<i64>().ok()?;
    Some((num, den))
}

pub fn parse_silencedetect_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut gaps = Vec::new();
    let mut open_start: Option<f64> = None;

    for line in stderr.lines() {
        if let Some(s) = parse_float_after(line, "silence_start:") {
            open_start = Some(s.max(0.0));
        } else if let Some(e) = parse_float_after(line, "silence_end:") {
            let start = open_start.take().unwrap_or(0.0);
            if e > start {
                gaps.push((start, e));
            }
        }
    }
    if let Some(s) = open_start
        && duration_sec > s
    {
        gaps.push((s, duration_sec));
    }

    gaps_to_content_segments(gaps, duration_sec, DetectionKind::Silence.segment_prefix())
}

pub fn parse_blackdetect_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut gaps = Vec::new();
    for line in stderr.lines() {
        if let (Some(s), Some(e)) = (
            parse_float_after(line, "black_start:"),
            parse_float_after(line, "black_end:"),
        ) && e > s
        {
            gaps.push((s.max(0.0), e));
        }
    }

    gaps_to_content_segments(
        gaps,
        duration_sec,
        DetectionKind::BlackFrames.segment_prefix(),
    )
}

pub fn parse_scene_cuts_stderr(stderr: &str, duration_sec: f64) -> Vec<DetectedSegment> {
    let mut cuts: Vec<f64> = parse_showinfo_pts_times(stderr)
        .into_iter()
        .filter(|&t| t > MIN_DETECTED_SEGMENT_SEC && t < duration_sec - MIN_DETECTED_SEGMENT_SEC)
        .collect();
    if cuts.is_empty() {
        return Vec::new();
    }
    cuts.sort_by(|a, b| a.total_cmp(b));
    cuts.dedup_by(|a, b| (*a - *b).abs() < MIN_DETECTED_SEGMENT_SEC);

    let mut out = Vec::new();
    let mut cursor = 0.0f64;
    let prefix = DetectionKind::SceneCuts.segment_prefix();
    for cut in cuts {
        if cut - cursor >= MIN_DETECTED_SEGMENT_SEC {
            let idx = out.len() + 1;
            out.push(DetectedSegment {
                start_sec: cursor,
                end_sec: cut,
                label: format!("{prefix} {idx}"),
            });
            cursor = cut;
        }
    }
    if duration_sec - cursor >= MIN_DETECTED_SEGMENT_SEC {
        let idx = out.len() + 1;
        out.push(DetectedSegment {
            start_sec: cursor,
            end_sec: duration_sec,
            label: format!("{prefix} {idx}"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_yuv420(w: usize, h: usize, y: u8, u: u8, v: u8) -> Vec<u8> {
        let y_len = w * h;
        let uv_len = y_len / 4;
        let mut buf = Vec::with_capacity(y_len + uv_len * 2);
        buf.resize(y_len, y);
        buf.resize(y_len + uv_len, u);
        buf.resize(y_len + uv_len * 2, v);
        buf
    }

    fn make_box_yuv420(w: usize, h: usize, bg_y: u8, box_y: u8, x0: usize, x1: usize) -> Vec<u8> {
        let mut buf = make_solid_yuv420(w, h, bg_y, 128, 128);
        for row in (h / 4)..(3 * h / 4) {
            for col in x0..x1.min(w) {
                buf[row * w + col] = box_y;
            }
        }
        buf
    }

    #[test]
    fn test_scaled_even_height_preserves_vertical_aspect() {
        // 1080x1350 (4:5 vertical) at width 160 -> height 200 (even)
        assert_eq!(scaled_even_height(160, 1080, 1350), 200);
        // 1920x1080 (16:9) at width 160 -> height 90 (even)
        assert_eq!(scaled_even_height(160, 1920, 1080), 90);
    }

    #[test]
    fn test_multi_signal_dark_cut_and_flash_suppression() {
        let (w, h, fps) = (64, 36, 25.0);
        let mut analyzer = StreamingSceneAnalyzer::new(w, h);
        let dark_a = make_solid_yuv420(w, h, 24, 118, 140);
        let dark_b = make_solid_yuv420(w, h, 42, 146, 112);
        let flash = make_solid_yuv420(w, h, 250, 128, 128);

        // 0..2s dark_a, 2..5s dark_b with a 1-frame white flash at 3.5s (frame 87)
        for i in 0..125 {
            if i < 50 {
                analyzer.push_frame(&dark_a);
            } else if i == 87 {
                analyzer.push_frame(&flash);
            } else {
                analyzer.push_frame(&dark_b);
            }
        }
        let pts: Vec<f64> = (0..125).map(|i| (i as f64) / fps).collect();
        let segs = analyzer.finish(&pts, fps, 5.0, &SceneDetectSettings::default(), &[]);
        assert_eq!(
            segs.len(),
            2,
            "expected 1 dark cut and 0 flash FPs, got {segs:?}"
        );
        assert!((segs[0].end_sec - 2.0).abs() < 0.15);
    }

    #[test]
    fn test_multi_signal_same_backdrop_continuity_cut() {
        let (w, h, fps) = (64, 36, 25.0);
        let mut analyzer = StreamingSceneAnalyzer::new(w, h);
        // Same gray studio background, subject shifts from left half to right half
        let left = make_box_yuv420(w, h, 100, 210, 4, 28);
        let right = make_box_yuv420(w, h, 100, 210, 36, 60);
        for i in 0..100 {
            if i < 50 {
                analyzer.push_frame(&left);
            } else {
                analyzer.push_frame(&right);
            }
        }
        let pts: Vec<f64> = (0..100).map(|i| (i as f64) / fps).collect();
        let segs = analyzer.finish(&pts, fps, 4.0, &SceneDetectSettings::default(), &[]);
        assert_eq!(
            segs.len(),
            2,
            "expected continuity cut at 2.0s, got {segs:?}"
        );
        assert!((segs[0].end_sec - 2.0).abs() < 0.15);
    }

    #[test]
    fn test_multi_signal_fade_through_black() {
        let (w, h, fps) = (64, 36, 25.0);
        let mut analyzer = StreamingSceneAnalyzer::new(w, h);
        for i in 0..125 {
            let y = if i < 40 {
                140
            } else if i < 55 {
                (140 - ((i - 40) * 9).min(132)) as u8
            } else if i < 65 {
                10
            } else if i < 80 {
                (10 + ((i - 65) * 9).min(130)) as u8
            } else {
                140
            };
            let frame = make_solid_yuv420(w, h, y, 128, 128);
            analyzer.push_frame(&frame);
        }
        let pts: Vec<f64> = (0..125).map(|i| (i as f64) / fps).collect();
        let segs = analyzer.finish(&pts, fps, 5.0, &SceneDetectSettings::default(), &[]);
        assert_eq!(segs.len(), 2, "expected fade-to-black cut, got {segs:?}");
        assert!((segs[0].end_sec - 2.4).abs() < 0.45);
    }

    #[test]
    fn test_parse_silencedetect_stderr() {
        let log = "\
[silencedetect @ 0x1] silence_start: 10.0
[silencedetect @ 0x1] silence_end: 12.5 | silence_duration: 2.5
[silencedetect @ 0x1] silence_start: 28.0
";
        let segs = parse_silencedetect_stderr(log, 30.0);
        assert_eq!(segs.len(), 2);
        assert!((segs[0].start_sec - 0.0).abs() < 1e-6);
        assert!((segs[0].end_sec - 10.0).abs() < 1e-6);
        assert!((segs[1].start_sec - 12.5).abs() < 1e-6);
        assert!((segs[1].end_sec - 28.0).abs() < 1e-6);
    }

    #[test]
    fn test_parse_blackdetect_stderr() {
        let log = "[blackdetect @ 0x2] black_start:1.5 black_end:2.5 black_duration:1.0\n";
        let segs = parse_blackdetect_stderr(log, 4.0);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].label, "Scene 1");
        assert!((segs[0].end_sec - 1.5).abs() < 1e-6);
        assert_eq!(segs[1].label, "Scene 2");
        assert!((segs[1].start_sec - 2.5).abs() < 1e-6);
    }

    #[test]
    fn test_parse_scene_cuts_stderr() {
        let log = "\
[Parsed_showinfo_1 @ 0x3] n:0 pts:48000 pts_time:2.000 pos:1234
[Parsed_showinfo_1 @ 0x3] n:1 pts:120000 pts_time:5.000 pos:5678
";
        let segs = parse_scene_cuts_stderr(log, 8.0);
        assert_eq!(segs.len(), 3);
        assert!((segs[0].end_sec - 2.0).abs() < 1e-6);
        assert!((segs[1].start_sec - 2.0).abs() < 1e-6);
        assert!((segs[1].end_sec - 5.0).abs() < 1e-6);
        assert!((segs[2].start_sec - 5.0).abs() < 1e-6);
        assert!((segs[2].end_sec - 8.0).abs() < 1e-6);
    }

    #[test]
    fn test_parse_silencedetect_scientific_notation() {
        let log = "\
[silencedetect @ 0x1] silence_start: 2.13333e-05
[silencedetect @ 0x1] silence_end: 1.5 | silence_duration: 1.5
";
        let segs = parse_silencedetect_stderr(log, 10.0);
        assert_eq!(segs.len(), 1);
        assert!((segs[0].start_sec - 1.5).abs() < 1e-6);
        assert!((segs[0].end_sec - 10.0).abs() < 1e-6);
    }

    #[test]
    fn test_build_video_detect_args_backends() {
        let cuda = build_video_detect_args("in.mp4", "blackdetect=d=0.4", DetectBackend::Cuda, 4);
        assert!(cuda.contains(&"cuda".to_string()));
        assert!(cuda.iter().any(|a| a.contains("scale_cuda=256:144")));

        let qsv = build_video_detect_args("in.mp4", "blackdetect=d=0.4", DetectBackend::Qsv, 4);
        assert!(qsv.contains(&"qsv".to_string()));
        assert!(qsv.iter().any(|a| a.contains("vpp_qsv=w=256:h=144")));

        let cpu = build_video_detect_args("in.mp4", "blackdetect=d=0.4", DetectBackend::Cpu, 3);
        assert!(cpu.contains(&"-threads".to_string()));
        assert!(cpu.contains(&"3".to_string()));
    }

    #[test]
    fn test_parse_showinfo_pts_times_uses_exact_time_base_and_fallback() {
        let log = "\
[Parsed_showinfo_0 @ 0x1] config in time_base: 1/24, frame_rate: 24/1
[Parsed_showinfo_0 @ 0x1] config out time_base: 0/0, frame_rate: 0/0
[Parsed_showinfo_0 @ 0x1] n: 239 pts:    239 pts_time:9.958333 duration:      1
[Parsed_showinfo_0 @ 0x1] n:3599 pts:   3599 pts_time:149.958 duration:      1
";
        let pts = parse_showinfo_pts_times(log);
        assert_eq!(pts.len(), 2);
        assert!((pts[0] - (239.0 / 24.0)).abs() < 1e-12);
        assert!((pts[1] - (3599.0 / 24.0)).abs() < 1e-12);

        // Fallback to pts_time when time_base or integer pts is absent
        let fallback_log = "[Parsed_showinfo_0 @ 0x1] n:0 pts_time:2.500 pos:12\n";
        assert_eq!(parse_showinfo_pts_times(fallback_log), vec![2.5]);
    }
}
