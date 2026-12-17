# Lumiv

[简体中文](README.md) · [Version history](CHANGELOG.md) · [Report an issue](https://github.com/we-used-to-be/Lumiv/issues)

A **917 KiB executable** for viewing images and playing videos on Windows 10 and 11 x64. Lumiv uses native Windows graphics and media APIs. It runs offline, leaves your media files untouched and does not change your default apps.

| 0.1.0 on Windows 11 | Window visible | Content visible |
| --- | ---: | ---: |
| Start screen | **131 ms** | **208 ms** |
| JPEG · 550 × 368 | 124 ms | 178 ms |
| MP4 · 1080p60 H.264 | 152 ms | 579 ms |
| JPEG · 10109 × 4542 | 126 ms | 613 ms¹ |

Both columns measure time from launch. Each value is the median of nine fresh launches after warm-up. The [script](scripts/benchmark.py) estimates when content appears by sampling the window. Results vary by device and file.

¹ The large JPEG's content time is the lowest of three batch medians, including pre-release builds. All other values come from the 0.1.0 build.

## Supported formats

| Type | Formats | Notes |
| --- | --- | --- |
| Common images | JPG, JPEG, JFIF, PNG, BMP | Zoom and pan |
| Animated or multipage images | GIF, TIF, TIFF | First frame or page only |
| Other images | WebP, HEIC, HEIF, AVIF | Requires the corresponding Windows codecs |
| Common videos | MP4, M4V, MOV, MKV | H.264 video with AAC audio recommended |
| Other videos | WebM, AVI, WMV, MPG, MPEG | Playback depends on container and codecs |

Local files only. RAW is unsupported. Windows N may require the Media Feature Pack.

## Screenshots

**Start screen** · Drop a file or press `Ctrl+O`. Expand the shortcut guide when needed.

![Lumiv start screen](assets/lumiv-start.png)

**Image viewer** · Browse images, adjust zoom or enter full screen from the floating toolbar.

![Lumiv displaying a mountain lake at 23% zoom](assets/lumiv-photo.jpg)

**Video player** · Hover over the speaker to reveal the volume slider, drag the timeline to seek or click the speed indicator to change playback speed.

![Lumiv playing a flower clip with volume, timeline, speed and end-of-playback controls](assets/lumiv-video.jpg)

## Get started

Check [Releases](https://github.com/we-used-to-be/Lumiv/releases) for published builds. If there are no binary attachments, follow the build instructions below. GitHub source archives do not contain an executable.

- **Portable** — extract the ZIP and run `Lumiv.exe`. Keep the folder intact if you register the app with **Open with**. Run `Unregister-Open-With.cmd` before moving a registered copy.
- **Installer** — Setup installs for the current user. Adding Lumiv to **Open with** is optional.
- **Verification** — builds are unsigned. Compare `Get-FileHash .\<filename> -Algorithm SHA256` in PowerShell with the checksum for that exact release. Replace `<filename>` with the downloaded file name.

Drop a local file onto the window or press **Ctrl+O**. On the start screen, press **Tab** until the shortcuts button is focused, then **Enter** to expand the shortcut guide.

| Context | Controls |
| --- | --- |
| Images | A/W/← previous, D/S/→ next, Q/E or wheel to zoom, 0 to fit, drag to pan when zoomed |
| Video | W/S previous or next video, A/D or ←/→ seek 5 seconds, Q/E or ↓/↑ volume, F speed, Space play/pause |
| Window | F11 toggle full screen, Esc leave full screen |

Images and videos are browsed separately within a folder. The video toolbar offers stop, repeat one and play next. Playback stops at the end of the folder.

## Playback compatibility

The file extension identifies the container. Playback also depends on the codecs inside it. In our tests, an AVI with MJPEG and PCM played, while an AVI with H.264 and AAC failed to open. HEVC requires a compatible system decoder.

## Build from source

Install Git, Python 3.11+, Rust via rustup, Visual Studio x64 C++ tools and the Windows SDK. From a Git checkout in the **x64 Native Tools Command Prompt**, run

```bat
python scripts\check.py
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The executable is `target\x86_64-pc-windows-msvc\release\lumiv.exe`. The initial build downloads the pinned Rust toolchain and dependencies.

## Feedback and licensing

See [contributing](CONTRIBUTING.md), [security reporting](SECURITY.md) and [third-party notices](docs/provenance.md) in Chinese. Lumiv is licensed under [GNU GPL version 3 only](LICENSE) (`GPL-3.0-only`) and comes without warranty. See the [license and branding notice](notices/Lumiv.md). Third-party components retain their own licenses.

Look for `Lumiv-<version>-source.zip` alongside the binaries on the same release page. It includes the locked dependencies and a local Cargo configuration. With the toolchain installed, extract the archive and run `cargo build --offline --locked --release --target x86_64-pc-windows-msvc`. The repository checks require a Git checkout.
