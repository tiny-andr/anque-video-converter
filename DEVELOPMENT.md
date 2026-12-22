# 开发说明

Anque Video Converter 1.0.5 是纯 Rust 桌面应用：界面用 eframe/egui 0.38（glow 渲染），转码内核是独立库模块，自带 ffmpeg 负责编码。版本号在 `Cargo.toml` 中定义（当前 **1.0.5**），代码通过 `env!("CARGO_PKG_VERSION")` 读取，`build.rs` 写入 Windows 版本资源时也读取同一个 `CARGO_PKG_VERSION`，不存在第二份硬编码版本。`multiple-encoding-formats` 分支已合并进 `main` 并随 1.0.5 发布，实现 H.264 / H.265 / AV1 / VP9 / Apple ProRes 多输出模板（默认 H.264 MP4 👍，VVC 不做）；下文标注 1.0.4 基线的内容仍适用于 AV1→MP4 路径与既有安全/暂停/更新机制，格式相关的新事实见「多格式输出实现」。旧 Python / tkinter 实现、PyInstaller 配置和 Python 测试已从工作树移除，只留在 git 历史里。产品事实见 [PRODUCT.md](PRODUCT.md)，视觉系统见 [DESIGN.md](DESIGN.md)。

## 构建与测试

```powershell
# 调试构建：使用 vendor\ffmpeg\ffmpeg.exe
cargo run

# 发行构建：把 ffmpeg 嵌进 exe（build.bat 的等价命令）
python vendor\fetch_ffmpeg.py
cargo build --release --offline --features bundled

# 一条命令完成发行构建：原始 exe + 许可说明 + Windows 安装器
build.bat

# 核心不变量
cargo test --offline
```

- `vendor\fetch_ffmpeg.py` 下载固定版本的 gyan.dev essentials 构建并校验 SHA-256；`vendor/ffmpeg/` 被 git 忽略。二进制缺省时不能带 `--features bundled` 构建，`build.rs` 会直接报错，避免悄悄产出没有 ffmpeg 的“完整版”。
- `build.rs` 通过 winresource 写入图标与版本资源，`FileVersion` / `ProductVersion` 取自 `CARGO_PKG_VERSION`；`assets/app.ico` 是 `python tools\make_icon.py` 生成的 16–256 px 多尺寸图标，几何与 `src/main.rs::make_icon()` 相同。运行时窗口图标由 Rust 现场绘制。
- Windows 安装器由 Inno Setup 6 脚本 `installer\anque-video-converter.iss` 生成；`build.bat` 把 `Cargo.toml` 的版本号作为 `/DMyAppVersion` 传入，最终产物是 `dist\AnqueVideoConverter-Setup-<版本>.exe`。安装器按当前用户装到 `%LOCALAPPDATA%\Programs\Anque Video Converter`（不弹 UAC、目录可写，应用内更新仍可原地替换 exe），安装 exe 与三份许可说明，创建开始菜单项、可选桌面快捷方式和卸载项。`dist\anque_video_converter.exe` 同时保留，作为应用内自动更新的下载载荷。
- 发行配置启用 `opt-level=3`、thin LTO、strip；当前工作区 `dist` 中的 1.0.4 release exe 为 **118,343,168 字节**（约 112.9 MiB；其中内嵌 ffmpeg 约 105.5 MiB），SHA-256 为 `efc9a4ffdcd117b459189e9c29198b29b5966c1e209b811ab998541e6a13d564`，与 `target\release\anque_video_converter.exe` 和根目录 `update.json` 一致（见下文发布流程）。
- 更新器新增的依赖：`ureq 2.12.1`（`default-features = false, features = ["tls"]`，rustls + webpki roots，不走系统 schannel）、`semver 1.0`、`sha2 0.10`、`url 2.5`。`Cargo.lock` 锁定全部传递依赖。
- 离线构建需要 Cargo 缓存中已有依赖；首次构建去掉 `--offline`。

## 测试口子（`--test-mode`，非默认 feature）

- **定位与边界**：`test-hooks` 是 Cargo 非默认 feature（`default = []`），只有带 `--features test-hooks` 的构建才编译 `src/test_hooks/` 并提供回环 HTTP 控制面；默认发行构建不包含任何测试服务代码。`--test-mode` 必须是唯一参数；默认构建下它以退出码 2 失败且不创建 ready 文件、不监听端口、不创建窗口。它不覆盖 GUI 绘制、模态框、文件对话框、更新器、UIA/accesskit，也不覆盖 libmpv 预览（`preview::PreviewEngine` / `ANQUE_LIBMPV_PATH` 与测试口源码无引用，主函数在 `run_native` 之前分流，不加载 GL/mpv，不依赖 `libmpv-2.dll`）；没有光标/键盘注入代码，所有操作按动作名与参数完成。测试口复用 `p0`/`subtitles`/`worker`/`batch_plan`/`naming`/`settings`/`ffmpeg`，`extras` 只驻内存，不写 `SavedState`。
- **启动与隔离环境变量**（全部必需项缺失或非法时退出码 2；`--test-mode --update-result` 也被拒绝）：
  - `ANQUE_TEST_TOKEN`：32–128 个 ASCII `[A-Za-z0-9_-]` 字符，必填。
  - `ANQUE_CONFIG`：隔离配置文件路径（不读写真实 `%APPDATA%`）。
  - `ANQUE_TEST_OUTPUT_DIR`：绝对路径的输出根；所有输出目录与字幕提取都必须落在该根内。
  - `ANQUE_TEST_READY_FILE`：父目录必须已存在且文件不得已存在；服务只写 `api_version`/`app_version`/`pid`/`port`/`started_at_unix`，不含 token；正常关闭（含退出码 0）由守卫删除；第二个实例不会覆盖已有 ready 文件。
  - `ANQUE_TEST_PORT`：可选，默认 `0` 由系统分配，只绑定 `127.0.0.1`。
  - `ANQUE_TEST_FFMPEG`：可选，指向已存在的 ffmpeg 文件；否则走常规 `ffmpeg::resolve_ffmpeg()`。
- **退出码**：`0` 正常关闭；`2` 启动/配置错误，或默认构建请求 `--test-mode`；`3` 端口绑定或 ready 文件发布失败；`4` I/O 或线程异常。
- **HTTP 子集**（`http://127.0.0.1:<port>`）：每个 `/v1/*` 请求都必须带唯一的 `Authorization: Bearer <token>`（常量时间比较），否则 `401 unauthorized`；没有 CORS/远程监听。解析器只接受 `GET`/`POST` 且 `Connection: close`，拒绝 `Transfer-Encoding`、重复/非法 `Content-Length`、缺失 `Content-Length` 的 POST；请求头上限 16 KiB、请求体上限 1 MiB（超限 `413 payload_too_large`、`400 bad_request`/`415 unsupported_media_type`/`400 invalid_json`）；并发连接上限 32（超出直接 `503 server_busy`）。Handler panic 被 `catch_unwind` 兜底为 `500 internal`，后续请求继续处理。所有响应（JSON 或错误）在发送前把 token 替换为 `[REDACTED]`；日志入环、错误 message 与快照在会话内也脱敏，错误不回显请求头/请求体/期望 token。成功响应形如 `{"api_version":1,"ok":true,...}`，错误形如 `{"api_version":1,"error":{"code":"...","message":"..."}}`（错误码一律稳定字符串，文案不回显用户输入）。错误路由返回 `404 not_found`，方法不对返回 `405 method_not_allowed` 并带 `Allow`。
- **只读端点**：
  - `GET /v1/health` → `api_version`、`ok`、`app_version`、`pid`、`test_mode`。
  - `GET /v1/state` → `settings`（含批次级 P0 锁存外的当前值：`template`/`video_codec`/`backend`/`quality`/`prores_profile`/`resolution`/`file_name_mode`/`concurrency`/`output_content`/`audio_format`/`remux_only`/`loudness`/`output_dir`/`language`/`theme`）、`availability`、`queue`（`id`/`path`/`planned`/`planned_sidecar`/`extras{trim,subtitles,removed_subtitles}`）、`completed`（`id`/`path`/`status`/`final_path`/`sidecar_path`/`detail`）、`batch`（活跃批次或 `null`）、`last_batch`（`batch_id`/`stopped`/`done`/`failed`/`total` 与锁存的 `output_content`/`audio_format`/`remux_only`/`loudness`）。测试模式默认 `language=en`、`theme=dark`，不探测系统 locale。
  - `GET /v1/events?after=&timeout_ms=&limit=`：`after` 为游标（默认 0，返回 `seq > after`）；`timeout_ms` 0–30000（默认 0，无事件时长轮询，等待期间释放会话锁，其他请求照常响应）；`limit` 1–500（默认 200）；参数重复/未知/越界 → `400 invalid_argument`；`after` 早于最旧可用事件 → `409 events_expired`（附 `oldest_seq`）。响应 `{"api_version":1,"events":[...],"next_after":...,"last_seq":...}`；关闭时等待中的长轮询以 `503 server_busy` 唤醒。事件 `seq` 从 1 严格递增，环形缓冲容量 4096，`clear_log` 只移除 `log` 事件且不倒退游标。
- **事件类型**：`log`（`stamp`/`tone`/`text`）、`batch_started`（`batch_id`/`template`/`backend`/`finals`/`sidecars`/`output_content`/`audio_format`/`remux_only`/`loudness`）、`file_started`（`batch_id`/`file_id`/`slot`）、`file_progress`（`file_id`/`pct` 0..1 或 `null`/`eta`/`position`；暂停期间按 app 规则丢弃、`pct` 冻结）、`file_finalizing`（`file_id`）、`file_finished`（`file_id`/`outcome`：`done` 带 `final_path`/`sidecar_path`；`failed` 带 `kind`/`detail`；`canceled`）、`batch_finished`（`batch_id`/`stopped`/`done`/`failed`/`total` 与锁存的 `output_content`/`audio_format`/`remux_only`/`loudness`）。
- **动作端点** `POST /v1/action`（`Content-Type: application/json`，请求体为对象；未知动作 `400 unknown_action`，未知字段/类型不对 `400 invalid_argument`）：
  - 设置类：`select_template {template}`（换编码族清空编码器）、`select_backend {backend}`（仅当前编码族；不可用 `409 backend_unavailable`）、`redetect_encoders {}`、`set_quality {quality}`、`set_prores_profile {profile}`、`set_resolution {resolution}`、`set_file_name_mode {mode}`、`set_concurrency {value}`（1..=16）、`set_output_dir {path}`（必须绝对路径、禁止 `..`、解析后必须在输出根内）、`set_language {language}`、`set_theme {theme}`、`clear_log {}`、`set_output_content {content}`、`set_audio_format {format}`、`set_remux_only {enabled}`、`set_loudness {enabled}`。
  - 批次级 P0 设置规范化：`remux_only=true` 时强制 `loudness=false`；切到 `audio_only`/`separate`/`video_only` 时关 `remux_only`；`remux_only=true` 且已有待转换项带 trim 或开启 `set_loudness true` → `409 remux_blocked` / `409 loudness_blocked`。运行中批次只改下一批，`batch` 中锁存值不变。
  - 队列类：`add_files {paths}`（只与待转换队列去重；自动发现同目录外挂字幕；返回 `added[{id,path,subtitles}]` 与 `skipped[{path,reason}]`，reason 含 `not_a_file`/`unsupported_extension`/`duplicate_pending`）、`remove_pending {ids}`、`clear_queue {}`、`clear_completed {}`、`requeue_failed {id}`（仅失败项；同路径已在队列 `409 already_pending`，非失败项 `409 not_failed`；保留原 id 与 extras 追加到队尾）。
  - 每文件 extras：`set_trim {id,start_frame,end_frame,fps?}`（闭合区间，默认 25fps，fps 1..=240；返回 `frames`/`start_sec`/`end_sec`）、`clear_trim {id}`、`set_subtitles {id,paths}`（存在的 `.srt/.ass/.ssa/.vtt`，去重，空数组清空）、`set_removed_subtitles {id,ordinals}`（去重排序，最多 64 个）、`probe_clip {id}`（ffmpeg 不可用 `503 ffmpeg_unavailable`，读不出 `409 clip_meta_unavailable`）、`list_embedded_subtitles {id}`（`409 subtitle_probe_failed`）、`extract_subtitle {id,ordinal}`（只写 `output_dir` 且在根内；不存在序号 `400 invalid_argument`；位图 `409 subtitle_bitmap`；失败 `409 subtitle_extract_failed`；不覆盖已有文件）。
  - 运行控制：`start {}`（同步预检顺序：`batch_busy` → 清理缺失源 → `no_files` → `remux_blocked` → `subtitle_incompatible` → `ffmpeg_unavailable` → 需要视频编码器时探测/`no_encoder`；`audio_only`/仅换封装不需要视频编码器，`backend` 为占位键且不探测/不启动编码器；返回 `batch_id`/`backend`/`template`/`finals`/`sidecars` 及锁存的 P0 字段）、`pause {}`（`409 not_running` / `pause_failed`）、`resume {}`（`409 not_paused` / `resume_failed`）、`stop {}`（`409 no_active_batch`；`canceled` 项回队列保留 id/extras，清理工作目录，不发布半成品）、`shutdown {}`（先回 `200 {"api_version":1,"ok":true,"shutting_down":true}`，随后停止活跃批次、回收 pump/FFmpeg 子进程（含 P0 音频辅助进程）、删除 ready 文件并退出 0）。
  - 运行中（`running`/`paused`/`stopping`）所有队列/每文件/提取/`start` 动作返回 `409 batch_busy`；`shutdown` 在关闭期间的新请求得到 `503 server_busy` 或连接关闭。
  - 后台失败不静默：worker 的 `file_finished failed` 事件、`completed[].status=="failed"` 与 `detail` 存在，不发布成片；`Done`/`Failed` 从队列移入 `completed` 头部，`Canceled` 保留在队列。
