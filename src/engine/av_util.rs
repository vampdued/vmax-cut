//! Shared, deep RAII FFmpeg Media I/O module (`rsmpeg::ffi`).
//!
//! Centralizes all FFmpeg C resource ownership (`InputCtx`, `OutputCtx`, `CodecCtx`, `BsfCtx`,
//! `AvPkt`, `AvFrm`), cross-platform `AVERROR(EAGAIN)` handling (`-11` on Windows, `-35` on POSIX),
//! and EAGAIN-resilient decode/encode pump loops so callers never duplicate raw FFI state machines.

use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::ptr;

use rsmpeg::ffi;

pub fn ff_err(code: i32, ctx: &str) -> String {
    let mut buf = [0u8; 256];
    unsafe {
        ffi::av_strerror(code, buf.as_mut_ptr() as *mut c_char, buf.len());
    }
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let msg = String::from_utf8_lossy(&buf[..nul]);
    format!("{ctx}: {msg} (err={code})")
}

#[inline]
pub fn is_eagain(code: i32) -> bool {
    code == -11 || code == -35 || code == -(ffi::EAGAIN as i32)
}

#[inline]
pub fn averror_eagain() -> i32 {
    -11
}

pub fn path_to_cstring(path: &Path) -> Result<CString, String> {
    let s = path.to_string_lossy();
    CString::new(s.as_bytes()).map_err(|_| format!("Path contains interior NUL byte: {s}"))
}

pub fn codec_name_from_id(codec_id: ffi::AVCodecID) -> String {
    unsafe {
        let p = ffi::avcodec_get_name(codec_id);
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub fn profile_name_from_id(codec_id: ffi::AVCodecID, profile: i32) -> String {
    unsafe {
        let p = ffi::avcodec_profile_name(codec_id, profile);
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub fn av_rational_to_f64(r: ffi::AVRational) -> f64 {
    if r.den <= 0 {
        0.0
    } else {
        (r.num as f64) / (r.den as f64)
    }
}

pub fn dict_get_string(dict: *const ffi::AVDictionary, key: &str) -> Option<String> {
    if dict.is_null() {
        return None;
    }
    let c_key = CString::new(key).ok()?;
    let entry = unsafe { ffi::av_dict_get(dict, c_key.as_ptr(), ptr::null(), 0) };
    if entry.is_null() {
        return None;
    }
    let val = unsafe { (*entry).value };
    if val.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(val).to_string_lossy().into_owned() })
}

pub struct InputCtx {
    pub ptr: *mut ffi::AVFormatContext,
}

impl InputCtx {
    pub fn open(path: &Path) -> Result<Self, String> {
        let c_path = path_to_cstring(path)?;
        let mut ptr: *mut ffi::AVFormatContext = ptr::null_mut();
        let ret = unsafe {
            ffi::avformat_open_input(&mut ptr, c_path.as_ptr(), ptr::null_mut(), ptr::null_mut())
        };
        if ret < 0 || ptr.is_null() {
            return Err(ff_err(ret, "Failed to open input media"));
        }
        let info_ret = unsafe { ffi::avformat_find_stream_info(ptr, ptr::null_mut()) };
        if info_ret < 0 {
            unsafe { ffi::avformat_close_input(&mut ptr) };
            return Err(ff_err(info_ret, "Failed to read stream info"));
        }
        Ok(Self { ptr })
    }

    pub fn nb_streams(&self) -> usize {
        unsafe { (*self.ptr).nb_streams as usize }
    }

    /// # Safety
    /// Caller must ensure `idx < self.nb_streams()`.
    pub unsafe fn stream(&self, idx: usize) -> *mut ffi::AVStream {
        unsafe { *(*self.ptr).streams.add(idx) }
    }

    pub fn seek_stream(&mut self, stream_index: i32, ts: i64) -> Result<(), String> {
        let ret = unsafe {
            ffi::av_seek_frame(self.ptr, stream_index, ts, ffi::AVSEEK_FLAG_BACKWARD as i32)
        };
        if ret < 0 {
            Err(ff_err(ret, "av_seek_frame failed"))
        } else {
            Ok(())
        }
    }

    pub fn read_packet(&mut self, pkt: &mut AvPkt) -> Result<bool, String> {
        pkt.unref();
        let ret = unsafe { ffi::av_read_frame(self.ptr, pkt.ptr) };
        if ret == ffi::AVERROR_EOF {
            Ok(false)
        } else if ret < 0 {
            Err(ff_err(ret, "av_read_frame failed"))
        } else {
            Ok(true)
        }
    }
}

impl Drop for InputCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::avformat_close_input(&mut self.ptr) };
        }
    }
}

