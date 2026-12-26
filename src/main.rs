// Console subsystem in every profile so the same release exe behaves like a
// normal CLI: shells and scripts wait for it and capture its stdout/stderr.
// A GUI launch that owns a freshly-created console hides that console at
// runtime instead (see hide_owned_console_for_gui).

use std::sync::Arc;

use anque_video_converter::app::ConverterApp;
use anque_video_converter::settings::{self, MIN_WINDOW_SIZE as MIN_INNER_SIZE};
use anque_video_converter::theme::{self, ThemeKind};
use eframe::egui;

/// Render the product mark as an RGBA window icon: an amber film cell with a
/// play triangle and perforations. Supersampled so it stays smooth at 16 px.
fn make_icon() -> egui::IconData {
    let target: u32 = 64;
    let ss: u32 = 4;
    let n = target * ss;
    let pal = theme::palette(ThemeKind::Dark);
    let accent = pal.accent;
    let dark = pal.on_accent;
    let accent_pressed = pal.accent_pressed;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    let f = n as f32;
    for y in 0..n {
        for x in 0..n {
            let fx = (x as f32 + 0.5) / f;
            let fy = (y as f32 + 0.5) / f;
            // Rounded square mask.
            let r = 0.24f32;
            let dx = ((fx - 0.5).abs() - (0.5 - r)).max(0.0);
            let dy = ((fy - 0.5).abs() - (0.5 - r)).max(0.0);
            let inside_bg = dx * dx + dy * dy <= r * r;
            if !inside_bg {
                continue;
            }
            let mut col = if fy > 0.58 {
                // Soft two-stop vertical warmth.
                let t = ((fy - 0.58) / 0.42).clamp(0.0, 1.0);
                mix(accent, accent_pressed, t)
            } else {
                accent
            };
            // Film cell in the middle.
            let cell = rounded_rect(fx, fy, 0.30, 0.185, 0.70, 0.815, 0.07);
            if cell {
                col = dark;
                // Play triangle inside the cell.
                // Flat edge on the left, point on the right (a play mark).
                let px = (0.60 - fx) / (0.60 - 0.435);
                let py = (fy - 0.5).abs();
                if fx >= 0.435 && fx <= 0.60 && py <= px * 0.12 {
                    col = accent;
                }
            } else {
                // Perforations on both margins.
                for py in [0.27f32, 0.50, 0.73] {
                    for px in [0.125f32, 0.815] {
                        if rounded_rect(fx, fy, px, py - 0.045, px + 0.06, py + 0.045, 0.02) {
                            col = dark;
                        }
                    }
                }
            }
            let i = ((y * n + x) * 4) as usize;
            rgba[i] = col.r();
            rgba[i + 1] = col.g();
            rgba[i + 2] = col.b();
            rgba[i + 3] = 255;
        }
    }
    // Box-filter down to the target size. Colour is averaged premultiplied by
    // coverage, then un-premultiplied, so the rounded corners fade cleanly to
    // transparent instead of picking up a dark fringe.
    let mut out = vec![0u8; (target * target * 4) as usize];
    let samples = (ss * ss) as u32;
    for y in 0..target {
        for x in 0..target {
            let mut sum = [0u32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let i = (((y * ss + sy) * n + (x * ss + sx)) * 4) as usize;
                    let a = rgba[i + 3] as u32;
                    sum[0] += rgba[i] as u32 * a;
                    sum[1] += rgba[i + 1] as u32 * a;
                    sum[2] += rgba[i + 2] as u32 * a;
                    sum[3] += a;
                }
            }
            let o = ((y * target + x) * 4) as usize;
            if sum[3] > 0 {
                for c in 0..3 {
                    out[o + c] = (sum[c] / sum[3]) as u8;
                }
            }
            out[o + 3] = (sum[3] / samples) as u8;
        }
    }
    egui::IconData { rgba: out, width: target, height: target }
}

fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = (x0 + r).max((x1 - r).min(x));
    let cy = (y0 + r).max((y1 - r).min(y));
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= r * r
}

