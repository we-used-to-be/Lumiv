# 参与 Lumiv

欢迎通过 [Issues](https://github.com/we-used-to-be/Lumiv/issues) 报告故障、建议功能或指出文档问题。安全问题请按 [安全反馈说明](SECURITY.md) 私下沟通。

## 提交反馈

- 先搜索相同问题。说明 Windows 版本、Lumiv 版本、安装方式和能稳定触发问题的最少步骤。
- 同为 MP4 的文件可能使用不同编码。播放问题请尽量提供视频编码、音频编码、分辨率以及系统播放器能否播放。
- 只分享有权公开的最小样例，遮去截图中的用户名和私人文件名。

## 准备改动

请确认自己有权按 [GPL-3.0-only](LICENSE) 提交改动。涉及第三方代码或设计时，请注明出处、许可证和修改内容，保留必要的版权声明。不要引入来源不明的素材或第三方二进制文件。

1. 阅读 [构建说明](README.md#验证和构建)。将改动限定在一个问题，修改行为时补充对应测试。
2. 新增文件时同步更新 `scripts/files.txt`。重命名、删除或更新美术资源时，按 [维护指南](docs/maintenance.md) 保留历史路径和摘要。
3. 在 x64 Native Tools Command Prompt 中执行 `python scripts\check.py`。涉及程序资源或链接配置时，再执行 `python scripts\release.py --windows-build-only`。
4. 说明改动原因、测试环境和结果。涉及播放、文件关联、安装或界面的改动，请分别列出实机验证范围和未测试项。
