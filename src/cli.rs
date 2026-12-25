//! Command-line parsing and dispatch for the single executable.
//!
//! Legacy GUI launches (no arguments, bare file/folder paths, updater and
//! Explorer flags, and the debug-only loopback test server) keep working.
//! Any known CLI subcommand or explicit help/version flag stays completely
//! headless and never enters eframe/winit.

pub mod driver;
pub mod error;
pub mod inspect;
pub mod recipe;
pub mod render;
pub mod run;
pub mod session;

use std::io::Write as _;
use std::path::PathBuf;

use error::CliError as Failure;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedArgs {
    /// Positional file/folder arguments for the GUI, in their original order.
    pub initial: Vec<String>,
    /// Path passed to `--update-result`, if one followed the flag.
    pub update_report: Option<PathBuf>,
    /// True when the exact `--test-mode` argument was present.
    pub test_mode: bool,
    /// True when `--update-result` appeared at all (even without a value).
    pub saw_update_result: bool,
    /// True when Explorer's per-file verb launched us with `--shell-open`.
    pub shell_open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Gui,
    TestServer,
}

/// Legacy parser errors, kept for the GUI/test-mode entry tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliError {
    TestModeWithOtherArgs,
    TestModeNotAvailable,
    TestHooksNotCompiled,
}

impl CliError {
    /// Stable process exit code for invalid command lines.
    pub fn exit_code(self) -> i32 {
        2
    }
    fn message(self) -> &'static str {
        match self {
            CliError::TestModeWithOtherArgs => "--test-mode cannot be combined with other arguments",
            CliError::TestModeNotAvailable => "--test-mode is not available in this build",
            CliError::TestHooksNotCompiled => "--test-mode requires the opt-in test-hooks debug build",
        }
    }
}

/// Linear scan preserving the original argument semantics.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> ParsedArgs {
    let mut parsed = ParsedArgs::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--update-result" {
            parsed.saw_update_result = true;
            parsed.update_report = args.next().map(PathBuf::from);
        } else if arg == "--test-mode" {
            parsed.test_mode = true;
        } else if arg == crate::shell_integration::SHELL_OPEN_FLAG {
            parsed.shell_open = true;
        } else {
            parsed.initial.push(arg);
        }
    }
    parsed
}

/// Decide whether to start the GUI or the opt-in loopback test server.
pub fn resolve_mode(parsed: ParsedArgs, hooks_compiled: bool) -> Result<RunMode, CliError> {
    if !parsed.test_mode {
        return Ok(RunMode::Gui);
    }
    if !parsed.initial.is_empty() || parsed.saw_update_result || parsed.update_report.is_some() || parsed.shell_open {
        return Err(CliError::TestModeWithOtherArgs);
    }
    if !hooks_compiled {
        return Err(CliError::TestHooksNotCompiled);
    }
    Ok(RunMode::TestServer)
}

/// What `main` should do for this argument vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    Gui(ParsedArgs),
    TestServer,
    Help { topic: Option<String>, lang: Option<String> },
    Version,
    Formats { json: bool },
    Encoders { codec: Option<String>, json: bool },
    Probe { paths: Vec<String>, json: bool },
    SubtitlesList { path: String, json: bool },
    SubtitlesExtract { path: String, ordinal: String, out: Option<String>, json: bool },
    Estimate { args: Vec<String> },
    Run { args: Vec<String> },
    Session { args: Vec<String> },
}

fn wants_help(args: &[String]) -> bool {
    args.iter().take_while(|a| a.as_str() != "--").any(|a| a == "-h" || a == "--help")
}

/// Read an optional explicit `--lang VALUE` / `--lang=VALUE` for help output.
/// Only documented CLI spellings are accepted; never guess a locale.
fn help_request_language(args: &[String]) -> Result<Option<String>, Failure> {
    let mut lang = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            break;
        }
        if a == "--lang" {
            i += 1;
            let value = args.get(i).ok_or_else(|| Failure::usage("missing_value", "--lang needs a value"))?;
            lang = Some(value.clone());
        } else if let Some(value) = a.strip_prefix("--lang=") {
            lang = Some(value.to_string());
        }
        i += 1;
    }
    if let Some(value) = &lang {
        if crate::i18n::Lang::from_key(value).is_none() {
            return Err(Failure::usage("unknown_language", format!("unknown language: {value}")).with_suggestion("zh-CN, ja or en"));
        }
    }
    Ok(lang)
}

