//! Real libass pixel checks for the Clear burn-in style. Ignored by default:
//! `cargo test --offline --locked --test subtitle_style_e2e -- --ignored --nocapture`

use std::fs;
use std::path::Path;
use std::process::Command;

use anque_video_converter::subtitle_style::{prepare_burn_subtitle, SubtitleStyle};

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        vendor.to_string_lossy().into_owned()
    } else {
        std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to an ffmpeg binary")
    }
}

struct Ink {
    frame_w: usize,
    frame_h: usize,
    bright: usize,
    dark: usize,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
}

impl Ink {
    fn width(&self) -> usize {
        self.max_x + 1 - self.min_x
    }
    fn height(&self) -> usize {
        self.max_y + 1 - self.min_y
    }
    fn center_x(&self) -> f32 {
        (self.min_x as f32 + self.max_x as f32) / 2.0
    }
    fn center_y(&self) -> f32 {
        (self.min_y as f32 + self.max_y as f32) / 2.0
    }
}

fn render_ink(tag: &str, width: u32, height: u32, srt_text: &str) -> Ink {
    let ff = ffmpeg();
    let dir = std::env::temp_dir().join(format!("anque-style-e2e-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let srt = dir.join("caption.srt");
    fs::write(&srt, format!("1\n00:00:00,000 --> 00:00:05,000\n{srt_text}\n")).unwrap();
    let work = dir.join("work");
    let asset = prepare_burn_subtitle(&srt, &work, "burn", (width, height), SubtitleStyle::Auto).expect("prepare styled subtitle");
    assert_eq!(asset.filter, "subtitles=burn.ass");
    // Render one real frame through the bundled libass over neutral 50% grey,
    // so both white glyphs and the dark outline are measurable against it.
    let out = Command::new(&ff)
        .current_dir(&work)
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", &format!("color=c=0x808080:s={width}x{height}:r=25:d=1"), "-vf", "subtitles=burn.ass", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .expect("run libass render");
    assert!(out.status.success(), "ffmpeg render failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let w = width as usize;
    let h = height as usize;
    assert_eq!(out.stdout.len(), w * h * 3, "one raw rgb24 frame");
    let mut ink = Ink { frame_w: w, frame_h: h, bright: 0, dark: 0, min_x: w, max_x: 0, min_y: h, max_y: 0 };
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 3;
            let (r, g, b) = (out.stdout[i], out.stdout[i + 1], out.stdout[i + 2]);
            if r > 215 && g > 215 && b > 215 {
                ink.bright += 1;
                ink.min_x = ink.min_x.min(x);
                ink.max_x = ink.max_x.max(x);
                ink.min_y = ink.min_y.min(y);
                ink.max_y = ink.max_y.max(y);
            } else if r < 85 && g < 85 && b < 85 {
                ink.dark += 1;
            }
        }
    }
    let _ = fs::remove_dir_all(&dir);
    ink
}

#[test]
#[ignore = "real libass render at 1080p/4K/portrait; roughly a few seconds"]
fn clear_style_renders_centred_readable_cjk_with_dark_outline_at_frame_relative_sizes() {
    let text = "清晰字幕居中测试";
    let hd = render_ink("hd", 1920, 1080, text);
    println!("landscape 1080p: bright={} dark={} bbox=({}..{})x({}..{}) {}x{} centre=({:.1},{:.1})", hd.bright, hd.dark, hd.min_x, hd.max_x, hd.min_y, hd.max_y, hd.width(), hd.height(), hd.center_x(), hd.center_y());
    assert!(hd.bright > 1500, "white CJK glyph interiors actually render: {}", hd.bright);
    assert!(hd.dark > 800, "dark outline is visibly painted around white glyphs: dark={} bright={}", hd.dark, hd.bright);
    assert!((hd.center_x() - 960.0).abs() <= 3.0, "horizontally centred, got {:.1}", hd.center_x());
    assert!((330..=430).contains(&hd.width()), "nominal 59.4 px fits the eight CJK glyphs on one line at ≈358 px ink width: {}", hd.width());
    assert!((35..=60).contains(&hd.height()), "visible CJK ink height ≈43 px corresponds to the 59.4 px nominal frame-relative font: {}", hd.height());
    let bottom_gap = hd.frame_h - 1 - hd.max_y;
    assert!((70..=125).contains(&bottom_gap), "caption sits ~92 px above the bottom edge, got gap {bottom_gap}");
    assert!(hd.min_x >= 192 && hd.frame_w - 1 - hd.max_x >= 192, "within 10% side safe area: {}..{}", hd.min_x, hd.max_x);

    let uhd = render_ink("uhd", 3840, 2160, text);
    println!("landscape 4K: bright={} dark={} width={} height={} centre_x={:.1} bottom_gap={}", uhd.bright, uhd.dark, uhd.width(), uhd.height(), uhd.center_x(), uhd.frame_h - 1 - uhd.max_y);
    assert!(uhd.bright > hd.bright * 3, "4K glyph area is about four times 1080p");
    assert!(uhd.width() as f32 / hd.width() as f32 >= 1.85, "4K caption scales with height: {} vs {}", uhd.width(), hd.width());
    assert!(uhd.height() as f32 / hd.height() as f32 >= 1.75, "4K caption height scales: {} vs {}", uhd.height(), hd.height());
    assert!((uhd.center_x() - 1920.0).abs() <= 4.0, "4K centred, got {:.1}", uhd.center_x());
    let uhd_gap = uhd.frame_h - 1 - uhd.max_y;
    assert!((160..=245).contains(&uhd_gap), "4K bottom margin scales to ≈184 px, got {uhd_gap}");

    let portrait = render_ink("portrait", 1080, 1920, text);
    println!("portrait 1080x1920: bright={} dark={} bbox=({}..{})x({}..{}) {}x{} centre=({:.1},{:.1}) bottom_gap={}", portrait.bright, portrait.dark, portrait.min_x, portrait.max_x, portrait.min_y, portrait.max_y, portrait.width(), portrait.height(), portrait.center_x(), portrait.center_y(), portrait.frame_h - 1 - portrait.max_y);
    assert!(portrait.bright > 1500 && portrait.dark > 800, "portrait CJK is white with a dark outline");
    assert!((portrait.center_x() - 540.0).abs() <= 3.0, "portrait horizontally centred, got {:.1}", portrait.center_x());
    assert!((320..=430).contains(&portrait.width()), "portrait nominal 59.4 px fits the line inside its safe width: {}", portrait.width());
    assert!((35..=60).contains(&portrait.height()), "portrait glyph ink height: {}", portrait.height());
    let ratio = portrait.center_y() / portrait.frame_h as f32;
    assert!((0.67..=0.74).contains(&ratio), "portrait optical centre in the lower-third 68–74% zone, got {:.3}", ratio);
    let gap = portrait.frame_h - 1 - portrait.max_y;
    assert!(gap as f32 >= portrait.frame_h as f32 * 0.20, "portrait caption clears the bottom 20% platform UI zone: gap {gap}");
    assert!(portrait.min_x >= 135 && portrait.frame_w - 1 - portrait.max_x >= 135, "portrait respects 12.5% side safe area: {}..{}", portrait.min_x, portrait.max_x);
}