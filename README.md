# AV1 Batch Converter

**English** | [简体中文](README.zh-CN.md) | [日本語](README.ja.md)

A focused Windows desktop app that batch-converts videos to AV1. Version 1.0.4 is a native **Rust + egui** app with immediate in-memory pause and resume, video-only input support, a separate selectable log window and configurable output naming.

![AV1 Batch Converter, dark theme](docs/screenshot-dark-en.png)

## What it does

- **Two clear lists: Pending queue and Completed.** Add files, add a folder, drag files/folders/`list.txt` onto the window, or pass paths on the command line. New tasks wait in **Pending queue** with a neutral ring and the word **Pending** — nothing is called done before it has run. **Start Conversion** submits only that pending queue: finished files move to **Completed** with a green check and stay there as history, so pressing Start again never re-encodes them and you can add the next batch without clearing anything. Rows are compact (46 px pitch) so a dozen tasks fit in the default window, and an empty list yields its space to the full one.
- **Honest states, separate jobs.** Waiting = Pending (待转换), running = amber percentage, ETA and progress bar, success = green ✓ Completed (已完成) in the Completed list. A failure leaves the pending queue too and lands in Completed as a red ⚠ Failed row; right-click → **Retry conversion** moves only that failed task back to Pending. Clear Queue clears only pending tasks; Clear completed forgets only history. Neither touches files on disk.
- **Output settings in one place.** Target format, acceleration device, quality tier, output resolution, parallel files, and destination sit together in the right-hand panel.
- **Honest encoder detection.** NVIDIA NVENC, AMD AMF, Intel QSV, CPU SVT-AV1, and CPU libaom AV1 are each test-run with the bundled ffmpeg at startup. Unsupported encoders are visibly unavailable; the first working one is selected automatically.
- **Three quality tiers.** High / Medium / Low change only the encoder's quality control. Medium is the original default. The active encoder arguments are always readable in the settings panel and log.
- **Output resolution presets.** Source keeps the frame untouched. 4K, 1080P, and 720P only scale down, preserve the aspect ratio, and keep dimensions even; they never upscale a smaller source.
- **Parallel conversion.** One to sixteen files at a time. Each running file gets its own percentage, smooth time estimate, and progress bar.
- **Immediate pause, same-process resume.** Pause freezes the live FFmpeg encoder processes for the whole batch in place and shows **Paused** at once. Resume unfreezes those same processes from the progress shown, with no rollback or re-encoding — including clips only a few seconds long. Frozen encoders still occupy memory and file handles. Unfinished progress lives only while the app stays open: Stop, closing the app, a crash or power loss discards it, while published files stay. Stop takes effect immediately without a confirmation dialog, including while paused; closing the window still asks first.
- **A batch ruler.** The footer shows overall progress, the parameters latched at Start, the elapsed time, and a large time-left readout. Press **Stop** to end the batch immediately.
- **Inline diagnosis and a separate log window.** A failed file becomes a red row in the Completed list; click **Failed** to expand its ffmpeg error in place, and the header's log button shows an error dot. **Show log** opens a separate native window with timestamped entries. Drag to select any text and press Ctrl+C to copy just that selection, or use **Copy all logs** for the whole log. Closing the window never stops the batch or discards history.
- **Workspace conveniences.** In the pending queue: Ctrl/Shift multi-select, Ctrl+A, Delete, arrow/Home/End navigation, right-click actions and double-click to reveal a source. In Completed: click **Completed** on a successful row (or right-click → **Show output file**) to reveal the output in Explorer, expand a failure to read its error, or retry a failed row from its context menu.
- **Three languages, two themes.** 简体中文 / 日本語 / English and a warm dark theme with a light alternative. Both follow the saved choice; language follows Windows on first launch.
- **Visible version, one-click upgrade.** The title bar always shows the current version. A static version manifest is read in the background at launch; when a newer release exists, an amber “Update v… available” pill appears. Click it to download, verify and install; the app restarts and shows the upgrade result with release notes in the active language. If anything fails, the current version stays in place and you can retry.

