# AV1 Batch Converter

[English](README.md) | **简体中文** | [日本語](README.ja.md)

一个专注把视频批量转成 AV1 的 Windows 桌面应用。1.0.3 版用 **Rust + egui** 原生重写，以「队列 + 输出设置」工作区取代了旧的 tkinter 界面，为长时间挂机转码而设计。

![AV1 Batch Converter 深色主题](docs/screenshot-dark-zh.png)

## 能做什么

- **真正的转换队列。** 可以添加文件、添加文件夹、把文件/文件夹/`list.txt` 拖进窗口，或用命令行传入路径。每一行直接显示源文件、计划输出名和当前状态。
- **输出设置集中在一栏。** 目标格式、编码加速设备、质量档位、输出分辨率、并行数量和保存位置都在右侧面板里。
- **诚实的编码器检测。** 启动时用内置 ffmpeg 真实试跑 NVIDIA NVENC、AMD AMF、Intel QSV、CPU SVT-AV1 和 CPU libaom AV1。跑不起来的编码器明确置灰，第一个可用的会自动选中。
- **三档质量。** 高 / 中 / 低只调整编码器的质量旋钮，中档是原来的默认值。当前实际使用的编码参数始终能在设置栏与日志里读到。
- **四档输出分辨率。** 原始保持源尺寸；4K、1080P、720P 只缩小不放大，保持宽高比，宽高取偶数。
- **并行转换。** 一次可同时处理 1–16 个文件。每个正在编码的文件都有自己的百分比、平滑剩余时间估计和进度条。
- **批量进度尺。** 底栏显示批次整体进度、开始时锁定的参数、已用时间和大号的预计剩余时间。点 **停止** 会立即结束当前批次。
- **错误就地展开。** 失败的文件会变成红色行，点 **失败** 即可在原地查看 ffmpeg 的报错；日志抽屉也会在失败后自动打开，可复制、清空或隐藏。
- **顺手的工作区操作。** Ctrl/Shift 多选、Ctrl+A 全选、Delete 移除、方向键/Home/End 导航、右键菜单、双击定位源文件，以及点击已完成行的 **完成** 在资源管理器中显示输出文件。
- **三种语言、两套主题。** 简体中文 / 日本語 / English，暖色暗房深色主题为主，可切换到浅色。首次启动语言跟随 Windows，之后记住你的选择。
- **版本号与一键升级。** 标题栏品牌名旁始终显示当前版本。启动时只在后台读取静态版本清单；发现更新时显示「新版本 v… · 点击升级」，点击即下载、校验并安装，自动重启后弹出升级结果和当前语言的 Release notes。失败时当前版本保持不变，可以重试。

## 运行要求

- Windows 10 或 11（x86_64）。
- 打包后的发行版不需要另装 ffmpeg：它已经嵌入 `av1_batch_converter.exe`。
- 想用硬件加速，需要 ffmpeg 能驱动的显卡与驱动；AV1 硬件编码要求较新的显卡（例如 RTX 40 系、RX 7000 系、Intel Arc 或更新）。如果没有可用的硬件编码器，ffmpeg 里带有的 CPU AV1 编码器会作为后备。

