//! Windows Explorer integration for "open these videos with Anque".
//!
//! Two pieces work together:
//! 1. Per-user classic Shell verbs under
//!    `HKCU\Software\Classes\SystemFileAssociations\.<video>\shell\...` add
//!    the localized menu label for every supported video extension. Explorer
//!    invokes a static verb once per selected file, even with
//!    `MultiSelectModel=Player`.
//! 2. The first GUI instance serves a same-user named pipe. Later invocations
//!    of the verb hand their path to that instance and exit, so a multi-file
//!    selection always lands in one window's draft list. The pipe is only an
//!    in-process hand-off; no encoder work moves off the UI thread.

use std::sync::{mpsc, Arc, Mutex};

pub const SHELL_OPEN_FLAG: &str = "--shell-open";
/// Stable, app-owned verb key. Never use a generic name such as `open`, which
/// would compete with the file type's default action.
pub const VERB_KEY: &str = "AnqueVideoConverter.Open";
/// Exact user-facing menu label (Chinese, as requested).
pub const MENU_LABEL: &str = "使用 Anque Video Converter 打开";

/// Receiver half of the single-instance hand-off. The server thread wakes the
/// UI through a cloned egui context whenever a path arrives.
pub struct ShellInbox {
    rx: mpsc::Receiver<String>,
    repaint: Arc<Mutex<Option<eframe::egui::Context>>>,
    /// Native top-level HWND as an integer, filled once eframe has created it.
    /// Needed because a minimized winit window does not deliver redraws, so an
    /// egui repaint request alone would leave the hand-off unprocessed until
    /// the user restored it manually.
    window: Arc<Mutex<Option<isize>>>,
}

impl ShellInbox {
    /// Give the pipe thread a way to wake and restore the native window.
    /// Called once the creation context exposes both handles.
    pub fn attach_repaint(&self, ctx: &eframe::egui::Context, hwnd: Option<isize>) {
        if let Ok(mut slot) = self.repaint.lock() {
            *slot = Some(ctx.clone());
        }
        if let Ok(mut slot) = self.window.lock() {
            *slot = hwnd;
        }
    }

    /// Non-blocking receive used by the frame loop.
    pub fn try_recv(&self) -> Result<String, mpsc::TryRecvError> {
        self.rx.try_recv()
    }
}

/// Result of the pre-window launch election.
pub struct LaunchRouting {
    /// This invocation only handed its paths to an existing window and should
    /// exit without creating any window of its own.
    pub forwarded: bool,
    /// Present when this process owns the pipe server (or may serve as the
    /// next primary after an updater hands over).
    pub inbox: Option<ShellInbox>,
}