fn help_invocation(topic: Option<String>, args_for_language: &[String]) -> Result<Invocation, Failure> {
    Ok(Invocation::Help { topic, lang: help_request_language(args_for_language)? })
}

fn info_flags(args: &[String], value_opts: &[&str]) -> Result<(Vec<(String, String)>, Vec<String>, bool), Failure> {
    let mut opts = Vec::new();
    let mut pos = Vec::new();
    let mut json = false;
    let mut i = 0;
    let mut literal = false;
    while i < args.len() {
        let a = &args[i];
        if literal || !a.starts_with('-') || a == "-" {
            pos.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            literal = true;
            i += 1;
            continue;
        }
        if a == "--json" {
            json = true;
            i += 1;
            continue;
        }
        if a == "--lang" {
            i += 2;
            if i > args.len() {
                return Err(Failure::usage("missing_value", "--lang needs a value"));
            }
            continue;
        }
        let (key, inline) = match a.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        if value_opts.contains(&key.as_str()) {
            let value = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    args.get(i).cloned().ok_or_else(|| Failure::usage("missing_value", format!("{key} needs a value")))?
                }
            };
            opts.push((key, value));
            i += 1;
            continue;
        }
        return Err(Failure::usage("unknown_option", format!("unknown option: {a}")).with_suggestion("--help"));
    }
    Ok((opts, pos, json))
}

/// Classify arguments without side effects (no filesystem writes, no window,
/// no FFmpeg). Main dispatches only `Invocation::Gui` to eframe.
pub fn classify(args: Vec<String>, hooks_compiled: bool) -> Result<Invocation, Failure> {
    if args.is_empty() {
        return Ok(Invocation::Gui(parse_args(args)));
    }
    let first = args[0].as_str();
    if first == "-h" || first == "--help" {
        return help_invocation(None, &args[1..]);
    }
    if first == "-V" || first == "--version" {
        return Ok(Invocation::Version);
    }
    if first == "help" {
        let mut topic = None;
        let mut i = 1;
        while i < args.len() {
            let a = &args[i];
            if a == "--lang" {
                i += 1;
                if i >= args.len() {
                    return Err(Failure::usage("missing_value", "--lang needs a value"));
                }
            } else if a.starts_with("--lang=") {
                // Validated together with every other help argument below.
            } else if a.starts_with('-') && a != "-" {
                return Err(Failure::usage("unknown_option", format!("unknown option: {a}")).with_suggestion("--help"));
            } else if topic.is_some() {
                return Err(Failure::usage("unexpected_argument", format!("unexpected extra help topic: {a}")));
            } else {
                topic = Some(a.clone());
            }
            i += 1;
        }
        return help_invocation(topic, &args[1..]);
    }
    let rest = &args[1..];
    match first {
        "gui" => {
            let parsed = parse_args(rest.iter().cloned());
            if parsed.test_mode {
                return Err(Failure::usage("bad_arguments", "--test-mode cannot be combined with gui"));
            }
            Ok(Invocation::Gui(parsed))
        }
        "formats" => {
            if wants_help(rest) {
                return help_invocation(Some("formats".into()), rest);
            }
            let (_, pos, json) = info_flags(rest, &[])?;
            if !pos.is_empty() {
                return Err(Failure::usage("unexpected_argument", format!("formats takes no positional arguments: {}", pos[0])));
            }
            Ok(Invocation::Formats { json })
        }
        "encoders" => {
            if wants_help(rest) {
                return help_invocation(Some("encoders".into()), rest);
            }
            let (opts, pos, json) = info_flags(rest, &["--codec"])?;
            if !pos.is_empty() {
                return Err(Failure::usage("unexpected_argument", format!("encoders takes no positional arguments: {}", pos[0])));
            }
            let mut codec = None;
            for (k, v) in opts {
                if k == "--codec" {
                    codec = Some(v);
                }
            }
            Ok(Invocation::Encoders { codec, json })
        }
        "probe" => {
            if wants_help(rest) {
                return help_invocation(Some("probe".into()), rest);
            }
            let (_, pos, json) = info_flags(rest, &[])?;
            Ok(Invocation::Probe { paths: pos, json })
        }
        "subtitles" | "subs" => {
            if wants_help(rest) || rest.is_empty() {
                return help_invocation(Some("subtitles".into()), rest);
            }
            match rest[0].as_str() {
                "list" => {
                    let sub = &rest[1..];
                    if wants_help(sub) {
                        return help_invocation(Some("subtitles".into()), sub);
                    }
                    let (_, pos, json) = info_flags(sub, &[])?;
                    if pos.len() != 1 {
                        return Err(Failure::usage("bad_arguments", "subtitles list needs exactly one input file"));
                    }
                    Ok(Invocation::SubtitlesList { path: pos[0].clone(), json })
                }
                "extract" => {
                    let sub = &rest[1..];
                    if wants_help(sub) {
                        return help_invocation(Some("subtitles".into()), sub);
                    }
                    let (opts, pos, json) = info_flags(sub, &["--stream", "--out"])?;
                    if pos.len() != 1 {
                        return Err(Failure::usage("bad_arguments", "subtitles extract needs exactly one input file"));
                    }
                    let mut ordinal = None;
                    let mut out = None;
                    for (k, v) in opts {
                        match k.as_str() {
                            "--stream" => ordinal = Some(v),
                            "--out" => out = Some(v),
                            _ => {}
                        }
                    }
                    let ordinal = ordinal.ok_or_else(|| Failure::usage("missing_option", "subtitles extract needs --stream N"))?;
                    Ok(Invocation::SubtitlesExtract { path: pos[0].clone(), ordinal, out, json })
                }
                other => Err(Failure::usage("unknown_subcommand", format!("unknown subtitles subcommand: {other} (list|extract)"))),
            }
        }
        "estimate" => {
            if wants_help(rest) {
                return help_invocation(Some("estimate".into()), rest);
            }
            Ok(Invocation::Estimate { args: rest.to_vec() })
        }
        "run" => {
            if wants_help(rest) {
                return help_invocation(Some("run".into()), rest);
            }
            Ok(Invocation::Run { args: rest.to_vec() })
        }
        "session" => {
            if wants_help(rest) {
                return help_invocation(Some("session".into()), rest);
            }
            Ok(Invocation::Session { args: rest.to_vec() })
        }
        _ => {
            // Reserved legacy flags keep their old GUI/test behavior.
            if first == "--update-result" || first == "--shell-open" || first == "--test-mode" || args.iter().any(|a| a == "--test-mode") {
                let parsed = parse_args(args.clone());
                return match resolve_mode(parsed.clone(), hooks_compiled) {
                    Ok(RunMode::TestServer) => Ok(Invocation::TestServer),
                    Ok(RunMode::Gui) => Ok(Invocation::Gui(parsed)),
                    Err(e) => Err(Failure::usage("bad_arguments", e.message())),
                };
            }
            if first.starts_with('-') && first != "-" {
                return Err(Failure::usage("unknown_option", format!("unknown option: {first}")).with_suggestion("--help"));
            }
            // Bare words remain initial GUI paths for backward compatibility.
            Ok(Invocation::Gui(parse_args(args)))
        }
    }
}

