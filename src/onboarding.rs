//! First-run onboarding tour: step definitions and navigation rules.
//!
//! The installer writes a fresh `install.id` next to the executable on every
//! install/upgrade/reinstall, so the tour opens once more on the first launch
//! after each installation. Completion stores that token as one long-lived
//! preference; profiles without an install token (portable/dev builds) fall
//! back to the single seen flag. Keeping the step order and copy keys here
//! makes the drawn overlay a thin renderer and lets tests check every language
//! covers every step.

use std::fs;
use std::path::Path;

/// Installer-generated per-installation token file beside the executable.
pub const INSTALL_ID_FILE: &str = "install.id";

/// Which visible control a step points at. `None` is a centered welcome card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourAnchor {
    None,
    TaskKind,
    AddFiles,
    Template,
    Sidebar,
    Start,
    Settings,
}

/// One guided stop: a highlighted region plus localized title, body and note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourStep {
    pub anchor: TourAnchor,
    pub title_key: &'static str,
    pub body_key: &'static str,
    pub note_key: &'static str,
}

pub const STEPS: &[TourStep] = &[
    TourStep {
        anchor: TourAnchor::None,
        title_key: "tour_welcome_title",
        body_key: "tour_welcome_body",
        note_key: "tour_welcome_note",
    },
    TourStep {
        anchor: TourAnchor::TaskKind,
        title_key: "tour_kind_title",
        body_key: "tour_kind_body",
        note_key: "tour_kind_note",
    },
    TourStep {
        anchor: TourAnchor::AddFiles,
        title_key: "tour_add_title",
        body_key: "tour_add_body",
        note_key: "tour_add_note",
    },
    TourStep {
        anchor: TourAnchor::Template,
        title_key: "tour_template_title",
        body_key: "tour_template_body",
        note_key: "tour_template_note",
    },
    TourStep {
        anchor: TourAnchor::Sidebar,
        title_key: "tour_sidebar_title",
        body_key: "tour_sidebar_body",
        note_key: "tour_sidebar_note",
    },
    TourStep {
        anchor: TourAnchor::Start,
        title_key: "tour_start_title",
        body_key: "tour_start_body",
        note_key: "tour_start_note",
    },
    TourStep {
        anchor: TourAnchor::Settings,
        title_key: "tour_settings_title",
        body_key: "tour_settings_body",
        note_key: "tour_settings_note",
    },
];

/// Accept only the short ASCII token the installer writes (timestamp and tick
/// count). Anything else is treated as absent so corrupt files cannot hide
/// the tour or inject arbitrary text into settings.
pub fn normalize_install_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return None;
    }
    if !trimmed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Read the installer token beside this executable, if the app was installed
/// (or run from a directory prepared like an installation).
pub fn read_install_id_from_dir(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(INSTALL_ID_FILE)).ok()?;
    normalize_install_id(&text)
}

pub fn current_install_id() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    read_install_id_from_dir(exe.parent()?)
}

/// The tour auto-opens until the user finishes or skips it once for the
/// current installation. With an installer token, a new installation or
/// overwrite installation (new token) opens it again even when the previous
/// installation was already acknowledged. Without a token (portable/dev
/// builds), the seen flag alone keeps it closed after the first completion.
pub fn is_tour_pending(seen_install_id: Option<&str>, current_install_id: Option<&str>, seen: bool) -> bool {
    match current_install_id {
        Some(id) => seen_install_id != Some(id),
        None => !seen,
    }
}

pub fn next_index(index: usize) -> usize {
    (index + 1).min(STEPS.len().saturating_sub(1))
}

pub fn prev_index(index: usize) -> usize {
    index.saturating_sub(1)
}

pub fn is_last(index: usize) -> bool {
    index + 1 >= STEPS.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{tr, Lang};

    #[test]
    fn first_run_tour_stays_pending_until_the_seen_flag_is_saved() {
        assert!(is_tour_pending(None, None, false), "a fresh or not-yet-seen portable profile opens the tour");
        assert!(!is_tour_pending(None, None, true), "finishing or skipping once keeps a portable profile closed");
    }

    #[test]
    fn a_new_installation_token_reopens_the_tour_once() {
        assert!(is_tour_pending(None, Some("install-a"), false));
        assert!(!is_tour_pending(Some("install-a"), Some("install-a"), true), "same installation stays closed");
        assert!(!is_tour_pending(Some("install-a"), Some("install-a"), false), "the matching token wins over the legacy flag");
        assert!(is_tour_pending(Some("install-a"), Some("install-b"), true), "overwrite install or reinstall opens it once again");
        assert!(is_tour_pending(Some("install-a"), Some("install-b"), false));
    }

    #[test]
    fn installer_tokens_are_validated_and_read_from_the_executable_directory() {
        assert_eq!(normalize_install_id(" 20261229-153045-123456 \n"), Some("20261229-153045-123456".into()));
        for junk in ["", "   ", "has space", "line\nbreak", "路径", &"x".repeat(129)] {
            assert_eq!(normalize_install_id(junk), None, "invalid token {junk:?}");
        }
        let dir = std::env::temp_dir().join(format!("anque-install-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_install_id_from_dir(&dir), None, "missing token falls back to the legacy flag");
        std::fs::write(dir.join(INSTALL_ID_FILE), "install-2026-a\r\n").unwrap();
        assert_eq!(read_install_id_from_dir(&dir).as_deref(), Some("install-2026-a"));
        std::fs::write(dir.join(INSTALL_ID_FILE), "bad token with spaces").unwrap();
        assert_eq!(read_install_id_from_dir(&dir), None, "malformed token is ignored");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn navigation_clamps_at_both_ends_and_marks_only_the_last_step_as_final() {
        assert_eq!(prev_index(0), 0);
        assert_eq!(next_index(0), 1);
        assert_eq!(next_index(STEPS.len() - 1), STEPS.len() - 1);
        assert_eq!(prev_index(STEPS.len() - 1), STEPS.len() - 2);
        for i in 0..STEPS.len() - 1 {
            assert!(!is_last(i), "step {i} is not the last");
        }
        assert!(is_last(STEPS.len() - 1));
    }

    #[test]
    fn every_step_has_complete_copy_in_all_three_languages() {
        for (index, step) in STEPS.iter().enumerate() {
            for key in [step.title_key, step.body_key, step.note_key] {
                for lang in [Lang::En, Lang::Zh, Lang::Ja] {
                    let text = tr(lang, key);
                    assert_ne!(text, "?", "step {index} key {key} missing for {lang:?}");
                    assert!(!text.trim().is_empty(), "step {index} key {key} is blank for {lang:?}");
                }
            }
        }
    }
}
