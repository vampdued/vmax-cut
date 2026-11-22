//! Native in-process Rust SmartCut engine powered by FFmpeg C libraries (`rsmpeg::ffi`).
//!
//! Ported from `skeskinen/smartcut` v1.7 (MIT License) with all 7 frame-precision invariants:
//! 1. NAL-level H.264/HEVC keyframe filtering (`nal_tools.rs`).
//! 2. Hybrid HEVC open-GOP CRA/RASL recoding (primes decoder from previous GOP, re-encodes
//!    only leading pictures `PTS < CRA_PTS`, remuxes CRA + trailing packets untouched).
//! 3. Remux bitstream filters (`h264_mp4toannexb`, `hevc_mp4toannexb`, `dump_extra`).
//! 4. Parameter-set collision prevention (`sps-id=3` for H.264, x265 extradata options +
//!    `repeat-headers=1:info=0` + `hev1` codec tag for HEVC in MP4/MOV, MPEG-TS tag normalization).
//! 5. 15-frame min-heap PTS reorder buffer (`BinaryHeap<Reverse<...>>`) releasing frames only
//!    when `frame_pts <= current_dts`.
//! 6. Monotonic `PacketTimestampFixer` + `AV_PKT_FLAG_DISCARD` stripping + duration backfill.
//! 7. Exact rational (`Ratio<i64>`) timestamp arithmetic (`smart_cut_plan.rs`).
//!
//! Improvements over upstream Python SmartCut:
//! - Streams audio & subtitle packets on demand (O(1) RAM instead of buffering full audio in RAM).
//! - Clamps subtitle cue durations at cut-segment end boundaries so cues never bleed across cuts.
//! - Honors VMAX Cut track selection (`selected_track_ids`) and language priority (`lang_priority`).

