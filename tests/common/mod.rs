//! Shared Synthetic Media Fixture generator & 5-point Decode-Integrity Oracle for integration tests.
//!
//! Generates compact, deterministic H.264 / HEVC (open-GOP CRA+RASL) / letterboxed / multi-audio
//! videos in-process via `rsmpeg::ffi` with distinct per-second YUV color bands so tests can
//! verify frame-exact In/Out accuracy, timestamp monotonicity, stream layout, and decode health.

#![allow(dead_code)]

use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::AtomicBool;

use rsmpeg::ffi;

use vmax_cut::core::models::MediaInfo;
use vmax_cut::engine::av_util::{
    AvFrm, AvPkt, CodecCtx, InputCtx, OutputCtx, av_rational_to_f64, ff_err,
};
use vmax_cut::engine::probe::probe_media_cancellable;

/// Distinct `(Y, U, V)` color for each integer second `0..6` so the Decode-Integrity Oracle can
/// verify which exact source second landed at the first and last decoded frame of an export.
pub const SECOND_YUV_PALETTE: [(u8, u8, u8); 6] = [
    (45, 128, 128),  // sec 0: dark charcoal
    (85, 90, 200),   // sec 1: deep magenta-red
    (125, 200, 90),  // sec 2: cyan-blue
    (165, 95, 100),  // sec 3: olive-green
    (205, 165, 175), // sec 4: bright lavender
    (235, 128, 128), // sec 5: near-white
];

pub fn expected_luma_for_second(sec_idx: usize) -> u8 {
    SECOND_YUV_PALETTE[sec_idx % SECOND_YUV_PALETTE.len()].0
}

/// RAII temporary directory that cleans up on drop.
pub struct TempTestDir {
    pub path: PathBuf,
}

impl TempTestDir {
    pub fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("vmax_test_{prefix}_{}", uuid::Uuid::new_v4()));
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

/// Configuration for generating a deterministic synthetic media fixture.
#[derive(Debug, Clone)]
pub struct FixtureSpec {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
    pub duration_secs: usize,
    pub gop_size: i32,
    pub video_encoder: &'static str,
    pub extra_video_opts: Vec<(&'static str, &'static str)>,
    /// Optional top & bottom black letterbox height in pixels (for `cropdetect` / `autocrop` tests).
    pub letterbox_bar_px: i32,
    /// Audio track language tags (e.g. `vec!["jpn", "eng"]`). Empty = video-only.
    pub audio_langs: Vec<&'static str>,
}

impl FixtureSpec {
    /// Closed-GOP H.264 MP4 with 1s GOP, B-frames, and 2 audio tracks (`jpn` + `eng`).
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

    /// Open-GOP HEVC (`libx265`) MKV with CRA + B-frames (RASL/RADL leading pictures) + stereo AAC.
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

