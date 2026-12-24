# Anque Video Converter CLI 手册

同一个 `anque_video_converter.exe`，有参数时可以是完全无界面的转码 CLI；无参数、双击或只给文件路径仍启动原 GUI。CLI 不初始化 egui/winit/GL，不加载 libmpv，不需要 Python 或额外运行时。

## 1. 入口

```powershell
.\target\release\anque_video_converter.exe --help      # 不建窗，退出 0
.\target\release\anque_video_converter.exe --version
.\target\release\anque_video_converter.exe formats       # 内置模板与合法键
.\target\release\anque_video_converter.exe gui a.mp4     # 显式启动 GUI（可带文件）

# PowerShell：引号包住的字面 exe 路径必须用调用运算符 & 开头，否则报 ParserError（run 意外标记），程序不会启动
& 'H:\path\to\anque_video_converter.exe' run 'D:\clips\my movie.mp4' --out 'D:\out'
```

帮助语言取显式 `--lang zh-CN|ja|en`（也接受 `zh|ja|en`），否则用已保存的界面语言偏好；顶层 `--help` 和 `run --help --lang zh-CN` 这类命令帮助都按该语言显示。`run`/`session` 的 `--lang` 设置引擎事件与日志语言；解析错误是短句，中文/日文帮助内已有对应说明。CLI 只**读取**已保存的输出目录/并发/语言/编码后完整性校验偏好，不改写 GUI 配置；草稿、任务、进度只在当前进程内存里。

## 2. 只读探测

| 命令 | 作用 |
|---|---|
| `formats [--json]` | 列出 10 个内置输出模板（id、编码、封装、音频、扩展名）以及 quality/resolution/ProRes profile/audio format/name mode/task kind/accelerator 合法键 |
| `encoders [--codec h264\|hevc\|av1\|vp9\|prores] [--json]` | 对编码器逐个调用真实 `probe_backend` 试跑，不猜显卡。人类可读输出直接说“这台电脑推荐哪种、用哪个 `--accelerator` 请求它”，并标出真实试跑结果；`--json` 仍返回原始 `key/label/hardware/available` |
| `probe <文件>... [--json]` | 只读显示时长、fps、尺寸、帧数、音频流、色彩/HDR 策略 |
| `subtitles list <文件> [--json]` | 列出内嵌字幕流（0 基 ordinal、编码、语言、文本/位图） |
| `subtitles extract <文件> --stream N [--out 目录] [--json]` | 导出文本字幕；默认写到当前目录；沿用不覆盖命名，绝不改源文件；位图字幕拒绝 |
| `estimate <输入> [--template ID] [--quality high\|medium\|low] [--resolution KEY] [--accelerator auto\|nvidia\|amd\|intel\|cpu] [--json]` | 只估算普通全视频有损重编码：真跑一小段样片，报告 `estimated_bytes/estimated_mib`；是估算，不是保证值。默认/auto 优先实际可用硬件；显式 `--accelerator` 按模板映射并先试跑，选不了会报环境错误而不是换编码器。高级 `--backend KEY\|auto` 仍可用但不能与 `--accelerator` 同用。ProRes、remux、audio-only 等其他 kind，以及 `--trim`、`--target-size`、`--audio-format`、`--loudness`、字幕/命名/输出目录等它不能如实建模的显式选项会报用法错误（退出 2），不会静默忽略。`--quiet` 可与之同用（本就无进度输出） |

`probe` 遇到 HDR 只会解释系统行为：重编码会自动色调映射到普通 SDR（BT.709），只换封装/复制视频流保留原 HDR 信号；无法安全转换的杜比视界变体会明确标注。

## 3. `run`：一条命令完成一个任务

```powershell
# 默认：H.264 MP4 + AAC，质量 medium，分辨率跟随源，原文件名，不响度，不目标大小
.\anque_video_converter.exe run "D:\clips\episode.mp4" --out "D:\out"

# 批量文件共用同一配方，进度写 stderr、最终汇总写 stdout
.\anque_video_converter.exe run ep01.mp4 ep02.mp4 --template hevc-mp4 --out "D:\out"
```

`--kind` 与 `--template` 是两组独立选项：前者选任务类型，后者选内置输出模板；合法值见下表。

### 人类选编码器：`--accelerator`；通常直接不写

一般用户不用记后端键：**省略 `--accelerator` 和 `--backend`（或写 `--accelerator auto`）就是推荐默认**，程序真实试跑后优先可用的硬件编码器，都没有可用的再回退 CPU。确实想指定用哪家硬件或 CPU 时，用简单名字，程序根据 `--template` 换成正确编码器：

