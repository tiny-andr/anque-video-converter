//! Lazy, self-contained libmpv preview engine for the 剪辑 window.
//!
//! Nothing in this module runs at application start-up. `PreviewEngine::open`
//! loads `libmpv-2.dll` on demand, creates one mpv instance and an OpenGL
//! render context, and draws the current video frame straight into an
//! off-screen FBO which is then blitted into egui's bound framebuffer inside a
//! glow paint callback. No frame is ever copied back to system memory and no
//! video file is read as a whole: mpv streams packets, bounded by its demuxer
//! cache, and keeps only a handful of decoded frames alive.
//!
//! The engine must be opened from inside the eframe update closure (the glow
//! OpenGL context is current there). Call `release_gl` before dropping it when
//! a glow context is available, then drop it: `Drop` destroys the mpv/render
//! handles and unloads the DLL when the last paint callback has been released.
//! A user leaving the 剪辑 window simply drops the engine; no global state or
//! background thread survives.

#![allow(non_snake_case)]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use eframe::egui_glow::CallbackFn;
use eframe::glow::{self, HasContext as _};

// --------------------------------------------------------------- libmpv C API

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;

#[repr(C)]
struct MpvRenderParam {
    type_: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

/// Raw function table resolved from the DLL at runtime. `hmod` is stored as an
/// integer so the table is plain `Copy + Send + Sync` data.
#[derive(Clone, Copy)]
struct Ffi {
    hmod: usize,
    create: unsafe extern "C" fn() -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminate_destroy: unsafe extern "C" fn(*mut c_void),
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    get_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render_render: unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int,
    render_free: unsafe extern "C" fn(*mut c_void),
}

#[cfg(windows)]
mod sys {
    use super::*;
    use std::os::windows::ffi::OsStrExt;

    pub type Hmodule = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn LoadLibraryW(name: *const u16) -> Hmodule;
        pub fn GetProcAddress(module: Hmodule, name: *const c_char) -> *const c_void;
        pub fn FreeLibrary(module: Hmodule) -> c_int;
        pub fn GetModuleHandleW(name: *const u16) -> Hmodule;
    }

    pub fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Resolver handed to libmpv when it creates its OpenGL renderer.
    /// `opengl32.dll` is resolved at runtime (not a static import) so the app
    /// can choose the bundled Mesa module on machines without OpenGL 2.0.
    pub unsafe extern "C" fn gl_proc(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
        let module = GetModuleHandleW(wide("opengl32.dll").as_ptr());
        if module.is_null() {
            return std::ptr::null_mut();
        }
        let wgl_ptr = GetProcAddress(module, b"wglGetProcAddress\0".as_ptr() as *const c_char);
        if !wgl_ptr.is_null() {
            let wgl_get_proc_address: unsafe extern "system" fn(*const c_char) -> *mut c_void = std::mem::transmute(wgl_ptr);
            let p = wgl_get_proc_address(name);
            if !p.is_null() && p != usize::MAX as *mut c_void && p != 1 as *mut c_void && p != 2 as *mut c_void && p != 3 as *mut c_void {
                return p;
            }
        }
        GetProcAddress(module, name) as *mut c_void
    }
}

