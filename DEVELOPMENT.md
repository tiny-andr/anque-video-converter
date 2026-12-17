# 开发笔记（作者自用，中文）

> 这是作者本机的工程笔记：实现细节、踩过的坑、验证脚本、打包流程。
> 面向使用者的说明见 [README.md](README.md) / [README.zh-CN.md](README.zh-CN.md) / [README.ja.md](README.ja.md)。
> 文中出现的绝对路径都是作者机器上的位置。

---

用来解决 Windows 拖拽文件到 bat 脚本时的命令行长限制问题。

## 为什么直接拖 200 个文件到 bat 上会失败

拖拽文件到 `.bat` 或 `.exe` 上时，Windows 会把所有文件路径拼成一条命令行，例如：

```
"av1 nvenc.bat" "C:\path\to\file1.mp4" "C:\path\to\file2.mp4" ...
```

Windows 命令行总长度限制是 **8191 字符**。200 个文件只要平均路径超过约 40 字符就会爆表。

**这个限制跟用什么语言写程序无关。** 直接拖拽文件到 exe 上，exe 收到的仍然是命令行参数，仍然受 8191 字符限制。

## 规避方法

这个程序改为用以下方式获取文件列表，绕开命令行限制：

- **拖一个文件夹**：程序自动遍历文件夹内所有视频
- **用「Add Files」按钮选择文件**：Windows 文件对话框可多选，不受命令行限制
- **拖一个 `list.txt`**：把文件路径写进 txt，程序读取

## 使用方法

### 1. 直接运行

双击 `av1_batch_converter.exe`：

- 点 **Add Folder** 选一个文件夹
- 或点 **Add Files** 多选文件
- 或直接把文件/文件夹**拖到列表区域**
- 点 **Start Conversion** 开始转换
- 可设置 **Max concurrent** 并行数量（默认 1）

### 并行转换

界面右下角的 **Max concurrent** 控制同时运行几个 ffmpeg：

- 填 `1`：串行，跟原来 bat 一样，一个转完再转下一个
- 填 `3` 或 `5`：同时跑 3/5 个 ffmpeg，适合磁盘和 GPU 吃得住的情况
- 不建议超过 CPU 核心数或显存能承受的范围

### 隐藏 ffmpeg 黑窗

点击 **Start Conversion** 后，ffmpeg 不会再弹出黑色命令行窗口，所有进度只显示在软件界面里。

### 2. 拖文件夹到 exe 上

直接把一个**文件夹**拖到 `av1_batch_converter.exe` 上，程序启动后会自动加载文件夹里的视频。

> 注意：拖的是**文件夹**，不是单个文件。拖单个文件仍然受命令行限制。

### 3. 用 list.txt

新建一个 `list.txt`，每行写一个视频完整路径：

```
D:\videos\a.mp4
D:\videos\b.mp4
E:\media\c.mkv
```

把 `list.txt` 拖到 exe 上，程序会读取列表。

## 加速设备选择

界面右下角的 **Encoder** 下拉框可以选择用哪个设备编码。程序启动时会**逐个试跑编码器**来判断可用性，而不是只看装了哪块显卡。

### 为什么必须试跑

"有 Intel 核显" ≠ "能用 QSV 编 AV1"：

- Intel 核显里**只有 Arc 独显和 Meteor Lake 及更新的核显**才支持 AV1 编码。
  本机的 UHD 770（i7-12700）就只支持 AV1 **解码**，试跑报 `Error creating a MFX session: -9`。
- AMD 侧如果没装驱动运行时（`amfrt64.dll` 缺失），表现和"没有 AMD 显卡"一模一样。
- NVIDIA 需要 GTX 40 系及更新的 NVENC 才支持 AV1 编码。

### 设备优先级

启动时按以下顺序取第一个可用的作为默认值：

```
NVIDIA GPU (NVENC) → AMD GPU (AMF) → Intel iGPU (QSV) → CPU (SVT-AV1)
```

不可用的设备在下拉框里**显示为灰色且点不动**（点击会响铃提示，不会改变选择）。

### 各设备的编码参数（1.0.2 起：质量档位 高 / 中 / 低）

| 设备 | 编码器 | 高 | 中（原参数，默认） | 低 |
| --- | --- | --- | --- | --- |
| NVIDIA | `av1_nvenc` | `-preset p7 -rc vbr -cq 22 -b:v 0 -tune hq` | `-preset p7 -rc vbr -cq 28 -b:v 0 -tune hq` | `-preset p7 -rc vbr -cq 34 -b:v 0 -tune hq` |
| AMD | `av1_amf` | `-quality quality -rc cqp -qp_i 22 -qp_p 22` | `-quality quality -rc cqp -qp_i 28 -qp_p 28` | `-quality quality -rc cqp -qp_i 34 -qp_p 34` |
| Intel | `av1_qsv` | `-preset 7 -global_quality 22` | `-preset 7 -global_quality 28` | `-preset 7 -global_quality 34` |
| CPU | `libsvtav1` | `-preset 6 -crf 24` | `-preset 6 -crf 30` | `-preset 6 -crf 36` |
| CPU（自带 ffmpeg 实际可用的分支） | `libaom-av1` | `-cpu-used 6 -crf 24` | `-cpu-used 6 -crf 30` | `-cpu-used 6 -crf 36` |

公共参数（所有设备一致）：`-g 240 -movflags +faststart -c:a aac -b:a 128k`

- 档位只动质量旋钮（CQ / QP / global_quality / CRF），速度 preset 不变。每档相差 6 个刻度：
  硬件三条分支 22 / 28 / 34，CPU 的 CRF 24 / 30 / 36。中档与此前版本逐字节一致，旧配置升级后行为不变。
- cq / qp / global_quality / CRF 的刻度**互不等价**，不要跨编码器直接换算数值。
- 参数在 `ENCODER_BACKENDS` 的 `args`（中档）和 `quality_args`（高 / 低），由 `build_ffmpeg_args()` 组装。

### 输出分辨率（独立于质量档位）

下拉框：跟随源文件（默认）/ 4K / 1080P / 720P。内部键 `source` / `2160p` / `1080p` / `720p`。

- `source`：不添加任何滤镜，参数与旧版完全相同。
- 其余三档是上限盒（3840x2160 / 1920x1080 / 1280x720）：等比缩放到盒内、长宽保持偶数、不放大。
  4K 的 4096x2160 宽银幕会变成 3840x2026，竖屏 2160x3840 降 1080P 会变成 608x1080，小于目标的源保持原样。
- 追加在编码器参数后的 `-vf`（`scale_filter()` 生成）：

  ```
  -vf scale=w='min(1920,iw)':h='min(1080,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos
  ```

