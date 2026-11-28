//! OpenGL FBO + texture renderer for zero-copy `libmpv2` compositing inside `egui_glow` (Audit Fix #1).
//!
//! Renders `libmpv` into an offscreen RGBA8 OpenGL FBO via `mpv_render_context` with
//! `BlockForTargetTime(false)`, `render_ctx.update()` acknowledgment, and zero per-frame
//! `glGetError()` GPU pipeline stalls.

use std::ffi::c_void;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glow::HasContext;
use libmpv2::Mpv;
use libmpv2::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};

pub struct MpvGlRenderer {
    render_ctx: Option<RenderContext>,
    fbo: glow::Framebuffer,
    texture: glow::NativeTexture,
    width: i32,
    height: i32,
    needs_redraw: Arc<AtomicBool>,
    clear_pending: Arc<AtomicBool>,
}

// SAFETY: `MpvGlRenderer` is only accessed on the single OpenGL UI/render thread
// behind an `Arc<Mutex<_>>` to satisfy `egui_glow::CallbackFn`'s `Send + Sync` bound.
unsafe impl Send for MpvGlRenderer {}

impl MpvGlRenderer {
    /// Initialize `mpv_render_context` on the active `egui_glow` OpenGL context.
    pub fn new(
        mpv: &mut Mpv,
        gl: &glow::Context,
        get_proc_address: impl Fn(&str) -> *const c_void + Send + Sync + 'static,
        egui_ctx: egui::Context,
        initial_width: i32,
        initial_height: i32,
    ) -> Result<Self, String> {
        let width = initial_width.max(16);
        let height = initial_height.max(16);

        let (fbo, texture) = unsafe { create_fbo_and_texture(gl, width, height)? };

        let loader: ProcAddressFn = Box::new(get_proc_address);
        let mut render_ctx = RenderContext::new(
            unsafe { mpv.ctx.as_mut() },
            vec![
                RenderParam::ApiType(RenderParamApiType::OpenGl),
                RenderParam::InitParams(OpenGLInitParams {
                    get_proc_address: gl_get_proc_address,
                    ctx: loader,
                }),
                RenderParam::BlockForTargetTime(false),
            ],
        )
        .map_err(|e| {
            eprintln!("[VMAX Cut] Failed to initialize libmpv OpenGL render context: {e:?}");
            "Could not initialize hardware video rendering. Try updating your graphics drivers or restarting VMAX Cut.".to_string()
        })?;

        let needs_redraw = Arc::new(AtomicBool::new(true));
        let redraw_flag = Arc::clone(&needs_redraw);
        render_ctx.set_update_callback(move || {
            redraw_flag.store(true, Ordering::Release);
            egui_ctx.request_repaint();
        });

        Ok(Self {
            render_ctx: Some(render_ctx),
            fbo,
            texture,
            width,
            height,
            needs_redraw,
            clear_pending: Arc::new(AtomicBool::new(true)),
        })
    }

    /// Force a black FBO clear and fresh `libmpv` redraw (called when switching videos).
    pub fn invalidate(&self) {
        self.clear_pending.store(true, Ordering::Release);
        self.needs_redraw.store(true, Ordering::Release);
    }

    /// Resize the backing OpenGL texture if viewport pixel dimensions changed.
    pub fn ensure_size(&mut self, gl: &glow::Context, width: i32, height: i32) {
        let w = width.max(16);
        let h = height.max(16);
        if w == self.width && h == self.height {
            return;
        }
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.width = w;
        self.height = h;
        self.clear_pending.store(true, Ordering::Release);
        self.needs_redraw.store(true, Ordering::Release);
    }