pub struct OutputCtx {
    pub ptr: *mut ffi::AVFormatContext,
    pub header_written: bool,
}

impl OutputCtx {
    pub fn create(path: &Path) -> Result<Self, String> {
        let c_path = path_to_cstring(path)?;
        let mut ptr: *mut ffi::AVFormatContext = ptr::null_mut();
        let ret = unsafe {
            ffi::avformat_alloc_output_context2(
                &mut ptr,
                ptr::null_mut(),
                ptr::null(),
                c_path.as_ptr(),
            )
        };
        if ret < 0 || ptr.is_null() {
            return Err(ff_err(ret, "Failed to allocate output container"));
        }
        let oformat = unsafe { (*ptr).oformat };
        let nofile =
            !oformat.is_null() && unsafe { ((*oformat).flags & (ffi::AVFMT_NOFILE as i32)) != 0 };
        if !nofile {
            let io_ret = unsafe {
                ffi::avio_open(&mut (*ptr).pb, c_path.as_ptr(), ffi::AVIO_FLAG_WRITE as i32)
            };
            if io_ret < 0 {
                unsafe { ffi::avformat_free_context(ptr) };
                return Err(ff_err(io_ret, "Failed to open output file for writing"));
            }
        }
        Ok(Self {
            ptr,
            header_written: false,
        })
    }

    pub fn format_name(&self) -> String {
        unsafe {
            let oformat = (*self.ptr).oformat;
            if oformat.is_null() || (*oformat).name.is_null() {
                return String::new();
            }
            CStr::from_ptr((*oformat).name)
                .to_string_lossy()
                .to_ascii_lowercase()
        }
    }

    pub fn needs_global_header(&self) -> bool {
        unsafe {
            let oformat = (*self.ptr).oformat;
            !oformat.is_null() && ((*oformat).flags & (ffi::AVFMT_GLOBALHEADER as i32)) != 0
        }
    }