```powershell
# 用 Intel 硬件编码（只需给模板，不用记 hevc_intel 这种键）
.\anque_video_converter.exe run clip.mp4 --template hevc-mp4 --accelerator intel --out D:\out
# 明确只用 CPU 软件编码
.\anque_video_converter.exe run clip.mp4 --template av1-mp4 --accelerator cpu --out D:\out
```

| `--accelerator` | 含义 | H.264 模板 | H.265/HEVC 模板 | AV1 模板 | VP9 / ProRes 模板 |
|---|---|---|---|---|---|
| 省略 / `auto`（推荐） | 自动：真实试跑，硬件优先，再 CPU | 自动选择 | 自动选择 | 自动选择 | `vp9_cpu` / `prores_cpu` |
| `nvidia` | NVIDIA NVENC 硬件 | `h264_nvidia` | `hevc_nvidia` | `nvidia` | 不支持：明确报错 |
| `amd` | AMD AMF 硬件 | `h264_amd` | `hevc_amd` | `amd` | 不支持：明确报错 |
| `intel` | Intel QSV 硬件 | `h264_intel` | `hevc_intel` | `intel` | 不支持：明确报错 |
| `cpu` | CPU 软件编码 | `h264_cpu` | `hevc_cpu` | 真试跑选首个可用：`cpu`（SVT-AV1）→ `cpu_aom`（libaom） | `vp9_cpu` / `prores_cpu` |

- 名字大小写不敏感；不认识的值报 `unknown_accelerator`。VP9/ProRes 只有 CPU 实现，指定 `nvidia|amd|intel` 是用法错误 `accelerator_not_available`（退出 2），不会悄悄改用 CPU。
- 显式指定是“就要它”：`run`/`session` 对选中的编码器做真实试跑，本机驱动/硬件不可用就报 `backend_unavailable` 并建议查看 `encoders` 或改为自动，不静默回退；确认可用后固定的是上表对应的规范后端键。`estimate` 同样先试跑再取样。`--dry-run` 只规划，不编码也不预留硬件，真正 `run`/`start` 时才试跑。
- `--accelerator` 和 `--backend` 互斥（`conflicting_options`）。remux、audio-only、separate 默认复制视频流时不运行视频编码器，不接受这两个选项；separate 要选编码器需加 `--reencode-video`。
- `encoders` 的人类可读输出会给出本机推荐，例如 `Recommended for hevc on this PC: Intel iGPU (QSV). To request it: --accelerator intel`；之后是逐个后端的真实可用性明细。`--json` 输出形状不变。

### 高级/代理接口：`--backend KEY`

`--backend KEY` 保留为脚本和需要精确内部键的高级接口，按目标编码族命名，不能只写厂商名跨模板混用（实际可用性以 `encoders --json` 为准）：

| 模板编码族 | 合法后端键（自动优先顺序） |
|---|---|
| H.265/HEVC（`hevc-mp4`、`hevc-mkv`） | `hevc_nvidia` → `hevc_amd` → `hevc_intel` → `hevc_cpu` |
| H.264/AVC（`h264-mp4`、`h264-mkv`） | `h264_nvidia` → `h264_amd` → `h264_intel` → `h264_cpu` |
| AV1（`av1-mp4`、`av1-mkv`、`av1-webm`） | `nvidia` → `amd` → `intel` → `cpu` → `cpu_aom`（AV1 历史键没有 `av1_` 前缀；`cpu` 为 libsvtav1，`cpu_aom` 为 libaom） |
| VP9（`vp9-webm`、`vp9-mkv`） | `vp9_cpu`（仅 CPU） |
| ProRes（`prores-mov`） | `prores_cpu`（仅 CPU，用 `--prores-profile`） |

例如 H.264 显式 Intel 硬件编码要同时有 H.264 模板：`--template h264-mp4 --backend h264_intel`；AV1 显式 NVIDIA 是 `--template av1-mp4 --backend nvidia`；HEVC 则是 `--template hevc-mp4 --backend hevc_nvidia`。显式选中的可用后端优先于自动优先级；不可用或不属于该编码族则报错，不静默降级。

