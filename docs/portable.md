# Lumiv 便携版 · Windows x64

解压整个目录后启动 `Lumiv.exe`。按 Ctrl+O 或将图片、视频拖入窗口。需要查看快捷键时，启动后点击「快捷键」，或按 Tab 移到该按钮后按 Enter。

| 场景 | 操作 |
| --- | --- |
| 看图 | A/W/← 上一张，D/S/→ 下一张，Q/E 或滚轮缩放，0 适应窗口，放大后按住左键平移 |
| 视频 | W/S 切换视频，A/D 或左右键跳转 5 秒，Q/E 或上下键调音量，F 调速，空格播停 |
| 全屏 | F11 切换，Esc 退出全屏 |

播放控制条可选播完停止、单片循环或自动下一部。GIF 和多页 TIFF 只显示首帧。部分图片和视频需要 Windows 提供相应解码器，Windows N 可能需要媒体功能包。

## 可选的文件关联

- 运行 `Register-Open-With.cmd` 将程序加入「打开方式」。默认应用仍由你在 Windows 中选择。
- 移动或删除已登记的便携目录前，运行 `Unregister-Open-With.cmd`。移动后可在新目录重新登记。

包内 `SHA256SUMS.txt` 记录文件摘要，第三方声明见 `notices` 目录。请从[项目主页](https://github.com/we-used-to-be/Lumiv)核对版本和下载来源。

## 许可与源码

Lumiv 采用 GPL-3.0-only，不提供担保。请阅读便携目录中的 `LICENSE` 和 `notices/Lumiv.md`。对应源码包 `Lumiv-<版本号>-source.zip` 与便携包在[同一发布页](https://github.com/we-used-to-be/Lumiv/releases)提供。

## Quick start

Extract the entire folder and launch `Lumiv.exe`. Drop a local file or press Ctrl+O. Use the arrow keys to browse images or seek in videos, Space to play or pause, and F11 to toggle full screen. The two scripts are optional. If you used `Register-Open-With.cmd`, run `Unregister-Open-With.cmd` before moving or deleting the folder. See the [English guide](https://github.com/we-used-to-be/Lumiv/blob/main/README_EN.md) for details.
