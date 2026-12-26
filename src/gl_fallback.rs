//! OpenGL availability check and the bundled Mesa software fallback.
//!
//! `eframe`/`egui_glow` needs OpenGL 2.0+. Clean Hyper-V, RDP and basic-display
//! sessions only expose Microsoft's OpenGL 1.1, so the GUI used to exit right
//! after launch with `egui_glow requires opengl 2.0+`. A tiny child process
//! probes the system driver first; only when that probe fails do we load the
//! bundled Mesa llvmpipe runtime from `<exe>\mesa`. The probe must be a child
//! because loading `opengl32.dll` into this process is one-way: Windows would
//! keep returning the already-loaded system module by base name.

use std::path::{Path, PathBuf};

/// Env var that turns this executable into the short-lived OpenGL probe.
pub const PROBE_ENV: &str = "ANQUE_INTERNAL_GL_PROBE";

/// Returns `Some(exit_code)` only in the helper process. `0` means the system
/// OpenGL driver is at least 2.0, any other value means it is missing or too old.
pub fn probe_child_exit_code() -> Option<i32> {
    std::env::var_os(PROBE_ENV).map(|_| probe_system_opengl())
}

/// Parse `glGetString(GL_VERSION)` output ("4.6.0 NVIDIA ...", "1.1.0").
pub fn parse_opengl_version(bytes: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut parts = text.trim().split(['.', ' ']);
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
    Some((major, minor))
}

pub fn version_supports_egui(version: Option<(u32, u32)>) -> bool {
    matches!(version, Some((major, _)) if major >= 2)
}

