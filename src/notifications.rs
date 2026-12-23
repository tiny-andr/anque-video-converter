//! Desktop notification for a task that finished successfully.
//!
//! The short completion chime is embedded in the executable (see
//! `assets/sounds/README.md` for provenance and its MIT license). On Windows
//! it is played asynchronously with winmm, while a native shell notification
//! is shown by a private hidden window with the stock notification sound
//! suppressed, so the user hears exactly one gentle chime rather than two.
//!
//! This module is deliberately independent of egui: the app decides *when* a
//! task succeeded and whether the preference is enabled, then calls
//! [`notify_task_success`]. Other platforms keep the same API as a no-op.

/// The bundled task-completion chime, compiled into the binary. Its buffer is
/// static and stays valid for the whole asynchronous playback.
pub const COMPLETION_SOUND_WAV: &[u8] = include_bytes!("../assets/sounds/task-complete.wav");

/// User-selectable chime levels, quietest to loudest. Stored as whole percent
/// so settings stay readable and a saved value can be validated exactly.
pub const VOLUME_STEPS: [u8; 4] = [35, 50, 75, 100];
/// Product default requested by the user: play the gentle bundled chime at
/// 75%. 35%, 50% and 100% remain explicit user choices.
pub const DEFAULT_VOLUME: u8 = 75;

/// Only the four offered levels are valid. Anything else (corrupt settings or
/// an out-of-range API value) falls back to the default, never to a loud or
/// silent surprise.
pub fn normalize_volume(percent: u8) -> u8 {
    if VOLUME_STEPS.contains(&percent) { percent } else { DEFAULT_VOLUME }
}

/// Return a PCM copy of the bundled WAV attenuated by `percent`. The file is
/// mono 16-bit PCM; its RIFF/fmt/data header (44 bytes) is left untouched and
/// only the sample amplitudes are scaled, rounded to the nearest step.
pub fn wav_at_volume(percent: u8) -> std::borrow::Cow<'static, [u8]> {
    let percent = normalize_volume(percent);
    if percent == 100 {
        return std::borrow::Cow::Borrowed(COMPLETION_SOUND_WAV);
    }
    let mut wav = COMPLETION_SOUND_WAV.to_vec();
    for sample in wav[44..].chunks_exact_mut(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]) as f32;
        let scaled = (value * (f32::from(percent) / 100.0)).round().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        sample.copy_from_slice(&scaled.to_le_bytes());
    }
    std::borrow::Cow::Owned(wav)
}

/// Show the system notification and play the completion chime at one of the
/// four allowed volume levels. Returns true when at least one of the two was
/// accepted by the OS. Neither failure is allowed to disturb encoding or the
/// UI; notification delivery is best-effort.
pub fn notify_task_success(title: &str, body: &str, volume_percent: u8) -> bool {
    #[cfg(target_os = "windows")]
    {
        let sound = windows::play_completion_sound(volume_percent);
        let shown = windows::show_balloon(title, body);
        shown || sound
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (title, body, volume_percent);
        false
    }
}

