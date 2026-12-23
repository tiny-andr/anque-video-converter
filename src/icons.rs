//! Hand-drawn vector icons on a 0..1 unit square, painted with egui's painter.
//! One consistent weight and silhouette language across the whole interface.

use eframe::egui;
use eframe::egui::{pos2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::theme::Palette;

fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.min.x + r.width() * x, r.min.y + r.height() * y)
}

fn line(p: &Painter, r: Rect, x1: f32, y1: f32, x2: f32, y2: f32, color: Color32, w: f32) {
    p.line_segment([at(r, x1, y1), at(r, x2, y2)], Stroke::new(w, color));
}

fn bar(p: &Painter, r: Rect, x0: f32, y0: f32, x1: f32, y1: f32, color: Color32, radius: f32) {
    let rect = Rect::from_min_max(at(r, x0, y0), at(r, x1, y1));
    p.rect_filled(rect, CornerRadius::same(radius as u8), color);
}

pub fn plus(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let t = 0.085;
    bar(p, r, 0.5 - t, 0.2, 0.5 + t, 0.8, color, 1.0);
    bar(p, r, 0.2, 0.5 - t, 0.8, 0.5 + t, color, 1.0);
}

pub fn folder(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let radius = (r.width() * 0.12).max(1.5);
    // Back tab and the rounded body.
    bar(p, r, 0.10, 0.22, 0.46, 0.40, color, (radius - 1.0).max(1.0));
    let body = Rect::from_min_max(at(r, 0.10, 0.32), at(r, 0.90, 0.82));
    p.rect_filled(body, CornerRadius::same(radius as u8), color);
}

pub fn list(p: &Painter, r: Rect, color: Color32, _w: f32) {
    for (i, y) in [0.26f32, 0.5, 0.74].iter().enumerate() {
        let _ = i;
        bar(p, r, 0.16, y - 0.055, 0.24, y + 0.055, color, 1.0);
        bar(p, r, 0.34, y - 0.055, 0.86, y + 0.055, color, 1.0);
    }
}

pub fn trash(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let radius = (r.width() * 0.09).max(1.0);
    bar(p, r, 0.30, 0.30, 0.70, 0.88, color, radius);
    bar(p, r, 0.16, 0.22, 0.84, 0.31, color, 1.0);
    bar(p, r, 0.40, 0.12, 0.60, 0.24, color, 1.0);
}

pub fn close(p: &Painter, r: Rect, color: Color32, w: f32) {
    line(p, r, 0.24, 0.24, 0.76, 0.76, color, w);
    line(p, r, 0.76, 0.24, 0.24, 0.76, color, w);
}