| 选项 | 说明 |
|---|---|
| `--kind convert\|remux\|audio-only\|video-only\|separate\|merge` | 默认 `convert`。`merge` 至少 2 个输入，参数顺序即成片顺序，只产出一个文件 |
| `--template ID` | 默认 `h264-mp4`。合法 id：`h264-mp4 h264-mkv hevc-mp4 hevc-mkv av1-mp4 av1-mkv av1-webm vp9-webm vp9-mkv prores-mov` |
| `--quality high\|medium\|low` | 有损视频质量档，默认 `medium`；ProRes 用 profile 替代 |
| `--resolution source\|2160p\|1080p\|720p` | 只缩小不放大；默认 `source` |
| `--prores-profile proxy\|lt\|422\|422_hq\|4444\|4444_xq` | 仅 ProRes 模板且实际编码视频时可用；默认 `422_hq` |
| `--accelerator auto\|nvidia\|amd\|intel\|cpu` | **给普通用户的首选**。省略或 `auto`＝推荐默认，按硬件优先顺序真实试跑再选；`nvidia/amd/intel/cpu` 按 `--template` 自动映射成对应编码器（见上表）。显式选择不可用或不支持时直接报错、不降级。仅实际编码视频时适用 |
| `--backend KEY\|auto` | **高级/代理用的精确键**，一般不用；合法键与编码族限制见上表。显式 key 必须属于模板编码族且试跑通过；不能与 `--accelerator` 同用。不编码视频/只复制视频的 kind 不接受 |
| `--target-size MiB` | 目标大小压缩（1..=1000000）；支持完整视频、仅画面或 merge（合并为一个整片）的有损重编码；remux、audio-only、separate、ProRes 明确报错 |
| `--audio-format m4a\|mp3\|flac\|wav\|opus` | 仅 `audio-only` 或 `separate` 的独立音轨；默认 `mp3` |
| `--loudness` | 开启 −14 LUFS 响度标准化；默认关；仅 convert/audio-only/separate 且实际编码音频时 |
| `--copy-video-stream` / `--reencode-video` | 仅 `separate`；默认直接复制源视频流（快）。带剪辑又保持复制会明确报错并提示 `--reencode-video` |
| `--out DIR` | 输出目录；省略用已保存偏好，没有则程序默认输出目录。相对路径按当前目录转绝对路径 |
| `--name original\|random_suffix\|custom` + `--custom-name NAME` | 默认 original；custom 要非空主名，清洗、同目录强制随机后缀和不覆盖规则仍由命名/发布管线决定；audio-only 不接受 custom |
| `--concurrency 1..16` | 本次运行并发，不写偏好 |
| `--trim START..END` | 帧号，闭区间、末帧包含，如 `0..24` 是 25 帧；只接受单输入；先真实探测源帧率/总帧，越界拒绝；remux 与复制视频流快路径拒绝 |
| `--subtitle PATH`（可重复） | 软封装外部字幕，只接受单输入；沿用容器兼容校验；与烧录互斥 |
| `--burn-subtitle PATH` + `--subtitle-style auto\|unified` | 烧录恰好一个字幕（srt/ass/ssa/vtt）到画面，需要实际重编码视频；`auto` 保留作者 ASS 样式，`unified` 用 Clear 统一样式；只接受单输入 |
| `--remove-embedded-subtitle N`（可重复） | 只用于 `--kind remux`，0 基内嵌字幕序号；不改源片 |
| `--json` / `--quiet` / `--dry-run` / `--lang` | `--json`：stdout 只有 NDJSON；`--quiet`：不打印进度和普通日志（失败仍打印）；`--dry-run`：解析、试跑后端、冻结并打印任务计划，不启动转码、不产生成片；`--lang`：引擎日志语言 |
| `--` | 之后全部是输入路径（用于以 `-` 开头的文件名） |

示例：

```powershell
# 只保留前 25 帧烧录字幕并响度标准化
.\anque_video_converter.exe run clip.mp4 --out D:\out --trim 0..24 --burn-subtitle subs.srt --loudness

# 只提取音轨为 FLAC
.\anque_video_converter.exe run clip.mp4 --kind audio-only --audio-format flac --out D:\out

# 只换封装（整片，不剪辑）
.\anque_video_converter.exe run clip.mp4 --kind remux --remove-embedded-subtitle 0 --out D:\out

# 分开保存视频与音轨（默认直接复制视频流）
.\anque_video_converter.exe run clip.mp4 --kind separate --audio-format m4a --out D:\out

# 有序合并两段为一部
.\anque_video_converter.exe run part1.mp4 part2.mp4 --kind merge --out D:\out

# 目标大小：压缩到约 50 MiB，自动按真实可用后端；CPU 走两遍
.\anque_video_converter.exe run clip.mp4 --out D:\out --target-size 50

# 指定厂商或 CPU：程序按模板自动找出正确编码器；不需要的话整段 --accelerator 都可省略
.\anque_video_converter.exe run clip.mp4 --template hevc-mp4 --quality high --accelerator intel --out D:\out
.\anque_video_converter.exe run clip.mp4 --template h264-mp4 --accelerator cpu --out D:\out

# 高级/代理：只要精确后端键时才用 --backend，不能同时写 --accelerator
.\anque_video_converter.exe run clip.mp4 --template h264-mp4 --backend h264_intel --out D:\out
```

