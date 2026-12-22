//! Windows Explorer integration: reveal a file, open a folder.

use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Explorer's `/select,` switch is parsed by its own command-line rules, not
/// the C runtime's argv rules. It needs `/select,"<full path>"` as raw text:
/// handing `Command::arg` one `/select,C:\My Videos\film.mp4` token makes Rust
/// wrap the whole thing in quotes, which Explorer ignores and opens Documents.
/// Only the path is quoted so spaces, commas and CJK names stay inside the
/// selected file argument.
#[cfg_attr(not(windows), allow(dead_code))]
fn explorer_select_arg(path: &Path) -> String {
    format!("/select,\"{}\"", path.display())
}

/// Reveal a file, or open a folder, in Windows Explorer.
pub fn open_in_explorer(path: &str) {
    let target = Path::new(path);
    if target.is_file() {
        let mut cmd = Command::new("explorer");
        #[cfg(windows)]
        {
            cmd.raw_arg(explorer_select_arg(target));
            cmd.creation_flags(0x0800_0000);
        }
        #[cfg(not(windows))]
        {
            cmd.arg(target);
        }
        let _ = cmd.spawn();
    } else {
        let folder = if target.is_dir() {
            Some(target.to_path_buf())
        } else {
            target.parent().map(|p| p.to_path_buf())
        };
        if let Some(folder) = folder {
            if folder.is_dir() {
                let mut cmd = Command::new("explorer");
                cmd.arg(folder);
                #[cfg(windows)]
                {
                    cmd.creation_flags(0x0800_0000);
                }
                let _ = cmd.spawn();
            }
        }
    }
}

/// Open a folder directly (the "open output folder" menu action).
pub fn open_folder(path: &str) {
    if Path::new(path).is_dir() {
        let mut cmd = Command::new("explorer");
        cmd.arg(path);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        let _ = cmd.spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_switch_quotes_only_the_full_path() {
        let target = Path::new(r"H:\Project\output\Episode 01, Part 2 - 中文成片.mp4");
        assert_eq!(
            explorer_select_arg(target),
            "/select,\"H:\\Project\\output\\Episode 01, Part 2 - 中文成片.mp4\""
        );
        // The failure mode that opened Documents: a quoted whole argument.
        assert!(!explorer_select_arg(target).starts_with('"'));
    }
}