/// Where the DLL is looked for, in order. Kept explicit so the bundled copy is
/// never hard-wired to a machine-specific path.
pub fn library_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(explicit) = std::env::var_os("ANQUE_LIBMPV_PATH") {
        if !explicit.is_empty() {
            out.push(PathBuf::from(explicit));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("libmpv-2.dll"));
            out.push(dir.join("libmpv").join("libmpv-2.dll"));
            out.push(dir.join("mpv").join("libmpv-2.dll"));
            out.push(dir.join("ffmpeg").join("libmpv-2.dll"));
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    out.push(manifest.join("vendor").join("libmpv").join("libmpv-2.dll"));
    out.push(manifest.join("vendor").join("ffmpeg").join("libmpv-2.dll"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if !local.is_empty() {
            out.push(PathBuf::from(local).join("anque-video-converter").join("runtime").join("libmpv-2.dll"));
        }
    }
    out
}

fn locate_library() -> Option<PathBuf> {
    library_candidates().into_iter().find(|p| p.is_file())
}

/// True when a runtime `libmpv-2.dll` can be found. Cheap: only checks paths.
pub fn library_available() -> bool {
    locate_library().is_some()
}

#[cfg(windows)]
unsafe fn load_ffi(path: &Path) -> Result<Ffi, String> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let hmod = sys::LoadLibraryW(wide.as_ptr());
    if hmod.is_null() {
        return Err(format!("无法加载 libmpv 运行库：{}", path.display()));
    }
    macro_rules! sym {
        ($name:literal, $ty:ty) => {{
            let raw = sys::GetProcAddress(hmod, concat!($name, "\0").as_ptr() as *const c_char);
            if raw.is_null() {
                sys::FreeLibrary(hmod);
                return Err(format!("libmpv 缺少导出符号 {}", $name));
            }
            std::mem::transmute::<*const c_void, $ty>(raw)
        }};
    }
    Ok(Ffi {
        hmod: hmod as usize,
        create: sym!("mpv_create", unsafe extern "C" fn() -> *mut c_void),
        initialize: sym!("mpv_initialize", unsafe extern "C" fn(*mut c_void) -> c_int),
        terminate_destroy: sym!("mpv_terminate_destroy", unsafe extern "C" fn(*mut c_void)),
        set_option_string: sym!("mpv_set_option_string", unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int),
        set_property_string: sym!("mpv_set_property_string", unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int),
        get_property: sym!("mpv_get_property", unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int),
        command: sym!("mpv_command", unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int),
        error_string: sym!("mpv_error_string", unsafe extern "C" fn(c_int) -> *const c_char),
        render_create: sym!("mpv_render_context_create", unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int),
        render_set_update_callback: sym!("mpv_render_context_set_update_callback", unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void)),
        render_render: sym!("mpv_render_context_render", unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int),
        render_free: sym!("mpv_render_context_free", unsafe extern "C" fn(*mut c_void)),
    })
}