- 分辨率与质量各自独立，`build_ffmpeg_args(backend, quality, resolution)` 组合两者；默认参数调用输出与旧版一致。
- 二者都持久化到配置的 `quality` / `resolution`，每次 Start 时快照给本批，转换中切换只影响下一批。

### 启动去白屏（1.0.2）

- 现象：`TkinterDnD.Tk()` 后根窗口先以默认白色画布上屏，主题和控件尚未画完，同步的编码器探测又占着主循环，用户会看到一整块白窗再跳成正常界面。
- `build_gui()` 创建根窗口后立刻 `attributes("-alpha", 0.0)`：窗口保持 mapped（几何与 `_window_dpi` 行为不变）但完全透明。透明态下完成 `ConverterGUI`（主题、控件、初始文件、编码器探测），再由 `_reveal_when_painted()` 调 `update_idletasks()` / `update()` 完成首次绘制并执行排队的 `after(0, _sync_dpi)`（必要时按真实显示器 DPI 重建），最后才恢复 `-alpha 1.0`。初始化抛异常时恢复透明度并销毁根窗口，不留下透明幽灵。
- 验证：打包 exe 连续启动 5 次，`GetLayeredWindowAttributes` 从首次可见到显现全程 `alpha=0`；变为 `255` 的瞬间三个客户区背景采样点已是暗色主题的 `(26,26,26)` / `(32,32,32)`，包括 150% 缩放显示器；没有白色或亮色过渡帧。代价是显现前要等解包与探测完成（实测约 4–6 秒），到可用的总耗时不变。

**CPU 编码（SVT-AV1）比 GPU 慢一到两个数量级**，只在没有可用 GPU 编码器时作为保底，选中时日志里会提示。

### 在本机实测的结果

| 设备 | 状态 | 原因 |
| --- | --- | --- |
| NVIDIA GPU (NVENC) | ✅ 可用 | RTX 4070 Ti SUPER |
| AMD GPU (AMF) | ❌ 不可用 | 无 AMD 显卡（`amfrt64.dll` 缺失） |
| Intel iGPU (QSV) | ❌ 不可用 | UHD 770 不支持 AV1 编码（`MFX session: -9`） |
| CPU (SVT-AV1) | ✅ 可用 | SVT-AV1 v4.2.0 |

> AMD 和 Intel 两条分支**无法在本机实测**（没有对应硬件），参数按 ffmpeg 官方选项书写。
> 如果你换到那两种机器上发现报错，把 ffmpeg 的错误原文发出来即可调整。

## 画质：不是无损，是完整的有损重编码

`-c:v av1_nvenc` 会把每一帧重新编码一遍，**不是换容器、不是改后缀**。画质必然下降，程序还会删掉原文件，所以**不可逆**。

### cq 28 到底是什么水平（实测）

`-cq` 的量表是 **0~63**（0 = 交给编码器自动），28 正好在正中间 —— 单看刻度是"中等"。
但刻度不等于画质，实测（ffmpeg 9.0 + RTX 4070 Ti SUPER，1080p 真实拍摄素材 5 秒，源为 4.6 Mbps H.264）：

| `-cq` | 体积（源 2.87 MB） | PSNR | SSIM | VMAF | 评价 |
| --- | --- | --- | --- | --- | --- |
| 16 | 25.6 MB（源 892%） | 49.07 | 0.9947 | **97.71** | 过度，体积反而比源大 9 倍 |
| 20 | 17.6 MB（613%） | 47.82 | 0.9933 | 97.39 | 极高品质 |
| 24 | 11.7 MB（409%） | 46.42 | 0.9912 | 96.91 | 高品质 |
| **28** | **7.9 MB（274%）** | **44.87** | **0.9880** | **96.18** | **肉眼基本看不出损失**（当前设置） |
| 32 | 5.2 MB（182%） | 43.07 | 0.9828 | 95.09 | 很好，继续省体积 |
| 36 | 3.5 MB（122%） | 41.17 | 0.9745 | 93.59 | 优秀线边缘，仔细看能发现 |
| 44 | 1.5 MB（53%） | 37.40 | 0.9445 | 88.44 | 明显有损 |

VMAF 参考：93+ 优秀（肉眼难以分辨），80+ 良好，<80 能看出问题。

结论：**干净素材下 cq 28 已经算高品质**（VMAF 96），往上加到 20 只能换回 1.5 分 VMAF，体积却翻一倍多，不划算。

### ⚠️ 但片源复杂度的影响远超 cq 数字

同一台机器、同样 cq 28，换成**高噪声素材**（全画面随机噪点，模拟夜景/高 ISO）：

| 片源 | VMAF |
| --- | --- |
| 干净的真实拍摄素材 | **96.18** |
| 全画面噪声的合成片源 | **74.0** |

差了 22 分。原因是随机噪声不可压缩，编码器只能抹掉它，而"抹掉噪声"本身就是画质损失。

所以：**夜景、高 ISO、老 DV 录像这类噪点多的片子，cq 28 会明显掉到"看出涂抹"的水平**，建议这类素材降到 20~24。

> 测试方法备注：用 `lavfi` 合成片源加 `noise` 滤镜测编码器会得出**过于悲观**的结论 —— 随机噪声会把 PSNR 锁死在噪声功率对应的下限，cq 16 和 cq 44 测出来只差 0.16 dB（体积却差 12 倍），完全失真。测画质必须用真实素材。

### 什么会保留、什么会丢（均已实测）

| 项目 | 结果 |
| --- | --- |
| 10bit 位深 | ✅ 保留（`yuv420p10le` 未被降到 8bit） |
| HDR10 | ✅ 完整保留：bt2020nc + smpte2084 + mastering display + content light level 全部写入 |
| **多条音轨** | ⚠️ **只留第一条**，第二条静默丢弃（实测 2 条音轨 → 输出只剩 1 条） |
| **字幕** | ⚠️ **全部丢弃**（实测 srt 字幕流消失） |
| 音频 | 强制转 AAC 128k，源为无损/高码率时会二次降质 |

丢失音轨和字幕的根因：命令里没有 `-map`，ffmpeg 默认对每种流类型只选一路最好的，且 mp4 不收图形字幕。

### 想少损失一点

`FFMPEG_ARGS`（源码第 35 行）可以调：

- 画质优先：`-cq` 从 `28` 降到 `20`~`24`（数值越小质量越高，体积越大）
- 音效优先：`-b:a` 从 `128k` 提到 `192k`/`256k`
- 要保留全部音轨：加 `-map 0:v -map 0:a`
- 要保留文本字幕：加 `-map 0:s? -c:s mov_text`（图形字幕 PGS/DVDSUB 无法进 mp4，只能丢弃）