## Requirements

- Windows 10 or 11 (x86_64).
- No separate ffmpeg install is needed with the packaged release: ffmpeg is embedded inside `av1_batch_converter.exe`.
- Hardware acceleration needs a GPU and driver that ffmpeg can drive. AV1 encoding is available on recent cards (for example RTX 40 series, RX 7000 series, or Intel Arc). If no hardware encoder works, a CPU AV1 encoder in ffmpeg is used when present.

ffmpeg is resolved in this order: `ffmpeg\ffmpeg.exe` beside the app → the embedded copy → the development vendor folder → `ffmpeg.exe` on `PATH`. The embedded copy is unpacked once under `%LOCALAPPDATA%\av1-batch-converter\runtime\`.

## Output and safety

The destination defaults to `%USERPROFILE%\Videos`; type or choose another folder in **Save to**, and the choice is remembered. Originals are never renamed, changed, or deleted.

**File name** in Output settings offers two modes. Original name is the default and no longer inserts `.av1`: the source's main name is kept and the extension becomes `.mp4` (`ep.mp4` → `ep.mp4`, `ep.mkv` → `ep.mp4`). The other mode adds a hyphen and four random lowercase English letters from `a`–`z` only.

| Mode | Output name |
| --- | --- |
| Original name | `<name>.mp4` |
| 4-letter random suffix | `<name>-abcd.mp4` (each letter independently random, never digits or symbols) |
| Original name already taken | `<name> (2).mp4`, then `(3)`, … |
| Random suffix already taken | Draw four fresh letters again; never overwrite and never turn it into `(2)` |

- **Same-folder protection.** If the output folder is the same folder as the source of any unfinished task in the queue (pending, running or paused — completed history does not count), the whole batch is forced to the 4-letter random suffix mode. Original name is greyed out and cannot be clicked; hover it to see why. Moving the output folder elsewhere, or finishing/removing those queued tasks, makes Original name selectable again, but the selection does **not** switch back by itself — click Original name if you want it. Folder comparison on Windows ignores letter case, slash direction and a trailing separator.
- Every encode is written to a nearby `<final>.av1part` file first. Only a complete encode is published to its final name, and publishing never replaces an existing file.
- A failure or **Stop** removes the partial file. Canceled and not-yet-started items stay in the pending queue with the neutral **Pending** mark; failed attempts move to Completed as **Failed** (the error is kept there for inspection and retry). Successful rows in Completed are never submitted again by Start.
- Settings are applied as a snapshot when **Start** is pressed. Changing encoder, quality, or resolution during a batch is allowed and is labelled **Next batch**; the running batch keeps its original parameters. The output folder planned for a new batch is latched when it starts; editing the destination mid-run applies to files added afterwards.
- Media settings: AV1 video, AAC audio whose bitrate follows the quality tier (High 192 kbps, Medium 128 kbps, Low 96 kbps), MP4 container with fast start. Existing settings from older versions are read from `%APPDATA%\av1_batch_converter.json`.

## Version and updates

The current release is shown beside the wordmark in the title bar (for example `v1.0.4`) and again beside **Output settings**. At launch the app reads a static version manifest in the background. When it offers a higher semantic version, an amber **Update v1.0.5 available** pill appears next to the version. Clicking it shows download percentage, installing and restarting states; the relaunched version then presents **Update installed**, the version transition, and the release notes for your language. A failure opens a result dialog with the technical detail and a retry action.

- **A static JSON file, not the GitHub API.** The default feed is `https://raw.githubusercontent.com/tiny-andr/av1-batch-converter/main/update.json`, a plain file in this repository served by a static CDN — no REST/GraphQL API calls, API rate limits, tokens or account. See [DEVELOPMENT.md](DEVELOPMENT.md) for the schema, publishing checklist and self-hosted mirrors. Set `AV1BC_UPDATE_URL` at runtime to point at another feed, or `AV1BC_UPDATE_MANIFEST_URL` when compiling a custom default.
- **Verified before it is installed.** The download streams into `%LOCALAPPDATA%\av1-batch-converter\updates\`; byte count, SHA-256 and the `MZ` header must match the manifest. The copy placed beside the app is hashed again, then the running exe is renamed aside and the new one takes its path. A launch failure restores the previous binary and deletes the report. On success the new process starts with a one-time hand-off report; the old process exits and backup/staging files are removed. A normal relaunch does not replay the dialog.
- **Never interrupts an encode.** Clicking upgrade during a batch asks you to finish or stop it first; a new conversion cannot start while an update is being installed. Transport must be HTTPS (plain HTTP loopback is allowed only for local tests); every redirect is re-checked and cannot downgrade to insecure HTTP.
- **Folder permission and privacy.** The app's own folder must be writable by the current user. In a protected location such as `Program Files` installation fails cleanly and the current build is untouched. Update requests carry only a generic `User-Agent`; no settings, filenames, device identifiers, uploads, telemetry, accounts or paid features are involved.

## Keyboard and mouse

| Action | How |
| --- | --- |
| Add videos | **Add Files**, drag and drop, or pass files/folders on the command line |
| Add a folder tree | **Add Folder**, or drop a folder |
| Load a list | **Load list.txt** or drop a `.txt` (one path per line, relative paths and `#` comments supported) |
| Select pending rows | Click a row in Pending queue; Ctrl+click to toggle; Shift+click for a range; Ctrl+A selects all pending rows |
| Move / remove pending | Arrow keys, Home/End; Delete removes selected pending rows when idle; Space toggles the focused row. Completed rows are history and are not multi-selected |
| Pending row actions | Right-click for Remove from queue / Show in folder / Copy path / Clear Queue / Open output folder |
| Completed row actions | Right-click a finished row for Show output file (success) or Retry conversion (failure), Show in folder, Copy path, Remove from completed, Clear completed, Open output folder |
| Reveal output | Click green **Completed** on a row in the Completed list, double-click it, or right-click → **Show output file** |
| Read an error | Click red **Failed** on a Completed row to expand or collapse its ffmpeg error in place |
| Retry a failure | Right-click the red **Failed** row → **Retry conversion**; it returns to Pending queue as Pending |