pub fn play(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let pts = vec![at(r, 0.28, 0.16), at(r, 0.86, 0.5), at(r, 0.28, 0.84)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Two rounded upright bars: a quiet pause mark matching the transport icons.
pub fn pause(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let radius = (r.width() * 0.065).max(1.0) as u8;
    bar(p, r, 0.22, 0.18, 0.40, 0.82, color, radius as f32);
    bar(p, r, 0.60, 0.18, 0.78, 0.82, color, radius as f32);
}

pub fn stop(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let radius = (r.width() * 0.14).max(1.5) as u8;
    let square = Rect::from_center_size(r.center(), Vec2::splat(r.width() * 0.56));
    p.rect_filled(square, CornerRadius::same(radius), color);
}

/// Drag handle: two columns of three soft dots, used on reorderable rows.
/// Dot size follows both the stroke weight and the icon box so the grip stays
/// visible at 16 px without looking heavy at toolbar sizes.
pub fn grip(p: &Painter, r: Rect, color: Color32, w: f32) {
    let radius = (w * 0.72).max(r.width() * 0.065);
    for x in [0.34f32, 0.66] {
        for y in [0.24f32, 0.5, 0.76] {
            p.circle_filled(at(r, x, y), radius, color);
        }
    }
}

/// Edit: an outlined pencil leaning from its point at the lower-left to its
/// cap at the upper-right. `along` runs from the point toward the cap and
/// `across` is the perpendicular offset, so the cone, barrel and seam stay
/// symmetric. Corners are rounded with the same small dots as `check`.
pub fn pencil(p: &Painter, r: Rect, color: Color32, w: f32) {
    let diag = std::f32::consts::FRAC_1_SQRT_2;
    let pt = |along: f32, across: f32| {
        at(r, 0.11 + along * diag + across * diag, 0.89 - along * diag + across * diag)
    };
    let half_width = 0.10;
    let tip = pt(0.0, 0.0);
    let lower_shoulder = pt(0.27, half_width);
    let lower_end = pt(0.97, half_width);
    let upper_end = pt(0.97, -half_width);
    let upper_shoulder = pt(0.27, -half_width);
    let stroke = Stroke::new(w, color);
    for (a, b) in [
        (tip, lower_shoulder),
        (lower_shoulder, lower_end),
        (lower_end, upper_end),
        (upper_end, upper_shoulder),
        (upper_shoulder, tip),
    ] {
        p.line_segment([a, b], stroke);
    }
    // Seam where the sharpened wood meets the barrel.
    p.line_segment([lower_shoulder, upper_shoulder], stroke);
    for corner in [tip, lower_shoulder, lower_end, upper_end, upper_shoulder] {
        p.circle_filled(corner, w * 0.5, color);
    }
}

/// Settings cog: a compact ring with eight rounded teeth and a centre pin.
/// Uses the same medium stroke as the other header icons, scaled with the box.
pub fn gear(p: &Painter, r: Rect, color: Color32, w: f32) {
    let c = r.center();
    let unit = r.width().min(r.height());
    let stroke = Stroke::new(w, color);
    // Ring and hub.
    p.circle_stroke(c, unit * 0.255, stroke);
    p.circle_filled(c, unit * 0.085, color);
    // Eight short radial teeth, rotated so the silhouette reads as a cog even
    // at 15 px. The taller strokes give the teeth a slightly heavier weight.
    let tooth = Stroke::new(w * 1.35, color);
    for i in 0..8 {
        let angle = std::f32::consts::TAU * i as f32 / 8.0 + std::f32::consts::FRAC_PI_8;
        let dir = Vec2::angled(angle);
        p.line_segment([c + dir * unit * 0.285, c + dir * unit * 0.455], tooth);
    }
}

pub fn check(p: &Painter, r: Rect, color: Color32, w: f32) {
    let pts = [at(r, 0.18, 0.54), at(r, 0.41, 0.76), at(r, 0.84, 0.25)];
    for pair in pts.windows(2) {
        p.line_segment([pair[0], pair[1]], Stroke::new(w, color));
    }
    // Round the joints with small dots so the tick does not look chiselled.
    for pt in [pts[0], pts[1], pts[2]] {
        p.circle_filled(pt, w * 0.5, color);
    }
}

/// The same tick as [`check`], drawn along its stroke up to `progress`
/// (0..=1). Used while a task checkbox eases between unchecked and checked.
pub fn check_partial(p: &Painter, r: Rect, color: Color32, w: f32, progress: f32) {
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return;
    }
    let pts = [at(r, 0.18, 0.54), at(r, 0.41, 0.76), at(r, 0.84, 0.25)];
    let first = pts[1] - pts[0];
    let second = pts[2] - pts[1];
    let total = first.length() + second.length();
    let mut left = total * progress;
    if left <= first.length() {
        let end = pts[0] + first * (left / first.length());
        p.line_segment([pts[0], end], Stroke::new(w, color));
        p.circle_filled(pts[0], w * 0.5, color);
        if left >= first.length() - 0.01 {
            p.circle_filled(pts[1], w * 0.5, color);
        } else {
            p.circle_filled(end, w * 0.5, color);
        }
        return;
    }
    p.line_segment([pts[0], pts[1]], Stroke::new(w, color));
    p.circle_filled(pts[0], w * 0.5, color);
    p.circle_filled(pts[1], w * 0.5, color);
    left -= first.length();
    let end = pts[1] + second * (left / second.length()).clamp(0.0, 1.0);
    p.line_segment([pts[1], end], Stroke::new(w, color));
    p.circle_filled(end, w * 0.5, color);
    if left >= second.length() - 0.01 {
        p.circle_filled(pts[2], w * 0.5, color);
    }
}

pub fn alert(p: &Painter, r: Rect, color: Color32, w: f32) {
    let pts = [at(r, 0.5, 0.14), at(r, 0.90, 0.82), at(r, 0.10, 0.82)];
    for pt in pts {
        p.circle_filled(pt, w * 0.42, color);
    }
    for i in 0..3 {
        let stroke = Stroke::new(w, color);
        p.line_segment([pts[i], pts[(i + 1) % 3]], stroke);
    }
    // Exclamation mark in the lower body of the triangle.
    line(p, r, 0.5, 0.38, 0.5, 0.60, color, w);
    p.circle_filled(at(r, 0.5, 0.71), w * 0.55, color);
}

/// Warning: the same triangle-and-exclamation mark as [`alert`], exposed
/// under the plain name for task-queue failure badges. One drawing, no fork.
pub fn warning(p: &Painter, r: Rect, color: Color32, w: f32) {
    alert(p, r, color, w);
}

pub fn sun(p: &Painter, r: Rect, color: Color32, w: f32) {
    let c = r.center();
    let radius = r.width() * 0.21;
    p.circle_stroke(c, radius, Stroke::new(w, color));
    p.circle_filled(c, radius * 0.45, color);
    for i in 0..8 {
        let angle = i as f32 * std::f32::consts::TAU / 8.0;
        let dir = Vec2::angled(angle);
        let a = c + dir * (radius + w * 1.3);
        let b = c + dir * (radius + w * 2.7);
        p.line_segment([a, b], Stroke::new(w, color));
    }
}

pub fn moon(p: &Painter, r: Rect, color: Color32, w: f32, cut: Color32) {
    // A crescent: full disc, then a second disc in the button ground cuts it.
    let c = r.center();
    let radius = r.width() * 0.33;
    p.circle_filled(c, radius, color);
    p.circle_filled(c + Vec2::new(radius * 0.55, -radius * 0.35), radius * 0.86, cut);
    // A small star to keep the night readable at 16 px.
    p.circle_filled(at(r, 0.74, 0.28), w * 0.55, color);
    p.circle_filled(at(r, 0.82, 0.52), w * 0.38, color);
}

pub fn clock(p: &Painter, r: Rect, color: Color32, w: f32) {
    let c = r.center();
    p.circle_stroke(c, r.width() * 0.36, Stroke::new(w, color));
    line(p, r, 0.5, 0.30, 0.5, 0.52, color, w);
    line(p, r, 0.5, 0.52, 0.66, 0.62, color, w);
}

pub fn lock(p: &Painter, r: Rect, color: Color32, w: f32) {
    let body = Rect::from_min_max(at(r, 0.22, 0.46), at(r, 0.78, 0.86));
    p.rect_filled(body, CornerRadius::same((r.width() * 0.09).max(1.0) as u8), color);
    // Shackle: a semicircular arch drawn as short segments.
    let c = at(r, 0.5, 0.46);
    let rad = r.width() * 0.20;
    let mut prev = at(r, 0.30, 0.54);
    for i in 1..=10 {
        let angle = std::f32::consts::PI + i as f32 / 10.0 * std::f32::consts::PI;
        let pt = c + Vec2::angled(angle) * rad + Vec2::new(0.0, 0.0);
        p.line_segment([prev, pt], Stroke::new(w, color));
        prev = pt;
    }
    p.line_segment([at(r, 0.30, 0.47), at(r, 0.30, 0.56)], Stroke::new(w, color));
    p.line_segment([at(r, 0.70, 0.47), at(r, 0.70, 0.56)], Stroke::new(w, color));
}

/// Upgrade mark: an arrow rising out of an open tray.
pub fn update(p: &Painter, r: Rect, color: Color32, w: f32) {
    let stroke = Stroke::new(w, color);
    // Arrow shaft and symmetric head.
    p.line_segment([at(r, 0.5, 0.68), at(r, 0.5, 0.14)], stroke);
    p.line_segment([at(r, 0.5, 0.14), at(r, 0.26, 0.38)], stroke);
    p.line_segment([at(r, 0.5, 0.14), at(r, 0.74, 0.38)], stroke);
    // Tray below, with softened elbows.
    p.line_segment([at(r, 0.10, 0.58), at(r, 0.10, 0.88)], stroke);
    p.line_segment([at(r, 0.10, 0.88), at(r, 0.90, 0.88)], stroke);
    p.line_segment([at(r, 0.90, 0.88), at(r, 0.90, 0.58)], stroke);
    for pt in [at(r, 0.10, 0.88), at(r, 0.90, 0.88)] {
        p.circle_filled(pt, w * 0.5, color);
    }
}

pub fn arrow_right(p: &Painter, r: Rect, color: Color32, w: f32) {
    line(p, r, 0.16, 0.5, 0.80, 0.5, color, w);
    line(p, r, 0.56, 0.26, 0.82, 0.5, color, w);
    line(p, r, 0.56, 0.74, 0.82, 0.5, color, w);
}

pub fn chevron_down(p: &Painter, r: Rect, color: Color32, w: f32) {
    line(p, r, 0.22, 0.38, 0.5, 0.66, color, w);
    line(p, r, 0.5, 0.66, 0.78, 0.38, color, w);
}

pub fn chevron_up(p: &Painter, r: Rect, color: Color32, w: f32) {
    line(p, r, 0.22, 0.62, 0.5, 0.34, color, w);
    line(p, r, 0.5, 0.34, 0.78, 0.62, color, w);
}

/// Trial-run again: one open clockwise ring with its arrowhead at the
/// upper-right gap. Drawn in the same rounded stroke language as the others.
pub fn refresh(p: &Painter, r: Rect, color: Color32, w: f32) {
    let stroke = Stroke::new(w, color);
    let c = r.center();
    let radius = r.width() * 0.30;
    let start = -24.0f32.to_radians();
    let end = 284.0f32.to_radians();
    let steps = 24;
    let mut pts: Vec<Pos2> = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let angle = start + (end - start) * i as f32 / steps as f32;
        pts.push(c + Vec2::new(angle.cos() * radius, angle.sin() * radius));
    }
    let tip = *pts.last().unwrap();
    // Clockwise tangent at the end of the arc; the two barbs trail behind it.
    let tangent = Vec2::new((-end).sin(), end.cos());
    let normal = Vec2::new(-tangent.y, tangent.x);
    for side in [-1.0f32, 1.0] {
        let wing = tip - tangent * (r.width() * 0.17) + normal * side * (r.width() * 0.16);
        p.line_segment([tip, wing], stroke);
    }
    p.add(egui::Shape::line(pts, stroke));
}