/// Fallback only when the OS screen metrics are unavailable.
const FALLBACK_INNER_SIZE: [f32; 2] = [1220.0, 920.0];
/// The first window covers 75% of the primary screen's area. Area scales with
/// the square of each edge, so both edges take sqrt(0.75) ≈ 86.6% of the
/// screen rather than 75% each (which would fill only 56% of the area).
const WINDOW_AREA_FRACTION: f32 = 0.75;

/// Logical-point inner size for a screen given in logical points. Rounded to
/// whole points; on very small screens the supported minimum wins.
fn inner_size_for_screen(screen_w: f32, screen_h: f32) -> [f32; 2] {
    if !screen_w.is_finite() || !screen_h.is_finite() || screen_w <= 0.0 || screen_h <= 0.0 {
        return FALLBACK_INNER_SIZE;
    }
    let edge = WINDOW_AREA_FRACTION.sqrt();
    [(screen_w * edge).round().max(MIN_INNER_SIZE[0]), (screen_h * edge).round().max(MIN_INNER_SIZE[1])]
}

/// Primary display size in winit's logical points. winit enables per-monitor
/// DPI awareness when it creates the event loop, which happens after these
/// options are built; enable the same mode first so both the pixel bounds and
/// DPI are physical, then convert. Without this a scaled display would hand
/// winit pixels where it expects points and the window would be oversized.
#[cfg(target_os = "windows")]
fn primary_screen_logical_size() -> Option<(f32, f32)> {
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
        fn GetDpiForSystem() -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem();
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if dpi == 0 || w <= 0 || h <= 0 {
            return None;
        }
        let scale = dpi as f32 / 96.0;
        Some((w as f32 / scale, h as f32 / scale))
    }
}

#[cfg(not(target_os = "windows"))]
fn primary_screen_logical_size() -> Option<(f32, f32)> {
    None
}

fn default_inner_size() -> [f32; 2] {
    match primary_screen_logical_size() {
        Some((w, h)) => inner_size_for_screen(w, h),
        None => FALLBACK_INNER_SIZE,
    }
}

/// Startup inner size in logical points. A previously adjusted normal window
/// size wins so the next launch restores it; only the size is remembered.
/// eframe creates the viewport at this size and `centered: true` asks for an
/// initial central placement; the app then corrects that once on the first
/// frame to center the real decorated outer rect on the monitor. With no saved
/// preference (or a corrupt one already filtered by SavedState) the first-run
/// 75%-of-screen default applies.
fn startup_inner_size(saved_window: Option<[f32; 2]>) -> [f32; 2] {
    saved_window
        .and_then(|size| settings::normalize_window_size(size[0], size[1]))
        .unwrap_or_else(default_inner_size)
}

/// Native-window inner size at launch for a saved workspace and interface
/// preset. The saved size is in effective egui points at the saved zoom, so
/// multiplying by that preset restores the same physical window. Presets above
/// Standard are fitted to the usable native work area (taskbar excluded); the
/// OS may clamp further on very small displays. Standard keeps the original
/// launch size untouched.
fn startup_window_for_zoom(saved_logical: [f32; 2], zoom_factor: f32, work_area_native: Option<(f32, f32)>) -> [f32; 2] {
    let wanted = [saved_logical[0] * zoom_factor, saved_logical[1] * zoom_factor];
    if zoom_factor <= 1.0 {
        return wanted;
    }
    match work_area_native {
        Some((aw, ah)) if aw.is_finite() && ah.is_finite() && aw > 0.0 && ah > 0.0 => {
            let max_w = (aw - settings::WINDOW_GROWTH_SAFE_MARGINS[0]).max(1.0);
            let max_h = (ah - settings::WINDOW_GROWTH_SAFE_MARGINS[1]).max(1.0);
            [wanted[0].min(max_w), wanted[1].min(max_h)]
        }
        _ => wanted,
    }
}

/// A double-clicked console-subsystem exe gets its own console window. Hide
/// and detach it for GUI launches only when no parent shell shares it; a GUI
/// started from an existing terminal must not hide the user's terminal.
#[cfg(windows)]
fn hide_owned_console_for_gui() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    unsafe {
        let hwnd = GetConsoleWindow();
        if hwnd.is_null() {
            return;
        }
        let mut pids = [0u32; 4];
        let count = GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32);
        if count == 1 {
            ShowWindow(hwnd, SW_HIDE);
            FreeConsole();
        }
    }
}