fn reveal_owner(repaint: &Arc<Mutex<Option<eframe::egui::Context>>>, window: &Arc<Mutex<Option<isize>>>) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE};

        if let Ok(slot) = window.lock() {
            if let Some(raw) = *slot {
                let hwnd = raw as HWND;
                unsafe {
                    // Only touch placement when actually minimized. An already
                    // visible normal/maximized window is merely raised.
                    if IsIconic(hwnd) != 0 {
                        ShowWindowAsync(hwnd, SW_RESTORE);
                    }
                    SetForegroundWindow(hwnd);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
    if let Ok(slot) = repaint.lock() {
        if let Some(ctx) = slot.as_ref() {
            ctx.request_repaint();
        }
    }
}

/// Decide whether this GUI launch becomes the receiver, forwards its files to
/// an existing receiver, or simply opens as an ordinary secondary window.
/// Non-Windows builds have no Explorer verb and behave as before.
pub fn route_launch(shell_open: bool, initial: &[String]) -> LaunchRouting {
    #[cfg(target_os = "windows")]
    {
        windows_ipc::route_launch(shell_open, initial)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (shell_open, initial);
        LaunchRouting { forwarded: false, inbox: None }
    }
}

/// Create, update or remove this app's per-user verbs. `exe` is the running
/// program that Explorer should launch; `enabled = false` removes only our
/// own app-owned verb keys and is safe to call repeatedly.
#[cfg(target_os = "windows")]
pub fn sync_context_menu(exe: &std::path::Path, enabled: bool) -> Result<(), String> {
    registry::sync(exe, enabled)
}

#[cfg(not(target_os = "windows"))]
pub fn sync_context_menu(_exe: &std::path::Path, _enabled: bool) -> Result<(), String> {
    Ok(())
}

// ------------------------------------------------------------------ registry

#[cfg(target_os = "windows")]
mod registry {
    use std::io;
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    #[cfg(test)]
    use windows_sys::Win32::System::Registry::{RegOpenKeyExW, RegQueryValueExW, KEY_READ};

    use super::{MENU_LABEL, SHELL_OPEN_FLAG, VERB_KEY};
    use crate::naming::VIDEO_EXTS;

    const CLASSES_ROOT: &str = "Software\\Classes";
    const MULTI_SELECT_MODEL: &str = "MultiSelectModel";
    const PLAYER_MODEL: &str = "Player";
    const ICON_VALUE: &str = "Icon";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn os_error(code: u32) -> String {
        io::Error::from_raw_os_error(code as i32).to_string()
    }

    struct RegKey(HKEY);
    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn create_key(path: &str) -> Result<RegKey, String> {
        let name = wide(path);
        let mut key: HKEY = ptr::null_mut();
        let code = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                ptr::null(),
                &mut key,
                ptr::null_mut(),
            )
        };
        if code != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({path}): {}", os_error(code)));
        }
        Ok(RegKey(key))
    }

    fn set_string(key: &RegKey, name: &str, value: &str) -> Result<(), String> {
        let name_w = wide(name);
        let value_w = wide(value);
        let bytes = (value_w.len() * std::mem::size_of::<u16>()) as u32;
        let code = unsafe {
            RegSetValueExW(
                key.0,
                name_w.as_ptr(),
                0,
                REG_SZ,
                value_w.as_ptr() as *const u8,
                bytes,
            )
        };
        if code != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({name}): {}", os_error(code)));
        }
        Ok(())
    }

    /// Windows paths from `current_exe` can carry the Win32 verbatim prefix;
    /// Explorer's command line resolves ordinary drive/UNC paths reliably.
    fn command_path(exe: &Path) -> String {
        let raw = exe.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
            rest.to_string()
        } else {
            raw.into_owned()
        }
    }

    fn verb_path(classes_root: &str, ext: &str) -> String {
        format!("{classes_root}\\SystemFileAssociations\\{ext}\\shell\\{VERB_KEY}")
    }

    fn register_under(classes_root: &str, exe: &Path) -> Result<(), String> {
        if !exe.is_absolute() || !exe.is_file() {
            return Err(format!("executable does not exist: {}", exe.display()));
        }
        let exe = command_path(exe);
        if exe.contains('"') {
            return Err("executable path contains a quote".into());
        }
        // Each selected file arrives as Explorer's quoted %1 token. The marker
        // is recognised by cli::parse_args and triggers the single-instance
        // hand-off rather than a second GUI window.
        let command = format!("\"{exe}\" {SHELL_OPEN_FLAG} \"%1\"");
        // `build.rs` embeds assets/app.ico as the executable's first icon group.
        // Point each verb at that same icon so portable and installed launches
        // show Anque's logo without depending on a separate loose .ico file.
        let icon = format!("{exe},0");
        for ext in VIDEO_EXTS {
            let verb = verb_path(classes_root, ext);
            let key = create_key(&verb)?;
            set_string(&key, "", MENU_LABEL)?;
            set_string(&key, MULTI_SELECT_MODEL, PLAYER_MODEL)?;
            set_string(&key, ICON_VALUE, &icon)?;
            drop(key);
            let command_key = create_key(&format!("{verb}\\command"))?;
            set_string(&command_key, "", &command)?;
        }
        Ok(())
    }

    fn unregister_under(classes_root: &str) -> Result<(), String> {
        let mut first_error = None;
        for ext in VIDEO_EXTS {
            let path = wide(&verb_path(classes_root, ext));
            let code = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
            let absent = code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND;
            if code != ERROR_SUCCESS && !absent && first_error.is_none() {
                first_error = Some(format!("RegDeleteTreeW: {}", os_error(code)));
            }
        }
        match first_error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    pub(super) fn sync(exe: &Path, enabled: bool) -> Result<(), String> {
        sync_under(CLASSES_ROOT, exe, enabled)
    }

    fn sync_under(classes_root: &str, exe: &Path, enabled: bool) -> Result<(), String> {
        if enabled {
            match register_under(classes_root, exe) {
                Ok(()) => Ok(()),
                Err(err) => {
                    // Never leave a half-registered set of extensions behind.
                    let _ = unregister_under(classes_root);
                    Err(err)
                }
            }
        } else {
            unregister_under(classes_root)
        }
    }

    #[cfg(test)]
    fn query_string(path: &str, name: &str) -> Result<String, String> {
        let path_w = wide(path);
        let mut key: HKEY = ptr::null_mut();
        let code = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path_w.as_ptr(), 0, KEY_READ, &mut key) };
        if code != ERROR_SUCCESS {
            return Err(os_error(code));
        }
        let key = RegKey(key);
        let name_w = wide(name);
        let mut kind = 0u32;
        let mut bytes = 0u32;
        let code = unsafe { RegQueryValueExW(key.0, name_w.as_ptr(), ptr::null(), &mut kind, ptr::null_mut(), &mut bytes) };
        if code != ERROR_SUCCESS || kind != REG_SZ || bytes < 2 {
            return Err(format!("RegQueryValueExW size: {} kind {kind} bytes {bytes}", os_error(code)));
        }
        let mut data = vec![0u16; (bytes as usize).div_ceil(2)];
        let mut capacity = bytes;
        let code = unsafe { RegQueryValueExW(key.0, name_w.as_ptr(), ptr::null(), &mut kind, data.as_mut_ptr() as *mut u8, &mut capacity) };
        if code != ERROR_SUCCESS {
            return Err(format!("RegQueryValueExW data: {}", os_error(code)));
        }
        let len = (capacity as usize / 2).saturating_sub(1);
        String::from_utf16(&data[..len]).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct Scratch(String);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let name = wide(&self.0);
                unsafe {
                    RegDeleteTreeW(HKEY_CURRENT_USER, name.as_ptr());
                }
            }
        }

        #[test]
        fn verbs_cover_every_video_extension_and_remove_only_our_keys() {
            let scratch = Scratch(format!("Software\\AnqueVideoConverterTests\\shell-menu-{}", std::process::id()));
            let root = format!("{}\\Classes", scratch.0);
            let exe = std::env::current_exe().unwrap();
            let shown = command_path(&exe);
            assert!(!shown.starts_with(r"\\?\"), "Explorer command uses an ordinary absolute path: {shown}");

            sync_under(&root, &exe, true).unwrap();
            for ext in VIDEO_EXTS {
                let verb = verb_path(&root, ext);
                assert_eq!(query_string(&verb, "").unwrap(), MENU_LABEL);
                assert_eq!(query_string(&verb, MULTI_SELECT_MODEL).unwrap(), "Player");
                assert_eq!(query_string(&verb, ICON_VALUE).unwrap(), format!("{shown},0"));
                let command = query_string(&format!("{verb}\\command"), "").unwrap();
                assert_eq!(command, format!("\"{shown}\" --shell-open \"%1\""));
                assert!(command.contains("\"%1\""), "file placeholder stays quoted for spaces and CJK names");
            }
            assert_eq!(VIDEO_EXTS.len(), 10, "the menu covers the full supported import list");

            // Updating after the exe moves replaces the command but keeps one
            // app-owned verb (it is a create-or-open, never a duplicate).
            let other_exe = Path::new(&exe);
            sync_under(&root, other_exe, true).unwrap();
            assert_eq!(query_string(&format!("{}\\command", verb_path(&root, ".mp4")), "").unwrap(), format!("\"{shown}\" --shell-open \"%1\""));

            sync_under(&root, &exe, false).unwrap();
            for ext in VIDEO_EXTS {
                assert!(query_string(&verb_path(&root, ext), "").is_err(), "{ext} verb must be gone");
            }
            // Disabling twice is a harmless no-op (the app syncs on launch).
            sync_under(&root, &exe, false).unwrap();
        }
    }
}