- **测试命令**（Windows 11；真实转码用 `vendor\ffmpeg\ffmpeg.exe` 或 `ANQUE_TEST_FFMPEG`，`--test-threads=1`）：
  - `cargo test --offline --locked --features test-hooks`：**178 项通过、0 失败、33 ignored**（lib 63 含 `http::tests::handler_panic_is_contained`；`tests/cli.rs` 4；`core` 65；`formats_core` 13；`formats_e2e` 1 + 5 ignored；`p0_e2e` 9 ignored；`pause_resume` 3 ignored；`test_hooks` 31 + 16 ignored；`test_hooks_gate` 1）。默认 `cargo test --offline --locked` 为 **146 项通过、0 失败、17 ignored**（lib 62、cli 4、core 65、formats_core 13、formats_e2e 1 + 5 ignored、p0_e2e 9 ignored、pause_resume 3 ignored、test_hooks 0、gate 1；计划文本的静态统计 152 项 = 132 运行 + 20 ignored 与本工作树实测不一致，以实际运行为准）。真实转码 e2e：`cargo test --offline --locked --features test-hooks --test test_hooks -- --ignored --nocapture --test-threads=1`：**16 项通过**（probe/内嵌字幕、完整批次事件、5 种仅音频、仅画面/分开 sidecar、trim+loudness、remux 多轨/移除字幕、软字幕封装与提取、运行中拒绝变更、失败/重排队、暂停/继续、停止清理、shutdown 清理、P0 音频辅助进程停止、连续批次不覆盖）。
  - 既有回归：`cargo test --offline --locked --test formats_e2e -- --ignored --nocapture --test-threads=1`、`cargo test --offline --locked --test pause_resume -- --ignored --nocapture --test-threads=1`、`cargo test --offline --locked --test p0_e2e -- --ignored --nocapture --test-threads=1`。
  - 验收脚本（PowerShell 7；不调用 `build.bat`，不加载 libmpv）：
    - `pwsh -NoProfile -File tools/test-hooks-smoke.ps1 -Mode Hooks -Binary .\target\release\anque_video_converter.exe -Ffmpeg .\vendor\ffmpeg\ffmpeg.exe`：必须用 `cargo build --release --offline --locked --features bundled,test-hooks` 的 exe；在临时目录生成 4 秒有声合成源，校验 `/v1/health`/`/v1/state` 默认 P0 字段、`set_output_dir`、`add_files`、`set_trim` 后 `set_remux_only true` 得 `409 remux_blocked` 再 `clear_trim`、选择可用 H.264 编码器、第一轮完整视频批次、第二轮 `audio_only`+`flac`+`loudness true`（不重新选编码器，验证仅音频占位后端）、ffmpeg 解码/流校验、`shutdown` 后 ready 文件删除与工作目录清理，成功退出 0。默认（不含 hooks）构建跑 Hooks 模式会以 `server exited before ready file (exit code 2)` 失败。
    - `pwsh -NoProfile -File tools/test-hooks-smoke.ps1 -Mode Gate -Binary .\target\release\anque_video_converter.exe`：对重新 `cargo build --release --offline --locked --features bundled` 的默认发行版验证 `--test-mode` 退出码为 2 且不生成 ready 文件；再用 `Select-String -Path .\target\release\anque_video_converter.exe -Pattern 'ANQUE_TEST_TOKEN' -SimpleMatch -Quiet` 确认为 `False`，`cargo tree --offline --locked --features bundled -e features` 不出现 `test-hooks` 特性。
    - 说明：`build.bat` 本来就同时获取 ffmpeg 与 libmpv-2.dll 并只带 `--features bundled`；测试口构建与 smoke 脚本都不需要 libmpv。hooks 发行构建会覆盖 `target\release` 同名 exe，完成后必须重新构建不含 `test-hooks` 的默认发行版再跑 Gate。
    - 已知环境事实：FFmpeg 9.1 的 `loudnorm` 对短于约 3 秒的输入在收尾时会输出超大帧，FLAC 编码器会报 `invalid block size`（2 秒源失败，3 秒及以上成功）；因此 smoke 脚本用 4 秒合成源跑真实的 `audio_only`+`flac`+`loudness` 批次，这是相对计划文本（2 秒源）的偏差，未改动 worker/p0。

## 模块地图

| 文件 | 职责 |
| --- | --- |
| `src/main.rs` | Windows 入口、内部 `--update-result <report>` 参数解析、窗口选项、运行时图标（预乘 alpha 超采样） |
| `src/lib.rs` | 库入口，导出可测试的核心模块 |
| `src/formats.rs` | **格式注册表**：`Quality` / `FileNameMode` / `Resolution`、`VideoCodec`、`Container`、`AudioCodec`、`OutputTemplate`、`ProResProfile`、`Backend` 与 `ENCODER_BACKENDS`（原 AV1 五项）/`ALL_BACKENDS`（15 项）、各编码参数构建、`staged_common_args`；`src/presets.rs` 只是 `pub use crate::formats::*` 兼容门面 |
| `src/ffmpeg.rs` | ffmpeg 定位与解包、版本、真实试跑探测、时长探测、隐藏控制台创建进程 |
| `src/worker.rs` | 并发批次调度、受控 FFmpeg 子进程注册、整批进程冻结/解冻/终止；`BatchJob` 锁存 `template` 与 `prores_profile`；按模板编码一次音轨（AAC→`.m4a`/MP4、Opus→`.ogg`/Ogg、PCM→`.wav`/WAV）、分段视频（AV1/H.264/H.265→MP4；VP9/ProRes→Matroska）、`finalize_command_for` 流复制到模板容器、`.part` 清理与不覆盖发布 |
| `src/progress.rs` | ffmpeg `-progress` 解析、`ProgressTracker`、时长/剩余时间/体积格式化 |
| `src/naming.rs` | 扩展名跟随模板；`plan_outputs_for` / `next_free_output_path_for` / `original_output_name_with_ext` / `suffixed_output_name_with_ext`，无后缀旧函数默认 `.mp4`；`FileNameMode` 两档、同目录冲突、随机抽字、不覆盖与发布后补名；中性临时后缀 `PART_SUFFIX=".part"` |
| `src/settings.rs` | JSON 设置读写、校验与回退、`%APPDATA%` 路径与 `ANQUE_CONFIG` 覆盖；`output_template`（默认 `h264-mp4`，旧配置无键也回落默认）、`output_template_remembered`（仅当文件里存在且为有效内置模板 id 时为真，供红卡“上次选用”标记判断，不新增持久化键）与 `prores_profile`（默认 `422_hq`） |
| `src/i18n.rs` | 中 / 日 / 英全部界面与日志文案；`tf` 负责占位符 |
| `src/theme.rs` | Safelight 暗房调色板（深/浅）、系统字体与 Bahnschrift 可变字重、egui 样式 |
| `src/icons.rs` | 全部手绘矢量图标（含“重新检测”的顺时针开口环形箭头 `refresh`）、品牌胶片标记、空状态显影盘插画 |
| `src/app.rs` | `ConverterApp` 状态机、按编码族懒探测与共享 channel、手动重新检测（`redetect_backends` / `manual_reprobes` / 纯函数探测账本）、模板/ProRes 档位动作与持久化、`template_from_last_session` 标记、批次事件轮询、动态页脚摘要、自绘标题栏/底栏/进度尺/关闭确认框、通用按钮 |
| `src/app_queue.rs` | 待转换队列与已完成双列表：工具栏与选择上下文、通知横幅、紧凑行布局、自适应高度分配 `split_troughs`、待转换键盘导航、已完成右键菜单与失败展开、日志抽屉 |
| `src/app_sidebar.rs` | 输出设置面板：可交互的输出模板红卡（恢复自上次设置时标题右侧带“上次选用”小标签）+ 鼠标/键盘浮层菜单（顺序 H.264→H.265→AV1→VP9→ProRes）、按编码族过滤的编码器列表（标题行右侧 26px 次级按钮“重新检测”，探测中该位置改为状态文字；`CPU (libx264)` 行内 `low speed`）、有损质量三档或 ProRes 3×2 档位网格、无正常说明句的分辨率与文件名分段、并行、保存位置 |
| `src/explorer.rs` | 在资源管理器中显示或打开文件夹 |
| `src/update.rs` | 静态清单解析/校验、SemVer 判断、HTTPS 获取与安全重定向、流式下载与 SHA-256、原子替换/回滚、重新启动、结果报告、旧备份清理；含 17 个本地回环 HTTP 单元测试 |
| `src/app_update.rs` | 更新 UI 状态机、标题栏版本章与升级徽标、后台轮询、成功结果 + Release notes 弹窗、失败原因 + 重试弹窗 |
| `update.json` | 仓库根目录的静态版本清单（schema v1），由 raw 静态 CDN 提供；不经过 GitHub API |
| `tests/core.rs` | 从旧测试移植并扩充的 65 个集成测试；另有 33 个模块内单元测试（共 98 个默认测试，含列表布局、文件名两档、受控发布与更新器） |
| `tests/formats_core.rs` | 11 个多格式纯测试：默认与顺序、组合合法性（WebM 拒绝 AAC）、各音频与封装命令、分段载体、命名扩展名、ProRes profile、后端矩阵、设置迁移 |
| `tests/formats_e2e.rs` | 1 个默认纯参数测试 + 5 个 `#[ignore]` 真实 FFmpeg 端到端测试（10 模板全流程、仅视频源、六种 ProRes profile、本机可用硬件后端） |
| `src/p0.rs` | P0 纯数据与 FFmpeg 参数构建：`OutputContent`（完整视频/仅音频/仅画面/分开保存）、`AudioFormat`（m4a/mp3/flac/wav/opus，含纯解复用与编码参数）、`FrameRange`（含首含尾帧区间）、`TaskExtras`（trim/外部字幕/移除内嵌字幕序号）、`LOUDNORM_FILTER` 与 `audio_filter_with_rate`、`sidecar_audio_path`/`output_extension`、容器字幕兼容判断 `subtitle_supported`、remux 与字幕参数；worker 与 UI 共用同一份定义 |
| `src/subtitles.rs` | 外部字幕自动发现 `discover_external`、内嵌字幕列表 `list_embedded`、文本字幕提取 `extract_blocking`（SRT/ASS/SSA；位图流只列出并明确拒绝）、不覆盖的提取命名 |
| `src/preview.rs` | Windows 专属的懒加载 libmpv 预览引擎 `PreviewEngine`：按需加载 `libmpv-2.dll`、创建 mpv 实例与 OpenGL 离屏 FBO 渲染；仅 GUI 预览使用，测试口不引用、不加载，测试模式不需要该 DLL |
| `src/app_p0.rs` | 被 `app.rs` 以 `include!` 并入的 P0 界面状态与面板：逐帧剪辑窗口（带懒加载 libmpv 预览）、每文件字幕面板、输出内容/响度/仅换封装控件；仅 GUI，测试口不覆盖绘制与对话框 |
| `src/batch_plan.rs` | 批次规划共享函数 `plan_batch`：有效文件名策略、P0 输出扩展名、分开保存的 sidecar 规划；同时供 `ConverterApp::begin_batch` 与 `HeadlessSession` 使用（6 个单元测试） |
| `src/cli.rs` | 命令行参数解析 `parse_args`/`resolve_mode`：`--update-result <report>`、位置参数、唯一参数 `--test-mode`（是否真正进入测试服务由非默认 `test-hooks` feature 决定；默认构建返回退出码 2） |
| `src/test_hooks/` | 仅 `test-hooks` feature 编译的回环 HTTP 测试口：`mod.rs`（启动配置/ready 文件/accept 循环/关闭清理）、`http.rs`（受限 HTTP/1.1 解析、Bearer 鉴权、路由、长轮询、panic 兜底、响应脱敏）、`session.rs`（`HeadlessSession`：设置/队列/extras/后端探测/批次执行/pump/事件环/暂停停止/输出根隔离） |
| `tests/cli.rs`、`tests/test_hooks.rs`、`tests/test_hooks_gate.rs` | 新增测试：CLI 解析 4 项；测试口集成 31 项 + 16 项 `#[ignore]` 真实转码 e2e（需 `--features test-hooks`）；默认构建拒绝 `--test-mode` 门禁 1 项 |
| `tools/test-hooks-smoke.ps1` | PowerShell 7 验收脚本：`-Mode Hooks` 用带 `test-hooks` 的 exe 跑两轮真实批次并校验产物与清理；`-Mode Gate` 用默认发行版验证 `--test-mode` 退出 2 且无 ready 文件 |

