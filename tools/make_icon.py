"""Render the Anque Video Converter film-cell mark into a multi-size Windows .ico.

The geometry mirrors make_icon() in src/main.rs: an amber rounded tile with a
darker warm foot, a dark film cell with an amber play triangle, and two columns
of three perforations. Each size is supersampled and box-filtered with
premultiplied alpha so small sizes stay crisp without dark fringes.
"""
from pathlib import Path

from PIL import Image

ACCENT = (255, 174, 92)
ACCENT_PRESSED = (234, 152, 69)
DARK = (34, 19, 4)
SIZES = [16, 24, 32, 48, 64, 128, 256]


def mix(a, b, t):
    t = max(0.0, min(1.0, t))
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def rounded_rect(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = max(x0 + r, min(x1 - r, x))
    cy = max(y0 + r, min(y1 - r, y))
    dx, dy = x - cx, y - cy
    return dx * dx + dy * dy <= r * r


def render(target, ss):
    n = target * ss
    rgba = bytearray(n * n * 4)
    r = 0.24
    perf_rows = (0.27, 0.50, 0.73)
    perf_cols = (0.125, 0.815)
    for y in range(n):
        fy = (y + 0.5) / n
        foot = max(0.0, min(1.0, (fy - 0.58) / 0.42)) if fy > 0.58 else 0.0
        foot_col = mix(ACCENT, ACCENT_PRESSED, foot)
        for x in range(n):
            fx = (x + 0.5) / n
            dx = max(abs(fx - 0.5) - (0.5 - r), 0.0)
            dy = max(abs(fy - 0.5) - (0.5 - r), 0.0)
            if dx * dx + dy * dy > r * r:
                continue
            col = foot_col if fy > 0.58 else ACCENT
            if rounded_rect(fx, fy, 0.30, 0.185, 0.70, 0.815, 0.07):
                col = DARK
                px = (0.60 - fx) / (0.60 - 0.435)
                py = abs(fy - 0.5)
                if 0.435 <= fx <= 0.60 and py <= px * 0.12:
                    col = ACCENT
            else:
                for py in perf_rows:
                    for px in perf_cols:
                        if rounded_rect(fx, fy, px, py - 0.045, px + 0.06, py + 0.045, 0.02):
                            col = DARK
            i = (y * n + x) * 4
            rgba[i : i + 4] = bytes((col[0], col[1], col[2], 255))
    samples = ss * ss
    out = bytearray(target * target * 4)
    for y in range(target):
        for x in range(target):
            sr = sg = sb = sa = 0
            for sy in range(ss):
                for sx in range(ss):
                    i = (((y * ss + sy) * n + (x * ss + sx)) * 4)
                    a = rgba[i + 3]
                    sr += rgba[i] * a
                    sg += rgba[i + 1] * a
                    sb += rgba[i + 2] * a
                    sa += a
            o = (y * target + x) * 4
            if sa:
                out[o] = sr // sa
                out[o + 1] = sg // sa
                out[o + 2] = sb // sa
            out[o + 3] = sa // samples
    return Image.frombytes("RGBA", (target, target), bytes(out))


def main():
    root = Path(__file__).resolve().parents[1]
    assets = root / "assets"
    assets.mkdir(exist_ok=True)
    frames = {}
    for size in SIZES:
        ss = 8 if size <= 48 else 4
        frames[size] = render(size, ss)
    base = frames[256]
    base.save(
        assets / "app.ico",
        format="ICO",
        sizes=[(s, s) for s in reversed(SIZES)],
        append_images=[frames[s] for s in reversed(SIZES) if s != 256],
    )
    base.save(assets / "app-icon.png")
    with Image.open(assets / "app.ico") as ico:
        print("sizes:", sorted(ico.info.get("sizes", [])))
    print("ico bytes:", (assets / "app.ico").stat().st_size)


if __name__ == "__main__":
    main()