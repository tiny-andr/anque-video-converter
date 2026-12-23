---
name: encoder-quality-audit
description: 审计本仓库 FFmpeg 编码后端的参数语义与真实画质，定位硬件/CPU 输出发糊、涂抹、色带、过曝或档位异常，并在新增后端、调质量档、改目标大小参数后做实测验收。仅用于本项目。
---

# 编码器质量审计（项目内调试）

这是 Anque Video Converter 的**实测型调试 skill**，不是通用 code-review。目标是回答：
参数表里写的值，自带 FFmpeg 是否真按这个意思执行？实际成片是否达到该质量档应有的水平？

典型触发：默认 QSV 明显比 CPU 模糊；高质量只比中质量好一点；某硬件档体积或画质不随档位变化；新增/替换编码器；修改 `quality_args`、`target_video_args`、采样试编码；用户说“颜色对了但画面很肉”。

若问题是偏色、亮度映射或高光边缘，而不是细节丢失／块效应／过度平滑，先查 HDR 色调映射链路，不要拿 VMAF 掩盖色彩问题。

## 硬规则

1. **唯一真值是仓库自带的 `vendor/ffmpeg/ffmpeg.exe`**：先读 `-h encoder=<name>` 的实际枚举与范围，再对照 `src/formats.rs` 的 `ALL_BACKENDS`、`ENCODER_BACKENDS` 以及 `src/target_size.rs::target_video_args`。不靠厂商命名习惯猜。
2. **参数存在 ≠ 参数生效**：有些组合被硬件静默忽略或只在大分辨率生效；看体积、指标，必要时看码流/帧。
3. **指标 + 实际编码后的眼睛检查都要做**：单帧、raw filter 输出或缩略图会漏掉编码器的时间域涂抹。必须看实际成片的 100% 裁切。VMAF 是相对参照的分数，不是绝对画质证书。
4. **一次只改一个维度**：preset、质量数值、码控模式、lookahead 分轮测。不要同时换框架和档位后宣称因果。
5. **不可用的后端只能标未实测**：本机 NVENC/AMF（以及部分机器的 AV1 QSV）不能用时，可以做静态语义核对，不能编造画质数据或声称已验收。
6. **原片只读，产物只写 `tmp/`**：审计输出统一放 `tmp/encoder-quality-audit/`，收尾删除 MB 级临时文件。真实私有媒体路径不得进入受版本控制文件。
7. **内存也是验收项**：lookahead、多帧缓冲、GPU/共享显存驻留要报告；不要为了 0.05 VMAF 无限加深缓冲。

## 已知高危点（先查这些）

- **QSV 的数字 preset 是反的**：`7=veryfast，6=faster，5=fast，4=medium，3=slow，2=slower，1=veryslow`。曾经 H.264/HEVC/AV1 QSV 全写 `-preset 7`，导致“高质量档”仍是快速低质模式。改完后用 `-preset 1`。
- **NVENC 的 p 值方向与 QSV 相反**：`p1` 最快，`p7` 最慢/最重质量；`-cq` 越低越高质量。现有三档 p7 + hq + CQ 34/28/22 静态方向正确，不能把 QSV 的修正机械套到 NVENC。
- **AMF 用命名 `-quality quality`，不是数字反转**：三档 QP 34/28/22 越低越高质量。bundled FFmpeg 还提供 `high_quality` 命名档，是可实测的调优候选，不是已证实的 QSV 式 bug；HEVC 等编码器的 SDK 数字常量不能跨 codec 比大小。
- **`-global_quality`、`-crf`、`-cq`、`-qp` 都是越低越高质量，但压缩工具/码控模式不同**；量纲不同，跨编码器抄数值无效。
- **固定码率/目标大小模式独立于质量档**：`target_video_args` 会替换整套 rate-control，必须单独审 preset、VBR 上限、缓冲与实达体积；修了档位参数不代表目标大小没坑。
- **lookahead 不是免费参数**：QSV 实测有效，但会增延迟与帧缓冲；且某些组合（如 lookahead + extbrc 的某组值）可能异常增大码流。逐项验证。
- **CPU 路径的特意妥协**：`libx265` 的 `bframes=0` 是绕开 segment 丢帧的既有修复，不是写得差；`CRF` 档位与 preset 也不要与硬编码的 preset 数值混淆。

更完整案例和当前实测结论见 `references/backend-notes.md`。

## 标准流程

### 1. 固定输入与证据

先只读探测用户给的成片：字节数、编码器字符串、profile、pix_fmt、分辨率、帧数、实际码率、SDR/HDR 标签。确认比较的是同源、同帧数、同色调映射、同分辨率、同帧率；否则先修对照条件。

- 用户说“默认 QSV 差”：恢复默认配置的 H.264 MP4、源分辨率、中质量，别先换成高档再诊断。
- 若只有旧 exe 成片、没有当前源码产物：旧成片可用于确认现象；修复验收必须用新编译程序或同参数直编复现。
- 色调映射基准用同一滤镜链；编码画质审计不应同时改色调曲线。

### 2. 静态参数语义核对

```bash
# 列出项目所有后端及其 codec，再取每个 encoder 的 help 摘录
python .claude/skills/encoder-quality-audit/scripts/encoder_facts.py

# 单查一个（重点看 preset 枚举顺序与私有参数）
vendor/ffmpeg/ffmpeg.exe -hide_banner -h encoder=h264_qsv 2>&1 | sed -n '1,90p'
rg -n '"(h264|hevc|h264_intel|hevc_intel|av1)_?(intel|nvidia|amd|cpu)?"|global_quality|look_ahead|"-preset"' src/formats.rs src/target_size.rs src/estimate.rs
```