## 一次批处理的生命周期

1. `ConverterApp::new` 读取设置、字体与主题，解析 ffmpeg，启动后台探测线程。每个后端都用 `testsrc2` 的两帧真实试跑，结果通过 channel 回到 UI；不可用项变灰，第一个可用项自动选中。
2. 任务模型是 `queue: Vec<FileItem>`（待转换队列：只含 `RowStatus::Pending` 待转换或 `Running`）与 `completed: Vec<FileItem>`（已完成历史：只含 `Done { final_path }` 或 `Failed { detail }`，最新在前）。每个任务有稳定 `ItemId` 与锁存到自身的 `planned: Option<String>`。添加文件只写入 `queue` 并分配 id；重复项只与待转换队列去重（已完成文件再次手动添加视为有意重新转换，命名规则自动生成 `(2)` 而不覆盖）。`refresh_preview` 空闲时用 `naming::plan_outputs` 刷新待转换行的计划输出路径（仅用于失败后显示该次尝试的计划目的地；待转换与运行中行的第二行直接显示源文件完整路径，不显示计划输出名）；批量运行中跳过，避免改保存目录影响已锁存路径。支持的扩展名：mp4、mov、mkv、avi、wmv、flv、webm、m4v、mts、m2ts。
3. `begin_batch` 只对待转换队列执行：校验编码器与输出目录，剔除已消失的源文件，锁定后端/质量/分辨率/并发，生成 `finals` 并写回每个待转换项的 `planned`，同时记录 `BatchRun::item_ids`（工作线程槽位 idx → 任务 id）。`completed` 里的任何条目——无论成功还是失败——都不在提交列表里。任何锁存值的修改只影响下一批。
4. 协调器启动 `min(并发, 文件数)` 个工作线程；只有运行态才在进程表锁内领取下一个任务，暂停时工作线程在同一条件变量上等待。每个任务在输出目录私有 `.anque-video-converter/work/<uid>/task_NNNN/` 内工作：先由受跟踪的输入扫描读取时长和音频流数量；有音轨才运行一次 AAC 整轨编码，仅视频源跳过并只映射 AV1 视频。
5. 视频由受跟踪的编码子进程写入 `run_000/seg_*.mp4`（标准 FFmpeg segment 复用器，目标 8 秒，实际切在关键帧）；stdout `-progress pipe:1` 驱动 `ProgressTracker`、平滑 ETA；stderr 单独收集，失败保留详情。分段只用于最终装配与自然完成后的完整性边界，普通暂停不催它封口。
6. FFmpeg 自然退出码为 0 后，只读取连续、非空且已列出的分段；受跟踪的最终装配用 concat 流复制视频，有音轨才复制音频，写 `<final>.av1part`（`+faststart`）。正常发布先 `hard_link(work, final)`，成功后删暂存；不支持硬链接才回退不带替换标志的 `MoveFileExW`。已有成片永不覆盖；失败、停止或取消清理临时文件。
7. UI 在 `poll_worker` 里用 `batch.item_ids[idx]` 查回稳定 id，并按 id 找当前行，不假设队列下标等于工作槽位。`FileStarted` 标记 Running；`FileProgress` 更新槽位 `fractions` 与平滑 `displayed`；暂停时 UI 丢弃冻结管道里残留的进度事件、不更新位置。`FileFinished::Done` 立即把行移入 Completed；`Failed` 同样进入历史并保留详情；`Canceled` 回到 Pending。每帧平滑行内条、整体进度尺与日志；`AllFinished { stopped }` 后显示完成/停止摘要。



`BatchControl` 持有协调器线程和共享状态。`pause()` 在同一把锁内把模式从 RUNNING 切到 PAUSED、记冻结起点，对当前登记的全部 FFmpeg PID 调 `NtSuspendProcess`；任一个失败则回滚已冻结者并保持运行态。`resume()` 对同一批 PID 调 `NtResumeProcess`，累加冻结时长、恢复模式并唤醒工作线程；不重启进程。`spawn_tracked` 在同一把锁内检查状态并注册新子进程，PAUSED 时等待，因此暂停返回后没有新编码子进程能溜出去。跟踪对象包括探测、音轨、视频、最终封装。

`stop()` 置 STOP、唤醒等待者并 `TerminateProcess` 全部子进程（包括被冻结进程）。停止按钮在运行中或已暂停时都走同一路径，不弹确认；UI 记下暂停时丢弃进度的日志，工作线程加入 `Canceled`，UI 把行恢复 `Pending`，协调器清理整个私有工作区；已发布成片不动。`BatchControl` 的 `Drop` 在工作未完成时会停止并 join，正常关闭窗口（Running 或 Paused）必须先确认停止并退出，不能把冻结子进程留成孤儿。暂停状态只在内存，不写会话清单，崩溃/断电不恢复未完成进度。

### 暂停机制实测（2026-12-21，自带 FFmpeg 9.1 / libaom / Windows）
- `cargo test --test pause_resume -- --ignored --nocapture --test-threads=1`：3 项全过，合计约 30.5 秒。
- 24 s 320×180 30 fps 有声片：编码约 2.17 s 时 `pause()` 约 **0.1 ms** 返回；随后 1.1 s 内同一 PID 的 CPU 时间增量 **0.000000 s**、工作区字节数不变、通道无进度/结束事件；`resume()` 约 **0.1 ms**，同一 PID 继续且进度不回退；最终 24.00 s、720 帧 AV1+AAC 全解码无错误。
- 7 s 320×180 30 fps 无音轨短片：约 0.57 s 时冻结约 0.1 ms 返回，无中间封口分段仍保留在途进度；解冻后同一 PID 完成 7.00 s、210 帧、仅 AV1 视频、无 AAC，全解码无错误。
- 暂停中丢弃控制句柄：约 13 ms 内终止并回收冻结的 FFmpeg，收到 `Canceled`、`AllFinished { stopped: true }`，无暂存或最终文件，私有工作区删除。
- 限制：本机硬件后端探测未通过（NVENC 无可用 CUDA 设备、AMF 运行库缺失、QSV 参数不支持），上述只证明软件 libaom 路径；其他后端与 GPU 驱动在冻结后的行为未实测。冻结会保留 FFmpeg 内存/句柄/GPU 上下文，且使用非公开 Win32 稳定契约的 ntdll 调用。调研依据与风险见 `docs/pause-mechanism-research.md`。
- 1.0.4 发行前在最新直接停止改动上复跑：`cargo test --offline` 98 项通过；三项真实编码测试合计 25.38 秒通过，其中暂停中丢弃控制句柄（与停止按钮同一终止路径）后约 24.3 ms 完成子进程回收与清理。冻结/解冻实测仍为约 0.1 ms，冻结 1.1 秒内 CPU 增量 0.000000 秒，恢复后同一进程完成完整成片。未改变编码内核，本轮未再做界面点击截图验收。


## 必须保持的 ffmpeg 事实

- 公共尾部固定为 `-g 240 -movflags +faststart`，随后按质量档位追加 AAC 音频参数 `-c:a aac -b:a <码率>`；输出封装 `-f mp4`。
- AAC 码率随质量档位变化：高档 `192k`、中档 `128k`（旧版固定值）、低档 `96k`。所有后端和分辨率使用同一档位码率，由 `presets::audio_kbps` / `presets::common_tail` 生成。
- 质量档位对视频只改质量旋钮，速度预设不动。中档视频参数即旧版原始参数：

| 后端 | 编码器 | 中档参数 | 高档 | 低档 |
| --- | --- | --- | --- | --- |
| NVIDIA | `av1_nvenc` | `-preset p7 -rc vbr -cq 28 -b:v 0 -tune hq` | cq 22 | cq 34 |
| AMD | `av1_amf` | `-quality quality -rc cqp -qp_i 28 -qp_p 28` | 22 | 34 |
| Intel | `av1_qsv` | `-preset 7 -global_quality 28` | 22 | 34 |
| CPU SVT | `libsvtav1` | `-preset 6 -crf 30` | 24 | 36 |
| CPU libaom | `libaom-av1` | `-cpu-used 6 -crf 30` | 24 | 36 |

- 分辨率非“原始”时追加 `-vf scale=w='min({w},iw)':h='min({h},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos`，w/h 分别是 3840/2160、1920/1080、1280/720。未知后端键回退 nvidia（与旧实现一致）。
- 输出命名（2026-12-21 起）：`Original` → `<stem>.mp4`，不再自动插 `.av1`，任何源扩展名都只保留主名并输出 `.mp4`；同目录或本批重名从 ` (2)` 递增。`RandomSuffix` → `<stem>-<4 位 a-z>.mp4`，用 `getrandom` 取系统随机字节、拒绝采样保证 26 个字母等概率，批内或磁盘撞名重新抽，不编号。任一未完成源（`queue`）的父目录与输出目录相同（Windows 忽略大小写、斜杠方向、末尾分隔符）时 `effective_file_name_mode` 强制 `RandomSuffix`；应用把存储选择改为 `random_suffix` 并保存，解除冲突只让原选项重新可选，不自动切回。`plan_outputs` 自己重新执行该门槛，发布时 `next_free_output_path` 按锁存模式编号或重抽；原文件只读，永不覆盖。

## 多格式输出实现（2026-12-21，multiple-encoding-formats 分支，未发布）

### 模型与不变量

- **模板**：`OutputTemplate { id, video, container, audio, recommended }`，只有 `OUTPUT_TEMPLATES` 内置表能产生界面可选项，所以 WebM+AAC、ProRes+MP4 这类非法组合不可表示。顺序与显示分组都由表/`VideoCodec::ALL` 决定：H.264 / H.265 / AV1 / VP9 / Apple ProRes。默认 `default_template()` = `template_by_id("h264-mp4")`。`recommended` 只是展示建议，不影响探测、参数或持久化；恰好 `h264-mp4`、`hevc-mp4`、`av1-mp4`、`vp9-mkv` 四项为真。`OutputTemplate::label()` 返回不带箭头的平等短语（`"H.264 MP4"`），不包含音频；音频字段仍供引擎使用。
- **不破坏 AV1 基线**：`ENCODER_BACKENDS` 仍是原五个 AV1 后端及原参数，`build_ffmpeg_args` / `build_video_args` / `audio_command` / `video_run_command` / `finalize_command` 是 1.0.4 兼容入口，`tests/core.rs` 65 项逐字节断言全部原样通过。应用默认改走 `build_video_args_for` 与 `*_for` 泛化命令。
- **后端矩阵**（`ALL_BACKENDS` 15 项，`backends_for(codec)` 保序过滤）：
  - AV1：`nvidia`(av1_nvenc) → `amd`(av1_amf) → `intel`(av1_qsv) → `cpu`(libsvtav1) → `cpu_aom`(libaom-av1)，参数与 1.0.4 完全相同。
  - H.264：`h264_nvidia` → `h264_amd` → `h264_intel` → `h264_cpu`(libx264)。
  - H.265：`hevc_nvidia` → `hevc_amd` → `hevc_intel` → `hevc_cpu`(libx265)。
  - VP9：`vp9_cpu`(libvpx-vp9)；ProRes：`prores_cpu`(prores_ks)。
