//! Local patch of `glutin_wgl_sys` 0.6.1 for Anque Video Converter.
//!
//! Upstream statically links `opengl32.dll` and the WGL entry points as
//! `extern` imports. Windows resolves those before `main`, so the process can
//! never switch to the bundled Mesa software renderer on machines whose system
//! OpenGL is only 1.1 (Hyper-V / RDP). Here the seven core WGL functions glutin
//! actually calls are resolved at runtime from whichever `opengl32.dll` is
//! already loaded in the process (the app preloads Mesa when needed). The
//! extension table below is still generated dynamically by glutin's usual
//! `load_with(wglGetProcAddress)` path.

/// Functions that are not necessarily always available.
pub mod wgl_extra {
    include!(concat!(env!("OUT_DIR"), "/wgl_extra_bindings.rs"));
}

/// Dynamically resolved WGL bindings with the same names/signatures as the
/// upstream statically linked module.
pub mod wgl {
    pub mod types {
        use std::ffi::{c_char, c_int, c_uint, c_void};

        pub type GLenum = c_uint;
        pub type BOOL = c_int;
        pub type HDC = *const c_void;
        pub type HGLRC = *const c_void;
        pub type LPCSTR = *const c_char;
        pub type PROC = *mut c_void;
    }

    fn module() -> *mut std::ffi::c_void {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleW(name: *const u16) -> *mut c_void;
            fn LoadLibraryW(name: *const u16) -> *mut c_void;
        }
        let name: Vec<u16> = "opengl32.dll".encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut handle = GetModuleHandleW(name.as_ptr());
            if handle.is_null() {
                handle = LoadLibraryW(name.as_ptr());
            }
            handle
        }
    }

    fn resolve(name: &'static [u8]) -> *const std::ffi::c_void {
        use std::ffi::c_char;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetProcAddress(module: *mut std::ffi::c_void, name: *const c_char) -> *const std::ffi::c_void;
        }
        unsafe { GetProcAddress(module(), name.as_ptr() as *const c_char) }
    }

    /// # Safety
    /// `hDc` must be a valid device context with a pixel format set.
    pub unsafe fn CreateContext(hDc: types::HDC) -> types::HGLRC {
        let f: Option<unsafe extern "system" fn(types::HDC) -> types::HGLRC> =
            std::mem::transmute(resolve(b"wglCreateContext\0"));
        f.map(|f| f(hDc)).unwrap_or(std::ptr::null())
    }

    /// # Safety
    /// `oldContext` must be a context created by WGL and not current on another thread.
    pub unsafe fn DeleteContext(oldContext: types::HGLRC) -> types::BOOL {
        let f: Option<unsafe extern "system" fn(types::HGLRC) -> types::BOOL> =
            std::mem::transmute(resolve(b"wglDeleteContext\0"));
        f.map(|f| f(oldContext)).unwrap_or(0)
    }

    pub unsafe fn GetCurrentContext() -> types::HGLRC {
        let f: Option<unsafe extern "system" fn() -> types::HGLRC> =
            std::mem::transmute(resolve(b"wglGetCurrentContext\0"));
        f.map(|f| f()).unwrap_or(std::ptr::null())
    }

    pub unsafe fn GetCurrentDC() -> types::HDC {
        let f: Option<unsafe extern "system" fn() -> types::HDC> =
            std::mem::transmute(resolve(b"wglGetCurrentDC\0"));
        f.map(|f| f()).unwrap_or(std::ptr::null())
    }

    /// # Safety
    /// `lpszProc` must be a valid NUL-terminated procedure name.
    pub unsafe fn GetProcAddress(lpszProc: types::LPCSTR) -> types::PROC {
        let f: Option<unsafe extern "system" fn(types::LPCSTR) -> *const std::ffi::c_void> =
            std::mem::transmute(resolve(b"wglGetProcAddress\0"));
        f.map(|f| f(lpszProc) as types::PROC).unwrap_or(std::ptr::null_mut())
    }

    /// # Safety
    /// `hDc` and `newContext` must be valid WGL handles (or null to release).
    pub unsafe fn MakeCurrent(hDc: types::HDC, newContext: types::HGLRC) -> types::BOOL {
        let f: Option<unsafe extern "system" fn(types::HDC, types::HGLRC) -> types::BOOL> =
            std::mem::transmute(resolve(b"wglMakeCurrent\0"));
        f.map(|f| f(hDc, newContext)).unwrap_or(0)
    }

    /// # Safety
    /// Both handles must be valid WGL rendering contexts.
    pub unsafe fn ShareLists(hrcSrvShare: types::HGLRC, hrcSrvSource: types::HGLRC) -> types::BOOL {
        let f: Option<unsafe extern "system" fn(types::HGLRC, types::HGLRC) -> types::BOOL> =
            std::mem::transmute(resolve(b"wglShareLists\0"));
        f.map(|f| f(hrcSrvShare, hrcSrvSource)).unwrap_or(0)
    }
}