pub fn minus(p: &Painter, r: Rect, color: Color32, _w: f32) {
    let t = 0.085;
    bar(p, r, 0.2, 0.5 - t, 0.8, 0.5 + t, color, 1.0);
}

pub fn copy(p: &Painter, r: Rect, color: Color32, w: f32) {
    let back = Rect::from_min_max(at(r, 0.16, 0.16), at(r, 0.66, 0.66));
    p.rect_stroke(back, CornerRadius::same(2), Stroke::new(w, color), StrokeKind::Inside);
    let front = Rect::from_min_max(at(r, 0.34, 0.34), at(r, 0.84, 0.84));
    p.rect_filled(front, CornerRadius::same(2), color);
    let inner = Rect::from_min_max(at(r, 0.465, 0.465), at(r, 0.715, 0.715));
    p.rect_filled(inner, CornerRadius::same(1), color);
}

pub fn output_folder(p: &Painter, r: Rect, color: Color32, w: f32) {
    folder(p, r, color, w);
    // Tiny arrow breaking out of the folder body.
    let c = r.center();
    let up = pos2(c.x + r.width() * 0.14, c.y + r.height() * 0.02);
    let tip = pos2(c.x + r.width() * 0.14, c.y - r.height() * 0.15);
    p.line_segment([up, tip], Stroke::new(w, color));
    p.line_segment([tip, pos2(tip.x - r.width() * 0.11, tip.y + r.height() * 0.10)], Stroke::new(w, color));
    p.line_segment([tip, pos2(tip.x + r.width() * 0.11, tip.y + r.height() * 0.10)], Stroke::new(w, color));
}