#[cfg(not(windows))]
fn hide_owned_console_for_gui() {}

fn main() -> eframe::Result<()> {
    // Internal OpenGL probe helper: runs before anything else so it never
    // touches the GUI, CLI parser or the bundled Mesa fallback.
    if let Some(code) = anque_video_converter::gl_fallback::probe_child_exit_code() {
        std::process::exit(code);
    }
    // Explicit CLI commands/help/version stay headless and exit before any
    // eframe/winit initialization. Legacy GUI launches (no args, bare paths,
    // updater/Explorer flags) and the opt-in debug test server keep working.
    let invocation = match anque_video_converter::cli::classify(std::env::args().skip(1).collect(), cfg!(feature = "test-hooks")) {
        Ok(inv) => inv,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(err.exit);
        }
    };
    let parsed = match invocation {
        anque_video_converter::cli::Invocation::Gui(parsed) => parsed,
        anque_video_converter::cli::Invocation::TestServer => {
            #[cfg(feature = "test-hooks")]
            {
                std::process::exit(anque_video_converter::test_hooks::run_from_env());
            }
            #[cfg(not(feature = "test-hooks"))]
            {
                std::process::exit(2);
            }
        }
        other => std::process::exit(anque_video_converter::cli::run(other)),
    };
    hide_owned_console_for_gui();
    // Select system OpenGL when it is at least 2.0; otherwise load the bundled
    // Mesa software renderer before winit/glutin touches opengl32.dll.
    anque_video_converter::gl_fallback::ensure_opengl_for_gui();
    let initial: Vec<String> = parsed.initial;
    let update_report: Option<std::path::PathBuf> = parsed.update_report;
    let opened_from_shell = parsed.shell_open;
    // Explorer starts one process per selected file for a static verb. Elect
    // one receiver through the named pipe; the others hand over their file
    // path and exit without creating a window. Regular launches still open
    // their own window, and the first one also serves future right-click verbs.
    let routing = anque_video_converter::shell_integration::route_launch(opened_from_shell, &initial);
    if routing.forwarded {
        return Ok(());
    }
    let mut shell_inbox = routing.inbox;
    // Read the remembered normal inner size before creating the viewport so
    // the very first frame opens at the user's size, already centered.
    let saved = settings::SavedState::load();
    let startup_logical = startup_inner_size(saved.window_size);
    let startup_zoom = saved.ui_scale.factor();
    // eframe/winit create the window before the app can set egui's zoom, so
    // request the already-magnified native size here. The remembered preset
    // then turns it back into `startup_logical` effective points on frame one.
    let usable_native = anque_video_converter::platform::primary_work_area_native()
        .map(|area| (area[2], area[3]))
        .or_else(|| primary_screen_logical_size().map(|(w, h)| (w, (h - 48.0).max(1.0))));
    let startup_size = startup_window_for_zoom(startup_logical, startup_zoom, usable_native);
    let viewport = egui::ViewportBuilder::default()
        .with_title("Anque Video Converter")
        // With no saved preference, open at 75% of the primary screen's area
        // (see inner_size_for_screen); otherwise restore the adjusted size.
        // Sizes are logical points so DPI scaling keeps the same visual size.
        // The minimum is the smallest workspace the layout supports; egui still
        // clamps to the monitor on unusually small displays.
        .with_inner_size(startup_size)
        .with_min_inner_size([MIN_INNER_SIZE[0] * startup_zoom, MIN_INNER_SIZE[1] * startup_zoom])
        .with_clamp_size_to_monitor_size(true)
        .with_icon(Arc::new(make_icon()));
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Anque Video Converter",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ConverterApp::new(
                cc,
                initial.clone(),
                update_report.clone(),
                shell_inbox.take(),
                opened_from_shell,
            )))
        }),
    )
}

#[cfg(test)]
mod window_size_tests {
    use super::*;

