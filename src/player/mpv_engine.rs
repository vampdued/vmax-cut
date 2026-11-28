//! Zero-blocking `libmpv2` playback controller:
//! - Event-driven `mpv_observe_property` (zero synchronous `mpv_get_property` calls on the UI thread)
//! - Non-blocking `mpv_command_async` & `mpv_set_property_async` (zero UI-thread mutex stalls)
//! - Single-flight latest-seek-wins scrubbing + Python v3.2.0-grade demuxer/decoder cache tuning.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::time::{Duration, Instant};

use libmpv2::Mpv;

const TAG_LOAD_FILE: u64 = 1000;
const TAG_SCRUB_SEEK: u64 = 1001;
const TAG_EXACT_SEEK: u64 = 1002;
const TAG_FRAME_STEP: u64 = 1003;
const TAG_BACK_STEP: u64 = 1004;
const TAG_SNAPSHOT: u64 = 1005;

fn command_tag_name(tag: u64) -> &'static str {
    match tag {
        TAG_LOAD_FILE => "loadfile",
        TAG_SCRUB_SEEK => "seek (scrub)",
        TAG_EXACT_SEEK => "seek (exact)",
        TAG_FRAME_STEP => "frame-step",
        TAG_BACK_STEP => "frame-back-step",
        TAG_SNAPSHOT => "screenshot-to-file",
        _ => "command",
    }
}

const PROP_TIME_POS: u64 = 1;
const PROP_PAUSE: u64 = 2;
const PROP_DURATION: u64 = 3;
const PROP_DWIDTH: u64 = 4;
const PROP_DHEIGHT: u64 = 5;
const PROP_FPS: u64 = 6;
const PROP_EOF: u64 = 7;
const PROP_VOLUME: u64 = 8;
const PROP_MUTE: u64 = 9;
const PROP_SPEED: u64 = 10;

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub time_pos: f64,
    pub duration: f64,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub video_width: u32,
    pub video_height: u32,
    pub fps: f64,
    pub speed: f64,
    pub last_error: Option<String>,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            time_pos: 0.0,
            duration: 0.0,
            paused: true,
            volume: 100.0,
            muted: false,
            video_width: 0,
            video_height: 0,
            fps: 0.0,
            speed: 1.0,
            last_error: None,
        }
    }
}

pub struct MpvEngine {
    mpv: Mpv,
    preview_only: bool,
    file_loaded: bool,
    wakeup_ptr: Option<*mut egui::Context>,
    pending_scrub_target: Option<(f64, bool)>,
    last_scrub_target: Option<f64>,
    pending_exact_target: Option<f64>,
    pending_back_steps: u32,
    seek_in_flight: bool,
    awaiting_seek_restart: bool,
    seek_generation: u64,
    last_seek_sent: Instant,
    hr_seek_framedrop: bool,
    last_error: Option<String>,
    cached_time_pos: f64,
    cached_dwidth: u32,
    cached_dheight: u32,
    cached_duration: f64,
    cached_fps: f64,
    cached_volume: f64,
    cached_muted: bool,
    cached_paused: bool,
    cached_eof: bool,
    cached_speed: f64,
}

impl MpvEngine {
    pub fn new() -> Result<Self, String> {
        Self::init_with_mode(false)
    }

    /// Lightweight muted secondary decoder for lockstep 2-Up Trim Focus (zero audio/subtitle
    /// overhead, shared GPU hardware decode via `hwdec=auto-copy`).
    pub fn new_preview_only() -> Result<Self, String> {
        Self::init_with_mode(true)
    }

