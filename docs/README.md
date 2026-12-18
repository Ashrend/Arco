<div align="center">

<img src="../apps/desktop/icons/arco.png" width="128" alt="Arco icon">

# Arco

**現代化的開源 `.aff` 譜面視覺化編輯器。**

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust) ![License](https://img.shields.io/badge/license-GPL--3.0-blue) ![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)

[繁體中文](README.md) · [简体中文](README.zh_CN.md) · [English](README.en_US.md) · [日本語](README.ja_JP.md)

</div>

Arco 是一款使用 Rust 編寫的所見即所得 3D `.aff` 譜面編輯器。3D 視口、渲染管線與 2D 介面均基於 `winit` 和 `wgpu` 從零實作，並相容 Arcade 專案格式與工作流程。

## 功能

- 即時 3D 編輯 Tap、Hold、Arc、ArcTap，游標、選取範圍與預覽即時回饋
- 特色右鍵輪盤選單：在視口中按住右鍵，移到項目上放開即可執行，支援子選單
- 完整的 AFF 讀寫、Timing Group、復原重做、複製、鏡像與網格吸附
- 音畫同步播放，支援變速、AUTO 打擊音與延遲補償
- Arcade 專案資料夾、自訂外觀與背景、自動儲存與備份
- Lua 腳本工具與 MCP 介面，用於外部自動化
- 介面支援 English、简体中文、繁體中文、日本語

## 支援平台

| 平台 | 圖形後端 |
| --- | --- |
| Windows x64 | Vulkan |
| Linux（X11 / Wayland） | Vulkan |
| macOS | 經 MoltenVK 的 Vulkan |

## 建置與配置要求

- Rust（stable，2024 edition）及支援 Vulkan 的顯示卡驅動程式
- Linux：`pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev`
- macOS：Xcode 命令列工具與 LunarG Vulkan SDK（MoltenVK）

```sh
cargo run -p arco --locked --release -- "path/to/chart.aff"
```

可攜版內建精簡 FFmpeg 視訊解碼庫，可離線播放本機影片背景。建議使用 MP4/H.264、8 位元 SDR、逐行掃描。影片不輸出聲音。

從原始碼執行影片背景前，先用 Python 3.12 或更新版本執行 `python packaging/media/build.py`。首次建置會下載並驗證 FFmpeg 原始碼。需要 C17 編譯器、GNU make、POSIX shell 及 x86 上的 NASM。Windows x64 使用 Git Bash 與 MinGW-w64。

封裝指令碼包括 `packaging/windows.ps1`、`packaging/linux.sh` 和 `packaging/macos.sh`。發佈時請一併提供 `Arco-media-source-8.1.4.zip`，內含 FFmpeg 和媒體介面的對應原始碼及建置指令碼。

影片背景使用 FFmpeg 及 Arco 影片介面（LGPL-2.1-or-later）。授權、對應原始碼及替換說明見隨附的 Arco_Data/media/NOTICE.txt。

## 授權

[GPL-3.0](../LICENSE)

## 免責聲明

Arco 是獨立、非官方、非商業的愛好者專案，**與 Lowiro Limited 及 Arcaea 沒有任何關聯，亦未獲其授權或認可**。「Arcaea」和「lowiro」是其各自權利人的商標。本專案不包含任何 Arcaea 的遊戲素材、音樂或譜面。

## 鳴謝

- Arcade（Schwarzer）：Arcade 專案格式與工作流程的創造者，Arco 與之相容。
- [Arcade-Plus](https://github.com/yojohanshinwataikei/Arcade-plus)（yojohanshinwataikei）：Arcade 的一個發行版，亦是 Arco 的參照版本。預設外觀素材來自該專案。