不适用或互相冲突的**显式**选项在创建输出目录、启动 FFmpeg 之前报用法错误（退出 2），不会静默丢弃。多个输入各有不同的剪辑/字幕设置用 `session`。HDR 源重编码自动转 SDR，不是开关；SDR 走原管线；仅换封装/复制按定义保留原 HDR 信号。

## 4. `run` 运行中控制与输出

人类模式进度/日志走 stderr，最终汇总走 stdout；`--json` 时 stdout 是一行一个 JSON 对象：引擎事件（`type` 如 `task_started`、`file_progress`、`file_finished`、`run_finished`）后再输出一条 `type:"summary"`，含 `ok/exit_code/done/failed/total/stopped/outputs`。失败项带 `error.human` 与 `error.suggestion`。

运行期间可在 stdin 逐行输入：

| 控制行 | 作用 |
|---|---|
| `pause` | 冻结当前批次所有活动 FFmpeg 子进程，阻止启动新的 |
| `resume` | 原地解冻同一批进程，不重算进度 |
| `stop` | 立即终止子进程（含冻结的），丢弃未完成暂存；已发布成片保留 |
| `status` | 打印当前生命周期与每文件进度 |

`Ctrl+C` 等同请求停止。非交互 stdin 重定向到文件尾/`NUL` **不会**停止任务，照常跑完。暂停只在本进程存活期间有效，不是磁盘检查点，不保证释放内存，也不保证所有硬件编码器解冻行为；退出后未完成部分作废，不跨重启续转。

退出码：

| 码 | 含义 |
|---|---|
| 0 | 成功；所有应交付成片已发布 |
| 1 | 已进入执行，但至少一个输入编码/校验/发布失败，或任务预检失败记入结果 |
| 2 | 用法/配方错误：未知选项、非法值（含未知 `--accelerator`）、模板不支持所选硬件、互斥（如 `--backend` 与 `--accelerator` 同用）或对所选 kind 不适用的显式选项、坏范围 |
| 3 | 环境/前置条件不满足，尚未开始编码：FFmpeg 不可用、无可用后端、源/输出目录不可用等 |
| 4 | 用户停止/Ctrl+C/清理中断，尚有输入未完成；已发布文件保留 |

## 5. `session`：完整队列状态机

`session` 不建窗；状态只在当前存活进程。适合多文件各自剪辑/字幕、多任务排队、查看/编辑已完成任务、暂停/继续。交互终端显示 `anque>` 提示；管道输入同样可用；`--json` 时每行是 `result`/`error` 或事件对象。路径有空格用双引号包住，Windows 反斜杠是字面量。行首 `#` 为注释。

```text
Draft recipe:
  template h264-mp4        quality high|medium|low
  accelerator auto|nvidia|amd|intel|cpu   simple encoder choice; omit/auto recommended
  backend <exact-key>|auto                advanced exact key for scripts/agents
  resolution source|1080p  prores 422_hq             kind convert|remux|audio-only|video-only|separate|merge
  audio-format flac        loudness on|off           copy-video on|off
  target-size 50|off       name original|random_suffix|custom 成片 01        out D:\out
  concurrency 2            show
Draft files (ids printed by add):
  add "D:\a b\one.mp4" "D:\two.mp4"     remove 1            clear-draft
  probe 1 | probe path.mp4              trim 1 0..24        untrim 1
  subtitles 1 a.srt b.vrt               burn 1 on|off       subtitle-style 1 auto|unified
  remove-subtitles 1 0 1                subs list 1         subs extract 1 --stream 0 [--out D:\subs]
Sealed task queue:
  enqueue                  tasks                  task show 1          task remove 1
  check all|none           check 1 on|off         move 1 0             tasks-clear
  edit 1 ... save | cancel
Run control:
  start [task-id...]       pause | resume | stop        status | watch       wait
  log clear                redetect              help                 quit [--force]
```

