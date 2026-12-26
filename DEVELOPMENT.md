# 开发说明

产品方向见 [PRODUCT.md](PRODUCT.md)，视觉基调见 [DESIGN.md](DESIGN.md)。当前行为以 `src/`、`tests/`、`build.bat`、`update.json` 为准；这里只留代码和测试表达不了的规则。

## 构建与验证

- 默认验证：`cargo test --offline --locked`。
- CLI：`anque_video_converter.exe -h`、`formats`、`run`、`session` 等显式命令是正式功能，默认与 release 都编译，不依赖 `test-hooks`；完整手册见 [docs/CLI.md](docs/CLI.md)。CLI 只读 GUI 偏好（输出目录/并发/语言），不写配置；转码只经正式 `engine` 与 `worker`。
- 发行构建：`build.bat`。带 `test-hooks` 的可执行文件只允许 debug 构建（`target\debug\anque_video_converter.exe`）；`build.rs` 会让 release + `test-hooks` 直接编译失败，`target\release` 只存放正式发行构建。
- 捆绑的 FFmpeg、libmpv 只放 git 忽略目录；安装包内附仓库根目录的 MIT `LICENSE` 与 FFmpeg GPLv3 `FFmpeg-LICENSE.txt`；`dist\` 只输出 Windows 安装包，不复制或生成任何其他文件。

## 不可交易的边界

- 原文件只读，成片绝不覆盖已有文件。别为了让测试变绿放宽安全断言。
- 暂停只是当前进程里的冻结，不是磁盘检查点；不要宣传成跨重启续转或释放内存。硬件编码器冻结行为未全面验证。
- 唯一联网是更新：静态 HTTPS 清单，用户触发后再下载 exe。不要加入遥测、账号、上传或 GitHub API。
- 没有代码签名；更新信任来自 HTTPS 清单与 SHA-256，不要写成 Authenticode 验签。

## 发布（维护者）

1. 只改 `Cargo.toml` 的 `version`，让测试报出的同步点一起对齐（`update.json` 的 `version` 必须同步，`docs_contract` 会检查）。
2. 跑 `build.bat`，只得到 `dist\AnqueVideoConverter-Setup-<version>.exe`。
3. 创建 tag 与 GitHub Release，只上传这一个安装包。不发布、不上传单文件独立版 exe（不要把 `target\release\anque_video_converter.exe` 作为 Release 资产），Release 也不挂许可证 txt。资产 URL 带版本号，发布后不复用。
4. 新用户一律从 Release 下载最新安装包；`update.json` 只保留版本与三语 notes，不再指向可下载的单文件 exe。

## 发布记录

v1.1.1 发布（2026-12-25）：`main` 推送并创建轻量标签 `v1.1.1`，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.1.1> 为 Latest（非 draft、非 prerelease）。本次新增原生无界面 CLI（同一主程序支持探测、估算、`run`、`session` 与三语帮助），以及按模板映射的 `--accelerator auto|nvidia|amd|intel|cpu` 人类友好编码器选择和真实本机推荐。`cargo test --offline --locked` 全绿（库 204 通过 / 3 忽略、主程序 4、CLI 23、核心集成 69、文档契约 3、引擎契约 6，其余既有可选端到端项忽略）；`build.bat` 使用 `--features bundled` 完成发行构建与 Inno Setup 编译。Release 资产包含 `AnqueVideoConverter-Setup-1.1.1.exe`（67,317,480 字节，SHA-256 `f740e58d1be9dbb162eeba5fab0c622c1876c7e20805ed2692a23f9d705a623c`）、`anque_video_converter.exe`（119,981,056 字节，SHA-256 `b3304973a1fcd902364f3aca83fe8446818bc5c7cd7f030b8937380e3d6bd97f`）及三份许可说明。`update.json` 指向原始 exe，其大小与摘要须与 Release 资产和清单一致。发行原始 exe 实测 `--version` 输出 `1.1.1`、中文帮助包含 `--accelerator`，真实合成样片经 `--template hevc-mp4 --accelerator intel --quality low` 转码成功，成片探测 50 帧 / 25 fps / AAC。

v1.1.2 发布（2026-12-26）：`main` 推送并创建轻量标签 `v1.1.2`，GitHub Release <https://github.com/tiny-andr/anque-video-converter/releases/tag/v1.1.2> 为 Latest（非 draft、非 prerelease）。本次补齐出队前预检与失败说明，开始按钮与入队共用不可变任务快照并在编码器探测完成前自动等待；新增逐文件详情与多失败列表、失败项另起新任务重跑、自然排序导入与安全目录遍历、字幕草稿应用/移除与按当前帧设置剪辑边界，并为核心控件加入 UI Automation 无障碍支持；CLI 人类可读说明支持三语。`cargo test --offline --locked` 全绿（库 235 通过 / 3 忽略、主程序 4、CLI 24、核心集成 70、文档契约 3；其余测试二进制通过，既有可选端到端项保持忽略）；`build.bat` 使用 `--features bundled` 完成发行构建与 Inno Setup 编译。Release 资产包含 `AnqueVideoConverter-Setup-1.1.2.exe`（67,445,716 字节，SHA-256 `3ff2a1019c1ee540f9d9e28d076620d601b7d8a20625d937fe356efb49cdca48`）、`anque_video_converter.exe`（120,419,328 字节，SHA-256 `8a3513d490afef7bb4b0867083823b58ce96d96f3ed4e19f790ade48cb514da3`）及三份许可说明。`update.json` 指向原始 exe，其大小与摘要须与 Release 资产和清单一致；发行原始 exe 实测 `--version` 输出 `1.1.2`。