use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::ffi::{CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use num_rational::Ratio;
use rsmpeg::ffi;

use crate::core::models::{ExportJobConfig, TrackInfo};
use crate::engine::av_util::{
    AvFrm, AvPkt, BsfCtx, CodecCtx, InputCtx, OutputCtx, codec_name_from_id, ff_err, is_eagain,
};
use crate::engine::export_plan::{plan_export_jobs, resolve_selected_tracks};
use crate::engine::nal_tools::{
    build_x265_params_from_extradata, get_h264_nal_unit_type, get_h265_nal_unit_type, is_annexb,
    is_leading_picture_nal_type, is_rasl_nal_type, is_safe_h264_keyframe_nal,
    is_safe_h265_keyframe_nal,
};
use crate::engine::smart_cut_plan::{
    CutSegment, NO_DTS_SENTINEL, PacketTimestampFixer, add_ratios_safe, clamp_subtitle_duration,
    make_adjusted_segment_times, make_cut_segments, pts_to_seconds, rescale_offset_ts,
    seconds_to_ticks, seconds_to_ticks_rounded, secs_to_ratio, sub_ratios_safe,
};

const BUFFERED_FRAMES_COUNT: usize = 15;

/// Min-heap wrapper for PTS-ordered decoded video frames (SmartCut invariant #5).
struct FrameHeapItem {
    pts: i64,
    seq: u64,
    frame: AvFrm,
}

impl PartialEq for FrameHeapItem {
    fn eq(&self, other: &Self) -> bool {
        self.pts == other.pts && self.seq == other.seq
    }
}
impl Eq for FrameHeapItem {}
impl PartialOrd for FrameHeapItem {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}
impl Ord for FrameHeapItem {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        // Reverse ordering so BinaryHeap acts as a min-heap on (pts, seq).
        other
            .pts
            .cmp(&self.pts)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

// ---------------------------------------------------------------------------
// Pass 1: Container GOP & RASL Scan (Zero Audio RAM Buffering)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
struct ScannedContainer {
    video_stream_idx: Option<usize>,
    video_codec_name: String,
    video_in_tb: (i64, i64),
    start_time: Ratio<i64>,
    duration: Ratio<i64>,
    gop_start_times_pts_s: Vec<Ratio<i64>>,
    gop_start_times_dts: Vec<i64>,
    gop_end_times_dts: Vec<i64>,
    gop_leading_end_dts: Vec<Option<i64>>,
    gop_has_rasl: Vec<bool>,
}

fn scan_container(
    path: &Path,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<ScannedContainer, String> {
    let mut input = InputCtx::open(path)?;

    let mut video_stream_idx = None;
    let mut video_codec_name = String::new();
    let mut video_in_tb = (1i64, 1000i64);

    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        let par = unsafe { (*st).codecpar };
        if unsafe { (*par).codec_type } == ffi::AVMEDIA_TYPE_VIDEO {
            video_stream_idx = Some(i);
            video_codec_name = codec_name_from_id(unsafe { (*par).codec_id });
            let tb = unsafe { (*st).time_base };
            video_in_tb = (tb.num as i64, tb.den as i64);
            break;
        }
    }

    let raw_start = unsafe { (*input.ptr).start_time };
    let start_time = if raw_start != ffi::AV_NOPTS_VALUE {
        pts_to_seconds(raw_start, 1, ffi::AV_TIME_BASE as i64)
    } else {
        Ratio::from_integer(0)
    };

    let raw_dur = unsafe { (*input.ptr).duration };
    let manual_duration_calc = raw_dur == ffi::AV_NOPTS_VALUE || raw_dur <= 0;
    let mut duration = if !manual_duration_calc {
        pts_to_seconds(raw_dur, 1, ffi::AV_TIME_BASE as i64)
    } else {
        Ratio::from_integer(0)
    };

    let is_h264 = video_codec_name == "h264";
    let is_h265 = video_codec_name == "hevc" || video_codec_name == "h265";

    let mut video_frame_pts: Vec<i64> = Vec::new();
    let mut video_keyframe_indices: Vec<usize> = Vec::new();
    let mut gop_start_times_dts: Vec<i64> = Vec::new();
    let mut gop_end_times_dts: Vec<i64> = Vec::new();
    let mut gop_leading_end_dts: Vec<Option<i64>> = Vec::new();
    let mut gop_has_rasl: Vec<bool> = Vec::new();

    let mut first_keyframe = true;
    let mut last_seen_video_dts: Option<i64> = None;
    let mut tracking_leading_in_cra = false;
    let mut current_gop_has_leading = false;
    let mut current_gop_has_rasl = false;
    let mut max_end_pts_by_stream: HashMap<i32, i64> = HashMap::new();

    let mut pkt = AvPkt::new()?;
    let mut pkt_count = 0usize;

    while input.read_packet(&mut pkt)? {
        pkt_count += 1;
        if pkt_count % 2048 == 0 && cancel.load(Ordering::Acquire) {
            return Err("Export cancelled by user.".to_string());
        }

        let Some(pts) = pkt.pts() else {
            continue;
        };

        if manual_duration_calc && pkt.duration() > 0 {
            let end_pts = pts.saturating_add(pkt.duration());
            let entry = max_end_pts_by_stream
                .entry(pkt.stream_index())
                .or_insert(end_pts);
            if end_pts > *entry {
                *entry = end_pts;
            }
        }

        if let Some(v_idx) = video_stream_idx
            && pkt.stream_index() as usize == v_idx
        {
            if pkt.is_keyframe() {
                let nal_type = if is_h265 {
                    get_h265_nal_unit_type(pkt.data())
                } else if is_h264 {
                    get_h264_nal_unit_type(pkt.data())
                } else {
                    None
                };

                let is_safe = if first_keyframe {
                    first_keyframe = false;
                    true
                } else if is_h265 {
                    is_safe_h265_keyframe_nal(nal_type)
                } else if is_h264 {
                    is_safe_h264_keyframe_nal(nal_type)
                } else {
                    true
                };

                if is_safe {
                    if tracking_leading_in_cra {
                        gop_leading_end_dts.push(if current_gop_has_leading {
                            last_seen_video_dts
                        } else {
                            None
                        });
                        gop_has_rasl.push(current_gop_has_rasl);
                    }

                    video_keyframe_indices.push(video_frame_pts.len());
                    let dts = pkt.dts().unwrap_or(NO_DTS_SENTINEL);
                    gop_start_times_dts.push(dts);

                    if let Some(prev_dts) = last_seen_video_dts {
                        gop_end_times_dts.push(prev_dts);
                    }

                    if is_h265 && nal_type == Some(21) {
                        tracking_leading_in_cra = true;
                        current_gop_has_leading = false;
                        current_gop_has_rasl = false;
                    } else {
                        tracking_leading_in_cra = false;
                        current_gop_has_leading = false;
                        current_gop_has_rasl = false;
                        gop_leading_end_dts.push(None);
                        gop_has_rasl.push(false);
                    }
                }
            } else if tracking_leading_in_cra && is_h265 {
                let nal_type = get_h265_nal_unit_type(pkt.data());
                if is_leading_picture_nal_type(nal_type) {
                    current_gop_has_leading = true;
                    if is_rasl_nal_type(nal_type) {
                        current_gop_has_rasl = true;
                    }
                } else {
                    if current_gop_has_leading {
                        gop_leading_end_dts.push(Some(pkt.dts().unwrap_or(NO_DTS_SENTINEL)));
                    } else {
                        gop_leading_end_dts.push(None);
                    }
                    gop_has_rasl.push(current_gop_has_rasl);
                    tracking_leading_in_cra = false;
                }
            }

            last_seen_video_dts = Some(pkt.dts().unwrap_or(pts));
            video_frame_pts.push(pts);
        }
    }

    if manual_duration_calc {
        for (st_idx, max_pts) in max_end_pts_by_stream {
            if st_idx >= 0 && (st_idx as usize) < input.nb_streams() {
                let st = unsafe { input.stream(st_idx as usize) };
                let tb = unsafe { (*st).time_base };
                if tb.den > 0 {
                    let st_dur = pts_to_seconds(max_pts, tb.num as i64, tb.den as i64);
                    if st_dur > duration {
                        duration = st_dur;
                    }
                }
            }
        }
    }

    if video_stream_idx.is_some() {
        if tracking_leading_in_cra {
            gop_leading_end_dts.push(if current_gop_has_leading {
                last_seen_video_dts
            } else {
                None
            });
            gop_has_rasl.push(current_gop_has_rasl);
        }
        if gop_end_times_dts.len() < gop_start_times_dts.len() {
            gop_end_times_dts.push(last_seen_video_dts.unwrap_or(NO_DTS_SENTINEL));
        }
    }

    // Sort video PTS values so each GOP's start PTS is the smallest presentation timestamp in that GOP
    // (critical for B-frames / open-GOP CRA leading pictures!).
    let mut gop_start_times_pts_s = Vec::with_capacity(video_keyframe_indices.len());
    if !video_frame_pts.is_empty() {
        video_frame_pts.sort_unstable();
        for &kf_idx in &video_keyframe_indices {
            let clamped = kf_idx.min(video_frame_pts.len() - 1);
            gop_start_times_pts_s.push(pts_to_seconds(
                video_frame_pts[clamped],
                video_in_tb.0,
                video_in_tb.1,
            ));
        }
    }

    on_progress(
        0.15,
        format!(
            "Indexed {} GOPs for Smart Cut...",
            gop_start_times_dts.len()
        ),
    );

    Ok(ScannedContainer {
        video_stream_idx,
        video_codec_name,
        video_in_tb,
        start_time,
        duration,
        gop_start_times_pts_s,
        gop_start_times_dts,
        gop_end_times_dts,
        gop_leading_end_dts,
        gop_has_rasl,
    })
}

// ---------------------------------------------------------------------------
// VideoCutter: Remux + Edge Recode + Hybrid HEVC CRA/RASL
// ---------------------------------------------------------------------------

struct VideoCutter {
    input: InputCtx,
    in_stream_idx: usize,
    out_stream_idx: usize,
    in_tb: (i64, i64),
    out_tb: (i64, i64),
    codec_name: String,
    crf: u8,
    decoder: CodecCtx,
    encoder: Option<CodecCtx>,
    encoder_inited: bool,
    encoding_options: Vec<(String, String)>,
    enc_last_pts: i64,
    bsf: BsfCtx,
    saved_pkt: Option<AvPkt>,
    frame_buffer: BinaryHeap<FrameHeapItem>,
    frame_seq: u64,
    frame_buffer_gop_dts: i64,
    last_fetch_end_dts: Option<i64>,
    ts_fixer: PacketTimestampFixer,
    segment_start_in_output: Ratio<i64>,
    last_remuxed_gop_index: Option<usize>,
    is_first_remuxed_segment: bool,
    // Copied metadata from output stream for lazy encoder init
    enc_width: i32,
    enc_height: i32,
    enc_pix_fmt: ffi::AVPixelFormat,
    enc_sar: ffi::AVRational,
    enc_rate: ffi::AVRational,
    enc_bit_rate: i64,
    enc_codec_tag: u32,
    enc_color_primaries: ffi::AVColorPrimaries,
    enc_color_trc: ffi::AVColorTransferCharacteristic,
    enc_color_space: ffi::AVColorSpace,
    enc_color_range: ffi::AVColorRange,
    in_profile: i32,
    in_codec_id: ffi::AVCodecID,
    in_extradata: Vec<u8>,
}

impl VideoCutter {
    fn new(
        path: &Path,
        in_stream_idx: usize,
        out_ctx: &mut OutputCtx,
        crf: u8,
    ) -> Result<Self, String> {
        let input = InputCtx::open(path)?;
        let in_st = unsafe { input.stream(in_stream_idx) };
        let in_par = unsafe { (*in_st).codecpar };
        let in_codec_id = unsafe { (*in_par).codec_id };
        let orig_codec_name = codec_name_from_id(in_codec_id);
        let mapped_codec_name = match orig_codec_name.as_str() {
            "libdav1d" => "libaom-av1".to_string(),
            _ => orig_codec_name.clone(),
        };

        let out_stream_idx = out_ctx.new_stream_from_template(in_st, None)?;
        let out_st = unsafe { out_ctx.stream(out_stream_idx) };

        let in_extradata = unsafe {
            if (*in_par).extradata.is_null() || (*in_par).extradata_size <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts((*in_par).extradata, (*in_par).extradata_size as usize)
                    .to_vec()
            }
        };

        // Select remux bitstream filter (SmartCut invariant #3)
        let bsf_name =
            if orig_codec_name == "h264" && !in_extradata.is_empty() && !is_annexb(&in_extradata) {
                "h264_mp4toannexb"
            } else if (orig_codec_name == "hevc" || orig_codec_name == "h265")
                && !in_extradata.is_empty()
                && !is_annexb(&in_extradata)
            {
                "hevc_mp4toannexb"
            } else if matches!(
                orig_codec_name.as_str(),
                "mpeg4" | "msmpeg4v3" | "msmpeg4v2" | "msmpeg4v1"
            ) {
                "dump_extra"
            } else {
                "null"
            };

        let in_tb_av = unsafe { (*in_st).time_base };
        let bsf = BsfCtx::new(bsf_name, in_par, in_tb_av)?;
        if bsf_name != "null" {
            bsf.copy_par_out_to(unsafe { (*out_st).codecpar })?;
        }

        // Normalize output codec tag for MP4/MOV/MKV compatibility (SmartCut invariant #4)
        normalize_output_codec_tag(out_st, out_ctx, in_par, &orig_codec_name);

        // Open video decoder with frame-level multithreading
        let dec = unsafe { ffi::avcodec_find_decoder(in_codec_id) };
        if dec.is_null() {
            return Err(format!(
                "No FFmpeg decoder found for codec '{orig_codec_name}'."
            ));
        }
        let mut decoder = CodecCtx::alloc(dec)?;
        let par_ret = unsafe { ffi::avcodec_parameters_to_context(decoder.ptr, in_par) };
        if par_ret < 0 {
            return Err(ff_err(par_ret, "Failed to copy video decoder params"));
        }
        unsafe {
            (*decoder.ptr).thread_type = ffi::FF_THREAD_FRAME as i32;
            (*decoder.ptr).pkt_timebase = in_tb_av;
        }
        decoder.open(dec, &[])?;

        let guessed_rate = unsafe { ffi::av_guess_frame_rate(input.ptr, in_st, ptr::null_mut()) };
        let out_par = unsafe { (*out_st).codecpar };

        Ok(Self {
            input,
            in_stream_idx,
            out_stream_idx,
            in_tb: (in_tb_av.num as i64, in_tb_av.den as i64),
            // out_tb is finalized after write_header() because muxers (e.g. MP4/MKV) may update stream time_base
            out_tb: (in_tb_av.num as i64, in_tb_av.den as i64),
            codec_name: mapped_codec_name,
            crf,
            decoder,
            encoder: None,
            encoder_inited: false,
            encoding_options: Vec::new(),
            enc_last_pts: -1,
            bsf,
            saved_pkt: None,
            frame_buffer: BinaryHeap::new(),
            frame_seq: 0,
            frame_buffer_gop_dts: -1,
            last_fetch_end_dts: None,
            ts_fixer: PacketTimestampFixer::default(),
            segment_start_in_output: Ratio::from_integer(0),
            last_remuxed_gop_index: None,
            is_first_remuxed_segment: true,
            enc_width: unsafe { (*out_par).width },
            enc_height: unsafe { (*out_par).height },
            enc_pix_fmt: unsafe {
                std::mem::transmute::<i32, ffi::AVPixelFormat>((*out_par).format)
            },
            enc_sar: unsafe { (*out_par).sample_aspect_ratio },
            enc_rate: guessed_rate,
            enc_bit_rate: unsafe { (*out_par).bit_rate },
            enc_codec_tag: unsafe { (*out_par).codec_tag },
            enc_color_primaries: unsafe { (*out_par).color_primaries },
            enc_color_trc: unsafe { (*out_par).color_trc },
            enc_color_space: unsafe { (*out_par).color_space },
            enc_color_range: unsafe { (*out_par).color_range },
            in_profile: unsafe { (*in_par).profile },
            in_codec_id,
            in_extradata,
        })
    }

    fn sync_output_time_base(&mut self, out_ctx: &OutputCtx) {
        let out_st = unsafe { out_ctx.stream(self.out_stream_idx) };
        let tb = unsafe { (*out_st).time_base };
        if tb.num > 0 && tb.den > 0 {
            self.out_tb = (tb.num as i64, tb.den as i64);
        }
    }

    fn init_encoder_options(&mut self) -> Result<(), String> {
        if self.encoder_inited {
            return Ok(());
        }
        self.encoder_inited = true;

        let mut profile_opt: Option<String> = unsafe {
            let p = ffi::avcodec_profile_name(self.in_codec_id, self.in_profile);
            if p.is_null() {
                None
            } else {
                Some(CStr::from_ptr(p).to_string_lossy().into_owned())
            }
        };

        if self.codec_name.contains("av1") {
            self.codec_name = "av1".to_string();
            profile_opt = None;
        }
        if self.codec_name == "vp9" {
            if let Some(ref prof) = profile_opt {
                if let Some(last_ch) = prof.chars().last()
                    && let Some(d) = last_ch.to_digit(10)
                {
                    if d > 1 {
                        return Err(
                            "VP9 Profile 2 and Profile 3 are not supported by Smart Cut. Use Lossless Copy or Re-encode."
                                .to_string(),
                        );
                    }
                    profile_opt = Some(d.to_string());
                }
            }
        } else if let Some(ref prof) = profile_opt {
            if prof.contains("Baseline") {
                profile_opt = Some("baseline".to_string());
            } else if prof.contains("High 4:4:4") {
                profile_opt = Some("high444".to_string());
            } else if prof.contains("Rext") || prof.contains("Simple") {
                profile_opt = None;
            } else {
                profile_opt = Some(prof.to_ascii_lowercase().replace([':', ' '], ""));
            }
        }

        let mut crf_val = self.crf as i32;
        if matches!(self.codec_name.as_str(), "hevc" | "h265" | "av1" | "vp9") {
            crf_val = (crf_val + 4).min(51);
        }

        let mut opts = vec![("crf".to_string(), crf_val.to_string())];
        if let Some(prof) = profile_opt {
            opts.push(("profile".to_string(), prof));
        }

        if self.codec_name == "h264" {
            // Avoid SPS ID collisions with remuxed GOPs (SmartCut invariant #4)
            opts.push(("x264-params".to_string(), "sps-id=3".to_string()));
        } else if self.codec_name == "hevc" || self.codec_name == "h265" {
            let x265_params = build_x265_params_from_extradata(
                if self.in_extradata.is_empty() {
                    None
                } else {
                    Some(&self.in_extradata)
                },
                false,
            );
            opts.push(("x265-params".to_string(), x265_params));
        }

        self.encoding_options = opts;
        Ok(())
    }

    fn ensure_encoder(&mut self) -> Result<(), String> {
        if self.encoder.is_some() {
            return Ok(());
        }
        self.init_encoder_options()?;

        let enc = find_video_encoder(&self.codec_name, self.in_codec_id)?;
        let mut ctx = CodecCtx::alloc(enc)?;
        unsafe {
            (*ctx.ptr).width = self.enc_width;
            (*ctx.ptr).height = self.enc_height;
            (*ctx.ptr).pix_fmt = self.enc_pix_fmt;
            if self.enc_sar.num > 0 && self.enc_sar.den > 0 {
                (*ctx.ptr).sample_aspect_ratio = self.enc_sar;
            }
            if self.enc_rate.num > 0 && self.enc_rate.den > 0 {
                (*ctx.ptr).framerate = self.enc_rate;
            }
            if self.codec_name == "mpeg2video" && self.enc_rate.num > 0 && self.enc_rate.den > 0 {
                (*ctx.ptr).time_base = ffi::AVRational {
                    num: self.enc_rate.den,
                    den: self.enc_rate.num,
                };
            } else {
                (*ctx.ptr).time_base = ffi::AVRational {
                    num: self.out_tb.0 as i32,
                    den: self.out_tb.1 as i32,
                };
            }
            if self.enc_bit_rate > 0 {
                (*ctx.ptr).bit_rate = self.enc_bit_rate;
            }
            (*ctx.ptr).codec_tag = self.enc_codec_tag;
            (*ctx.ptr).color_primaries = self.enc_color_primaries;
            (*ctx.ptr).color_trc = self.enc_color_trc;
            (*ctx.ptr).colorspace = self.enc_color_space;
            (*ctx.ptr).color_range = self.enc_color_range;
            (*ctx.ptr).thread_type = ffi::FF_THREAD_FRAME as i32;
        }

        let opt_refs: Vec<(&str, &str)> = self
            .encoding_options
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        ctx.open(enc, &opt_refs)?;

        self.enc_last_pts = -1;
        self.encoder = Some(ctx);
        Ok(())
    }

    fn encode_frame(&mut self, mut frame: AvFrm) -> Result<Vec<AvPkt>, String> {
        frame = self.scale_frame_if_needed(frame)?;
        let enc = self
            .encoder
            .as_mut()
            .ok_or_else(|| "Encoder not initialized.".to_string())?;
        let mut out = Vec::new();
        let send_ret = unsafe { ffi::avcodec_send_frame(enc.ptr, frame.ptr) };
        if is_eagain(send_ret) {
            out.extend(drain_encoder_packets(enc)?);
            let send_ret2 = unsafe { ffi::avcodec_send_frame(enc.ptr, frame.ptr) };
            if send_ret2 < 0 {
                return Err(ff_err(send_ret2, "avcodec_send_frame failed after drain"));
            }
        } else if send_ret < 0 {
            return Err(ff_err(send_ret, "avcodec_send_frame failed"));
        }
        out.extend(drain_encoder_packets(enc)?);
        Ok(out)
    }

    fn flush_encoder(&mut self) -> Result<Vec<AvPkt>, String> {
        let Some(mut enc) = self.encoder.take() else {
            return Ok(Vec::new());
        };
        let send_ret = unsafe { ffi::avcodec_send_frame(enc.ptr, ptr::null()) };
        if send_ret < 0 && send_ret != ffi::AVERROR_EOF {
            return Err(ff_err(send_ret, "avcodec_send_frame (flush) failed"));
        }
        let mut pkts = drain_encoder_packets(&mut enc)?;
        if self.codec_name == "mpeg2video" {
            let enc_tb = unsafe { (*enc.ptr).time_base };
            let out_tb = ffi::AVRational {
                num: self.out_tb.0 as i32,
                den: self.out_tb.1 as i32,
            };
            for p in &mut pkts {
                unsafe { ffi::av_packet_rescale_ts(p.ptr, enc_tb, out_tb) };
            }
        }
        Ok(pkts)
    }

    fn scale_frame_if_needed(&self, frame: AvFrm) -> Result<AvFrm, String> {
        let Some(ref enc) = self.encoder else {
            return Ok(frame);
        };
        let dst_w = unsafe { (*enc.ptr).width };
        let dst_h = unsafe { (*enc.ptr).height };
        let dst_fmt = unsafe { (*enc.ptr).pix_fmt };
        let src_w = frame.width();
        let src_h = frame.height();
        let src_fmt =
            unsafe { std::mem::transmute::<i32, ffi::AVPixelFormat>((*frame.ptr).format) };
        if src_w == dst_w && src_h == dst_h && src_fmt == dst_fmt {
            return Ok(frame);
        }

        let sws = unsafe {
            ffi::sws_getContext(
                src_w,
                src_h,
                src_fmt,
                dst_w,
                dst_h,
                dst_fmt,
                ffi::SWS_BILINEAR as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if sws.is_null() {
            return Err("sws_getContext failed when scaling boundary frame.".to_string());
        }

        let dst = AvFrm::new()?;
        unsafe {
            (*dst.ptr).format = dst_fmt as i32;
            (*dst.ptr).width = dst_w;
            (*dst.ptr).height = dst_h;
            (*dst.ptr).pts = (*frame.ptr).pts;
            (*dst.ptr).pict_type = (*frame.ptr).pict_type;
            let buf_ret = ffi::av_frame_get_buffer(dst.ptr, 0);
            if buf_ret < 0 {
                ffi::sws_freeContext(sws);
                return Err(ff_err(buf_ret, "av_frame_get_buffer failed"));
            }
            ffi::sws_scale(
                sws,
                (*frame.ptr).data.as_ptr() as *const *const u8,
                (*frame.ptr).linesize.as_ptr(),
                0,
                src_h,
                (*dst.ptr).data.as_mut_ptr(),
                (*dst.ptr).linesize.as_mut_ptr(),
            );
            ffi::sws_freeContext(sws);
        }
        Ok(dst)
    }

    fn should_hybrid_recode_cra(&self, s: &CutSegment, scanned: &ScannedContainer) -> bool {
        if s.gop_index >= scanned.gop_has_rasl.len() || !scanned.gop_has_rasl[s.gop_index] {
            return false;
        }
        (self.is_first_remuxed_segment && s.gop_index > 0)
            || self
                .last_remuxed_gop_index
                .is_some_and(|prev| s.gop_index > prev + 1)
    }

    fn process_segment(
        &mut self,
        s: &CutSegment,
        scanned: &ScannedContainer,
    ) -> Result<Vec<AvPkt>, String> {
        let mut packets = if s.require_recode {
            self.recode_segment(s, scanned)?
        } else if self.should_hybrid_recode_cra(s, scanned) {
            let pkts = self.hybrid_recode_cra_segment(s, scanned)?;
            self.last_remuxed_gop_index = Some(s.gop_index);
            self.is_first_remuxed_segment = false;
            pkts
        } else {
            let mut pkts = self.flush_encoder()?;
            pkts.extend(self.remux_segment(s)?);
            self.last_remuxed_gop_index = Some(s.gop_index);
            self.is_first_remuxed_segment = false;
            pkts
        };

        let seg_dur = sub_ratios_safe(s.end_time, s.start_time);
        self.segment_start_in_output = add_ratios_safe(self.segment_start_in_output, seg_dur);

        for pkt in &mut packets {
            self.fix_packet(pkt);
        }
        Ok(packets)
    }

    fn finish(&mut self) -> Result<Vec<AvPkt>, String> {
        let mut packets = self.flush_encoder()?;
        for pkt in &mut packets {
            self.fix_packet(pkt);
        }
        Ok(packets)
    }

    fn fix_packet(&mut self, pkt: &mut AvPkt) {
        pkt.set_stream_index(self.out_stream_idx as i32);
        let (new_pts, new_dts, new_dur) = self.ts_fixer.fix(pkt.pts(), pkt.dts(), pkt.duration());
        pkt.set_pts(new_pts);
        pkt.set_dts(Some(new_dts));
        pkt.set_duration(new_dur);
    }

    fn remux_segment(&mut self, s: &CutSegment) -> Result<Vec<AvPkt>, String> {
        let mut out = Vec::new();
        let seg_start_pts = seconds_to_ticks(s.start_time, self.in_tb.0, self.in_tb.1);
        let raw_pkts = self.fetch_packets(s.gop_start_dts, s.gop_end_dts)?;

        for mut pkt in raw_pkts {
            let orig_pts = pkt.pts().unwrap_or(0);
            let new_pts = rescale_offset_ts(
                orig_pts,
                seg_start_pts,
                self.in_tb,
                self.out_tb,
                self.segment_start_in_output,
            );
            pkt.set_pts(Some(new_pts));
            if let Some(orig_dts) = pkt.dts() {
                let new_dts = rescale_offset_ts(
                    orig_dts,
                    seg_start_pts,
                    self.in_tb,
                    self.out_tb,
                    self.segment_start_in_output,
                );
                pkt.set_dts(Some(new_dts));
            }
            if pkt.duration() > 0 && self.in_tb != self.out_tb {
                let dur_sec = pts_to_seconds(pkt.duration(), self.in_tb.0, self.in_tb.1);
                pkt.set_duration(seconds_to_ticks(dur_sec, self.out_tb.0, self.out_tb.1).max(1));
            }
            out.extend(self.bsf.filter_packet(Some(pkt))?);
        }
        out.extend(self.bsf.filter_packet(None)?);
        self.bsf.flush();
        Ok(out)
    }

    fn recode_segment(
        &mut self,
        s: &CutSegment,
        scanned: &ScannedContainer,
    ) -> Result<Vec<AvPkt>, String> {
        self.ensure_encoder()?;
        let decoder_priming_dts = if s.gop_index > 0
            && s.gop_index < scanned.gop_has_rasl.len()
            && scanned.gop_has_rasl[s.gop_index]
        {
            Some(scanned.gop_start_times_dts[s.gop_index - 1])
        } else {
            None
        };

        let frames = self.fetch_frames(
            s.gop_start_dts,
            s.gop_end_dts,
            s.end_time,
            decoder_priming_dts,
            None,
        )?;

        let enc_tb = if self.codec_name == "mpeg2video" {
            let tb = unsafe { (*self.encoder.as_ref().unwrap().ptr).time_base };
            (tb.num as i64, tb.den as i64)
        } else {
            self.out_tb
        };
        let seg_start_pts = seconds_to_ticks(s.start_time, self.in_tb.0, self.in_tb.1);

        let mut out = Vec::new();
        for mut frame in frames {
            let Some(f_pts) = frame.pts() else {
                continue;
            };
            let f_sec = pts_to_seconds(f_pts, self.in_tb.0, self.in_tb.1);
            if f_sec < s.start_time {
                continue;
            }
            if f_sec >= s.end_time {
                break;
            }

            let mut out_pts = rescale_offset_ts(
                f_pts,
                seg_start_pts,
                self.in_tb,
                enc_tb,
                self.segment_start_in_output,
            );
            if out_pts <= self.enc_last_pts {
                out_pts = self.enc_last_pts + 1;
            }
            self.enc_last_pts = out_pts;
            frame.set_pts(out_pts);
            frame.set_pict_type_none();
            out.extend(self.encode_frame(frame)?);
        }

        if self.codec_name == "mpeg2video" {
            let enc_tb_av = ffi::AVRational {
                num: enc_tb.0 as i32,
                den: enc_tb.1 as i32,
            };
            let out_tb_av = ffi::AVRational {
                num: self.out_tb.0 as i32,
                den: self.out_tb.1 as i32,
            };
            for p in &mut out {
                unsafe { ffi::av_packet_rescale_ts(p.ptr, enc_tb_av, out_tb_av) };
            }
        }
        Ok(out)
    }

    fn hybrid_recode_cra_segment(
        &mut self,
        s: &CutSegment,
        scanned: &ScannedContainer,
    ) -> Result<Vec<AvPkt>, String> {
        let Some(leading_end_dts) = scanned.gop_leading_end_dts[s.gop_index] else {
            return self.remux_segment(s);
        };
        self.ensure_encoder()?;

        let seg_start_pts = seconds_to_ticks(s.start_time, self.in_tb.0, self.in_tb.1);
        let decoder_priming_dts =
            (s.gop_index > 0).then(|| scanned.gop_start_times_dts[s.gop_index - 1]);

        let mut collected_packets: Vec<AvPkt> = Vec::new();
        let all_frames = self.fetch_frames(
            s.gop_start_dts,
            leading_end_dts,
            s.end_time,
            decoder_priming_dts,
            Some(&mut collected_packets),
        )?;

        let Some(cra_pts) = collected_packets.first().and_then(|p| p.pts()) else {
            return self.recode_segment(s, scanned);
        };

        let gop_start_time = scanned.gop_start_times_pts_s[s.gop_index];
        let mut leading_frames: Vec<AvFrm> = all_frames
            .into_iter()
            .filter(|f| {
                f.pts().is_some_and(|p| {
                    pts_to_seconds(p, self.in_tb.0, self.in_tb.1) >= gop_start_time && p < cra_pts
                })
            })
            .collect();
        leading_frames.sort_by_key(|f| f.pts().unwrap_or(0));

        let mut result_packets = Vec::new();
        for mut frame in leading_frames {
            let f_pts = frame.pts().unwrap_or(0);
            let mut out_pts = rescale_offset_ts(
                f_pts,
                seg_start_pts,
                self.in_tb,
                self.out_tb,
                self.segment_start_in_output,
            );
            if out_pts <= self.enc_last_pts {
                out_pts = self.enc_last_pts + 1;
            }
            self.enc_last_pts = out_pts;
            frame.set_pts(out_pts);
            frame.set_pict_type_none();
            result_packets.extend(self.encode_frame(frame)?);
        }
        result_packets.extend(self.flush_encoder()?);

        for p in &mut result_packets {
            if p.dts().is_none_or(|d| d > 1_000_000_000_000) {
                p.set_dts(p.pts());
            }
        }

        // Remux CRA + trailing packets untouched
        let mut remux_pkts = collected_packets;
        remux_pkts.extend(self.fetch_packets(leading_end_dts, s.gop_end_dts)?);
        for mut pkt in remux_pkts {
            let orig_pts = pkt.pts().unwrap_or(0);
            let new_pts = rescale_offset_ts(
                orig_pts,
                seg_start_pts,
                self.in_tb,
                self.out_tb,
                self.segment_start_in_output,
            );
            pkt.set_pts(Some(new_pts));
            if let Some(orig_dts) = pkt.dts() {
                let new_dts = rescale_offset_ts(
                    orig_dts,
                    seg_start_pts,
                    self.in_tb,
                    self.out_tb,
                    self.segment_start_in_output,
                );
                pkt.set_dts(Some(new_dts));
            }
            result_packets.extend(self.bsf.filter_packet(Some(pkt))?);
        }
        result_packets.extend(self.bsf.filter_packet(None)?);
        self.bsf.flush();
        Ok(result_packets)
    }

    fn fetch_packets(&mut self, target_dts: i64, end_dts: i64) -> Result<Vec<AvPkt>, String> {
        let mut out = Vec::new();
        if let Some(saved) = self.saved_pkt.take() {
            let saved_dts = saved.dts().unwrap_or(NO_DTS_SENTINEL);
            if saved_dts >= target_dts {
                if saved_dts <= end_dts {
                    out.push(saved);
                } else {
                    self.saved_pkt = Some(saved);
                    return Ok(out);
                }
            }
        }

        let mut pkt = AvPkt::new()?;
        while self.input.read_packet(&mut pkt)? {
            if pkt.stream_index() as usize != self.in_stream_idx {
                continue;
            }
            let in_dts = pkt.dts().unwrap_or(NO_DTS_SENTINEL);
            if pkt.pts().is_none() || in_dts < target_dts {
                let diff_sec = pts_to_seconds(
                    target_dts.saturating_sub(in_dts),
                    self.in_tb.0,
                    self.in_tb.1,
                );
                if in_dts > 0 && diff_sec > Ratio::from_integer(120) {
                    let back_ticks =
                        seconds_to_ticks(Ratio::from_integer(30), self.in_tb.0, self.in_tb.1);
                    let seek_ts = target_dts.saturating_sub(back_ticks);
                    let _ = self.input.seek_stream(self.in_stream_idx as i32, seek_ts);
                    self.saved_pkt = None;
                }
                continue;
            }
            if in_dts > end_dts {
                self.saved_pkt = Some(pkt.clone_clean()?);
                return Ok(out);
            }
            out.push(pkt.clone_clean()?);
        }
        Ok(out)
    }

    fn fetch_frames(
        &mut self,
        gop_start_dts: i64,
        gop_end_dts: i64,
        end_time: Ratio<i64>,
        decoder_priming_dts: Option<i64>,
        mut collect_packets: Option<&mut Vec<AvPkt>>,
    ) -> Result<Vec<AvFrm>, String> {
        let continuous = self
            .last_fetch_end_dts
            .is_some_and(|prev| prev == gop_end_dts || prev == gop_start_dts);
        self.last_fetch_end_dts = Some(gop_end_dts);

        let start_dts = if continuous {
            gop_start_dts
        } else {
            decoder_priming_dts.unwrap_or(gop_start_dts)
        };

        if self.frame_buffer_gop_dts != gop_start_dts && !continuous {
            self.frame_buffer.clear();
            self.frame_buffer_gop_dts = gop_start_dts;
            self.decoder.flush_buffers();
        }

        if start_dts < gop_start_dts && !continuous {
            self.decoder.flush_buffers();
            self.frame_buffer.clear();
            let _ = self.input.seek_stream(self.in_stream_idx as i32, start_dts);
            self.saved_pkt = None;
        }

        let pkts = self.fetch_packets(start_dts, gop_end_dts)?;
        let mut yielded = Vec::new();
        let mut current_dts = gop_start_dts;
        let is_hevc = self.codec_name == "hevc" || self.codec_name == "h265";

        for pkt in pkts {
            current_dts = pkt.dts().unwrap_or(current_dts);

            if let Some(ref mut collector) = collect_packets {
                let p_dts = pkt.dts().unwrap_or(current_dts);
                let mut should_collect = p_dts >= gop_start_dts;
                if should_collect && is_hevc {
                    let nal_type = get_h265_nal_unit_type(pkt.data());
                    if is_leading_picture_nal_type(nal_type) {
                        should_collect = false;
                    }
                }
                if should_collect {
                    collector.push(pkt.clone_clean()?);
                }
            }

            let send_ret = unsafe { ffi::avcodec_send_packet(self.decoder.ptr, pkt.ptr) };
            if send_ret < 0 && !is_eagain(send_ret) && send_ret != ffi::AVERROR_EOF {
                // Skip corrupt/priming packet errors gracefully like PyAV
                continue;
            }
            loop {
                let frm = AvFrm::new()?;
                let r = unsafe { ffi::avcodec_receive_frame(self.decoder.ptr, frm.ptr) };
                if is_eagain(r) || r == ffi::AVERROR_EOF {
                    break;
                }
                if r < 0 {
                    break;
                }
                let f_pts = frm.pts().unwrap_or(-1);
                self.frame_seq += 1;
                self.frame_buffer.push(FrameHeapItem {
                    pts: f_pts,
                    seq: self.frame_seq,
                    frame: frm,
                });
            }

            // Release safe frames (SmartCut invariant #5: 15-frame min-heap reorder buffer)
            while self.frame_buffer.len() > BUFFERED_FRAMES_COUNT {
                let Some(top) = self.frame_buffer.peek() else {
                    break;
                };
                if top.pts <= current_dts {
                    let f_sec = pts_to_seconds(top.pts, self.in_tb.0, self.in_tb.1);
                    if f_sec < end_time {
                        if let Some(item) = self.frame_buffer.pop() {
                            yielded.push(item.frame);
                        }
                    } else {
                        return Ok(yielded);
                    }
                } else {
                    break;
                }
            }
        }

        // Flush decoder at end of GOP
        let _ = unsafe { ffi::avcodec_send_packet(self.decoder.ptr, ptr::null()) };
        loop {
            let frm = AvFrm::new()?;
            let r = unsafe { ffi::avcodec_receive_frame(self.decoder.ptr, frm.ptr) };
            if is_eagain(r) || r == ffi::AVERROR_EOF || r < 0 {
                break;
            }
            let f_pts = frm.pts().unwrap_or(-1);
            self.frame_seq += 1;
            self.frame_buffer.push(FrameHeapItem {
                pts: f_pts,
                seq: self.frame_seq,
                frame: frm,
            });
        }
        // Reset decoder after EOF flush so next GOP can decode cleanly
        self.decoder.flush_buffers();

        while let Some(top) = self.frame_buffer.peek() {
            let f_sec = pts_to_seconds(top.pts, self.in_tb.0, self.in_tb.1);
            if f_sec < end_time {
                if let Some(item) = self.frame_buffer.pop() {
                    yielded.push(item.frame);
                }
            } else {
                break;
            }
        }

        Ok(yielded)
    }
}

fn find_video_encoder(
    codec_name: &str,
    codec_id: ffi::AVCodecID,
) -> Result<*const ffi::AVCodec, String> {
    let preferred_name = match codec_name {
        "h264" => Some("libx264"),
        "hevc" | "h265" => Some("libx265"),
        "vp9" => Some("libvpx-vp9"),
        "av1" => Some("libaom-av1"),
        _ => None,
    };
    if let Some(name) = preferred_name
        && let Ok(c_name) = CString::new(name)
    {
        let enc = unsafe { ffi::avcodec_find_encoder_by_name(c_name.as_ptr()) };
        if !enc.is_null() {
            return Ok(enc);
        }
    }
    let enc = unsafe { ffi::avcodec_find_encoder(codec_id) };
    if enc.is_null() {
        Err(format!(
            "No FFmpeg video encoder available for '{codec_name}'."
        ))
    } else {
        Ok(enc)
    }
}

fn drain_encoder_packets(enc: &mut CodecCtx) -> Result<Vec<AvPkt>, String> {
    let mut out = Vec::new();
    loop {
        let pkt = AvPkt::new()?;
        let ret = unsafe { ffi::avcodec_receive_packet(enc.ptr, pkt.ptr) };
        if is_eagain(ret) || ret == ffi::AVERROR_EOF {
            break;
        }
        if ret < 0 {
            return Err(ff_err(ret, "avcodec_receive_packet failed"));
        }
        out.push(pkt);
    }
    Ok(out)
}

fn normalize_output_codec_tag(
    out_st: *mut ffi::AVStream,
    out_ctx: &OutputCtx,
    in_par: *const ffi::AVCodecParameters,
    in_codec_name: &str,
) {
    let fmt = out_ctx.format_name();
    let is_mp4_mov_mkv = fmt.contains("mp4")
        || fmt.contains("mov")
        || fmt.contains("matroska")
        || fmt.contains("webm");
    let is_mp4_or_mov = fmt.contains("mp4") || fmt.contains("mov");
    let in_tag = unsafe { (*in_par).codec_tag };
    let out_par = unsafe { (*out_st).codecpar };

    let mpegts_h264 = u32::from_le_bytes(*b"\x1b\x00\x00\x00");
    let mpegts_hevc_a = u32::from_le_bytes(*b"HEVC");
    let mpegts_hevc_b = u32::from_le_bytes(*b"\x24\x00\x00\x00");

    if is_mp4_mov_mkv && in_codec_name == "h264" && in_tag == mpegts_h264 {
        unsafe { (*out_par).codec_tag = u32::from_le_bytes(*b"avc1") };
    }
    if is_mp4_or_mov && (in_codec_name == "hevc" || in_codec_name == "h265") {
        // Use hev1 so inline VPS/SPS/PPS headers on re-encoded cut edges are valid in MP4/MOV
        unsafe { (*out_par).codec_tag = u32::from_le_bytes(*b"hev1") };
    } else if is_mp4_mov_mkv
        && (in_codec_name == "hevc" || in_codec_name == "h265")
        && (in_tag == mpegts_hevc_a || in_tag == mpegts_hevc_b)
    {
        unsafe { (*out_par).codec_tag = u32::from_le_bytes(*b"hvc1") };
    }
}

// ---------------------------------------------------------------------------
// Streamed Passthrough Audio & Clamped Subtitle Cutter (O(1) RAM)
// ---------------------------------------------------------------------------

struct StreamTrackState {
    in_stream_idx: usize,
    out_stream_idx: usize,
    in_tb: (i64, i64),
    out_tb: (i64, i64),
    is_subtitle: bool,
    prev_pts: i64,
    prev_dts: i64,
    lookahead: VecDeque<AvPkt>,
    reached_segment_end: bool,
}

struct AudioSubStreamer {
    input: InputCtx,
    tracks: HashMap<i32, StreamTrackState>,
    segment_start_in_output: Ratio<i64>,
    last_read_sec: Option<Ratio<i64>>,
    eof: bool,
}

impl AudioSubStreamer {
    fn new(
        path: &Path,
        selected_audio: &[&TrackInfo],
        selected_subs: &[&TrackInfo],
        out_ctx: &mut OutputCtx,
    ) -> Result<Self, String> {
        let input = InputCtx::open(path)?;
        let mut tracks = HashMap::new();

        for (i, t) in selected_audio.iter().enumerate() {
            if t.stream_index >= input.nb_streams() {
                continue;
            }
            let in_st = unsafe { input.stream(t.stream_index) };
            let tb = unsafe { (*in_st).time_base };
            if tb.num <= 0 || tb.den <= 0 {
                continue;
            }
            let disp = if i == 0 {
                ffi::AV_DISPOSITION_DEFAULT as i32
            } else {
                0
            };
            let out_idx = out_ctx.new_stream_from_template(in_st, Some(disp))?;
            tracks.insert(
                t.stream_index as i32,
                StreamTrackState {
                    in_stream_idx: t.stream_index,
                    out_stream_idx: out_idx,
                    in_tb: (tb.num as i64, tb.den as i64),
                    out_tb: (tb.num as i64, tb.den as i64),
                    is_subtitle: false,
                    prev_pts: -100_000,
                    prev_dts: -100_000,
                    lookahead: VecDeque::new(),
                    reached_segment_end: false,
                },
            );
        }

        for (i, t) in selected_subs.iter().enumerate() {
            if t.stream_index >= input.nb_streams() {
                continue;
            }
            let in_st = unsafe { input.stream(t.stream_index) };
            let tb = unsafe { (*in_st).time_base };
            if tb.num <= 0 || tb.den <= 0 {
                continue;
            }
            let disp = if i == 0 {
                ffi::AV_DISPOSITION_DEFAULT as i32
            } else {
                0
            };
            let out_idx = out_ctx.new_stream_from_template(in_st, Some(disp))?;
            tracks.insert(
                t.stream_index as i32,
                StreamTrackState {
                    in_stream_idx: t.stream_index,
                    out_stream_idx: out_idx,
                    in_tb: (tb.num as i64, tb.den as i64),
                    out_tb: (tb.num as i64, tb.den as i64),
                    is_subtitle: true,
                    prev_pts: -100_000,
                    prev_dts: -100_000,
                    lookahead: VecDeque::new(),
                    reached_segment_end: false,
                },
            );
        }

        Ok(Self {
            input,
            tracks,
            segment_start_in_output: Ratio::from_integer(0),
            last_read_sec: None,
            eof: false,
        })
    }

    fn sync_output_time_bases(&mut self, out_ctx: &OutputCtx) {
        for st in self.tracks.values_mut() {
            let out_st = unsafe { out_ctx.stream(st.out_stream_idx) };
            let tb = unsafe { (*out_st).time_base };
            if tb.num > 0 && tb.den > 0 {
                st.out_tb = (tb.num as i64, tb.den as i64);
            }
        }
    }

    fn process_segment(&mut self, s: &CutSegment) -> Result<Vec<AvPkt>, String> {
        if self.tracks.is_empty() {
            let seg_dur = sub_ratios_safe(s.end_time, s.start_time);
            self.segment_start_in_output = add_ratios_safe(self.segment_start_in_output, seg_dur);
            return Ok(Vec::new());
        }

        // Seek forward across large skipped gaps (> 10s) to avoid reading gigabytes of unused audio
        let should_seek = match self.last_read_sec {
            None => s.start_time > Ratio::from_integer(10),
            Some(prev) => sub_ratios_safe(s.start_time, prev) > Ratio::from_integer(10),
        };
        if should_seek {
            let seek_sec =
                sub_ratios_safe(s.start_time, Ratio::from_integer(2)).max(Ratio::from_integer(0));
            let seek_ts = seconds_to_ticks(seek_sec, 1, ffi::AV_TIME_BASE as i64);
            if self.input.seek_stream(-1, seek_ts).is_ok() {
                for st in self.tracks.values_mut() {
                    st.lookahead.clear();
                }
                self.eof = false;
            }
        }

        let mut out_packets = Vec::new();
        let mut active_audio_count = 0usize;

        for st in self.tracks.values_mut() {
            st.reached_segment_end = false;
            if !st.is_subtitle {
                active_audio_count += 1;
            }
        }

        // 1. Drain any buffered lookahead packets belonging to this segment
        for st in self.tracks.values_mut() {
            let (start_pts, end_pts) = segment_bounds_for_track(s, st);
            while let Some(front) = st.lookahead.front() {
                let p_pts = front.pts().unwrap_or(i64::MIN);
                if p_pts < start_pts {
                    st.lookahead.pop_front();
                } else if p_pts < end_pts {
                    if let Some(pkt) = st.lookahead.pop_front()
                        && let Some(shifted) = shift_audio_or_sub_pkt(
                            pkt,
                            st,
                            s,
                            end_pts,
                            self.segment_start_in_output,
                        )
                    {
                        out_packets.push(shifted);
                    }
                } else {
                    st.reached_segment_end = true;
                    break;
                }
            }
        }

        // 2. Stream packets from container until all active audio tracks have passed `s.end_time`
        // (Subtitles are sparse, so we don't wait indefinitely for a subtitle packet past end_time;
        // once all audio tracks—or container read position—pass end_time, we stop.)
        let mut pkt = AvPkt::new()?;
        let all_audio_done = |tracks: &HashMap<i32, StreamTrackState>| -> bool {
            active_audio_count > 0
                && tracks
                    .values()
                    .filter(|t| !t.is_subtitle)
                    .all(|t| t.reached_segment_end)
        };

        while !self.eof && !all_audio_done(&self.tracks) {
            if !self.input.read_packet(&mut pkt)? {
                self.eof = true;
                break;
            }
            let st_idx = pkt.stream_index();
            if let Some(p_pts) = pkt.pts()
                && st_idx >= 0
                && (st_idx as usize) < self.input.nb_streams()
            {
                let raw_st = unsafe { self.input.stream(st_idx as usize) };
                let tb = unsafe { (*raw_st).time_base };
                if tb.num > 0 && tb.den > 0 {
                    let cur_sec = pts_to_seconds(p_pts, tb.num as i64, tb.den as i64);
                    self.last_read_sec = Some(cur_sec);
                    // If only subtitles are selected (no audio), stop once demuxer passes end_time + 1s
                    if active_audio_count == 0
                        && cur_sec > add_ratios_safe(s.end_time, Ratio::from_integer(1))
                    {
                        if let Some(st) = self.tracks.get_mut(&st_idx) {
                            st.lookahead.push_back(pkt.clone_clean()?);
                        }
                        break;
                    }
                }
            }

            let Some(st) = self.tracks.get_mut(&st_idx) else {
                continue;
            };
            let Some(p_pts) = pkt.pts() else {
                continue;
            };
            let (start_pts, end_pts) = segment_bounds_for_track(s, st);
            if p_pts < start_pts {
                continue;
            }
            if p_pts >= end_pts {
                st.reached_segment_end = true;
                st.lookahead.push_back(pkt.clone_clean()?);
                continue;
            }
            if let Some(shifted) = shift_audio_or_sub_pkt(
                pkt.clone_clean()?,
                st,
                s,
                end_pts,
                self.segment_start_in_output,
            ) {
                out_packets.push(shifted);
            }
        }

        let seg_dur = sub_ratios_safe(s.end_time, s.start_time);
        self.segment_start_in_output = add_ratios_safe(self.segment_start_in_output, seg_dur);
        Ok(out_packets)
    }
}

fn segment_bounds_for_track(s: &CutSegment, st: &StreamTrackState) -> (i64, i64) {
    if st.is_subtitle {
        let start_pts = seconds_to_ticks(s.start_time, st.in_tb.0, st.in_tb.1);
        let end_pts = seconds_to_ticks(s.end_time, st.in_tb.0, st.in_tb.1);
        (start_pts, end_pts)
    } else {
        let start_pts = if s.start_time <= Ratio::from_integer(0) {
            i64::MIN / 2
        } else {
            seconds_to_ticks_rounded(s.start_time, st.in_tb.0, st.in_tb.1)
        };
        let end_pts = seconds_to_ticks_rounded(s.end_time, st.in_tb.0, st.in_tb.1);
        (start_pts, end_pts)
    }
}

fn shift_audio_or_sub_pkt(
    mut pkt: AvPkt,
    st: &mut StreamTrackState,
    s: &CutSegment,
    segment_end_pts: i64,
    segment_start_in_output: Ratio<i64>,
) -> Option<AvPkt> {
    let orig_pts = pkt.pts()?;
    let orig_dts = pkt.dts().unwrap_or(orig_pts);

    let seg_start_in = seconds_to_ticks(s.start_time, st.in_tb.0, st.in_tb.1);
    let mut new_pts = rescale_offset_ts(
        orig_pts,
        seg_start_in,
        st.in_tb,
        st.out_tb,
        segment_start_in_output,
    );
    let mut new_dts = rescale_offset_ts(
        orig_dts,
        seg_start_in,
        st.in_tb,
        st.out_tb,
        segment_start_in_output,
    );

    if st.is_subtitle {
        if new_pts < st.prev_pts {
            new_pts = st.prev_pts + 1;
        }
        new_dts = new_pts;
        // Improvement over upstream SmartCut: clamp subtitle duration at cut boundary
        let clamped_in = clamp_subtitle_duration(orig_pts, pkt.duration(), segment_end_pts);
        if clamped_in > 0 {
            let dur_sec = pts_to_seconds(clamped_in, st.in_tb.0, st.in_tb.1);
            pkt.set_duration(seconds_to_ticks(dur_sec, st.out_tb.0, st.out_tb.1).max(1));
        }
    } else {
        if new_pts <= st.prev_pts {
            new_pts = st.prev_pts + 1;
        }
        if new_dts <= st.prev_dts {
            new_dts = st.prev_dts + 1;
        }
        if pkt.duration() > 0 && st.in_tb != st.out_tb {
            let dur_sec = pts_to_seconds(pkt.duration(), st.in_tb.0, st.in_tb.1);
            pkt.set_duration(seconds_to_ticks(dur_sec, st.out_tb.0, st.out_tb.1).max(1));
        }
    }

    st.prev_pts = new_pts;
    st.prev_dts = new_dts;
    pkt.set_stream_index(st.out_stream_idx as i32);
    pkt.set_pts(Some(new_pts));
    pkt.set_dts(Some(new_dts));
    let _ = st.in_stream_idx;
    Some(pkt)
}

// ---------------------------------------------------------------------------
// Public Entrypoint wired directly into `export_runner.rs`
// ---------------------------------------------------------------------------

/// Run native in-process SmartCut export for all segments in `cfg`.
/// - When `cfg.merge == true`, stitches all segments into a single output file in one pass (no temp files / concat).
/// - When `cfg.merge == false`, writes one SmartCut output file per segment.
pub fn run_smart_cut_export(
    cfg: &ExportJobConfig,
    cancel: &AtomicBool,
    on_progress: &impl Fn(f32, String),
) -> Result<Vec<PathBuf>, String> {
    if cfg.segments.is_empty() {
        return Err("No segments to export.".to_string());
    }
    if !cfg.media.smart_cut_supported() {
        return Err(
            "Smart Cut does not support VP9 Profile 2/3. Switch to Lossless Copy or Re-encode."
                .to_string(),
        );
    }

    on_progress(0.02, "Scanning GOP keyframes for Smart Cut...".to_string());
    let scanned = scan_container(&cfg.media.path, cancel, on_progress)?;

    let (out_dir, planned_jobs) = plan_export_jobs(cfg)?;
    fs::create_dir_all(&out_dir).map_err(|e| format!("Cannot create output dir: {e}"))?;

    let selected = resolve_selected_tracks(
        &cfg.media.tracks,
        &cfg.selected_track_ids,
        &cfg.lang_priority,
    );
    let selected_audio = selected.audio;
    let selected_subs = selected.subtitles;

    let jobs: Vec<(PathBuf, Vec<(Ratio<i64>, Ratio<i64>)>)> = planned_jobs
        .into_iter()
        .map(|j| {
            let ranges = j
                .ranges
                .into_iter()
                .map(|(s, e)| (secs_to_ratio(s), secs_to_ratio(e)))
                .collect();
            (j.output_path, ranges)
        })
        .collect();

    let mut produced = Vec::with_capacity(jobs.len());
    let total_jobs = jobs.len().max(1);

    for (job_idx, (out_path, raw_ranges)) in jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export cancelled by user.".to_string());
        }

        let adjusted =
            make_adjusted_segment_times(&raw_ranges, scanned.start_time, scanned.duration);
        let cut_segments = make_cut_segments(
            &scanned.gop_start_times_pts_s,
            &scanned.gop_start_times_dts,
            &scanned.gop_end_times_dts,
            scanned.start_time,
            scanned.duration,
            &adjusted,
            false,
        );
        if cut_segments.is_empty() {
            return Err("No video frames found in the selected cut range.".to_string());
        }

        let res = execute_single_smart_cut_file(
            &cfg.media.path,
            &out_path,
            &scanned,
            &cut_segments,
            &selected_audio,
            &selected_subs,
            cfg.crf,
            cancel,
            |seg_frac, msg| {
                let overall = 0.15 + 0.85 * ((job_idx as f32 + seg_frac) / (total_jobs as f32));
                on_progress(overall.clamp(0.0, 0.99), msg);
            },
        );

        if let Err(err) = res {
            // Remove partial/corrupt output file on error or cancellation
            let _ = fs::remove_file(&out_path);
            return Err(err);
        }
        produced.push(out_path);
    }

    on_progress(1.0, "Smart Cut export complete.".to_string());
    Ok(produced)
}

#[allow(clippy::too_many_arguments)]
fn execute_single_smart_cut_file(
    input_path: &Path,
    output_path: &Path,
    scanned: &ScannedContainer,
    cut_segments: &[CutSegment],
    selected_audio: &[&TrackInfo],
    selected_subs: &[&TrackInfo],
    crf: u8,
    cancel: &AtomicBool,
    on_progress: impl Fn(f32, String),
) -> Result<(), String> {
    let mut out_ctx = OutputCtx::create(output_path)?;
    out_ctx.set_metadata("ENCODED_BY", "VMAX Cut v3 (native SmartCut)");

    // Preserve MKV/WebM attachment streams (e.g. embedded ASS fonts)
    let fmt_name = out_ctx.format_name();
    if fmt_name.contains("matroska") || fmt_name.contains("webm") {
        let attach_in = InputCtx::open(input_path)?;
        for i in 0..attach_in.nb_streams() {
            let st = unsafe { attach_in.stream(i) };
            let par = unsafe { (*st).codecpar };
            if unsafe { (*par).codec_type } == ffi::AVMEDIA_TYPE_ATTACHMENT {
                let _ = out_ctx.new_stream_from_template(st, None);
            }
        }
    }

    let mut video_cutter = if let Some(v_idx) = scanned.video_stream_idx {
        Some(VideoCutter::new(input_path, v_idx, &mut out_ctx, crf)?)
    } else {
        None
    };

    let mut audio_sub =
        AudioSubStreamer::new(input_path, selected_audio, selected_subs, &mut out_ctx)?;

    out_ctx.write_header()?;

    // Muxers may adjust stream time_bases inside write_header(); sync before timestamp math!
    if let Some(ref mut vc) = video_cutter {
        vc.sync_output_time_base(&out_ctx);
    }
    audio_sub.sync_output_time_bases(&out_ctx);

    let total = cut_segments.len().max(1);
    for (idx, seg) in cut_segments.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("Export cancelled by user.".to_string());
        }
        let action = if seg.require_recode {
            "Re-encoding edge"
        } else {
            "Remuxing GOP"
        };
        on_progress(
            idx as f32 / total as f32,
            format!("Smart Cut: {action} {} of {}...", idx + 1, total),
        );

        if let Some(ref mut vc) = video_cutter {
            for mut pkt in vc.process_segment(seg, scanned)? {
                out_ctx.write_packet(&mut pkt)?;
            }
        }
        for mut pkt in audio_sub.process_segment(seg)? {
            out_ctx.write_packet(&mut pkt)?;
        }
    }

    if let Some(ref mut vc) = video_cutter {
        for mut pkt in vc.finish()? {
            out_ctx.write_packet(&mut pkt)?;
        }
    }

    out_ctx.write_trailer()?;
    Ok(())
}