fn help_language(explicit: Option<&str>) -> &'static str {
    if let Some(lang) = explicit.and_then(crate::i18n::Lang::from_key) {
        return lang.key();
    }
    let saved = crate::settings::settings_path().and_then(|p| {
        let map = crate::settings::load_settings(&p);
        map.get("language").and_then(|v| v.as_str()).map(|s| s.to_string())
    });
    match saved.as_deref() {
        Some("zh-CN") | Some("zh") => "zh",
        Some("ja") | Some("ja-JP") => "ja",
        _ => "en",
    }
}

const HELP_EN: &str = "\
Anque Video Converter — headless command line (same exe as the GUI)

USAGE
  anque_video_converter.exe                       Launch the GUI (unchanged)
  anque_video_converter.exe video.mp4             Launch the GUI with a file
  anque_video_converter.exe <command> [options]   Headless CLI (no window)
  anque_video_converter.exe <command> -h          Command help
  anque_video_converter.exe -h | --help | help [command]
  anque_video_converter.exe -V | --version

COMMANDS
  formats [--json]                 Built-in templates and legal option keys
  encoders [--codec C] [--json]    Really probe encoder availability
  probe <file>... [--json]         Read-only media/colour probe
  subtitles list <file>            List embedded subtitle streams
  subtitles extract <file> --stream N [--out DIR] [--json]
  estimate <input> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]
                                   Real short-sample size estimate for ordinary full-video lossy encoding
  run [recipe flags] <input>...    Convert one task in the foreground
  session [--json]                 Stateful headless REPL for full queues