    pub fn set_metadata(&mut self, key: &str, value: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(value)) {
            unsafe {
                ffi::av_dict_set(&mut (*self.ptr).metadata, k.as_ptr(), v.as_ptr(), 0);
            }
        }
    }

    pub fn new_stream_from_template(
        &mut self,
        in_stream: *mut ffi::AVStream,
        disposition_override: Option<i32>,
    ) -> Result<usize, String> {
        let out_st = unsafe { ffi::avformat_new_stream(self.ptr, ptr::null()) };
        if out_st.is_null() {
            return Err("Failed to create output stream.".to_string());
        }
        let ret =
            unsafe { ffi::avcodec_parameters_copy((*out_st).codecpar, (*in_stream).codecpar) };
        if ret < 0 {
            return Err(ff_err(ret, "avcodec_parameters_copy failed"));
        }
        unsafe {
            (*out_st).time_base = (*in_stream).time_base;
            (*out_st).sample_aspect_ratio = (*in_stream).sample_aspect_ratio;
            (*out_st).avg_frame_rate = (*in_stream).avg_frame_rate;
            (*out_st).r_frame_rate = (*in_stream).r_frame_rate;
            (*out_st).disposition = disposition_override.unwrap_or((*in_stream).disposition);
            ffi::av_dict_copy(&mut (*out_st).metadata, (*in_stream).metadata, 0);
            Ok((*out_st).index as usize)
        }
    }

    pub fn new_stream_from_encoder(
        &mut self,
        enc: &CodecCtx,
        in_stream: Option<*mut ffi::AVStream>,
        disposition_override: Option<i32>,
    ) -> Result<usize, String> {
        let out_st = unsafe { ffi::avformat_new_stream(self.ptr, ptr::null()) };
        if out_st.is_null() {
            return Err("Failed to create output encoder stream.".to_string());
        }
        let ret = unsafe { ffi::avcodec_parameters_from_context((*out_st).codecpar, enc.ptr) };
        if ret < 0 {
            return Err(ff_err(ret, "avcodec_parameters_from_context failed"));
        }
        unsafe {
            (*out_st).time_base = (*enc.ptr).time_base;
            if let Some(src) = in_stream {
                (*out_st).sample_aspect_ratio = (*src).sample_aspect_ratio;
                (*out_st).avg_frame_rate = (*src).avg_frame_rate;
                (*out_st).r_frame_rate = (*src).r_frame_rate;
                (*out_st).disposition = disposition_override.unwrap_or((*src).disposition);
                ffi::av_dict_copy(&mut (*out_st).metadata, (*src).metadata, 0);
            } else if let Some(disp) = disposition_override {
                (*out_st).disposition = disp;
            }
            Ok((*out_st).index as usize)
        }
    }

    /// # Safety
    /// Caller must ensure `idx < (*self.ptr).nb_streams`.
    pub unsafe fn stream(&self, idx: usize) -> *mut ffi::AVStream {
        unsafe { *(*self.ptr).streams.add(idx) }
    }

    pub fn write_header(&mut self) -> Result<(), String> {
        let ret = unsafe { ffi::avformat_write_header(self.ptr, ptr::null_mut()) };
        if ret < 0 {
            return Err(ff_err(ret, "avformat_write_header failed"));
        }
        self.header_written = true;
        Ok(())
    }

    pub fn write_packet(&mut self, pkt: &mut AvPkt) -> Result<(), String> {
        let ret = unsafe { ffi::av_interleaved_write_frame(self.ptr, pkt.ptr) };
        if ret < 0 {
            Err(ff_err(ret, "av_interleaved_write_frame failed"))
        } else {
            Ok(())
        }
    }

    pub fn write_trailer(&mut self) -> Result<(), String> {
        if !self.header_written {
            return Ok(());
        }
        let ret = unsafe { ffi::av_write_trailer(self.ptr) };
        self.header_written = false;
        if ret < 0 {
            Err(ff_err(ret, "av_write_trailer failed"))
        } else {
            Ok(())
        }
    }
}

impl Drop for OutputCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let oformat = (*self.ptr).oformat;
                let nofile =
                    !oformat.is_null() && ((*oformat).flags & (ffi::AVFMT_NOFILE as i32)) != 0;
                if !nofile && !(*self.ptr).pb.is_null() {
                    ffi::avio_closep(&mut (*self.ptr).pb);
                }
                ffi::avformat_free_context(self.ptr);
            }
            self.ptr = ptr::null_mut();
        }
    }
}

pub struct CodecCtx {
    pub ptr: *mut ffi::AVCodecContext,
}

impl CodecCtx {
    pub fn alloc(codec: *const ffi::AVCodec) -> Result<Self, String> {
        let ptr = unsafe { ffi::avcodec_alloc_context3(codec) };
        if ptr.is_null() {
            return Err("Failed to allocate AVCodecContext.".to_string());
        }
        Ok(Self { ptr })
    }

    pub fn open_decoder_for_stream(in_st: *mut ffi::AVStream) -> Result<Self, String> {
        let par = unsafe { (*in_st).codecpar };
        let codec_id = unsafe { (*par).codec_id };
        let dec = unsafe { ffi::avcodec_find_decoder(codec_id) };
        if dec.is_null() {
            return Err(format!(
                "No FFmpeg decoder found for '{}'.",
                codec_name_from_id(codec_id)
            ));
        }
        let mut ctx = Self::alloc(dec)?;
        let ret = unsafe { ffi::avcodec_parameters_to_context(ctx.ptr, par) };
        if ret < 0 {
            return Err(ff_err(ret, "avcodec_parameters_to_context failed"));
        }
        unsafe {
            (*ctx.ptr).thread_type = ffi::FF_THREAD_FRAME as i32;
            (*ctx.ptr).pkt_timebase = (*in_st).time_base;
        }
        ctx.open(dec, &[])?;
        Ok(ctx)
    }