逐项记录：选项是否正确、枚举方向、质量轴方向、组合是否受支持、各档只应移动哪一个值、`knob_summary_for` 是否还写着旧 preset/旧模式、探测命令 `ffmpeg::probe_backend` 用 Medium 参数是否真能启动。

### 3. 受控变体矩阵与真实编码

以 CPU 高质量成片为参照（同源、同映射、同帧数；最好是 libx264 `-preset medium -crf 18` 或更接近无损的等价物），一次只测一组变量。对旧配置先复现，再改 preset，再加 lookahead，再扫质量数值。

```bash
export ANQUE_AUDIT_SOURCE="/path/to/short-HDR10-sample.mp4"     # 短合成片或小样，绝不整部电影
export ANQUE_AUDIT_REFERENCE="/path/to/cpu-high-SDR-reference.mp4"
export PYTHONUTF8=1

python .claude/skills/encoder-quality-audit/scripts/benchmark_variants.py \
  --source "$ANQUE_AUDIT_SOURCE" --reference "$ANQUE_AUDIT_REFERENCE" \
  --codec h264_qsv --filter-preset project-hdr10-demo \
  --variant old_medium="-preset 7 -global_quality 28" \
  --variant new_medium="-preset 1 -global_quality 22 -look_ahead 1 -look_ahead_depth 10"
```

- `project-hdr10-demo` 是当前 HDR10→SDR 演示滤镜链（Reinhard m2、desat16、按源 `MaxCLL/100` 的显式 peak；演示片 4000 nit 得 peak=40）。其他 HDR 源请传 `--vf "<与应用相同的滤镜>"` 并加 `--sdr-tags`；普通 SDR 用 `--filter-preset none`（或显式 `--vf` 加 `--sdr-tags`）。脚本不会替你猜源片 metadata 或色度标签。
- 变体必须用引号包住完整参数串；脚本在 `tmp/encoder-quality-audit/<run-id>/` 留存成片、命令摘要和 TSV，便于抽帧复看。
- CPU 编码对比可加 `--threads 6` 限制后台占用；不要同时在用户机器上起大量并发编码。
- 输出表至少看：体积、码率、耗时、VMAF、PSNR avg、SSIM-Y。记录相对参照的分数，不把 100 当源片真值。

### 4. 实际成片抽帧目检

用 audits 目录中把旧档、新中档、新高档、CPU 中档、CPU 高档放在一起。抽取同一时间戳；不要只看整帧缩小图。

```bash
python - <<'PY'
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
import os
d=Path(os.environ.get("ANQUE_AUDIT_DIR","tmp/encoder-quality-audit/latest"))
names=["old_medium","new_medium","new_high","cpu_medium","cpu_high"]
# 先用各自成片 ffmpeg -ss <T> -frames:v 1 -update 1 <d>/<name>.png 抽帧；裁切坐标按样本调整
for tag,box,scale in [("edge",(850,330,1070,480),3),("detail",(720,700,1240,960),2)]:
    w=(box[2]-box[0])*scale; h=(box[3]-box[1])*scale
    canvas=Image.new("RGB",(2*w+18,3*(h+34)+12),(24,24,24)); draw=ImageDraw.Draw(canvas)
    for i,n in enumerate(names):
        im=Image.open(d/(n+".png")).convert("RGB").crop(box).resize((w,h),Image.Resampling.NEAREST)
        x=6+(i%2)*(w+6); y=6+(i//2)*(h+34+6)
        canvas.paste(im,(x,y)); draw.text((x+3,y+h+3),n,fill=(240,240,240))
    canvas.save(d/(tag+"_crops.png"))
PY
```

看图重点：亮源/文字/几何边是否被抹平或出现块状抖动；细密反光、发丝、草叶是否像塑料；暗部渐变是否出现色带；高光是否整体变白却仍保留层次；锐化硬边/振铃是否反而过冲。色彩和亮度问题不计入本 skill 的编码器结论，先排除映射。

### 5. 收敛与落地

- 用**不取巧的默认路径**验收：默认模板、默认中档、分辨率 Source、一个普通用户只点开始。不要拿低分辨率/极短测试夹具通过冒充真实 1080p 观感。
- 画质、体积、耗时、内存都记录；VMAF 边际收益很小时选更低缓冲、更小体积的方案。QSV `lookahead_depth=10` 在 1080p NV12 约 31 MB 帧缓冲，4K 约 124 MB，要主动披露。
- 改 `src/formats.rs` 同步检查 `knob_summary_for`、旧 AV1 兼容表、`tests/core.rs`、`tests/formats_core.rs`；改 `target_video_args` 同步测试并跑目标大小真跑。
- 新增回归测试锁定**语义**：例如“不得出现 preset 7”“必须 veryslow + 有界前瞻”“High 的量化值低于 Medium”。不要只断言数组长度。
- 默认验证与真跑按仓库 `AGENTS.md`：`cargo test --offline --locked`、涉及 test-hooks 时再套件、真实 E2E（p1/hdr2sdr/目标大小），最后必须 `cargo build --release --offline --locked --features bundled`；只跑 debug/测试不算交付。
- 报告时说清：哪些后端本机实测、哪些只做了静态核对、哪些不可用；给出指标、目检结论、默认是否变化、是否需重启旧进程。未经本轮同意不 commit。

## 参考

- `references/backend-notes.md`：当前后端的实测坑位、2026-12-24 QSV 案例数据、盲区清单。
- `scripts/encoder_facts.py`：解析后端表并摘录自带 FFmpeg 的 encoder 选项/枚举。
- `scripts/benchmark_variants.py`：受控变体真实编码 + PSNR/SSIM/VMAF + TSV。