/// Locate the Mesa fallback directory. Installed builds put it beside the exe;
/// development builds use the fetch script's vendor directory.
pub fn mesa_directory() -> Option<PathBuf> {
    let has_runtime = |dir: &Path| {
        dir.join("opengl32.dll").is_file() && dir.join("libgallium_wgl.dll").is_file()
    };
    if let Some(explicit) = std::env::var_os("ANQUE_MESA_DIR") {
        let dir = PathBuf::from(explicit);
        if has_runtime(&dir) {
            return Some(dir);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("mesa");
            if has_runtime(&candidate) {
                return Some(candidate);
            }
        }
    }
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("mesa");
    has_runtime(&vendor).then_some(vendor)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::{c_char, c_void, CStr};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const WS_POPUP: u32 = 0x8000_0000;
    const PFD_DOUBLEBUFFER: u32 = 0x0000_0001;
    const PFD_DRAW_TO_WINDOW: u32 = 0x0000_0004;
    const PFD_SUPPORT_OPENGL: u32 = 0x0000_0020;
    const PFD_TYPE_RGBA: u8 = 0;
    const GL_VERSION: u32 = 0x1F02;

    type Hwnd = *mut c_void;
    type Hdc = *mut c_void;
    type Hglrc = *mut c_void;
    type Hmodule = *mut c_void;

    #[repr(C)]
    struct PixelFormatDescriptor {
        n_size: u16,
        n_version: u16,
        dw_flags: u32,
        i_pixel_type: u8,
        c_color_bits: u8,
        c_red_bits: u8,
        c_red_shift: u8,
        c_green_bits: u8,
        c_green_shift: u8,
        c_blue_bits: u8,
        c_blue_shift: u8,
        c_alpha_bits: u8,
        c_alpha_shift: u8,
        c_accum_bits: u8,
        c_accum_red_bits: u8,
        c_accum_green_bits: u8,
        c_accum_blue_bits: u8,
        c_accum_alpha_bits: u8,
        c_depth_bits: u8,
        c_stencil_bits: u8,
        c_aux_buffers: u8,
        i_layer_type: u8,
        b_reserved: u8,
        dw_layer_mask: u32,
        dw_visible_mask: u32,
        dw_damage_mask: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> Hmodule;
        fn FreeLibrary(module: Hmodule) -> i32;
        fn GetProcAddress(module: Hmodule, name: *const c_char) -> *const c_void;
        fn GetModuleHandleW(name: *const u16) -> Hmodule;
        fn SetDllDirectoryW(path: *const u16) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn GetDC(hwnd: Hwnd) -> Hdc;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn ChoosePixelFormat(hdc: Hdc, format: *const PixelFormatDescriptor) -> i32;
        fn SetPixelFormat(hdc: Hdc, format: i32, desc: *const PixelFormatDescriptor) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Probe the system OpenGL in this helper process. Returns 0 when a 2.0+
    /// context can be created, 1 when it is missing/too old, 2+ on setup errors.
    pub fn probe_system_opengl() -> i32 {
        unsafe {
            let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            let dll = PathBuf::from(system_root).join("System32").join("opengl32.dll");
            let dll_w = wide(&dll.to_string_lossy());
            let module = LoadLibraryW(dll_w.as_ptr());
            if module.is_null() {
                return 2;
            }
            let result = probe_with_module(module);
            FreeLibrary(module);
            result
        }
    }

    unsafe fn probe_with_module(module: Hmodule) -> i32 {
        let wgl_create: Option<unsafe extern "system" fn(Hdc) -> Hglrc> =
            std::mem::transmute(GetProcAddress(module, b"wglCreateContext\0".as_ptr() as *const c_char));
        let wgl_make_current: Option<unsafe extern "system" fn(Hdc, Hglrc) -> i32> =
            std::mem::transmute(GetProcAddress(module, b"wglMakeCurrent\0".as_ptr() as *const c_char));
        let wgl_delete: Option<unsafe extern "system" fn(Hglrc) -> i32> =
            std::mem::transmute(GetProcAddress(module, b"wglDeleteContext\0".as_ptr() as *const c_char));
        let gl_get_string: Option<unsafe extern "system" fn(u32) -> *const c_char> =
            std::mem::transmute(GetProcAddress(module, b"glGetString\0".as_ptr() as *const c_char));
        let (Some(wgl_create), Some(wgl_make_current), Some(wgl_delete), Some(gl_get_string)) =
            (wgl_create, wgl_make_current, wgl_delete, gl_get_string)
        else {
            return 2;
        };

        let class = wide("STATIC");
        let title = wide("Anque OpenGL probe");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return 2;
        }
        let mut result = 2;
        let hdc = GetDC(hwnd);
        if !hdc.is_null() {
            let pfd = PixelFormatDescriptor {
                n_size: std::mem::size_of::<PixelFormatDescriptor>() as u16,
                n_version: 1,
                dw_flags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                i_pixel_type: PFD_TYPE_RGBA,
                c_color_bits: 32,
                c_red_bits: 0,
                c_red_shift: 0,
                c_green_bits: 0,
                c_green_shift: 0,
                c_blue_bits: 0,
                c_blue_shift: 0,
                c_alpha_bits: 0,
                c_alpha_shift: 0,
                c_accum_bits: 0,
                c_accum_red_bits: 0,
                c_accum_green_bits: 0,
                c_accum_blue_bits: 0,
                c_accum_alpha_bits: 0,
                c_depth_bits: 24,
                c_stencil_bits: 8,
                c_aux_buffers: 0,
                i_layer_type: 0,
                b_reserved: 0,
                dw_layer_mask: 0,
                dw_visible_mask: 0,
                dw_damage_mask: 0,
            };
            let format = ChoosePixelFormat(hdc, &pfd);
            if format != 0 && SetPixelFormat(hdc, format, &pfd) != 0 {
                let context = wgl_create(hdc);
                if !context.is_null() {
                    if wgl_make_current(hdc, context) != 0 {
                        let raw = gl_get_string(GL_VERSION);
                        result = if raw.is_null() {
                            1
                        } else {
                            let version = parse_opengl_version(CStr::from_ptr(raw).to_bytes());
                            if version_supports_egui(version) { 0 } else { 1 }
                        };
                        wgl_make_current(std::ptr::null_mut(), std::ptr::null_mut());
                    }
                    wgl_delete(context);
                }
            }
            ReleaseDC(hwnd, hdc);
        }
        DestroyWindow(hwnd);
        result
    }

    fn system_opengl_is_supported() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return true;
        };
        Command::new(exe)
            .env(PROBE_ENV, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|status| status.success())
            .unwrap_or(true)
    }

    unsafe fn activate_mesa(directory: &Path) -> bool {
        // Explicitly software-render; never try to pick a broken hardware driver.
        if std::env::var_os("GALLIUM_DRIVER").is_none() {
            std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
        }
        let dir_w = wide(&directory.to_string_lossy());
        SetDllDirectoryW(dir_w.as_ptr());
        let gallium_path = wide(&directory.join("libgallium_wgl.dll").to_string_lossy());
        let gallium = LoadLibraryW(gallium_path.as_ptr());
        if gallium.is_null() {
            SetDllDirectoryW(std::ptr::null());
            return false;
        }
        let opengl_path = wide(&directory.join("opengl32.dll").to_string_lossy());
        let opengl = LoadLibraryW(opengl_path.as_ptr());
        if opengl.is_null() {
            FreeLibrary(gallium);
            SetDllDirectoryW(std::ptr::null());
            return false;
        }
        true
    }

    /// Must run before eframe/winit creates a window or loads opengl32.dll.
    pub fn ensure_opengl_for_gui() {
        if system_opengl_is_supported() {
            return;
        }
        if let Some(directory) = mesa_directory() {
            unsafe {
                activate_mesa(&directory);
            }
        }
    }
}

#[cfg(windows)]
pub use win::{ensure_opengl_for_gui, probe_system_opengl};

#[cfg(not(windows))]
pub fn probe_system_opengl() -> i32 {
    0
}

#[cfg(not(windows))]
pub fn ensure_opengl_for_gui() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vendor_gl_version_strings() {
        assert_eq!(parse_opengl_version(b"4.6.0 NVIDIA 555.99"), Some((4, 6)));
        assert_eq!(parse_opengl_version(b"1.1.0"), Some((1, 1)));
        assert_eq!(parse_opengl_version(b"3.3 (Core Profile) Mesa 26.3.3"), Some((3, 3)));
        assert_eq!(parse_opengl_version(b"garbage"), None);
    }

    #[test]
    fn egui_requires_opengl_2_or_newer() {
        assert!(version_supports_egui(Some((2, 0))));
        assert!(version_supports_egui(Some((4, 6))));
        assert!(!version_supports_egui(Some((1, 1))));
        assert!(!version_supports_egui(None));
    }
}