    pub fn open(
        &mut self,
        codec: *const ffi::AVCodec,
        options: &[(&str, &str)],
    ) -> Result<(), String> {
        let mut dict: *mut ffi::AVDictionary = ptr::null_mut();
        for &(k, v) in options {
            if let (Ok(ck), Ok(cv)) = (CString::new(k), CString::new(v)) {
                unsafe { ffi::av_dict_set(&mut dict, ck.as_ptr(), cv.as_ptr(), 0) };
            }
        }
        let ret = unsafe { ffi::avcodec_open2(self.ptr, codec, &mut dict) };
        unsafe { ffi::av_dict_free(&mut dict) };
        if ret < 0 {
            return Err(ff_err(ret, "avcodec_open2 failed"));
        }
        Ok(())
    }

    pub fn flush_buffers(&mut self) {
        unsafe { ffi::avcodec_flush_buffers(self.ptr) };
    }

    /// Send a frame to an encoder with automatic `EAGAIN` drain-and-retry, returning all produced packets.
    pub fn encode_frame_and_drain(&mut self, frame: &AvFrm) -> Result<Vec<AvPkt>, String> {
        let mut out = Vec::new();
        loop {
            let ret = unsafe { ffi::avcodec_send_frame(self.ptr, frame.ptr) };
            if ret == 0 {
                out.extend(self.drain_packets()?);
                return Ok(out);
            }
            if is_eagain(ret) {
                let drained = self.drain_packets()?;
                if drained.is_empty() {
                    return Err("Encoder returned EAGAIN with no drainable packets.".to_string());
                }
                out.extend(drained);
                continue;
            }
            return Err(ff_err(ret, "avcodec_send_frame failed"));
        }
    }

    /// Flush an encoder (`avcodec_send_frame(NULL)`) and drain all remaining packets.
    pub fn flush_encoder_and_drain(&mut self) -> Result<Vec<AvPkt>, String> {
        let send_ret = unsafe { ffi::avcodec_send_frame(self.ptr, ptr::null()) };
        if send_ret < 0 && send_ret != ffi::AVERROR_EOF {
            return Err(ff_err(send_ret, "avcodec_send_frame (flush) failed"));
        }
        self.drain_packets()
    }

    /// Drain all currently available encoded packets until `EAGAIN` or `EOF`.
    pub fn drain_packets(&mut self) -> Result<Vec<AvPkt>, String> {
        let mut out = Vec::new();
        loop {
            let pkt = AvPkt::new()?;
            let ret = unsafe { ffi::avcodec_receive_packet(self.ptr, pkt.ptr) };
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

    /// Send a packet to a decoder and drain all available frames (ignoring recoverable priming errors).
    pub fn decode_packet_and_drain(&mut self, pkt: &AvPkt) -> Result<Vec<AvFrm>, String> {
        let mut out = Vec::new();
        let ret = unsafe { ffi::avcodec_send_packet(self.ptr, pkt.ptr) };
        if is_eagain(ret) {
            out.extend(self.drain_frames()?);
            let _ = unsafe { ffi::avcodec_send_packet(self.ptr, pkt.ptr) };
        } else if ret < 0 && ret != ffi::AVERROR_EOF {
            return Ok(out);
        }
        out.extend(self.drain_frames()?);
        Ok(out)
    }

    /// Flush a decoder, drain all remaining frames, and reset internal buffers for the next seek/GOP.
    pub fn flush_decoder_and_drain(&mut self) -> Result<Vec<AvFrm>, String> {
        let _ = unsafe { ffi::avcodec_send_packet(self.ptr, ptr::null()) };
        let frames = self.drain_frames()?;
        self.flush_buffers();
        Ok(frames)
    }

    /// Drain all currently available decoded frames until `EAGAIN` or `EOF`.
    pub fn drain_frames(&mut self) -> Result<Vec<AvFrm>, String> {
        let mut out = Vec::new();
        loop {
            let frm = AvFrm::new()?;
            let r = unsafe { ffi::avcodec_receive_frame(self.ptr, frm.ptr) };
            if is_eagain(r) || r == ffi::AVERROR_EOF || r < 0 {
                break;
            }
            out.push(frm);
        }
        Ok(out)
    }
}

impl Drop for CodecCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::avcodec_free_context(&mut self.ptr) };
        }
    }
}