impl Ffi {
    fn err(&self, code: c_int) -> String {
        if code >= 0 {
            return String::new();
        }
        unsafe {
            let p = (self.error_string)(code);
            if p.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

// --------------------------------------------------------------- GL resources

struct GlTarget {
    texture: glow::NativeTexture,
    fbo: glow::NativeFramebuffer,
    width: i32,
    height: i32,
}

unsafe fn delete_target(gl: &glow::Context, target: GlTarget) {
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    gl.delete_framebuffer(target.fbo);
    gl.delete_texture(target.texture);
}

/// Make sure the off-screen render target matches the widget's physical pixel
/// size. The texture is RGBA8, the least surprising format for every GL 3
/// driver mpv's renderer can run on.
unsafe fn ensure_target(gl: &glow::Context, slot: &mut Option<GlTarget>, width: i32, height: i32) -> Result<GlTarget, String> {
    if let Some(t) = slot.as_ref() {
        if t.width == width && t.height == height {
            return Ok(GlTarget { texture: t.texture, fbo: t.fbo, width, height });
        }
    }
    if let Some(old) = slot.take() {
        delete_target(gl, old);
    }
    let texture = gl.create_texture().map_err(|e| format!("libmpv 预览无法创建纹理：{e}"))?;
    let fbo = match gl.create_framebuffer() {
        Ok(f) => f,
        Err(e) => {
            gl.delete_texture(texture);
            return Err(format!("libmpv 预览无法创建 FBO：{e}"));
        }
    };
    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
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
    gl.bind_texture(glow::TEXTURE_2D, None);
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
    let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
    gl.clear_color(0.0, 0.0, 0.0, 1.0);
    gl.clear(glow::COLOR_BUFFER_BIT);
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    if status != glow::FRAMEBUFFER_COMPLETE {
        gl.delete_framebuffer(fbo);
        gl.delete_texture(texture);
        return Err("libmpv 预览的 OpenGL FBO 不完整".into());
    }
    let target = GlTarget { texture, fbo, width, height };
    *slot = Some(GlTarget { texture, fbo, width, height });
    Ok(target)
}

// ------------------------------------------------------------------- engine

struct Inner {
    ffi: Ffi,
    mpv: AtomicPtr<c_void>,
    render: AtomicPtr<c_void>,
    alive: AtomicBool,
    wake: Box<egui::Context>,
    gl_target: Mutex<Option<GlTarget>>,
}

unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl Inner {
    fn handle(&self) -> Option<*mut c_void> {
        let p = self.mpv.load(Ordering::SeqCst);
        if p.is_null() {
            None
        } else {
            Some(p)
        }
    }

    fn run_command(&self, args: &[&str]) -> Result<(), String> {
        let Some(mpv) = self.handle() else { return Err("预览引擎已关闭".into()) };
        let owned: Vec<CString> = args.iter().filter_map(|a| CString::new(*a).ok()).collect();
        if owned.len() != args.len() {
            return Err("预览命令包含无效字符".into());
        }
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let code = unsafe { (self.ffi.command)(mpv, ptrs.as_ptr()) };
        if code < 0 {
            Err(self.ffi.err(code))
        } else {
            Ok(())
        }
    }

    fn set_string(&self, name: &str, value: &str) -> Result<(), String> {
        let Some(mpv) = self.handle() else { return Err("预览引擎已关闭".into()) };
        let k = CString::new(name).map_err(|_| "无效属性名".to_string())?;
        let v = CString::new(value).map_err(|_| "无效属性值".to_string())?;
        let code = unsafe { (self.ffi.set_property_string)(mpv, k.as_ptr(), v.as_ptr()) };
        if code < 0 {
            Err(self.ffi.err(code))
        } else {
            Ok(())
        }
    }

    fn get_double(&self, name: &str) -> Option<f64> {
        let mpv = self.handle()?;
        let k = CString::new(name).ok()?;
        let mut out = 0.0f64;
        let code = unsafe { (self.ffi.get_property)(mpv, k.as_ptr(), MPV_FORMAT_DOUBLE, &mut out as *mut f64 as *mut c_void) };
        if code >= 0 && out.is_finite() {
            Some(out)
        } else {
            None
        }
    }

    fn get_flag(&self, name: &str) -> Option<bool> {
        let mpv = self.handle()?;
        let k = CString::new(name).ok()?;
        let mut out: c_int = 0;
        let code = unsafe { (self.ffi.get_property)(mpv, k.as_ptr(), MPV_FORMAT_FLAG, &mut out as *mut c_int as *mut c_void) };
        if code >= 0 {
            Some(out != 0)
        } else {
            None
        }
    }

    /// Called on the UI thread whenever egui paints the callback. The mpv
    /// renderer draws the current frame into our RGBA8 FBO; one GPU blit then
    /// places it exactly over the widget's physical pixel rectangle.
    fn paint_gl(&self, info: egui::PaintCallbackInfo, painter: &eframe::egui_glow::Painter) {
        let gl = painter.gl();
        if !self.alive.load(Ordering::SeqCst) {
            return;
        }
        let render = self.render.load(Ordering::SeqCst);
        if render.is_null() {
            return;
        }
        let vp = info.viewport_in_pixels();
        let (w, h) = (vp.width_px, vp.height_px);
        if w <= 0 || h <= 0 {
            return;
        }
        let mut slot = self.gl_target.lock().unwrap_or_else(|e| e.into_inner());
        let target = match unsafe { ensure_target(gl, &mut slot, w, h) } {
            Ok(t) => t,
            Err(_) => return,
        };
        let prev_fbo_raw = unsafe { gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) };
        let mut prev_viewport = [0i32; 4];
        let mut prev_scissor = [0i32; 4];
        let scissor_on = unsafe { gl.is_enabled(glow::SCISSOR_TEST) };
        unsafe {
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_viewport);
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut prev_scissor);
        }

        let mut fbo = MpvOpenglFbo {
            fbo: target.fbo.0.get() as c_int,
            w,
            h,
            internal_format: glow::RGBA8 as c_int,
        };
        // mpv renders in OpenGL's bottom-left texture convention while egui's
        // screen-space blit below expects the image already upright. With
        // FLIP_Y disabled every portrait/landscape frame arrives upside down.
        // Let libmpv flip while rendering into this FBO; the blit stays a
        // straight, orientation-preserving copy.
        let mut flip: c_int = 1;
        let mut params = [
            MpvRenderParam { type_: MPV_RENDER_PARAM_OPENGL_FBO, data: &mut fbo as *mut MpvOpenglFbo as *mut c_void },
            MpvRenderParam { type_: MPV_RENDER_PARAM_FLIP_Y, data: &mut flip as *mut c_int as *mut c_void },
            MpvRenderParam { type_: MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        let code = unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            gl.viewport(0, 0, w, h);
            gl.disable(glow::SCISSOR_TEST);
            (self.ffi.render_render)(render, params.as_mut_ptr())
        };
        if code < 0 {
            self.restore_gl(gl, prev_fbo_raw, &prev_viewport, &prev_scissor, scissor_on);
            return;
        }

        // Blit our offscreen frame into whatever framebuffer egui currently
        // draws the window into (FBO 0 or egui's own intermediate target).
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.fbo));
            let draw = std::num::NonZeroU32::new(prev_fbo_raw as u32).map(glow::NativeFramebuffer);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.blit_framebuffer(
                0,
                0,
                w,
                h,
                vp.left_px,
                vp.from_bottom_px,
                vp.left_px + w,
                vp.from_bottom_px + h,
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );
        }
        self.restore_gl(gl, prev_fbo_raw, &prev_viewport, &prev_scissor, scissor_on);
    }

    fn restore_gl(&self, gl: &glow::Context, draw_fbo_raw: i32, viewport: &[i32; 4], scissor: &[i32; 4], scissor_on: bool) {
        unsafe {
            let fbo = std::num::NonZeroU32::new(draw_fbo_raw as u32).map(glow::NativeFramebuffer);
            gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
            gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
            gl.scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
            if scissor_on {
                gl.enable(glow::SCISSOR_TEST);
            } else {
                gl.disable(glow::SCISSOR_TEST);
            }
        }
    }

    fn shutdown(&self) {
        let render = self.render.swap(std::ptr::null_mut(), Ordering::SeqCst);
        let mpv = self.mpv.swap(std::ptr::null_mut(), Ordering::SeqCst);
        self.alive.store(false, Ordering::SeqCst);
        unsafe {
            if !render.is_null() {
                (self.ffi.render_set_update_callback)(render, None, std::ptr::null_mut());
                (self.ffi.render_free)(render);
            }
            if !mpv.is_null() {
                (self.ffi.terminate_destroy)(mpv);
            }
        }
        // A paint callback queued earlier in the current egui frame still owns
        // an Arc to this Inner (inert now). Prompt one more pass so those shapes
        // are dropped promptly and the last Arc can unload the DLL even if the
        // app would otherwise go idle after closing the 剪辑 window.
        self.wake.request_repaint();
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown();
        if self.ffi.hmod != 0 {
            #[cfg(windows)]
            unsafe {
                sys::FreeLibrary(self.ffi.hmod as sys::Hmodule);
            }
        }
    }
}