## 依赖

- **ffmpeg 自带在 exe 内部**（1.0.1 起），用户不需要装任何东西。查找顺序与理由见下面「内置 ffmpeg」
- 想用硬件加速需要一块 ffmpeg 能驱动的显卡：NVIDIA（`av1_nvenc`）、AMD（`av1_amf`）、
  Intel（`av1_qsv`）任一即可；都没有则回退到 CPU。AV1 编码本身要求较新的卡
- 界面外观依赖 `pywinstyles`（可选，缺失时自动降级为系统默认外观）
- 拖放依赖 `tkinterdnd2`

## 内置 ffmpeg（1.0.1）

以前 README 写的是"自己准备好 ffmpeg 放进 PATH"。1.0.1 把它塞进了 exe 里。

### 解析顺序

`_ffmpeg_candidates()` 依次让步进，第一个存在的即胜出：

| 顺序 | 位置 | source 值 |
| --- | --- | --- |
| 1 | exe 同目录下的 `ffmpeg\ffmpeg.exe` | `beside` |
| 2 | `sys._MEIPASS\ffmpeg\ffmpeg.exe`（onefile 解包目录） | `bundled` |
| 3 | 同目录下 `vendor\ffmpeg\ffmpeg.exe`（源码运行） | `vendor` |
| 4 | `shutil.which("ffmpeg")` | `path` |
| 5 | 都没有 | `missing`（此时 `FFMPEG_CMD` 是裸的 `"ffmpeg"`） |

**自带的那份故意排在 `PATH` 前面。** 机器上全局装的 ffmpeg 很容易被忘掉，
"我这台机器上能跑"比一个可预测的默认值更难排查。用户想覆盖时把一份完整版 ffmpeg 放到
exe 旁边的 `ffmpeg\` 目录里即可，无需配置。

启动时 `_log_ffmpeg_source()` 会把实际来源和版本写进日志前两行，同时 `probe_backend` 和
`_convert_one` 都改用 `FFMPEG_CMD`（以前是硬编码的 `"ffmpeg"`）。

### 为什么用 gyan.dev 的 essentials 构建

- gyan.dev essentials 9.0.1：`ffmpeg.exe` 98.1 MB（zip 35.8 MB / 7z 24.3 MB）
- 确认可用的 AV1 编码器：`av1_nvenc` / `av1_amf` / `av1_qsv` / `av1_mf` / `av1_d3d12va` /
  `av1_vaapi` / `libaom-av1`
- **没有 `libsvtav1`，也没有 `librav1e`** —— 只有完整版（full build）才有 SVT-AV1。
  essentials 里软件 AV1 编码器就 `libaom-av1` 一个
- 许可：`--enable-gpl --enable-version3` → **GPLv3**（没有 `--enable-nonfree`，可以再分发）
- 本程序不与 ffmpeg 链接，只把它当独立进程启动，所以程序本身保持 MIT

所以 CPU 编码器有两个后端，按优先级排：`cpu`（`libsvtav1`）在前、`cpu_aom`（`libaom-av1`）在后。
SVT-AV1 快得多，有就用它；自带构建里它永远不可用，于是自然落到 libaom。
下拉框里 `CPU (SVT-AV1)` 会一直置灰，这是**正确**表现，不是 bug。

### 为什么选「塞进 exe」而不是「分发一个 ZIP」

实测数据（本机、SSD）：

| 指标 | 1.0.0（13.2 MB） | 1.0.1（48.5 MB） |
| --- | --- | --- |
| 出窗口耗时 | 1.51 s | 2.02 s（首次 3.82 s） |
| `_MEI` 目录出现 | 0.05 s | 0.02 s |
| ffmpeg.exe 解包完成 | — | 0.85 s |
| 5 个后端串行探测合计 | 0.70 s | 0.70 s |

**代价只有约 0.5 秒**（首次会多花一两秒，因为杀软要扫这个新二进制）。原因是 98 MB 的
exe 解到 `%TEMP%` 只要 0.35~0.85 秒，而探测本身一直是 0.70 秒。
这个数字是实测出来的，不用凭直觉猜"onefile 会很慢"——一开始我也以为会慢很多。

### 体积账

onefile 用 zlib 压缩存档，`ffmpeg.exe` 102,856,192 → 37,508,450 字节，所以最终 exe 48.5 MB，
不是 98 MB。`.gitignore` 忽略 `vendor/ffmpeg/`，二进制永不入库，靠 `vendor/fetch_ffmpeg.py`
拉取并用 SHA-256 校验；spec 开头会检查它存在，缺了就直接报错中止，
避免悄悄产出一个没带 ffmpeg 的 exe。

### GPLv3 合规

`vendor/ffmpeg/` 里同时放了 gyan 的 `LICENSE` 和 `README-ffmpeg.txt`，spec 把三个文件一起
打进 exe 的 `ffmpeg\` 目录，**许可信息随 exe 一起分发，所以三份 README 只需各自一句话点明
"内置的 ffmpeg 是 GPLv3"**（用户把 README 删减成这个体量，详细的许可/源码说明只留在这里）。
gyan 的 README 里带着对应的源码指针：`https://github.com/FFmpeg/FFmpeg/commit/bf1b838f2a`。

## 源码

`av1_batch_converter.pyw` 是 Python 源码，使用 tkinter 做界面。版本号在文件顶部的 `APP_VERSION`，
打包时由 `version_info.txt` 写进 exe 的版本资源（右键属性可见）。

## 外观

Windows 11 风格外观，通过 `pywinstyles` 调用 DWM 实现，不是控件自绘：

- 标题栏跟随明暗主题（`DWMWA_USE_IMMERSIVE_DARK_MODE`）
- ttk 使用 `clam` 主题并整体重新配色
- 强调色自动读取系统 accent color，读不到时回退到 Fluent 蓝 `#0078d4`
- 开启 per-monitor DPI 感知，避免在 150% 缩放的副屏上发虚

**主题切换按钮**在窗口右上角，26×26 的图标：

- 暗色时显示太阳（点了变亮），亮色时显示月亮（点了变暗）
- 鼠标悬浮显示「切换主题」提示，延迟 450ms 出现
- 切换会连同标题栏、ttk 控件、列表框、日志框一起换色
- 图标是 Canvas 现画的，没有图片依赖，打包不受影响

**主题不会持久化**，每次启动用文件顶部的 `DEFAULT_THEME`。

### HiDPI 缩放（4K 屏上文字一律很小的问题）

原来的做法只在启动时调一次 `tk scaling`，结果把窗口拖到 150% 的 4K 副屏上文字依然很小。原因有两条，缺一不可：