pub struct BsfCtx {
    ptr: *mut ffi::AVBSFContext,
}

impl BsfCtx {
    pub fn new(
        name: &str,
        in_par: *const ffi::AVCodecParameters,
        in_tb: ffi::AVRational,
    ) -> Result<Self, String> {
        let c_name = CString::new(name).map_err(|_| format!("Invalid BSF name: {name}"))?;
        let bsf = unsafe { ffi::av_bsf_get_by_name(c_name.as_ptr()) };
        if bsf.is_null() {
            return Err(format!("Bitstream filter '{name}' not found in FFmpeg."));
        }
        let mut ptr: *mut ffi::AVBSFContext = ptr::null_mut();
        let alloc_ret = unsafe { ffi::av_bsf_alloc(bsf, &mut ptr) };
        if alloc_ret < 0 || ptr.is_null() {
            return Err(ff_err(alloc_ret, "av_bsf_alloc failed"));
        }
        let copy_ret = unsafe { ffi::avcodec_parameters_copy((*ptr).par_in, in_par) };
        if copy_ret < 0 {
            unsafe { ffi::av_bsf_free(&mut ptr) };
            return Err(ff_err(copy_ret, "avcodec_parameters_copy for BSF failed"));
        }
        unsafe { (*ptr).time_base_in = in_tb };
        let init_ret = unsafe { ffi::av_bsf_init(ptr) };
        if init_ret < 0 {
            unsafe { ffi::av_bsf_free(&mut ptr) };
            return Err(ff_err(init_ret, "av_bsf_init failed"));
        }
        Ok(Self { ptr })
    }

    pub fn copy_par_out_to(&self, out_par: *mut ffi::AVCodecParameters) -> Result<(), String> {
        let ret = unsafe { ffi::avcodec_parameters_copy(out_par, (*self.ptr).par_out) };
        if ret < 0 {
            Err(ff_err(
                ret,
                "avcodec_parameters_copy from BSF par_out failed",
            ))
        } else {
            Ok(())
        }
    }

    pub fn filter_packet(&mut self, pkt: Option<AvPkt>) -> Result<Vec<AvPkt>, String> {
        let send_ret = match pkt {
            Some(p) => unsafe { ffi::av_bsf_send_packet(self.ptr, p.ptr) },
            None => unsafe { ffi::av_bsf_send_packet(self.ptr, ptr::null_mut()) },
        };
        if send_ret < 0 && send_ret != ffi::AVERROR_EOF {
            return Err(ff_err(send_ret, "av_bsf_send_packet failed"));
        }
        let mut out = Vec::new();
        loop {
            let out_pkt = AvPkt::new()?;
            let ret = unsafe { ffi::av_bsf_receive_packet(self.ptr, out_pkt.ptr) };
            if is_eagain(ret) || ret == ffi::AVERROR_EOF {
                break;
            }
            if ret < 0 {
                return Err(ff_err(ret, "av_bsf_receive_packet failed"));
            }
            out.push(out_pkt);
        }
        Ok(out)
    }

    pub fn flush(&mut self) {
        unsafe { ffi::av_bsf_flush(self.ptr) };
    }
}

impl Drop for BsfCtx {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::av_bsf_free(&mut self.ptr) };
        }
    }
}

pub struct AvPkt {
    pub ptr: *mut ffi::AVPacket,
}

