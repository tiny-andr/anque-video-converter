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

## 多格式输出实现

模板/后端矩阵、探测与界面状态、手动重新检测与“上次选用”、真实编码验证见 [docs/formats.md](docs/formats.md)。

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

当前 `update.json` 随 v1.1.0 发布（2026-12-23）：`main` 已推送，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.1.0> 为 Latest（非 draft、非 prerelease）。本次包含帧精确剪辑与软字幕、仅复制视频流的高速分离导出、目标大小编码、有序合并、硬字幕统一样式、任务队列与设置、成功通知、字体与界面缩放、资源管理器右键打开。`cargo test --offline --locked` 全绿（库 177、主程序 4、CLI 5、核心集成 69，其余既有可选端到端项忽略）；`build.bat` 使用 `--features bundled` 完成发行构建和 Inno Setup 编译。Release 资产包含 `AnqueVideoConverter-Setup-1.1.0.exe`（67,131,565 字节，SHA-256 `004926a823f63745de04cb5b581230d326b25a282f440b65755c033c82c98f26`）、`anque_video_converter.exe`（119,304,704 字节，SHA-256 `083df4328b5a9d79ff9ad224a9fb9f76d7b342e0675e7323afaa0c56ded76650`）及三份许可说明。`update.json` 指向原始 exe，其大小与摘要与 Release 资产和清单一致。原始 exe 不含新增的 `libmpv-2.dll`，新安装包会把它放到程序旁；v1.0.5 已有安装通过应用内更新只替换 exe，若要使用剪辑预览，需再运行 v1.1.0 安装包或手动放置与 `vendor/libmpv` 相同的 DLL。

v1.0.5 发布记录（2026-12-21，历史）：`main` 已推送，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.0.5> 发布时曾为 Latest（非 draft、非 prerelease）。本次包含产品与仓库改名、多格式输出模板、手动重新检测编码器、新版 README 截图和标准 Windows 安装器。Release 资产包含 `AnqueVideoConverter-Setup-1.0.5.exe`（33,346,009 字节，SHA-256 `a89d8793ffc9d41f863fb8d52ef28bc0f29ff7fb0f71514c0c58604506266902`）、`anque_video_converter.exe`（118,383,616 字节，SHA-256 `4c4a79ccf861094bd9160027fbdc0bcb221bb84aa281733de92f4862677fff1b`）及三份许可说明。`cargo test --offline --locked` 120 项通过、7 项忽略；`update.json` 指向原始 exe，其大小与摘要须与 Release 资产和清单一致。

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

## 验证记录

当前基线：`cargo test --offline --locked` 120 项通过、7 项 ignored。逐版本构建、截图、真实更新端到端与失败回滚记录见 [docs/verification-log.md](docs/verification-log.md)。

- **验证边界**：未持有代码签名证书，未做 Authenticode；更新包真实性由清单的 HTTPS/TLS 信任链与其中 SHA-256 保证，镜像/构建机被攻陷不在防护范围内。未在公网实际下载，也未测试 UAC 提权（受保护安装目录按设计失败并保留旧版）。

## 截图与图标的来源

`docs/screenshot-{dark,light}-{en,zh,ja}.png` 全部是 **1.0.3 最终打包 release** 在 Windows 11 桌面上的真实窗口捕获（2026-12-20）。每次运行传入 `tmp\media` 中三个由 ffmpeg 现组合成的测试视频（`alpha.mkv`、`charlie.mp4`、`delta.webm`，源文件合计 4.3 MB）；编码器为自动选中的 Intel QSV、中档、原始分辨率、并发 2，点击“开始转换”后等待真实产出 `alpha.mp4`、`charlie.av1.mp4`、`delta.mp4`（3 个文件全部完成，用时 2 秒）再截取。六张图分别在同一完成会话中切换深/浅主题与中/日/英界面；标题栏和右侧设置栏都显示 `v1.0.3`。原始捕获为 CUA 的 2048×1425 WebP，经 Pillow 仅解码并 RGB 另存为 PNG，未修图、未调色、未拼接、未添加界面外元素。截图中的 `D:\Project\anque-video-converter\tmp\...` 是本机构建路径；临时素材、输出和脚本都在 git 忽略的 `tmp/` 中，不随仓库分发。旧版截图已全部替换。

`assets/app.ico` 与 `assets/app-icon.png` 由 `tools/make_icon.py` 按 `src/main.rs::make_icon()` 的同一几何和配色渲染，输出琥珀色圆角底、深色胶片格、向右的播放三角与两侧齿孔；属于代码生成的矢量标记，不是外部素材。