- **有损参数**：只改质量旋钮，速度预设不变。libx264 `-preset medium -crf {18,23,28}`；libx265 `-preset medium -crf {22,26,32}`；libvpx-vp9 `-row-mt 1 -deadline good -cpu-used 2 -crf {24,31,38} -b:v 0`；H.264/H.265 NVENC 镜像 AV1 的 `p7/vbr/cq{22,28,34}/b:v 0/tune hq`；QSV `-preset 7 -global_quality {22,28,34}`；H.264 AMF `-quality quality -rc cqp -qp_i/-qp_p/-qp_b` 同值，H.265 AMF 无 `-qp_b`。具体数组见 `formats.rs::ALL_BACKENDS`。本机仅实测 CPU 与 QSV H.264/H.265；NVENC/AMF 因探测不可用未实跑。
- **ProRes**：`ProResProfile::ALL = Proxy, LT, 422, 422 HQ, 4444, 4444 XQ`，默认 `Hq`；`-c:v prores_ks -profile:v {proxy,lt,standard,hq,4444,4444xq} -vendor apl0 -pix_fmt {yuv422p10le|yuv444p10le}` + 可选缩放 + `-g 240`。`knob_summary_for` 对 422 家族标 `10-bit 4:2:2`；4444 家族请求 `yuv444p10le` 输入，但自带 FFmpeg 9.1 实际输出并被解码器报告为 **yuv444p12le 12-bit 4:4:4**，界面据此写 `12-bit 4:4:4`。`Quality` 在 ProRes 下不进入任何参数，只保留给 AAC/Opus（ProRes 模板实际用 PCM，不读码率）。设置 `prores_profile` 与 `quality` 分开持久化。
- **音频一次**：`AudioCodec::work_extension/work_muxer/encoder`：AAC→`audio.m4a`/mp4/`aac`（码率同旧），Opus→`audio.ogg`/ogg/`libopus`（192/128/96k），PCM→`audio.wav`/wav/`pcm_s24le`（无码率）。`audio_command_for` 不带 `-progress`，由 worker 作为受跟踪子进程运行。最终只 `-c copy`。
- **视频分段**：AV1/H.264/H.265 保持 `seg_%05d.mp4` + `-segment_format mp4`；VP9/ProRes 用 `seg_%05d.mkv` + `-segment_format matroska`。分段仍是 8 秒关键帧边界，只作装配/完整性，不用于暂停检查点。`-g 240` 保留；ProRes 帧内每帧关键帧。
- **最终装配**：`finalize_command_for(..., container)`：concat 输入、`-map 0:v:0`、有音轨才 `-map 1:a:0`、`-c copy`；仅 `Container::faststart()`（MP4/MOV）加 `-movflags +faststart`；`-f matroska` 给 MKV，`-f webm` 给 WebM，`-f mov` 给 MOV，MP4 原样。写入 `<final>.part` 后走原硬链接/不覆盖移动发布；工作根仍 `.anque-video-converter/work/<uid>`，结束时清理。
- **命名**：最终扩展名 = `template.extension()`。`begin_batch` 调 `plan_outputs_for(..., template.extension())`；worker 晚发布撞名用 `next_free_output_path_for(..., ext)`。`PART_SUFFIX` 改 `.part`。同目录强制随机后缀、原名编号 `(2)`、重启不改回原选择等规则原样。
- **锁存**：`BatchJob` 和 `BatchRun` 都有 `template: &'static OutputTemplate`、`prores_profile`；`begin_batch` 从当前选择复制，运行中/暂停时 UI 选模板只改下一批，完成/失败路径来自 worker 的 `final_path`，反馈文案用 `batch.template.container.display()`。切模板同视频编码保后端；换族清为 `preferred_backend`（已探测可用第一项）并调 `start_probing_codec`。

### 探测与界面状态

- `ConverterApp` 持有共享 `probe_tx/probe_rx`、`probe_started: Vec<VideoCodec>`、`probe_done: Vec<VideoCodec>`；每个编码族至多启动一次线程，发送 `ProbeEvent::Version`（仅启动那一次）、`Backend { key, available }`、`Done(video)`。AV1 启动时探测的旧行为改为探测**当前恢复模板的编码族**（默认 H.264）。
- `availability` 仍含全部 15 个后端，初始 Pending。`ProbeEvent::Backend` 的可用结果写入表，仅当 `b.video == self.template.video && selected_backend.is_none()` 才选它；后台结束的别族探测不能抢占。`Done(video)` 只在当前族时写加速日志、逐个列可用性并调用泛化 `log_encoder_info`。无可用时 `log_no_encoder_codec`；开始按钮检查 `codec_probe_done(video)`，没有后端用 `mb_no_encoder_msg {codec}`。
- `Action::SelectTemplate(&'static OutputTemplate)`、`Action::SetProResProfile(ProResProfile)`；持久化 `save_now` 写 `output_template`/`prores_profile`。`SettingsRecord.to_map` 与 `SavedState::from_map` 已覆盖并测试。
- 侧栏：顶部卡命中区 `template_card`，整卡可点、可聚焦、hover/cursor/focus 环；打开时下一帧才绘制浮层避免同一击选中行。右上角箭头由 `template_card_chevron_rect(card)` 固定在卡内右侧留白 16px 处，说明文字在箭头左侧留 5px，长翻译只向左扩展，不再压住卡片右边框。浮层 `egui::Area` Foreground + `Frame` `raised`/`line_strong`/radius8/popup_shadow，宽同卡；`TEMPLATE_MENU_*` 定义层级节奏：24px 分组标题在内部 12px 文本边线，32px 选项行是左右各内缩 12px 的独立胶囊，标题与选项间距 26px（标签在行左 +26px），组间额外留 6px，上方留白大于下方。标题 semibold 11px `muted`，当前组用 `accent_text`；当前行 amber tint + amber border + 前导槽内手绘 1.8px `accent_text` 勾；唯一键盘/悬停高亮用中性 `raised_hover` + `line_strong` 边框，绝不再用第二套 amber 边框，避免两个“选中”同时出现。`template_menu_highlight` 记高亮索引；Down/Up 环绕、Enter/Space 选定、Esc/Tab 或外部 press 关闭；菜单打开时卡片不再抢 Enter/Space。鼠标点击行仍发 `SelectTemplate`；只有指针本帧真实移动且悬停在行上才把高亮交给该行，指针停在某行不会阻断方向键。
- **标签与推荐（2026-12-21 用户设计返工）**：红卡不再画 `icons::arrow_right` 或把编码/封装拆成大小两段，也不再显示 `target_summary_*` 副标题。`template_choice_label(template)` 生成唯一展示文本：`template.label()`（编码 + 空格 + 封装，如 `H.264 MP4`），仅 `recommended` 项末尾追加一个空格和真实 emoji `👍`。浮层行同样只画这一个标签，右侧不再画音频编码/码率/PCM 位深；`tip_template` 文案改为只提视频编码与封装，旧的 `target_codec_desc`/`target_summary_lossy`/`target_summary_pcm` 键已删除。红卡主行统一用 `theme::font_display(26.0)`、`label_text`，中心在卡顶 +39px；右上微标签和卡内下拉箭头不变，卡高仍 68px、侧栏其余节奏不变。`theme::install_fonts` 额外加载 Windows `seguiemj.ttf`，把 `segoe_emoji` 作为 proportional/semibold/display/mono 各族的最后后备；epaint 0.38 的 `color_fonts` 已由 system-fonts 路径启用，会按彩色 COLR 位图绘制，勿把它误当作可着色的单色轮廓字。音频编码与码率能力保留在引擎和日志，不在红卡/浮层/侧栏作为设置展示。
- 侧栏高度 `sidebar_content_height` 按 `backends_for(video).count()` 与 ProRes 61px 网格动态算；编码器行仅当前族；`knob_summary_for` 为各族出摘要；ProRes 网格 ID `("seg_prores", profile.key())`，发 `SetProResProfile`。其余分辨率/文件名/并行/保存控件交互未改；两类控件下方的正常说明句已在后续返工中删除，`active` 六元组 `(template.id, backend_key, quality, prores_profile, resolution, file_name_mode)` 控制下批徽标。
- **侧栏再精简（2026-12-21 用户截图指示）**：删除分辨率轨道下的全部正常说明（Source 的「跟随源文件（保持原尺寸，不缩放）」及缩放选项的「只缩小，不放大 · 保持宽高比」）和文件名轨道下的正常说明（Original 的动态扩展名句、RandomSuffix 的「主名后加连字符和 4 位随机小写字母」）；`resolution_desc`、`file_name_desc_random_suffix`、`file_name_desc_original_ext` 三个 i18n 键删除。`log_resolution_source` 仍用于技术日志，不删。只有 `name_blocked` 时保留 12px `accent_text` 强制随机后缀警告。两段正常状态都从「底边 +6 → 画说明 → +16+14」改为「底边 +12」直接进入下一节，`sidebar_content_height` 同步按 `original_file_name_blocked()` 分支；默认布局每处净收紧18px、下游整体上移36px，警告状态仍保留说明行高度。质量轨道下的说明保持原样。编码器行新增 `Backend::speed_note()`，匹配表仅 `h264_cpu` → `Some("low speed")`；UI 用 `painter.text` 返回的实际标签矩形，在其右 8px 画 11px `faint`（不可用时 `disabled`）小字，右侧就绪状态不动。其余14个后端返回 `None`；探测、顺序、编码参数完全不受影响。
- i18n 新增输出模板/日志/ProRes 描述等键，中英日占位符一致；`tip_template` 仅描述编码与封装；`log_finalizing` 改 `{container}`，`finalizing_container` 给运行行；`log_start` 加 `{target}`；`tagline` 改中性。日志里的模板名随 `label()` 变成无箭头短语；底层 ffmpeg 日志仍如实列出实际音频参数。产品名与日志窗标题未改。

### 手动重新检测与“上次选用”标记（2026-12-21，工作区改动）

- **重新检测按钮**：位于右栏 `Acceleration / 编码加速 / エンコード支援` 标题行右侧（`Id::new("btn_redetect_encoders")`），复用通用 `button()` 的 Secondary 外观、hover/pressed/focus 环和 Enter/Space 激活，26px 高、圆角 8、semibold 11.5px 文案（`redetect_encoders`：en `Re-detect` / zh `重新检测` / ja `再検出`），前导 `Icon::Refresh` 是 `icons::refresh` 手绘的顺时针开口环形箭头。悬停提示 `tip_redetect` 说明它重新实测当前模板编码器，适合安装/更新显卡驱动之后。编码器区块标题带从 18px 文本行改为 `ACCEL_HEADER_H = 26` 的带高、`ACCEL_HEADER_GAP = 8`：标题与按钮同中心线 y+13，首行在 y+34，`sidebar_content_height` 同步（较原来共 +10px，默认窗口仍不滚动）。当当前编码族正在探测（启动、首次切到该族或手动重检）时，右侧按钮暂时让位给原来的呼吸动画文字 `probing`（“正在检测编码器…”等），不显示可重复点击的按钮；`Next batch / 下一批生效` 徽标如有，画在按钮左侧 10px 同一中线。
- **动作与真实试跑**：`Action::RedetectEncoders → redetect_backends(ctx)`。若当前族正在探测则忽略；否则把当前族所有行置 `Pending`，并清除所有其它未在探测中的编码族的可用性缓存与 `probe_started/probe_done`，已在后台探测的其它族自然完成其新一轮；当前族从 `probe_started/probe_done` 移除、记入 `manual_reprobes`，写一条 `log_redetect_encoders`（“正在重新检测编码器…”）并调用原有 `start_probing_codec(video, false)` 起新的后台线程，对每个后端重新执行 `ffmpeg::probe_backend` 的真实两帧试跑。没有改任何 ffmpeg 参数或注册表；运行中的批次仍用其启动时锁存的编码器，按钮只影响当前/下次可用结果。`manual_reprobes` 与 `probe_done` 在 `Done(video)` 移除，之后重新缓存直到下一次手动重检。
- **选择策略**：`poll_probe` 的后端结果与收尾选择抽成纯函数 `record_probe_verdict` / `settle_probe_selection`（配套 `probe_state_in` / `preferred_backend_in`）以便单测。普通首次探测保持原行为：当前族收到第一个可用后端即可自动选中，别族后台结果绝不抢占。手动重检期间 `manual_reprobes.contains(codec)` 使新到达的可用项不自动抢占（包括新出现的更快硬件）；旧的已选后端仍在 `selected_backend`，行保持琥珀底 + 呼吸环 + “检测中…”，若这次结果仍可用则一直保留。若它报告不可用，立即清掉 `selected_backend`，待 `Done(video)` 全族结束时在 `settle_probe_selection` 中落到偏好顺序第一个可用后端；一个可用都没有则为 None。用户重检中途主动点了另一个可用行仍按用户选择保留。
- **“上次选用”标记**：`output_template` 本来就被 `save_now` 持久化并由 `SavedState::from_map` 恢复（用户实际配置里保存的是 `prores-mov`，所以之前打开会看到 ProRes MOV）。现在 `SavedState.output_template_remembered` 仅在该键存在且 `template_by_id` 认可时为真；新配置、旧配置缺键、非法/未知值回落 H.264 MP4 时为假。`ConverterApp.template_from_last_session` 初始取该值；`Action::SelectTemplate` 真正换到不同模板时置假（重复点当前项不清）；关闭再打开后新保存的模板再次带上标记。红卡在主标题 `theme::font_display(26.0)` 的 `painter.text` 返回矩形右侧 8px 处画 18px 高、6px 圆角、左右内边距 6px 的小标签，文字 `template_last_used`（en `Last used` / zh `上次选用` / ja `前回使用`）用 `font_semibold(10.5)` + `label_dim`，底为 `label_text` 10% alpha、描边为 `label_text` 30% alpha 1px——属于红卡自身的奶油色材质而非琥珀；浅色实测小字对比度约 4.7:1。只当整个标签落在卡内 16px 内边距以内才绘制（284/300/420px 卡宽均容纳）。
- **i18n**：新增 `redetect_encoders`、`tip_redetect`、`log_redetect_encoders`、`template_last_used` 四键，三语占位符一致；无持久化结构新增字段（`encoder` 仍不跨重启恢复）。