/// The product mark: a warm amber film cell with perforations and a play
/// triangle, drawn as vector shapes so it stays crisp at every DPI.
pub fn logo(p: &Painter, rect: Rect, pal: &Palette) {
    let rad = (rect.width() * 0.26) as u8;
    p.rect_filled(rect, CornerRadius::same(rad), pal.accent);
    // Soft warm bottom edge for a little material depth.
    let shade = Rect::from_min_max(
        pos2(rect.min.x, rect.max.y - rect.height() * 0.42),
        rect.max,
    );
    p.rect_filled(shade, CornerRadius { nw: 0, ne: 0, sw: rad, se: rad }, pal.accent_pressed);
    // Film cell.
    let cell = Rect::from_min_max(at(rect, 0.30, 0.185), at(rect, 0.70, 0.815));
    p.rect_filled(cell, CornerRadius::same((rect.width() * 0.07) as u8), pal.on_accent);
    // Play triangle inside the cell.
    let tri = vec![at(rect, 0.435, 0.38), at(rect, 0.60, 0.5), at(rect, 0.435, 0.62)];
    p.add(egui::Shape::convex_polygon(tri, pal.accent, Stroke::NONE));
    // Perforations on both margins.
    for y in [0.27f32, 0.5, 0.73] {
        for x in [0.125f32, 0.815] {
            let hole = Rect::from_min_max(at(rect, x, y - 0.045), at(rect, x + 0.06, y + 0.045));
            p.rect_filled(hole, CornerRadius::same(1), pal.on_accent);
        }
    }
}