    #[test]
    fn startup_window_covers_three_quarters_of_the_screen_area() {
        // Logical sizes cover 1920×1080 at 100% and 150%, 2560×1440, 4K and a
        // small laptop panel. Both edges scale together so the aspect is kept.
        // (1280×720 cannot honor 75% here: its target height is below the
        // supported minimum, covered in the next test.)
        for (screen_w, screen_h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0), (3840.0, 2160.0), (1366.0, 768.0)] {
            let [w, h] = inner_size_for_screen(screen_w, screen_h);
            let area_share = (w * h) / (screen_w * screen_h);
            assert!((area_share - 0.75).abs() < 0.0015, "{screen_w}×{screen_h}: got {w}×{h} = {:.4} of the area", area_share);
            assert!(w > 0.0 && h > 0.0);
            if screen_w >= MIN_INNER_SIZE[0] && screen_h >= MIN_INNER_SIZE[1] {
                assert!(w < screen_w && h < screen_h, "{screen_w}×{screen_h}: window must leave a margin");
            }
        }
        // Regression: the default was 1220×920 (30% of this panel).
        assert_eq!(inner_size_for_screen(2560.0, 1440.0), [2217.0, 1247.0]);
        // A scaled display reports logical points (2560/1.5 × 1440/1.5); the
        // requested logical size keeps the same share as the physical screen.
        assert_eq!(inner_size_for_screen(1706.67, 960.0), [1478.0, 831.0]);
    }

    #[test]
    fn unavailable_screen_metrics_fall_back_and_tiny_screens_keep_the_minimum() {
        assert_eq!(inner_size_for_screen(f32::NAN, 1080.0), FALLBACK_INNER_SIZE);
        assert_eq!(inner_size_for_screen(1920.0, f32::INFINITY), FALLBACK_INNER_SIZE);
        assert_eq!(inner_size_for_screen(0.0, 0.0), FALLBACK_INNER_SIZE);
        assert_eq!(inner_size_for_screen(-1920.0, 1080.0), FALLBACK_INNER_SIZE);
        assert_eq!(inner_size_for_screen(800.0, 600.0), MIN_INNER_SIZE);
        // 720p's 75% target is shorter than the smallest usable workspace, so
        // width scales and height stops at the supported minimum.
        assert_eq!(inner_size_for_screen(1280.0, 720.0), [1109.0, 660.0]);
    }

    #[test]
    fn enlarged_interface_presets_grow_the_native_window_and_stay_in_the_usable_screen() {
        let std_window = [1913.0, 988.0];
        // Work area of a 2560×1440 display with a 48-point taskbar.
        let work = Some((2560.0, 1392.0));
        // Standard is untouched, so existing users see no geometry change.
        assert_eq!(startup_window_for_zoom(std_window, 1.0, work), std_window);
        // Large: 1.25× physical window preserves the same logical workspace.
        assert_eq!(startup_window_for_zoom(std_window, 1.25, work), [2391.25, 1235.0]);
        // Extra Large wants 1.5× but is capped to the safe work area rather
        // than extending behind the taskbar or off-screen.
        assert_eq!(startup_window_for_zoom(std_window, 1.5, work), [2528.0, 1328.0]);
        // A fresh 2560×1440 install starts from its 75%-area default. Both
        // enlarged presets would exceed the work area and take its safe cap.
        let fresh = startup_inner_size(None);
        assert_eq!(startup_window_for_zoom(fresh, 1.25, work), [2528.0, 1328.0]);
        assert_eq!(startup_window_for_zoom(fresh, 1.5, work), [2528.0, 1328.0]);
        // Without screen metrics the proportional request still stands.
        assert_eq!(startup_window_for_zoom(std_window, 1.5, None), [2869.5, 1482.0]);
    }

    #[test]
    fn startup_prefers_the_remembered_inner_size_and_rejects_corrupt_ones() {
        assert_eq!(startup_inner_size(Some([1380.0, 810.0])), [1380.0, 810.0]);
        // Rounding is the same normalization used when saving/loading.
        assert_eq!(startup_inner_size(Some([1380.4, 809.6])), [1380.0, 810.0]);
        // Invalid sizes never reach this helper through SavedState, and if they
        // do the first-run default still wins.
        let default = startup_inner_size(None);
        for bad in [[f32::NAN, 810.0], [10.0, 10.0], [100_000.0, 800.0]] {
            assert_eq!(startup_inner_size(Some(bad)), default);
        }
    }
}