### 验证记录（本机，Windows 11，自带 gyan.dev ffmpeg 9.1-essentials）

- `cargo test --offline --locked`：默认 **114 项通过**（lib 36、core 65、formats_core 12、formats_e2e 纯参数 1；二进制入口 0；另有 7 项 ignored：pause_resume 3 + formats_e2e 4）。`app::template_picker_layout_tests` 有 3 项：推荐 emoji 只跟在四个推荐模板的封装后、非推荐六项不含它；284/300/420px 不同卡宽下整个下拉箭头盒及两侧留白都在红卡内；大分类到小项有至少 24px 的明确内缩、前导勾槽不压标签、标题上方留白大于下方。`tests/formats_core.rs` 新增推荐名单与纯标签测试：恰好 `h264-mp4`/`hevc-mp4`/`av1-mp4`/`vp9-mkv` 带推荐；每个 `label()` 等于 `视频编码 + 空格 + 封装`，无 `→`/`->`，且不含 AAC/Opus/PCM/kbps；默认标签断言改为 `H.264 MP4`。后端分组测试同时断言全部 15 个后端中只有 `("h264_cpu", "low speed")` 返回速度提示；侧栏删句后默认测试仍为 114 项全部通过（36+65+12+1）。原有 AV1 逐字节参数、命名、设置、更新器、布局测试不改断言通过；仅更新了 `SettingsRecord` 字面量新增字段、`.part` 后缀断言、pause_resume 测试 Job 显式锁 AV1 模板。
- `cargo test --offline --locked --test formats_e2e -- --ignored --nocapture --test-threads=1`：
  - 10 秒 160×90 24fps 有声源（跨 8 秒分段，真实 concat 多段）走全部 10 模板 CPU 路径全部成功、全解码无错：h264-mp4/h264-mkv `h264 (High)`，hevc-mp4/hevc-mkv `hevc (Main)`，av1-* `av1 (libaom-av1)`，vp9-* `vp9 (Profile 0)`，prores-mov `prores (HQ)`；AAC/Opus/`pcm_s24le (in24)` 与容器字节 DocType（webm/matroska）逐项核对。日志样本：h264-mp4 0.4s 320884B；h264-mkv 0.5s；hevc-mp4 0.6s；hevc-mkv 0.7s；av1-mp4 4.1s；av1-mkv 3.2s；av1-webm 3.1s；vp9-webm 1.3s；vp9-mkv 1.1s；prores-mov 0.3s 4,071,187B（小分辨率合成源，实际大分辨率文件按帧内码率大幅增长）。
  - 仅视频 2 秒源：h264-mp4、vp9-webm、prores-mov 均无音频流、成功。
  - 2 秒有声源六种 ProRes：Proxy/LT/422/422 HQ 解码 `yuv422p10le` 且 profile 标记 apco/apcs/apcn/apch；4444/4444 XQ 解码 `yuv444p12le`（ap4h/ap4x）。
  - 硬件测试：`h264_nvenc`、`h264_amf`、`hevc_nvenc`、`hevc_amf`、`av1_nvenc`、`av1_amf`、`av1_qsv` 本机真实试跑不可用，按要求跳过；**`h264_qsv`（默认模板首选择）与 `hevc_qsv` 实际走完整音频+分段+装配+解码成功**。
- `cargo test --offline --locked --test pause_resume -- --ignored --nocapture --test-threads=1`：3 项全过（25.19s），AV1 暂停/继续/冻结丢弃与清理未回归。
- 历史轮次（旧箭头/音频标签，已被下方最终返工取代）：调试 GUI（隔离 `ANQUE_CONFIG`、debug exe）首轮实拍默认 H.264 → MP4；H.264 行 NVIDIA/AMD 不可用、Intel QSV 就绪并自动选中、CPU libx264 就绪；打开模板菜单见十行按用户指定顺序及音频标签；鼠标选 ProRes→MOV 见单行 prores_ks 就绪、六档网格默认 422 HQ、PCM 24-bit 与 `.mov` 文件名说明；方向键上移高亮、Enter 切到 VP9→MKV 后见 libvpx-vp9 就绪、CRF31 摘要、Opus 128 kbps、`.mkv` 说明。
- 历史轮次：模板浮层排版返工后逐张检查 1222×952 实拍：浅色中文默认与打开、浅色英文打开、深色英文关上/打开；红卡右上「输出模板」与上/下箭头完全在卡内，英文较长标签仍与主行分开。浮层中分组标题与选项标签一眼可辨：标题贴外线，选项胶囊内缩且选中带勾；浅色与深色下都只有当前行是琥珀色，方向键移到非当前行时是克制的暖中性高亮，不会误认成两个选中。实际按键 Down 七次把高亮从 H.264→MP4 移到 VP9→WebM，Enter 选定后红卡、编码器、质量摘要、Opus 128 kbps、`.webm` 说明同步更新；随后鼠标点 ProRes→MOV 仍能正常切换出 prores_ks 与六档网格。未在 1040×660 最小尺寸重新实拍（浮层内容高度 476px，按最小窗口几何仍能容纳）；未做版本升级/在线更新端到端，产品名未改。
- **最终文案/推荐返工（2026-12-21，源码最终版隔离 debug 实拍）**：去掉`编码 → 封装`连线与所有展示音频后，在 1222×952 逐张检查：浅色中文默认红卡 `H.264 MP4 👍`、打开菜单十项；浅色英文默认卡与打开菜单；鼠标点 VP9 MKV 后红卡变 `VP9 MKV 👍`、编码器切 libvpx-vp9、文件名说明 `.mkv`；再点 H.264 MKV 后红卡只写 `H.264 MKV`、无 👍；深色英文打开菜单与选中 H.264 MP4 后红卡也清晰。真实 Segoe UI Emoji 彩色字形在浅/深主题、红卡 26px 与菜单 13px 中都正常出图（非缺字方框、非单色线稿）；红卡与浮层无任何音频编码/码率/位深文案。逐项核对菜单里 👍 只出现在 H.264 MP4、H.265 MP4、AV1 MP4、VP9 MKV 后，其余六项无标记。`cargo build --release --offline --locked --features bundled` 成功（26.09s），`target/release/anque_video_converter.exe` 118,377,472 字节；未替换 `dist/` 或 `update.json`。未重跑真实编码（仅展示层与字体后备变更，编码注册/参数测试全部通过）；未在 1040×660 实拍，产品名未改。
- **侧栏删句与 `low speed`（2026-12-21，隔离 `ANQUE_CONFIG` 的最终 debug 构建，1222×952）**：用 H.264 MKV、原始分辨率、加4位字母随机后缀、并发3、浅色中文启动；实拍箭头所指两句均已消失，分辨率轨道下直接接「文件名配置」，文件名轨道下直接接「同时转换」，无空行残留；质量下「均衡 · 默认」仍在。 `CPU (libx264)` 未选中时行内显示 `CPU (libx264)  low speed`，右侧仍是「就绪」；鼠标点选后标签 semibold、整行琥珀选中，`low speed` 仍紧随标签且右侧「就绪」不重叠。切深色并切英文后选中 CPU 行显示 `CPU (libx264)  low speed` + `Ready`，完整可读；点 4K 后标题右出现 `≤ 3840 × 2160` 且轨道下仍无说明，点 Original name 后同样无说明。强制随机后缀警告分支未在 GUI 触发（需同目录未完成源），代码保留原样式与高度；产品不涉及新编码行为。`cargo build --release --offline --locked --features bundled` 成功（30.42s），`target/release/anque_video_converter.exe` 118,376,960 字节；`dist/` 与 `update.json` 仍未替换。
- **手动重新检测 + “上次选用”标记（2026-12-21，隔离 `ANQUE_CONFIG` 的 debug GUI 实拍 + 最终 release 冒烟）**：
  - 自动化：`cargo test --offline --locked` **120 项通过**（lib 42：新增 `app::probe_logic_tests` 4 项——首次探测只自动选当前族的首个可用后端；手动重检在 CPU 已选而硬件新出现时仍保留 CPU；旧选 Intel 复测失败且 NVIDIA 新可用时整轮结束后落到 NVIDIA、全硬件失败落到 CPU；绝不保留别族或仍 Pending 的后端；新增 `template_picker_layout_tests` 2 项——标签紧跟实测标题且在 284/300/420px 卡宽内不越过 16px 内边距，Acceleration 26px 带高容纳 26px 按钮且下方留 8px；core 65 含设置恢复标记；formats_core 12 含全新/旧缺键/非法值不标“上次选用”、有效保存值（包括显式 `h264-mp4`）标“上次选用”；formats_e2e 纯参数 1；7 项 ignored 未重跑）。
  - 实拍 1：浅色中文，保存 `h264-mp4` 启动 → 红卡 `H.264 MP4 👍` 后带“上次选用”小标签，`编码加速` 右侧有“重新检测”按钮，QSV 就绪并自动选中。点按钮后立刻截到按钮让位给橙色“正在检测编码器…”，四行均“检测中…”且 QSV 行仍保持琥珀底；约 1.6s 后恢复四行结果并仍选 QSV。打开日志窗：首轮 16:35:48–49，手动一轮 16:36:22 出现“正在重新检测编码器…”且 16:36:23 重新输出加速设备与四行可用性、编码参数（确认真实重跑而非只重置 UI）。再点 CPU (libx264) 选中后按“重新检测”，结束后 QSV 与 CPU 都就绪但选中的仍是 CPU，未被更快硬件抢占；日志列表行数随每次重检增加。
  - 实拍 2：打开模板菜单选 H.265 MP4 → 红卡变 `H.265 MP4 👍` 且“上次选用”消失，切到新编码族时按钮再次让位给检测状态，结束自动选 QSV；隔离配置写回 `output_template = "hevc-mp4"`。结束进程后以同一配置重开 → 红卡直接显示 `H.265 MP4 👍` + “上次选用”，QSV自动就绪，确认标记语义是“上次保存且本次尚未改选”。
  - 实拍 3：全新配置（无 `output_template`）浅色中文启动 → 回落 `H.264 MP4 👍`，**无**“上次选用”标签，按钮正常。浅色英文保存 `prores-mov` 启动 → `ProRes MOV` + `Last used`，单行 CPU (prores_ks) 就绪，点“Re-detect”截到深色下的“Checking encoders…”/“Checking…”与结束后恢复 `Ready`；切深色后 `Last used` 的奶油色填充/描边在锈红卡上克制可读。深色日文保存 `hevc-mp4` → `H.265 MP4 👍` + `前回使用`，标题右侧 `再検出` 按钮、点后截到“エンコーダーを確認中…”不与左侧“エンコード支援”重叠。三语覆盖浅/深两套主题、默认 1222×952，标签与按钮都完整不被裁切；中文浅色另在最小 1040×660（内容宽 284px 且滚动条预留）实拍同样完整。
  - 实拍 4：用 `vendor\ffmpeg\ffmpeg.exe` 在 `tmp\redetect_ui\` 生成 90s 1080p 合成片，隔离输出目录启动并真实开始转换；运行中选 CPU，标题右侧同时显示“下一批生效”徽标（距按钮 10px）与“重新检测”按钮，不重叠；底栏仍显示锁存的 Intel GPU (QSV)，页面显示该片真实完成（9s，已完成 1/1）。验证后已停止测试进程并清理 `tmp\redetect_ui\`。
  - 交付构建：`cargo build --release --offline --locked --features bundled` 首轮（加入队列文件名去加粗之前）用时 25.86s，`target\release\anque_video_converter.exe` 118,384,128 字节、SHA-256 `e5c829fd3d60c0e2d8bca7bb0b81a37de36b29e4a549839b68c95a509fe3380b`；在隔离 `LOCALAPPDATA`/`ANQUE_CONFIG` 下启动该 release 副本：解包并探测 H.265 正常，显示 `H.265 MP4 👍` + “上次选用” + “重新检测”；点击后实拍“正在检测编码器…”与四行“检测中…”，结束后恢复 QSV 就绪与选中。加入最终的文件名去加粗后重新构建（35.51s），最终产物为 **118,383,616 字节，SHA-256 `2c6e2a8c11eb81a65bcc7186610b54509e28e591a30a61eea8cb325dbbabbd1b`**。`dist/` 与 `update.json` 未动，版本仍 1.0.4，未推送/发布。
- **队列文件名去加粗（2026-12-21，同一批改动）**：`src/app_queue.rs` 的 `draw_rows`（待转换）与已完成历史绘制里 `name_font` 都由 `theme::font_semibold(13.0)` 改为常规字重 `theme::font(13.0)`，仍是 13 px、主文字色、y=14、同样省略规则与悬停完整路径提示。两个槽统一处理，行内状态词/芯片（如“待转换”“已完成”“失败”）、栏目标题、按钮、徽章等其它 semibold 元素不变。隔离 `ANQUE_CONFIG` 的 debug 实拍：浅色中文队列 5 个混合中英长文件名（含复制出的同名 320×180/1s 小片段），待转换、运行中与全部转完后的已完成历史里文件名均为常规字重，阅读更 calm 且仍与第二行路径、右侧状态明显区分；深色中文队列同样为常规字重。`cargo test --offline --locked` 仍 **120 项通过、0 失败、7 ignored**；最终 release 构建指纹见上一条。DESIGN.md 字体层级/行规格与 DEVELOPMENT 行规格同步改为 regular。

## 设置

`%APPDATA%\anque_video_converter.json`（或环境变量 `ANQUE_CONFIG` 指定的路径）保存 `output_dir`、`concurrency`、`encoder`、`quality`、`resolution`、`file_name_mode`（旧设置缺省为 `original`）、`output_template`（多格式分支新增；缺省/旧配置回落 `h264-mp4`）、`prores_profile`（新增；缺省 `422_hq`）、`language`、`theme`。写入先 `.tmp` 再改名。加载时数字钳制到合法范围，损坏或未知值回退默认；保存的输出目录必须仍存在，否则用 `%USERPROFILE%\Videos`。编码器与旧版一样不跨重启恢复，而是每次启动重新探测后自动选择第一个可用项。界面中的输出路径输入有 550 ms 防抖保存。`SavedState.output_template_remembered` 只是加载时对“该值确实来自已保存的有效模板”的判断，不写回文件；红卡的“上次选用”标记仅此次会话内有效，用户改选其它模板即消失。

## 版本清单与发布

### 静态清单 `update.json`

默认地址是 `https://raw.githubusercontent.com/tiny-andr/anque-video-converter/main/update.json`。这就是仓库根目录的一份普通 JSON，经 CDN 静态分发；客户端**从不调用** `api.github.com`、GraphQL、Releases API 或任何厂商 API。`urllib` 风格的限流与 Token 问题因此不存在。清单是唯一需要维护的版本事实来源，exe 本身不内嵌清单。

