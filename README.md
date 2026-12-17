# Lumiv

[English](README_EN.md) · [版本记录](CHANGELOG.md) · [问题反馈](https://github.com/we-used-to-be/Lumiv/issues) · [参与项目](CONTRIBUTING.md)

**基于 Rust 编写的极简、极轻、极速的 Windows 图片与视频一体查看器**

Lumiv 使用 Windows 原生图形和媒体接口。**主程序仅 917 KiB**，运行时无需联网。拖入文件即可浏览同一文件夹中的图片或视频，不写回原文件，也不会自动更改默认应用。

| 0.1.0 · Windows 11 | 窗口出现 | 内容显示 |
| --- | ---: | ---: |
| 启动页 | **131 ms** | **208 ms** |
| JPEG · 550 × 368 | 124 ms | 178 ms |
| MP4 · 1080p60 H.264 | 152 ms | 579 ms |
| JPEG · 10109 × 4542 | 126 ms | 613 ms¹ |

两列均从启动程序开始计时。每项预热后独立启动 9 次，取中位数。内容显示时间由[脚本](scripts/benchmark.py)采样估算，实际表现因设备和文件而异。

¹ 大图的内容显示时间取含预发布构建在内的 3 批测试中最低的批次中位数。其余数据来自 0.1.0 构建。

## 支持的格式

| 类型 | 文件格式 | 说明 |
| --- | --- | --- |
| 常用图片 | JPG、JPEG、JFIF、PNG、BMP | 支持缩放和平移 |
| 动图与多页图片 | GIF、TIF、TIFF | 仅显示首帧或第一页 |
| 其他图片 | WebP、HEIC、HEIF、AVIF | 需要相应的 Windows 解码器 |
| 常用视频 | MP4、M4V、MOV、MKV | 优先推荐 H.264 视频和 AAC 音频 |
| 其他视频 | WebM、AVI、WMV、MPG、MPEG | 能否播放取决于容器和编码 |

仅打开本地文件，不支持 RAW。Windows N 可能需要安装媒体功能包。

## 界面预览

**启动页** · 拖入文件或按 `Ctrl+O` 打开，按需展开快捷键。

![Lumiv 默认启动页](assets/lumiv-start.png)

**看图** · 用底部浮动工具栏切换图片、调整缩放比例或进入全屏。

![Lumiv 显示雪山湖景，底部工具栏显示 23% 缩放比例](assets/lumiv-photo.jpg)

**视频** · 悬停音量图标展开滑条，拖动进度条定位，点击倍速切换播放速度。

![Lumiv 播放花朵视频，显示音量滑条、播放进度、倍速和片尾模式](assets/lumiv-video.jpg)

## 获取 Lumiv

适用于 **Windows 10 / 11 x64**。在 [Releases](https://github.com/we-used-to-be/Lumiv/releases) 查看已发布的版本。如果没有便携包或安装包，请按下方说明[从源码构建](#验证和构建)。GitHub 自动生成的源码压缩包不含可执行文件。

程序和安装包尚未签名。下载后可在 PowerShell 运行 `Get-FileHash .\文件名 -Algorithm SHA256`，将文件名换成实际下载的文件，并与同一版本的校验清单核对。

## 如何使用

- **便携版**：解压后双击 `Lumiv.exe`，或把图片、视频拖进窗口。
- **安装版**：使用离线 Setup，安装到当前用户，不需要管理员权限。可选择把它加入 Windows「打开方式」候选，不会自动设为默认。
- 首屏按 `Ctrl+O` 打开文件。点击「快捷键」展开速查卡，也可按 `Tab` 切换焦点至「快捷键」后按 `Enter`；系统关闭动画时直接切换。

| 场景 | 常用操作 |
| --- | --- |
| 看图 | `A/W/←` 上一张，`D/S/→` 下一张；`Q/E` 或滚轮缩放，`0` 适应窗口；放大后按住左键平移 |
| 视频 | `W/S` 切换同目录视频，`A/D` 或 `←/→` 跳转 5 秒；`Q/E` 或 `↓/↑` 调音量，`F` 调速，空格播停 |
| 通用 | `Ctrl+O` 打开，`F11` 切换全屏，`Esc` 退出全屏 |

视频浮条还可设置播完停止、单片循环或自动下一部；自动续播在目录末尾停止。照片与视频不会在同一组混排。便携版附带显式登记与撤销脚本，需要时再使用，之后在 Windows「默认应用」自行选择。

## 验证和构建

安装 Git、Python 3.11+、Rust（通过 rustup）、Visual Studio x64 C++ 工具链与 Windows SDK。在 **x64 Native Tools Command Prompt** 中进入 Git 克隆目录，运行以下命令。

```bat
python scripts\check.py
cargo build --locked --release --target x86_64-pc-windows-msvc
```

输出为 `target\x86_64-pc-windows-msvc\release\lumiv.exe`。首次构建需下载依赖，应用运行不需要网络。维护者可按[推送与发版检查](docs/maintenance.md)验证文件、启用本地钩子或生成便携包、安装包和对应源码包。GitHub Actions 只做检查或临时保留候选，不创建公开 Release。

## 常见问题

**为什么同样是 MP4，有的文件无法播放？**

MP4 是容器，里面的音视频编码可能不同。HEVC 等编码需要系统提供解码器。AVI 也有类似情况，实测 MJPEG + PCM 可以播放，H.264 + AAC 无法打开。

请先试用系统播放器打开同一文件。[反馈故障](https://github.com/we-used-to-be/Lumiv/issues/new?template=bug_report.yml)时附上编码、系统版本和错误码即可，无需上传私人视频。

**如何撤销便携版的「打开方式」登记？**

在移动或删除便携目录前，运行同目录的 `Unregister-Open-With.cmd`。需要重新登记时，在新位置运行 `Register-Open-With.cmd`。

疑似安全漏洞请按[安全反馈说明](SECURITY.md)私下沟通。

## 材料与许可

Lumiv 采用 [GNU GPL 第 3 版](LICENSE)（`GPL-3.0-only`）。可以商用、修改和分发。发布修改版时请标明改动和日期，分发二进制时请按许可证提供对应源码。软件不提供担保。

在同一版本的 [Releases](https://github.com/we-used-to-be/Lumiv/releases) 附件中查找 `Lumiv-<版本号>-source.zip`。此附件包含锁定的 Cargo 依赖和 `.cargo/config.toml`。安装好工具链后，在解压目录执行 `cargo build --offline --locked --release --target x86_64-pc-windows-msvc`。仓库检查脚本需要 Git 克隆目录。

详见[项目许可与品牌说明](notices/Lumiv.md)和[资源出处与第三方声明](docs/provenance.md)。
