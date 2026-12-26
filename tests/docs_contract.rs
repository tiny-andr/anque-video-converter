//! Mechanical contracts for agent-facing documentation. If one of these fails,
//! the message names the stale document or token to update.

use anque_video_converter::theme::{palette, Palette, ThemeKind};
use anque_video_converter::update;
use eframe::egui::Color32;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

type Picker = fn(&Palette) -> Color32;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn design_colors() -> BTreeMap<String, String> {
    let text = fs::read_to_string(repo_root().join("DESIGN.md")).expect("read DESIGN.md");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("---"), "DESIGN.md must start with YAML frontmatter");
    let mut in_colors = false;
    let mut colors = BTreeMap::new();
    for line in lines {
        if line == "---" {
            break;
        }
        if line == "colors:" {
            in_colors = true;
            continue;
        }
        if !in_colors || !line.starts_with("  ") {
            continue;
        }
        let (name, value) = line
            .trim()
            .split_once(':')
            .unwrap_or_else(|| panic!("DESIGN.md frontmatter color line has no colon: {line:?}"));
        let value = value.trim().trim_matches('"').to_ascii_uppercase();
        assert!(
            colors.insert(name.to_string(), value).is_none(),
            "DESIGN.md frontmatter repeats color token `{name}`"
        );
    }
    assert!(!colors.is_empty(), "DESIGN.md frontmatter has no colors");
    colors
}

fn hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

fn assert_colors(
    doc: &BTreeMap<String, String>,
    kind: ThemeKind,
    theme: &str,
    expected: &[(&str, Picker)],
) {
    let p = palette(kind);
    for (token, pick) in expected {
        let actual = hex(pick(&p));
        let documented = doc.get(*token).unwrap_or_else(|| {
            panic!(
                "DESIGN.md frontmatter is missing `{token}` for {theme}; add `{token}: \"{actual}\"` from src/theme.rs palette({theme})"
            )
        });
        assert_eq!(
            documented, &actual,
            "DESIGN.md frontmatter color `{token}` is {documented}, but src/theme.rs palette({theme}) has {actual}; update DESIGN.md to match the code"
        );
    }
}