- `add` 自动发现同名外挂字幕的规则与 GUI 一致；`enqueue` 把草稿队列冻结为一个任务并打印 id；之后再改草稿不影响已封存任务。`enqueue` 自动后端同样在冻结前真实试跑。
- 编码器选择与 `run` 同一套规则：`accelerator auto|nvidia|amd|intel|cpu` 按**当前**模板映射并立即真实试跑，成功才固定规范后端键；不可用/不支持就报错且保留原选择。所以先 `template hevc-mp4` 再 `accelerator intel`；`accelerator auto` 取消固定选择、恢复自动。`backend <精确键|auto>` 是高级入口，同样真实试跑，不能靠另一个参数绕过硬件可用性。之后把模板切到另一编码族时引擎会清除原固定后端、回到自动；同族换封装（如 `hevc-mp4` → `hevc-mkv`）保留。
- 任务完成后**留在原槽位**，`state:"completed"`，`completion:{done,failed}`；被停止后再 `start` 续跑剩余输入时，完成计数累计整个任务已发布与已失败的输入，只算最后一批的情况不会发生。再次 `start` 只跑本次勾选且未完成的任务。要重跑已完成/失败任务，用 `edit <id>` 进入工作副本改配方，`save` 后该任务重新 queued，再 `start`。`cancel` 放弃编辑并恢复原草稿。
- `subs extract <id> --stream N --out DIR` 的 `--out` 只决定这一次字幕导出的目录，不修改草稿的输出目录，后续 `enqueue`/成片仍写入草稿自己的 `out`。省略 `--out` 时导出到当前草稿输出目录，同样不覆盖同名已有字幕。
- `start` 后立即返回提示符，后台事件泵持续打印进度；`wait` 会阻塞直到当前这一轮真正结束（期间照常输出事件，管道里排在后面的命令也会等它结束后才执行）；没有活动运行时立即返回。`quit` 在运行中被拒绝；`quit --force` 请求停止、清理后退出；stdin EOF 会等活动运行结束再退出，退出码沿用最后一次运行（0/1/4）。
- `session` 运行中按 `Ctrl+C`（或控制台 Break）等同请求 `stop`：仍由引擎正常取消并清理本进程的 FFmpeg 子进程、丢弃未完成暂存，保留已发布成片，本次退出码为 4；空闲时 `Ctrl+C` 结束会话。暂停仍是冻结同一批活动子进程，不是磁盘断点；退出后不能续转被冻结的进程。
- 逐文件 `trim` 先真实探测该草稿源文件帧率/总帧，帧号末帧包含；拒绝越界。未完成/运行中状态机限制（如运行中不能改已封存任务）沿用引擎错误。

## 6. 安全、范围与验证

- 所有真正成片只走 `TaskQueue → prepare_batch → worker`：私有暂存、安全校验、不覆盖的原子发布。CLI 不提供覆盖/任意 FFmpeg 参数；`probe`/`list` 只读源；`extract` 不覆盖已有文件；`estimate` 只在临时目录写样片并清理。原片永远不改名、不改写、不删除。
- **编码后完整性校验默认关。** 在 GUI 右上角齿轮的设置里打开后，worker 会在编码后全量解码成品（以及编码中间段），核对视频帧数和音频样本是否完整；更严格，但长视频明显更慢。关闭时只跳过这些耗时的全解码计数，编码前元数据/首帧色彩探测、HDR→SDR 自动映射、FFmpeg 非零退出/失败检测、输出非空、目标大小硬上限、成品首帧色彩检查与私有暂存/不覆盖发布都照常执行；两遍目标大小的第一遍码率分析属于编码本身，不是完整性校验，始终执行。`run`/`session` 读取 GUI 已保存的 `verify_output_integrity` 偏好（引擎快照的 `settings.verify_output_integrity` 反映读取结果），不提供改写它的 CLI 参数，也不改写 GUI 配置。
- 不在 CLI：后台常驻 daemon、跨终端控制另一个 `run`、跨重启续转、自动更新、托盘/声音通知、Explorer 右键/打开并定位、主题/缩放、libmpv 预览。`--test-mode` 仍是 debug+`test-hooks` 专用测试接口，release 拒绝。
- 不做专业调参面板：只暴露内置模板/档位和人话结果选项；默认直接 `run 输入 --out 目录` 就得到正确的 H.264 MP4。

自动化验证命令：

```powershell
cargo test --offline --locked
cargo test --offline --locked --features test-hooks
cargo test --offline --locked --test cli_e2e -- --ignored --test-threads=1
cargo build --release --offline --locked
```
