# 开源视频转换器如何暂停：调研报告

- 日期：2026-12-21
- 结论状态：已据此修改普通暂停机制；旧的磁盘检查点设计见 [`pause-resume-design-已否决.md`](pause-resume-design-已否决.md)
- 方法：分三路检索上游仓库源码、维护者说明、官方文档与 issue。所列版本/提交仅表示查阅到的源码快照；**没有启动这些项目的 GUI 复现实测**，也没有用它们编码我们的素材。

## 1. 结论

**之前漏掉了一整类真实存在的做法：对正在运行的外部 `ffmpeg.exe` 冻结操作系统进程。**

开源世界至少有三条路线：

1. **库内反压**：HandBrake/VidCoder 的 `libhb`、Avidemux 自己的编码管线。编码就在应用进程里，暂停只是阻塞自己的线程/汇报路径；状态留在内存，不写可恢复检查点。
2. **框架内建状态机**：自己持有 GStreamer 管线时，把管线切到 `PAUSED`，下游停写，有界队列把反压传到上游。
3. **冻结外部子进程**：Shutter Encoder、Shotcut、FFmpeg Batch AV Converter、FastFlix、StaxRip 等对编码 PID 做整个进程或逐线程挂起。恢复的是同一进程及同一份内存/GPU 上下文，不重启 FFmpeg。

官方 FFmpeg CLI 没有「暂停编码」命令。`stdin` 的 `q` 是优雅停止：排空编码器、写容器尾并退出。已有多个开源外壳没有等 `q`，而是直接冻结子进程。

没有核实到任何项目能在关闭并重启 GUI 后恢复被冻结的同一份内存状态；跨重启项目依赖磁盘上**已经完成**的块（如 Av1an）。因此「立即暂停」和「跨软件重启续转」是两件事，不必捆绑。

## 2. 开源转换器/转码外壳：核实到的实现

