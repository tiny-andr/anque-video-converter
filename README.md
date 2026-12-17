# AV1 Batch Converter

**English** | [简体中文](README.zh-CN.md) | [日本語](README.ja.md)

A small Windows tool for batch-converting videos to AV1.

![AV1 Batch Converter, dark theme](docs/screenshot-dark-en.png)

## Features

- **Batch queue** — add a folder, add files, drag and drop, or load a `list.txt`
- **Automatic accelerator detection** — NVIDIA / AMD / Intel / CPU, probed at startup
- **Parallel conversion** — 1 to 16 files at a time
- **Quality tiers and output resolution** — quality High / Medium / Low; output Source / 4K / 1080P / 720P (scales down only, never up)

## Requirements

- Windows 10 or 11
- ffmpeg is bundled in the exe, so there is nothing to install
  (a `ffmpeg\` folder beside the exe, or a copy on `PATH`, takes priority)
- A GPU whose encoder ffmpeg can drive, if you want hardware acceleration
  (AV1 encoding needs a recent card: RTX 40 series, RX 7000 series, Arc, or newer)

### Output

The default output folder is `%USERPROFILE%\Videos` (shown as a full path in the UI);
change it there and the choice is remembered. Converted files go to that folder;
the original file is never deleted or changed. Naming:

- source other than `.mp4` → `<name>.mp4`
- a `.mp4` source → `<name>.av1.mp4`
- name already taken → `<name> (2).mp4`, never overwritten

Encoding goes through an `.av1part` temp file and is renamed on completion, so a
failure never leaves a half-written video.

## Build from source

`av1_batch_converter.pyw` is the whole program — Python and tkinter, no other runtime
dependency beyond `pywinstyles` (optional, for the themed title bar) and
`tkinterdnd2` (for drag and drop).

```bat
python -m pip install pyinstaller tkinterdnd2 pywinstyles
python vendor\fetch_ffmpeg.py
pyinstaller av1_batch_converter.spec --noconfirm --distpath dist --workpath build
```

`build.bat` does the same thing (fetching and verifying ffmpeg first) and leaves
`dist\av1_batch_converter.exe`.

## License

[MIT](LICENSE). The bundled ffmpeg is **GPLv3** (© the FFmpeg developers),
distributed together with the exe.
