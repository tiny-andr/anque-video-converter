//! Windows Explorer integration: reveal a file, open a folder.

use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Reveal a file, or open a folder, in Windows Explorer.
pub fn open_in_explorer(path: &str) {
    let target = Path::new(path);
    if target.is_file() {
        let mut cmd = Command::new("explorer");
        cmd.arg(format!("/select,{}", target.display()));
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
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