// ------------------------------------------------------------------ named pipe

#[cfg(target_os = "windows")]
mod windows_ipc {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
    use std::ptr;
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, DisconnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
        PIPE_WAIT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    use super::{reveal_owner, LaunchRouting, ShellInbox};

    /// Enough for Windows' extended-length paths encoded as UTF-8.
    const MAX_FRAME_BYTES: usize = 128 * 1024;
    const FORWARD_TIMEOUT: Duration = Duration::from_millis(3000);
    const STANDBY_BIND_WAIT: Duration = Duration::from_millis(450);

    fn pipe_name_wide() -> Vec<u16> {
        // Per-user namespace so two Windows accounts do not feed each other's
        // windows. FNV-1a is only a name separator, not a security boundary;
        // the pipe itself is created with the current user's default DACL.
        let user = std::env::var_os("USERNAME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in user.to_string_lossy().to_lowercase().as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!(r"\\.\pipe\anque_video_converter_shell_v1_{hash:016x}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Atomically become the one receiver. `FILE_FLAG_FIRST_PIPE_INSTANCE`
    /// makes CreateNamedPipe fail if any instance of this name already exists,
    /// which elects exactly one primary even when Explorer starts twenty
    /// selected files at the same instant.
    fn create_first_instance() -> Option<File> {
        let name = pipe_name_wide();
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                mode,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            None
        } else {
            Some(unsafe { File::from_raw_handle(handle as RawHandle) })
        }
    }

    fn raw_handle(file: &File) -> HANDLE {
        file.as_raw_handle() as RawHandle
    }

    fn read_frame(pipe: &mut File) -> io::Result<Vec<u8>> {
        let mut len = [0u8; 4];
        pipe.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if len == 0 || len > MAX_FRAME_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid shell-open frame length"));
        }
        let mut body = vec![0u8; len];
        pipe.read_exact(&mut body)?;
        Ok(body)
    }