ENCODER CHOICE - normally you do not need to choose
  Omit both flags (auto): the app really trials the encoders and prefers working hardware, then CPU.
  --accelerator auto|nvidia|amd|intel|cpu
      Friendly choice, mapped automatically for the selected --template:
      nvidia = NVENC, amd = AMF, intel = QSV, cpu = software encoder, auto = recommended default.
      Example: `run in.mp4 --out D:\\out --template hevc-mp4 --accelerator nvidia`
      or just `run in.mp4 --out D:\\out` and let the program pick.
  --backend KEY|auto
      Advanced exact key for scripts/agents (inspect `encoders --json`); do not combine with --accelerator.

RUN RECIPE FLAGS
  --kind convert|remux|audio-only|video-only|separate|merge   (default convert)
  --template ID                    (default h264-mp4; see `formats`)
  --quality high|medium|low        --resolution source|2160p|1080p|720p
  --prores-profile proxy|lt|422|422_hq|4444|4444_xq
  --target-size MiB                (lossy full-video, video-only or merge only)
  --audio-format m4a|mp3|flac|wav|opus
  --loudness                       Normalise audio to -14 LUFS (off by default)
  --copy-video-stream | --reencode-video    (separate only; copy is default)
  --out DIR                        --name original|random_suffix|custom
  --custom-name NAME               --concurrency 1..16
  --trim START..END                0-based inclusive frame numbers (0 = first frame); GUI shows 1-based frames; single input only
  --subtitle PATH                  Soft subtitle(s), single input only
  --burn-subtitle PATH [--subtitle-style auto|unified]
  --remove-embedded-subtitle N     (whole-file remux only)
  --json                           NDJSON-only stdout    --quiet  no progress
  --dry-run                        Freeze and print plan, encode nothing
  --lang zh-CN|ja|en               --   everything after is an input path

RUN CONTROLS (type a line on stdin while it runs)
  pause | resume | stop | status   Ctrl+C requests stop. Pause freezes live
  FFmpeg children in this process only; it is not a checkpoint, does not
  reliably release memory and cannot survive exit. Finished outputs are kept.

EXIT CODES  0 success; 1 encode/verify/publish or task preflight failed;
  2 usage/options; 3 environment/preflight (FFmpeg/encoder/output dir);
  4 stopped/interrupted before completion.

Per-file trim/subtitles with multiple inputs: use `anque_video_converter.exe session`.
";

const HELP_ZH: &str = "\
Anque Video Converter — 无界面命令行（与 GUI 同一个 exe）

用法
  anque_video_converter.exe                       启动 GUI（原行为不变）
  anque_video_converter.exe 视频.mp4              带文件启动 GUI
  anque_video_converter.exe <命令> [选项]         完全无界面的 CLI（不建窗口）
  anque_video_converter.exe <命令> -h             查看该命令帮助
  anque_video_converter.exe -h | --help | help [命令]
  anque_video_converter.exe -V | --version

命令
  formats [--json]                 内置模板和所有合法选项键
  encoders [--codec C] [--json]    对编码后端逐个真实试跑
  probe <文件>... [--json]         只读探测时长/帧率/分辨率/色彩
  subtitles list <文件>            列出内嵌字幕流
  subtitles extract <文件> --stream N [--out 目录] [--json]
  estimate <输入> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]
                                   真跑短样片估算大小（仅普通全视频有损重编码）
  run [配方选项] <输入>...         前台完成一个转码任务（可批量文件）
  session [--json]                 可交互/管道的全功能会话（草稿、队列、暂停）

选编码器／加速器：一般不用选
  两个都不写＝自动：真实试跑各编码器，优先可用硬件，没有再回退 CPU。
  --accelerator auto|nvidia|amd|intel|cpu
      人话选项，程序按 --template 自动换成正确编码器：
      nvidia＝NVIDIA NVENC；amd＝AMD AMF；intel＝Intel QSV；
      cpu＝CPU 软件编码；auto＝推荐默认（就是两个都不写时的行为）。
      例：run 输入.mp4 --out D:\\out --template hevc-mp4 --accelerator nvidia
      也可以只写：run 输入.mp4 --out D:\\out，让程序自动挑。
  --backend KEY|auto
      高级／代理接口：给出精确后端键（用 `encoders --json` 查），不要与 --accelerator 同用。

