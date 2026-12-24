# 开发说明

产品方向见 [PRODUCT.md](PRODUCT.md)，视觉基调见 [DESIGN.md](DESIGN.md)。当前行为以 `src/`、`tests/`、`build.bat`、`update.json` 为准；这里只留代码和测试表达不了的规则。

## 构建与验证

- 默认验证：`cargo test --offline --locked`。
- CLI：`anque_video_converter.exe -h`、`formats`、`run`、`session` 等显式命令是正式功能，默认与 release 都编译，不依赖 `test-hooks`；完整手册见 [docs/CLI.md](docs/CLI.md)。CLI 只读 GUI 偏好（输出目录/并发/语言），不写配置；转码只经正式 `engine` 与 `worker`。
- 发行构建：`build.bat`。带 `test-hooks` 的可执行文件只允许 debug 构建（`target\debug\anque_video_converter.exe`）；`build.rs` 会让 release + `test-hooks` 直接编译失败，`target\release` 只存放正式发行构建。
- 捆绑的 FFmpeg、libmpv 只放 git 忽略目录；发行包保留 MIT 与 FFmpeg GPLv3 许可说明。

## 不可交易的边界

- 原文件只读，成片绝不覆盖已有文件。别为了让测试变绿放宽安全断言。
- 暂停只是当前进程里的冻结，不是磁盘检查点；不要宣传成跨重启续转或释放内存。硬件编码器冻结行为未全面验证。
- 唯一联网是更新：静态 HTTPS 清单，用户触发后再下载 exe。不要加入遥测、账号、上传或 GitHub API。
- 没有代码签名；更新信任来自 HTTPS 清单与 SHA-256，不要写成 Authenticode 验签。

## 发布（维护者）

1. 只改 `Cargo.toml` 的 `version`，让测试报出的同步点一起对齐。
2. 先上传不可变资产：原始 `dist\anque_video_converter.exe` 给应用内更新，安装包给新用户。资产 URL 带版本号，发布后不复用。
3. 用最终分发的原始 exe 计算 `sha256` 与 `size`，更新 `update.json` 和三语 notes，最后提交并推送清单。清单最后生效，出错时回滚清单即可停止提示。
4. 不改已发布清单的语义；notes 写给从任意旧版直接升上来的用户。
