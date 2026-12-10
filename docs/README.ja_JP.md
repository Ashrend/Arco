<div align="center">

<img src="../apps/desktop/icons/arco.png" width="128" alt="Arco icon">

# Arco

**モダンなオープンソースの `.aff` 譜面ビジュアルエディタ。**

![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust) ![License](https://img.shields.io/badge/license-GPL--3.0-blue) ![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)

[繁體中文](README.md) · [简体中文](README.zh_CN.md) · [English](README.en_US.md) · [日本語](README.ja_JP.md)

</div>

Arco は Rust で書かれた WYSIWYG 3D の `.aff` 譜面エディタです。3D ビューポート、レンダラー、2D UI は `winit` と `wgpu` の上にゼロから構築しており、Arcade のプロジェクト形式とワークフローに対応しています。

## 機能

- Tap・Hold・Arc・ArcTap をリアルタイムに 3D 編集。カーソル・選択・プレビューへ即時にフィードバック
- 独自の右クリックラジアルメニュー：ビューポートで右ボタンを押したままアイテムへ移動し、離して実行。サブメニューにも対応
- AFF の読み書き、Timing Group、Undo/Redo、コピー、ミラー、グリッドスナップ
- 速度変更・AUTO 打鍵音・遅延補正に対応した音声と映像の同期再生
- Arcade プロジェクトフォルダ、カスタムスキンと背景、自動保存とバックアップ
- Lua スクリプトツールと、外部自動化のための MCP インターフェース
- UI は English・简体中文・繁體中文・日本語に対応

## 対応プラットフォーム

| プラットフォーム | グラフィックスバックエンド |
| --- | --- |
| Windows x64 | Vulkan |
| Linux（X11 / Wayland） | Vulkan |
| macOS | MoltenVK 経由の Vulkan |

## ビルドと動作要件

- Rust（stable、2024 edition）と Vulkan 対応の GPU ドライバ
- Linux：`pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev`
- macOS：Xcode コマンドラインツールと LunarG Vulkan SDK（MoltenVK）

```sh
cargo run -p arco --locked --release -- "path/to/chart.aff"
```

ポータブル版のパッケージ化：`packaging/windows.ps1`（Windows）または `packaging/linux.sh`（Linux）。

## ライセンス

[GPL-3.0](../LICENSE)

## 免責事項

Arco は独立した非公式・非営利のファンプロジェクトであり、**Lowiro Limited および Arcaea とは一切関係がなく、承認も提携も受けていません**。「Arcaea」と「lowiro」はそれぞれの権利者の商標です。本プロジェクトには Arcaea のゲーム素材・楽曲・譜面は含まれていません。

## 謝辞

- Arcade（Schwarzer）：Arco が対応している Arcade のプロジェクト形式とワークフローの作者。
- [Arcade-Plus](https://github.com/yojohanshinwataikei/Arcade-plus)（yojohanshinwataikei）：Arcade のディストリビューションであり、Arco の参照バージョン。既定のスキン素材は同プロジェクト由来です。
