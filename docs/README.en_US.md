<div align="center">

<img src="../apps/desktop/icons/arco.png" width="128" alt="Arco icon">

# Arco

**A modern, open-source visual editor for `.aff` charts.**

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust) ![License](https://img.shields.io/badge/license-GPL--3.0-blue) ![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)

[繁體中文](README.md) · [简体中文](README.zh_CN.md) · [English](README.en_US.md) · [日本語](README.ja_JP.md)

</div>

Arco is a fast, WYSIWYG 3D editor for `.aff` charts, written in Rust. Its 3D viewport, renderer and 2D UI are built from scratch on `winit` and `wgpu`, and it is compatible with the Arcade project format and workflow.

## Features

- Real-time 3D editing of Tap, Hold, Arc and ArcTap, with instant feedback for cursor, selection and preview
- Signature right-click radial menu: hold the right mouse button in the viewport, move to an item and release to run it, with submenus
- Full AFF read/write, Timing Groups, undo/redo, copy, mirror and grid snapping
- Synchronized audio and video playback with variable speed, AUTO hit sounds and latency compensation
- Arcade project folders, custom skins and backgrounds, autosave and backup
- Lua scripting tools and an MCP interface for external automation
- UI available in English, 简体中文, 繁體中文 and 日本語

## Platforms

| Platform | Graphics backend |
| --- | --- |
| Windows x64 | Vulkan |
| Linux (X11 / Wayland) | Vulkan |
| macOS | Vulkan via MoltenVK |

## Build & Requirements

- Rust (stable, 2024 edition) and a GPU driver with Vulkan support
- Linux: `pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev`
- macOS: Xcode command line tools and the LunarG Vulkan SDK (MoltenVK)

```sh
cargo run -p arco --locked --release -- "path/to/chart.aff"
```

Portable builds include a reduced FFmpeg library for offline video backgrounds. Use progressive 8-bit SDR H.264 in MP4 for best compatibility. Video audio is ignored.

Before using video from a source checkout, run `python packaging/media/build.py` with Python 3.12 or later. The first build fetches and verifies FFmpeg sources. Install a C17 compiler, GNU make, a POSIX shell and NASM on x86. Windows x64 uses Git Bash and MinGW-w64.

Use `packaging/windows.ps1`, `packaging/linux.sh` or `packaging/macos.sh` to package Arco. Distribute `Arco-media-source-8.1.4.zip` alongside the binary for the matching FFmpeg and bridge sources and build scripts.

Video backgrounds use FFmpeg and the Arco video bridge under LGPL-2.1-or-later. See Arco_Data/media/NOTICE.txt for license, source and replacement instructions.

## License

[GPL-3.0](../LICENSE)

## Disclaimer

Arco is an independent, unofficial, non-commercial fan project. It is **not affiliated with, endorsed by, or connected to Lowiro Limited or Arcaea in any way**. "Arcaea" and "lowiro" are trademarks of their respective owners. This project does not include any game assets, music or charts from Arcaea.

## Acknowledgements

- Arcade by Schwarzer: the creator of the Arcade project format and workflow that Arco is compatible with.
- [Arcade-Plus](https://github.com/yojohanshinwataikei/Arcade-plus) by yojohanshinwataikei: a distribution of Arcade, and the reference version for Arco. The default skin assets come from this project.