```json
{
  "schema": 1,
  "version": "1.0.4",
  "channel": "stable",
  "published_at": "2026-12-20T18:04:47Z",
  "notes": { "zh": "…", "ja": "…", "en": "…" },
  "downloads": {
    "windows-x86_64": {
      "url": "https://github.com/tiny-andr/anque-video-converter/releases/download/v1.0.4/av1_batch_converter.exe",
      "sha256": "efc9a4ffdcd117b459189e9c29198b29b5966c1e209b811ab998541e6a13d564",
      "size": 118343168
    }
  }
}
```

- `schema` 必须为整数 `1`；未知 schema、非对象根、缺字段、类型错误都拒绝。`version` 必须是严格 SemVer 2.0，不使用 `latest` 之类的浮动别名。
- `channel` 目前只接受缺省或 `"stable"`；`published_at` 是可选的短时间字符串，仅作元数据；下载项固定为 `downloads.windows-x86_64`。
- `notes.zh` / `notes.ja` / `notes.en` 为纯文本（当前清单用 `•` 项目符号分行），至少一种语言非空，每种上限 48 KiB。界面优先显示当前语言，空则回退英 → 中 → 日。不渲染 Markdown/HTML，避免清单变成可注入界面内容的载体。
- 下载 `url` 必须是无内嵌用户名/密码的 `https://`；仅回环地址（`127.0.0.0/8`、`::1`、`localhost`）为本地测试允许 `http://`。`sha256` 必须为 64 个十六进制字符，解析后统一小写；`size` 必须是 `1..=512 MiB` 的整数（当前发行约 113 MiB）。
- **比较规则：** 只有 `candidate.cmp_precedence(current) == Greater` 才提示。稳定版高于同号预发布版，预发布版按 SemVer 顺序；`+build` 元数据不改变优先级（注意 `semver::Version` 的 `Ord` 会把 build metadata 当平局裁决，所以代码显式用 `cmp_precedence`）。同版本或更旧版本从不提示，也不会“降级”。
- **获取：** 启动后在线程里发起一次 `GET`，带 `Accept: application/json`、`Cache-Control: no-cache` 与通用 `User-Agent: AnqueVideoConverter/<version> (Windows NT 10.0; x86_64)`。连接超时 8 秒、读写 20 秒、整次检查 10 秒，清单上限 256 KiB。重定向由我们手动处理（ureq 自动重定向关闭），最多 5 跳，只允许 301/302/303/307/308；每一跳重新执行传输协议校验，所以 `https → http`（测试回环除外）或 `file:` 等降级都会被拒绝。TLS 证书由 rustls + webpki 内置根验证。
- **离线是正常状态。** 检查失败不弹窗、不写日志、不阻塞转换，只在版本章悬停提示里说明“暂时无法检查更新”。没有定时轮询、没有后台常驻请求。每次启动最多一次检查。

### 标题栏、状态机与交互

- 版本号始终来自编译时 `CURRENT_VERSION = env!("CARGO_PKG_VERSION")`：标题栏 wordmark 后是 22 px 高的 mono 版本章（当前如 `v1.0.4`，`raised` 底、`line` 描边、`muted` 字）；右侧输出设置标题同步显示。原生窗口标题仍是产品名，不带版本。
- `UpdatePhase`：`Checking → Idle | Available`；用户点击后 `Available → Downloading{received,total} → Installing → Restarting`；任一步失败回到 `Available` 并保留 `UpdateFailure { stage, version, detail }`。
- 只有 `Available` 时出现可点击的琥珀色 tonal 升级胶囊（高 26 px、半圆角、`accent_tint` 底、`accent_border` 描边、`accent_text` 字、14 px 向上出托盘图标）。三种语言分别写「新版本 v… · 点击升级」「Update v… available」「新バージョン v… に更新可能」；文案包含可操作含义，不只是一个箭头。悬停/按下变亮并描琥珀边，支持 Enter/Space 和键盘焦点环，悬停说明“点击后下载、校验并安装…完成后自动重启”。
- 下载中同一胶囊变为只读的「正在下载更新 37%」/「Downloading update 37%」/「更新をダウンロード中 37%」，底边有随进度增长的 1.8 px 琥珀发丝线；百分比始终是文字，不只依赖颜色。随后显示「正在安装更新…」「正在重启新版本…」。这些进展状态 `Sense::hover`，不响应点击，避免并发重复下载。
- 点击 `Action::StartUpdate → begin_update`：若 `is_busy()`（正在转换）不启动，只在队列显示信息通知“转换进行中 / 请先完成或停止当前转换，再安装更新”。更新进行中 `begin_batch` 也拒绝开始并显示对应通知；`update_needs_poll()` 让 50 ms 画帧时钟在检查和安装期间保持事件轮询。下载/安装中点击原生关闭会被拦截并提示保持程序开启；成功启动替换进程后 `Restarting` 放行关闭。
- `spawn_check` / `spawn_install` 各在普通线程运行，channel 回传 `UpdaterEvent`；`poll_update` 每帧排空，绝不在 UI 线程做网络、哈希大文件或复制。重新检查失败时保留版本章但不显示红色错误点，保持转换器工作区安静。

### 下载、校验、替换与报告

1. **流式暂存。** `%LOCALAPPDATA%\anque-video-converter\updates\<版本>\anque_video_converter.exe`（仅缺 `LOCALAPPDATA` 时退回系统临时目录）。响应要求 200；若有 `Content-Length` 必须等于清单 `size`。最多写 64 KiB 缓冲，边读边更新 SHA-256 与进度；收到字节超过清单大小立即中止。先写同目录 `.part`，刷新并 `sync_all`。
2. **入暂存前。** 字节数必须精确等于 `size`，摘要必须等于清单 `sha256`，前两字节必须是 `MZ`。任何不符（含校验失败、非 PE、多余字节、I/O/网络错误）删除 `.part`，不留下可被当更新的半成品；已有旧的已验证暂存不被失败的新下载破坏。
3. **同目录复制再验。** `install_and_launch` 把暂存复制为程序旁的 `<exe>.update-new`，检查复制字节数和**重新从磁盘计算的 SHA-256**（不只信任刚下载的哈希或源文件）。目录不可写（如 `Program Files` 无权限）在这里失败，原 exe 未动。
4. **交换。** 旧进程可执行文件改名为 `<exe>.old-<pid>`，随后把 `.update-new` 改名为原 exe 名。第二步失败会把备份改回；任何失败把剩余文件清理并返回 `UpdateError::Install`。Windows 允许给正在运行的映射改名，旧进程继续从旧映像运行到主动退出。
5. **交接报告。** 启动新 exe：`<新 exe> --update-result <updates\installed-<to>.json>`，工作目录为程序目录。报告是 schema 1 的 `status:"success"`、`from`、`to`、`installed_at_unix`、三语 `notes`。若写报告或 `spawn` 失败：删除报告和新目标，把备份改回原名并返回错误；若连恢复改名也失败，错误详情会附带系统原因，不谎称回滚成功。
6. **新版本显示结果。** `main.rs` 只把 `--update-result` 后的参数当报告，其他参数仍按旧行为当视频/文件夹/list 路径。新进程 `ConverterApp::new` 调 `take_update_report`：路径必须先 `canonicalize` 且位于本用户 updates 目录之内，否则忽略（外来 `--update-result` 不能诱导删除任意文件）；还要 `to == CURRENT_VERSION`。解析后立即删除报告，所以结果只显示一次。
7. **清理。** 安装线程在启动尝试后删除自己的暂存文件与版本子目录；新进程启动时在线程中重试删除同目录下名字严格为 `<exe>.old-<纯数字PID>` 的普通文件，最多 20 次 × 250 ms，以等待旧进程完全退出。它不碰其他文件名或其他目录。
8. **通道事件。** `Progress{received,total}`、`Installing{version}`、`Installed{version,report_path}`、`Failed{stage,version,error}`。收到 `Installed` 后旧 UI 进入 `Restarting` 并发送 `ViewportCommand::Close`；新进程是独立进程，因此旧进程退出不会杀掉新窗口。

### 结果与失败弹窗

- 成功：居中 456 px 宽 `egui::Window`（不透明、可键盘 Escape/Enter 关闭）。标题「升级完成 / Update installed / アップグレード完了」；绿色 `success_tint` 圆底 + 描边圆 + `icons::check`；等宽 mono 版本路线 `v1.0.2 → v1.0.3`；正文说明新版本已安装并启动。下方本地化「更新说明 / Release notes」标题，`well` 底、`line` 描边、圆角 10 的内容框里是可滚动的纯文本 notes，最高 286 px，超出滚动而不撑爆最小窗口。底部右对齐单一琥珀主按钮「开始使用 / Get started / 使い始める」。
- 失败：480 px 宽；珊瑚 `danger_tint` 圆底 + `icons::alert`；标题「升级未完成 / Update not installed / アップグレード未完了」；正文明确“未能安装 v{目标}，当前版本 v{当前} 未受影响，可以继续使用或重试”。阶段小标题区分「下载或校验失败」与「安装或启动失败」，其下 `well` 圆角框显示技术细节（mono 11 px，可滚动）。SHA-256 不匹配格式化为 `SHA-256 checksum mismatch`、`expected: 64hex`、`actual: 64hex` 三行各一摘要，64 字符不再被折成三截。底部右侧主操作「重试升级 / Try again」重新走完整下载+校验，次操作「关闭 / Close」；Escape 只关闭，不意外重试。
- 两个弹窗沿用既有 palette 与 egui Window 阴影（浮动窗口是设计系统唯一允许阴影的层）；按钮行用固定 36 px 高度的 `allocate_ui_with_layout`，不留下多余空白。英文浅色失败态与中文深色成功态均实际截图检查；较长三语 notes 在中文框内正常换行。