run 配方选项
  --kind convert|remux|audio-only|video-only|separate|merge  默认 convert
  --template ID                    默认 h264-mp4，合法值见 formats
  --quality high|medium|low        --resolution source|2160p|1080p|720p
  --prores-profile proxy|lt|422|422_hq|4444|4444_xq
  --target-size MiB                仅完整视频/仅画面/merge 合并整片的有损重编码
  --audio-format m4a|mp3|flac|wav|opus
  --loudness                       响度标准化到 -14 LUFS（默认关）
  --copy-video-stream | --reencode-video（仅 separate；默认直接复制视频流）
  --out 目录                       --name original|random_suffix|custom
  --custom-name 主名               --concurrency 1..16
  --trim START..END               0 基闭区间帧号（0 是第一帧），末帧包含；界面显示 1 基帧号；run 仅支持单输入
  --subtitle 字幕路径             软封装，可重复；run 仅支持单输入
  --burn-subtitle 字幕路径 [--subtitle-style auto|unified]
  --remove-embedded-subtitle N     仅整文件换封装
  --json                           stdout 只输出 NDJSON；--quiet 安静模式
  --dry-run                        冻结并打印计划，不启动转码
  --lang zh-CN|ja|en               -- 之后全部是输入文件路径

run 运行中可在 stdin 输入控制行
  pause | resume | stop | status   Ctrl+C 请求停止。暂停只是冻结本进程里
  活动的 FFmpeg 子进程：不是断点，不保证释放内存，退出即作废；已发布成片保留。

退出码  0 全部成功；1 有编码/校验/发布或任务预检失败；2 用法或选项不合法；
  3 环境/前置条件不满足（FFmpeg、编码器、输出目录）；4 被停止或未完成。

多个文件各自不同的剪辑/字幕设置，请用 session。
";

const HELP_JA: &str = "\
Anque Video Converter — ヘッドレス CLI（GUI と同じ exe）

使い方
  anque_video_converter.exe                        GUI を起動（従来どおり）
  anque_video_converter.exe 動画.mp4              ファイル付きで GUI を起動
  anque_video_converter.exe <コマンド> [オプション]  完全ヘッドレス（窓は開きません）
  anque_video_converter.exe <コマンド> -h          コマンド別ヘルプ
  anque_video_converter.exe -h | --help | help [コマンド]
  anque_video_converter.exe -V | --version

コマンド
  formats / encoders / probe / subtitles list|extract / estimate / run / session
  formats     組み込みテンプレートと有効なオプション値（--json 対応）
  encoders    エンコーダを実際に試運転して利用可否を表示
  probe       メディア情報と HDR 方針を読み取り専用で調べる
  run         レシピオプションから 1 タスクを固めてフォアグラウンド実行
  session     草稿・キュー・一時停止まで操作できる対話/パイプ用 REPL
  run のオプションは英語版の RUN RECIPE FLAGS と同じです: --kind --template
  --quality --resolution --prores-profile --accelerator --target-size
  --audio-format --loudness --copy-video-stream|--reencode-video --out
  --name --custom-name --concurrency --trim --subtitle --burn-subtitle
  --subtitle-style --remove-embedded-subtitle --json --quiet --dry-run --lang
  エンコーダは通常選ぶ必要はありません。省略または --accelerator auto で、
  実際に試運転して使えるハードウェアを優先し、なければ CPU を使います。
  --accelerator auto|nvidia|amd|intel|cpu はテンプレートに合わせて自動変換:
  nvidia＝NVENC、amd＝AMF、intel＝QSV、cpu＝ソフトウェア、auto＝おすすめ。
  例: run 入力.mp4 --out D:\\out --template hevc-mp4 --accelerator nvidia
  --backend KEY はエージェント/上級者向けの正確な内部キーです（--accelerator と併用不可）。
  estimate も auto|nvidia|amd|intel|cpu を受け付けます。
  複数入力でファイルごとに異なるトリム/字幕を使う場合は session を使います。
  一時停止はこのプロセス内の FFmpeg 子プロセスを凍結するだけで、チェック
  ポイントではありません。終了すると未完了分は破棄され、公開済み成片は残ります。
  終了コード: 0 成功 / 1 実行失敗 / 2 使い方 / 3 環境不足 / 4 中断。
";