unsafe extern "C" fn mpv_update_cb(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    // `data` points at Inner::wake (a boxed egui Context) for the lifetime of
    // the render context. Repainting from mpv's thread is explicitly allowed.
    let ctx = &*(data as *const egui::Context);
    ctx.request_repaint();
}

/// One live mpv preview instance. Create only when the 剪辑 window opens and
/// drop it when the window closes; it owns every libmpv resource.
pub struct PreviewEngine {
    inner: Arc<Inner>,
}

impl PreviewEngine {
    /// Load `libmpv-2.dll` (if not already found), create + initialise mpv and
    /// its OpenGL renderer. Must be called while the glow GL context is current
    /// (i.e. from inside the eframe update closure). `initial` is loaded right
    /// away when supplied.
    pub fn open(ctx: &egui::Context, initial: Option<&Path>) -> Result<Self, String> {
        #[cfg(not(windows))]
        {
            let _ = (ctx, initial);
            Err("libmpv 预览目前仅支持 Windows".into())
        }
        #[cfg(windows)]
        {
            let path = locate_library().ok_or_else(|| {
                "未找到 libmpv-2.dll。请重新安装或运行 vendor/fetch_libmpv.py 获取预览运行库。".to_string()
            })?;
            let ffi = unsafe { load_ffi(&path)? };
            let mpv = unsafe { (ffi.create)() };
            if mpv.is_null() {
                unsafe { sys::FreeLibrary(ffi.hmod as sys::Hmodule) };
                return Err("libmpv 无法创建播放实例".into());
            }
            // Build a temporary Inner-like option setter; failure paths below
            // must destroy mpv and unload the DLL before returning.
            let opt = |key: &str, value: &str, fatal: bool| -> Result<(), String> {
                let k = CString::new(key).unwrap();
                let v = CString::new(value).unwrap();
                let code = unsafe { (ffi.set_option_string)(mpv, k.as_ptr(), v.as_ptr()) };
                if fatal && code < 0 {
                    Err(format!("libmpv 选项 {key} 不被接受：{}", ffi.err(code)))
                } else {
                    Ok(())
                }
            };
            let fail = |mpv: *mut c_void, msg: String| -> Result<Self, String> {
                unsafe {
                    (ffi.terminate_destroy)(mpv);
                    sys::FreeLibrary(ffi.hmod as sys::Hmodule);
                }
                Err(msg)
            };
            // Private, inert instance: no user mpv config, scripts, bindings
            // or terminal. Only our API drives it.
            for (k, v) in [
                ("config", "no"),
                ("terminal", "no"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("input-media-keys", "no"),
                ("load-scripts", "no"),
                ("osc", "no"),
                ("osd-level", "0"),
                ("idle", "yes"),
                ("keep-open", "yes"),
                ("force-window", "no"),
                ("audio-display", "no"),
                ("hwdec", "auto-safe"),
                ("vo", "libmpv"),
                ("demuxer-max-bytes", "64MiB"),
                ("demuxer-max-back-bytes", "16MiB"),
                ("cache", "yes"),
                ("resume-playback", "no"),
                ("save-position-on-quit", "no"),
                ("write-filename-in-watch-later-config", "no"),
            ] {
                if let Err(msg) = opt(k, v, false) {
                    return fail(mpv, msg);
                }
            }
            let code = unsafe { (ffi.initialize)(mpv) };
            if code < 0 {
                let msg = format!("libmpv 初始化失败：{}", ffi.err(code));
                return fail(mpv, msg);
            }

            let mut render: *mut c_void = std::ptr::null_mut();
            let init = MpvOpenglInitParams { get_proc_address: Some(sys::gl_proc), get_proc_address_ctx: std::ptr::null_mut() };
            let api = b"opengl\0";
            let mut params = [
                MpvRenderParam { type_: MPV_RENDER_PARAM_API_TYPE, data: api.as_ptr() as *mut c_void },
                MpvRenderParam { type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, data: &init as *const MpvOpenglInitParams as *mut c_void },
                MpvRenderParam { type_: MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
            ];
            let code = unsafe { (ffi.render_create)(&mut render, mpv, params.as_mut_ptr()) };
            if code < 0 || render.is_null() {
                let msg = format!("libmpv OpenGL 渲染器初始化失败：{}", if code < 0 { ffi.err(code) } else { "无渲染上下文".into() });
                return fail(mpv, msg);
            }

            let inner = Arc::new(Inner {
                ffi,
                mpv: AtomicPtr::new(mpv),
                render: AtomicPtr::new(render),
                alive: AtomicBool::new(true),
                wake: Box::new(ctx.clone()),
                gl_target: Mutex::new(None),
            });
            let wake_ptr = &*inner.wake as *const egui::Context as *mut c_void;
            unsafe { (ffi.render_set_update_callback)(render, Some(mpv_update_cb), wake_ptr) };
            let engine = PreviewEngine { inner };
            if let Some(file) = initial {
                if let Err(msg) = engine.load_file(file, None) {
                    engine.inner.shutdown();
                    return Err(msg);
                }
            }
            Ok(engine)
        }
    }

    /// Append a paint callback covering `rect` (points). The actual pixels are
    /// streamed by libmpv; nothing is encoded or copied through system RAM.
    pub fn paint(&self, ui: &egui::Ui, rect: egui::Rect) {
        let inner = Arc::clone(&self.inner);
        let callback = CallbackFn::new(move |info, painter| inner.paint_gl(info, painter));
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(callback) });
    }