### 发布流程（维护者）

1. **改一处版本号。** 编辑 `Cargo.toml` 的 `version`；`cargo check`/构建会同步 `Cargo.lock`、Windows 资源、标题栏、升级比较基准。`build.bat` 会自动从 `Cargo.toml` 读取版本号，同时写入安装器文件名和版本资源，不需要在脚本里另改版本。
2. **测试与打包。** `cargo test --offline` 全绿后运行 `build.bat`（或等价 `cargo build --release --offline --locked --features bundled`），得到 `dist\anque_video_converter.exe`，并在最后一步用 Inno Setup 6 生成 `dist\AnqueVideoConverter-Setup-<版本>.exe`。`build.bat` 按 `ISCC` 环境变量、`PATH`、`%USERPROFILE%\InnoSetup6\` 和常见安装目录寻找 `ISCC.exe`；找不到或编译失败会直接报错退出。安装器脚本在 `installer\anque-video-converter.iss`，按当前用户安装到 `%LOCALAPPDATA%\Programs\Anque Video Converter`（不弹 UAC，程序目录可写，应用内自动更新可继续替换 exe），带开始菜单快捷方式、可选桌面快捷方式、卸载项和三份许可说明；主程序与许可说明同时留在 `dist\`。
3. **先上传不可变资产。** 每次发版上传两个文件：`dist\anque_video_converter.exe` 发布到清单 `downloads.windows-x86_64.url` 指定的静态地址，给应用内自动更新使用；`dist\AnqueVideoConverter-Setup-<版本>.exe` 也给新用户下载。安装器里的 exe 与原始 exe 是同一个构建产物；安装器用户以后仍由应用内更新下载原始 exe 并原地替换。当前清单使用 GitHub Releases 的普通下载 URL（v1.0.5 起使用 `github.com/.../releases/download/v1.0.5/anque_video_converter.exe`；v1.0.4 既有资产仍是旧文件名 `av1_batch_converter.exe`），它是 CDN 静态文件而非 API；也可替换成任意 HTTPS 静态主机、对象存储或自建 nginx。上传动作由维护者手工或发布流水线完成，运行中的应用只做 GET。
4. **再更新清单。** 用**最终要分发的那一个 exe（原始 `dist\anque_video_converter.exe`，不是安装器）** 计算 `sha256` 与 `size`，填写新的 SemVer、`published_at` 和三语面向用户的 notes。PowerShell 7：`(Get-FileHash dist\anque_video_converter.exe -Algorithm SHA256).Hash.ToLower()` 与 `(Get-Item dist\anque_video_converter.exe).Length`；或 Python `hashlib.sha256(...).hexdigest()`。资产地址建议带版本号且不复用；覆盖同名 release asset 会导致已缓存旧长度/哈希的客户端校验失败。
5. **顺序与回滚。** 先让资产可下载，再提交/推送 `update.json` 到默认分支；清单最后生效。若出错，把清单恢复到上一个可用版本即可停止向旧客户端提示新版本（已升级到更高 SemVer 的客户端不会被“降级”）。raw CDN 可能缓存数分钟；应用发送 `no-cache`，但发布后仍应预留传播时间，不把刚推送的清单当作立即可见。
6. **不要改已发布版本的清单语义。** notes 可以按新版本追加，旧客户端看到的应是当前最新版的说明；用户从任意较旧版本直接升到最新版时显示的是最新版的 notes，而不是逐版本累积路径。

当前 `update.json` 随 v1.0.5 发布（2026-12-22）：`main` 已推送，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.0.5> 为 Latest（非 draft、非 prerelease）。本次包含产品与仓库改名、多格式输出模板、手动重新检测编码器、新版 README 截图和标准 Windows 安装器。Release 资产包含 `AnqueVideoConverter-Setup-1.0.5.exe`（33,346,009 字节，SHA-256 `a89d8793ffc9d41f863fb8d52ef28bc0f29ff7fb0f71514c0c58604506266902`）、`anque_video_converter.exe`（118,383,616 字节，SHA-256 `4c4a79ccf861094bd9160027fbdc0bcb221bb84aa281733de92f4862677fff1b`）及三份许可说明。`cargo test --offline --locked` 120 项通过、7 项忽略；`update.json` 指向原始 exe，其大小与摘要须与 Release 资产和清单一致。

v1.0.4 发布记录（2026-12-21，历史）：附注标签 `v1.0.4` 指向提交 `8f35c73`，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.0.4> 已发布为 Latest（非 draft、非 prerelease）。按「先资产、后清单」顺序，先上传并核对四个资产，再把新清单推到 `main`。GitHub API 读回 exe 为 118,343,168 字节、SHA-256 `efc9a4ffdcd117b459189e9c29198b29b5966c1e209b811ab998541e6a13d564`，与本地发行产物和清单逐一一致，下载地址返回 HTTP 200；`FFmpeg-LICENSE.txt`、`FFmpeg-README.txt`、`LICENSE.txt` 也随 Release 附带。默认 raw 清单已实际读回 HTTP 200、`version = "1.0.4"`、`size = 118343168`；其他 CDN 节点仍可能缓存旧版数分钟。1.0.4 自己看到的是同版本，不提示升级，旧版客户端会在后续启动检查时发现 1.0.4。本次没有实际从公网用旧版客户端点击升级；1.0.3 首发时的本机回环升级验证保留在下方历史记录中。

### 自建镜像、调试与测试入口

- 运行时覆盖：`ANQUE_UPDATE_URL=https://updates.example.com/anque-video-converter/update.json`（只影响该进程，不写入用户设置）。空字符串无效回退默认。
- 编译期默认值：构建环境设置 `ANQUE_UPDATE_MANIFEST_URL=https://updates.example.com/update.json`，`option_env!` 会把它编译进自定义发行版；优先级 `ANQUE_UPDATE_URL` > 编译期 > 仓库默认。清单内下载 URL 可指向另一 HTTPS 域，TLS 与每一跳校验仍适用。
- 本地端到端：用 Python `http.server` 只监听 `127.0.0.1` 提供清单与 exe，给旧版本二进制设置运行时 `ANQUE_UPDATE_URL=http://127.0.0.1:<port>/update.json`，并把 `LOCALAPPDATA`、`ANQUE_CONFIG` 指向 `tmp` 隔离目录，真实点击标题栏徽标，让旧进程下载→校验→改名→启动新 exe。`ANQUE_UPDATE_URL` 的纯 HTTP 仅因回环地址被接受，非回环主机必须 HTTPS。
- `cargo test --offline` 的更新器测试完全自包含：Rust `TcpListener` 绑定 `127.0.0.1:0`，不访问公网、不改真实 `%LOCALAPPDATA%`/`%APPDATA%`。覆盖清单 schema/SemVer/notes 回退、HTTP 200/302/404/500、拒绝降级重定向与循环、超大清单、流式进度、错误哈希/大小/非 MZ、安全重定向、安装前再哈希、替换与报告、启动失败回滚、外来报告路径不删除等。

## 界面实现要点

- 整个窗口是自绘的：根 `Ui::max_rect` 划分 62 px 顶栏、344 px 右侧设置栏、底栏 88 px。颜色全部来自 `theme::Palette`，不直接散落十六进制值。
- 字体来自 Windows 自带文件：Segoe UI / Segoe UI Semibold、可变 Bahnschrift（620/540 字重）、Cascadia Mono 或 Consolas；中日文用 Microsoft YaHei UI 或 Yu Gothic UI 并按语言排优先。缺字体时跳过，不 panic。所有界面字体经 `theme::interface_tweak` 统一启用横纵双向 grid-fit 的 TrueType hinting，并关闭 `symmetric_rendering`；egui 0.38 默认值会保留 ClearType 时代的对称加粗与横向不拟合，在 100% DPI 的灰度解析抗锯齿下显得笔画发胀、边缘发毛。egui 只做灰度覆盖抗锯齿，不支持 ClearType 子像素渲染。
- 队列标题和底部主按钮（开始转换 / 停止）用常规字重：`theme::font(16.0)` 与 `theme::font(15.0)`，靠字号、位置与颜色建立层级。两行文字共用同一右边界 `row_text_width`，在 184 px 状态列左侧 8 px 处止步并省略，绝不延伸到运行中百分比、ETA 或进度条下方。
- 左栏自绘为上下两个独立圆角槽：上方 **待转换队列**（`draw_rows`），下方细章节条 + **已完成** 列表（`draw_completed_header` / `draw_completed_rows`）。行高统一 `ROW_H = 46.0`：36 px 圆角 9 徽章在左 16 px，文件名用常规字重 `theme::font(13.0)` 在 y=14（待转换与已完成两个槽一致，不用 semibold；状态芯片和栏目标题仍保持 semibold），目标/输出行 11.5 px 在 y=32，行内状态列宽 184 px；运行中百分比 Bahnschrift 15.5 px、ETA 11 px、4 px 进度轨在 y=30。两个 `ScrollArea` 内都把 `item_spacing.y` 置 0，否则全局 6 px 间距会把行距从 46 撑到 52；尾部 `add_space(6)` 计入期望高度。已完成章节条高 28 px、标题 semibold 13.5、清空按钮高 26；空历史占位条高 40 px。
- 高度不是固定对半：`split_troughs(region_h, queue_len, completed_empty, completed_desired)` 是纯函数并有单元测试。待转换队列先拿够自己行数需要的高度，剩余归它；待转换为空且历史非空时，只保留至少约 128 px 给呼叫按钮（`draw_empty_state` 在高度 <248 时用无插画的紧凑版），其余都给已完成，因此 12 项跑完后能看到 9 行以上的历史。两表都溢出时待转换保留优先份额，已完成至少保留 30% 且尽量不少于两行；各自滚动。失败行展开时 `completed_desired_height` 按实际排版高度增加槽高，若超出上限则在已完成槽内滚动。
- 控件状态包含 hover、pressed、disabled 与键盘焦点环；列表、工具栏与设置项支持 Enter/Space 激活。状态不只靠颜色且用词如实：就绪/不可用/检测中是文字；待转换为中性空环，运行中为琥珀百分比与进度条，成功为绿勾 +「已完成」，失败为警告 +「失败」。已完成行只有 hover 高亮与状态徽章/右键菜单，不进入待转换的多选、删除或键盘导航索引。待转换行的「清空队列」与已完成章节的「清空已完成」是两个独立动作。
- 侧栏在矮窗口内滚动，出现滚动条时自动预留右侧 16 px 槽位；滚动内容使用 ScrollArea 自己的裁剪画笔，所以不会画到顶栏或底栏上。日志抽屉滚动到最新行时顶部有 10 px 渐隐，避免截断文字生硬。
- 保存的浅色主题会在启动后事件循环就绪时重新下发 `ViewportCommand::SetTheme`，原生标题栏也会变浅。Windows 控制台窗口通过 `CREATE_NO_WINDOW` 隐藏。

## 验证记录（2026-12-20，Windows 11；1.0.4 见下方首条）