1. **Tk 只在进程启动时按主显示器读一次 DPI**，之后就算窗口换到别的显示器也不会重读。本机主屏是 2K@100%，副屏是 4K@150%，所以 Tk 一直按 100% 排版。
2. **`tk scaling` 改不动已经建好的字体**。Tk 在字体创建那一刻就把"点"换算成"像素"缓存下来了，之后改 scaling 只影响新建的字体。所以光调 scaling 没用，点数字号的字体必须重建。

`GetDpiForWindow(hwnd)` 是唯一会随窗口所在显示器实时变化的接口（100% 屏返回 96、150% 屏返回 144、竖屏返回 96），Tk 不认它，所以自己轮询。

改法：

- 顶部定义一组**以 96 DPI 为基准的设计尺寸**：`WINDOW_SIZE`、`MIN_SIZE`、`ICON_SIZE`、`PAD`、`GAP` 和字号表 `FONT_BODY` / `FONT_TITLE` / `FONT_ICON` / `FONT_MONO`。
- 所有尺寸走 `sc(px)`（乘缩放比后取整），所有字体走 `font_px(spec)`：
  ```python
  def font_px(spec, weight=None):
      family, points = spec[0], spec[1]
      size = -max(6, int(round(points * DPI_REFERENCE / 72.0 * _dpi_scale)))
      return (family, size, weight) if weight else (family, size)
  ```
  **负数字号 = 像素字号**，这是关键：只有像素字号会被重新应用，点数字号不认新的 scaling。
- `_poll_monitor_dpi` 每 700ms 比一次 `GetDpiForWindow`，差值 ≥ 1 就重排。
- 重排走 `_rescale_ui()`：销毁 `self.frame` → **重新 `apply_window_theme()`（必须，见下）** → `_build_ui()` → 恢复状态。

三个坑：

- **`_rescale_ui` 里必须先重新 `apply_window_theme()`**。不重新应用的话，ttk 的 style 还是旧的一套，字体和 padding 全都停在原来的尺寸 —— 只重建控件是没用的，ttk 控件的样式来自 style，不是来自控件本身。
- **`withdraw()` 过的窗口不认 `geometry()` 尺寸变更**。窗口没映射时改 geometry，读回来还是老值。验证时只能用「拦截 `geometry` 调用、断言请求的尺寸」这种办法（见 `tests/manual/dpi_check.py`）。
- 拖到另一个显示器时窗口尺寸也要跟着放大：按新旧缩放比换算当前尺寸，并同步 `minsize`。

### 语言切换（中 / 日 / 英）

**语言切换按钮**紧挨着主题按钮的左边，同样是 26×26 的 Canvas 图标，显示当前语言：

| 当前语言 | 图标文字 |
| --- | --- |
| 中文 | 中 |
| 日本語 | 日 |
| English | EN |

- **启动时跟随系统语言**：读 `GetUserDefaultUILanguage()`，取低 10 位主语言 ID，`0x04` → 中文、`0x11` → 日文、其余一律英文
- 点击按 `中文 → 日文 → 英文 → 中文` 循环，鼠标悬浮显示「切换语言」提示
- 切换会立即重写**标题、全部按钮、标签、拖放提示、日志框标题、状态栏**
- **切换主题和语言都不写日志**（日志只记和转码有关的事），所以日志里那几行编码参数不会被反复切换刷掉
- **状态栏文字跟着语言走**：状态不是存字符串，而是存翻译键 + 参数（`_set_status(key, **kwargs)`），切语言时按新语言重新渲染一遍，所以「处理中 3/10」会变成「Processing 3/10」而不是留着上一种语言
- **主题/语言两个 tooltip 的文字都是可调用的**（`lambda: self._t(...)`），不是启动时固定的字符串 —— 否则切完语言提示文字还是旧的

三语的字符串集中在文件顶部的 `STRINGS` 字典里，键名一一对应，缺键自动回退英文：

```python
STRINGS = {"en": {...}, "zh": {...}, "ja": {...}}
LANGUAGES = ["zh", "ja", "en"]          # 点击循环顺序
LANG_LABELS = {"zh": "中", "ja": "日", "en": "EN"}   # 按钮图标
```

新增一个界面字符串时，**三个语言字典都要加**，用 `self._t("key", arg=...)` 取值。

> 日文和中文的「停止」都是 `停止`，所以三语唯一性检测里这一项要豁免 —— 那是正常的，
> 不是漏翻。

### 日志里的编码参数

程序启动探测完设备后，会把当前的编码器与质量参数打进日志：

```
加速设备: NVIDIA GPU (NVENC)
  NVIDIA GPU (NVENC)     可用
  AMD GPU (AMF)          不可用
  Intel iGPU (QSV)       不可用
  CPU (SVT-AV1)          可用
  编码器    : av1_nvenc
  质量参数  : -preset p7 -rc vbr -cq 28 -b:v 0 -tune hq
  公共参数  : -g 240 -movflags +faststart -c:a aac -b:a 128k
```

**切换加速器会重新打印这三行**（`_on_encoder_selected` → `_log_encoder_info`），所以日志里
能直接看出每个任务实际用的是哪套参数：

```
已切换编码器为 CPU (SVT-AV1)
  编码器    : libsvtav1
  质量参数  : -preset 6 -crf 30
  公共参数  : -g 240 -movflags +faststart -c:a aac -b:a 128k
```

三行标签也是翻译过的（`编码器` / `エンコーダー` / `encoder`），参数本身是 ffmpeg 选项，不翻译，
所以**换语言不会让已写进日志的内容变样**，只有新写的行用新语言。

可调开关都在文件顶部：

| 常量 | 作用 |
| --- | --- |
| `DEFAULT_THEME` | 启动时的主题，`dark` / `light` |
| `ENABLE_PER_MONITOR_DPI` | 关掉则退回系统默认 DPI 行为 |
| `DARK` / `LIGHT` | 两套配色，键名一一对应 |

亮色下 `surface` 是纯白 `#ffffff`、`bg` 是 `#f3f3f3`（Win11 Mica 亮色底），
按钮的按下/禁用/悬停色也在同一字典里（`pressed` / `disabled_bg` / `active_border`），
改配色只需要动这两个字典。

已知限制：日志框不能用 `scrolledtext.ScrolledText`，它自带的是原生 `tk.Scrollbar`，
Windows 用系统主题绘制、不理会 Tk 配色，深色下会露出一条白条。现已改为 `tk.Text` + `ttk.Scrollbar`。