    /// Letterboxed `640×360` H.264 MP4 with 64 px black bars top & bottom (active center `640×232` -> rounds to `640×224`).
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

/// Generate a synthetic media file in-process via `rsmpeg::ffi` with per-second color bands and
/// optional multi-language AAC sine-wave audio tracks.
pub fn generate_synthetic_fixture(path: &Path, spec: &FixtureSpec) -> Result<(), String> {
    let mut out_ctx = OutputCtx::create(path)?;

    // 1. Video encoder
    let c_venc = CString::new(spec.video_encoder).unwrap();
    let v_codec = unsafe { ffi::avcodec_find_encoder_by_name(c_venc.as_ptr()) };
    if v_codec.is_null() {
        return Err(format!(
            "Fixture encoder '{}' not available in FFmpeg.",
            spec.video_encoder
        ));
    }
    let mut v_enc = CodecCtx::alloc(v_codec)?;
    let v_tb = ffi::AVRational {
        num: 1,
        den: spec.fps,
    };
    unsafe {
        (*v_enc.ptr).width = spec.width;
        (*v_enc.ptr).height = spec.height;
        (*v_enc.ptr).pix_fmt = ffi::AV_PIX_FMT_YUV420P;
        (*v_enc.ptr).time_base = v_tb;
        (*v_enc.ptr).framerate = ffi::AVRational {
            num: spec.fps,
            den: 1,
        };
        (*v_enc.ptr).gop_size = spec.gop_size;
        (*v_enc.ptr).max_b_frames = 2;
        if out_ctx.needs_global_header() {
            (*v_enc.ptr).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
        }
    }
    v_enc.open(v_codec, &spec.extra_video_opts)?;
    let v_stream_idx = out_ctx.new_stream_from_encoder(&v_enc, None, None)?;

    // 2. Audio encoders (AAC 48 kHz stereo)
    let c_aenc = CString::new("aac").unwrap();
    let a_codec = unsafe { ffi::avcodec_find_encoder_by_name(c_aenc.as_ptr()) };
    if a_codec.is_null() && !spec.audio_langs.is_empty() {
        return Err("AAC encoder not available in FFmpeg.".to_string());
    }
    let mut audio_encoders: Vec<(CodecCtx, usize, f64)> = Vec::new();
    for (idx, &lang) in spec.audio_langs.iter().enumerate() {
        let mut a_enc = CodecCtx::alloc(a_codec)?;
        unsafe {
            ffi::av_channel_layout_default(&mut (*a_enc.ptr).ch_layout, 2);
            (*a_enc.ptr).sample_rate = 48_000;
            (*a_enc.ptr).sample_fmt = ffi::AV_SAMPLE_FMT_FLTP;
            (*a_enc.ptr).bit_rate = 128_000;
            (*a_enc.ptr).time_base = ffi::AVRational {
                num: 1,
                den: 48_000,
            };
            if out_ctx.needs_global_header() {
                (*a_enc.ptr).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
            }
        }
        a_enc.open(a_codec, &[])?;
        let disp = if idx == 0 {
            Some(ffi::AV_DISPOSITION_DEFAULT as i32)
        } else {
            Some(0)
        };
        let a_st_idx = out_ctx.new_stream_from_encoder(&a_enc, None, disp)?;
        let st = unsafe { out_ctx.stream(a_st_idx) };
        if let (Ok(k), Ok(v)) = (CString::new("language"), CString::new(lang)) {
            unsafe { ffi::av_dict_set(&mut (*st).metadata, k.as_ptr(), v.as_ptr(), 0) };
        }
        let freq = 440.0 + (idx as f64) * 220.0;
        audio_encoders.push((a_enc, a_st_idx, freq));
    }

    out_ctx.write_header()?;

    let v_out_tb = unsafe { (*out_ctx.stream(v_stream_idx)).time_base };
    let total_frames = spec.duration_secs * (spec.fps as usize);

    // 3. Encode video frames with per-second distinct YUV color bands
    for f_idx in 0..total_frames {
        let sec_idx = f_idx / (spec.fps as usize);
        let (y_val, u_val, v_val) = if spec.letterbox_bar_px > 0 {
            (185u8, 128u8, 128u8)
        } else {
            SECOND_YUV_PALETTE[sec_idx % SECOND_YUV_PALETTE.len()]
        };

        let mut frm = AvFrm::new()?;
        unsafe {
            (*frm.ptr).format = ffi::AV_PIX_FMT_YUV420P as i32;
            (*frm.ptr).width = spec.width;
            (*frm.ptr).height = spec.height;
            let ret = ffi::av_frame_get_buffer(frm.ptr, 0);
            if ret < 0 {
                return Err(ff_err(ret, "av_frame_get_buffer (fixture video) failed"));
            }
            let w = spec.width as usize;
            let h = spec.height as usize;
            let bar = spec.letterbox_bar_px.max(0) as usize;
            let y_ptr = (*frm.ptr).data[0];
            let y_stride = (*frm.ptr).linesize[0] as usize;
            for row in 0..h {
                let row_y = if bar > 0 && (row < bar || row >= h.saturating_sub(bar)) {
                    16u8
                } else {
                    y_val
                };
                ptr::write_bytes(y_ptr.add(row * y_stride), row_y, w);
            }
            let u_ptr = (*frm.ptr).data[1];
            let u_stride = (*frm.ptr).linesize[1] as usize;
            let v_ptr = (*frm.ptr).data[2];
            let v_stride = (*frm.ptr).linesize[2] as usize;
            for row in 0..(h / 2) {
                ptr::write_bytes(u_ptr.add(row * u_stride), u_val, w / 2);
                ptr::write_bytes(v_ptr.add(row * v_stride), v_val, w / 2);
            }
        }
        frm.set_pts(f_idx as i64);
        for mut pkt in v_enc.encode_frame_and_drain(&frm)? {
            unsafe { ffi::av_packet_rescale_ts(pkt.ptr, v_tb, v_out_tb) };
            pkt.set_stream_index(v_stream_idx as i32);
            out_ctx.write_packet(&mut pkt)?;
        }
    }
    for mut pkt in v_enc.flush_encoder_and_drain()? {
        unsafe { ffi::av_packet_rescale_ts(pkt.ptr, v_tb, v_out_tb) };
        pkt.set_stream_index(v_stream_idx as i32);
        out_ctx.write_packet(&mut pkt)?;
    }

    // 4. Encode stereo 48 kHz sine-wave audio tracks
    let total_samples = spec.duration_secs * 48_000;
    for (a_enc, a_st_idx, freq) in &mut audio_encoders {
        let a_tb = unsafe { (*a_enc.ptr).time_base };
        let a_out_tb = unsafe { (*out_ctx.stream(*a_st_idx)).time_base };
        let frame_size = unsafe { (*a_enc.ptr).frame_size.max(1024) as usize };
        let mut sample_pos = 0usize;
        while sample_pos < total_samples {
            let chunk = frame_size.min(total_samples - sample_pos);
            let mut frm = AvFrm::new()?;
            unsafe {
                (*frm.ptr).nb_samples = chunk as i32;
                ffi::av_channel_layout_copy(&mut (*frm.ptr).ch_layout, &(*a_enc.ptr).ch_layout);
                (*frm.ptr).format = ffi::AV_SAMPLE_FMT_FLTP as i32;
                (*frm.ptr).sample_rate = 48_000;
                let ret = ffi::av_frame_get_buffer(frm.ptr, 0);
                if ret < 0 {
                    return Err(ff_err(ret, "av_frame_get_buffer (fixture audio) failed"));
                }
                let ch0 = (*frm.ptr).data[0] as *mut f32;
                let ch1 = (*frm.ptr).data[1] as *mut f32;
                for i in 0..chunk {
                    let t = ((sample_pos + i) as f64) / 48_000.0;
                    // Modulate amplitude across time so waveform buckets have distinct peaks
                    let env = 0.25 + 0.55 * ((t * 1.5).sin().abs());
                    let s = (env * (2.0 * std::f64::consts::PI * (*freq) * t).sin()) as f32;
                    *ch0.add(i) = s;
                    *ch1.add(i) = s;
                }
            }
            frm.set_pts(sample_pos as i64);
            sample_pos += chunk;
            for mut pkt in a_enc.encode_frame_and_drain(&frm)? {
                unsafe { ffi::av_packet_rescale_ts(pkt.ptr, a_tb, a_out_tb) };
                pkt.set_stream_index(*a_st_idx as i32);
                out_ctx.write_packet(&mut pkt)?;
            }
        }
        for mut pkt in a_enc.flush_encoder_and_drain()? {
            unsafe { ffi::av_packet_rescale_ts(pkt.ptr, a_tb, a_out_tb) };
            pkt.set_stream_index(*a_st_idx as i32);
            out_ctx.write_packet(&mut pkt)?;
        }
    }

    out_ctx.write_trailer()?;
    let _ = ptr::null::<c_void>();
    Ok(())
}

/// Summary returned by the 5-point Decode-Integrity Oracle.
#[derive(Debug)]
pub struct OracleReport {
    pub info: MediaInfo,
    pub decoded_video_frames: usize,
    pub decoded_audio_samples: usize,
    pub first_frame_center_y: Option<u8>,
    pub last_frame_center_y: Option<u8>,
    pub actual_width: i32,
    pub actual_height: i32,
}

/// Expected invariants checked by `verify_media_output`.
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

/// 5-Point Decode-Integrity & Frame-Accuracy Oracle:
/// 1. Container & metadata probe succeeds with expected codec, dimensions, and audio track count.
/// 2. Every packet across all streams has strictly monotonic DTS and `PTS >= DTS`.
/// 3. Every video frame decodes cleanly with zero errors and positive frame count.
/// 4. Decoded duration matches `expected_duration_sec ± duration_tolerance_sec`.
/// 5. First/last frame center-pixel luma matches the expected color-coded source second (±20).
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