    /// Start playing `path` (replacing any previous file). `start` seeks to an
    /// absolute timestamp in seconds before playback begins.
    pub fn load_file(&self, path: &Path, start: Option<f64>) -> Result<(), String> {
        let p = path.to_string_lossy();
        match start {
            Some(t) if t.is_finite() && t > 0.0 => {
                let opts = format!("start={t:.3}");
                self.inner.run_command(&["loadfile", p.as_ref(), "replace", &opts])
            }
            _ => self.inner.run_command(&["loadfile", p.as_ref(), "replace"]),
        }
    }

    /// Select stream index, e.g. audio off when preview should be silent.
    pub fn set_mute(&self, muted: bool) -> Result<(), String> {
        self.inner.set_string("mute", if muted { "yes" } else { "no" })
    }

    pub fn set_volume(&self, volume: f64) -> Result<(), String> {
        self.inner.set_string("volume", &format!("{:.0}", volume.clamp(0.0, 100.0)))
    }

    pub fn play(&self) -> Result<(), String> {
        self.set_paused(false)
    }

    pub fn pause(&self) -> Result<(), String> {
        self.set_paused(true)
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), String> {
        self.inner.set_string("pause", if paused { "yes" } else { "no" })
    }

    pub fn toggle_pause(&self) -> Result<(), String> {
        let paused = self.is_paused();
        self.set_paused(!paused)
    }

