<div align="center">

<img src="../apps/desktop/icons/arco.png" width="128" alt="Arco icon">

# Arco

**现代化的开源 `.aff` 谱面可视化编辑器。**

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust) ![License](https://img.shields.io/badge/license-GPL--3.0-blue) ![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)

[繁體中文](README.md) · [简体中文](README.zh_CN.md) · [English](README.en_US.md) · [日本語](README.ja_JP.md)

</div>

Arco 是一款使用 Rust 编写的所见即所得 3D `.aff` 谱面编辑器。3D 视口、渲染管线与 2D 界面均基于 `winit` 和 `wgpu` 从零实现，并兼容 Arcade 工程格式与工作流。

## 功能

- 实时 3D 编辑 Tap、Hold、Arc、ArcTap，光标、选区与预览即时反馈
- 特色右键轮盘菜单：在视口中按住右键，移动到项目上松开即可执行，支持子菜单
- 完整的 AFF 读写、Timing Group、撤销重做、复制、镜像与网格吸附
- 音画同步播放，支持变速、AUTO 打击音与延迟补偿
- Arcade 工程目录、自定义皮肤与背景、自动保存与备份
- Lua 脚本工具与 MCP 接口，用于外部自动化
- 界面支持 English、简体中文、繁體中文、日本語

## 支持平台

| 平台 | 图形后端 |
| --- | --- |
| Windows x64 | Vulkan |
| Linux（X11 / Wayland） | Vulkan |
| macOS | 经 MoltenVK 的 Vulkan |

## 构建与配置要求

- Rust（stable，2024 edition）与支持 Vulkan 的显卡驱动
- Linux：`pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev`
- macOS：Xcode 命令行工具与 LunarG Vulkan SDK（MoltenVK）

```sh
cargo run -p arco --locked --release -- "path/to/chart.aff"
```

便携版内置精简 FFmpeg 视频解码库，离线播放本地视频背景。推荐 MP4/H.264、8 位 SDR、逐行扫描。视频不输出声音。

从源码运行视频背景前，先用 Python 3.12 或更新版本执行 `python packaging/media/build.py`。首次构建会下载并校验 FFmpeg 源码。需要 C17 编译器、GNU make、POSIX shell 和 x86 上的 NASM。Windows x64 使用 Git Bash 与 MinGW-w64。

打包脚本有 `packaging/windows.ps1`、`packaging/linux.sh` 和 `packaging/macos.sh`。发布时请一并提供 `Arco-media-source-8.1.4.zip`，其中包含 FFmpeg 和媒体适配层的对应源码及构建脚本。

视频背景使用 FFmpeg 和 Arco 视频适配层（LGPL-2.1-or-later）。许可、对应源码和替换说明见随包的 Arco_Data/media/NOTICE.txt。

## 许可证

[GPL-3.0](../LICENSE)

## 免责声明

Arco 是独立、非官方、非商业的爱好者项目，**与 Lowiro Limited 及 Arcaea 没有任何关联，也未获其授权或认可**。“Arcaea”和“lowiro”是其各自权利人的商标。本项目不包含任何 Arcaea 的游戏素材、音乐或谱面。

## 致谢

- Arcade（Schwarzer）：Arcade 工程格式与工作流的创造者，Arco 与之兼容。
- [Arcade-Plus](https://github.com/yojohanshinwataikei/Arcade-plus)（yojohanshinwataikei）：Arcade 的一个发行版，也是 Arco 的参照版本。默认皮肤素材来自该项目。