## Build from source

Prerequisites: a recent Rust toolchain (stable, 1.85+; developed with 1.100), the MSVC C++ build tools, and Python 3 only for the ffmpeg fetch helper.

```bat
python vendor\fetch_ffmpeg.py
cargo run --release --features bundled
```

- `--features bundled` embeds `vendor\ffmpeg\ffmpeg.exe` into the executable. The fetch script downloads a pinned release and verifies its SHA-256.
- `cargo run` (debug) or `cargo build --release` without the feature builds a smaller app that uses the verified vendor binary during development, or an ffmpeg beside the exe / on `PATH`.
- `build.bat` fetches ffmpeg, builds with `bundled`, and stages `dist\av1_batch_converter.exe` with the license notices.
- `cargo test --offline` runs the unit and integration tests (core parameters, naming, progress parsing, settings, i18n, the no-overwrite publish path, and the updater's static manifest, streaming download, verification, atomic swap, rollback and result report).

See [DEVELOPMENT.md](DEVELOPMENT.md) for the Rust module map, design notes, and verification details.

## More screenshots

All captures show three real videos converted by the packaged release build.

| Dark | Light |
| --- | --- |
| ![Dark, Chinese](docs/screenshot-dark-zh.png) | ![Light, Chinese](docs/screenshot-light-zh.png) |
| ![Dark, Japanese](docs/screenshot-dark-ja.png) | ![Light, Japanese](docs/screenshot-light-ja.png) |
| ![Dark, English](docs/screenshot-dark-en.png) | ![Light, English](docs/screenshot-light-en.png) |

## License

[MIT](LICENSE). The bundled ffmpeg is **GPLv3** (© the FFmpeg developers) and is embedded in packaged builds; its license and build information are staged beside the executable by `build.bat`.