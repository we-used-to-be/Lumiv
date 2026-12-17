# 资源出处与第三方声明

- 据维护者确认，图片和视频文件图标、应用徽标及启动页背景的参考设计均由 GPT 生成。仓库包含据此重绘的 SVG 和导出的 ICO、PNG、JPEG，不包含原始参考图、Windows 资源提取物或字体文件。
- `assets/lumiv-start.png` 是 Windows 上运行 Lumiv 时截取的默认启动页，不含用户媒体。
- `assets/lumiv-photo.jpg` 和 `assets/lumiv-video.jpg` 是 Lumiv 在 Windows 上的看图和播放截图。照片为 Bonnie Moreland 的 [Lake Mountain Landscape](https://commons.wikimedia.org/wiki/File:Lake_Mountain_Landscape.jpg)（CC0），视频画面来自 [MDN 的 CC0 示例 Flower](https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4)。
- 仓库和源码包仅包含上述界面截图，未打包原始测试照片或视频。
- `windows-rs` 从 crates.io 按 Cargo.lock 获取，许可证为 [MIT 或 Apache-2.0](https://github.com/microsoft/windows-rs)。Windows Media Foundation、WIC、Direct2D/D3D11 与字体均由系统提供，仓库不分发 Windows DLL 或字体。
- Rust 工具链及标准库来自 [Rust 官方](https://www.rust-lang.org/)，附 `notices/rust-MIT.txt` 及标准库组件的 `COPYRIGHT-library.txt`（由 Rust 工具链原版 HTML 转为文本，保留正文和外部链接）。构建依赖以 Cargo.lock 为准；许可按其上游包说明（包括 Unicode 数据单独的条款）。发布源码包的 `vendor/` 目录包含锁定的依赖及其上游许可，包括 Windows 各架构的导入库。源码包不携带本机 Cargo 配置、凭证或编译工具。
- Linux 交叉构建若使用 GNU/MinGW，保留 `notices/mingw-notices.txt`；Windows 原生构建则使用 SDK/VS C++ 工具链。公开分发的工具链和运行库许可由维护者核对，见 [Microsoft C++ 可再分发文件](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files)。
- 新候选 Setup 通过 NSIS 的 **zlib** 模式构建，相关出处随候选附带 `INSTALLER-NOTICES.md`。仓库不打包 NSIS 工具、解码器、安装包或 EXE。

项目自身采用 [GPL-3.0-only](../LICENSE)，适用范围见[项目许可与品牌说明](../notices/Lumiv.md)。下列第三方材料保留原许可。

## 按版本核对第三方声明

| 来源 | 仓库中的材料 | 更新时的核对位置 |
| --- | --- | --- |
| Rust 1.100.1 标准库 | [组件及版权清单](../notices/COPYRIGHT-library.txt)、[MIT 原文](../notices/rust-MIT.txt) | `rustc --print sysroot` 下的 `share/doc/rust/COPYRIGHT-library.html` 和 `share/doc/rust/licenses/MIT.txt`，需安装 rust-docs |
| windows / windows-core 0.58.0 | [Microsoft MIT 原文](../notices/windows-rs-MIT.txt) | Cargo 下载的 `windows-0.58.0/license-mit` |
| NSIS 安装存根 | [安装包声明](../notices/INSTALLER-NOTICES.md) | 核对实际 NSIS 版本、压缩方式和附加插件 |

Rust 标准库版权归各贡献者。工具链随附的 MIT 文本首行版权字段使用模板占位符，仓库保留原文，具体归属见配套的组件及版权清单。构建宏依赖中的 `unicode-ident` 1.0.27 另有 Unicode 数据许可。更新依赖时应区分仅用于构建的工具、实际链接的代码以及随包分发的文件。