impl AvPkt {
    pub fn new() -> Result<Self, String> {
        let ptr = unsafe { ffi::av_packet_alloc() };
        if ptr.is_null() {
            return Err("Failed to allocate AVPacket.".to_string());
        }
        Ok(Self { ptr })
    }

    pub fn unref(&mut self) {
        unsafe { ffi::av_packet_unref(self.ptr) };
    }

    pub fn clone_clean(&self) -> Result<Self, String> {
        let cloned = unsafe { ffi::av_packet_clone(self.ptr) };
        if cloned.is_null() {
            return Err("av_packet_clone failed.".to_string());
        }
        // Strip AV_PKT_FLAG_DISCARD on copied packets (SmartCut invariant #6)
        unsafe {
            (*cloned).flags &= !(ffi::AV_PKT_FLAG_DISCARD as i32);
        }
        Ok(Self { ptr: cloned })
    }

    pub fn stream_index(&self) -> i32 {
        unsafe { (*self.ptr).stream_index }
    }

    pub fn set_stream_index(&mut self, idx: i32) {
        unsafe { (*self.ptr).stream_index = idx };
    }

    pub fn pts(&self) -> Option<i64> {
        let v = unsafe { (*self.ptr).pts };
        (v != ffi::AV_NOPTS_VALUE).then_some(v)
    }

    pub fn set_pts(&mut self, v: Option<i64>) {
        unsafe { (*self.ptr).pts = v.unwrap_or(ffi::AV_NOPTS_VALUE) };
    }

    pub fn dts(&self) -> Option<i64> {
        let v = unsafe { (*self.ptr).dts };
        (v != ffi::AV_NOPTS_VALUE).then_some(v)
    }

    pub fn set_dts(&mut self, v: Option<i64>) {
        unsafe { (*self.ptr).dts = v.unwrap_or(ffi::AV_NOPTS_VALUE) };
    }

    pub fn duration(&self) -> i64 {
        unsafe { (*self.ptr).duration }
    }

    pub fn set_duration(&mut self, d: i64) {
        unsafe { (*self.ptr).duration = d };
    }

    pub fn is_keyframe(&self) -> bool {
        unsafe { ((*self.ptr).flags & (ffi::AV_PKT_FLAG_KEY as i32)) != 0 }
    }

    pub fn data(&self) -> &[u8] {
        unsafe {
            if (*self.ptr).data.is_null() || (*self.ptr).size <= 0 {
                &[]
            } else {
                std::slice::from_raw_parts((*self.ptr).data, (*self.ptr).size as usize)
            }
        }
    }
}

impl Drop for AvPkt {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::av_packet_free(&mut self.ptr) };
        }
    }
}

pub struct AvFrm {
    pub ptr: *mut ffi::AVFrame,
}

impl AvFrm {
    pub fn new() -> Result<Self, String> {
        let ptr = unsafe { ffi::av_frame_alloc() };
        if ptr.is_null() {
            return Err("Failed to allocate AVFrame.".to_string());
        }
        Ok(Self { ptr })
    }

    pub fn unref(&mut self) {
        unsafe { ffi::av_frame_unref(self.ptr) };
    }

    pub fn pts(&self) -> Option<i64> {
        let v = unsafe { (*self.ptr).pts };
        (v != ffi::AV_NOPTS_VALUE).then_some(v)
    }

    pub fn set_pts(&mut self, pts: i64) {
        unsafe { (*self.ptr).pts = pts };
    }

    pub fn set_pict_type_none(&mut self) {
        unsafe { (*self.ptr).pict_type = ffi::AV_PICTURE_TYPE_NONE };
    }

    pub fn set_pict_type_i(&mut self) {
        unsafe { (*self.ptr).pict_type = ffi::AV_PICTURE_TYPE_I };
    }

    pub fn width(&self) -> i32 {
        unsafe { (*self.ptr).width }
    }

    pub fn height(&self) -> i32 {
        unsafe { (*self.ptr).height }
    }
}

impl Drop for AvFrm {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::av_frame_free(&mut self.ptr) };
        }
    }
}