第二个深色主题的坑：**`ttk.Combobox` 必须单独配色**。它是 readonly 状态，文字画在
`fieldbackground` 上，而 clam 主题的默认 field 是白色 —— 配上浅色文字就是"白底白字"，
看起来像一个空白方块。除了 `st.configure("TCombobox")` / `st.map("TCombobox")`，
下拉列表本身（Tcl 内部创建的 Listbox）还得用 `tk.call` 直接设置背景色，因为 ttk 样式管不到它。

## 重新打包

源码与打包配置归档在：`E:\workbuddy\shell\av1_converter\`

- **先确认 `vendor/ffmpeg/ffmpeg.exe` 在**（缺了就 `python vendor\fetch_ffmpeg.py` 拉一份并校验 SHA-256）
- 双击 `build.bat` 一键重新生成 `dist/av1_batch_converter.exe`
- 依赖专用 venv：`C:\Users\Administrator\.workbuddy\binaries\python\envs\av1_converter_sys`
  （需安装 `pyinstaller`、`tkinterdnd2`、`pywinstyles`，tkdnd 资源由 spec 的 datas 打包进去）
- 产物生成后手动替换 `C:\Users\Administrator\Documents\shell\av1_batch_converter.exe`
- 打包时间约 26 秒（含压缩 98 MB 的 ffmpeg）

开发期脚本按用途分区，不再散在仓库根，也不再以 `_` 前缀混在源码旁边：

- `tests/manual/`：手工或无头 GUI 验证，直接加载当前源码；文件名不以 `test` 开头，不会被 unittest 自动发现。从仓库根用 `python tests/manual/<脚本名>.py` 运行。
- `tools/dev/`：文档截图生成与字形排查工具，从仓库根用 `python tools/dev/<脚本名>.py` 运行。
- 它们输出的截图、临时工作目录、临时配置一律写到仓库根的 `tmp/`（已忽略，可随时清）；`.gitignore` 不再用根目录 `_shot_*.png` 这类通配符，根上再出现截图会直接显示为未追踪。

当前保留的自检脚本（都不真正转换视频）：

| 脚本 | 验证对象 | 产物 |
| --- | --- | --- |
| `tests/manual/screenshot_check.py` | 源码版外观：逐个控件采样颜色 + 模拟悬浮验证 tooltip + 点击主题按钮再采样 | `tmp/_shot_dark_initial.png` / `tmp/_shot_tooltip.png` / `tmp/_shot_dark_toggled.png` |
| `tests/manual/enc_check.py` | 设备检测与下拉框：探测结果、默认选择、置灰颜色、**模拟真实点击验证灰色项点不动** | `tmp/_shot_dropdown.png` |
| `tests/manual/enc_shots.py` | 布局：宽窗口 / 最小窗口 / 亮色三种状态截图 + 控件是否溢出 | `tmp/_shot_enc_wide.png` / `tmp/_shot_enc_narrow.png` / `tmp/_shot_enc_light.png` |
| `tests/manual/i18n_check.py` | 源码版三语：三语下逐个控件取文字、三语唯一性、语言按钮在主题按钮左侧、编码参数是否写进日志、切换加速器是否重打 | `tmp/_shot_i18n_lang_zh.png` / `_lang_ja.png` / `_lang_en.png` / `_encoder_switched.png` / `_narrow.png` |
| `tests/manual/i18n_layout.py` | 三语 × 三档窗口尺寸（900 / 700 / 620 宽）下控件是否溢出或被裁 | 无（纯文本报告） |
| `tests/manual/quiet_toggle_check.py` | **不占屏幕**的验证：窗口 `withdraw()` 后直接调方法切主题/语言 ×N，断言日志一行没长、按钮确实生效、死字符串已清空 | 无（纯文本报告） |
| `tests/manual/dpi_check.py` | DPI 缩放：窗口 `withdraw()` 后依次按 96 / 144 / 96 驱动 `apply_dpi_scaling`，断言正文字体、标题字体、图标、按钮 padding、窗口尺寸都跟着变，且状态（文件列表/并发/日志/编码器选择）在重建后保留 | 无（纯文本报告） |
| `tests/manual/gui_flow_check.py` | 无头走真 GUI 对象（`withdraw()`）的整流程 40+ 断言：默认目录预填、坏目录报错、假 ffmpeg 真跑全批、进度、Stop、Delete、去重、拖放、设置往返 | 无（纯文本报告；临时工作目录建在 `tmp/` 并在结束时删除） |
| `tools/dev/make_docs_shots.py` | 生成 README 用的截图：**每个语言各出一对（亮/暗）**。源码进程内直接调 `_toggle_language()` / `_toggle_theme()` 切换，PrintWindow 抓图；保存前把界面上每个按钮/标签的实际文案和 `STRINGS[lang]` 逐一比对，**再把截图里按钮内部字形的实际墨迹宽度和 `Font.measure()` 量出来的该语言文案宽度做比对**，确保"字号对了"不只是控件属性对了 | `docs/screenshot-{dark,light}-{zh,ja,en}.png` 共 6 张（正式图，入库）；原始整窗抓图在 `tmp/_shot_docs_*_full.png` |
| `tools/dev/ink_width_diag.py` | 当上面那条字形宽度校验失败时用它排查：对每个按钮打印 `Font.measure()` 结果与多个阈值（40/25/15/8）下的墨迹宽度。阈值全一致说明不是抗锯齿问题，而是**CJK 字形的墨迹天然比步进宽度窄**（右边距），属于正常现象 | 无（纯文本报告） |

已退追踪的一次性诊断/打包验收脚本（2026-12-18 清理，共 10 个）：`_diag_old_exe_launch.py`、`_diag_worker_thread.py`、`_exe_focus_diag.py`、`_shot_exe_themes.py`、`_startup_timing.py`、`_verify_exe.py`、`_verify_exe_enc.py`、`_verify_exe_i18n.py`、`_verify_exe_release.py`、`_verify_bundled_ffmpeg.py`。它们要么依赖个人部署路径（`C:\Users\Administrator\Documents\shell`、`C:\Users\Administrator\bin`）、旧标题 `AV1 NVENC Batch Converter`、缺失的基线截图或已不存在的归档 exe，要么只是已得出结论的死路记录，不能在新 clone 上复现。工作副本归档在本机忽略目录 `tmp/archive/dev-scripts/`，旧截图归到 `tmp/archive/shots/`；需要翻旧实现看 git 历史。**下文再提到这些旧名时均指归档脚本，不再位于仓库根。**

> **README 截图必须和 README 的语言一致**（用户 2026-09-17 指出）：英文 README 用英文界面截图、
> 中文 README 用中文、日文 README 用日文，所以是 3 语言 × 2 主题 = 6 张图，
> 文件名形如 `docs/screenshot-dark-en.png`。别再只出一份"系统语言"的图给三份 README 共用。

> **README 只留最少的量**（用户 2026-09-17 删减后定的）：标题 → 一句话介绍 → 一张截图 →
> 「功能」3 条 → 「运行要求」3 条 → 「输出」→ 「从源码构建」→ 「许可证」，三份合计 135 行。
> ⚠️ **HiDPI、多语言、深色主题这类"程序本来就该做好的事"不算功能，不许写进功能列表**
> （用户原话："hidpi 和多语言是一个程序自己该做的。这能写进功能里面？"）。
> 加速设备表、画质说明、解析优先级、验证方法、坑位一律只留在本文档。

改动配色后跑 `tests/manual/screenshot_check.py`。打包版的自动外观/多语验收脚本（原 `_verify_exe.py`、`_verify_exe_enc.py`、`_verify_exe_i18n.py`）已归档，打包后请手工启一次新 `dist/av1_batch_converter.exe` 核对界面。
只是改文案/日志这类**不动布局**的改动，跑 `tests/manual/quiet_toggle_check.py` 就够了，不必惊动屏幕；主回归跑 `python -m unittest discover -s tests -q` 和 `tests/manual/gui_flow_check.py`。
要重出 README 截图跑 `tools/dev/make_docs_shots.py`（6 张一次出齐）；发布前没退追踪的验收脚本已经没有了，版本资源用 `version_info.txt` 与产物属性核对。

### 截图但不打扰用户：PrintWindow + WS_EX_NOACTIVATE

要验证界面又不想打断用户，两个关键点：

- **抓图用 `PrintWindow(hwnd, hdc, 2)`（`PW_RENDERFULLCONTENT`）**，它能渲染被遮挡的窗口，所以既不需要把窗口翻到前台，也不需要 `ImageGrab` 抓屏幕。窗口本身照样会出现在屏幕上，但**不抢焦点**。
- **建窗口后立刻给外层窗口加 `WS_EX_NOACTIVATE`**，窗口出现时就不会把用户正在用的程序挤到后台。

```python
hwnd = find_by_title(require_visible=False)      # 见下
ex = user32.GetWindowLongW(hwnd, -20)            # GWL_EXSTYLE
user32.SetWindowLongW(hwnd, -20, ex | 0x08000000)   # WS_EX_NOACTIVATE
```

两个容易踩的坑：

- **别用 `root.winfo_id()` + `GetParent()` 找窗口**。Tk 的顶层窗口外面还套了一层，`GetParent` 拿到的是 Tk 自己的 wrapper，它没有标题栏、`GetWindowRect` 返回的是客户区尺寸。带标题栏的那个窗口只能靠 `EnumWindows` + 标题匹配找。
- **`PostMessage(WM_LBUTTONDOWN/UP)` 点不动 Tk 控件**。消息能投递成功（返回 1），但 Tk 只处理前台窗口的鼠标消息，非前台时会被忽略。所以"点一下按钮看效果"这类验证要么把窗口切到前台（会打扰用户），要么**直接调方法**（推荐）。真要走点击路径时，只能像已归档的 `_verify_exe_i18n.py` 那样前台 + `SetCursorPos`，那就得接受鼠标会被抢走。

> 窗口坐标换算：`GetWindowRect` 是含边框的整窗，`ClientToScreen(hwnd, (0,0))` 减掉 `GetWindowRect` 左上角才是客户区偏移。本机 100% 缩放下是 `(8, 31)`，客户区 900×650 对应整窗 916×689。

> **为什么要有 `tests/manual/enc_check.py` 的点击测试**：ttk 的 Combobox 是在 `ButtonRelease-1`
> 时才提交选择的（见 `ttk::combobox::Release`）。只拦截 `Button-1` 的话，按下被挡住了，
> 松开仍然会选中灰色项 —— 必须拦 `ButtonRelease-1`。

> 已归档的 `_verify_exe.py` 里有个坑：Pillow 的 `ImageGrab.grab(bbox=..., all_screens=True)`
> 的坐标是相对**主屏**而非虚拟屏，多显示器下会裁到别的屏幕去，采出来的颜色全是桌面内容。
> 正确做法是全屏抓一张再用 `SM_XVIRTUALSCREEN` 手动 crop。

> **截图验证 exe 时最大的坑：别的窗口会抢前台。** 给打包程序做自动化截图时，只要有一次点击
> 落在被测窗口之外，WorkBuddy 自己的窗口（`Chrome_WidgetWin_1`）就会抢到前台并**盖住被测窗口
> 的矩形区域** —— 之后每一张 `ImageGrab` 抓到的都是 WorkBuddy 的界面，而不是被测程序。
> 表现为「点着点着程序好像没了」，但进程其实活得好好的（已归档的 `_exe_focus_diag.py` 就是用来确认
> 这一点的）。两条对策缺一不可：
> 1. 截图前 `SetWindowPos(hwnd, HWND_TOPMOST, ...)` 把被测窗口钉在最上层
> 2. 每次点击前 `SetForegroundWindow` 并**断言 `GetForegroundWindow() == hwnd`**，不成立就别点
>
> 另外验证脚本自己也要 `SetProcessDpiAwareness(2)`：被测程序是 DPI 感知的，用真实像素；
> 验证脚本若不感知，拿到的是被系统虚拟化过的坐标，150% 缩放的屏幕上每次点击都会偏。

> ⚠️ **让脚本真的去点按钮 = 抢用户的鼠标。** 这类"真实点击"验证会 `SetCursorPos` 挪走光标、
> 再把窗口钉成 topmost，用户正在用电脑时表现就是"鼠标自己飞走了"。所以：
> - 能用**直接调用方法**（`app._toggle_language()`）验证的，就不要用合成鼠标事件
> - 只有"点击路径本身"才是被测对象时才需要真的点（例如 Combobox 置灰项的点击拦截）
> - 验证窗口可以 `root.withdraw()` 后跑，完全不占屏幕：见 `tests/manual/quiet_toggle_check.py`
> - 真的必须弹窗时，先问一句用户方不方便，别默默抢

> ⚠️ **PyInstaller onefile 的 `proc.terminate()` 杀不干净。** 用 `subprocess.Popen([EXE])`
> 启动 onefile 产物时，拿到的是**引导器父进程**，真正的程序是它 spawn 的子进程；
> 只 terminate 父进程有时会留下子进程继续运行。后果是文件被占用，下次 `cp` 覆盖直接
> `Device or resource busy`。收尾要么等久一点确认窗口真的消失，要么
> `MSYS2_ARG_CONV_EXCL='*' taskkill /F /T /IM av1_batch_converter.exe` 整棵树一起收。

> **别用"变化像素占总像素的比例"判断文字有没有变。** 界面文字是稀疏的：整块按钮横条
> 90% 以上是空的背景色，换一整个语言也只改动了 7% 的采样点，信号完全被背景淹没
> （实测三语两两之间的比例只有 0.05~0.08，和"没变"几乎分不开）。
> 改成**墨迹签名**：按列统计"偏离背景色的像素数"，归一化成分布，再算 L1/2 距离
> （0 = 完全相同，1 = 完全不重叠）。同一招实测能把换语言拉到 0.43~0.72，
> 而"点回原语言"仍然是 0.000 —— 阈值一下就有意义了。
> 同理，`log_box` 里写着编码参数的那几行**不随语言变**，测量时必须把它排除掉，
> 否则它会稀释信号。

### 怎么证明"发布出去的 exe 真的在用自带那份 ffmpeg"

最容易自欺欺人的地方：源码运行显示"随程序自带"、存档里也确实有 `ffmpeg.exe`，
但 exe 真正跑起来时解析到的却是别的东西。所以已归档的 `_verify_bundled_ffmpeg.py` 的 E 部分是
**直接读 exe 自己渲染出来的日志像素**：

1. 从**源码**进程内跑一遍 GUI（窗口 `WS_EX_NOACTIVATE`、从不抢焦点），
   用控件几何拿到日志框在客户区里的位置（本机是 `(11, 319, 863, 274)`），
   PrintWindow 抓一张当参考，同时把 `log_box.get()` 的真实文本读出来当预期值。
2. 启动 exe 抓一张整窗图。**源码进程内的 `winfo_id()` 是无边框的那个 Tk 窗口**
   （`GetWindowRect` 只返回客户区 900×650），而 exe 的整窗是 916×689，
   所以 exe 那张要加 `(8, 31)` 的边框偏移再裁日志框。
3. 逐行统计墨迹宽度（等宽字体，一行一条），和参考图逐行比。

实测结果非常干净：

```
row   src px   exe px    source text
1     113      113       ffmpeg：随程序自带
2     757      757       ffmpeg 版本：ffmpeg version 9.0.1-essentials_build-...
...
11    397      397       公共参数  : -g 240 -movflags +faststart ...
最大差 0 px, 墨迹距离 0.000
```

**还要有对照组**，否则"一致"可能只是因为两张图都拍糊了：把一份**另一个版本**的
ffmpeg（本机 PATH 上那份 `9.0-full_build`）放到 exe 旁边的 `ffmpeg\` 里再跑一次 →
第 1 行墨迹宽度 113 px 变成 660 px、墨迹距离 0.383。这才说明"一致"是有意义的。

### ⚠️ 本机验证脚本的坑：进程内建过 Tk 窗口后，工作线程里**循环**调 EnumWindows 会挂死

`measure_startup` 最初用一个工作线程同时监视 `%TEMP%` 和窗口，结果在 `part_c`
（进程内建 Tk 窗口那步）之后，线程 **`iterations == 1` 然后就不动了，而且 `error` 是 None、
没有任何异常**。三个启动计时因此全变成"窗口没出现"。

已归档的 `_diag_worker_thread.py` 把这个现象钉死了。同一个监视循环：

| 时机 | 结果 |
| --- | --- |
| 进程里**还没有** Tk 窗口时跑 | 2 秒 335 次迭代，正常 |
| 建过 TkinterDnD 窗口之后跑 | **只 1 次迭代，然后挂死** |

被排除掉的可能：

- **不是 EnumWindows 本身**：工作线程里单次 EnumWindows 在以下四种情形都是 0.000 s 正常 ——
  建 Tk 窗口之前、TkinterDnD 窗口活着时、`root.destroy()` 之后、PrintWindow 抓图之后
- **不是 threading 坏了**：普通"只 sleep"的工作线程在 Tk 生命周期各阶段都跑满 5/5
- **不是命名冲突**：`hasattr(threading.Thread, "stop")` 是 False

也就是说触发条件是 **「工作线程里反复调 EnumWindows」× 「进程里存在/存在过 Tk 窗口」** 的组合。

对策（也是更好的写法）：**别用线程观察启动，所有阶段都在主线程做。**

- 窗口可见时间：主线程轮询 `EnumWindows` + `IsWindowVisible`（已验证可靠）
- 解包时间：**直接从磁盘读时间戳** —— `os.path.getctime(_MEI 目录)` 和
  `os.path.getmtime(_MEI 目录/ffmpeg/ffmpeg.exe)`，减掉启动时刻。既准又不需要并发，
  而且一定要在 `taskkill` **之前**读（进程一死 `_MEI` 目录就被清掉了）

### ⚠️ 归档的旧 exe 窗口标题是**改名之前**的，按标题匹配会静默失配

D 部分原本要和"上一版 13.2 MB 旧 exe"对比启动耗时（已归档的 `_startup_timing.py` 里也有同样的写法）。
但那份归档二进制是 **1.0.0 改名之前**构建的 —— 构建于 19:51，改名提交在 20:48 ——
窗口标题还是 `AV1 NVENC Batch Converter`。后果是一串连环坑：

- 按 `AV1 Batch Converter` 找窗口的 `wait_for_window` **永远匹配不上**，
  每次 trial 白等 30 s，报"窗口没出现"（看着像 exe 坏了，其实它好好地开着）；
- 等待期间**桌面上真的会多出一个旧窗口**，三个 trial 就是三个，用户一眼就看见了
  —— 这是最糟的部分：验证脚本打扰到了用户；
- 最后 `old["visible"]` 抛 `KeyError`，脚本在跑到 E 部分（真正要紧的那部分）**之前**就崩了。

对策：

- D 部分**只启动当前构建**，旧版耗时基线写在本文档里，不再现场测；
- 判"窗口有没有出现"不要只靠标题子串，尤其是被比较的 exe 可能来自改名之前；
- 归档 exe 时**把构建提交号一起记下来**，否则事后分不清这份备份到底是哪一版；
- 会弹窗的验证脚本**先问用户**再跑（已归档的 `_diag_old_exe_launch.py` 顶部已加警告）。

---

## 1.1 输出目录（默认 Videos）+ 人性化改造（2026-12-15）

### 输出目录

- 默认 `%USERPROFILE%\Videos`（界面上显示拼接后的完整路径，如 `C:\Users\Administrator\Videos`），
  改过会记住（`av1_batch_converter.json`：`%APPDATA%` 下的打包版 / 源码版放脚本旁边，
  已进 `.gitignore`）。也可以直接粘贴路径；清空后开跑会自动落回默认值（`resolve_output_dir()`），
  不会弹「必填」之类的提示 —— 用户 2026-12-15 明确要求不要"必填"这种反直觉设计。
- 名字现在不出现在源文件目录了（除非你选的就是那里）：非 `.mp4` 源 → `<原名>.mp4`；
  `.mp4` 源 → `<原名>.av1.mp4`（原名就是 mp4，写同名会把正在解码的源文件顶掉）；
  与输出目录里已有的文件撞名 → `<原名> (2).mp4`，**永不覆盖已存在的文件**。
  `plan_outputs()` 在开跑前就把整批的目标名字定好（同批次内两个同名也编号）。
- **不再删源文件**。编码写 `.av1part` 临时文件，`os.replace` 改成正名；失败/取消清掉临时文件。
- 坑：临时文件扩展名 `.av1part` 不是已知容器，ffmpeg 报 `Unable to choose an output format`
  → 必须显式 `-f mp4`（`ffmpeg_command()` 里那个 `-f mp4` 不是多余的）。
- 坑：`-loglevel error` 把带 Duration 的横幅也吞了（stderr 一行都没有）→ 总时长改用一次
  `ffmpeg -hide_banner -i <file>` 的 `probe_duration()` 读（不依赖 ffprobe，内置包只带 ffmpeg.exe）。
- 坑：libaom 会间歇输出 `out_time_us=N/A`，别拿它当 0 或清空位置，要保留上次进度。
- 转换子进程 `cwd` 设成输出目录：`ffmpeg` 对相对输出路径会按自己的 cwd 解析。

### 实时进度

- ffmpeg 加 `-nostats -progress pipe:1`：stdout 一行一个 `key=value`（`out_time_us=` / `progress=end`），
  `ProgressTracker` 解析成百分比；总时长 `probe_duration()` 给。
- 列表每行带状态：`- 路径` / `>> 路径 · 21% · 还要 3m20s` / `[ok]` / `[x]`。状态栏显示总进度和
  贴满的 ETA（`_report_batch_eta`，全批按已完成比例估算，1s 节流）。进度条仍按「已完成文件数」。
- 显示百分比只在**变了**才刷新（ffmpeg 一次 progress 会连吐好几行重复值）。
- Stop 现在 `terminate()` 正在跑的 ffmpeg（`_processes` 记着 proc + .av1part 临时文件）→ 立刻停，
  不留半截文件；旧版只能等当前文件跑完。
- 关窗（X）在忙时会问一句，确认后同样杀进程；`WM_DELETE_WINDOW` → `_on_close`。
- `stop_event` 每批新建（旧版 `clear()` 会把刚按的 Stop 抹掉）。

### HiDPI：4K 下字小

实测（窗口搬到 168 DPI 的 4K 屏）：映射那一刻 `dpi_scale()` 仍是 1.0（字号 -12、行高 15、窗口
900×650），得等到 400ms 后的 `_poll_monitor_dpi` 才补成 1.75。原代码还有两个缺口：
- `_sync_dpi` 改了 `_dpi_scale` 却**不更新 `_applied_scale`** → 从 4K 拖回 96% 屏，`_rescale_ui` 的
  `ratio` 算成 1.0，1575 宽的窗口缩不回去（实测 1575→1575）。
- 启动时窗口按 Tk 默认落在主屏（本机 2560×1440@96%）；用户把鼠标放 4K 屏上再启动也还是开在主屏。

改法：`build_gui()` 用 `GetCursorPos`+`MonitorFromPoint` 把窗口摆到鼠标所在显示器
（`_center_on_cursor_monitor`）；`__init__` 末尾 `root.after(0, self._sync_dpi)` 让窗口一映射就按
实际 DPI 重排；`_sync_dpi` 里补 `self._applied_scale = dpi_scale()`；`_enable_dpi_awareness` 先试
PerMonitorV2（`SetProcessDpiAwarenessContext(-4)`）再退 `SetProcessDpiAwareness(2)`。

### 列表交互 / 统计

- `Delete` 删选中（`_on_delete_key`，绑在 listbox）；没选中时按焦点行删（`_remove_selected`）。
  选中后「移除选中」才点亮（`_on_list_selection`，`<<ListboxSelect>>`）。
- 双击一行 → 资源管理器里定位（`open_in_explorer`）；右键菜单：移除 / 打开所在文件夹 / 复制路径 /
  清空列表 / 打开输出文件夹。
- 统计行（右下）：`N 个文件 · 12.3 MB`，忙时加 `· 已完成 3/10`，后面跟输出目录。
- 拖放：原来 `event.data` 就是一个大字符串（`{路径 带空格}`），旧代码直接对整串 `strip('"')`，
  带空格或花括号的路径会加坏 → 改 `root.tk.splitlist(event.data)`。
- 去重：`_add_paths` 按 `normcase(normpath(path))` 去重（旧版大小写/斜杠不同能重复加）。
- 添加文件时不再重复插 listbox 的旧写法，统一走 `_add_paths`（顺带刷新统计）。
- 设置持久化：output_dir / concurrency / encoder / language / theme → `av1_batch_converter.json`
  （`save_settings` 原子写；读取时目录不存在会被忽略）。

### 验证

- `tests/test_core.py` — 57 条 unittest（`python -m unittest discover -s tests -q`）：三语键、
  时长解析、进度跟踪、输出命名/冲突编号、设置读写、ffmpeg 命令行、默认目录/空值回退；
  质量三档 × 五编码器的参数矩阵、高档/低档单调性、速度 preset 不变、分辨率滤镜（只缩不放大、等比、偶数）、
  未知值回落、旧配置兼容。无窗口。
- `tests/manual/gui_flow_check.py` — 无头走真 GUI 对象（`withdraw()`）的整流程 40+ 断言：默认目录预填、坏目录报错、
  假 ffmpeg 真跑全批、进度 20/40/60/80/100、Stop 杀进程+清临时文件、Delete、
  去重、拖放带空格路径、设置往返、清空字段回落默认。**用 `mainloop()` 驱动**（`root.after` 需要真正的 mainloop，
  手工 `update()` 轮询会卡住）。
- 真实 4K 样片（`C:\Users\Administrator\Downloads\001-第1话 工作日①-4K 超清-HEVC.mp4` 截 2 秒）：
  cpu_aom 编码 9.4s 成功，progress 5 个采样（1.9→100），无 .av1part 残留，源文件没动。
- `tests/manual/dpi_check.py` / `tests/manual/i18n_check.py` 适配新版：`i18n_check.py` 里旧属性 `mod.LANG_NAMES` 早已
  不存在（HEAD 就没有），改成 `LANG_LABELS` 并加上新的 3 个可见文案。