#[test]
fn design_frontmatter_colors_match_theme_palette() {
    const DARK: &[(&str, Picker)] = &[
        ("darkroom-black", |p| p.bg),
        ("header-umber", |p| p.bar),
        ("panel-umber", |p| p.panel),
        ("queue-surface", |p| p.surface),
        ("well-ink", |p| p.well),
        ("footer-soot", |p| p.footer),
        ("raised-umber", |p| p.raised),
        ("raised-hover", |p| p.raised_hover),
        ("pressed-umber", |p| p.pressed),
        ("hairline", |p| p.line),
        ("strong-line", |p| p.line_strong),
        ("cream-text", |p| p.text),
        ("muted-taupe", |p| p.muted),
        ("faint-taupe", |p| p.faint),
        ("disabled-taupe", |p| p.disabled),
        ("safelight-amber", |p| p.accent),
        ("amber-hover", |p| p.accent_hover),
        ("amber-pressed", |p| p.accent_pressed),
        ("amber-ink", |p| p.on_accent),
        ("amber-readout", |p| p.accent_text),
        ("amber-tint", |p| p.accent_tint),
        ("amber-tint-hi", |p| p.accent_tint_hi),
        ("amber-border", |p| p.accent_border),
        ("label-rust-top", |p| p.label_bg_top),
        ("label-rust-bottom", |p| p.label_bg_bottom),
        ("label-rust-border", |p| p.label_border),
        ("label-cream", |p| p.label_text),
        ("label-dim", |p| p.label_dim),
        ("developer-green", |p| p.success),
        ("green-tint", |p| p.success_tint),
        ("green-border", |p| p.success_border),
        ("coral-danger", |p| p.danger),
        ("coral-tint", |p| p.danger_tint),
        ("coral-border", |p| p.danger_border),
        ("scroll-thumb", |p| p.scroll_thumb),
        ("row-hover", |p| p.row_hover),
        ("row-selected", |p| p.row_selected),
        ("tooltip-umber", |p| p.tooltip_bg),
    ];
    const LIGHT: &[(&str, Picker)] = &[
        ("paper-bg", |p| p.bg),
        ("header-paper", |p| p.bar),
        ("panel-paper", |p| p.panel),
        ("surface-paper", |p| p.surface),
        ("well-paper", |p| p.well),
        ("footer-paper", |p| p.footer),
        ("raised-paper", |p| p.raised),
        ("raised-hover-paper", |p| p.raised_hover),
        ("pressed-paper", |p| p.pressed),
        ("line-paper", |p| p.line),
        ("strong-line-paper", |p| p.line_strong),
        ("ink", |p| p.text),
        ("muted-ink", |p| p.muted),
        ("faint-ink", |p| p.faint),
        ("disabled-ink", |p| p.disabled),
        ("amber-day", |p| p.accent),
        ("amber-day-hover", |p| p.accent_hover),
        ("amber-day-pressed", |p| p.accent_pressed),
        ("amber-day-ink", |p| p.on_accent),
        ("amber-readout-day", |p| p.accent_text),
        ("amber-tint-day", |p| p.accent_tint),
        ("amber-tint-hi-day", |p| p.accent_tint_hi),
        ("amber-border-day", |p| p.accent_border),
        ("label-rust-top-day", |p| p.label_bg_top),
        ("label-rust-bottom-day", |p| p.label_bg_bottom),
        ("label-rust-border-day", |p| p.label_border),
        ("label-cream-day", |p| p.label_text),
        ("label-dim-day", |p| p.label_dim),
        ("developer-green-day", |p| p.success),
        ("green-tint-day", |p| p.success_tint),
        ("green-border-day", |p| p.success_border),
        ("coral-danger-day", |p| p.danger),
        ("coral-tint-day", |p| p.danger_tint),
        ("coral-border-day", |p| p.danger_border),
        ("scroll-thumb-day", |p| p.scroll_thumb),
        ("row-hover-day", |p| p.row_hover),
        ("row-selected-day", |p| p.row_selected),
        ("tooltip-ink", |p| p.tooltip_bg),
    ];

    let doc = design_colors();
    assert_colors(&doc, ThemeKind::Dark, "dark", DARK);
    assert_colors(&doc, ThemeKind::Light, "light", LIGHT);
    assert_eq!(
        doc.len(),
        DARK.len() + LIGHT.len(),
        "DESIGN.md frontmatter lists color tokens not present in the src/theme.rs palette: {:?}",
        doc.keys()
            .filter(|k| !DARK.iter().chain(LIGHT).any(|(name, _)| name == k))
            .collect::<Vec<_>>()
    );
}

#[test]
fn update_manifest_version_matches_package_version() {
    let text = fs::read_to_string(repo_root().join("update.json")).expect("read update.json");
    let manifest = update::parse_manifest(&text)
        .unwrap_or_else(|e| panic!("update.json fails the app's own manifest validation: {e:?}"));
    assert_eq!(
        manifest.version.to_string(),
        update::CURRENT_VERSION,
        "update.json version is {}, but Cargo.toml package version is {}; bump or restore update.json so both name the same release",
        manifest.version,
        update::CURRENT_VERSION
    );
}

fn local_link_targets(line: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("](") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find(')') else { break };
        let raw = rest[..end].trim();
        let target = raw.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']);
        if !target.is_empty()
            && !target.starts_with('#')
            && !target.starts_with("http://")
            && !target.starts_with("https://")
            && !target.starts_with("mailto:")
        {
            targets.push(target.split('#').next().unwrap_or("").to_string());
        }
        rest = &rest[end + 1..];
    }
    targets
}

