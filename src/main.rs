#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use anque_video_converter::app::ConverterApp;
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

fn main() -> eframe::Result<()> {
    // `--update-result <report.json>` is reserved for the relaunch performed by
    // the updater; everything else stays a file/folder argument as before.
    // `--test-mode` only ever starts the opt-in loopback test server.
    let parsed = anque_video_converter::cli::parse_args(std::env::args().skip(1));
    let mode = match anque_video_converter::cli::resolve_mode(parsed.clone(), cfg!(feature = "test-hooks")) {
        Ok(mode) => mode,
        Err(err) => std::process::exit(err.exit_code()),
    };
    match mode {
        anque_video_converter::cli::RunMode::TestServer => {
            #[cfg(feature = "test-hooks")]
            {
                std::process::exit(anque_video_converter::test_hooks::run_from_env());
            }
            #[cfg(not(feature = "test-hooks"))]
            {
                std::process::exit(2);
            }
        }
        anque_video_converter::cli::RunMode::Gui => {}
    }
    let initial: Vec<String> = parsed.initial;
    let update_report: Option<std::path::PathBuf> = parsed.update_report;
    let viewport = egui::ViewportBuilder::default()
        .with_title("Anque Video Converter")
        // The sidebar gained the filename control; the default is taller so
        // every setting stays visible without scrolling. Clamp to smaller
        // logical work areas (high-DPI laptops); the sidebar still scrolls.
        .with_inner_size([1220.0, 920.0])
        .with_min_inner_size([1040.0, 660.0])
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
        Box::new(move |cc| Ok(Box::new(ConverterApp::new(cc, initial.clone(), update_report.clone())))),
    )
}