    /// Render the latest video frame into our FBO (only when updated) and blit it without GPU stalls.
    pub fn render_and_blit(
        &mut self,
        gl: &glow::Context,
        dst_left: i32,
        dst_bottom: i32,
        dst_width: i32,
        dst_height: i32,
        force_render: bool,
    ) {
        if dst_width <= 0 || dst_height <= 0 || self.render_ctx.is_none() {
            return;
        }
        self.ensure_size(gl, dst_width, dst_height);

        let Some(render_ctx) = self.render_ctx.as_mut() else {
            return;
        };

        // Acknowledge update callback and unblock vo_libmpv by polling update flags.
        let update_flags = render_ctx.update().unwrap_or(0);
        let has_new_frame = (update_flags
            & (libmpv2_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u32))
            != 0;

        unsafe {
            let prev_draw_fbo_id = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let prev_draw_fbo =
                NonZeroU32::new(prev_draw_fbo_id as u32).map(glow::NativeFramebuffer);

            if self.clear_pending.swap(false, Ordering::AcqRel) {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, self.width, self.height);
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
                gl.bind_framebuffer(glow::FRAMEBUFFER, prev_draw_fbo);
            }

            let do_render =
                self.needs_redraw.swap(false, Ordering::AcqRel) || has_new_frame || force_render;
            if do_render {
                let fbo_id = self.fbo.0.get() as i32;
                let _ = render_ctx.render::<()>(fbo_id, self.width, self.height, true);
            }

            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw_fbo);
            let filter = if self.width == dst_width && self.height == dst_height {
                glow::NEAREST
            } else {
                glow::LINEAR
            };
            gl.blit_framebuffer(
                0,
                0,
                self.width,
                self.height,
                dst_left,
                dst_bottom,
                dst_left + dst_width,
                dst_bottom + dst_height,
                glow::COLOR_BUFFER_BIT,
                filter,
            );
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_draw_fbo);
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        // Free mpv_render_context while the OpenGL context is still current and
        // before MpvEngine drops (mpv_terminate_destroy), preventing exit crashes.
        let _ = self.render_ctx.take();
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.texture);
        }
    }
}

/// Cross-platform OpenGL symbol loader for `libmpv2::render::OpenGLInitParams`.
#[cfg(windows)]
pub fn platform_get_proc_address(name: &str) -> *const c_void {
    use std::ffi::CString;

    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglGetProcAddress(lpsz_proc: *const i8) -> *const c_void;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lp_module_name: *const i8) -> *const c_void;
        fn GetProcAddress(h_module: *const c_void, lp_proc_name: *const i8) -> *const c_void;
    }

    let Ok(c_name) = CString::new(name) else {
        return std::ptr::null();
    };
    unsafe {
        let p = wglGetProcAddress(c_name.as_ptr());
        if !p.is_null() && p as usize > 3 && p as isize != -1 {
            return p;
        }
        let opengl32 = GetModuleHandleA(c"opengl32.dll".as_ptr());
        if !opengl32.is_null() {
            return GetProcAddress(opengl32, c_name.as_ptr());
        }
        std::ptr::null()
    }
}

#[cfg(not(windows))]
pub fn platform_get_proc_address(name: &str) -> *const c_void {
    use std::ffi::CString;

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const i8) -> *mut c_void;
    }
    let Ok(c_name) = CString::new(name) else {
        return std::ptr::null();
    };
    #[cfg(target_os = "macos")]
    let rtld_default = (-2isize) as *mut c_void;
    #[cfg(not(target_os = "macos"))]
    let rtld_default = std::ptr::null_mut();

    unsafe { dlsym(rtld_default, c_name.as_ptr()) as *const c_void }
}

unsafe fn create_fbo_and_texture(
    gl: &glow::Context,
    width: i32,
    height: i32,
) -> Result<(glow::Framebuffer, glow::NativeTexture), String> {
    unsafe {
        let texture = gl.create_texture().map_err(|e| {
            eprintln!("[VMAX Cut] gl.create_texture failed: {e}");
            "Could not allocate video rendering surface. Try restarting VMAX Cut.".to_string()
        })?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            width,
            height,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );

        let fbo = gl.create_framebuffer().map_err(|e| {
            eprintln!("[VMAX Cut] gl.create_framebuffer failed: {e}");
            "Could not initialize hardware video rendering. Try restarting VMAX Cut.".to_string()
        })?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.bind_texture(glow::TEXTURE_2D, None);

        if status != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(texture);
            eprintln!("[VMAX Cut] Incomplete OpenGL FBO status: 0x{status:X}");
            return Err(
                "Could not initialize hardware video rendering. Try updating your graphics drivers or restarting VMAX Cut."
                    .to_string(),
            );
        }
        Ok((fbo, texture))
    }
}

type ProcAddressFn = Box<dyn Fn(&str) -> *const c_void + Send + Sync>;

fn gl_get_proc_address(ctx: &ProcAddressFn, name: &str) -> *mut c_void {
    ctx(name) as *mut c_void
}
