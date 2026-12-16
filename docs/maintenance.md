# 推送与发版检查

## 上传或推送前

1. 在独立的 Lumiv Git 工作目录运行 `python scripts/check.py`。它按 `scripts/files.txt` 核对准确文件集，核对图标与底图 SHA-256，扫常见密钥、个人机路径和非预期二进制，再执行版本一致性、安装关联清单、Rust 格式和完整测试。配有相应依赖缓存时可加 `--offline`。
2. 如果经常从 Git 推送，可主动运行 `python scripts/check.py --install-hook`。它只写这个仓库的本地 Git 钩子，不覆盖已有钩子，不改全局配置。钩子检查要推送的 HEAD 和新引入的提交，不仅是最终目录；校验范围不含任意归档、端到端 DLP 或所有形式的凭证。维护者仍需人工审查。
3. **GitHub 网页上传不会调用本地 Git 钩子**。网页上传前先跑上述命令，再严格按文件清单提交，将 `.github/workflows/`、`.githooks/`、`.gitattributes`、`.gitignore` 等隐藏路径逐一核对。不要把仓库候选 ZIP 本身作为源代码提交；不要上传构建输出、参考图、媒体、日志或用户配置。钩子安装命令会补可执行位，不依赖网页上传时保留 Unix 权限。
4. 首次提交到 main 后，等 **Verify / Windows checks** 实际跑通，再在 GitHub 设置中把 **Windows checks** 设为合并必过检查。日常改动走 PR；分支规则未开启前，工作流是提交后的检查，不会拦截网页上传。Actions 只读仓库；不要为检查工作流配置发布密钥。若账户/仓库支持，可单独启用平台的 secret scanning/push protection。

### 资产更新和路径退役

- 替换图标或底图时，只在 `scripts/assets.sha256` 保留一条当前 `SHA-256  路径`，将已审核过的旧摘要移为 `retired SHA-256  路径`（摘要和路径之间始终是两个空格）。历史可以保留多条已审核旧摘要。
- 删除或改名时，将旧路径在 `scripts/files.txt` 的清单行改为 `retired 路径`；如旧文件有资产摘要，将对应摘要行改为 `retired SHA-256  路径`。新增或改名后的当前路径仍单独登记。
- 当前提交不接受退役路径或旧资产摘要。只有祖先提交可按上面明确保留的路径和摘要复核；不会信任历史提交自行提供的清单。历史文本（包括已删除的文字、完整 SVG、提交说明）照样扫描，退役不等于绕过。
- 只保留原先已审核的路径、已知良好的旧资产摘要。历史发现已经入库的秘密时，先撤销或轮换，再审查需清理的历史，不应只追加一次删除提交或写入豁免。依赖漏洞检查和敏感内容审计不应只依赖此轻量规则。

## 生成候选，人工决定何时发布

1. main 通过 Verify 后，手动运行 **Build release candidate**，仅限 main。也可在开发者命令行执行 `python scripts/release.py --makensis "<路径>/makensis.exe" --sevenzip "<路径>/7z.exe"`。
2. 构建过程重新检查已提交的完整历史、格式、测试与版本，用保留 PE 图标资源的 Windows x64 程序生成便携 ZIP 和离线 Setup。校验静态依赖、版本、索引、Setup 用户权限声明，测试两种压缩包，并将解出的 Setup 内程序与便携版逐字节核对。GitHub 候选有 commit、目标、Rust 版本和 SHA-256 清单；留存 7 天，不会创建 tag 或发布。
3. 下载同一次构建的候选到 Windows 实机。解压便携包试启动、开图和 H.264/AAC MP4；对照快捷键、折叠动画、缩放、倍速、跳转、全屏。安装包另外核对首次安装、覆盖升级、正常卸载、默认应用不变、用户媒体及偏好保留。工具链不同的构建不能用文件大小或字节一致性代替这次实机验收。
4. 确认素材、第三方通知、公开范围、签名状态与实机结果后，再由维护者决定是否建 tag、上传经核对的同一批产物和发布文本。纯源码无项目开源许可证，并不自动授予下游开源分发权。

CI 依赖 GitHub 提供的 [windows-2022 镜像](https://github.com/actions/runner-images/blob/main/images/windows/Windows2022-Readme.md)。Action 固定到官方提交，Rust 工具链固定到 1.100.1；镜像的 MSVC、Windows SDK/NSIS 仍会变化。检查遵循 [GitHub Actions 安全指南](https://docs.github.com/en/actions/reference/security/secure-use)。
