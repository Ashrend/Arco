# Arco

Arco 是 Arcade-Plus 的独立 Rust 实现。目标是按 Arcade-Plus v0.6.11 逐项复刻界面布局、交互顺序、文件读写和播放表现。主工作区提供所见即所得的 3D 实时谱面编辑，光标、选区和正在编辑的音符会在视口即时反馈，并与 2D 面板联动。3D 视口、渲染管线和 2D 控件由项目自行实现。 [Arcade-Plus 参考版本][upstream-release]

桌面端可打开 AFF，在 3D 视口预览、选择、创建和修改音符。视口随程序分发 Arcade-Plus v0.6.11 的 Light／Conflict 默认皮肤，两套纹理、SFX ArcTap 模型和署名均来自固定提交。 [皮肤素材和许可](assets/skins/Arco/README.md)

### 图形运行环境

Windows、Linux 和 macOS 的桌面入口都使用 winit 和 wgpu 的 Vulkan 后端。启动终端会打印实际适配器的后端和名称。

| 系统 | 从源码运行的准备 |
| --- | --- |
| Windows | 安装带 Vulkan 支持的显卡驱动。 |
| Linux | 需要 X11 或 Wayland 会话、Vulkan loader 和对应的驱动。Ubuntu 24.04 从源码编译可安装 `pkg-config libasound2-dev libgtk-3-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev`。X11 运行还需 `libxkbcommon-x11-0`。界面字体随 `Arco_Data` 分发。 |
| macOS | 安装 Xcode 命令行工具和含 MoltenVK 的 LunarG Vulkan SDK。在加载 SDK 的 `setup-env.sh` 的同一终端运行，或使用系统可发现的 Vulkan loader 与 MoltenVK ICD。先用 `vulkaninfo --summary` 确认能枚举 Metal 设备。Apple Silicon 目标已通过 Cargo 交叉检查。 [MoltenVK 运行说明][moltenvk] |

```sh
cargo run -p arco --locked
```

## 便携版和资源