/// The empty-state plate: a strip of film bending into a developing tray,
/// drawn with the same stroke language as the icons. `t` (seconds) drives a
/// slow amber pulse on the safelight lamp so the empty state is alive.
pub fn drop_plate(p: &Painter, center: Pos2, scale: f32, pal: &Palette, t: f32) {
    let s = scale;
    let x0 = center.x - 92.0 * s;
    let y0 = center.y - 60.0 * s;
    let stroke = (2.0 * s).max(1.5);
    let ink = pal.accent_text;
    let dim = pal.line_strong;

    // Tray: an open developing dish.
    let tray_top = y0 + 78.0 * s;
    let tray_bottom = y0 + 108.0 * s;
    let tray = Rect::from_min_max(pos2(x0 + 24.0 * s, tray_top), pos2(x0 + 160.0 * s, tray_bottom));
    p.rect_filled(tray, CornerRadius::same((8.0 * s) as u8), pal.well);
    p.rect_stroke(tray, CornerRadius::same((8.0 * s) as u8), Stroke::new(stroke * 0.75, dim), StrokeKind::Inside);
    // Liquid surface line inside the tray.
    p.line_segment(
        [pos2(tray.min.x + 12.0 * s, tray_top + 16.0 * s), pos2(tray.max.x - 12.0 * s, tray_top + 16.0 * s)],
        Stroke::new(stroke * 0.6, pal.accent_border),
    );

    // Film strip: three cells on a gently sagging ribbon that dips into the tray.
    let strip_y = y0 + 8.0 * s;
    let cell_w = 34.0 * s;
    let cell_h = 30.0 * s;
    for (i, tint) in [pal.accent_border, pal.accent, pal.accent_border].iter().enumerate() {
        let cx = x0 + 52.0 * s + i as f32 * 42.0 * s;
        let cy = strip_y + if i == 1 { 2.0 * s } else { 0.0 };
        let cell = Rect::from_min_max(pos2(cx, cy), pos2(cx + cell_w, cy + cell_h));
        p.rect_filled(cell, CornerRadius::same((4.0 * s) as u8), pal.surface);
        p.rect_stroke(cell, CornerRadius::same((4.0 * s) as u8), Stroke::new(stroke, *tint), StrokeKind::Inside);
        // Perforation dots above and below each cell.
        for k in 0..4 {
            let hx = cell.min.x + (5.0 + k as f32 * 8.5) * s;
            let top_hole = Rect::from_min_size(pos2(hx, cy - 6.0 * s), Vec2::new(4.0 * s, 3.0 * s));
            let bot_hole = Rect::from_min_size(pos2(hx, cy + cell_h + 3.0 * s), Vec2::new(4.0 * s, 3.0 * s));
            p.rect_filled(top_hole, CornerRadius::same(1), dim);
            p.rect_filled(bot_hole, CornerRadius::same(1), dim);
        }
    }
    // Downward arrow from the middle frame into the tray.
    let ax = x0 + 92.0 * s;
    let ay = y0 + 52.0 * s;
    let arrow_col = ink;
    p.line_segment([pos2(ax, ay), pos2(ax, ay + 17.0 * s)], Stroke::new(stroke, arrow_col));
    p.line_segment([pos2(ax, ay + 17.0 * s), pos2(ax - 7.0 * s, ay + 9.5 * s)], Stroke::new(stroke, arrow_col));
    p.line_segment([pos2(ax, ay + 17.0 * s), pos2(ax + 7.0 * s, ay + 9.5 * s)], Stroke::new(stroke, arrow_col));

    // Safelight lamp in the top-right corner, breathing slowly.
    let pulse = 0.5 + 0.5 * (t * 1.6).sin();
    let lamp_c = pos2(x0 + 184.0 * s, y0 + 16.0 * s);
    let lamp = lerp_color(pal.accent_border, pal.accent, 0.35 + 0.5 * pulse);
    p.circle_filled(lamp_c, 11.0 * s, pal.accent_tint);
    p.circle_filled(lamp_c, 5.5 * s, lamp);
    for i in 0..6 {
        let angle = std::f32::consts::PI * (0.15 + 0.14 * i as f32);
        let dir = Vec2::angled(angle);
        p.line_segment(
            [lamp_c + dir * 10.0 * s, lamp_c + dir * (14.0 + 1.5 * pulse) * s],
            Stroke::new(stroke * 0.8, lamp),
        );
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}