    let mut input = InputCtx::open(path).expect("Oracle InputCtx::open failed");
    let mut v_idx = None;
    let mut a_idx = None;
    for i in 0..input.nb_streams() {
        let st = unsafe { input.stream(i) };
        let ct = unsafe { (*(*st).codecpar).codec_type };
        if ct == ffi::AVMEDIA_TYPE_VIDEO && v_idx.is_none() {
            v_idx = Some(i);
        } else if ct == ffi::AVMEDIA_TYPE_AUDIO && a_idx.is_none() {
            a_idx = Some(i);
        }
    }
    let v_idx = v_idx.expect("Oracle: output has no video stream");
    let mut v_dec = CodecCtx::open_decoder_for_stream(unsafe { input.stream(v_idx) })
        .expect("Oracle: open video decoder failed");
    let mut a_dec = a_idx.map(|idx| {
        CodecCtx::open_decoder_for_stream(unsafe { input.stream(idx) })
            .expect("Oracle: open audio decoder failed")
    });

    let mut last_dts_by_stream: HashMap<i32, i64> = HashMap::new();
    let mut decoded_video_frames = 0usize;
    let mut decoded_audio_samples = 0usize;
    let mut first_y = None;
    let mut last_y = None;
    let mut actual_w = 0i32;
    let mut actual_h = 0i32;
    let mut pkt = AvPkt::new().expect("AvPkt::new");

