//! Small native-desktop geometry queries kept out of the UI modules.

/// Primary display work area in native logical points: `[left, top, width,
/// height]`, excluding the taskbar and other app bars. This is independent of
/// egui's interface magnification, so callers divide by the active zoom when
/// they need egui points. Returns `None` when the platform has no answer.
#[cfg(target_os = "windows")]
pub fn primary_work_area_native() -> Option<[f32; 4]> {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
        fn GetDpiForSystem() -> u32;
        fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, win_ini: u32) -> i32;
    }

    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    const SPI_GETWORKAREA: u32 = 0x0030;
    unsafe {
        // The process is already per-monitor aware once the window exists;
        // repeating the same context is harmless and keeps this helper correct
        // when called before eframe creates its event loop.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem();
        if dpi == 0 {
            return None;
        }
        let mut rect = Rect::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut Rect as *mut c_void, 0) == 0 {
            return None;
        }
        let scale = dpi as f32 / 96.0;
        let width = (rect.right - rect.left) as f32 / scale;
        let height = (rect.bottom - rect.top) as f32 / scale;
        if !(width.is_finite() && height.is_finite()) || width <= 0.0 || height <= 0.0 {
            return None;
        }
        Some([rect.left as f32 / scale, rect.top as f32 / scale, width, height])
    }
}

#[cfg(not(target_os = "windows"))]
pub fn primary_work_area_native() -> Option<[f32; 4]> {
    None
}