在 Windows x64 的 MSVC Rust 环境下，从仓库根目录运行以下命令。

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File packaging/windows.ps1
```

解压 `dist/Arco-windows-x64.zip` 后双击 `Arco.exe`。`Arco_Data/` 与可执行文件同级，包含桌面字体、HUD 回退字体、默认皮肤及音效、四语用户协议、许可证和第三方署名。运行时资源中只有 WGSL 着色器、小图标和 ArcTap OBJ 随二进制内嵌。将自定义背景、皮肤和工具放入程序旁的 `Background`、`Skin` 和 `Tool`。

开发态 `cargo run` 在找不到发行资源时自动回退到工作区 `assets/`。设置 `ARCO_DATA_DIR` 可优先使用指定目录，该目录须含 `fonts/Inter-Regular.ttf`，结构与 `Arco_Data/` 一致。

Linux 便携版从仓库根目录运行 `bash packaging/linux.sh`。macOS 使用 `cargo-bundle` 时，在 `apps/desktop` 运行 `cargo bundle --release --format osx`，并将完整的 `Arco_Data/` 放入生成的 `Arco.app/Contents/Resources/Arco_Data`。

首次启动或用户协议更新时，确认 Arco 用户协议即可进入编辑器。无参数时显示欢迎画面。点击右上角封面或按 `Ctrl+O` 打开工程文件夹，也可以拖入 AFF 或直接传入路径。`Ctrl+S` 保存已打开的谱面。

```sh
cargo run -p arco --locked -- "path/to/your/chart.aff"
```

| 操作 | 键位 |
| --- | --- |
| 选择或创建 | 反引号键开关点立得。开启后用 `0` 回到 Idle，`1` Tap，`2` Hold，`3` Arc，`4` ArcTap |
| 新建 Hold | 点击轨道和起始时刻，再点击更晚的结束时刻 |
| 新建 Arc | 依次点击起始时刻、空间起点、结束时刻、空间终点。用 `Q/W/E` 切换线型、颜色和曲线 |
| 新建 ArcTap | 选中有效的虚线 Arc（含 Designant）后点击地面时间，用 `\` 切换到单独创建模式 |
| 编辑选区 | `Ctrl` 多选，`Shift` 两次点击选取时间范围，`Delete` 删除 |
| 复制和剪切 | `Ctrl+C`／`Ctrl+X` 进入定位，移动光标预览、左键确认，按住 `Ctrl` 确认可选中放置的音符 |
| 批量修改 | `Ctrl+M` 镜像，`Ctrl+N` 按当前组的网格对齐时间 |
| 重选位置 | `F1` 起始时刻，`F2` 结束时刻，`F3/F4` 空间起点和终点，`F5` 轨道 |
| 取消与历史 | `Esc` 取消草稿，`Ctrl+Z` 撤销，`Ctrl+Y` 重做 |
| 编辑入口 | 选中音符显示属性。右侧时间线按钮或 `F10` 打开 Timing，底栏「当前时间组」或 `F11` 管理时间组 |
| 标记菜单 | 在视口按住右键，移动到项目上后松开确认。在带圆点的项目上停留可进入子菜单。`F12` 可以固定菜单并点选 |
| 时间与播放 | 拖动右上角进度条，或在顶栏输入音频／谱面时间。滚轮和上下方向键按分拍跳转，左右方向键按拍跳转，`Page Up/Page Down` 按小节跳转 |
| 播放与短预览 | 按 `Q` 或点左上角播放按钮，从当前时间在编辑布局内播放，再按一次停在当前位置。`Enter` 切换整窗播放。按住 `Space` 在编辑布局内播放，按住 `Shift+Space` 预览并在松开时返回起点。`Shift+Q` 切换 Arc 虚实 |
| 视口设置 | `Tab` 开关默认关闭的网格，`V` 空间参考面，`F6` 相机预设，`F7` 皮肤，`F8` Timing Group |

属性与 Timing 字段支持键入和中文输入法。Timing 行使用 `时间,BPM,每线拍数`。`Enter` 提交，`Esc` 退出输入或关闭当前面板。选中单个 ArcTap 时可在属性面板选中父 Arc。选中带子音符的虚线 Arc 时，可将 ArcTap 拆分成单独的载体。左侧齿轮打开统一设置，右侧保留 Timing 和设计规则检查。属性和 Timing 面板可分别固定。窗口较窄时从原入口打开浮层。

触屏支持单指点按按钮和音符、拖动滑块、上下滑动列表。在谱面视口长按约半秒可以打开标记菜单，移到选项后松开。背景图随窗口等比居中铺满，超出窗口的部分从两侧或上下裁切。

设置分为外观、视频、编辑与播放、皮肤、音量、快捷键、网格线和关于。外观默认跟随系统，可单独开关云母细纹和界面动效。按钮按下和松开时反馈，弹窗打开时淡入。空工程可在欢迎卡片或右上角封面打开谱面文件夹。视频页提供分辨率、全屏、帧率上限、垂直同步、边缘平滑与轻度锐化。桌面文字使用 Inter 和 IBM Plex Sans SC／TC／JP，版权与许可证在「关于 → 字体许可」。 [字体来源和地区字形](assets/fonts/README.md)

皮肤面板通过缩略图选择默认或自定义背景。搜索框支持名称片段和通配符，选择绑定了侧别或主题的背景时，相应的下拉框会锁定。把 JPG 放入可执行文件旁的 `Background` 文件夹后，可在皮肤面板内重载。

## 播放与音频

顶栏可循环选择 100%、75%、50% 和 25% 速度，降速时保持音高。全局偏移和 AFF `AudioOffset` 参与音频定位。AUTO 判定音效和歌曲使用同一输出流，快捷录制在歌曲前留出三秒静音。

打开「设置 → 音频」可选择当前构建和系统支持的音频 API，并分别设置设备缓冲和 PCM 输入缓冲。两个值均以帧填写，`0` 使用自动设置。驱动可对请求取整，界面在播放后显示实际回调大小、PCM 队列容量、预计输出延迟及欠载次数。Windows 标准构建使用 WASAPI，准备好 CPAL 所需的 ASIO 工具链和驱动后可用 `cargo build -p arco --locked --release --features audio-asio` 构建含 ASIO 的版本。

自动补偿使用后端的预计出声时间。关闭持续同步时，它用于校准开播时刻。启用「强制音画同步」后，工程预览以已经到达音频输出时点的 PCM 推进，等待供数和恢复设备时暂停画面。纯 AFF 预览使用单调时钟。

Windows 的 WASAPI 定位回归需要活动的输出设备。它检查跳转、变速、停播和续播时的音频时钟与 PCM 生产线程复用。需要单独执行时，从仓库根目录运行。

```powershell
cargo test -p arco --locked reuses_the_wasapi_stream_and_pcm_producer_across_seeks -- --ignored --nocapture
```

## 编辑命令验收

自制谱面覆盖选区、实时定位、批量校验、父子事件、Timing Group 及历史。桌面用例依次修改属性和 Timing、复制、镜像、吸附、拆分、撤销及重做，并将保存及重开结果与 Arcade-Plus 参考保存件逐字节核对。

## PROJECT 工程操作

左侧保存、文件监听、AUTO、工程目录、OBS 和设置按钮直接操作当前工程。歌曲名称、曲师和难度可在右上角编辑。点击主彩带可打开下方的斜切难度菜单，在五档难度间切换。设置窗口通过系统默认应用打开运行日志。`Ctrl+P` 打开工程命令框，输入 `recovery` 可打开重新读取和恢复面板。

按 `Ctrl+O` 选择工程目录，也可以拖入目录或将目录作为启动参数。目录中使用 `0.aff` 到 `4.aff`、难度专用音频或 `base.ogg`／`base.mp3`／`base.wav`，以及可选的难度封面和 `base.jpg`。默认使用 `project.arco/Project.arcade` 保存元数据。在「设置 → 编辑与播放」开启 Arcade 兼容模式后写入 `Arcade/Project.arcade`。打开时优先读取 `project.arco/`，也支持旧目录，仍用 `LastWorkingDifficulty` 和 `LastWorkingTiming` 恢复上次保存的难度与音频时刻。下表中的工程数据目录取决于当前模式。

| 操作 | 入口 |
| --- | --- |
| 切换五个难度 | `Ctrl+0` 至 `Ctrl+4` |
| 手动保存 | `Ctrl+S` 更新主谱面和工程时刻。旧谱面保存在工程数据目录的 `Backup/` |
| 自动保存 | 工程暂停时每 30 秒保存至工程数据目录的 `Autosave/` |
| 文件监听和重载 | `Ctrl+W` 开关监听，`Ctrl+R` 重载。确认舍弃内存更改时用 `Ctrl+Shift+R` |
| 恢复快照 | `Ctrl+Alt+A` 打开最近的自动保存，`Ctrl+Alt+B` 打开最近的备份。打开后用 `Ctrl+S` 写回主谱面 |
| 工程命令 | `Ctrl+P` 输入命令，再按 `Enter`。用 `Esc` 退出 |

| 工程命令 | 示例 |
| --- | --- |
| 工程信息与目录 | `info`、`folder`、`open D:/charts/song` |
| 修改工程属性 | `title 曲名`、`artist 作曲`、`rating 9+`、`bpm 150`、`offset 25` |
| 恢复指定快照 | `recover autosave 0`、`recover backup 1`。从最近的快照以 0 起算 |
| 检查当前谱面 | `faults` 在工程数据目录写入 `ChartFault.txt`，`faults open` 同时打开报告 |
| 窗口与预览设置 | `resolution 1280x720`、`fullscreen on`、`fps 60`、`velocity 90`、`undo 200`、`sync on`、`auto on`、`global-offset 15` |
| 导出排序 | `sort timing` 或 `sort type` |
| 皮肤与背景 | `skin D:/my-skin`、`skin-reload`、`side conflict`、`note 自定义音符`、`theme 自定义轨道`、`skin-background 黄昏`、`background D:/my-bg.jpg` |
| OBS WebSocket v5 | `obs-host 127.0.0.1`、`obs-port 4455`、`obs-auth on`、`obs-password 密码`，然后运行 `obs-connect`、`obs-record`。用 `obs-status`、`obs-stop` 和 `obs-disconnect` 管理会话 |

Windows 偏好默认保存在 `%APPDATA%/Arco`，macOS 在用户的 `Library/Application Support/Arco`，Linux 在 `$XDG_CONFIG_HOME/Arco`（默认使用用户的 `.config/Arco`）。优先使用 `ARCO_CONFIG_DIR`，也兼容 `ARCADE_GO_CONFIG_DIR`。默认目录中缺少相应配置时，可从旧 `Arcade-Go` 目录读取。皮肤默认从可执行文件旁的 `Skin` 读取。命名皮肤使用 `Arcade-editor-skin.json`，`Background` 中的 JPG 可按文件名选择。游玩打击音按 `Skin/Sound`、`Skin/sfx`、`Skin/audio` 的顺序加载。`Sound` 使用 `Tap.wav`、`Arc.wav`，后两个目录使用 `tap.wav`、`arc.wav`。Hold 起点与 Tap 共用打击音，普通 ArcTap 与 Arc 共用打击音。谱面指定的 `_wav` 优先使用工程文件。 [皮肤素材和出处](assets/skins/Arco/README.md)

构建带本体物件美术的 Windows 包时，向 `packaging/windows.ps1 -GameplayAssets` 传入含 `img`、`models`、`particle`、`audio` 的 `assets` 目录。脚本按文件清单把素材放入 EXE 同级的 `Skin`，ZIP 保留相同结构。省略参数时 ZIP 携带空的 `Skin` 目录。也可以手动放入单个文件，例如 `Skin/img/arr.png` 用于 Flick，`Skin/img/note_hold_dark_hi.png` 用于对立侧 Hold 高亮。已有编辑器皮肤的同名用途覆盖优先，缺图或解码失败时依次尝试本体布局和随包分发的默认贴图。

## 3D 视口验证

桌面端可通过 Vulkan 实时预览与编辑 AFF 谱面。构建检查和基础单元测试可直接从仓库根目录运行：

```sh
cargo check --workspace --locked
cargo test --workspace --locked
```

如需在 macOS 上手动检查画面，可在图形会话中运行 `cargo run -p arco --locked -- "path/to/your/chart.aff"`，检查终端显示 `Vulkan` 和设备名。在视口点选音符，核对橙色轮廓与属性面板，调整窗口尺寸并最小化、恢复，再用 `F7` 切换皮肤。

## AFF 读写

`arco-chart` 提供谱面、事件和 Timing Group 模型。`arco_aff::decode` 从字节读取谱面和诊断，`arco_aff::encode` 接受谱面和 `SortMode`，返回 Windows AFF 字节。固定版本的原版保存件与诊断可以离线对照。

```sh
cargo test -p arco-aff --locked
```

## 许可证与源码

Arco 自有代码使用 GNU 通用公共许可证第 3 版（`GPL-3.0-only`）。皮肤、字体、图标和音效的各自许可与署名随素材提供。[项目仓库](https://github.com/Ashrend/Arco) · [完整许可证](LICENSE) · [用户协议](assets/user-agreement.txt) · [第三方素材说明](assets/skins/Arco/README.md)

## 项目文档

维护工作区的 `docs/` 保存架构、Rust 代码规范、兼容性用例和任务记录。维护工作区同时保留测试样本和回归用例，可从仓库根目录运行 `cargo test --workspace --locked`。公开源代码检出可用 `cargo check --workspace --locked` 检查构建。

[moltenvk]: https://github.com/KhronosGroup/MoltenVK/blob/main/Docs/MoltenVK_Runtime_UserGuide.md
[upstream-release]: https://github.com/yojohanshinwataikei/Arcade-plus/releases/tag/v0.6.11%2B639106344513866789