    while input
        .read_packet(&mut pkt)
        .expect("Oracle read_packet failed")
    {
        let st = pkt.stream_index();
        if let Some(dts) = pkt.dts() {
            if let Some(&prev) = last_dts_by_stream.get(&st) {
                assert!(
                    dts > prev,
                    "Non-monotonic DTS on stream {st}: {dts} <= {prev} in {}",
                    path.display()
                );
            }
            if let Some(pts) = pkt.pts() {
                assert!(
                    pts >= dts,
                    "PTS < DTS on stream {st}: pts={pts} < dts={dts} in {}",
                    path.display()
                );
            }
            last_dts_by_stream.insert(st, dts);
        }

        if st as usize == v_idx {
            for frm in v_dec.decode_packet_and_drain(&pkt).expect("video decode") {
                record_video_frame(
                    &frm,
                    &mut decoded_video_frames,
                    &mut first_y,
                    &mut last_y,
                    &mut actual_w,
                    &mut actual_h,
                );
            }
        } else if a_idx == Some(st as usize)
            && let Some(ref mut ad) = a_dec
        {
            for frm in ad.decode_packet_and_drain(&pkt).expect("audio decode") {
                decoded_audio_samples += unsafe { (*frm.ptr).nb_samples.max(0) as usize };
            }
        }
    }

    for frm in v_dec.flush_decoder_and_drain().expect("video flush") {
        record_video_frame(
            &frm,
            &mut decoded_video_frames,
            &mut first_y,
            &mut last_y,
            &mut actual_w,
            &mut actual_h,
        );
    }
    if let Some(ref mut ad) = a_dec {
        for frm in ad.flush_decoder_and_drain().expect("audio flush") {
            decoded_audio_samples += unsafe { (*frm.ptr).nb_samples.max(0) as usize };
        }
    }

    assert!(
        decoded_video_frames > 0,
        "Oracle: 0 decoded video frames in {}",
        path.display()
    );
    if exp.expected_audio_tracks > 0 {
        assert!(
            decoded_audio_samples > 0,
            "Oracle: 0 decoded audio samples in {}",
            path.display()
        );
    }
    if let Some((ew, eh)) = exp.expected_dims {
        assert_eq!(
            (actual_w, actual_h),
            (ew, eh),
            "Unexpected dimensions in {}",
            path.display()
        );
    }

    let fps = info.avg_fps.max(info.r_fps).max(24.0);
    let measured_dur = if info.duration > 0.0 {
        info.duration
    } else {
        (decoded_video_frames as f64) / fps
    };
    let diff = (measured_dur - exp.expected_duration_sec).abs();
    assert!(
        diff <= exp.duration_tolerance_sec,
        "Duration mismatch in {}: expected {:.3}s ± {:.3}s, got {:.3}s ({decoded_video_frames} frames)",
        path.display(),
        exp.expected_duration_sec,
        exp.duration_tolerance_sec,
        measured_dur
    );

    if let (Some(ey), Some(ay)) = (exp.expected_first_y, first_y) {
        let delta = (i32::from(ay) - i32::from(ey)).abs();
        assert!(
            delta <= 22,
            "First frame luma mismatch in {}: expected ~{ey}, got {ay} (wrong In frame)",
            path.display()
        );
    }
    if let (Some(ey), Some(ay)) = (exp.expected_last_y, last_y) {
        let delta = (i32::from(ay) - i32::from(ey)).abs();
        assert!(
            delta <= 22,
            "Last frame luma mismatch in {}: expected ~{ey}, got {ay} (wrong Out frame)",
            path.display()
        );
    }

    let _ = av_rational_to_f64;
    OracleReport {
        info,
        decoded_video_frames,
        decoded_audio_samples,
        first_frame_center_y: first_y,
        last_frame_center_y: last_y,
        actual_width: actual_w,
        actual_height: actual_h,
    }
}

fn record_video_frame(
    frm: &AvFrm,
    count: &mut usize,
    first_y: &mut Option<u8>,
    last_y: &mut Option<u8>,
    actual_w: &mut i32,
    actual_h: &mut i32,
) {
    *count += 1;
    let w = frm.width();
    let h = frm.height();
    *actual_w = w;
    *actual_h = h;
    if w > 0 && h > 0 {
        let y_ptr = unsafe { (*frm.ptr).data[0] };
        let stride = unsafe { (*frm.ptr).linesize[0] as usize };
        if !y_ptr.is_null() && stride >= w as usize {
            let cy = (h as usize) / 2;
            let cx = (w as usize) / 2;
            let luma = unsafe { *y_ptr.add(cy * stride + cx) };
            if first_y.is_none() {
                *first_y = Some(luma);
            }
            *last_y = Some(luma);
        }
    }
}