fn topic_help_en(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "formats" => "formats [--json]\n  Lists built-in output templates and the legal keys for quality, resolution, ProRes profile, audio format, file name mode and task kind.\n",
        "encoders" => "encoders [--codec h264|hevc|av1|vp9|prores] [--json]\n  Really probes each encoder with FFmpeg. Human output names what this PC should use for each codec and the friendly --accelerator value to request it; --json lists the raw backend keys for scripts/agents.\n",
        "probe" => "probe <file>... [--json]\n  Read-only: duration, fps, dimensions, frame count, audio stream count/codec, colour metadata and automatic HDR policy.\n",
        "subtitles" | "subs" => "subtitles list <file> [--json]\nsubtitles extract <file> --stream N [--out DIR] [--json]\n  Lists/exports embedded text subtitle streams without modifying the source. Existing files are never overwritten.\n",
        "estimate" => "estimate <input> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]\n  Runs a real short sample encode and projects the full output size. It is an estimate, not a guarantee. Normally omit --accelerator: auto prefers an encoder that really works here. Vendor choices are mapped for --template (NVIDIA NVENC, AMD AMF, Intel QSV, CPU software); an unusable explicit encoder is an error, never a silent fallback. --backend KEY is the advanced exact-key alternative and cannot be combined with --accelerator. Other recipe options (including --kind, --trim, --target-size) are rejected rather than ignored.\n",
        "run" => "run [recipe flags] <input>...   (all recipe flags: `anque_video_converter.exe --help`)\n  Freezes one task, encodes via the normal verified/publish pipeline, streams progress, accepts pause/resume/stop/status lines on stdin and Ctrl+C to stop.\n  Encoder choice: normally omit it. Automatic selection really trials encoders, prefers working hardware, then uses CPU.\n  --accelerator auto|nvidia|amd|intel|cpu   Friendly vendor/mode choice mapped for --template, e.g. `--template hevc-mp4 --accelerator nvidia` means NVIDIA NVENC, `--template h264-mp4 --accelerator intel` means Intel QSV. `cpu` means a software encoder. Explicit hardware that is unsupported for the codec or unavailable here fails plainly; it never falls back silently.\n  --backend KEY|auto   Advanced exact backend key for scripts/agents (`encoders --json` lists them); never combine it with --accelerator. Example: run in.mp4 --out D:\\out --template hevc-mp4 --accelerator intel\n  --json prints NDJSON events then one summary object on stdout. --dry-run freezes and prints the task without encoding.\n  --trim START..END uses 0-based inclusive frame numbers (0 is the first frame); the GUI shows 1-based frame numbers.\n",
        "session" => "session [--json] [--lang zh-CN|ja|en]\n  Stateful headless REPL. Type `help` inside for draft recipe, per-file trim/subtitles, sealed task queue and run-control commands. Draft recipe has `accelerator <auto|nvidia|amd|intel|cpu>` alongside `backend <exact-key|auto>`; accelerator is mapped using the current template and really tried before selection. Piped stdin is supported; EOF waits for an active run to finish; wait blocks until the active run finishes; Ctrl+C requests stop.\n",
        _ => return None,
    })
}

fn topic_help_zh(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "formats" => "formats [--json]\n  列出内置输出模板，以及质量档、分辨率、ProRes profile、音频格式、命名模式和任务类型的合法键。\n",
        "encoders" => "encoders [--codec h264|hevc|av1|vp9|prores] [--json]\n  用真实 FFmpeg 逐个试跑编码器。人类可读输出会为每种视频指出这台电脑推荐哪个编码器，以及用哪个简单的 --accelerator 值选择；--json 保留原始后端键供脚本/代理读取。\n",
        "probe" => "probe <文件>... [--json]\n  只读：时长、帧率、尺寸、帧数、音频流数量/编码、色彩元数据，以及自动 HDR 处理策略。\n",
        "subtitles" | "subs" => "subtitles list <文件> [--json]\nsubtitles extract <文件> --stream N [--out 目录] [--json]\n  列出/导出内嵌文本字幕流，不修改源文件；已有文件绝不覆盖。--out 只影响本次导出的位置。\n",
        "estimate" => "estimate <输入> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]\n  真实试跑一小段样片并估算整片大小；是估算，不是保证值。一般不用写 --accelerator：auto 优先选这台电脑真能跑通的编码器。指定厂商时程序按 --template 映射（NVIDIA NVENC、AMD AMF、Intel QSV、CPU 软件编码）；显式指定的编码器不能用会明确报错，绝不悄悄换别的。--backend KEY 是高级的精确键接口，不能和 --accelerator 同用。只估算普通全视频有损重编码；其他显式配方选项（如 --kind、--trim、--target-size）会明确报错，不会被静默忽略。\n",
        "run" => "run [配方选项] <输入>...   （全部选项见 `anque_video_converter.exe --help --lang zh-CN`）\n  把一个任务冻结为快照，经正常校验/发布管线编码并流式显示进度；运行中 stdin 可输入 pause/resume/stop/status，Ctrl+C 请求停止。\n  选编码器：一般不用选。自动模式会真实试跑，优先可用硬件，没有再回退 CPU。\n  --accelerator auto|nvidia|amd|intel|cpu   简单选择，程序按 --template 自动换成正确编码器。例：`--template hevc-mp4 --accelerator nvidia` 用 NVIDIA NVENC；`--template h264-mp4 --accelerator intel` 用 Intel QSV；`cpu` 用软件编码。显式选了该格式不支持的硬件或本机不可用的硬件会直接报错，绝不悄悄回退。\n  --backend KEY|auto   高级／代理接口：精确后端键（`encoders --json` 可查），不要与 --accelerator 同用。例：run 输入.mp4 --out D:\\out --template hevc-mp4 --accelerator intel\n  --json：stdout 先逐行输出 NDJSON 事件，最后一条 type:\"summary\" 汇总。--dry-run 只冻结并打印任务，不编码。\n  --trim START..END 使用 0 基闭区间帧号（0 是第一帧），界面显示的是 1 基帧号。\n",
        "session" => "session [--json] [--lang zh-CN|ja|en]\n  有状态无界面 REPL；进入后输入 help 查看草稿配方、逐文件剪辑/字幕、封存队列和运行控制。草稿配方同时有 `accelerator <auto|nvidia|amd|intel|cpu>`（简单选择，按当前模板映射并先真实试跑）和 `backend <精确键|auto>`（高级）。支持管道 stdin；EOF 会等活动的运行结束后再退出；wait 会阻塞到本轮运行结束；Ctrl+C 请求停止活动运行。\n",
        _ => return None,
    })
}

