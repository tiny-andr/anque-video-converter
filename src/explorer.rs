//! Windows Explorer integration: reveal a file, open a folder.

use std::path::Path;
#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::io;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::path::PathBuf;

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

/// Resolve the Windows shell executable to an absolute path.
#[cfg(windows)]
fn explorer_executable() -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot").filter(|root| !root.is_empty()) {
        let candidate = PathBuf::from(root).join("explorer.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(r"C:\Windows\explorer.exe")
}

/// Encode a native path or argument for the wide Win32 shell API.
#[cfg(windows)]
fn wide_null(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Invoke a verb through the Windows shell instead of spawning `explorer.exe`
/// directly.
///
/// `Command::spawn` for Explorer returned `ERROR_NOT_SUPPORTED` (Windows
/// error 50) from real pointer clicks on the GUI thread, including the
/// bottom-right "Open output folder" shortcut. The failure depended on how
/// the GUI was launched, so console probes and background launches missed it,
/// and the ignored `Result` made every click look like a no-op. ShellExecute
/// hands the request to the running shell and works for folders and `/select`.
#[cfg(windows)]
fn shell_execute(verb: &str, file: &OsStr, params: Option<&OsStr>) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb = wide_null(OsStr::new(verb));
    let file = wide_null(file);
    let params = params.map(wide_null);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ref().map_or(std::ptr::null(), |value| value.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW's historical return contract: values above 32 are success,
    // smaller values are error codes (not a Win32 instance handle).
    if result as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as isize as i32))
    }
}

/// Open a folder with its shell verb (Windows Explorer for directories).
#[cfg(windows)]
fn shell_open_folder(folder: &Path) -> io::Result<()> {
    shell_execute("explore", folder.as_os_str(), None)
}

/// Open a new Explorer window with the file selected.
#[cfg(windows)]
fn shell_reveal_file(file: &Path) -> io::Result<()> {
    let explorer = explorer_executable();
    let select = explorer_select_arg(file);
    shell_execute("open", explorer.as_os_str(), Some(OsStr::new(&select)))
}

/// Reveal a file, or open its folder, in Windows Explorer.
pub fn open_in_explorer(path: &str) {
    let target = Path::new(path);
    #[cfg(windows)]
    {
        if target.is_file() {
            let _ = shell_reveal_file(target);
        } else {
            let folder = if target.is_dir() {
                Some(target.to_path_buf())
            } else {
                target.parent().map(|p| p.to_path_buf())
            };
            if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
                let _ = shell_open_folder(&folder);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = target;
    }
}

/// Open a folder directly (the "open output folder" shortcut and menu action).
pub fn open_folder(path: &str) {
    let target = Path::new(path);
    #[cfg(windows)]
    {
        if target.is_dir() {
            let _ = shell_open_folder(target);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_switch_quotes_only_the_full_path() {
        let target = Path::new(r"H:\Project\output\Episode 01, Part 2 - 中文成片.mp4");
        assert_eq!(explorer_select_arg(target), "/select,\"H:\\Project\\output\\Episode 01, Part 2 - 中文成片.mp4\"");
        // The failure mode that opened Documents: a quoted whole argument.
        assert!(!explorer_select_arg(target).starts_with('"'));
    }

    #[cfg(windows)]
    #[test]
    fn reveal_targets_the_absolute_shell_and_passes_the_raw_select_switch() {
        let explorer = explorer_executable();
        assert!(explorer.is_absolute(), "Explorer must be resolved to an absolute shell path: {explorer:?}");
        assert_eq!(explorer.file_name().and_then(|n| n.to_str()).map(|n| n.to_ascii_lowercase()).as_deref(), Some("explorer.exe"));
        assert!(explorer.is_file(), "the resolved Windows shell must exist: {explorer:?}");
        let target = Path::new(r"H:\Project\输出 目录, Part 2\合成 片段.mp4");
        assert_eq!(explorer_select_arg(target), r#"/select,"H:\Project\输出 目录, Part 2\合成 片段.mp4""#);
    }

    #[cfg(windows)]
    #[test]
    fn shell_text_is_utf16_nul_terminated() {
        let wide = wide_null(OsStr::new("输出 目录"));
        let expected: Vec<u16> = "输出 目录".encode_utf16().chain(std::iter::once(0)).collect();
        assert_eq!(wide, expected);
        assert_eq!(wide.last(), Some(&0));
        assert_eq!(wide_null(OsStr::new("explore")), "explore\0".encode_utf16().collect::<Vec<_>>());
    }
}