    fn init_with_mode(preview_only: bool) -> Result<Self, String> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            // `auto-copy` reliably engages NVDEC / D3D11VA inside embedded Windows OpenGL
            // without failing WGL_NV_DX_interop2 and silently dropping to CPU decode.
            let _ = init.set_option("hwdec", "auto-copy");
            let _ = init.set_option("vd-lavc-threads", "0");
            let _ = init.set_option("keepaspect", "yes");
            let _ = init.set_option("input-default-bindings", "no");
            let _ = init.set_option("osc", "no");
            let _ = init.set_option("keep-open", "yes");
            let _ = init.set_option("hr-seek", "yes");
            let _ = init.set_option("hr-seek-framedrop", if preview_only { "yes" } else { "no" });
            let _ = init.set_option("cache", "yes");
            let _ = init.set_option(
                "demuxer-readahead-secs",
                if preview_only { "2" } else { "5" },
            );
            let _ = init.set_option(
                "demuxer-max-bytes",
                if preview_only { "24MiB" } else { "48MiB" },
            );
            let _ = init.set_option(
                "demuxer-max-back-bytes",
                if preview_only { "24MiB" } else { "48MiB" },
            );
            if preview_only {
                let _ = init.set_option("aid", "no");
                let _ = init.set_option("sid", "no");
                let _ = init.set_option("ao", "null");
            } else {
                // Standard 200 ms audio buffer & smooth VO pacing for A/V clock stability
                let _ = init.set_option("audio-buffer", "0.2");
                let _ = init.set_option("audio-pitch-correction", "yes");
            }
            let _ = init.set_option("video-latency-hacks", "no");
            let _ = init.set_option("config", "no");
            let shader_cache = crate::config::mpv_shader_cache_dir();
            let _ = init.set_option(
                "gpu-shader-cache-dir",
                shader_cache.to_string_lossy().as_ref(),
            );
            let _ = init.set_option("load-scripts", "no");
            let _ = init.set_option("idle", "yes");
            let _ = init.set_option("terminal", "no");
            Ok(())
        })
        .map_err(|e| {
            eprintln!("[VMAX Cut] Failed to initialize libmpv2: {e:?}");
            "Could not start the video playback engine. Try reinstalling or restarting VMAX Cut."
                .to_string()
        })?;

        unsafe {
            let ctx = mpv.ctx.as_ptr();
            // Warnings/errors only (never verbose `-v` disk logging on the UI thread!)
            let _ = libmpv2_sys::mpv_request_log_messages(ctx, c"warn".as_ptr());

            // Event-driven property observers — eliminates all synchronous mpv_get_property FFI locks.
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_TIME_POS,
                c"time-pos".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_PAUSE,
                c"pause".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_FLAG,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_DURATION,
                c"duration".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_DWIDTH,
                c"dwidth".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_INT64,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_DHEIGHT,
                c"dheight".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_INT64,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_FPS,
                c"container-fps".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_EOF,
                c"eof-reached".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_FLAG,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_VOLUME,
                c"volume".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_MUTE,
                c"mute".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_FLAG,
            );
            let _ = libmpv2_sys::mpv_observe_property(
                ctx,
                PROP_SPEED,
                c"speed".as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
            );
        }

        Ok(Self {
            mpv,
            preview_only,
            file_loaded: false,
            wakeup_ptr: None,
            pending_scrub_target: None,
            last_scrub_target: None,
            pending_exact_target: None,
            pending_back_steps: 0,
            seek_in_flight: false,
            awaiting_seek_restart: false,
            seek_generation: 0,
            last_seek_sent: Instant::now(),
            hr_seek_framedrop: preview_only,
            last_error: None,
            cached_time_pos: 0.0,
            cached_dwidth: 0,
            cached_dheight: 0,
            cached_duration: 0.0,
            cached_fps: 0.0,
            cached_volume: 100.0,
            cached_muted: false,
            cached_paused: true,
            cached_eof: false,
            cached_speed: 1.0,
        })
    }

    /// Register `mpv_set_wakeup_callback` so libmpv wakes `egui` immediately when async
    /// seek replies or `PLAYBACK_RESTART` arrive—even while playback is paused.
    pub fn set_wakeup_ctx(&mut self, ctx: egui::Context) {
        if let Some(old) = self.wakeup_ptr.take() {
            unsafe {
                libmpv2_sys::mpv_set_wakeup_callback(
                    self.mpv.ctx.as_ptr(),
                    None,
                    std::ptr::null_mut(),
                );
                drop(Box::from_raw(old));
            }
        }
        let raw = Box::into_raw(Box::new(ctx));
        self.wakeup_ptr = Some(raw);
        unsafe extern "C" fn on_mpv_wakeup(data: *mut c_void) {
            if !data.is_null() {
                let ctx = unsafe { &*(data as *const egui::Context) };
                ctx.request_repaint();
            }
        }
        unsafe {
            libmpv2_sys::mpv_set_wakeup_callback(
                self.mpv.ctx.as_ptr(),
                Some(on_mpv_wakeup),
                raw.cast::<c_void>(),
            );
        }
    }

    pub fn is_seek_pending(&self) -> bool {
        self.seek_in_flight || self.awaiting_seek_restart
    }

    pub fn mpv_mut(&mut self) -> &mut Mpv {
        &mut self.mpv
    }

    fn exec_cmd_async_tagged(&self, reply_userdata: u64, args: &[&str]) -> Result<(), String> {
        let c_args: Vec<CString> = args
            .iter()
            .map(|s| {
                CString::new(*s).map_err(|e| {
                    eprintln!("[VMAX Cut] Invalid NUL in mpv arg: {e}");
                    "Could not open this path because it contains an unsupported character."
                        .to_string()
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(std::ptr::null());

        let status = unsafe {
            libmpv2_sys::mpv_command_async(self.mpv.ctx.as_ptr(), reply_userdata, ptrs.as_mut_ptr())
        };
        if status < 0 {
            eprintln!(
                "[VMAX Cut] mpv_command_async({:?}) failed: {}",
                args.first(),
                mpv_error_str(status)
            );
            return Err("Could not complete the playback command.".to_string());
        }
        Ok(())
    }

    fn set_flag_async(&self, name: &CStr, value: bool) {
        let mut v: c_int = i32::from(value);
        unsafe {
            let _ = libmpv2_sys::mpv_set_property_async(
                self.mpv.ctx.as_ptr(),
                0,
                name.as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_FLAG,
                (&mut v as *mut c_int).cast::<c_void>(),
            );
        }
    }

    fn set_double_async(&self, name: &CStr, mut value: f64) {
        unsafe {
            let _ = libmpv2_sys::mpv_set_property_async(
                self.mpv.ctx.as_ptr(),
                0,
                name.as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE,
                (&mut value as *mut f64).cast::<c_void>(),
            );
        }
    }

    fn set_i64_async(&self, name: &CStr, mut value: i64) {
        unsafe {
            let _ = libmpv2_sys::mpv_set_property_async(
                self.mpv.ctx.as_ptr(),
                0,
                name.as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_INT64,
                (&mut value as *mut i64).cast::<c_void>(),
            );
        }
    }

    fn set_str_async(&self, name: &CStr, value: &CStr) {
        let mut ptr: *const c_char = value.as_ptr();
        unsafe {
            let _ = libmpv2_sys::mpv_set_property_async(
                self.mpv.ctx.as_ptr(),
                0,
                name.as_ptr(),
                libmpv2_sys::mpv_format_MPV_FORMAT_STRING,
                (&mut ptr as *mut *const c_char).cast::<c_void>(),
            );
        }
    }

    /// Drain all pending libmpv events & property-change notifications without blocking.
    pub fn drain_events(&mut self) {
        unsafe {
            loop {
                let ev = libmpv2_sys::mpv_wait_event(self.mpv.ctx.as_ptr(), 0.0);
                if ev.is_null() || (*ev).event_id == libmpv2_sys::mpv_event_id_MPV_EVENT_NONE {
                    break;
                }
                match (*ev).event_id {
                    libmpv2_sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
                        let prop = (*ev).data as *const libmpv2_sys::mpv_event_property;
                        if prop.is_null() || (*prop).data.is_null() {
                            continue;
                        }
                        match (*ev).reply_userdata {
                            PROP_TIME_POS
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE =>
                            {
                                if !self.awaiting_seek_restart {
                                    let v = *((*prop).data as *const f64);
                                    if v.is_finite() {
                                        self.cached_time_pos = v.max(0.0);
                                    }
                                }
                            }
                            PROP_PAUSE
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_FLAG =>
                            {
                                self.cached_paused = *((*prop).data as *const c_int) != 0;
                            }
                            PROP_DURATION
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE =>
                            {
                                let v = *((*prop).data as *const f64);
                                if v.is_finite() && v > 0.0 {
                                    self.cached_duration = v;
                                }
                            }
                            PROP_DWIDTH
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_INT64 =>
                            {
                                let v = *((*prop).data as *const i64);
                                if v > 0 {
                                    self.cached_dwidth = v as u32;
                                }
                            }
                            PROP_DHEIGHT
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_INT64 =>
                            {
                                let v = *((*prop).data as *const i64);
                                if v > 0 {
                                    self.cached_dheight = v as u32;
                                }
                            }
                            PROP_FPS
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE =>
                            {
                                let v = *((*prop).data as *const f64);
                                if v.is_finite() && v > 0.0 {
                                    self.cached_fps = v;
                                }
                            }
                            PROP_EOF
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_FLAG =>
                            {
                                self.cached_eof = *((*prop).data as *const c_int) != 0;
                            }
                            PROP_VOLUME
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE =>
                            {
                                let v = *((*prop).data as *const f64);
                                if v.is_finite() {
                                    self.cached_volume = v.clamp(0.0, 150.0);
                                }
                            }
                            PROP_MUTE
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_FLAG =>
                            {
                                self.cached_muted = *((*prop).data as *const c_int) != 0;
                            }
                            PROP_SPEED
                                if (*prop).format == libmpv2_sys::mpv_format_MPV_FORMAT_DOUBLE =>
                            {
                                let v = *((*prop).data as *const f64);
                                if v.is_finite() && v > 0.0 {
                                    self.cached_speed = v;
                                }
                            }
                            _ => {}
                        }
                    }
                    libmpv2_sys::mpv_event_id_MPV_EVENT_LOG_MESSAGE => {
                        let log = (*ev).data as *const libmpv2_sys::mpv_event_log_message;
                        if !log.is_null() && !(*log).text.is_null() {
                            let prefix = if (*log).prefix.is_null() {
                                "mpv"
                            } else {
                                CStr::from_ptr((*log).prefix).to_str().unwrap_or("mpv")
                            };
                            let text = CStr::from_ptr((*log).text).to_string_lossy();
                            eprint!("[mpv/{prefix}] {text}");
                        }
                    }
                    libmpv2_sys::mpv_event_id_MPV_EVENT_FILE_LOADED => {
                        self.file_loaded = true;
                        self.last_error = None;
                        if !self.seek_in_flight {
                            self.dispatch_next_pending();
                        }
                    }
                    libmpv2_sys::mpv_event_id_MPV_EVENT_END_FILE => {
                        let ef = (*ev).data as *const libmpv2_sys::mpv_event_end_file;
                        if !ef.is_null()
                            && (*ef).reason
                                == libmpv2_sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR
                        {
                            self.file_loaded = false;
                            eprintln!(
                                "[VMAX Cut] mpv failed to load/play file: {}",
                                mpv_error_str((*ef).error)
                            );
                            self.last_error = Some(
                                "Could not play this video file. It may be corrupted or unsupported."
                                    .to_string(),
                            );
                        }
                    }
                    libmpv2_sys::mpv_event_id_MPV_EVENT_PLAYBACK_RESTART => {
                        self.awaiting_seek_restart = false;
                    }
                    libmpv2_sys::mpv_event_id_MPV_EVENT_COMMAND_REPLY => {
                        let tag = (*ev).reply_userdata;
                        if tag == TAG_SCRUB_SEEK || tag == TAG_EXACT_SEEK || tag == TAG_BACK_STEP {
                            self.seek_in_flight = false;
                            if (*ev).error < 0
                                || (self.pending_exact_target.is_none()
                                    && self.pending_scrub_target.is_none()
                                    && self.pending_back_steps == 0)
                            {
                                self.awaiting_seek_restart = false;
                            }
                            if self.file_loaded {
                                self.dispatch_next_pending();
                            }
                        }
                        if (*ev).error < 0 {
                            let role = if self.preview_only { "preview" } else { "main" };
                            let cmd = command_tag_name(tag);
                            if tag == TAG_BACK_STEP {
                                // `frame-back-step` can return MPV_ERROR_COMMAND near GOP/stream start;
                                // fall back gracefully with a 1-frame exact seek when above t=0.
                                let fps = if self.cached_fps > 1.0 {
                                    self.cached_fps
                                } else {
                                    24.0
                                };
                                let fallback_t = (self.cached_time_pos - (1.0 / fps)).max(0.0);
                                if self.file_loaded
                                    && self.cached_time_pos > 1e-3
                                    && !self.seek_in_flight
                                {
                                    self.dispatch_exact_seek(fallback_t);
                                }
                            } else if tag == TAG_FRAME_STEP {
                                // Benign at stream end when stepping forward past final frame.
                                self.awaiting_seek_restart = false;
                            } else {
                                eprintln!(
                                    "[VMAX Cut] mpv ({role}) async {cmd} error ({}): {}",
                                    (*ev).error,
                                    mpv_error_str((*ev).error)
                                );
                                self.last_error =
                                    Some("Playback command failed. Try seeking again.".to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let path_str = path.to_string_lossy();
        self.file_loaded = false;
        self.pending_scrub_target = None;
        self.last_scrub_target = None;
        self.pending_exact_target = None;
        self.pending_back_steps = 0;
        self.seek_in_flight = false;
        self.awaiting_seek_restart = false;
        self.seek_generation = self.seek_generation.wrapping_add(1);
        self.last_error = None;
        self.cached_time_pos = 0.0;
        self.cached_dwidth = 0;
        self.cached_dheight = 0;
        self.cached_duration = 0.0;
        self.cached_fps = 0.0;
        self.cached_paused = true;
        self.cached_eof = false;
        self.cached_speed = 1.0;
        self.set_double_async(c"speed", 1.0);
        self.set_flag_async(c"pause", true);
        self.exec_cmd_async_tagged(TAG_LOAD_FILE, &["loadfile", path_str.as_ref(), "replace"])?;
        Ok(())
    }

    pub fn toggle_pause(&mut self) {
        if self.cached_paused {
            if self.cached_eof {
                self.seek_exact(0.0);
                self.cached_eof = false;
            }
            self.cached_paused = false;
            self.set_flag_async(c"pause", false);
        } else {
            self.cached_paused = true;
            self.set_flag_async(c"pause", true);
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.cached_paused != paused {
            self.cached_paused = paused;
            self.set_flag_async(c"pause", paused);
        }
    }

    /// Keep seek targets passed to `mpv` strictly inside decodable media bounds so
    /// `absolute+exact` seeks at exact `duration` don't overshoot EOF and fail with `-13`.
    fn clamp_mpv_seek_target(&self, target_sec: f64) -> f64 {
        let t = target_sec.max(0.0);
        if self.cached_duration > 0.05 {
            let end_margin = if self.cached_fps > 1.0 {
                (0.5 / self.cached_fps).clamp(0.005, 0.025)
            } else {
                0.01
            };
            t.min((self.cached_duration - end_margin).max(0.0))
        } else {
            t
        }
    }

    fn exact_seek_mpv_target(&self, target_sec: f64) -> f64 {
        let t = target_sec.max(0.0);
        let biased = if t > 0.0 {
            let bias = if self.cached_fps > 1.0 {
                (0.15 / self.cached_fps).clamp(0.0005, 0.002)
            } else {
                0.001
            };
            t + bias
        } else {
            0.0
        };
        self.clamp_mpv_seek_target(biased)
    }

    /// Frame step forward (instant decoder-queue pop) or backward (single-flight coalesced to prevent GOP pileup).
    pub fn frame_step(&mut self, forward: bool) {
        self.cached_paused = true;
        if !self.file_loaded {
            return;
        }
        if forward {
            self.pending_back_steps = 0;
            let frame_step = 1.0 / self.cached_fps.max(24.0);
            if self.cached_eof
                || (self.cached_duration > 0.05
                    && self.cached_time_pos >= self.cached_duration - frame_step * 0.5)
            {
                return;
            }
            let _ = self.exec_cmd_async_tagged(TAG_FRAME_STEP, &["frame-step"]);
            return;
        }
        self.pending_scrub_target = None;
        if self.cached_eof {
            let frame_step = 1.0 / self.cached_fps.max(24.0);
            self.seek_exact((self.cached_time_pos - frame_step).max(0.0));
            return;
        }
        if !self.seek_in_flight && self.cached_time_pos <= 1e-4 {
            return;
        }
        if !self.seek_in_flight {
            self.dispatch_back_step();
        } else {
            self.pending_back_steps = self.pending_back_steps.saturating_add(1);
        }
    }

    /// Coalesced relative seek: rapid taps accumulate into one single-flight exact seek (no backward lag tail).
    pub fn seek_relative(&mut self, delta_sec: f64) -> f64 {
        self.pending_back_steps = 0;
        let base = self.pending_exact_target.unwrap_or(self.cached_time_pos);
        let max_d = if self.cached_duration > 0.0 {
            self.cached_duration
        } else {
            f64::MAX
        };
        let target = (base + delta_sec).clamp(0.0, max_d);
        self.seek_exact(target);
        target
    }

    fn dispatch_back_step(&mut self) {
        if !self.file_loaded || self.cached_time_pos <= 1e-4 {
            return;
        }
        self.set_hr_seek_framedrop(false);
        self.seek_in_flight = true;
        self.awaiting_seek_restart = true;
        self.seek_generation = self.seek_generation.wrapping_add(1);
        self.last_seek_sent = Instant::now();
        let _ = self.exec_cmd_async_tagged(TAG_BACK_STEP, &["frame-back-step"]);
    }

    fn dispatch_next_pending(&mut self) {
        if !self.file_loaded {
            return;
        }
        if let Some(exact_t) = self.pending_exact_target.take() {
            self.pending_back_steps = 0;
            self.dispatch_exact_seek(exact_t);
        } else if self.pending_back_steps > 0 {
            let steps = std::mem::take(&mut self.pending_back_steps);
            if steps == 1 {
                self.dispatch_back_step();
            } else {
                let fps = if self.cached_fps > 1.0 {
                    self.cached_fps
                } else {
                    24.0
                };
                let target = (self.cached_time_pos - (f64::from(steps) / fps)).max(0.0);
                self.dispatch_exact_seek(target);
            }
        } else if let Some((scrub_t, exact)) = self.pending_scrub_target.take() {
            if exact {
                self.dispatch_exact_seek_scrub(scrub_t);
            } else {
                self.dispatch_scrub_seek(scrub_t);
            }
        }
    }

    fn set_hr_seek_framedrop(&mut self, allow_drop: bool) {
        if self.hr_seek_framedrop != allow_drop {
            self.hr_seek_framedrop = allow_drop;
            self.set_flag_async(c"hr-seek-framedrop", allow_drop);
        }
    }

    fn dispatch_scrub_seek(&mut self, target_sec: f64) {
        let t = target_sec.max(0.0);
        if !self.file_loaded {
            self.pending_scrub_target = Some((t, false));
            return;
        }
        let mpv_t = self.clamp_mpv_seek_target(t);
        self.set_hr_seek_framedrop(true);
        self.seek_in_flight = true;
        self.awaiting_seek_restart = true;
        self.cached_eof = false;
        self.seek_generation = self.seek_generation.wrapping_add(1);
        self.last_seek_sent = Instant::now();
        self.last_scrub_target = Some(t);
        self.cached_time_pos = t;
        let arg = format!("{mpv_t:.6}");
        let _ = self.exec_cmd_async_tagged(TAG_SCRUB_SEEK, &["seek", &arg, "absolute+keyframes"]);
    }

    fn dispatch_exact_seek_scrub(&mut self, target_sec: f64) {
        let t = target_sec.max(0.0);
        if !self.file_loaded {
            self.pending_scrub_target = Some((t, true));
            return;
        }
        let mpv_t = self.exact_seek_mpv_target(t);
        self.set_hr_seek_framedrop(true);
        self.seek_in_flight = true;
        self.awaiting_seek_restart = true;
        self.cached_eof = false;
        self.seek_generation = self.seek_generation.wrapping_add(1);
        self.last_seek_sent = Instant::now();
        self.last_scrub_target = Some(t);
        self.cached_time_pos = t;
        let arg = format!("{mpv_t:.9}");
        let _ = self.exec_cmd_async_tagged(TAG_SCRUB_SEEK, &["seek", &arg, "absolute+exact"]);
    }

    fn dispatch_exact_seek(&mut self, target_sec: f64) {
        let t = target_sec.max(0.0);
        if !self.file_loaded {
            self.pending_exact_target = Some(t);
            return;
        }
        let mpv_t = self.exact_seek_mpv_target(t);
        self.set_hr_seek_framedrop(false);
        self.seek_in_flight = true;
        self.awaiting_seek_restart = true;
        self.cached_eof = false;
        self.seek_generation = self.seek_generation.wrapping_add(1);
        self.last_seek_sent = Instant::now();
        self.cached_time_pos = t;
        let arg = format!("{mpv_t:.9}");
        let _ = self.exec_cmd_async_tagged(TAG_EXACT_SEEK, &["seek", &arg, "absolute+exact"]);
    }

    /// Single-flight latest-seek-wins scrub: uses `absolute+keyframes` when zoomed out, or
    /// `absolute+exact` when zoomed in / trimming so intra-GOP frames never freeze.
    pub fn seek_scrub_throttled(&mut self, target_sec: f64, exact_intra_gop: bool) {
        let t = target_sec.max(0.0);
        let dedup_eps = if exact_intra_gop { 0.001 } else { 0.01 };
        if let Some(prev) = self.last_scrub_target
            && (t - prev).abs() < dedup_eps
        {
            return;
        }
        if !self.file_loaded || self.seek_in_flight {
            self.pending_scrub_target = Some((t, exact_intra_gop));
        } else {
            self.pending_scrub_target = None;
            if exact_intra_gop {
                self.dispatch_exact_seek_scrub(t);
            } else {
                self.dispatch_scrub_seek(t);
            }
        }
    }

    /// Flush any pending scrub or exact seek when in-flight seek clears or hits safety timeout.
    pub fn flush_pending_scrub(&mut self) {
        if !self.file_loaded {
            return;
        }
        if self.seek_in_flight && self.last_seek_sent.elapsed() > Duration::from_millis(450) {
            self.seek_in_flight = false;
            self.awaiting_seek_restart = false;
        }
        if !self.seek_in_flight {
            self.dispatch_next_pending();
        }
    }

    /// Exact seek fired on mouse release or explicit timecode/inspector jump.
    pub fn seek_exact(&mut self, target_sec: f64) {
        let t = target_sec.max(0.0);
        self.pending_scrub_target = None;
        self.last_scrub_target = None;
        self.pending_back_steps = 0;
        self.cached_time_pos = t;
        if !self.file_loaded || self.seek_in_flight {
            self.pending_exact_target = Some(t);
            if self.file_loaded {
                self.awaiting_seek_restart = true;
            }
        } else {
            self.pending_exact_target = None;
            self.dispatch_exact_seek(t);
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        let clamped = speed.clamp(0.25, 4.0);
        self.cached_speed = clamped;
        self.set_double_async(c"speed", clamped);
    }

    pub fn set_volume(&mut self, volume: f64) {
        let vol = volume.clamp(0.0, 150.0);
        self.cached_volume = vol;
        self.set_double_async(c"volume", vol);
        if vol > 0.0 && self.cached_muted {
            self.cached_muted = false;
            self.set_flag_async(c"mute", false);
        }
    }

    pub fn toggle_mute(&mut self) {
        let muted = !self.cached_muted;
        self.cached_muted = muted;
        self.set_flag_async(c"mute", muted);
    }

    /// Select an `mpv` track (`aid` / `sid`). `TrackInfo::track_id` is 0-based (matching FFmpeg
    /// stream-type indices), whereas `mpv` track IDs are 1-based (`0` means `"no"` / disabled).
    pub fn set_track(&self, prop: &str, track_id: Option<i64>) {
        let Ok(c_prop) = CString::new(prop) else {
            return;
        };
        match track_id {
            Some(id) => self.set_i64_async(&c_prop, id.saturating_add(1)),
            None => self.set_str_async(&c_prop, c"no"),
        }
    }

    pub fn save_snapshot(&self, output_path: &Path) -> Result<(), String> {
        if !self.file_loaded {
            return Err("Load a video before saving a snapshot.".to_string());
        }
        let path_str = output_path.to_string_lossy();
        self.exec_cmd_async_tagged(
            TAG_SNAPSHOT,
            &["screenshot-to-file", path_str.as_ref(), "video"],
        )
    }

    /// Zero-blocking snapshot read: drains async property-change events and returns cached state.
    pub fn poll_snapshot(&mut self) -> PlaybackSnapshot {
        self.drain_events();
        PlaybackSnapshot {
            time_pos: self.cached_time_pos,
            duration: self.cached_duration,
            paused: self.cached_paused,
            volume: self.cached_volume,
            muted: self.cached_muted,
            video_width: self.cached_dwidth,
            video_height: self.cached_dheight,
            fps: self.cached_fps,
            speed: self.cached_speed,
            last_error: self.last_error.clone(),
        }
    }
}

impl Drop for MpvEngine {
    fn drop(&mut self) {
        if let Some(ptr) = self.wakeup_ptr.take() {
            unsafe {
                libmpv2_sys::mpv_set_wakeup_callback(
                    self.mpv.ctx.as_ptr(),
                    None,
                    std::ptr::null_mut(),
                );
                drop(Box::from_raw(ptr));
            }
        }
    }
}

fn mpv_error_str(code: i32) -> String {
    unsafe {
        let ptr = libmpv2_sys::mpv_error_string(code);
        if ptr.is_null() {
            format!("code {code}")
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}
