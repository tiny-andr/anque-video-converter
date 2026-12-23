# 后端实测与静态核对笔记

本页是排查线索，不是永久规格。FFmpeg 或参数表变化后重新跑 `encoder_facts.py` 和真实编码；数值来自短合成样片，不能当作所有内容的固定画质承诺。

## 目录

- [QSV：已实测的编号反转](#qsv已实测的编号反转)
- [NVENC：静态核对通过，编号方向与 QSV 相反](#nvenc静态核对通过编号方向与-qsv-相反)
- [AMF：不是编号反转；代码选了 quality，并非 bundled FFmpeg 提供的最强档名](#amf不是编号反转代码选了-quality并非-bundled-ffmpeg-提供的最强档名)
- [其它项目相关边界](#其它项目相关边界)

## QSV：已实测的编号反转

旧代码在 `av1_qsv`、`h264_qsv`、`hevc_qsv` 都写 `-preset 7`。自带 FFmpeg 9.1 的调试级 help 明确给出：

`7=veryfast → 6=faster → 5=fast → 4=medium → 3=slow → 2=slower → 1=veryslow`

所以旧值等于主动选最快模式。H.264 中档在 1080p25 HDR 合成片实际成片可见发糊；不能靠 `-epic` 之类不存在的选项或界面标签补救。

当前 `src/formats.rs`：

| 后端 | 档位 | preset | 质量值 | 前瞻 |
|---|---|---|---|---|
| h264_qsv | low / medium / high | 全部 1 | GQ 28 / 22 / 18 | 开，深度 10 |
| hevc_qsv | low / medium / high | 全部 1 | GQ 28 / 24 / 20 | 开，深度 10 |
| av1_qsv | low / medium / high | 全部 1 | GQ 34 / 28 / 22 | 未加；本机运行时探测不支持，未实测定档 |

- `-global_quality` 越低质量越高；表中的低/中/高是相对档位命名。H.264 新中档比旧高档更强，是为了不改默认设置也让默认用户受益。
- H.264 实测（同一开发机、同一 10 秒合成片，参照为 libx264 medium CRF18 的 CPU 高档成片）：旧中档 preset7/GQ28 约 0.548 MiB、VMAF 90.70；新中档 preset1/GQ22/LA10 约 1.463 MiB、VMAF 95.676。VMAF 是“相对压缩过的参照”的分数，不是与无损源对比。
- H.264 收敛扫描（preset1 + LA10，逐项独立编码）：GQ28 约 0.667 MiB、VMAF 94.133；GQ24 约 1.093 MiB、VMAF 95.280；GQ22 约 1.463 MiB、VMAF 95.676；GQ20 约 2.045 MiB、VMAF 95.794。继续加码收益递减、体积继续增长。高质档代码选 GQ18，最终档位组合未单独复测；不要把 depth40 下 GQ18 的旧数据当作 depth10 实测值。
- LA 深度扫描（H.264 GQ24）：深度 4/8/10 约 0.919/1.074/1.093 MiB、VMAF 95.118/95.257/95.280；深度 10/12/16 结果近乎相同，选 10 更省帧缓冲。
- HEVC 实测：旧 preset7/GQ28 约 0.299 MiB、VMAF 93.25。preset1 + LA10 的扫描：GQ30 约 0.271 MiB、VMAF 92.81；GQ24 约 0.522 MiB、VMAF 94.95；GQ20 约 0.829 MiB、VMAF 95.64。代码的中档 GQ24、高档 GQ20 已复测，低档 GQ28 是插值选档，不把邻档数字冒充它的实测。后续调整档位应重新产出整张表。
- QSV 的 `-look_ahead 1 -look_ahead_depth 10` 实测有效；`-extbrc 1 -mbbrc 1` 与前瞻叠加曾出现码流暴涨到约 45 MiB，不能未经测量组合开启。`-rdo 1`、`-low_power 0`、单独 extbrc 在当轮设置未见收益。
- 目标大小模式走 `target_video_args`，不是 `quality_args`。QSV 单 pass VBR 已改为 preset1，并保留 `-b:v`/`-maxrate`/`-bufsize`；只加 preset 不经真实目标大小编码验证仍不算完成。不要在没有实测的情况下把 lookahead 一并塞进目标大小。

## NVENC：静态核对通过，编号方向与 QSV 相反

检查范围：`src/formats.rs` 的 `av1_nvenc`、`h264_nvenc`、`hevc_nvenc` 三档及 `src/target_size.rs` 的 NVENC 分支。依据是仓库自带 `vendor/ffmpeg/ffmpeg.exe`（9.1 gyan essentials）的调试级 encoder help，以及 FFmpeg `n9.1` 的 `nvenc_h264.c`、`nvenc_hevc.c`、`nvenc_av1.c`；没有执行 NVENC 实机画质编码。

- 三个编码器均选 `-preset p7`。help：`p1=fastest (lowest quality)`，逐级到 `p7=slowest (best quality)`。所以 p7 是偏质量的慢档，不是 QSV 式误选最快档。
- 三个编码器均通过 `-tune hq` 选 High quality；AV1 的 help 也确认 `hq` 有效（另有 `uhq` 可作为后续实测候选，但不应仅凭名字直接替换）。
- `-rc vbr -cq 28 -b:v 0`：help 将 `cq` 描述为 VBR rate control 下的目标质量值；H.264/HEVC 范围 0–51，AV1 范围 0–63，0 表示自动。三档 `low/medium/high` 对应 CQ `34/28/22`，数值递减、质量要求递增，方向一致。不能把 AV1 的 CQ 数值范围当成与 H.264/HEVC 完全相同。
- 目标大小模式用 `-preset p7 -rc vbr -b:v <目标> -tune hq` 并带 maxrate/bufsize；它不使用 CQ，所以不能用 CQ 档位结论替代目标大小实测。
- 静态上未发现“把最低质量预设误当最高”这种性质的问题。实际画质、闭源驱动对 p7/hq 的支持与编码效率仍需在 NVIDIA 机器上用成片验证。

## AMF：不是编号反转；代码选了 quality，并非 bundled FFmpeg 提供的最强档名

检查范围：`av1_amf`、`h264_amf`、`hevc_amf` 与目标大小 AMF 分支。依据同上；未在 AMD GPU 上运行编码。

自带 FFmpeg 9.1 对命名常量的调试输出（不能只看 `<int>` 范围）：

| codec | `quality` | `balanced` | `speed` | `high_quality` |
|---|---:|---:|---:|---:|
| h264_amf | 2 | 0 | 1 | 3 |
| hevc_amf | 0 | 5 | 10 | 15 |
| av1_amf | 30 | 70 | 100 | 0 |

- 表内数字是 AMF SDK 常量数值，**不同 codec 不能按数值大小横向比较**。FFmpeg 源码把这些名字分别映射到对应的 `AMF_VIDEO_ENCODER_*_QUALITY_PRESET_*` 枚举并下发给编码器。当前代码写的是命名值 `-quality quality`，不是 `-preset 7` 那类凭数字猜测。
- 三个 AMF 后端在三档都用 `quality` preset，档位只移动量化参数：low/medium/high 的 `qp_i`、`qp_p`（H.264 还有 `qp_b`）为 `34/28/22`。H.264/AV1 范围 0–51；HEVC 的对应 AMF QP 范围受驱动映射，help 列至 51。量化参数越低通常细节保留越多、码率越高；不存在“高值反而高质量”的反转。
- 潜在可调点，不等于已证实画质 bug：bundled FFmpeg 还列出 `high_quality` 命名值，而代码目前统一用 `quality`。对 H.264 和 AV1，`high_quality` 是独立的更高档命名；HEVC 常量数值看起来反直觉，应由 SDK 名称/实测解释，不能仅按数大小断言。是否真的更清晰、是否所有 AMD GPU/驱动接受、耗时/内存增加多少都未知，不能把它们改名为 `high_quality` 后就宣称画质提升。
- 目标大小模式用 `-quality quality -rc vbr_peak -b:v ... -maxrate ... -bufsize ...`；三种 AMF 编码器 help 均列出 `quality` 与 `vbr_peak`，没有沿用 CQP 的 qp 参数。这里同样没有实测结论，只确认参数名和三档方向无误。

## 其它项目相关边界

- CPU H.264 libx264：preset medium，CRF low/medium/high = 28/23/18，越低越高质量；CPU 路径作为视觉与指标参照，但不代表无损。
- CPU HEVC libx265：preset medium，CRF 32/26/22，且显式 `bframes=0` 是防 segment 分片丢帧的既有措施，不应为了压指标删掉。
- AV1 QSV 的空缺：编号已修但 lookahead 运行时探测不支持，本轮没有 AV1 硬件端到端验收数据；别写与 H.264/HEVC 同等确定性的结论。
- QSV/编码器发糊是空间细节与时间预测质量问题；色调映射高光边缘的亮圈已在 HDR 模块通过真实成片调参处理。两类问题同时出现时分开验证，不混为一个根因。
