//! Generation-tagged, cancellable native in-process media probe & keyframe indexer (`rsmpeg::ffi`).
//!
//! Opens the container once via `libavformat` (zero external `ffprobe.exe` spawns), reads all
//! video/audio/subtitle stream metadata, and scans primary video keyframes with instant cancellation.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::Sender;
use rsmpeg::ffi;

use crate::core::models::{MediaGenerationId, MediaInfo, TrackInfo};
use crate::engine::WorkerMessage;
use crate::engine::av_util::{
    AvPkt, InputCtx, av_rational_to_f64, codec_name_from_id, dict_get_string, profile_name_from_id,
};

pub fn spawn_probe_worker(
    path: PathBuf,
    generation: MediaGenerationId,
    cancel: Arc<AtomicBool>,
    tx: Sender<WorkerMessage>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        let result = probe_media_cancellable(&path, &cancel).map(Arc::new);
        if !cancel.load(Ordering::Acquire) {
            let _ = tx.send(WorkerMessage::ProbeComplete { generation, result });
            egui_ctx.request_repaint();
        }
    });
}

pub fn probe_media_cancellable(path: &Path, cancel: &AtomicBool) -> Result<MediaInfo, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Probe cancelled.".to_string());
    }

    let mut input = InputCtx::open(path)?;

    let raw_dur = unsafe { (*input.ptr).duration };
    let mut duration = if raw_dur != ffi::AV_NOPTS_VALUE && raw_dur > 0 {
        (raw_dur as f64) / (ffi::AV_TIME_BASE as f64)
    } else {
        0.0
    };

    let mut tracks = Vec::new();
    let mut primary_video_idx: Option<usize> = None;
    let mut primary_video_tb = 0.0f64;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut avg_fps = 0.0f64;
    let mut r_fps = 0.0f64;
    let mut video_codec = String::new();
    let mut video_profile = String::new();

    let mut v_id = 0usize;
    let mut a_id = 0usize;
    let mut s_id = 0usize;

    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        let par = unsafe { (*st).codecpar };
        let codec_type_raw = unsafe { (*par).codec_type };
        let codec_type = if codec_type_raw == ffi::AVMEDIA_TYPE_VIDEO {
            "video"
        } else if codec_type_raw == ffi::AVMEDIA_TYPE_AUDIO {
            "audio"
        } else if codec_type_raw == ffi::AVMEDIA_TYPE_SUBTITLE {
            "subtitle"
        } else {
            continue;
        };

        let codec_id = unsafe { (*par).codec_id };
        let codec_name = codec_name_from_id(codec_id);
        let profile = profile_name_from_id(codec_id, unsafe { (*par).profile });
        let meta = unsafe { (*st).metadata };
        let language = dict_get_string(meta, "language").unwrap_or_else(|| "und".to_string());
        let title = dict_get_string(meta, "title").unwrap_or_default();
        let default = unsafe { ((*st).disposition & (ffi::AV_DISPOSITION_DEFAULT as i32)) != 0 };

        let track_id = match codec_type {
            "video" => {
                v_id += 1;
                if v_id == 1 {
                    primary_video_idx = Some(i);
                    primary_video_tb = av_rational_to_f64(unsafe { (*st).time_base });
                    width = unsafe { (*par).width.max(0) as u32 };
                    height = unsafe { (*par).height.max(0) as u32 };
                    avg_fps = av_rational_to_f64(unsafe { (*st).avg_frame_rate });
                    r_fps = av_rational_to_f64(unsafe { (*st).r_frame_rate });
                    video_codec = codec_name.clone();
                    video_profile = profile.clone();
                }
                v_id
            }
            "audio" => {
                a_id += 1;
                a_id
            }
            _ => {
                s_id += 1;
                s_id
            }
        };

        tracks.push(TrackInfo {
            stream_index: i,
            track_id,
            codec_type: codec_type.to_string(),
            codec_name,
            language,
            title,
            profile,
            default,
        });
    }

    let is_vfr = avg_fps > 0.0 && r_fps > 0.0 && (avg_fps - r_fps).abs() > 0.05;

    // Single-pass packet scan for primary video keyframes (replaces second `ffprobe` subprocess)
    let mut keyframes = Vec::new();
    let mut max_pts_sec = 0.0f64;

    if let Some(v_idx) = primary_video_idx
        && primary_video_tb > 0.0
    {
        let mut pkt = AvPkt::new()?;
        let mut seen = 0usize;
        while input.read_packet(&mut pkt)? {
            seen += 1;
            if seen.is_multiple_of(2048) && cancel.load(Ordering::Acquire) {
                return Err("Probe cancelled.".to_string());
            }
            if pkt.stream_index() as usize != v_idx {
                continue;
            }
            if let Some(pts) = pkt.pts() {
                let ts = (pts as f64) * primary_video_tb;
                if ts.is_finite() && ts >= 0.0 {
                    if ts > max_pts_sec {
                        max_pts_sec = ts;
                    }
                    if pkt.is_keyframe() {
                        keyframes.push(ts);
                    }
                }
            }
        }
        keyframes.sort_by(|a, b| a.total_cmp(b));
        keyframes.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    }

    if duration <= 0.0 && max_pts_sec > 0.0 {
        duration = max_pts_sec;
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