- **1.0.4 版本提升与发行构建（2026-12-21）：** `Cargo.toml` / `Cargo.lock` 更新为 1.0.4，`build.bat` 提示与更新器当前版本断言同步；`cargo test --offline --locked` **98 项通过**，编译器无警告。`cargo build --release --offline --locked --features bundled` 用时 **25.22 秒**成功，生成并暂存 `target\release\anque_video_converter.exe` / `dist\anque_video_converter.exe`：**118,343,168 字节，SHA-256 `efc9a4ffdcd117b459189e9c29198b29b5966c1e209b811ab998541e6a13d564`**，PowerShell 读回两者 `FileVersion = ProductVersion = 1.0.4`。`dist\` 同时带 MIT、FFmpeg GPLv3 许可与构建说明；`update.json` 的三语说明、大小、哈希与版本已按同一个最终 exe 填写。随后已发布 GitHub Release v1.0.4 并推送 `main`，远端资产大小与 SHA-256 读回一致，默认 raw 清单已生效；未重新启动该 release 做界面或公网在线更新端到端验收。冻结引擎的真实编码测试结果见上方「暂停机制实测」。
- 最终代码 `cargo test --offline`：**76 个测试全部通过**（库内单元测试 22：命名 2 + 发布路径 3 + 更新器 17；集成测试 `tests/core.rs` 54），编译器无警告。更新器测试真实走回环 TCP/HTTP 与磁盘哈希/改名，包含失败回滚，不以 mock 代替文件系统操作。
- 在开发机上真实试跑：NVIDIA NVENC 与 AMD AMF 不可用（本机没有对应可用硬件/驱动），Intel QSV 可用并被自动选中，捆绑的 gyan.dev essentials 不含 libsvtav1 故 SVT 不可用，CPU libaom AV1 可用。其他 GPU 厂商的编码参数由单元测试逐字节核对，未在对应硬件上实跑。
- 用真实素材 `alpha.mkv`、`bravo.mov`、`charlie.mp4`、`delta.webm` 验证了成功批次、CPU libaom 的真实中途百分比与 ETA、运行中切换到高档显示“下一批生效”、Intel QSV + 高档 + 720P 实际产出 1280×720 AV1/AAC MP4。
- 用故意损坏的 `broken.mkv` 验证失败行、就地展开的 ffmpeg 报错、自动打开日志与“部分完成”摘要；验证 Stop 后看不到残留 `.av1part` 或 ffmpeg 进程，取消行回到排队中。修正了失败项被算作已完成工作导致整体进度/ETA 虚高的问题：现在完成度与 ETA 只计算未失败文件。
- 浅色与深色、中/日/英、1040×660 最小窗口都实际截图检查；最小高度下侧栏可以滚动到底部，内容被正确裁剪，并且不会绘制到标题栏或底栏之上。英文并行标签改为 `Parallel [− 2 +] files`。对照实际主题色计算 WCAG 对比度后，又微调了深/浅两套主题的 `faint` 与 `disabled` 文字色，使小号三级信息、日志暗行、占位提示与不可用编码器文字也达到 4.5:1；具体数值见 DESIGN.md 的 Measured contrast。
- **界面细节修正（发布后的工作区改动，尚未发版）：** 字体 hinting 改为上述 FreeType 风格 `Smooth` 目标；队列标题（现为 `待转换队列 / Pending queue / 変換待ちキュー`）与主按钮（开始转换 / 停止）改为常规字重；队列路径与输出名在运行中的状态列前省略。该阶段 `cargo test --offline` 为 77 个测试（库内单元测试 23，含 `app::row_layout_tests::long_paths_stop_before_the_status_column`；集成测试 54）。隔离配置下实拍浅色/深色中文空闲与运行中、浅色日文/英文、1040×660 最小窗口双任务并行运行；实测运行中路径行最右墨迹 x=632，进度条起点 x=647（15 px 间隙）；真实点击开始转换完成一段 libaom 编码并核对完成行。
- **待转换队列 / 已完成双列表 + 紧凑布局（2026-12-20 工作区改动，尚未发版）：** 状态词改为待转换（中性空环）/ 运行中（琥珀百分比）/ 已完成（绿勾）/ 失败（珊瑚警告），完成与失败立即离开待转换队列进入已完成历史；Start 只提交 `queue`。`cargo test --offline` **81 个测试全部通过**（库内单元测试 27：新增/扩展 `app::row_layout_tests` 共 5 项——长路径在 184 px 状态列前省略、默认窗口至少 10 行待转换、空队列时已完成接管空闲高度、短待转换队列不挤占历史、双满列表无空隙且待转换优先；集成测试 54），编译器无警告。隔离 `ANQUE_CONFIG` 与 `tmp/ui_check/out` 下用真实 GUI 点击验证：① 仅 alpha 一项，点击开始转换后运行中行显示 0% + 正在测速… + 琥珀进度轨，约 2.3 秒完成并出现在已完成；再次点击开始，输出 mtime 不变、没有新批次；② 不清空任何列表，通过「添加文件」再次加入 bravo.mkv，混合态为待转换队列 1 行 bravo（待转换）+ 已完成 1 行 alpha（已完成），点击开始只转换 bravo，最终输出 `alpha.av1.mp4` 与 `bravo.mp4`，alpha mtime 不变；③ 12 个小视频、并发 2：空闲时待转换槽可见 11 整行 + 第 12 行一部分；中途同屏 8 行待转换（2 行琥珀运行中 + 6 行待转换）与 4 行已完成全部完整可见，共 12 行；全部完成后已完成槽显示 9 整行 + 第 10 行一部分；输出 12 个 mp4 全部产出；④ 损坏的 broken.mkv 与三个正常文件：失败立即进入已完成以红色失败显示，统计「共 4 项 · 失败 1 项」，点击失败徽章原地展开 ffmpeg 报错，右键失败行弹出菜单首项为「重试转换」，点击后该行以「待转换」回到待转换队列，已完成降为 3 个成功项；⑤ 真实点击停止：任务恢复为待转换、无残留输出，再次开始成功产出；⑥ 深/浅主题与中/日/英界面截图检查；⑦ 最小 1040×660：12 行待转换空闲可见 8 整行 + 第 9 行极少部分，运行中同屏可见 6 整行待转换 + 第 7 行大部分与 2 整行已完成，日志打开且含失败时待转换空态切为无插画紧凑呼叫条，已完成仍可显示 2 整行 + 第 3 行大部分并滚动。真实截图保存在 git 忽略的 `tmp/ui_check/shots/`。随后 `cargo build --release --offline --locked --features bundled` 成功（24.74 s），新可执行文件已暂存为 `dist\anque_video_converter.exe`：**118,263,296 字节，SHA-256 `1893B04D5E50552B7FE397F5DF60643E5E67853B4B11EB6AD5AC3B347A9083B3`**，资源版本仍为 `1.0.3`。在隔离 `LOCALAPPDATA` / `ANQUE_CONFIG` 下启动该 dist 副本，首次解包内嵌 `runtime\ffmpeg-110590976.exe`，真实转换 alpha.mp4 与 bravo.mkv 产出 `alpha.av1.mp4`（171,563 字节）与 `bravo.mp4`，两行都进入已完成，截图 `tmp/ui_check/shots/release_02_done.png`。版本号未提升，`update.json` 未改（仍是 1.0.3 首发资产的清单），发布前需另行更新。
- **待转换行第二行改为直接显示源文件路径（2026-12-20 工作区改动，尚未发版）：** 待转换与运行中的行不再显示「源目录 → 计划输出文件名」，而是以 11.5 px 常规字重 muted 墨色直接显示该任务的源文件完整路径（如 `H:\Project\anque-video-converter\tmp\ui_check\media_cn\测试视频.mp4`）；空间足够时完整显示，超长时仅中间省略以保留盘符与文件名，悬停显示完整路径。已完成列表仍显示实际成片位置（成功）或该次尝试的计划目的地（失败）；`planned` 继续在批量开始时锁存并供失败记录显示。`cargo test --offline --locked` **81 个测试全部通过**（27 单元 + 54 集成），无警告。随后 `cargo build --release --offline --locked --features bundled` 成功（23.18 s），重新暂存 `dist\anque_video_converter.exe`：**118,262,272 字节，SHA-256 `9c8c4210e401121cd8b97ef514d122a9031080680c14f205ae3512b1815486e3`**，资源版本 `1.0.3`。在隔离 `LOCALAPPDATA` / `ANQUE_CONFIG` 下启动该 dist 副本实测：① 深色中文空闲态两条待转换行第二行分别为完整的 `...\tmp\ui_check\media\alpha.mp4` 与 `...\media\bravo.mkv`（截图 `tmp/ui_check/shots/release_01_idle.png`）；真实转换后输出 `alpha.av1.mp4`（171,563 字节）与 `bravo.mp4`（3,823 字节），已完成列表仍显示输出位置（截图 `tmp/ui_check/shots/release_02_done.png`）；② 浅色中文单个含中文文件名的 `测试视频.mp4` 待转换行完整显示源路径，无箭头、无计划输出名（截图 `tmp/ui_check/shots/path_label_pending_zh_light.png`）。版本号未提升，`update.json` 仍为 1.0.3 首发资产清单，未提交。
- 以下为 1.0.3 首次发布时的原始记录：
- 最终 `cargo build --release --offline --locked --features bundled` 生成 `target/release/anque_video_converter.exe`，打包到 `dist\anque_video_converter.exe`：**118,241,280 字节，SHA-256 `99ee880382f757cea853f859c492dab95a61cc596065630f2be1e4ba162bc91a`**，PowerShell 读取版本资源 `FileVersion = ProductVersion = 1.0.3`。发行版在隔离的空 `LOCALAPPDATA` 中解包内嵌 ffmpeg 为 `runtime\ffmpeg-110590976.exe`，探测 Intel QSV / libaom 可用，并真实转换 3 个合成视频（输出为 AV1 + AAC MP4，用时约 2 秒）。
- **真实自动更新端到端（本机静态镜像，2026-12-20）：** 为验证“旧版一键升到最终打包版”，在测试期间临时把 `Cargo.toml` 改成 `1.0.2` 构建了同一套最终代码的旧版本夹具（资源版本读回 1.0.2），恢复 `Cargo.toml`/`Cargo.lock` 为 1.0.3 后重新构建最终发行版。Python 静态服务器只绑定 `127.0.0.1:8765`，`GET /update.json` 返回把下载 URL 改写到本机镜像的清单，`GET /files/anque_video_converter.exe` 限速约 13 MB/s 流式发送 **118,241,280 字节**，实际用时 **9.09 秒**。旧 `v1.0.2` 以独立沙箱 `LOCALAPPDATA`/`ANQUE_CONFIG` 启动，标题栏显示 `v1.0.2` 并出现琥珀色“新版本 v1.0.3 · 点击升级”；悬停提示完整；单击后先截到“正在下载更新 24%”，随后旧进程退出、新进程从安装后的原路径启动，版本资源与标题栏均为 `1.0.3`。安装目录只剩一个 exe，其字节数/SHA-256 与清单**完全一致**；`updates` 下暂存与报告、目录中 `.old-<pid>` 备份全部清理；新进程显示“升级完成”、`v1.0.2 → v1.0.3`、四条本地化 Release notes 和“开始使用”。点击按钮关闭后是干净工作区；随后正常重启不再出现结果弹窗。
- **校验失败与重试实测：** 同一旧夹具面对 `/bad-checksum.json`（大小正确、`sha256` 全零）下载完毕 9.09 秒后弹出英文浅色“Update not installed”，明确写当前 `v1.0.2` 未变，细节为 expected 全零 / actual 真实摘要各占一行。安装目录中的原 exe 与旧夹具**逐字节相同**，是 `1.0.2`，没有 `.update-new`、`.old-*` 或暂存 exe；点击“Try again”确实重新发起 `GET /files/...` 并再次显示“Downloading update 21%”。另外单测直接验证启动失败时二进制从备份恢复、报告删除，以及旁路副本哈希与清单不符时绝不调用启动。
- **验证边界：** 未持有代码签名证书，未做 Authenticode；更新包真实性由清单的 HTTPS/TLS 信任链与其中 SHA-256 保证，镜像/构建机被攻陷不在防护范围内。未在公网实际下载，也未测试 UAC 提权（受保护安装目录按设计失败并保留旧版）；仅在本机 Windows 11、同一用户目录、Intel QSV 环境实跑。

## 截图与图标的来源

`docs/screenshot-{dark,light}-{en,zh,ja}.png` 全部是 **1.0.3 最终打包 release** 在 Windows 11 桌面上的真实窗口捕获（2026-12-20）。每次运行传入 `tmp\media` 中三个由 ffmpeg 现组合成的测试视频（`alpha.mkv`、`charlie.mp4`、`delta.webm`，源文件合计 4.3 MB）；编码器为自动选中的 Intel QSV、中档、原始分辨率、并发 2，点击“开始转换”后等待真实产出 `alpha.mp4`、`charlie.av1.mp4`、`delta.mp4`（3 个文件全部完成，用时 2 秒）再截取。六张图分别在同一完成会话中切换深/浅主题与中/日/英界面；标题栏和右侧设置栏都显示 `v1.0.3`。原始捕获为 CUA 的 2048×1425 WebP，经 Pillow 仅解码并 RGB 另存为 PNG，未修图、未调色、未拼接、未添加界面外元素。截图中的 `D:\Project\anque-video-converter\tmp\...` 是本机构建路径；临时素材、输出和脚本都在 git 忽略的 `tmp/` 中，不随仓库分发。旧版截图已全部替换。

`assets/app.ico` 与 `assets/app-icon.png` 由 `tools/make_icon.py` 按 `src/main.rs::make_icon()` 的同一几何和配色渲染，输出琥珀色圆角底、深色胶片格、向右的播放三角与两侧齿孔；属于代码生成的矢量标记，不是外部素材。