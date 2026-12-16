# 资源出处与第三方声明

- 图片徽记、视频徽记、应用徽记和首屏底图均是本项目内手工重绘的 SVG；提交包括矢量源及其 ICO、PNG、JPEG 衍生文件。不打包参考图、原始截图、Windows 资源提取物、字体文件或用户媒体。
- 图标和启动页有用户提供的视觉参考。源树只包含重绘文件，不含参考图像数据。参考图的权属或公开分发授权未独立核实。公开仓库或公开发布应用前请维护者确认设计可以公开分发；有疑问则保留私有，或替换为无参考来源疑点的原创资源。
- `windows-rs` 从 crates.io 按 Cargo.lock 获取，许可证为 [MIT 或 Apache-2.0](https://github.com/microsoft/windows-rs)。Windows Media Foundation、WIC、Direct2D/D3D11 与字体均由系统提供，仓库不分发 Windows DLL 或字体。
- Rust 工具链及标准库来自 [Rust 官方](https://www.rust-lang.org/)，附 `notices/rust-MIT.txt` 及标准库组件的 `COPYRIGHT-library.html`。构建依赖以 Cargo.lock 为准；许可按其上游包说明（包括 Unicode 数据单独的条款）。不复制 Cargo 缓存或编译工具。
- Linux 交叉构建若使用 GNU/MinGW，保留 `notices/mingw-notices.txt`；Windows 原生构建则使用 SDK/VS C++ 工具链。公开分发的工具链和运行库许可由维护者核对，见 [Microsoft C++ 可再分发文件](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files)。
- 新候选 Setup 通过 NSIS 的 **zlib** 模式构建，相关出处随候选附带 `INSTALLER-NOTICES.md`。仓库不打包 NSIS 工具、解码器、安装包或 EXE。

本文不是项目授权。没有由维护者批准的项目级开源许可证。公开可见、选择开源许可证、允许再分发是三个不同决定。