/// Play only the embedded chime at the chosen volume (also useful for
/// diagnostics and previews).
pub fn play_completion_sound(volume_percent: u8) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::play_completion_sound(volume_percent)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = volume_percent;
        false
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use super::wav_at_volume;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::sync::{mpsc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows_sys::core::PCWSTR;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_LARGE_ICON, NIIF_NOSOUND, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, CreateWindowExW, DestroyIcon, DestroyWindow, DispatchMessageW, PeekMessageW, TranslateMessage, HICON, ICONINFO, MSG,
        PM_REMOVE, WM_APP,
    };

    /// How long the hidden icon must stay alive for the shell to deliver and
    /// then retire the balloon. Windows may ignore the legacy timeout on newer
    /// releases; the explicit delete below still removes the temporary icon.
    const NOTICE_LIFETIME: Duration = Duration::from_millis(9_500);
    const ICON_ID: u32 = 0x414E ^ 0x51; // private to this hidden window

    /// Backing store for an attenuated PCM copy while winmm plays it
    /// asynchronously. It is replaced only after the next PlaySoundW call
    /// (which stops the previous sound) has accepted the new buffer, so the
    /// pointer handed to the OS always stays valid until playback ends or is
    /// superseded. At most one ~97 KB buffer is retained; 100% uses the
    /// original static image directly and keeps this slot empty.
    static PLAYING_WAV: Mutex<Option<Vec<u8>>> = Mutex::new(None);

    pub fn play_completion_sound(volume_percent: u8) -> bool {
        // SND_MEMORY reads the RIFF image directly; the bundled WAV is mono
        // 16-bit PCM at 44.1 kHz. SND_ASYNC returns immediately to the UI.
        // For 35/50/75% the samples are attenuated in a private buffer; for
        // 100% the original 'static bytes are passed straight through.
        let scaled = wav_at_volume(volume_percent);
        let mut slot = PLAYING_WAV.lock().unwrap_or_else(|e| e.into_inner());
        let ptr = match &scaled {
            std::borrow::Cow::Borrowed(bytes) => bytes.as_ptr().cast::<u16>(),
            std::borrow::Cow::Owned(bytes) => bytes.as_ptr().cast::<u16>(),
        };
        let ok = unsafe {
            PlaySoundW(ptr, null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) != 0
        };
        if ok {
            // Keep the new buffer alive after the call; dropping the previous
            // owned buffer here is safe because PlaySoundW already stopped it.
            *slot = match scaled {
                std::borrow::Cow::Owned(bytes) => Some(bytes),
                std::borrow::Cow::Borrowed(_) => None,
            };
        }
        ok
    }

    /// Paint the completion badge ourselves instead of asking the shell for a
    /// stock information/warning glyph. The renderer is deterministic and
    /// resolution-independent: an emerald disc with a white rounded tick,
    /// supersampled 8×8 per pixel into straight-alpha BGRA for a 32-bit DIB.
    /// `size` is the icon's pixel width and height.
    fn success_icon_bgra(size: u32) -> Vec<u8> {
        const SAMPLES: u32 = 8;
        let size = size.max(1);
        let mut pixels = vec![0u8; (size as usize) * (size as usize) * 4];
        let radius = 0.47f32;
        let half_stroke = 0.055f32;
        let tick = [(0.29f32, 0.52f32), (0.435, 0.665), (0.715, 0.365)];
        let inv = 1.0 / size as f32;
        let samples = (SAMPLES * SAMPLES) as f32;
        for py in 0..size {
            for px in 0..size {
                let mut r = 0.0f32;
                let mut g = 0.0f32;
                let mut b = 0.0f32;
                let mut covered = 0u32;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * inv;
                        let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * inv;
                        if (x - 0.5).powi(2) + (y - 0.5).powi(2) > radius * radius {
                            continue;
                        }
                        covered += 1;
                        // Distance from the tick's centre line: two thick
                        // segments with round caps and a round join.
                        let mut distance = f32::INFINITY;
                        for pair in tick.windows(2) {
                            let (ax, ay) = pair[0];
                            let (bx, by) = pair[1];
                            let (vx, vy) = (bx - ax, by - ay);
                            let t = (((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
                            let (dx, dy) = (x - (ax + t * vx), y - (ay + t * vy));
                            distance = distance.min((dx * dx + dy * dy).sqrt());
                        }
                        if distance <= half_stroke {
                            r += 255.0;
                            g += 255.0;
                            b += 255.0;
                        } else {
                            // Bright emerald at the crown shading to a deeper
                            // green at the foot, so it still reads as a green
                            // tick at the 16 px tray size.
                            let t = ((y - (0.5 - radius)) / (2.0 * radius)).clamp(0.0, 1.0);
                            r += 43.0 + (22.0 - 43.0) * t;
                            g += 212.0 + (163.0 - 212.0) * t;
                            b += 107.0 + (74.0 - 107.0) * t;
                        }
                    }
                }
                if covered > 0 {
                    // Straight colour averaged over covered subsamples; alpha
                    // carries the antialiased circle boundary.
                    r /= covered as f32;
                    g /= covered as f32;
                    b /= covered as f32;
                    let idx = ((py * size + px) * 4) as usize;
                    pixels[idx] = b.round().clamp(0.0, 255.0) as u8;
                    pixels[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
                    pixels[idx + 2] = r.round().clamp(0.0, 255.0) as u8;
                    pixels[idx + 3] = ((covered as f32 / samples) * 255.0).round() as u8;
                }
            }
        }
        pixels
    }

    /// Turn the rendered RGBA badge into an owner-drawn HICON. The colour
    /// bitmap is a top-down 32-bit DIB with an alpha channel; the monochrome
    /// mask is all zeros because alpha supplies transparency. GDI copies the
    /// bitmaps in CreateIconIndirect, so both temporary handles are released
    /// immediately. Caller owns the returned icon and destroys it with
    /// DestroyIcon.
    unsafe fn create_success_icon(size: u32) -> Option<HICON> {
        let mut pixels = success_icon_bgra(size);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: size * size * 4,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let mut bits: *mut c_void = null_mut();
        let colour = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen);
        if colour.is_null() || bits.is_null() {
            if !colour.is_null() {
                DeleteObject(colour);
            }
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        pixels.fill(0);
        // One bit per pixel, each row padded to a 16-bit WORD boundary.
        let mask_stride = ((size + 15) / 16) * 2;
        let mask_bits = vec![0u8; (mask_stride * size) as usize];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, mask_bits.as_ptr().cast());
        if mask.is_null() {
            DeleteObject(colour);
            return None;
        }
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: colour };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(colour);
        (!icon.is_null()).then_some(icon)
    }

    /// Show a Windows shell notification from a background thread. The thread
    /// owns a hidden top-level window for the notification's lifetime (the
    /// shell requires an HWND owned by the calling thread) and pumps its queue
    /// until the balloon has expired. It does not touch the app's egui window.
    pub fn show_balloon(title: &str, body: &str) -> bool {
        let title = title.to_owned();
        let body = body.to_owned();
        let (ready_tx, ready_rx) = mpsc::channel::<bool>();
        let spawned = thread::Builder::new()
            .name("anque-success-notice".into())
            .spawn(move || unsafe {
                show_balloon_on_this_thread(&title, &body, ready_tx);
            });
        if spawned.is_err() {
            return false;
        }
        // Window creation + NIM_ADD/NIM_MODIFY are quick; the bounded wait
        // keeps a misbehaving shell from ever stalling a worker-event poll.
        ready_rx.recv_timeout(Duration::from_millis(800)).unwrap_or(false)
    }

    unsafe fn show_balloon_on_this_thread(title: &str, body: &str, ready: mpsc::Sender<bool>) {
        let class = wide_z("STATIC");
        let window_name = wide_z("Anque notification host");
        let instance = GetModuleHandleW(null());
        let hwnd: HWND = CreateWindowExW(
            0,
            class.as_ptr(),
            window_name.as_ptr(),
            0, // not visible, not on the taskbar
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            let _ = ready.send(false);
            return;
        }
        // Every notification here is a successful task completion. Draw an
        // explicit emerald disc + white tick rather than reusing a stock
        // information/warning glyph (which the shell surfaced as "!" for busy
        // tasks). The same owner-drawn icon is used for the transient tray
        // icon and as the large balloon icon.
        let Some(icon) = create_success_icon(64) else {
            DestroyWindow(hwnd);
            let _ = ready.send(false);
            return;
        };
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP + 0x51;
        nid.hIcon = icon;
        nid.hBalloonIcon = icon;
        copy_wide(&mut nid.szTip, "Anque Video Converter");
        let added = Shell_NotifyIconW(NIM_ADD, &nid) != 0;
        if !added {
            DestroyIcon(icon);
            DestroyWindow(hwnd);
            let _ = ready.send(false);
            return;
        }

        // Balloon/toast content. The OS stock chime is explicitly disabled:
        // the app plays its own bundled, softer completion sound instead.
        // NIIF_USER asks the shell to render OUR icon for the notification,
        // not the generic blue "i" or amber "!" badge.
        nid.uFlags = NIF_INFO;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, body);
        nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND;
        nid.Anonymous.uTimeout = 8_000;
        let shown = Shell_NotifyIconW(NIM_MODIFY, &nid) != 0;
        let _ = ready.send(shown);

        if shown {
            pump_messages_for(NOTICE_LIFETIME);
        }
        nid.uFlags = 0;
        Shell_NotifyIconW(NIM_DELETE, &nid);
        DestroyIcon(icon);
        DestroyWindow(hwnd);
    }

    unsafe fn pump_messages_for(lifetime: Duration) {
        let deadline = Instant::now() + lifetime;
        loop {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    fn wide_z(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Copy a Rust string into a fixed Win32 wide buffer, always terminating
    /// it and never leaving half of a surrogate pair at the truncation edge.
    fn copy_wide<const N: usize>(dest: &mut [u16; N], text: &str) {
        dest.fill(0);
        let mut count = 0usize;
        for unit in text.encode_utf16() {
            if count + 1 >= N {
                break;
            }
            dest[count] = unit;
            count += 1;
        }
        if count > 0 && (0xD800..=0xDBFF).contains(&dest[count - 1]) {
            dest[count - 1] = 0;
        }
    }

    // Keep c_void/PCWSTR imports visible on all windows-sys patch versions
    // where handle aliases may be re-exported through different modules.
    #[allow(dead_code)]
    fn _pointer_types(_: *mut c_void, _: PCWSTR) {}

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn wide_copy_truncates_safely_and_never_splits_surrogates() {
            let mut tip = [7u16; 4];
            copy_wide(&mut tip, "ab\u{1F600}"); // 😀 is two UTF-16 units: a b hi lo
            // N=4 keeps at most 3 units; the high surrogate at the edge is
            // dropped, so no lone surrogate is left and the terminator stays.
            assert_eq!(tip, [b'a' as u16, b'b' as u16, 0, 0]);
            let mut exact = [9u16; 8];
            copy_wide(&mut exact, "abc");
            assert_eq!(&exact[..4], &[97, 98, 99, 0]);
            copy_wide(&mut exact, "");
            assert_eq!(exact[0], 0);
        }

        #[test]
        fn play_sound_accepts_the_static_wav_buffer_pointer() {
            // Compile-time type/layout probe only; tests never play audio.
            let ptr: *const u16 = crate::notifications::COMPLETION_SOUND_WAV.as_ptr().cast::<u16>();
            assert!(!ptr.is_null());
            assert_eq!(ICON_ID, 0x411F);
        }

        #[test]
        fn success_badge_is_a_green_disc_with_a_white_tick_not_a_warning_glyph() {
            let pixels = success_icon_bgra(64);
            assert_eq!(pixels.len(), 64 * 64 * 4);
            let rgba = |p: &[u8], x: usize, y: usize| -> (u8, u8, u8, u8) {
                let i = (y * 64 + x) * 4;
                (p[i + 2], p[i + 1], p[i], p[i + 3])
            };
            // BGRA DIB bytes -> (r,g,b,a). Corners outside the disc are transparent.
            assert_eq!(rgba(&pixels, 0, 0), (0, 0, 0, 0));
            assert_eq!(rgba(&pixels, 63, 63).3, 0);
            // Inside the green crown, away from the tick.
            let (r, g, b, a) = rgba(&pixels, 32, 10);
            assert_eq!(a, 255, "disc interior is opaque");
            assert!(g > 180 && g > r + 120 && g > b + 70, "badge should be clearly green, got ({r},{g},{b})");
            // Pixel under the long arm of the check mark.
            let (r, g, b, a) = rgba(&pixels, 37, 33);
            assert_eq!((a, r >= 240, g >= 240, b >= 240), (255, true, true, true), "tick is white, got ({r},{g},{b})");
            let opaque_fraction = pixels.chunks_exact(4).filter(|p| p[3] > 200).count() as f32 / (64.0 * 64.0);
            assert!((0.60..0.78).contains(&opaque_fraction), "disc should fill most of the square without touching corners: {opaque_fraction}");
            // The same drawing remains legible at the 16 px tray size.
            let small = success_icon_bgra(16);
            assert_eq!(small.len(), 16 * 16 * 4);
            assert!(small.chunks_exact(4).any(|p| p[3] > 240 && p[1] > 170 && p[1] > p[2] + 80), "16 px badge lacks green");
            assert!(small.chunks_exact(4).any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200 && p[3] > 240), "16 px badge lacks the white tick");
            assert_eq!(small[3], 0, "16 px badge still has transparent corners");
        }

        #[test]
        fn success_badge_can_be_turned_into_a_real_hicon() {
            // GDI handle creation only: this never contacts the shell or shows a toast.
            let icon = unsafe { create_success_icon(64) }.expect("GDI accepts the 32-bit alpha icon");
            assert!(!icon.is_null());
            assert_ne!(unsafe { DestroyIcon(icon) }, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_completion_chime_is_a_decodable_short_pcm_wav() {
        let wav = COMPLETION_SOUND_WAV;
        assert!(wav.len() > 44, "not a WAV file");
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        let fmt_size = u32::from_le_bytes(wav[16..20].try_into().unwrap());
        assert_eq!(fmt_size, 16, "PCM fmt chunk");
        let format = u16::from_le_bytes(wav[20..22].try_into().unwrap());
        let channels = u16::from_le_bytes(wav[22..24].try_into().unwrap());
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let bits = u16::from_le_bytes(wav[34..36].try_into().unwrap());
        assert_eq!((format, channels, rate, bits), (1, 1, 44_100, 16));
        assert_eq!(&wav[36..40], b"data");
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_len + 44, wav.len(), "no trailing bytes after the PCM payload");
        let seconds = data_len as f64 / f64::from(rate * 16 / 8 * u32::from(channels));
        assert!((seconds - 1.1).abs() < 0.02, "completion chime is about 1.1 s, got {seconds}");
        // It is a real audible waveform, not silence or a placeholder.
        let peak = wav[44..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 4_000 && peak < 32_767, "sound has a healthy but unclipped peak: {peak}");
    }

    #[test]
    fn offered_volume_steps_are_exact_and_the_default_is_75_percent() {
        assert_eq!(VOLUME_STEPS, [35, 50, 75, 100]);
        assert_eq!(DEFAULT_VOLUME, 75);
        assert_eq!(normalize_volume(75), 75);
        for invalid in [0u8, 1, 34, 36, 51, 74, 76, 99, 101, 150, 255] {
            assert_eq!(normalize_volume(invalid), 75, "unsupported volume {invalid} falls back to default");
        }
    }

    /// Opt-in audible smoke test: plays each offered level on the real Windows
    /// wave output. Ignored during normal test runs so CI / unit testing stays
    /// silent; run explicitly when validating notification audio by ear.
    #[test]
    #[ignore = "plays audible chimes through the default Windows audio device"]
    #[cfg(target_os = "windows")]
    fn audible_preview_accepts_every_offered_volume() {
        for percent in VOLUME_STEPS {
            assert!(play_completion_sound(percent), "winmm accepted {percent}% preview");
            std::thread::sleep(std::time::Duration::from_millis(1_250));
        }
    }

    #[test]
    fn wav_attenuation_scales_only_samples_by_the_selected_percent() {
        let original = COMPLETION_SOUND_WAV;
        // 100% is the untouched original, zero copy.
        assert!(matches!(wav_at_volume(100), std::borrow::Cow::Borrowed(_)));
        let source: Vec<i16> = original[44..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        let original_peak = source.iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
        for percent in [35u8, 50, 75] {
            let scaled = wav_at_volume(percent);
            assert!(matches!(scaled, std::borrow::Cow::Owned(_)));
            assert_eq!(&scaled[..44], &original[..44], "RIFF header is untouched at {percent}%");
            assert_eq!(scaled.len(), original.len(), "duration and payload size stay identical");
            let got: Vec<i16> = scaled[44..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
            for (index, (&before, &after)) in source.iter().zip(got.iter()).enumerate() {
                let expected = (f32::from(before) * f32::from(percent) / 100.0).round() as i16;
                assert_eq!(after, expected, "{percent}% sample {index}: {before} -> {after}");
                assert!(i32::from(after).abs() <= i32::from(before).abs(), "attenuation never amplifies");
            }
            let peak = got.iter().map(|s| s.unsigned_abs()).max().unwrap() as f32;
            let expected_peak = (original_peak * f32::from(percent) / 100.0).round();
            assert!((peak - expected_peak).abs() <= 1.0, "{percent}% peak {peak} vs {expected_peak}");
            // Audible at the quietest offered level, never clipped.
            assert!(peak > 3_000.0 && peak < 32_767.0, "{percent}% peak {peak}");
        }
        assert!(matches!(wav_at_volume(60), std::borrow::Cow::Owned(_)));
        assert_eq!(wav_at_volume(60).as_ref(), wav_at_volume(75).as_ref(), "unsupported volume normalizes safely");
    }
}