| 项目 | 实测性质 | 暂停机制 | 重启后恢复同一转码？ |
|---|---|---|---|
| **Shutter Encoder** | 开源 Java GUI；已核实 `master@40d3769`、发布 20.6 | 对启动的 FFmpeg PID 调用 [`FFmpeg.suspendProcess/resumeProcess`](https://github.com/paulpacifico/shutter-encoder/blob/40d376979a8590cfb31578ea950a46ca07e7c096/src/shutterencoder/library/FFmpeg.java#L1038-L1103)。Linux/macOS 是 `SIGSTOP/SIGCONT`；Windows 调随包 `pausep.exe PID` / `PID /r`。按钮在 [`ChooseFunction`](https://github.com/paulpacifico/shutter-encoder/blob/40d376979a8590cfb31578ea950a46ca07e7c096/src/shutterencoder/ui/main/ChooseFunction.java#L811-L825) 接入。 | 未发现；持有活的 `Process`。Windows helper 源码不在仓库，内部系统调用未独立核实。 |
| **FFmpeg Batch AV Converter** | 开源 C# GUI；`3.4.1@d490ff2`，LGPL-2.1 | [`btn_pause_Click`](https://github.com/eibols/ffmpeg_batch/blob/d490ff20fbf6ce8f736e8c795ba0c4f398f85768/FFBatch/Form1.cs#L24388-L24430) 对活动 `ffmpeg` 子进程调 `proc.Suspend()/Resume()`。[`ProcessExtensions`](https://github.com/eibols/ffmpeg_batch/blob/d490ff20fbf6ce8f736e8c795ba0c4f398f85768/FFBatch/Class2.cs#L27-L49) P/Invoke `ntdll!NtSuspendProcess/NtResumeProcess`。 | 未发现；`paused` 是内存布尔值，恢复遍历活进程对象。 |
| **FFmpegFreeUI** | 开源、明确只包外部 FFmpeg；`6.6.12` | 编码任务 `暂停()/恢复()` 调 `NtSuspendProcess/NtResumeProcess`，`ntdll.dll` 外部声明。 | 未发现；保留活进程。 |
| **FastFlix** | 开源 Python/PySide GUI；`v6.3.3@4207b0f`，MIT | 队列面板 [`pause_resume_encode`](https://github.com/cdgriffith/FastFlix/blob/4207b0fd9e65e1601825d6502ed77fda8b4c870a/fastflix/widgets/panels/queue_panel.py#L534-L554) 发消息；[`BackgroundRunner.pause/resume`](https://github.com/cdgriffith/FastFlix/blob/4207b0fd9e65e1601825d6502ed77fda8b4c870a/fastflix/command_runner.py#L235-L273) 对 `psutil.Popen` 自身和递归子进程 `suspend()/resume()`。 | 明确没有。维护者称重启恢复是另一件复杂工作。 |
| **Shotcut** | 开源编辑器，导出任务也由外部 `melt` 完成；`v26.11.15` / `master@4bec92e` | [`AbstractJob::pause/resume`](https://github.com/mltframework/shotcut/blob/4bec92eb0ca15e9d620248fb82b195bb322dc6b0/src/jobs/abstractjob.cpp#L227-L253) 挂起整个 `melt` 子进程：Windows `DebugActiveProcess(pid)`，其他系统 `kill(SIGSTOP)`；恢复 `DebugActiveProcessStop`/`SIGCONT`。 | 未发现；活子进程。 |
| **StaxRip** | 开源 Windows 工具；`v2.52.6@2283bfd` | 处理窗口右键 Suspend/Resume；[`ProcController`](https://github.com/staxrip/staxrip/blob/2283bfd0a892542feecdbb813b1fcda144f7d610/Source/General/ProcController.vb#L749-L768) 打开每个活动进程的线程，循环 `SuspendThread/ResumeThread`。界面明确警告 **“might not work with all tools”**。 | 未发现；活线程。 |
| **RemoteFFmpegGUI** | 开源外部 FFmpeg GUI | [`ProcessSuspensionHelper`](https://github.com/f-shake/RemoteFFmpegGUI/blob/b36d957b090bf9b39fb304f3a86b7798e28e4b8d/SimpleFFmpegGUI.Core/Helpers/ProcessSuspensionHelper.cs#L35-L79) 同样逐线程 `OpenThread/SuspendThread/ResumeThread`，任务服务注明仅 Windows。 | 未发现。 |
| **HandBrake / VidCoder** | 自有 `libhb`，不是外部 FFmpeg 外壳 | 见下一节。 | 未发现中途转码的磁盘快照；暂停状态在进程内。 |
| **Hybrid** | 闭源；仅官方文档可证确有暂停，不计入开源实现 | [Jobs 文档](https://wiki.selur.net/Jobs) 有 Pause/Resume；[下载页](https://www.selur.de/downloads) 称未计划公开源码。内部机制未知，不能认定是进程挂起。 | 未知。 |

### 2.1 FastFlix 的硬件编码警告

其队列面板提示：暂停/恢复不是编码器自身提供，**VCE/NVENC 不支持，会破坏编码**。这是上游项目对硬件编码器的经验性警告，不是我们对本软件后端的实测结论。StaxRip 的“所有工具”警告同理。它们说明「冻结操作系统进程」是真实且广泛采用的方法，但**不是所有编码器都保证安全**。

### 2.2 逐线程挂起和整进程挂起

- StaxRip/RemoteFFmpegGUI 枚举线程，适合需要排除某些线程的工具；枚举/挂起之间线程可能变化。
- Shutter Encoder、FFmpeg Batch、FFmpegFreeUI 用进程级冻结；Shotcut 用调试附加暂停全部线程。FastFlix 还特别处理了递归子进程。

## 3. 应用内编码管线怎么做

### HandBrake / VidCoder

- [`libhb/hb.c::hb_pause`](https://github.com/HandBrake/HandBrake/blob/5710d39ee614f9879b073635d1518c4bf657543e/libhb/hb.c#L2026-L2064)：对 `h->pause_lock` 加锁后故意不释放，设暂停标志和 `HB_STATE_PAUSED`。`hb_resume` 累加暂停时间再解锁。
- `hb_set_state` 获取同一把锁，所以同步线程 [`UpdateState`](https://github.com/HandBrake/HandBrake/blob/5710d39ee614f9879b073635d1518c4bf657543e/libhb/sync.c#L3243-L3321) 处理视频帧上报状态时卡住；下游编码器耗尽输入后等待，上游最终被有界 FIFO 反压停住。不是每个编码器都有原生暂停指令。
- VidCoder 的 [`HandBrakeEncodeWorker.PauseEncode/ResumeEncode`](https://github.com/RandomEngy/VidCoder/blob/d33d0732d3e3e1b04ebc3692779bfdef8d550d85/VidCoderWorker/HandBrakeEncodeWorker.cs#L199-L218) 只调用 HandBrake 公开接口；GTK 的 [`ghb_pause_queue`](https://github.com/HandBrake/HandBrake/blob/5710d39ee614f9879b073635d1518c4bf657543e/gtk/src/hb-backend.c#L4853-L4864) 同理。
- 状态全在内存，无盘上检查点。它之所以可以这样做，是因为编码器与 GUI 同进程、库由自己持有。

### Avidemux

- Qt [`pauseButtonPressed`](https://github.com/mean00/avidemux2/blob/fa2cbbb63c77032784b9ad0df6da2227e2259a1e/avidemux/qt4/ADM_userInterfaces/ADM_dialog/Q_encoding.cpp#L50-L54) 只设标志。
- muxer 每取到视频包调用 [`encoding->isAlive()`](https://github.com/mean00/avidemux2/blob/fa2cbbb63c77032784b9ad0df6da2227e2259a1e/avidemux_core/ADM_coreMuxer/src/ADM_coreMuxerFfmpeg.cpp#L478-L489)；暂停时进入模态事件循环，Resume 清零返回 `true`，Abort 返回 `false`。也是进程内状态。

### GStreamer

- [`GstState::GST_STATE_PAUSED`](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/blob/main/subprojects/gstreamer/gst/gstelement.h) 是正式状态，应用对自持 pipeline 调 `gst_element_set_state()`。
- 核心是 sink 的 preroll 阻塞：[`gst_base_sink_wait_preroll()`](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/blob/main/subprojects/gstreamer/libs/gst/base/gstbasesink.c)；编码器待处理帧、队列里的 `GstBuffer` 留在进程内。进程死掉不能靠输出文件续跑。
- 只启动 `gst-launch-1.0` 的外壳不能用这个机制控制子进程；需要程序自己链接并持有管线，属于重写引擎，不适用于当前外部 FFmpeg 架构。

### MLT / Kdenlive / Shotcut 的区分

- MLT 7.42.0 的 `MltProducer::pause()` 主要是 SDL 预览速度置零；[`consumer_avformat.c`](https://github.com/mltframework/mlt/blob/v7.42.0/src/modules/avformat/consumer_avformat.c) 默认 `terminate_on_pause: 1` 的文件导出遇到零速会收尾停止，不是可恢复暂停。
- Kdenlive 的 `RenderJob` 只有启动、进度、结束、Abort→`kill()`；渲染队列上的暂停图标只是等待状态。
- Shotcut 的导出暂停因此不是调用 MLT 暂停，而是前述**冻结 `melt` 子进程**。

## 4. 官方 FFmpeg：为什么 `q` 不是暂停

核对 FFmpeg master `f2651a2…`（2026-12-21）及稳定版 9.1。

- [`fftools/ffmpeg.c::check_keyboard_interaction`](https://github.com/FFmpeg/FFmpeg/blob/master/fftools/ffmpeg.c#L834-L900) 处理 `q/+/-/c/C/h/s/?`。`q` 返回 `AVERROR_EXIT`，主循环退出，没有恢复入口，也没有 `p`/继续键。
- [`ffmpeg_sched.c::sch_stop`](https://github.com/FFmpeg/FFmpeg/blob/master/fftools/ffmpeg_sched.c) 设终止标志、唤醒并依次 join 解复用/解码/滤镜/编码/复用线程。[`encoder_thread`](https://github.com/FFmpeg/FFmpeg/blob/master/fftools/ffmpeg_enc.c) 收到 EOF 后 `flush_encoder()`：`avcodec_send_frame(enc, NULL)` 再循环取完包。最后 [`of_write_trailer`](https://github.com/FFmpeg/FFmpeg/blob/master/fftools/ffmpeg_mux.c) 写容器尾关闭。
- [`avcodec.h`](https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/avcodec.h) 说明编码器可为速度/B 帧在内部缓存多帧；GPU 编码器还可能有驱动队列。所以排空耗时取决于后端、滤镜、缓冲、输入和硬件，不由暂停按钮控制。正常收尾会保留已缓冲的编码内容；这解释了过去为何看起来还在推进、以及为何要等。
- `-movflags +faststart` 的二次搬移只在最终封装出现（分段中间不用）；MP4 trailer、写索引、最终暂存发布也要在退出后完成。过去普通暂停等 `q`，后续盘上检查点方案甚至还要等当前段封口；与本报告的外部进程冻结是两条路径。
- [`avcodec_flush_buffers`](https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/avcodec.h) 是丢弃/重置，不是暂停。`avio_pause` 只关乎网络读取。
- Trac：[#8123 Pause/resume](https://trac.ffmpeg.org/ticket/8123) 关闭为 invalid；[#10946](https://trac.ffmpeg.org/ticket/10946) 中维护者表示从未把 Windows BREAK 下输出停住但 CPU 仍烧视为有意或有文档的功能；[#4895](https://trac.ffmpeg.org/ticket/4895) 仍 open，是请求 I/O 错误时恢复。未发现已合并的官方编码暂停功能；未全面审计旧分支/厂商补丁。

**结论：不存在我们漏掉的 FFmpeg 官方 `--pause` 开关。** 可以直接利用的是操作系统挂起进程或第三方编码框架的暂停能力。

## 5. 跨重启的项目如何做

- **Av1an**：分块/场景编码，进度记在 JSON 与临时产物中。再次运行同一命令时验证并跳过已完成块，只重编缺失/损坏块；初次 Ctrl-C 可让已派发工作收尾。它是**磁盘分块续跑**，不能恢复一个编码到一半的块。
- HandBrake、Shotcut、各外部 FFmpeg GUI 的暂停实现均为内存态。没有找到把被冻结编码器序列化到磁盘再由新进程接上的开源实例；这通常需要定制编码器快照或虚拟机级保存。
- 因此上一版设计把「暂停后退出再恢复」和普通暂停绑在一起，并非行业唯一做法，反而让普通暂停承担了不必要的落盘收尾成本。

## 6. 对本软件的决定与边界

**已采用：会话内冻结整个 FFmpeg 子进程。**

- 点击暂停：在进程表的锁内把状态设为暂停并调用 `NtSuspendProcess(pid)`，当前批次所有活动的 FFmpeg 子进程统一暂停；工作线程在同一个条件变量闸门上等待，不能在暂停期间新起子进程。没有 `q`、编码器排空、检查点写入或 `Pausing` 过渡态。
- 点击继续：`NtResumeProcess(pid)` 解冻**同一批 PID**，工作线程被唤醒；编码器内部状态、待处理帧、GPU 上下文原样保留。进度不回退，7 秒短片不依赖完整分段。
- 点击停止/关闭：杀掉包括被冻结进程在内的全部子进程，未完成输出不发布；临时工作区清理，已完成并发布的成片保留。关闭确认不再提供「暂停并退出」。
- 暂停进度仅在内存：退出、崩溃或断电丢失未完成的工作。跨重启清单与启动恢复代码被移除，旧的 `docs/pause-resume-design-已否决.md` 只作历史记录。
- 计时：UI 活跃用时与编码器侧 ETA 都扣除冻结区间，暂停再久也不算成编码变慢。

### 已验证

Windows 自带 FFmpeg 9.1、libaom 软件 AV1、320×180 合成源、真实片段编码：

- 24 秒有声片在进度约 2.17 秒暂停：调用约 **0.1 ms** 返回；之后 1.1 秒内同一 PID 的 CPU 时间增量 **0.000000 s**、临时输出字节数不变、无进度/结束事件；继续后同一 PID 继续上报单调进度，最终 AV1+AAC 成片完整解码，24.00 秒、720 帧。
- 7 秒无音轨短片在中途约 0.57 秒暂停：同样约 **0.1 ms** 返回、同一 PID 停止后再恢复，最终仅 AV1 视频、7.00 秒、210 帧。它短于 8 秒分段目标，直接证明不靠已封口分段保留进度。
- 暂停中丢弃控制句柄/停止：冻结的子进程在约 **13 ms** 的清理调用内被终止回收，上报 Canceled/AllFinished，未发布残留文件且工作区移除。

### 仍未验证的风险

- **硬件编码后端未验证。** 本机此次探测中 NVIDIA NVENC 未获得 CUDA 设备、AMD AMF 无法加载运行库、Intel QSV 报参数不支持，因此只有 libaom 软件路径有实测证据。`av1_nvenc` 等驱动/固件在主机进程长时间冻结后的行为不能从 CPU 测试外推；FastFlix 明示 VCE/NVENC 风险。正式宣称支持前必须在目标 GPU 上逐后端跑长片冻结/解冻并完整解码，并检查损坏风险。
- 冻结期间 FFmpeg 的内存、GPU 上下文、句柄与输出文件句柄继续占用；并行 N 个任务就保留 N 份。它释放 CPU 计算，不释放内存。
- `NtSuspendProcess/NtResumeProcess` 是 ntdll 接口而非受支持的公开 Win32 稳定契约；OpenProcess/失败回滚路径已实现并测试了正常路径，但没有覆盖所有杀软/受限作业对象环境。暂停/恢复 API 失败时界面报错并保持原状态，不会假装已暂停。
- 崩溃/强杀时操作系统清理没有做跨重启恢复；正常关闭由控制句柄 Drop 终止并等待回收。极端崩溃遗留的未发布临时文件不属于可续转进度。

## 7. 关键来源

- Shutter Encoder `20.6`：<https://github.com/paulpacifico/shutter-encoder/blob/20.6/src/shutterencoder/library/FFmpeg.java>
- FFmpeg Batch AV Converter：<https://github.com/eibols/ffmpeg_batch/blob/d490ff20fbf6ce8f736e8c795ba0c4f398f85768/FFBatch/Class2.cs>
- FastFlix 暂停警告与实现：<https://github.com/cdgriffith/FastFlix/blob/4207b0fd9e65e1601825d6502ed77fda8b4c870a/fastflix/command_runner.py>、<https://github.com/cdgriffith/FastFlix/blob/4207b0fd9e65e1601825d6502ed77fda8b4c870a/fastflix/widgets/panels/queue_panel.py>
- Shotcut：<https://github.com/mltframework/shotcut/blob/4bec92eb0ca15e9d620248fb82b195bb322dc6b0/src/jobs/abstractjob.cpp>
- HandBrake：<https://github.com/HandBrake/HandBrake/blob/5710d39ee614f9879b073635d1518c4bf657543e/libhb/hb.c>
- Avidemux：<https://github.com/mean00/avidemux2/blob/fa2cbbb63c77032784b9ad0df6da2227e2259a1e/avidemux/qt4/ADM_userInterfaces/ADM_dialog/Q_encoding.cpp>
- FFmpeg 当前源码：<https://github.com/FFmpeg/FFmpeg/tree/master/fftools>
- Av1an：<https://github.com/rust-av/Av1an/blob/e74c3e23f09a696107345876ba256edecd34ab23/california-condor/docs/guide.md>