    /// Exact seek to an absolute timestamp (seconds). For coarse scrubbing use
    /// [`Self::seek_keyframe`] which is much cheaper on long GOPs.
    pub fn seek_exact(&self, seconds: f64) -> Result<(), String> {
        let t = format!("{:.6}", seconds.max(0.0));
        self.inner.run_command(&["seek", &t, "absolute+exact"])
    }

    pub fn seek_keyframe(&self, seconds: f64) -> Result<(), String> {
        let t = format!("{:.6}", seconds.max(0.0));
        self.inner.run_command(&["seek", &t, "absolute+keyframes"])
    }

    /// Current playback position in seconds, `None` before the file reports one.
    pub fn time_pos(&self) -> Option<f64> {
        self.inner.get_double("time-pos")
    }

    pub fn duration(&self) -> Option<f64> {
        self.inner.get_double("duration").filter(|d| *d > 0.0)
    }

    pub fn is_paused(&self) -> bool {
        self.inner.get_flag("pause").unwrap_or(false)
    }

    pub fn is_eof_reached(&self) -> bool {
        self.inner.get_flag("eof-reached").unwrap_or(false)
    }

    /// Quick metadata for the header overlay: (width, height) of the decoded
    /// video once mpv has opened it.
    pub fn video_size(&self) -> Option<(i64, i64)> {
        let mpv = self.inner.handle()?;
        let k = CString::new("dwidth").ok()?;
        let mut w: i64 = 0;
        let code = unsafe { (self.inner.ffi.get_property)(mpv, k.as_ptr(), 4, &mut w as *mut i64 as *mut c_void) };
        if code < 0 || w <= 0 {
            return None;
        }
        let k = CString::new("dheight").ok()?;
        let mut h: i64 = 0;
        let code = unsafe { (self.inner.ffi.get_property)(mpv, k.as_ptr(), 4, &mut h as *mut i64 as *mut c_void) };
        if code < 0 || h <= 0 {
            None
        } else {
            Some((w, h))
        }
    }

    /// Delete the cached GL texture/FBO while a glow context is current. Call
    /// before dropping the engine when possible; this is the only GPU memory
    /// the preview owns and it is recreated transparently if painting resumes.
    pub fn release_gl(&self, gl: &glow::Context) {
        let mut slot = self.inner.gl_target.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(target) = slot.take() {
            unsafe { delete_target(gl, target) };
        }
    }
}

impl Drop for PreviewEngine {
    fn drop(&mut self) {
        // Destroy mpv and its renderer immediately; the last paint callback
        // (if any) only holds an inert Arc and can no longer touch libmpv.
        self.inner.shutdown();
    }
}