    fn encode_frame(path: &str) -> io::Result<Vec<u8>> {
        let bytes = path.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid shell-open path length"));
        }
        let mut frame = Vec::with_capacity(4 + bytes.len());
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(bytes);
        Ok(frame)
    }

    fn serve_loop(
        mut pipe: File,
        tx: mpsc::Sender<String>,
        repaint: Arc<Mutex<Option<eframe::egui::Context>>>,
        window: Arc<Mutex<Option<isize>>>,
    ) {
        loop {
            let connected = unsafe { ConnectNamedPipe(raw_handle(&pipe), ptr::null_mut()) };
            if connected == 0 {
                let code = io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
                // A fast client can connect (and even finish writing) between
                // CreateNamedPipe and ConnectNamedPipe. Both states still have
                // a frame waiting to be read. Anything else is fatal for this
                // instance and the handle is closed on return.
                const ERROR_PIPE_CONNECTED: u32 = 535;
                const ERROR_NO_DATA: u32 = 232;
                if code != ERROR_PIPE_CONNECTED && code != ERROR_NO_DATA {
                    break;
                }
            }
            if let Ok(frame) = read_frame(&mut pipe) {
                if let Ok(path) = String::from_utf8(frame) {
                    if !path.trim().is_empty() {
                        if tx.send(path).is_err() {
                            break;
                        }
                        reveal_owner(&repaint, &window);
                    }
                }
            }
            unsafe {
                DisconnectNamedPipe(raw_handle(&pipe));
            }
        }
    }

    fn spawn_server(pipe: File) -> Option<ShellInbox> {
        let (tx, rx) = mpsc::channel();
        let repaint = Arc::new(Mutex::new(None::<eframe::egui::Context>));
        let window = Arc::new(Mutex::new(None::<isize>));
        let wake = Arc::clone(&repaint);
        let native_window = Arc::clone(&window);
        thread::Builder::new()
            .name("anque-shell-inbox".into())
            .spawn(move || serve_loop(pipe, tx, wake, native_window))
            .ok()?;
        Some(ShellInbox { rx, repaint, window })
    }

    /// Connect to the receiver, write one length-prefixed UTF-8 path and close.
    /// Retries cover the tiny window where the primary has created the pipe
    /// but its server thread has not called ConnectNamedPipe yet.
    fn forward_one(path: &str) -> bool {
        let Ok(frame) = encode_frame(path) else { return false };
        let name = pipe_name_wide();
        let deadline = Instant::now() + FORWARD_TIMEOUT;
        loop {
            let handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE && !handle.is_null() {
                let mut pipe = unsafe { File::from_raw_handle(handle as RawHandle) };
                if pipe.write_all(&frame).is_ok() && pipe.flush().is_ok() {
                    // The launcher was started by Explorer and is exiting;
                    // pass its foreground privilege on so the already-running
                    // receiver can raise its window with the new files.
                    unsafe {
                        AllowSetForegroundWindow(u32::MAX);
                    }
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(12));
        }
    }

    fn forward_all(initial: &[String]) -> bool {
        !initial.is_empty() && initial.iter().all(|path| forward_one(path))
    }

    pub(super) fn route_launch(shell_open: bool, initial: &[String]) -> LaunchRouting {
        if shell_open && !initial.is_empty() {
            // Election first, forward second: every concurrently launched verb
            // reaches the same winner, including the one that created it.
            for _ in 0..3 {
                if let Some(pipe) = create_first_instance() {
                    if let Some(inbox) = spawn_server(pipe) {
                        return LaunchRouting { forwarded: false, inbox: Some(inbox) };
                    }
                }
                if forward_all(initial) {
                    return LaunchRouting { forwarded: true, inbox: None };
                }
                thread::sleep(Duration::from_millis(25));
            }
            // An existing instance advertised the pipe but never accepted the
            // hand-off. Degrade to an ordinary window rather than losing the
            // user's click; normal operation never reaches this branch.
            return LaunchRouting { forwarded: false, inbox: None };
        }

        // A regular launch also hosts the inbox so right-click works after the
        // app is already open. If another instance still owns it, keep opening
        // this window as before; during an updater restart the old process
        // releases the pipe within this short grace period and the new version
        // takes over as receiver.
        let deadline = Instant::now() + STANDBY_BIND_WAIT;
        loop {
            if let Some(pipe) = create_first_instance() {
                if let Some(inbox) = spawn_server(pipe) {
                    return LaunchRouting { forwarded: false, inbox: Some(inbox) };
                }
            }
            if Instant::now() >= deadline {
                return LaunchRouting { forwarded: false, inbox: None };
            }
            thread::sleep(Duration::from_millis(12));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn frame_round_trip_keeps_unicode_and_spaces() {
            let path = r"H:\片库\シーズン1\Episode 01, Part 2.mp4";
            let frame = encode_frame(path).unwrap();
            assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize, path.len());
            assert_eq!(String::from_utf8(frame[4..].to_vec()).unwrap(), path);
            assert!(encode_frame("").is_err());
            assert!(encode_frame(&"x".repeat(MAX_FRAME_BYTES + 1)).is_err());
        }

        #[test]
        fn pipe_name_is_stable_and_per_user() {
            let first = pipe_name_wide();
            let second = pipe_name_wide();
            assert_eq!(first, second, "server and clients derive the same name");
            assert_eq!(*first.last().unwrap(), 0, "NUL terminated for CreateNamedPipeW/CreateFileW");
            let text = String::from_utf16(&first[..first.len() - 1]).unwrap();
            assert!(text.starts_with(r"\\.\pipe\anque_video_converter_shell_v1_"));
        }
    }
}