fn markdown_docs() -> Vec<PathBuf> {
    let root = repo_root();
    let mut docs: Vec<PathBuf> = ["README.md", "README.zh-CN.md", "README.ja.md", "DEVELOPMENT.md", "PRODUCT.md", "DESIGN.md"]
        .iter()
        .map(|name| root.join(name))
        .collect();
    if let Ok(entries) = fs::read_dir(root.join("docs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                docs.push(path);
            }
        }
    }
    docs
}

#[test]
fn windows_release_statically_links_the_msvc_crt() {
    let config = fs::read_to_string(repo_root().join(".cargo/config.toml"))
        .expect("read .cargo/config.toml");
    assert!(
        config.contains("x86_64-pc-windows-msvc") && config.contains("+crt-static"),
        ".cargo/config.toml must keep `[target.x86_64-pc-windows-msvc] rustflags = [\"-C\", \"target-feature=+crt-static\"]`; \
         otherwise the installed app needs VCRUNTIME140.dll, which clean Windows 10/11 machines do not ship"
    );
}

#[test]
fn installer_offers_locales_tasks_and_forced_uninstall_cleanup() {
    let script = fs::read_to_string(repo_root().join("installer/anque-video-converter.iss"))
        .expect("read installer/anque-video-converter.iss");
    for language in ["chinesesimplified", "english", "japanese"] {
        assert!(script.contains(&format!("Name: \"{language}\"")), "installer is missing the `{language}` language choice");
    }
    let desktop = script.lines().find(|l| l.contains("Name: \"desktopicon\"")).expect("desktopicon task");
    assert!(!desktop.contains("unchecked"), "desktop shortcut must be checked by default: {desktop}");
    let autostart = script.lines().find(|l| l.contains("Name: \"autostart\"")).expect("autostart task");
    assert!(autostart.contains("Flags: unchecked"), "autostart must be unchecked by default: {autostart}");
    let launch = script
        .lines()
        .find(|l| l.trim_start().starts_with("Filename:") && l.contains("postinstall"))
        .expect("postinstall launch entry");
    assert!(launch.contains("skipifsilent"), "launch entry must stay postinstall-only: {launch}");
    assert!(script.contains("ValueName: \"{#MyAutostartValueName}\""), "autostart Run registry value missing");
    assert!(script.contains("function TerminateInstalledProcesses"), "uninstall must terminate running app processes");
    assert!(script.contains("CurUninstallStepChanged"), "uninstall cleanup callback missing");
    assert!(script.contains("WinTerminateProcess"), "uninstall must call TerminateProcess");
    assert!(
        script.contains("[InstallDelete]") && script.contains("{app}\\FFmpeg-README.txt"),
        "upgrades must remove the retired FFmpeg-README.txt left by older installers"
    );
}

#[test]
fn mesa_fallback_is_part_of_the_installer_payload() {
    let script = fs::read_to_string(repo_root().join("installer/anque-video-converter.iss"))
        .expect("read installer/anque-video-converter.iss");
    assert!(script.contains("vendor\\mesa\\opengl32.dll") && script.contains("vendor\\mesa\\libgallium_wgl.dll"));
    let build = fs::read_to_string(repo_root().join("build.bat")).expect("read build.bat");
    assert!(build.contains("vendor\\fetch_mesa.py"), "build.bat must fetch and verify the Mesa fallback");
}

#[test]
fn agent_doc_links_point_to_existing_files() {
    let root = repo_root();
    let mut broken = Vec::new();
    for doc in markdown_docs() {
        if !doc.exists() {
            continue;
        }
        let text = fs::read_to_string(&doc).expect("read markdown doc");
        for (index, line) in text.lines().enumerate() {
            for target in local_link_targets(line) {
                if target.is_empty() {
                    continue;
                }
                let base = doc.parent().unwrap_or(Path::new(&root));
                if !base.join(&target).exists() {
                    broken.push(format!(
                        "{}:{} links to `{target}` which does not exist; restore the target or update the link",
                        doc.strip_prefix(&root).unwrap_or(&doc).display(),
                        index + 1
                    ));
                }
            }
        }
    }
    assert!(broken.is_empty(), "broken documentation links:\n{}", broken.join("\n"));
}