fn topic_help_ja(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "formats" => "formats [--json]\n  組み込み出力テンプレートと、品質・解像度・ProRes プロファイル・音声形式・命名モード・タスク種別の有効なキーを表示します。\n",
        "encoders" => "encoders [--codec h264|hevc|av1|vp9|prores] [--json]\n  実際の FFmpeg で各エンコーダを試運転します。人間向け出力では、この PC で各コーデックにおすすめのエンコーダと、それを選ぶためのやさしい --accelerator 値を表示します。--json はスクリプト/エージェント向けの生のバックエンドキーを返します。\n",
        "probe" => "probe <ファイル>... [--json]\n  読み取り専用：長さ、フレームレート、解像度、フレーム数、音声ストリーム数/コーデック、色情報、自動 HDR 方針を表示します。\n",
        "subtitles" | "subs" => "subtitles list <ファイル> [--json]\nsubtitles extract <ファイル> --stream N [--out ディレクトリ] [--json]\n  埋め込みテキスト字幕を元ファイルを変更せずに一覧/書き出しします。既存ファイルは上書きしません。--out は今回の書き出し先だけを変更します。\n",
        "estimate" => "estimate <入力> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]\n  実際に短いサンプルをエンコードして完成サイズを見積もります。推定値であり保証値ではありません。通常は --accelerator を省略してください。auto はこの PC で本当に動くエンコーダを優先します。ベンダー指定は --template に合わせて自動変換されます（NVIDIA NVENC、AMD AMF、Intel QSV、CPU ソフトウェア）。明示したエンコーダが使えないときはエラーになり、黙って別のものへ切り替えません。--backend KEY は上級者向けの正確なキー指定で、--accelerator とは併用できません。通常の全映像・非可逆エンコードのみ対象で、--kind・--trim・--target-size などの他のレシピ指定は黙って無視せずエラーになります。\n",
        "run" => "run [レシピ指定] <入力>...   （全オプションは `anque_video_converter.exe --help --lang ja` 参照）\n  タスクをスナップショットとして凍結し、通常の検証・公開パイプラインで変換しながら進捗を出力します。実行中の stdin は pause/resume/stop/status、Ctrl+C は停止要求です。\n  エンコーダ選択：通常は指定不要です。自動選択は実際に試運転し、使えるハードウェアを優先して、なければ CPU を使います。\n  --accelerator auto|nvidia|amd|intel|cpu   テンプレートに合わせて自動変換されるやさしい指定。例：`--template hevc-mp4 --accelerator nvidia` は NVIDIA NVENC、`--template h264-mp4 --accelerator intel` は Intel QSV、`cpu` はソフトウェアです。対応しないハードウェアやこの PC で使えないハードウェアを明示するとエラーになり、黙ってフォールバックしません。\n  --backend KEY|auto   エージェント/上級者向けの正確な内部キー（`encoders --json` で確認）。--accelerator と併用不可。例: run 入力.mp4 --out D:\\out --template hevc-mp4 --accelerator intel\n  --json は NDJSON イベントと最後に type:\"summary\" を stdout へ出力します。--dry-run は変換せず計画だけ表示します。\n  --trim START..END は 0 始まりの閉区間フレーム番号（0 が最初のフレーム）です。画面表示は 1 始まりです。\n",
        "session" => "session [--json] [--lang zh-CN|ja|en]\n  状態を持つヘッドレス REPL。内側で help と入力すると、草稿レシピ・ファイル別トリム/字幕・確定キュー・実行制御を表示します。草稿レシピには `accelerator <auto|nvidia|amd|intel|cpu>`（現在のテンプレートに合わせて変換し、実際に試運転してから選ぶやさしい指定）と `backend <正確なキー|auto>`（上級者向け）があります。stdin のパイプ入力に対応し、EOF は実行中のジョブの完了を待ちます。wait は現在の実行が終わるまで待機し、Ctrl+C は停止要求です。\n",
        _ => return None,
    })
}