ffmpeg 的查找顺序：应用旁边的 `ffmpeg\ffmpeg.exe` → 内嵌副本 → 开发时的 vendor 目录 → `PATH` 上的 `ffmpeg.exe`。内嵌副本首次运行时解包到 `%LOCALAPPDATA%\av1-batch-converter\runtime\`。

## 输出与安全

默认输出到 `%USERPROFILE%\Videos`。在右侧 **保存到** 直接输入或选择其他目录，改动会被记住。原文件永远不会被改名、修改或删除。

| 源文件 | 输出文件名 |
| --- | --- |
| 非 `.mp4`（`.mkv`、`.mov`、`.webm` 等） | `<原名>.mp4` |
| 本身就是 `.mp4` | `<原名>.av1.mp4` |
| 目标名已存在 | `<原名> (2).mp4`，之后 `(3)`…… |

- 每次编码先写到同目录的 `<最终文件名>.av1part` 临时文件。只有完整编码成功的文件才会发布为正名，而且发布永远不会覆盖已有文件。
- 失败或按下 **停止** 会清理半成品；被停止和仍在排队的条目回到 **排队中**。
- 按下 **开始转换** 时设置会锁定为这一批的快照。运行中仍可切换编码器、质量或分辨率，侧栏会标注 **下一批生效**；正在跑的批次保持原参数。
- 固定媒体参数：AV1 视频、AAC 128 kbps 音频、带 faststart 的 MP4 容器。旧版保存的设置文件仍从 `%APPDATA%\av1_batch_converter.json` 读取。

## 版本号与在线更新

标题栏品牌名右侧始终显示当前版本（例如 `v1.0.3`），右侧 **输出设置** 标题也同步显示。应用启动后在后台读取静态版本清单；发现更高的语义化版本时，标题栏出现琥珀色提示 **新版本 v1.0.4 · 点击升级**。点击后依次显示下载百分比、安装与重启，完成时新版本弹出 **升级完成**、版本变化与当前语言的 Release notes；失败则弹出原因与技术细节，并可重试。

- **只读静态清单，不走 GitHub API。** 默认请求 `https://raw.githubusercontent.com/tiny-andr/av1-batch-converter/main/update.json`：它是仓库根目录的普通 JSON 文件，由静态 CDN 提供，没有 API 限流、不需要 Token，也没有账号。清单格式、发布步骤与自建镜像见 [DEVELOPMENT.md](DEVELOPMENT.md#版本清单与发布)。运行时可用 `AV1BC_UPDATE_URL` 指向另一份清单；自定义构建时设置 `AV1BC_UPDATE_MANIFEST_URL` 可替换默认地址。
- **校验后才安装。** 下载流式写入 `%LOCALAPPDATA%\av1-batch-converter\updates\`，核对清单声明的字节数、SHA-256 与 Windows PE 头。复制到程序同目录后再次计算哈希；随后把正在运行的 exe 改名为备份、把新版本放到原路径，重新启动新版本并传入一次性结果报告。成功后旧进程退出，备份和暂存文件被清理；启动失败会恢复原文件并删除报告。再次正常启动不会重复弹出结果。
- **不打断转码。** 批量转换进行中点击升级只会提示先结束当前转换；更新进行中也不会开始新的转换。下载只接受 HTTPS（纯 HTTP 回环地址仅用于本机测试），重定向逐跳检查且不会降级到明文 HTTP。
- **权限与隐私。** 当前用户需要对程序所在目录有写权限；若装在受保护目录（如 `Program Files`），安装会失败并保持当前版本不变。更新请求只带通用 `User-Agent`，不发送设置、文件名或设备标识，没有上传、遥测、账号或付费点。

## 键盘与鼠标

| 操作 | 方法 |
| --- | --- |
| 添加视频 | **添加文件**、拖放，或命令行传入文件/文件夹 |
| 添加整个文件夹 | **添加文件夹**，或直接拖入文件夹（递归查找支持的视频） |
| 载入列表 | **载入 list.txt** 或拖入 `.txt`；每行一个路径，支持相对路径和 `#` 注释 |
| 选择行 | 单击选中；Ctrl+单击切换；Shift+单击连选；Ctrl+A 全选 |
| 移动 / 移除 | 方向键、Home/End；空闲时按 Delete 移除选中；空格切换焦点行 |
| 行右键菜单 | 从列表移除 / 在文件夹中显示 / 复制路径 / 清空列表 / 打开输出文件夹 |
| 查看成片 | 点击已完成行的 **完成**，或右键 → **查看输出文件** |
| 查看报错 | 点击红色行的 **失败**，展开或收起 ffmpeg 的原始错误 |

## 从源码构建

需要较新的 Rust 工具链（stable，1.85+；本版用 1.100 开发）、MSVC C++ 生成工具，以及仅用于获取 ffmpeg 的 Python 3。

```bat
python vendor\fetch_ffmpeg.py
cargo run --release --features bundled
```

- `--features bundled` 会把 `vendor\ffmpeg\ffmpeg.exe` 嵌进可执行文件。获取脚本下载固定版本并校验 SHA-256。
- 不带该特性的 `cargo run`（调试）或 `cargo build --release` 生成较小的程序：开发时使用校验过的 vendor 二进制，运行时也可找 exe 旁边的 `ffmpeg\` 或 `PATH`。
- `build.bat` 会获取 ffmpeg、以 `bundled` 构建，并把 `dist\av1_batch_converter.exe` 与许可说明整理到 `dist\`。
- `cargo test --offline` 运行单元与集成测试（核心 ffmpeg 参数、命名、进度解析、设置、i18n、不覆盖已有文件的发布路径，以及更新器的静态清单、流式下载、校验、原子替换、回滚与结果报告）。

Rust 模块划分、设计说明与验证记录见 [DEVELOPMENT.md](DEVELOPMENT.md)。

## 更多截图

以下均为打包后的 release 版本真实转换三个视频后的界面截图。

| 深色 | 浅色 |
| --- | --- |
| ![深色 · 中文](docs/screenshot-dark-zh.png) | ![浅色 · 中文](docs/screenshot-light-zh.png) |
| ![深色 · 日本語](docs/screenshot-dark-ja.png) | ![浅色 · 日本語](docs/screenshot-light-ja.png) |
| ![深色 · English](docs/screenshot-dark-en.png) | ![浅色 · English](docs/screenshot-light-en.png) |

## 许可证

[MIT](LICENSE)。内置的 ffmpeg 是 **GPLv3**（© FFmpeg developers），会嵌入打包后的 exe；`build.bat` 会把它的许可证与构建说明放在 exe 旁边。