pub fn help_text(topic: Option<&str>, lang: &str) -> String {
    if let Some(t) = topic {
        let topic_text = match lang {
            "zh" => topic_help_zh(t),
            "ja" => topic_help_ja(t),
            _ => topic_help_en(t),
        };
        if let Some(text) = topic_text {
            return text.to_string();
        }
        return match lang {
            "zh" => format!("未知的帮助主题：{t}。运行 `anque_video_converter.exe --help` 查看总帮助。\n"),
            "ja" => format!("不明なヘルプ項目：{t}。`anque_video_converter.exe --help` を実行してください。\n"),
            _ => format!("Unknown help topic: {t}. Run `anque_video_converter.exe --help`.\n"),
        };
    }
    match lang {
        "zh" => HELP_ZH.to_string(),
        "ja" => HELP_JA.to_string(),
        _ => HELP_EN.to_string(),
    }
}

/// Execute a headless invocation. `main` handles `Gui`/`TestServer` itself.
pub fn run(invocation: Invocation) -> i32 {
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    match invocation {
        Invocation::Help { topic, lang } => {
            let _ = std::io::Write::write_fmt(&mut out, format_args!("{}", help_text(topic.as_deref(), help_language(lang.as_deref()))));
            0
        }
        Invocation::Version => {
            let _ = writeln!(out, "anque_video_converter {}", crate::update::CURRENT_VERSION);
            0
        }
        Invocation::Formats { json } => finish(inspect::formats(json, &mut out), json, &mut out, &mut err),
        Invocation::Encoders { codec, json } => finish(inspect::encoders(codec.as_deref(), json, &mut out), json, &mut out, &mut err),
        Invocation::Probe { paths, json } => match inspect::probe(&paths, json, &mut out, &mut err) {
            Ok(code) => code,
            Err(e) => {
                report(&e, json, &mut out, &mut err);
                e.exit
            }
        },
        Invocation::SubtitlesList { path, json } => finish(inspect::list_subtitles(&path, json, &mut out), json, &mut out, &mut err),
        Invocation::SubtitlesExtract { path, ordinal, out: dir, json } => finish(inspect::extract_subtitle(&path, &ordinal, dir.as_deref(), json, &mut out), json, &mut out, &mut err),
        Invocation::Estimate { args } => {
            let json = args.iter().any(|a| a == "--json");
            finish(inspect::estimate(&args, json, &mut out), json, &mut out, &mut err)
        }
        Invocation::Run { args } => run::run_recipe(&args, &mut out, &mut err),
        Invocation::Session { args } => session::run_session(&args, &mut out, &mut err),
        Invocation::Gui(_) | Invocation::TestServer => 2,
    }
}

fn finish(r: Result<(), Failure>, json: bool, out: &mut dyn std::io::Write, err: &mut dyn std::io::Write) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            report(&e, json, out, err);
            e.exit
        }
    }
}

fn report(e: &Failure, json: bool, out: &mut dyn std::io::Write, err: &mut dyn std::io::Write) {
    if json {
        let _ = render::write_json_line(out, &serde_json::json!({"type": "error", "code": e.code, "message": e.message, "suggestion": e.suggestion, "exit_code": e.exit}));
    } else {
        let _ = writeln!(err, "error: {e}");
    }
}
