//! Desktop chrome only. Skin text, song metadata and editable values are not catalog keys.
use super::FontLocale;

macro_rules! catalog {
    ($($key:ident => $cn:literal, $hk:literal, $jp:literal, $us:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Text { $($key,)* }
        impl Text {
            pub const fn get(self, locale: FontLocale) -> &'static str {
                match self { $(Self::$key => match locale {
                    FontLocale::ZhCn => $cn, FontLocale::ZhHk => $hk,
                    FontLocale::JaJp => $jp, FontLocale::EnUs => $us,
                },)* }
            }
        }
        /// At the editor boundary, built-in descriptors and errors still carry source labels.
        pub fn builtin(label: &str, locale: FontLocale) -> &str {
            if locale == FontLocale::ZhCn { return label; }
            match label { $($cn => Text::$key.get(locale),)* other => other }
        }
    };
}

#[rustfmt::skip]
catalog! {
    MusicTime => "音乐时间", "音樂時間", "音楽時刻", "Audio time";
    Position => "空间坐标", "空間座標", "空間座標", "Position";
    RangeStart => "段落起点", "段落起點", "範囲の始点", "Range start";
    ArcSample => "Arc", "Arc", "Arc", "Arc";
    Standalone => "单独", "單獨", "単独", "Standalone";
    Attached => "附着", "附着", "接続", "Attached";
    NormalMenuScene => "常规", "一般", "通常操作", "Standard";
    CreationMenuScene => "创建", "建立", "作成", "Creation";
    FixedEightDirections => "固定 8 方向", "固定 8 方向", "固定 8 方向", "8 fixed directions";
    EvenSpacing => "均匀分布", "均勻分佈", "等間隔", "Even spacing";
    TryMenu => "试运行", "試執行", "試す", "Try menu";
    RadialPageManagement => "页面管理", "頁面管理", "ページ管理", "Manage pages";
    RadialPageName => "页面名称", "頁面名稱", "ページ名", "Page name";
    MoreOptions => "更多", "更多", "その他", "More";
    RadialBasic => "基本", "基本", "基本", "Basic";
    RadialRules => "规则与结构", "規則與結構", "ルールと構成", "Rules & structure";
    RadialRemove => "移除", "移除", "取り除く", "Remove";
    RadialEntryAction => "子菜单进入动作", "子選單進入動作", "サブメニューを開くときの動作", "Submenu entry action";
    RadialStructure => "结构操作", "結構操作", "構成の変更", "Structure";
    RadialSelectSector => "在轮盘上选中扇区以编辑属性", "在轉盤上選取扇區以編輯屬性", "扇形を選択すると編集できます", "Select a sector on the wheel to edit it.";
    NoRadialItem => "未选中槽位", "未選取槽位", "枠が未選択", "No slot selected";
    SubmenuActionDetail => "打开已绑定的子菜单", "開啟已繫結的子選單", "紐付けたサブメニューを開きます", "Opens the linked submenu.";
    AddFromWheelCenter => "点击轮盘中心添加功能", "點擊轉盤中心新增功能", "中央をクリックして機能を追加", "Click the center to add an action.";
    DropSectorHere => "松开鼠标放置扇区", "放開滑鼠放置扇區", "ボタンを離して配置", "Release to place the sector.";
    DragFixedWheelHint => "拖动扇区换位，点击空槽添加功能", "拖曳扇區換位，點擊空槽新增功能", "ドラッグで移動、空き枠をクリックして追加", "Drag to move. Click an empty slot to add.";
    DragAutoWheelHint => "拖动扇区排序，点击中心添加功能", "拖曳扇區排序，點擊中心新增功能", "ドラッグで並べ替え、中央をクリックして追加", "Drag to reorder. Click the center to add.";
    DiscardRadialChanges => "放弃修改", "放棄修改", "変更を破棄", "Discard changes";
    AddToDirection => "点击添加到此方向", "點擊新增到此方向", "この方向に追加", "Add here";
    SelectOrOpenChild => "单击选中，双击进入子菜单", "單擊選取，雙擊進入子選單", "クリックで選択、ダブルクリックで開く", "Click to select, double-click to open.";
    OpenChildMenu => "进入子菜单", "進入子選單", "サブメニューを開く", "Open submenu";
    DisplayName => "显示名称", "顯示名稱", "表示名", "Display name";
    AdvancedOptions => "高级选项", "進階選項", "詳細オプション", "Advanced options";
    Visibility => "显示条件", "顯示條件", "表示条件", "Visibility";
    WhenAvailable => "自动（可用时显示）", "自動（可用時顯示）", "自動（利用できる時）", "Auto (when available)";
    ChangeDirection => "点击换位", "點擊換位", "方向を変更", "Click to swap";
    SwapWithDirection => "点击与该方向互换", "點擊與此方向互換", "この方向と入れ替え", "Swap with this direction";
    CommonEditing => "常用编辑", "常用編輯", "よく使う編集", "Common editing";
    AllFunctions => "全部", "全部", "すべて", "All";
    CreationAndTools => "创建与工具", "建立與工具", "作成・ツール", "Creation & tools";
    SubmenusAndExtensions => "子菜单与扩展", "子選單與擴充", "サブメニュー・拡張", "Submenus & extensions";
    CreateEmptySubmenu => "+ 新建空白子菜单", "+ 新建空白子選單", "+ 空のサブメニューを作成", "+ New empty submenu";
    CreateEmptySubmenuDetail => "添加一个可继续编辑的新页面", "新增可繼續編輯的新頁面", "項目を追加できる新しいページを作ります", "Add a new page you can customize";
    LinkSubmenuDetail => "在这里打开一个现有页面", "在這裡開啟現有頁面", "既存のページをここから開きます", "Open an existing page from this menu";
    ExtensionSlotDetail => "打开菜单时自动列出可用的功能", "開啟選單時自動列出可用功能", "メニューを開くと利用可能な機能が並びます", "Lists available actions when the menu opens";
    ExternalToolDetail => "运行已安装的外置工具", "執行已安裝的外置工具", "インストール済みの外部ツールを実行します", "Run an installed external tool";
    ToggleGridDetail => "显示或隐藏编辑网格", "顯示或隱藏編輯格線", "編集グリッドの表示を切り替えます", "Show or hide the editing grid";
    SaveAndApply => "保存并应用", "儲存並套用", "保存して適用", "Save and apply";
    UnsavedChanges => "有未保存的更改", "有未儲存的變更", "未保存の変更", "Unsaved changes";
    AddWheelAction => "+ 添加功能", "+ 新增功能", "+ 機能を追加", "+ Add action";
    ChangeWheelAction => "更换动作", "更換動作", "アクションを変更", "Change action";
    PreviousSector => "上一项", "上一項", "前の項目", "Previous item";
    NextSector => "下一项", "下一項", "次の項目", "Next item";
    McpBind => "无法启动 MCP 服务", "無法啟動 MCP 服務", "MCP サーバーを起動できません", "Could not start the MCP server";
    McpLocalPort => "读取本地监听端口失败", "無法讀取本機連接埠", "ローカルポートを取得できません", "Could not read the local port";
    McpSocket => "配置监听套接字失败", "無法設定監聽通訊端", "待ち受けソケットを設定できません", "Could not configure the listening socket";
    McpWorker => "无法创建 MCP 监听线程", "無法建立 MCP 監聽執行緒", "MCP 待ち受けスレッドを開始できません", "Could not start the MCP listener";
    MissingProjectAudio => "找不到难度音频或 base 音频", "找不到難度音訊或 base 音訊", "難易度別または base の音声が見つかりません", "No difficulty-specific or base audio found";
    MissingBackground => "找不到背景", "找不到背景", "背景が見つかりません", "Background not found";
    MissingDefaultDevice => "没有默认音频输出设备", "沒有預設音訊輸出裝置", "既定の出力デバイスがありません", "No default audio output device";
    UnsupportedFormat => "不支持的输出格式", "不支援的輸出格式", "未対応の出力形式", "Unsupported output format";
    InvalidSongId => "曲目 ID 须为非空的单个目录名称", "曲目 ID 須為非空的單個目錄名稱", "楽曲 ID には空でない単一のフォルダー名を指定してください", "Song ID must be a single nonempty directory name";
    MissingPackId => "曲包 ID 不能为空", "曲包 ID 不能為空", "パック ID を入力してください", "Enter a pack ID";
    PreviewOrder => "试听结束时间必须晚于开始时间", "試聽結束時間必須晚于開始時間", "試聴終了は開始より後にしてください", "The preview must end after it starts";
    InvalidSide => "所属侧须为 0–4", "所屬側須為 0–4", "サイドは 0～4 にしてください", "Side must be 0–4";
    NoExportChart => "工程中没有可导出的 0.aff 至 4.aff", "工程中沒有可導出的 0.aff 至 4.aff", "出力できる譜面（0.aff～4.aff）がありません", "No charts to export (0.aff–4.aff)";
    InvalidAlias => "Inscribed 别名仅适用于 Beyond（3.aff）", "Inscribed 別名僅適用于 Beyond（3.aff）", "Inscribed を指定できるのは Beyond（3.aff）のみです", "Inscribed applies only to Beyond (3.aff)";
    RatingFormat => "定级须为非负整数，或在整数后加 +（例如 9+）", "定級須為非負整數，或在整數後加 +（例如 9+）", "定数には 0 以上の整数か、整数に + を付けた値（例：9+）を指定してください", "Use a non-negative integer, optionally followed by + (e.g. 9+)";
    InvalidBgDaynight => "bg_daynight.day 与 bg_daynight.night 须同时填写或同时留空", "bg_daynight.day 與 bg_daynight.night 須同時填寫或同時留空", "bg_daynight.day と bg_daynight.night は両方入力するか両方空にしてください", "Provide both bg_daynight.day and bg_daynight.night, or leave both blank";
    InvalidHiddenUntil => "hidden_until 仅支持 none、song、difficulty、always 或 unlockconditions", "hidden_until 僅支援 none、song、difficulty、always 或 unlockconditions", "hidden_until には none / song / difficulty / always / unlockconditions のいずれかを指定してください", "hidden_until must be none, song, difficulty, always, or unlockconditions";
    InvalidAdditionalFiles => "additional_files 每项须按 file_name:requirement 格式填写（如 video.mp4:required）", "additional_files 每項須按 file_name:requirement 格式填寫（如 video.mp4:required）", "additional_files は file_name:requirement 形式で指定してください（例：video.mp4:required）", "Each additional_files item must use file_name:requirement (e.g. video.mp4:required)";
    InvalidDifficultyBpmBase => "bpm_base 须为大于 0 的有限数值", "bpm_base 須為大於 0 的有限數值", "bpm_base には 0 より大きい数値を指定してください", "bpm_base must be a positive finite number";
    DuplicateExtraField => "附加字段与生成字段重复", "附加字段與生成字段重復", "追加項目が出力項目と重複しています", "Extra field conflicts with a generated field";
    ObsConnectFailed => "OBS 连接失败", "OBS 連接失敗", "OBS の接続に失敗しました", "OBS connection failed";
    ObsStartFailed => "OBS 无法开始录制", "OBS 無法開始錄制", "OBS の録画を開始できません", "Could not start OBS recording";
    ObsStopFailed => "OBS 无法停止录制", "OBS 無法停止錄制", "OBS の録画を停止できません", "Could not stop OBS recording";
    ObsInvalidAddress => "OBS 地址无效", "OBS 地址無效", "OBS のアドレスが無効です", "Invalid OBS address";
    ObsUnavailable => "OBS 地址不可用", "OBS 地址不可用", "OBS のアドレスに接続できません", "OBS address unavailable";
    ObsSalt => "OBS 认证盐缺失", "OBS 認證鹽缺失", "OBS 認証用のソルトがありません", "Missing OBS authentication salt";
    ObsChallenge => "OBS 认证挑战缺失", "OBS 認證挑戰缺失", "OBS の認証チャレンジがありません", "Missing OBS authentication challenge";
    ObsNeedsPassword => "OBS 要求密码，启用 obs-auth", "OBS 要求密碼，啟用 obs-auth", "OBS でパスワードが必要です。obs-auth を有効にしてください", "OBS requires a password; enable obs-auth";
    RequestFailed => "请求失败", "請求失敗", "要求に失敗しました", "Request failed";
    ObsBusy => "OBS 已在录制", "OBS 已在錄制", "OBS はすでに録画中です", "OBS is already recording";
    ObsNoAck => "OBS 未确认开始录制", "OBS 未確認開始錄制", "OBS から録画開始の応答がありません", "OBS has not confirmed recording";
    ObsWriting => "OBS 录制文件仍在写入", "OBS 錄制文件仍在寫入", "OBS は録画ファイルを書き込み中です", "OBS is still writing the recording";
    ObsTimeout => "OBS 响应超时", "OBS 響應超時", "OBS の応答がタイムアウトしました", "OBS timed out";
    ObsOffline => "OBS 已断开", "OBS 已斷開", "OBS が切断されました", "OBS disconnected";
    AudioInterrupted => "音频输出中断，正在等待设备恢复", "音訊輸出中斷，正在等待設備還原", "音声出力が中断しました。復旧を待っています", "Audio interrupted; waiting for the device";
    EmptyAudio => "音频没有可读 PCM 帧", "音訊沒有可讀 PCM 幀", "読み取れる PCM フレームがありません", "No readable PCM frames";
    ChartChanged => "磁盘上的谱面已修改", "磁盤上的譜面已修改", "ディスク上の譜面が変更されています", "The chart on disk has changed";
    SnapshotMissing => "没有对应的恢复快照", "沒有對應的還原快照", "該当するスナップショットがありません", "No matching snapshot";
    AutosaveWorkerStopped => "自动保存线程异常退出", "自動儲存線程異常退出", "自動保存が異常終了しました", "Autosave worker stopped unexpectedly";
    MalformedHeader => "元信息格式错误，此行会被忽略", "元資訊格式錯誤，此行會被忽略", "ヘッダーの形式が不正です。この行は無視されます", "Malformed header; line ignored";
    DuplicateHeader => "元信息重复，此行会被忽略", "元資訊重復，此行會被忽略", "重複したヘッダーです。この行は無視されます", "Duplicate header; line ignored";
    InvalidOffset => "AudioOffset 的值不是整数，此行会被忽略", "AudioOffset 的值不是整數，此行會被忽略", "AudioOffset は整数で指定してください。この行は無視されます", "AudioOffset must be an integer; line ignored";
    InvalidDensity => "TimingPointDensityFactor 的值不是有限浮点数，此行会被忽略", "TimingPointDensityFactor 的值不是有限浮點數，此行會被忽略", "TimingPointDensityFactor は有限値で指定してください。この行は無視されます", "TimingPointDensityFactor must be finite; line ignored";
    EditorSelectNotesFirst => "请先选择音符", "請先選擇音符", "先にノーツを選択してください", "Select notes first";
    EditorThisEventDoesNotSupportThatAction => "选中的事件不支持此操作", "選中的事件不支持此操作", "選択したイベントはこの操作に対応していません", "This event does not support that action";
    EditorInvalidParameterValue => "参数数值无效", "參數數值無效", "パラメーターの値が無効です", "Invalid parameter value";
    EditorTimeOrDurationOutOfRange => "时刻或时长超出允许范围", "時刻或時長超出允許范圍", "時刻または長さが範囲外です", "Time or duration out of range";
    EditorArctapLiesOutsideItsParentArc => "ArcTap 超出了所在 Arc 的时间范围", "ArcTap 超出了所在 Arc 的時間范圍", "ArcTap が親 Arc の時間範囲外です", "ArcTap lies outside its parent Arc";
    EditorTimingGroupNotFound => "Timing Group 不存在", "Timing Group 不存在", "タイミンググループがありません", "Timing group not found";
    EditorEventNotFound => "事件不存在", "事件不存在", "イベントがありません", "Event not found";
    EditorKeepAtLeastOneTimingPerTrack => "每条轨道须保留至少一个 Timing", "每條軌道須保留至少一個 Timing", "各レーンに Timing が 1 つ以上必要です", "Keep at least one Timing per track";
    EditorArctapOutsideItsParentChooseAnotherTime => "ArcTap 超出父 Arc，重新定位", "ArcTap 超出父 Arc，重新定位", "ArcTap が親 Arc の範囲外です。位置を指定し直してください", "ArcTap outside its parent; choose another time";
    EditorTimeOutsideTheAffRangeChooseAnother => "时间超出 AFF 范围，重新定位", "時間超出 AFF 范圍，重新定位", "AFF の時間範囲外です。位置を指定し直してください", "Time outside the AFF range; choose another position";
    EditorPlaceCopy => "定位复制", "定位複製", "コピー先を指定", "Place copy";
    EditorPlaceCutNotes => "定位剪切", "定位剪切", "移動先を指定", "Place cut notes";
    EditorPlaceMirroredCopy => "定位复制（镜像）", "定位複製（鏡像）", "反転コピー先を指定", "Place mirrored copy";
    EditorPlaceMirroredCut => "定位剪切（镜像）", "定位剪切（鏡像）", "反転した移動先を指定", "Place mirrored cut";
    EditorPasteCopiedNotes => "复制粘贴音符", "複製粘貼音符", "コピーしたノーツを貼り付け", "Paste copied notes";
    EditorPasteCutNotes => "剪切粘贴音符", "剪切粘貼音符", "切り取ったノーツを貼り付け", "Paste cut notes";
    EditorMirrorSelectedNotes => "镜像所选音符", "鏡像所選音符", "選択ノーツを反転", "Mirror selected notes";
    EditorSnapSelectedNotes => "时间对齐所选音符", "時間對齊所選音符", "選択ノーツをスナップ", "Snap selected notes";
    EditorSelectAToolWhenCreationModeIs => "请在空闲的点立得模式下选择工具", "請在空閑的點立得模式下選擇工具", "作成操作を終了してからツールを選択してください", "Select a tool when creation mode is idle";
    EditorSelectTheArcToolFirst => "请先选择 Arc 创建工具", "請先選擇 Arc 創建工具", "先に Arc ツールを選択してください", "Select the Arc tool first";
    EditorSelectTheArctapToolFirst => "请先选择 ArcTap 创建工具", "請先選擇 ArcTap 創建工具", "先に ArcTap ツールを選択してください", "Select the ArcTap tool first";
    EditorUndoTheLastEditOrCancelThe => "撤销上一步编辑或取消当前交互草稿", "復原上一步編輯或取消目前交互草稿", "前の編集を戻すか下書きを取り消します", "Undo the last edit or cancel the draft";
    EditorNothingToUndo => "没有可撤销的历史", "沒有可復原的歷史", "元に戻せません", "Nothing to undo";
    EditorRedoTheLastUndoneEdit => "重做上一步撤销的编辑", "重做上一步復原的編輯", "取り消した編集をやり直します", "Redo the last undone edit";
    EditorNothingToRedo => "没有可重做的历史", "沒有可重做的歷史", "やり直せません", "Nothing to redo";
    EditorCancelTheCurrentDraftPointRequestOr => "取消当前交互草稿、采点或暂存提议", "取消目前交互草稿、采點或暫存提議", "下書き・点の指定・提案を取り消します", "Cancel the current draft, point request or proposal";
    EditorCopy => "复制", "複製", "コピー", "Copy";
    EditorChooseWhereToCopyTheSelectedNotes => "开始定位复制当前所选音符", "開始定位複製目前所選音符", "選択ノーツのコピー先を指定します", "Choose where to copy the selected notes";
    EditorCut => "剪切", "剪切", "切り取り", "Cut";
    EditorChooseWhereToMoveTheSelectedNotes => "开始定位剪切当前所选音符", "開始定位剪切目前所選音符", "選択ノーツの移動先を指定します", "Choose where to move the selected notes";
    EditorDeleteTheTargetsOrSelectedNotes => "删除指定目标集合或当前所选音符", "刪除指定目標集合或目前所選音符", "指定または選択したノーツを削除します", "Delete the targets or selected notes";
    EditorDeleteNotes => "删除音符", "刪除音符", "ノーツを削除", "Delete notes";
    EditorMirror => "镜像", "鏡像", "反転", "Mirror";
    EditorMirrorTransferPreview => "水平镜像定位复制或剪切的预览", "水平鏡像定位複製或剪切的預覽", "コピーまたは移動のプレビューを左右反転します", "Mirror the copy or cut preview horizontally";
    MirrorWhileCopying => "复制中镜像", "複製中鏡像", "コピー中反転", "Mirror while copying";
    EditorMirrorTheLanesPositionsAndArcColors => "水平镜像目标音符的轨道、坐标与红蓝颜色", "水平鏡像目標音符的軌道、坐標與紅藍顏色", "レーン・位置・Arc の色を左右反転します", "Mirror the lanes, positions and Arc colors";
    EditorMirrorNotes => "镜像音符", "鏡像音符", "ノーツを反転", "Mirror notes";
    EditorSnap => "时间对齐", "時間對齊", "スナップ", "Snap";
    EditorAlignNotesToTheCurrentSubdivision => "将目标音符的时刻对齐到当前节拍细分网格", "將目標音符的時刻對齊到目前節拍細分網格", "ノーツの時刻を拍の分割に合わせます", "Align notes to the current subdivision";
    EditorSubdivision => "细分密度", "細分密度", "拍の分割数", "Subdivision";
    EditorSplitArctaps => "拆分 ArcTap", "拆分 ArcTap", "ArcTap を分離", "Split ArcTaps";
    EditorMoveArctapsOntoSeparate1MsTraces => "将目标虚线 Arc 上的 ArcTap 拆分为独立 1ms 载体", "將目標虛線 Arc 上的 ArcTap 拆分為獨立 1ms 載體", "各 ArcTap を長さ 1 ms のトレースに移します", "Move ArcTaps onto separate 1 ms traces";
    EditorPatchAttributes => "批量修补属性", "批量修補屬性", "属性を一括更新", "Patch attributes";
    EditorUpdateTargetAttributesIndependentlyOfSelection => "按字段修补目标事件属性（不依赖选区）", "按字段修補目標事件屬性（不依賴選區）", "選択範囲によらず対象の属性を更新します", "Update target attributes independently of selection";
    EditorEditAttributes => "批量修改属性", "批量修改屬性", "属性を一括編集", "Edit attributes";
    EditorSelectParentArc => "选择父 Arc", "選擇父 Arc", "親 Arc を選択", "Select parent Arc";
    EditorSelectTheArcThatOwnsTheSelected => "将当前选中的子 ArcTap 切换为选中其父 Arc", "將目前選中的子 ArcTap 切換為選中其父 Arc", "選択した ArcTap の親 Arc を選択します", "Select the Arc that owns the selected ArcTap";
    EditorClearSelection => "清空选区", "清空選區", "選択を解除", "Clear selection";
    EditorDeselectAllNotes => "清空当前选中音符", "清空目前選中音符", "すべてのノーツの選択を解除します", "Deselect all notes";
    EditorAddTiming => "添加 Timing", "添加 Timing", "Timing を追加", "Add Timing";
    EditorAddATimingAtTheCurrentTime => "在当前时刻向活动 Timing Group 添加一条 Timing", "在目前時刻向活動 Timing Group 添加一條 Timing", "現在のグループの現在時刻に Timing を追加します", "Add a Timing at the current time in this group";
    EditorTime => "时刻", "時刻", "時刻", "Time";
    EditorBeatsPerMeasure => "每小节拍数", "每小節拍數", "小節あたりの拍数", "Beats per measure";
    EditorNewGroup => "新建时间组", "新建時間組", "グループを追加", "New group";
    EditorCreateAGroupWithACopyOf => "复制当前组 Timing 并创建新的 Timing Group", "複製目前組 Timing 並創建新的 Timing Group", "現在の Timing をコピーしてグループを作成します", "Create a group with a copy of the current timing";
    EditorAttributes => "属性", "屬性", "属性", "Attributes";
    EditorNextGroup => "切换下一个时间组", "切換下一個時間組", "次のグループ", "Next group";
    EditorCycleThroughTimingGroups => "循环切换到下一个活动 Timing Group", "循環切換到下一個活動 Timing Group", "次のタイミンググループに切り替えます", "Cycle through timing groups";
    EditorEnterCreationMode => "进入点立得创建模式", "進入點立得創建模式", "作成モードに入ります", "Enter creation mode";
    EditorToggleCreationMode => "开启或退出点立得创建模式", "開啟或退出點立得創建模式", "作成モードを切り替えます", "Toggle creation mode";
    EditorChooseTool => "选择创建工具", "選擇創建工具", "ツールを選択", "Choose tool";
    EditorSelectTheCreationToolSelectTapHold => "选择工具，创建工具会自动开启点立得（select/tap/hold/arc/arctap）", "選擇工具，建立工具會自動開啟點立得（select/tap/hold/arc/arctap）", "ツールを選択し、作成ツールの場合はクリック作成を有効にします（select/tap/hold/arc/arctap）", "Select a tool. Creation tools enable click-to-create (select/tap/hold/arc/arctap)";
    EditorTool => "工具", "工具", "ツール", "Tool";
    EditorInvalidToolType => "无效的工具类型", "無效的工具類型", "ツールの種類が無効です", "Invalid tool type";
    EditorToggleArcType => "切换虚实", "切換虛實", "Arc 種別切替", "Toggle Arc type";
    EditorSwitchNewArcsBetweenSolidAndTrace => "切换新建 Arc 的虚实线型", "切換新建 Arc 的虛實線型", "新しい Arc の通常／トレースを切り替えます", "Switch new Arcs between solid and trace";
    EditorCycleColor => "切换颜色", "切換顏色", "色を切替", "Cycle color";
    EditorSwitchNewArcsBetweenBlueAndRed => "切换新建 Arc 的蓝红颜色", "切換新建 Arc 的藍紅顏色", "新しい Arc の青・赤を切り替えます", "Switch new Arcs between blue and red";
    EditorCycleCurve => "切换曲线类型", "切換曲線類型", "曲線切替", "Cycle curve";
    EditorCycleTheEasingCurveForNewArcs => "循环切换新建 Arc 的曲线缓动类型", "循環切換新建 Arc 的曲線緩動類型", "新しい Arc の補間曲線を切り替えます", "Cycle the easing curve for new Arcs";
    EditorSetArcCurve => "设置 Arc 曲线", "設定 Arc 曲線", "Arc 曲線設定", "Set Arc curve";
    EditorChooseTheCurveForNewArcs => "设置新建 Arc 的曲线类型", "設定新建 Arc 的曲線類型", "新しい Arc の曲線を選びます", "Choose the curve for new Arcs";
    EditorCurve => "曲线", "曲線", "曲線", "Curve";
    EditorInvalidArcCurve => "无效的 Arc 曲线类型", "無效的 Arc 曲線類型", "Arc の曲線が無効です", "Invalid Arc curve";
    EditorSwitchBetweenAttachedAndStandaloneArctaps => "在附着创建与单独创建 ArcTap 之间切换", "在附著創建與單獨創建 ArcTap 之間切換", "ArcTap の単独／接続を切り替えます", "Switch between attached and standalone ArcTaps";
    EditorSetArctapMode => "设置 ArcTap 创建模式", "設定 ArcTap 創建模式", "ArcTap モード設定", "Set ArcTap mode";
    EditorChooseWhetherNewArctapsAreStandalone => "设置是否以单独载体模式创建 ArcTap", "設定是否以單獨載體模式創建 ArcTap", "単独の ArcTap を作成するか選びます", "Choose whether new ArcTaps are standalone";
    EditorStandalone => "单独创建", "單獨創建", "単独作成", "Standalone";
    EditorMissingStandaloneParameter => "缺少 standalone 参数", "缺少 standalone 參數", "standalone パラメーターが必要です", "Missing standalone parameter";
    EditorReselectAttribute => "重选属性", "重選屬性", "属性を再指定", "Reselect attribute";
    EditorPickANewValueInTheViewport => "进入视口重选音符的指定属性", "進入視口重選音符的指定屬性", "ビュー上で新しい属性値を指定します", "Pick a new value in the viewport";
    EditorField => "字段", "字段", "項目", "Field";
    EditorInvalidField => "无效的重选字段", "無效的重選字段", "再指定する項目が無効です", "Invalid field";
    EditorAcceptProposal => "接受提议", "接受提議", "提案を適用", "Accept proposal";
    EditorCommitTheStagedScriptOrAiProposal => "将当前暂存的脚本/AI 提议正式提交到谱面历史", "將目前暫存的腳本/AI 提議正式提交到譜面歷史", "準備済みの編集案を譜面に適用します", "Commit the staged script or AI proposal";
    EditorProposalApplied => "已应用暂存提议", "已應用暫存提議", "提案を適用しました", "Proposal applied";
    EditorRejectProposal => "拒绝提议", "拒絕提議", "提案を却下", "Reject proposal";
    EditorDiscardTheStagedScriptOrAiProposal => "丢弃当前暂存的脚本/AI 提议", "丟棄目前暫存的腳本/AI 提議", "準備済みの編集案を破棄します", "Discard the staged script or AI proposal";
    EditorProposalDiscarded => "已丢弃暂存提议", "已丟棄暫存提議", "提案を破棄しました", "Proposal discarded";
    EditorPickHoldEndTime => "选取 Hold 结束时刻", "選取 Hold 結束時刻", "Hold の終了時刻を指定", "Pick Hold end time";
    EditorPickArcStart => "选取 Arc 起点", "選取 Arc 起點", "Arc の始点を指定", "Pick Arc start";
    EditorPickArcEndTime => "选取 Arc 结束时刻", "選取 Arc 結束時刻", "Arc の終了時刻を指定", "Pick Arc end time";
    EditorPickArcEndPoint => "选取 Arc 终点", "選取 Arc 終點", "Arc の終点を指定", "Pick Arc end point";
    EditorPickArctapPosition => "选取 ArcTap 位置", "選取 ArcTap 位置", "ArcTap の位置を指定", "Pick ArcTap position";
    EditorPickStartTime => "重选起始时刻", "重選起始時刻", "開始時刻を再指定", "Pick start time";
    EditorPickEndTime => "重选结束时刻", "重選結束時刻", "終了時刻を再指定", "Pick end time";
    EditorPickStartPosition => "重选空间起点", "重選空間起點", "始点を再指定", "Pick start position";
    EditorPickEndPosition => "重选空间终点", "重選空間終點", "終点を再指定", "Pick end position";
    EditorPickLane => "重选轨道", "重選軌道", "レーンを再指定", "Pick lane";
    EditorChangeAudioOffset => "修改音频偏移", "修改音訊偏移", "音声オフセット変更", "Change audio offset";
    EditorPointRequestsNeedAtLeastOneStep => "交互采点步骤不能为空", "交互采點步驟不能為空", "点指定のステップが必要です", "Point requests need at least one step";
    EditorPickATime => "选取交互时刻", "選取交互時刻", "時刻を指定", "Pick a time";
    EditorPickAPosition => "选取交互空间坐标", "選取交互空間坐標", "座標を指定", "Pick a position";
    EditorPickANote => "选取交互音符", "選取交互音符", "ノーツを指定", "Pick a note";
    EditorPickAPoint => "交互采点", "交互采點", "点を指定", "Pick a point";
    EditorScriptPreview => "脚本预览", "腳本預覽", "スクリプトプレビュー", "Script preview";
    EditorAiProposalPreview => "AI 提议预览", "AI 提議預覽", "AI 提案プレビュー", "AI proposal preview";
    EditorStandaloneArctap => "单独 ArcTap", "單獨 ArcTap", "単独 ArcTap", "Standalone ArcTap";
    EditorAttachedArctap => "附着 ArcTap", "附著 ArcTap", "配置 ArcTap", "Attached ArcTap";
    EditorDeleteSelectedNotes => "删除所选音符", "刪除所選音符", "選択ノーツを削除", "Delete selected notes";
    EditorCreateTap => "创建 Tap", "創建 Tap", "Tap 作成", "Create Tap";
    EditorAttachArctap => "添加附着 ArcTap", "添加附著 ArcTap", "ArcTap を接続", "Attach ArcTap";
    EditorCreateInViewport => "视口创建", "視口創建", "ビュー上で作成", "Create in viewport";
    EditorCreateHold => "创建 Hold", "創建 Hold", "Hold 作成", "Create Hold";
    EditorCreateStandaloneArctap => "创建单独 ArcTap", "創建單獨 ArcTap", "単独 ArcTap 作成", "Create standalone ArcTap";
    EditorCreateArc => "创建 Arc", "創建 Arc", "Arc 作成", "Create Arc";
    EditorReselectNoteAttribute => "重选音符属性", "重選音符屬性", "ノーツ属性を再指定", "Reselect note attribute";
    EditorTheOperationPageNeedsAnAlwaysVisible => "操作中入口必须包含始终显示的取消命令", "操作中入口必須包含始終顯示的取消命令", "操作中のページには常時表示のキャンセルが必要です", "The operation page needs an always-visible Cancel command";
    EditorMissingOrDuplicateItemId => "菜单项 ID 为空或重复", "選單項 ID 為空或重復", "項目 ID が空か重複しています", "Missing or duplicate item ID";
    EditorChooseAFreeDirection => "需要一个未占用的方向", "需要一個未占用的方向", "空いている方向を選んでください", "Choose a free direction";
    EditorSpecifyANameAndCommandScriptOr => "需要名称和命令、脚本或子菜单", "需要名稱和命令、腳本或子選單", "名前とコマンド・スクリプト・サブメニューの指定が必要です", "Specify a name and command, script or submenu";
    EditorScriptReferencesNeedAFilenameAndTool => "脚本引用需要文件名和工具名", "腳本引用需要文件名和工具名", "ファイル名とツール名が必要です", "Script references need a filename and tool name";
    EditorSubmenuNotFound => "子菜单不存在", "子選單不存在", "サブメニューがありません", "Submenu not found";
    EditorOnlyCreationToolsMayBeSetAs => "进入子菜单时只可选择创建工具", "進入子選單時只可選擇創建工具", "開始動作には作成ツールのみ指定できます", "Only creation tools may be set as entry actions";
    EditorInvalidSlotUseANamedSubmenuIn => "扩展槽无效，固定方向下请使用具名子菜单", "擴展槽無效，固定方向下請使用具名子選單", "固定配置では名前付きサブメニューを使用してください", "Invalid slot; use a named submenu in a fixed layout";
    EditorSelect => "不创建", "不創建", "選択", "Select";
    EditorMoreTypes => "更多类型 ·", "更多類型 ·", "その他 ·", "More types ·";
    EditorAttachToArc => "加在 Arc 上", "加在 Arc 上", "Arc に接続", "Attach to Arc";
    MoreTypesPage => "更多类型", "更多類型", "その他", "More types";
    EditorPrevious => "上一页 ·", "上一頁 ·", "前へ ·", "Previous ·";
    EditorNext => "下一页 ·", "下一頁 ·", "次へ ·", "Next ·";
    EditorEditNoteProperties => "修改音符属性", "修改音符屬性", "ノーツ属性を編集", "Edit note properties";
    EditorMoveNotesToTimingGroup => "移动音符到 Timing Group", "移動音符到 Timing Group", "ノーツをグループに移動", "Move notes to timing group";
    EditorEditTiming => "修改 Timing", "修改 Timing", "Timing を編集", "Edit Timing";
    EditorDeleteTiming => "删除 Timing", "刪除 Timing", "Timing を削除", "Delete Timing";
    EditorAddCamera => "添加 Camera", "添加 Camera", "Camera を追加", "Add Camera";
    EditorEditCamera => "修改 Camera", "修改 Camera", "Camera を編集", "Edit Camera";
    EditorDeleteCamera => "删除 Camera", "刪除 Camera", "Camera を削除", "Delete Camera";
    EditorCreateTimingGroup => "新建 Timing Group", "新建 Timing Group", "グループを作成", "Create timing group";
    EditorDeleteTimingGroup => "删除 Timing Group", "刪除 Timing Group", "グループを削除", "Delete timing group";
    EditorEditGroupAttributes => "修改 Timing Group 属性", "修改 Timing Group 屬性", "グループ属性を編集", "Edit group attributes";
    EditorNoProposalToReview => "当前没有待确认的暂存提议", "目前沒有待確認的暫存提議", "確認待ちの提案はありません", "No proposal to review";
    EditorUseRetimearctapOrReplaceTheParentArc => "不能直接替换子 ArcTap，请使用 RetimeArcTap 或替换父 Arc", "不能直接替換子 ArcTap，請使用 RetimeArcTap 或替換父 Arc", "RetimeArcTap を使うか親 Arc を置き換えてください", "Use RetimeArcTap or replace the parent Arc";
    EditorCouldNotReplaceEventSnapshot => "替换事件快照失败", "替換事件快照失敗", "イベントを置き換えられません", "Could not replace event snapshot";
    EditorOnlyArctapTimingCanBeEdited => "ArcTap 仅支持修改 timing", "ArcTap 僅支持修改 timing", "ArcTap で変更できるのは時刻のみです", "Only ArcTap timing can be edited";
    EditorMoveTheParentArcToChangeIts => "不能单独移动子 ArcTap 的 Timing Group", "不能單獨移動子 ArcTap 的 Timing Group", "グループを変えるには親 Arc を移動してください", "Move the parent Arc to change its timing group";
    EditorParentArcNotFound => "父 Arc 不存在", "父 Arc 不存在", "親 Arc がありません", "Parent Arc not found";
    EditorTargetIsNotAnArc => "目标事件不是 Arc", "目標事件不是 Arc", "対象は Arc ではありません", "Target is not an Arc";
    EditorArctapNotFound => "ArcTap 不存在", "ArcTap 不存在", "ArcTap がありません", "ArcTap not found";
    EditorDensityMustBeFiniteAndNonNegative => "密度系数必须是非负有限数", "密度系數必須是非負有限數", "密度は 0 以上の有限値にしてください", "Density must be finite and non-negative";
    EditorBpmAndBeatsPerMeasureMustBe => "BPM 与每小节拍数必须是有限数", "BPM 與每小節拍數必須是有限數", "BPM と小節あたりの拍数は有限値にしてください", "BPM and beats per measure must be finite";
    EditorInvalidGroupAttributes => "Timing Group 属性格式无效", "Timing Group 屬性格式無效", "グループ属性が無効です", "Invalid group attributes";
    EditorInvalidArcTimeRange => "Arc 起止时刻无效", "Arc 起止時刻無效", "Arc の時間範囲が無効です", "Invalid Arc time range";
    EditorArcPositionsMustBeFinite => "Arc 坐标必须是有限数", "Arc 坐標必須是有限數", "Arc の位置は有限値にしてください", "Arc positions must be finite";
    EditorArcSmoothnessMustBePositiveAndFinite => "Arc 平滑度必须是正有限数", "Arc 平滑度必須是正有限數", "Arc の滑らかさは正の有限値にしてください", "Arc smoothness must be positive and finite";
    EditorAnArcWithArctapsMustBeA => "含 ArcTap 的 Arc 不能设为实线", "含 ArcTap 的 Arc 不能設為實線", "ArcTap がある Arc はトレースにしてください", "An Arc with ArcTaps must be a trace";
    EditorInvalidTapLane => "Tap 轨道无效", "Tap 軌道無效", "Tap のレーンが無効です", "Invalid Tap lane";
    EditorHoldMustEndAfterItsStart => "Hold 结束时间必须晚于开始时间", "Hold 結束時間必須晚于開始時間", "Hold の終了は開始より後にしてください", "Hold must end after its start";
    EditorInvalidHoldLane => "Hold 轨道无效", "Hold 軌道無效", "Hold のレーンが無効です", "Invalid Hold lane";
    EditorFlickPositionAndVelocityMustBeFinite => "Flick 位置或速度必须是有限数", "Flick 位置或速度必須是有限數", "Flick の位置と速度は有限値にしてください", "Flick position and velocity must be finite";
    EditorInvalidCameraParameters => "Camera 参数无效", "Camera 參數無效", "カメラのパラメーターが無効です", "Invalid camera parameters";
    EditorHoldDuration0Ms => "Hold 持续时间 <= 0ms", "Hold 持續時間 <= 0ms", "Hold の長さが 0 ms 以下", "Hold duration ≤ 0 ms";
    EditorZeroLengthArcWithIdenticalEndpoints => "Arc 持续时间 <= 0ms 且坐标相同", "Arc 持續時間 <= 0ms 且坐標相同", "長さがゼロで両端が同じ Arc", "Zero-length Arc with identical endpoints";
    EditorOverlappingTaps => "Tap 重叠", "Tap 重疊", "Tap の重なり", "Overlapping Taps";
    EditorOverlappingArctaps => "ArcTap 重叠", "ArcTap 重疊", "ArcTap の重なり", "Overlapping ArcTaps";
    EditorHoldOverlapsTap => "Hold 与 Tap 重叠", "Hold 與 Tap 重疊", "Hold と Tap の重なり", "Hold overlaps Tap";
    EditorOverlappingHolds => "Hold 重叠", "Hold 重疊", "Hold の重なり", "Overlapping Holds";
    EditorCrossesTiming => "跨越 Timing", "跨越 Timing", "Timing をまたいでいます", "Crosses Timing";
    EditorArcoDefaultSkin => "Arco 默认皮肤", "Arco 預設皮膚", "Arco 既定スキン", "Arco default skin";
    EditorBuiltInArco => "内置默认 (Arco)", "內置預設 (Arco)", "内蔵（Arco）", "Built-in (Arco)";
    ProposeDefault => "仅提案 (默认)", "僅提案（預設）", "提案のみ（既定）", "Propose (default)";
    Auto => "自动确定", "自動確定", "自動", "Auto";
    Appearance => "外观", "外觀", "外観", "Appearance";
    Video => "视频", "視訊", "映像", "Video";
    Editing => "编辑", "編輯", "編集", "Editing";
    ArcNodeEditing => "以节点编辑 Arc", "以節點編輯 Arc", "Arc をノード単位で編集", "Edit Arcs by node";
    ArcNodeEditingDescription => "同步移动相连的 Arc 端点", "同步移動相連的 Arc 端點", "接続した Arc の端点を一緒に移動します", "Move connected Arc endpoints together";
    ArcNodeTolerance => "节点连接容差", "節點連接容差", "ノード接続の許容差", "Node connection tolerance";
    ArcNodeToleranceDescription => "用于匹配相连端点的最大差距", "用於配對相連端點的最大差距", "接続と見なす端点間の最大差", "Maximum difference between connected endpoints";
    ArcNodeTimeTolerance => "时间 (ms)", "時間 (ms)", "時刻 (ms)", "Time (ms)";
    ArcNodePositionTolerance => "坐标", "座標", "座標", "Position";
    InvalidArcNodePositionTolerance => "请输入有效的坐标容差", "請輸入有效的座標容差", "有効な座標の許容差を入力してください", "Enter a valid position tolerance";
    Skin => "皮肤", "皮膚", "スキン", "Skin";
    Audio => "音频", "音訊", "オーディオ", "Audio";
    Shortcuts => "快捷键", "快捷鍵", "ショートカット", "Shortcuts";
    Grid => "网格线", "格線", "グリッド", "Grid";
    SpectrumStyle => "频谱样式", "頻譜樣式", "スペクトラムの表示設定", "Spectrum style";
    MiddleDrag => "中键拖动", "中鍵拖曳", "中ボタンドラッグ", "Middle-button drag";
    DragTime => "中键：拖动时间", "中鍵：拖曳時間", "中ボタン：時刻を移動", "Middle drag: Time";
    DragPosition => "中键：拖动位置", "中鍵：拖曳位置", "中ボタン：位置を移動", "Middle drag: Position";
    DraggingTime => "正在拖动音符时间", "正在拖曳音符時間", "ノーツの時刻を移動中", "Dragging note time";
    DraggingPosition => "正在拖动音符位置", "正在拖曳音符位置", "ノーツの位置を移動中", "Dragging note position";
    SwitchCamera => "切换视角", "切換視角", "視点切替", "Switch camera view";
    SingleArctap => "单 ArcTap", "單 ArcTap", "単体 ArcTap", "Single ArcTap";
    LegacyArctapSubmenu => "ArcTap ·", "ArcTap ·", "ArcTap ·", "ArcTap ·";
    SolidArc => "Arc · 实线", "Arc · 實線", "Arc · 実線", "Arc · Solid";
    TraceArc => "Arc · 虚线 Trace", "Arc · 虛線 Trace", "Arc · トレース", "Arc · Trace";
    BlueArc => "Arc · 蓝色", "Arc · 藍色", "Arc · 青", "Arc · Blue";
    RedArc => "Arc · 红色", "Arc · 紅色", "Arc · 赤", "Arc · Red";
    TraceLine => "虚线 Trace", "虛線 Trace", "トレース", "Trace line";
    SetArcLine => "设置 Arc 线型", "設定 Arc 線型", "Arc の線種を設定", "Set Arc line type";
    SetNewArcLine => "设置新建 Arc 的虚实线型", "設定新建 Arc 的虛實線型", "新しい Arc の通常／トレースを設定します", "Set the line type of new Arcs";
    SetArcColor => "设置 Arc 颜色", "設定 Arc 顏色", "Arc の色を設定", "Set Arc color";
    SetNewArcColor => "设置新建 Arc 的颜色（0–3）", "設定新建 Arc 的顏色（0–3）", "新しい Arc の色（0～3）を設定します", "Set the color of new Arcs (0–3)";
    MissingVoid => "缺少 void 参数", "缺少 void 參數", "void パラメーターが必要です", "Missing void parameter";
    InvalidArcColor => "Arc 颜色须为 0–3", "Arc 顏色須為 0–3", "Arc の色は 0～3 を指定してください", "Arc color must be 0–3";
    Spectrum => "轨道频谱", "軌道頻譜", "スペクトラム", "Spectrum";
    RadialMenu => "右键轮盘", "右鍵轉盤", "円形メニュー", "Radial menu";
    TrackMask => "暗色遮罩", "暗色遮罩", "暗転マスク", "Dark mask";
    WipeFade => "整体渐变", "整體漸變", "フェード", "Fade";
    WipeUp => "向上 · 近到远", "向上 · 近到遠", "手前から奥へ", "Up · near to far";
    WipeDown => "向下 · 远到近", "向下 · 遠到近", "奥から手前へ", "Down · far to near";
    WipeLeft => "向左", "向左", "左へ", "To the left";
    WipeRight => "向右", "向右", "右へ", "To the right";
    WipeIn => "两侧向中间", "兩側向中間", "両端から中央へ", "Edges to center";
    WipeOut => "中间向两侧", "中間向兩側", "中央から両端へ", "Center to edges";
    Plugins => "插件", "外掛", "プラグイン", "Plugins";
    PluginsFolder => "打开插件目录", "開啟外掛目錄", "フォルダーを開く", "Open Plugins folder";
    PluginsReload => "重新扫描", "重新掃描", "再スキャン", "Rescan";
    PluginSafeMode => "安全模式", "安全模式", "セーフモード", "Safe mode";
    PluginHelp => "仅启用可信插件。普通音符保存到 .aff，插件扩展保存到同名 .arco。", "僅啟用可信外掛。一般音符儲存至 .aff，外掛擴充儲存至同名 .arco。", "信頼できるプラグインのみ有効にしてください。通常ノーツは .aff、拡張は同名の .arco に保存されます。", "Enable trusted plugins only. Notes save to .aff and extensions to the matching .arco.";
    NoPlugins => "将插件文件夹放入 Plugins 目录，然后重新扫描。", "將外掛資料夾放入 Plugins 目錄，然後重新掃描。", "Plugins にフォルダーを追加して再スキャンしてください。", "Place plugin folders in Plugins, then rescan.";
    PluginCurves => "Arc 缓动", "Arc 緩動", "Arc イージング", "Arc curves";
    PluginColors => "Arc 颜色", "Arc 顏色", "Arc の色", "Arc colors";
    MissingPlugin => "缺少插件", "缺少外掛", "未読み込み", "Unavailable";
    AiMcp => "AI 与 MCP", "AI 與 MCP", "AI と MCP", "AI & MCP";
    About => "关于", "關於", "このアプリについて", "About";
    Settings => "设置", "設定", "設定", "Settings";
    AppTheme => "应用主题", "應用主題", "テーマ", "App theme";
    ColorsForTheEditorAndItsControls => "选择编辑器窗口和控件的颜色", "選擇編輯器視窗和控件的顏色", "ウィンドウとコントロールの配色", "Colors for the editor and its controls";
    System => "跟随系统", "跟隨系統", "システム", "System";
    Light => "浅色", "淺色", "ライト", "Light";
    Dark => "深色", "深色", "ダーク", "Dark";
    MicaTexture => "桌面材质", "桌面材質", "デスクトップの質感", "Desktop materials";
    AddASubtleTextureToTheWindow => "为工具栏添加云母纹理，并为浮层启用毛玻璃", "為工具列加入雲母紋理，並為浮層啟用霧面玻璃", "ツールバーにマイカの質感を加え、ポップアップにすりガラス効果を適用", "Add Mica to toolbars and frosted glass to overlays";
    Motion => "界面动效", "界面動效", "アニメーション", "Motion";
    AnimateButtonsAndWindowTransitions => "按钮反馈和窗口打开过渡", "按鈕反饋和視窗打開過渡", "ボタン操作や画面の切り替えを滑らかにします", "Animate buttons and window transitions";
    Language => "界面语言", "界面語言", "表示言語", "Language";
    LanguageHint => "立即更改编辑器语言", "立即更改編輯器語言", "エディターの言語をすぐに切り替えます", "Change the editor language immediately";
    UndoHistory => "撤销次数", "復原次數", "元に戻す回数", "Undo history";
    NumberOfEditsToKeep => "保留的编辑历史步数", "保留的編輯歷史步數", "保持する編集履歴の件数", "Number of edits to keep";
    AudioSyncMode => "音画同步模式", "音畫同步模式", "音声同期モード", "Audio sync mode";
    AudioSyncClock => "独立时钟", "獨立時鐘", "独立時計", "Clock";
    AudioSyncFollow => "跟随音频", "跟隨音訊", "音声に追従", "Follow audio";
    AudioSyncStrict => "严格音频", "嚴格音訊", "厳密同期", "Strict audio";
    AudioSyncClockHint => "启动时按延迟设置对齐，随后由独立时钟推进", "啟動時依延遲設定對齊，隨後由獨立時鐘推進", "開始時に遅延を調整し、その後は独立時計で進みます", "Align at startup, then use the playback clock";
    AudioSyncFollowHint => "跟随音频输出，设备异常时由时钟继续推进", "跟隨音訊輸出，裝置異常時由時鐘繼續推進", "音声出力に追従し、出力が途切れても時計は進みます", "Follow audio output and keep going if it stalls";
    UseAudioSyncMode => "用法：audio-sync clock|follow|strict", "用法：audio-sync clock|follow|strict", "使い方：audio-sync clock|follow|strict", "Use audio-sync clock|follow|strict";
    GlobalAudioOffset => "全局音频偏移", "全局音訊偏移", "全体の音声オフセット", "Global audio offset";
    GlobalAudioOffsetHint => "补偿本机输出固定延迟（毫秒），不修改谱面 AudioOffset", "補償本機輸出固定延遲（毫秒），不修改譜面 AudioOffset", "出力の固定遅延を補正（ms）。譜面の AudioOffset は変更しません", "Compensate for local output delay (ms). Chart AudioOffset stays unchanged.";
    HorizontalGrid => "水平编辑网格", "水平編輯格線", "水平編集グリッド", "Horizontal editing grid";
    VerticalGrid => "垂直编辑网格", "垂直編輯格線", "垂直編集グリッド", "Vertical editing grid";
    XAxisRangeAndSpacing => "X 轴范围与间隔", "X 軸范圍與間隔", "X 軸の範囲と間隔", "X-axis range and spacing";
    YAxisRangeAndSpacing => "Y 轴范围与间隔", "Y 軸范圍與間隔", "Y 軸の範囲と間隔", "Y-axis range and spacing";
    AiPermissions => "AI 权限模式", "AI 權限模式", "AI の権限", "AI permissions";
    ChooseHowAgentsMayEditChartsDefault => "控制 AI Agent 编辑谱面的权限（默认仅提案）", "控制 AI Agent 編輯譜面的權限（預設僅提案）", "AI に許可する譜面操作（初期設定：提案のみ）", "Choose how agents may edit charts (default: propose)";
    ReadOnly => "只读", "只讀", "閲覧のみ", "Read only";
    Propose => "仅提案", "僅提案", "提案のみ", "Propose";
    Edit => "直接编辑", "直接編輯", "直接編集", "Edit";
    LiveMcpServer => "实时 MCP 服务", "實時 MCP 服務", "リアルタイム MCP サーバー", "Live MCP server";
    LocalConnectionsAndGpuPreviewsOn127 => "仅监听本机 127.0.0.1，支持实时联动与 GPU 预览", "僅監聽本機 127.0.0.1，支持實時聯動與 GPU 預覽", "127.0.0.1 でのみ接続を受け付け、GPU プレビューに対応します", "Local connections and GPU previews on 127.0.0.1 only";
    StopServer => "停止服务", "停止服務", "停止", "Stop server";
    StartServer => "启动服务", "啟動服務", "起動", "Start server";
    CopyAddress => "复制地址", "複製地址", "アドレスをコピー", "Copy address";
    StartMcpOnLaunch => "启动时自动开启 MCP", "啟動時自動開啟 MCP", "起動時に MCP を開始", "Start MCP on launch";
    ListenOnTheLocalMcpPortWhen => "打开桌面编辑器时自动监听本地 MCP 端口", "打開桌面編輯器時自動監聽本地 MCP 連接埠", "エディター起動時にローカルポートで待ち受けます", "Listen on the local MCP port when Arco opens";
    McpPort => "MCP 监听端口", "MCP 監聽連接埠", "MCP ポート", "MCP port";
    LocalPortOn127001 => "本机 127.0.0.1 端口号（1024–65535）", "本機 127.0.0.1 連接埠號（1024–65535）", "127.0.0.1 のポート番号（1024～65535）", "Local port on 127.0.0.1 (1024–65535)";
    ExternalTools => "外置工具", "外置工具", "外部ツール", "External tools";
    ReloadScripts => "重载外置工具", "重新載入外置工具", "外部ツールを再読み込み", "Reload tools";
    ExternalToolsEmpty => "将 .lua 文件放入 ExternalTools 目录，再点上方刷新或在编辑设置中重载。", "將 .lua 檔案放入 ExternalTools 目錄，再點上方重新整理或在編輯設定中重新載入。", "ExternalTools に .lua ファイルを入れ、上の更新ボタンか編集設定から再読み込みしてください。", "Place .lua files in ExternalTools, then refresh here or reload tools in Editing settings.";
    OpenEditingSettings => "打开编辑设置", "開啟編輯設定", "編集設定を開く", "Open editing settings";
    RunExternalTool => "运行", "執行", "実行", "Run";
    InterfaceFonts => "界面字体", "界面字體", "表示フォント", "Interface fonts";
    FontLicenses => "字体许可", "字體許可", "フォントライセンス", "Font licenses";
    VersionPrefix => "版本 ", "版本 ", "バージョン ", "Version ";
    RuntimeLog => "运行日志", "運行日志", "実行ログ", "Runtime log";
    WindowGraphicsAndProjectEvents => "查看窗口、图形与工程的运行记录", "查看視窗、圖形與工程的運行記錄", "ウィンドウ・描画・プロジェクトの記録", "Window, graphics and project events";
    OpenLog => "打开日志", "打開日志", "ログを開く", "Open log";
    PerformanceMonitor => "性能监视", "性能監視", "性能モニター", "Performance monitor";
    ShowDeviceLoadAndRenderingStatsIn => "在右下角显示设备负载与渲染统计", "在右下角顯示設備負載與渲染統計", "右下にデバイス負荷と描画統計を表示します", "Show device load and rendering stats in the lower right";
    WindowResolution => "窗口分辨率", "視窗分辨率", "ウィンドウ解像度", "Window resolution";
    ContentSizeInWindowedMode => "窗口模式下的客户区尺寸", "視窗模式下的客戶區尺寸", "ウィンドウモードの表示領域", "Content size in windowed mode";
    FullScreen => "全屏", "全屏", "全画面", "Full screen";
    UseTheCurrentDisplayResolution => "使用显示器的当前分辨率", "使用顯示器的目前分辨率", "ディスプレイの現在の解像度を使用します", "Use the current display resolution";
    FrameLimit => "帧数限制", "幀數限制", "フレーム上限", "Frame limit";
    MaximumFrameRateDuringPlaybackAndRedraws => "播放及连续刷新时的最高帧率", "播放及連續刷新時的最高幀率", "再生・連続描画時の最大フレームレート", "Maximum frame rate during playback and redraws";
    Vsync => "垂直同步", "垂直同步", "垂直同期", "VSync";
    PresentFramesInSyncWithTheDisplay => "与显示器刷新同步呈现", "與顯示器刷新同步呈現", "ディスプレイの更新に合わせて描画します", "Present frames in sync with the display";
    Antialiasing => "抗锯齿", "抗鋸齒", "アンチエイリアス", "Antialiasing";
    SmoothHighContrastEdgesInTheViewport => "平滑视口内的高对比边缘", "平滑視口內的高對比邊緣", "輪郭のギザギザを滑らかにします", "Smooth high-contrast edges in the viewport";
    PostProcessing => "后处理", "後處理", "後処理", "Post-processing";
    ApplyLightSharpeningToTheViewport => "对视口画面应用轻度锐化", "對視口畫面應用輕度銳化", "プレビューを軽くシャープにします", "Apply light sharpening to the viewport";
    VsyncFrameLimitHint => "已启用垂直同步，高于显示器刷新率的上限由显示器接管", "已啟用垂直同步，高於螢幕更新率的上限由螢幕接管", "垂直同期中は画面のリフレッシュレートが上限になります", "With VSync, the display refresh rate caps higher limits.";
    TrackSpectrumHint => "在轨道上显示实时音频频谱", "在軌道上顯示即時音訊頻譜", "レーンに音声スペクトラムをリアルタイムで表示します", "Show the live audio spectrum on the track.";
    TrackSpectrum => "启用轨道频谱", "啟用軌道頻譜", "スペクトラムを表示", "Track spectrum";
    ShowTheSongSLogFrequencySpectrum => "在轨道上显示歌曲的对数频谱", "在軌道上顯示歌曲的對數頻譜", "楽曲の対数スペクトラムをレーンに表示します", "Show the song’s log-frequency spectrum on the track";
    HideDuringPlayback => "播放与录制时隐藏", "播放與錄制時隱藏", "再生・録画時に隠す", "Hide during playback";
    AlsoHideInPreviewAndObsRecordings => "纯预览和 OBS 录制也使用此设置", "純預覽和 OBS 錄制也使用此設定", "プレビューと OBS 録画にも適用します", "Also hide in preview and OBS recordings";
    FrequencyLayout => "频率分布", "頻率分布", "周波数の配置", "Frequency layout";
    ChooseWhereLowFrequenciesAppear => "选择低频在轨道上的位置", "選擇低頻在軌道上的位置", "レーン上の低音域の位置", "Choose where low frequencies appear";
    BassLeft => "左低右高", "左低右高", "左が低音", "Bass left";
    Centered => "中心对称", "中心對稱", "中央対称", "Centered";
    NoiseFloor => "噪底阈值", "噪底閾值", "ノイズフロア", "Noise floor";
    HideFrequenciesBelowThisThreshold => "低于阈值的频谱完全透明", "低於閾值的頻譜完全透明", "しきい値より弱い成分を隠します", "Hide frequencies below this threshold";
    Gain => "增益", "增益", "ゲイン", "Gain";
    AdjustSpectrumIntensity => "调整频谱的显示强度", "調整頻譜的顯示強度", "スペクトラムの強さを調整します", "Adjust spectrum intensity";
    Opacity => "透明度", "透明度", "不透明度", "Opacity";
    AdjustHowMuchOfTheTrackShows => "调整频谱覆盖轨道的浓淡", "調整頻譜覆蓋軌道的濃淡", "レーンに重ねる濃さを調整します", "Adjust how much of the track shows through";
    MusicVolume => "谱面音量", "譜面音量", "楽曲音量", "Music volume";
    SongPlaybackLevel => "歌曲播放音量", "歌曲播放音量", "楽曲の再生音量", "Song playback level";
    HitVolume => "判定音量", "判定音量", "判定音量", "Hit volume";
    NoteHitSoundLevel => "音符判定音效音量", "音符判定音效音量", "ノーツの効果音量", "Note hit sound level";
    DefaultOutputHint => "使用所选 API 的默认输出设备", "使用所選 API 的預設輸出設備", "選択した API の既定の出力デバイス", "Default output device for the selected API";
    AudioApi => "音频 API", "音訊 API", "オーディオ API", "Audio API";
    BufferUnits => "单位为帧，0 为自动", "單位為幀，0 為自動", "フレーム数（0 は自動）", "Frames (0 = automatic)";
    BufferSize => "缓冲大小", "緩沖大小", "バッファサイズ", "Buffer size";
    DeviceBuffer => "设备缓冲", "設備緩沖", "デバイスバッファ", "Device buffer";
    PcmInputBuffer => "PCM 输入缓冲", "PCM 輸入緩沖", "PCM 入力バッファ", "PCM input buffer";
    PauseTheClockWhileTheDeviceWaits => "设备等待 PCM 或恢复期间暂停画面时钟", "設備等待 PCM 或還原期間暫停畫面時鐘", "PCM 待機中や復旧中は再生時計を止めます", "Pause the clock while the device waits for PCM or recovers";
    OutputTimeHint => "使用音频设备报告的预计出声时刻", "使用音訊設備報告的預計出聲時刻", "デバイスが報告する出力予定時刻を使用します", "Use the output time reported by the device";
    CompensateOutputLatency => "自动补偿输出延迟", "自動補償輸出延遲", "出力遅延を自動補正", "Compensate output latency";
    SystemDefault => "系统默认", "系統預設", "システム既定", "System default";
    Time => "时间", "時間", "時刻", "Time";
    EndTime => "结束时间", "結束時間", "終了時刻", "End time";
    Lane => "轨道", "軌道", "レーン", "Lane";
    StartPosition => "开始位置", "開始位置", "開始位置", "Start position";
    EndPosition => "结束位置", "結束位置", "終了位置", "End position";
    Curve => "曲线类型", "曲線類型", "曲線", "Curve";
    Smoothness => "平滑度", "平滑度", "滑らかさ", "Smoothness";
    Color => "颜色", "顏色", "色", "Color";
    ArcType => "虚实", "虛實", "Arc の種類", "Arc type";
    TimingGroup => "时间组", "時間組", "タイミンググループ", "Timing group";
    Trace => "虚", "虛", "トレース", "Trace";
    Solid => "实", "實", "通常", "Solid";
    SelectParentArc => "选中所在的 Arc", "選中所在的 Arc", "親 Arc を選択", "Select parent Arc";
    DetachArctaps => "分离其上的 Arctap", "分離其上的 Arctap", "ArcTap を分離", "Detach ArcTaps";
    NoteProperties => "音符属性", "音符屬性", "ノーツの属性", "Note properties";
    Unpin => "取消固定", "取消固定", "固定を解除", "Unpin";
    Pin => "固定", "固定", "固定", "Pin";
    SelectNoteHint => "选择音符以查看属性", "選擇音符以查看屬性", "属性を表示するにはノーツを選択してください", "Select a note to view its properties";
    TimingEditor => "Timing 编辑", "Timing 編輯", "タイミング編集", "Timing editor";
    SceneControl => "Scenecontrol", "Scenecontrol", "Scenecontrol", "Scenecontrol";
    SceneControlFormat => "请输入有效的场景控制语句，例如 1500, trackdisplay, 1.00, 0", "請輸入有效的場景控制語句，例如 1500, trackdisplay, 1.00, 0", "有効なシーン制御を入力してください（例 1500, trackdisplay, 1.00, 0）", "Enter a valid scene control, for example 1500, trackdisplay, 1.00, 0";
    CameraTab => "Camera", "Camera", "Camera", "Camera";
    CameraFormat => "请输入有效的 Camera 语句，例如 1500, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, l, 1000", "請輸入有效的 Camera 語句，例如 1500, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, l, 1000", "有効な Camera 文を入力してください（例 1500, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, l, 1000）", "Enter a valid Camera statement, for example 1500, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, l, 1000";
    ActiveGroup => "当前时间组", "目前時間組", "現在のグループ", "Active group";
    NewGroup => "+ 新建时间组", "+ 新建時間組", "＋ グループ追加", "+ New group";
    LocalMcpServerRunning => "本地 MCP 服务 · 运行中", "本地 MCP 服務 · 運行中", "ローカル MCP · 稼働中", "Local MCP server · Running";
    LocalMcpServerStopped => "本地 MCP 服务 · 未启动", "本地 MCP 服務 · 未啟動", "ローカル MCP · 停止中", "Local MCP server · Stopped";
    InspectChartsImagesAndOcclusionWithoutEditing => "仅允许查谱、看图与遮挡检测，禁止修改", "僅允許查譜、看圖與遮擋檢測，禁止修改", "譜面・画像・遮蔽の確認のみ許可します", "Inspect charts, images and occlusion without editing";
    PreviewProposedEditsBeforeAcceptingThem => "默认：修改先以幽灵预览呈现，由你确认", "預設：修改先以幽靈預覽呈現，由你確認", "編集案をプレビューしてから適用します", "Preview proposed edits before accepting them";
    WriteToTheChartDirectlyUndoWith => "允许直接写入谱面（Ctrl+Z 可一步撤销）", "允許直接寫入譜面（Ctrl+Z 可一步復原）", "譜面を直接編集します（Ctrl+Z で取り消し）", "Write to the chart directly; undo with Ctrl+Z";
    PendingPreview => "待审幽灵提案", "待審幽靈提案", "確認待ちの編集案", "Pending preview";
    NoPendingProposals => "待审提案 · 无", "待審提案 · 無", "確認待ちの提案なし", "No pending proposals";
    AiAndScriptPreviewsAppearHere => "AI 或脚本预览提交后将显示于此", "AI 或腳本預覽提交後將顯示于此", "AI やスクリプトの提案がここに表示されます", "AI and script previews appear here";
    AcceptProposal => "接受提案", "接受提案", "提案を適用", "Accept proposal";
    RejectProposal => "拒绝提案", "拒絕提案", "提案を却下", "Reject proposal";
    ObsConnectionSettings => "连接设置", "連線設定", "接続設定", "Connection settings";
    ObsPreview => "OBS 快速预览", "OBS 快速預覽", "OBS プレビュー", "OBS preview";
    CommandPaletteHint => "Enter 执行 · Esc 关闭", "Enter 執行 · Esc 關閉", "Enter で実行 · Esc で閉じる", "Enter to run · Esc to close";
    TimingTab => "Timing", "Timing", "Timing", "Timing";
    StartChartCheck => "开始检查", "開始檢查", "チェックを開始", "Start check";
    OpenBackgroundFolder => "打开背景目录", "開啟背景目錄", "背景フォルダーを開く", "Open background folder";
    HotkeyCapture => "请按键…", "請按鍵…", "キー入力…", "Press a key…";
    HotkeyHelp => "选择一个键帽以更改快捷键", "選擇一個鍵帽以變更快速鍵", "キーキャップを選んでショートカットを変更", "Select a keycap to change its shortcut";
    ResetHotkeys => "恢复默认快捷键", "還原預設快速鍵", "既定のショートカットに戻す", "Reset shortcuts";
    ProjectCommand => "工程命令", "工程命令", "プロジェクトコマンド", "Project command";
    Quit => "退出", "退出", "終了", "Quit";
    DeleteGroup => "删除时间组", "刪除時間組", "グループを削除", "Delete group";
    RecoverChart => "恢复谱面", "還原譜面", "譜面の復元", "Recover chart";
    ServerIp => "服务器 IP", "伺服器 IP", "サーバー IP", "Server IP";
    ServerPort => "服务器端口", "伺服器連接埠", "ポート", "Server port";
    Password => "服务器密码", "伺服器密碼", "パスワード", "Password";
    UsePassword => "启用密码", "啟用密碼", "パスワードを使用", "Use password";
    DisconnectObs => "断开 OBS", "斷開 OBS", "OBS を切断", "Disconnect OBS";
    ConnectToObs => "连接到 OBS", "連接到 OBS", "OBS に接続", "Connect to OBS";
    StopRecording => "停止录制", "停止錄制", "録画を停止", "Stop recording";
    QuickPreview => "快速预览", "快速預覽", "クイックプレビュー", "Quick preview";
    PlaybackPreview => "完整播放预览", "完整播放預覽", "通し再生プレビュー", "Playback Preview";
    ThisChartHasUnsavedChanges => "当前谱面尚有未保存的更改。", "目前譜面尚有未儲存的更改。", "譜面に未保存の変更があります。", "This chart has unsaved changes.";
    SaveAndQuit => "保存并退出", "儲存並退出", "保存して終了", "Save and quit";
    DiscardAndQuit => "放弃更改并退出", "放棄更改並退出", "保存せず終了", "Discard and quit";
    SwitchDifficulty => "切换难度", "切換難度", "難易度切替", "Switch difficulty";
    SaveAndSwitch => "保存并切换", "儲存並切換", "保存して切替", "Save and switch";
    DiscardAndSwitch => "不保存切换", "不儲存切換", "保存せず切替", "Discard and switch";
    OpenChart => "打开谱面", "打開譜面", "譜面を開く", "Open chart";
    SaveAndOpen => "保存并打开", "儲存並打開", "保存して開く", "Save and open";
    DiscardAndOpen => "不保存打开", "不儲存打開", "保存せず開く", "Discard and open";
    DeleteThisGroupAndAllItsEvents => "删除时间组及其全部事件？此操作可以撤销。", "刪除時間組及其全部事件？此操作可以復原。", "グループとすべてのイベントを削除しますか？この操作は取り消せます。", "Delete this group and all its events? You can undo this.";
    Delete => "删除", "刪除", "削除", "Delete";
    ReloadChart => "重新读取当前谱面", "重新讀取目前譜面", "譜面を再読み込み", "Reload chart";
    RestoreLatestAutosave => "恢复最近的自动保存", "還原最近的自動儲存", "最新の自動保存を復元", "Restore latest autosave";
    RestoreLatestBackup => "恢复最近的备份", "還原最近的備份", "最新のバックアップを復元", "Restore latest backup";
    ChartChecks => "设计规则检查", "設計規則檢查", "譜面チェック", "Chart checks";
    RunACheckToSeeResults => "请点击检查", "請點擊檢查", "チェックを実行してください", "Run a check to see results";
    Check => "检查", "檢查", "チェック", "Check";
    Close => "关闭", "關閉", "閉じる", "Close";
    Ok => "确定", "確定", "OK", "OK";
    Unavailable => "当前不可用", "目前不可用", "使用できません", "Unavailable";
    ClickToExpand => "点击展开", "點擊展開", "クリックで展開", "Click to expand";
    ClickToSelect => "点击确认", "點擊確認", "クリックで決定", "Click to select";
    HoverToExpand => "停留展开", "停留展開", "ホバーで展開", "Hover to expand";
    ReleaseToSelect => "松开确认", "松開確認", "離して決定", "Release to select";
    NoCommandsAvailable => "无可用命令", "無可用命令", "利用可能なコマンドなし", "No commands available";
    ClickToClose => "点击收起", "點擊收起", "クリックで閉じる", "Click to close";
    ReleaseToClose => "松开收起", "松開收起", "離して閉じる", "Release to close";
    ClickTheCenterToClose => "点击中央收起", "點擊中央收起", "中央をクリックして閉じる", "Click the center to close";
    ReleaseToCancel => "松开取消", "松開取消", "離してキャンセル", "Release to cancel";
    LightSkin => "光芒", "光芒", "光", "Light";
    Conflict => "纷争", "紛爭", "対立", "Conflict";
    Colorless => "消色", "消色", "無色", "Colorless";
    Lephon => "歧界", "歧界", "リフォン", "Lephon";
    SearchBackgrounds => "搜索背景……", "搜尋背景……", "背景を検索…", "Search backgrounds…";
    SkinPack => "皮肤包", "皮膚包", "スキンパック", "Skin pack";
    ShutterStyle => "快门样式", "快門樣式", "シャッターの種類", "Shutter style";
    ShutterAuto => "自动匹配", "自動配對", "曲に合わせる", "Auto";
    ShutterFinale => "终末", "終末", "終焉", "Finale";
    ShutterFractureRay => "Fracture Ray", "Fracture Ray", "Fracture Ray", "Fracture Ray";
    ShutterGrievousLady => "Grievous Lady", "Grievous Lady", "Grievous Lady", "Grievous Lady";
    ShutterTempestissimo => "Tempestissimo", "Tempestissimo", "Tempestissimo", "Tempestissimo";
    ShutterArknights => "明日方舟", "明日方舟", "アークナイツ", "Arknights";
    ShutterArghena => "Arghena", "Arghena", "Arghena", "Arghena";
    ShutterLephon => "Lephon", "Lephon", "Lephon", "Lephon";
    ShutterUndyingMacula => "Undying Macula", "Undying Macula", "Undying Macula", "Undying Macula";
    ShutterDeinosPhainein => "Deinos Phainein", "Deinos Phainein", "Deinos Phainein", "Deinos Phainein";
    ShutterCatCry => "CatCry", "CatCry", "CatCry", "CatCry";
    ShutterCourse => "段位", "段位", "コース", "Course";
    NoteSide => "物件侧", "物件側", "ノーツのサイド", "Note side";
    FollowTrackSide => "跟随轨道侧", "跟隨軌道側", "トラックのサイドに従う", "Follow track side";
    BackgroundFolder => "背景文件夹", "背景資料夾", "背景フォルダー", "Background folder";
    Open => "打开", "打開", "開く", "Open";
    Reload => "重载", "重新載入", "再読み込み", "Reload";
    Side => "侧", "側", "サイド", "Side";
    Theme => "主题", "主題", "テーマ", "Theme";
    NoteStyle => "物件样式", "物件樣式", "ノーツスタイル", "Note style";
    ChooseSkin => "选择皮肤包", "選擇皮膚包", "スキンを選択", "Choose skin";
    ResetToDefault => "恢复默认", "還原預設", "既定に戻す", "Reset to default";
    ReloadSkin => "重载皮肤", "重新載入皮膚", "スキン再読込", "Reload skin";
    SkinBackgrounds => "皮肤内置背景", "皮膚內置背景", "スキンの背景", "Skin backgrounds";
    NoMatchingSkinBackgrounds => "没有匹配的皮肤内置背景", "沒有匹配的皮膚內置背景", "一致する背景がありません", "No matching skin backgrounds";
    CustomBackgrounds => "自定义背景", "自定義背景", "カスタム背景", "Custom backgrounds";
    NoMatchingCustomBackgrounds => "没有匹配的自定义背景", "沒有匹配的自定義背景", "一致するカスタム背景がありません", "No matching custom backgrounds";
    NoCustomBackgroundsAvailable => "没有可用的自定义背景", "沒有可用的自定義背景", "カスタム背景はありません", "No custom backgrounds available";
    Save => "保存", "儲存", "保存", "Save";
    Undo => "撤销", "復原", "元に戻す", "Undo";
    Redo => "重做", "重做", "やり直す", "Redo";
    CopySelection => "复制所选", "複製所選", "選択項目をコピー", "Copy selection";
    CutSelection => "剪切所选", "剪切所選", "選択項目を切り取り", "Cut selection";
    DeleteSelection => "删除所选", "刪除所選", "選択項目を削除", "Delete selection";
    MirrorSelection => "镜像所选", "鏡像所選", "選択項目を反転", "Mirror selection";
    SnapSelection => "时间对齐所选", "時間對齊所選", "選択項目をスナップ", "Snap selection";
    PlayStop => "播放 / 停止", "播放 / 停止", "再生／停止", "Play / stop";
    HoldToPlay => "仅在按下时播放", "僅在按下時播放", "押している間だけ再生", "Hold to play";
    ToggleCreationTools => "切换点立得", "切換點立得", "作成ツール切替", "Toggle creation tools";
    SelectionMode => "不创建模式", "不創建模式", "選択モード", "Selection mode";
    TapMode => "Tap模式", "Tap模式", "Tap モード", "Tap mode";
    HoldMode => "Hold模式", "Hold模式", "Hold モード", "Hold mode";
    ArcMode => "Arc模式", "Arc模式", "Arc モード", "Arc mode";
    ArctapMode => "ArcTap模式", "ArcTap模式", "ArcTap モード", "ArcTap mode";
    ToggleArcType => "切换Arc虚实", "切換Arc虛實", "Arc 種別切替", "Toggle Arc type";
    CycleArcColor => "切换Arc颜色", "切換Arc顏色", "Arc 色切替", "Cycle Arc color";
    CycleArcCurve => "切换Arc曲线类型", "切換Arc曲線類型", "Arc 曲線切替", "Cycle Arc curve";
    ToggleArctapMode => "切换 ArcTap 模式", "切換 ArcTap 模式", "ArcTap モード切替", "Toggle ArcTap mode";
    ToggleGrid => "切换网格线", "切換格線", "グリッド切替", "Toggle grid";
    ReselectTime => "重新选择时间", "重新選擇時間", "時刻を再指定", "Reselect time";
    ReselectEndTime => "重新选择结束时间", "重新選擇結束時間", "終了時刻を再指定", "Reselect end time";
    ReselectStartPosition => "重新选择开始位置", "重新選擇開始位置", "開始位置を再指定", "Reselect start position";
    ReselectEndPosition => "重新选择结束位置", "重新選擇結束位置", "終了位置を再指定", "Reselect end position";
    ReselectLane => "重新选择轨道", "重新選擇軌道", "レーンを再指定", "Reselect lane";
    ScrollForward => "向前滚动", "向前滾動", "先にスクロール", "Scroll forward";
    ScrollBack => "向后滚动", "向後滾動", "前にスクロール", "Scroll back";
    NextBeat => "跳转到下一拍", "跳轉到下一拍", "次の拍", "Next beat";
    PreviousBeat => "跳转到上一拍", "跳轉到上一拍", "前の拍", "Previous beat";
    NextMeasure => "跳转到下一小节", "跳轉到下一小節", "次の小節", "Next measure";
    PreviousMeasure => "跳转到上一小节", "跳轉到上一小節", "前の小節", "Previous measure";
    JumpToStart => "跳转到开头", "跳轉到開頭", "先頭へ", "Jump to start";
    JumpToEnd => "跳转到结尾", "跳轉到結尾", "末尾へ", "Jump to end";
    MultiSelect => "多选", "多選", "複数選択", "Multi-select";
    RangeSelection => "段落选择", "段落選擇", "範囲選択", "Range selection";
    Selection => "选择", "選擇", "選択", "Selection";
    EditHotkeys => "编辑命令", "編輯指令", "編集コマンド", "Edit commands";
    SelectionActions => "操作所选", "操作所選", "選択項目の操作", "Selection actions";
    CreationTools => "点立得", "點立得", "作成ツール", "Creation tools";
    Reselect => "重新选择", "重新選擇", "再指定", "Reselect";
    Playback => "播放控制", "播放控制", "再生操作", "Playback";
    Navigation => "时间跳转", "時間跳轉", "移動", "Navigation";
    Other => "其他", "其他", "その他", "Other";
    Reset => "重置", "重置", "リセット", "Reset";
    Cancel => "取消", "取消", "キャンセル", "Cancel";
    Track => "曲目", "曲目", "楽曲", "Track";
    PreviewAssets => "试听与资源", "試聽與資源", "試聴と素材", "Preview & assets";
    SongTitles => "多语言曲名", "多語言曲名", "各言語の曲名", "Song titles";
    Difficulty => "难度", "難度", "難易度", "Difficulty";
    TrackNumber => "曲目编号", "曲目編號", "曲番号", "Track number";
    SideSonglist => "所属侧", "所屬側", "サイド", "Side";
    PreviewStart => "试听开始时间", "試聽開始時間", "試聴開始", "Preview start";
    PreviewEnd => "试听结束时间", "試聽結束時間", "試聴終了", "Preview end";
    ReleaseDate => "发布日期", "發布日期", "公開日", "Release date";
    ProjectSettingsSaved => "已保存工程设置", "已儲存工程設定", "プロジェクト設定を保存しました", "Project settings saved";
    SaveSonglist => "保存 songlist", "儲存 songlist", "songlist を保存", "Save songlist";
    SonglistExported => "已生成 songlist", "已生成 songlist", "songlist を出力しました", "songlist exported";
    OpenAProjectFolderFirst => "请先打开工程目录", "請先打開工程目錄", "先にプロジェクトフォルダーを開いてください", "Open a project folder first";
    SonglistExport => "songlist 生成设置", "songlist 生成設定", "songlist の出力設定", "songlist export";
    SongId => "曲目 ID", "曲目 ID", "楽曲 ID", "Song ID";
    PackId => "曲包 ID", "曲包 ID", "パック ID", "Pack ID";
    PurchaseId => "购买项 ID", "購買項 ID", "購入 ID", "Purchase ID";
    DisplayBpm => "显示 BPM", "顯示 BPM", "表示 BPM", "Display BPM";
    VersionLabel => "版本", "版本", "バージョン", "Version";
    PreviewStartMs => "试听开始（ms）", "試聽開始（ms）", "試聴開始（ms）", "Preview start (ms)";
    PreviewEndMs => "试听结束（ms）", "試聽結束（ms）", "試聴終了（ms）", "Preview end (ms)";
    Side04 => "所属侧（0–4）", "所屬側（0–4）", "サイド（0～4）", "Side (0–4)";
    BackgroundId => "背景 ID", "背景 ID", "背景 ID", "Background ID";
    InverseBackgroundId => "反转背景 ID", "反轉背景 ID", "反転背景 ID", "Inverse background ID";
    ReleaseDateUnixSeconds => "发布日期（Unix 秒）", "發布日期（Unix 秒）", "公開日（Unix 秒）", "Release date (Unix seconds)";
    DefaultTitleEn => "默认曲名（en）", "預設曲名（en）", "既定の曲名（en）", "Default title (en)";
    Japanese => "日文", "日文", "日本語", "Japanese";
    Korean => "韩文", "韓文", "韓国語", "Korean";
    SimplifiedChinese => "简体中文", "簡體中文", "簡体字中国語", "Simplified Chinese";
    TraditionalChinese => "繁体中文", "繁體中文", "繁体字中国語", "Traditional Chinese";
    LeaveTheDefaultTitleBlankToUse => "默认曲名留空时使用工程曲名。", "預設曲名留空時使用工程曲名。", "空欄の場合はプロジェクトの曲名を使います。", "Leave the default title blank to use the project title.";
    Rating => "定级", "定級", "定数", "Rating";
    ChartDesigner => "谱面设计", "譜面設計", "譜面制作", "Note Design";
    JacketDesigner => "曲绘设计", "曲繪設計", "イラスト", "Illustration";
    MarkAsInscribed => "设为 Inscribed", "設為 Inscribed", "Inscribed に設定", "Mark as Inscribed";
    LeaveBlankToUseTheProjectRating => "定级留空时使用工程定级，无定级时导出 0。", "定級留空時使用工程定級，無定級時導出 0。", "空欄の場合はプロジェクトの定数、未設定なら 0 を出力します。", "Leave blank to use the project rating, or 0 if unrated.";
    SonglistHintId => "曲目唯一标识符，游戏按此定位目录与资源", "曲目唯一識別符，遊戲按此定位目錄與資源", "楽曲の一意識別子（フォルダーと素材の参照キー）", "Unique song identifier used to locate song assets";
    SonglistHintIdx => "曲目数字编号，用于 Link Play 与磨难挑战定位（留空省略）", "曲目數字編號，用於 Link Play 與磨難挑戰定位（留空省略）", "楽曲の数値 ID（Link Play や試練チャレンジ用、空欄で省略）", "Numeric song index for Link Play and trials (omit if blank)";
    SonglistHintArtist => "曲师名义（留空沿用工程 Artist）", "曲師名義（留空沿用工程 Artist）", "アーティスト名（空欄ならプロジェクトの Artist を使用）", "Artist credit (leave blank to use project Artist)";
    SonglistHintBpm => "选曲界面显示的 BPM 文本，可含范围（留空取 bpm_base）", "選曲介面顯示的 BPM 文字，可含範圍（留空取 bpm_base）", "選曲画面に表示する BPM 文字列（範囲可、空欄なら bpm_base）", "Displayed BPM string, may be a range (blank uses bpm_base)";
    SonglistHintSet => "所属曲包 ID（对应 packlist 的 id，默认 base）", "所屬曲包 ID（對應 packlist 的 id，預設 base）", "所属パック ID（packlist の id に対応、既定 base）", "Pack ID matching packlist id (default: base)";
    SonglistHintPurchase => "所属购买项 ID（曲包内置曲目通常留空省略）", "所屬購買項 ID（曲包內置曲目通常留空省略）", "購入項目 ID（パック収録曲は通常空欄で省略）", "Purchase item ID (omit if blank)";
    SonglistHintDate => "发布日期排序 Unix 秒时间戳（留空省略）", "發布日期排序 Unix 秒時間戳（留空省略）", "公開日ソート用の Unix 秒タイムスタンプ（空欄で省略）", "Release date Unix timestamp in seconds for sorting";
    SonglistHintVersion => "版本分区标签（如 5.4；留空省略将归入 ??? 分区）", "版本分區標籤（如 5.4；留空省略將歸入 ??? 分區）", "バージョン分類タグ（例：5.4、省略時は ??? 分類）", "Version group tag (e.g. 5.4; omitted groups under ???)";
    SonglistHintCategory => "Memory Archive 二级分类（poprec / partner / original / variety / musicgames）", "Memory Archive 二級分類（poprec / partner / original / variety / musicgames）", "Memory Archive のサブ分類（poprec / partner / original / variety / musicgames）", "Memory Archive subcategory (poprec / partner / original / variety / musicgames)";
    SonglistHintSourceCopyright => "曲目版权声明（如 © ...，留空省略）", "曲目版權聲明（如 © ...，留空省略）", "楽曲の著作権表記（例：© ...、空欄で省略）", "Source copyright notice (optional)";
    SonglistHintLimitedSaleEndTime => "限时曲目购买截止的 Unix 秒时间戳（留空省略）", "限時曲目購買截止的 Unix 秒時間戳（留空省略）", "期間限定購入の終了 Unix 秒タイムスタンプ（空欄で省略）", "Limited sale end Unix timestamp in seconds (optional)";
    SonglistHintWorldUnlock => "曲目是否需通过世界模式解锁（缺失视为 false）", "曲目是否需透過世界模式解鎖（缺失視為 false）", "ワールドモード解禁対象か（省略時は false）", "Whether the song is unlocked via World Mode";
    SonglistHintRemoteDl => "是否需要远程下载曲目文件（缺失视为 false）", "是否需要遠端下載曲目檔案（缺失視為 false）", "楽曲ファイルの追加ダウンロードが必要か（省略時は false）", "Whether song files require remote download";
    SonglistHintNoStream => "是否标记为禁止串流 / 直播分发（缺失视为 false）", "是否標記為禁止串流 / 直播分發（缺失視為 false）", "配信制限対象フラグ（省略時は false）", "Stream-restricted flag (optional)";
    SonglistHintBydLocalUnlock => "Beyond 难度本地解锁标识（缺失视为 false）", "Beyond 難度本地解鎖標識（缺失視為 false）", "Beyond 難易度のローカル解禁フラグ（省略時は false）", "Beyond local unlock flag (optional)";
    SonglistHintSonglistHidden => "曲目列表隐藏标识（缺失视为 false）", "曲目列表隱藏標識（缺失視為 false）", "曲目一覧から非表示にするフラグ（省略時は false）", "Hide song from the songlist (optional)";
    SonglistHintDeleted => "是否标记为已删除（缺失视为 false）", "是否標記為已刪除（缺失視為 false）", "削除済みフラグ（省略時は false）", "Mark song as deleted (optional)";
    SonglistHintAudioPreview => "音频试听起始时间（毫秒；与结束同为 0 表示留空）", "音訊試聽起始時間（毫秒；與結束同為 0 表示留空）", "試聴開始位置（ミリ秒、終了も 0 なら無指定）", "Audio preview start in ms (0/0 for no preview range)";
    SonglistHintAudioPreviewEnd => "音频试听结束时间（毫秒，须晚于起始或同为 0）", "音訊試聽結束時間（毫秒，須晚於起始或同為 0）", "試聴終了位置（ミリ秒、開始より後または両方 0）", "Audio preview end in ms (after start, or 0/0)";
    SonglistHintSide => "所属侧：0 light / 1 conflict / 2 colorless / 3 lephon / 4 dark_lephon", "所屬側：0 light / 1 conflict / 2 colorless / 3 lephon / 4 dark_lephon", "サイド：0 light / 1 conflict / 2 colorless / 3 lephon / 4 dark_lephon", "Side: 0 light / 1 conflict / 2 colorless / 3 lephon / 4 dark_lephon";
    SonglistHintBg => "默认背景标识（留空按 side 自动回退）", "預設背景標識（留空按 side 自動回退）", "既定の背景 ID（空欄なら side に応じて自動設定）", "Default background ID (blank falls back by side)";
    SonglistHintBgInverse => "Reunion 技能生效时的反转背景（留空不切换）", "Reunion 技能生效時的反轉背景（留空不切換）", "Reunion スキル発動時の反転背景 ID（空欄で切替なし）", "Inverse background for Reunion skill (optional)";
    SonglistHintBgDaynightDay => "群愿未觉醒形态日间背景（须与 night 成对填写）", "群願未覺醒形態日間背景（須與 night 成對填寫）", "昼夜背景の昼側 ID（night と組で入力）", "Day background for day/night pair (pair with night)";
    SonglistHintBgDaynightNight => "群愿未觉醒形态夜间背景（须与 day 成对填写）", "群願未覺醒形態夜間背景（須與 day 成對填寫）", "昼夜背景の夜側 ID（day と組で入力）", "Night background for day/night pair (pair with day)";
    SonglistHintJacketLocalized => "该语言环境下是否启用特供本地化曲绘", "該語言環境下是否啟用特供本地化曲繪", "この言語環境で専用ジャケットを使用するか", "Use a localized jacket in this language";
    SonglistHintAdditionalFiles => "逗号分隔 file_name:requirement（如 video.mp4:required, video_720.mp4:low_res）", "逗號分隔 file_name:requirement（如 video.mp4:required, video_720.mp4:low_res）", "カンマ区切り file_name:requirement（例：video.mp4:required, video_720.mp4:low_res）", "Comma-separated file_name:requirement (e.g. video.mp4:required, video_720.mp4:low_res)";
    SonglistHintTitleEn => "英文 / 默认曲名（其他语言缺失时回退；留空取工程曲名）", "英文 / 預設曲名（其他語言缺失時回退；留空取工程曲名）", "英語／既定の曲名（空欄ならプロジェクトの曲名を使用）", "English / default title (blank uses project title)";
    SonglistHintTitleJa => "日语环境显示的曲名（可选）", "日語環境顯示的曲名（可選）", "日本語環境で表示する曲名（任意）", "Japanese localized title (optional)";
    SonglistHintTitleKo => "韩语环境显示的曲名（可选）", "韓語環境顯示的曲名（可選）", "韓国語環境で表示する曲名（任意）", "Korean localized title (optional)";
    SonglistHintTitleZhHans => "简体中文环境显示的曲名（可选）", "簡體中文環境顯示的曲名（可選）", "簡体字中国語環境で表示する曲名（任意）", "Simplified Chinese localized title (optional)";
    SonglistHintTitleZhHant => "繁体中文环境显示的曲名（可选）", "繁體中文環境顯示的曲名（可選）", "繁体字中国語環境で表示する曲名（任意）", "Traditional Chinese localized title (optional)";
    SonglistHintSearchTitle => "选曲搜索曲名关键字（逗号分隔，留空省略）", "選曲搜尋曲名關鍵字（逗號分隔，留空省略）", "曲名検索用キーワード（カンマ区切り、空欄で省略）", "Comma-separated search keywords for song title";
    SonglistHintSearchArtist => "选曲搜索曲师关键字（逗号分隔，留空省略）", "選曲搜尋曲師關鍵字（逗號分隔，留空省略）", "アーティスト検索用キーワード（カンマ区切り、空欄で省略）", "Comma-separated search keywords for artist";
    SonglistHintSourceEn => "曲目所属本家名称（英文，可选）", "曲目所屬本家名稱（英文，可選）", "出典元タイトル（英語、任意）", "Source game/media name in English (optional)";
    SonglistHintSourceJa => "曲目所属本家名称（日文，可选）", "曲目所屬本家名稱（日文，可選）", "出典元タイトル（日本語、任意）", "Source game/media name in Japanese (optional)";
    SonglistHintDiffRating => "定级数字，带 + 自动导出 ratingPlus: true（留空取工程定级，无定级导出 0）", "定級數字，帶 + 自動匯出 ratingPlus: true（留空取工程定級，無定級匯出 0）", "定数（+ 付きで ratingPlus: true、空欄ならプロジェクト値または 0）", "Integer rating, add + for ratingPlus: true (blank uses project rating or 0)";
    SonglistHintDiffChartDesigner => "该难度的谱面设计名义（谱师）", "該難度的譜面設計名義（譜師）", "この難易度の譜面制作名義", "Chart designer credit for this difficulty";
    SonglistHintDiffJacketDesigner => "该难度的曲绘设计名义（画师）", "該難度的曲繪設計名義（畫師）", "この難易度のジャケット制作名義", "Jacket illustrator credit for this difficulty";
    SonglistHintDiffInscribed => "仅 ratingClass 3 有效：开启时导出 ratingClassAlias: 1（Inscribed）", "僅 ratingClass 3 有效：開啟時匯出 ratingClassAlias: 1（Inscribed）", "ratingClass 3 のみ有効：オンで ratingClassAlias: 1（Inscribed）を出力", "ratingClass 3 only: emits ratingClassAlias: 1 (Inscribed)";
    SonglistHintDiffLegacy11 => "回忆率增长速度额外乘以 0.8（11 级及以上常用）", "回憶率增長速度額外乘以 0.8（11 級及以上常用）", "リコレクションレート増加率を 0.8 倍にする（11 以上向け）", "Multiply recollection rate gain by 0.8 (used by level 11+ charts)";
    SonglistHintDiffHiddenUntil => "卡片显示条件：none / song / difficulty / always / unlockconditions", "卡片顯示條件：none / song / difficulty / always / unlockconditions", "表示条件：none / song / difficulty / always / unlockconditions", "Card visibility: none / song / difficulty / always / unlockconditions";
    SonglistHintDiffHiddenUntilUnlocked => "该难度解锁前隐藏标识（缺失视为 false）", "該難度解鎖前隱藏標識（缺失視為 false）", "この難易度を解禁まで非表示にするフラグ（省略時は false）", "Hide this difficulty until unlocked";
    SonglistHintDiffWorldUnlock => "该难度世界模式解锁覆盖（留空继承曲目；可显式设 true / false）", "該難度世界模式解鎖覆蓋（留空繼承曲目；可顯式設 true / false）", "難易度別のワールド解禁上書き（既定は楽曲設定を継承、true / false 指定可）", "Per-difficulty World Mode unlock override (omit, false, or true)";
    SonglistHintDiffTitleEn => "该难度单独使用的英文曲名（留空沿用曲目曲名）", "該難度單獨使用的英文曲名（留空沿用曲目曲名）", "この難易度専用の英語曲名（空欄で楽曲側を継承）", "Difficulty-specific English title override (optional)";
    SonglistHintDiffArtist => "该难度单独使用的曲师名义（留空沿用曲目曲师）", "該難度單獨使用的曲師名義（留空沿用曲目曲師）", "この難易度専用のアーティスト名（空欄で楽曲側を継承）", "Difficulty-specific artist override (optional)";
    SonglistHintDiffBpm => "该难度单独显示的 BPM 文本（留空沿用曲目 BPM）", "該難度單獨顯示的 BPM 文字（留空沿用曲目 BPM）", "この難易度専用の表示 BPM（空欄で楽曲側を継承）", "Difficulty-specific display BPM override (optional)";
    SonglistHintDiffBpmBase => "该难度单独基准 BPM（留空沿用工程分难度 BaseBpm）", "該難度單獨基準 BPM（留空沿用工程分難度 BaseBpm）", "この難易度専用の基準 BPM（空欄でプロジェクト値を使用）", "Difficulty-specific base BPM (blank uses project difficulty BaseBpm)";
    SonglistHintDiffBg => "该难度单独使用的背景标识（留空沿用曲目 bg）", "該難度單獨使用的背景標識（留空沿用曲目 bg）", "この難易度専用の背景 ID（空欄で楽曲側を継承）", "Difficulty-specific background override (optional)";
    SonglistHintDiffBgInverse => "该难度单独使用的 Reunion 反转背景标识", "該難度單獨使用的 Reunion 反轉背景標識", "この難易度専用の Reunion 反転背景 ID（任意）", "Difficulty-specific Reunion inverse background (optional)";
    SonglistHintDiffJacketNight => "该难度夜间模式下使用的曲绘标识", "該難度夜間模式下使用的曲繪標識", "この難易度の夜間モード用ジャケット ID（任意）", "Difficulty-specific night-mode jacket ID (optional)";
    SonglistHintDiffDate => "该难度单独发布日期 Unix 秒时间戳（可选）", "該難度單獨發布日期 Unix 秒時間戳（可選）", "この難易度専用の公開日 Unix 秒タイムスタンプ（任意）", "Difficulty-specific release date Unix seconds (optional)";
    SonglistHintDiffVersion => "该难度单独版本分类标签（如 5.4，可选）", "該難度單獨版本分類標籤（如 5.4，可選）", "この難易度専用のバージョンタグ（例：5.4、任意）", "Difficulty-specific version tag (optional)";
    SonglistHintDiffPlusFingers => "多指谱面特性标识（官方已废弃，按需保留）", "多指譜面特性標識（官方已廢棄，按需保留）", "多指譜面フラグ（公式では非推奨、必要時のみ）", "Multi-finger chart flag (deprecated upstream)";
    SonglistHintDiffAutoOverrides => "audioOverride / jacketOverride 会按目录内 {n}.ogg/.wav 与 {n}.jpg/1080_{n}.jpg 自动生成。", "audioOverride / jacketOverride 會按目錄內 {n}.ogg/.wav 與 {n}.jpg/1080_{n}.jpg 自動生成。", "audioOverride / jacketOverride は {n}.ogg/.wav や {n}.jpg/1080_{n}.jpg の有無から自動出力されます。", "audioOverride and jacketOverride are auto-detected from {n}.ogg/.wav and {n}.jpg/1080_{n}.jpg.";
    SonglistInherit => "继承", "繼承", "継承", "Inherit";
    SonglistSectionCore => "核心标识", "核心標識", "基本情報", "Core Identity";
    SonglistSectionPackRelease => "曲包与发布", "曲包與發布", "パックと公開情報", "Pack & Release";
    SonglistSectionFlags => "状态开关", "狀態開關", "フラグ設定", "Flags";
    SonglistSectionPreview => "试听区间", "試聽區間", "試聴範囲", "Audio Preview";
    SonglistSectionBackgrounds => "侧别与背景", "側別與背景", "サイドと背景", "Side & Backgrounds";
    SonglistSectionDiffCore => "基础配置", "基礎配置", "基本設定", "Core";
    SonglistSectionDiffRules => "解锁与机制", "解鎖與機制", "解禁と仕様", "Unlock & Rules";
    SonglistSectionDiffOverrides => "分难度覆盖", "分難度覆蓋", "難易度別の上書き", "Difficulty Overrides";
    SaveSettings => "保存设置", "儲存設定", "設定を保存", "Save settings";
    Export => "生成…", "生成…", "出力…", "Export…";
    Normal => "普通", "普通", "通常", "Normal";
    Busy => "操作中", "操作中", "操作中", "Busy";
    AllPages => "全部页面", "全部頁面", "全ページ", "All pages";
    ImportJson => "导入配置…", "匯入設定…", "設定を読み込む…", "Import configuration…";
    ExportJson => "导出配置…", "匯出設定…", "設定を書き出す…", "Export configuration…";
    ApplyChanges => "应用更改", "應用更改", "変更を適用", "Apply changes";
    EditLayout => "编辑布局", "編輯佈局", "配置を編集", "Edit layout";
    LivePreview => "实际效果", "實際效果", "動作プレビュー", "Live preview";
    NoSelection => "无选区", "無選區", "未選択", "No selection";
    WithSelection => "有选区", "有選區", "選択あり", "With selection";
    NoVisibleItems => "无可见项目", "無可見項目", "表示項目なし", "No visible items";
    RadialPreview => "环型预览", "環型預覽", "円形プレビュー", "Radial preview";
    ClickASectorToSelectIt => "点击扇区选中", "點擊扇區選中", "扇形をクリックして選択", "Click a sector to select it";
    UnavailableSectorsHint => "灰色扇区在当前情境下不可用", "灰色扇區在目前情境下不可用", "灰色の項目は現在使用できません", "Gray sectors are unavailable here";
    BackOneLevel => "返回上一级", "返回上一層", "前の階層に戻る", "Back one level";
    FixedDirections => "布局：固定八向", "佈局：固定八向", "固定 8 方向", "Fixed directions";
    AutoLayout => "布局：自动排列", "佈局：自動排列", "自動配置", "Auto layout";
    UseAutoLayoutForMoreThan8 => "超过 8 项仅支持自动排列", "超過 8 項僅支持自動排列", "9 項目以上は自動配置のみ使用できます", "Use auto layout for more than 8 items";
    ClickADirectionToAssignOrSwap => "点选方向可指定或交换槽位", "點選方向可指定或交換槽位", "方向を選んで配置・入れ替えできます", "Click a direction to assign or swap slots";
    AddAnItemToAssignADirection => "添加菜单项后可指定方向", "添加選單項後可指定方向", "項目を追加して方向を指定してください", "Add an item to assign a direction";
    ThisPage => "本层", "本層", "この階層", "This page";
    Parent => "上一层", "上一層", "親階層", "Parent";
    DeletePage => "删除此页", "刪除此頁", "ページを削除", "Delete page";
    NoItemsYetAddOneBelow => "本层暂无菜单项，请在下方添加", "本層暫無選單項，請在下方添加", "項目がありません。下から追加してください。", "No items yet. Add one below.";
    Previous => "上一页", "上一頁", "前へ", "Previous";
    Next => "下一页", "下一頁", "次へ", "Next";
    AddCommand => "添加命令", "添加命令", "コマンド追加", "Add command";
    NewSubmenu => "新建子菜单", "新建子選單", "サブメニュー作成", "New submenu";
    LinkSubmenu => "链接已有页面", "連結現有頁面", "既存ページにリンク", "Link existing page";
    AddSlot => "添加扩展槽", "添加擴展槽", "拡張枠を追加", "Add slot";
    SelectASectorOrListItemTo => "选中左侧轮盘扇区或上方项目以编辑属性", "選中左側輪盤扇區或上方項目以編輯屬性", "扇形か一覧の項目を選んで属性を編集します", "Select a sector or list item to edit its properties";
    Name => "名称", "名稱", "名前", "Name";
    MoveUp => "上移", "上移", "上へ", "Move up";
    MoveDown => "下移", "下移", "下へ", "Move down";
    MoveToPage => "移动到其他页面", "移至其他頁面", "別のページへ移動", "Move to page";
    RemoveItem => "删除此项", "刪除此項", "項目を削除", "Remove item";
    Available => "命令可用", "命令可用", "使用可能", "Available";
    CustomRule => "已有规则", "已有規則", "既存のルール", "Custom rule";
    EditSubmenu => "编辑子层", "編輯子層", "サブメニューを編集", "Edit submenu";
    ClearEntryAction => "清除进入动作", "清除進入動作", "開始動作を解除", "Clear entry action";
    SetEntryAction => "设置进入动作", "設定進入動作", "開始動作を設定", "Set entry action";
    ScriptUnavailable => "当前脚本不可用", "目前腳本不可用", "スクリプトは使用できません", "Script unavailable";
    NoCommandAssigned => "未绑定命令", "未綁定命令", "コマンド未設定", "No command assigned";
    ChangeCommand => "更换命令", "更換命令", "コマンド変更", "Change command";
    PreviousParameters => "上一组参数", "上一組參數", "前のパラメーター", "Previous parameters";
    NextParameters => "下一组参数", "下一組參數", "次のパラメーター", "Next parameters";
    Back => "返回", "返回", "戻る", "Back";
    NoMatches => "没有匹配的项目", "沒有匹配的項目", "該当なし", "No matches";
    SearchCommandsPagesOrSlots => "搜索命令、页面或扩展槽……", "搜索命令、頁面或擴展槽……", "コマンド・ページ・拡張枠を検索…", "Search commands, pages or slots…";
    Scripts => "外置工具 ·", "外置工具 ·", "外部ツール ·", "External tools ·";
    CreationToolsRadial => "创建工具 ·", "創建工具 ·", "作成ツール ·", "Creation tools ·";
    Always => "始终", "始終", "常時", "Always";
    GridEnabled => "网格开启", "網格開啟", "グリッド有効", "Grid enabled";
    PendingProposal => "有待审提议", "有待審提議", "未確認の提案あり", "Pending proposal";
    Up => "上", "上", "上", "Up";
    UpperRight => "右上", "右上", "右上", "Upper right";
    Right => "右", "右", "右", "Right";
    LowerRight => "右下", "右下", "右下", "Lower right";
    Down => "下", "下", "下", "Down";
    LowerLeft => "左下", "左下", "左下", "Lower left";
    Left => "左", "左", "左", "Left";
    UpperLeft => "左上", "左上", "左上", "Upper left";
    PageFullMoveItemsIntoASubmenu => "本层已满，请把菜单项移到子菜单", "本層已滿，請把選單項移到子選單", "階層が満杯です。項目をサブメニューに移してください。", "Page full. Move items into a submenu.";
    HiddenInThisContext => "当前情境未满足显示条件", "目前情境未滿足顯示條件", "表示条件を満たしていません", "Hidden in this context";
    FinishTheCurrentOperationBeforeMirroring => "请先完成当前操作，再使用镜像", "請先完成目前操作，再使用鏡像", "反転する前に現在の操作を完了してください", "Finish the current operation before mirroring";
    SelectNotesToMirror => "选中音符后才能使用镜像", "選中音符後才能使用鏡像", "反転するノーツを選択してください", "Select notes to mirror";
    SeeExpandedContentsInTheLivePreview => "展开内容可在实际效果中查看", "展開內容可在實際效果中查看", "展開内容は動作プレビューで確認できます", "See expanded contents in the live preview";
    ThisSlotIsEmpty => "这个扩展槽当前没有内容", "這個擴展槽目前沒有內容", "この拡張枠は空です", "This slot is empty";
    HiddenHere => "当前情境不显示此项", "目前情境不顯示此項", "現在は表示されません", "Hidden here";
    RadialMenuUpdated => "已应用右键轮盘", "已應用右鍵轉盤", "円形メニューを適用しました", "Radial menu updated";
    ImportRadialMenu => "导入右键轮盘", "導入右鍵轉盤", "円形メニューを読み込む", "Import radial menu";
    ExportRadialMenu => "导出右键轮盘", "導出右鍵轉盤", "円形メニューを書き出す", "Export radial menu";
    RadialMenuExported => "已导出右键轮盘", "已導出右鍵轉盤", "円形メニューを書き出しました", "Radial menu exported";
    NewSubmenuRadial => "新子菜单", "新子選單", "新規サブメニュー", "New submenu";
    CreationToolsRadialNotice => "创建工具", "創建工具", "作成ツール", "Creation tools";
    FixedPagesHoldEightItemsMoveSome => "固定方向每层最多八项，请先把部分项目移到子菜单", "固定方向每層最多八項，請先把部分項目移到子選單", "固定方向は各階層 8 項目までです。一部をサブメニューに移してください。", "Fixed pages hold eight items. Move some to a submenu.";
    AllDirectionsOnTheTargetPageAre => "目标页面方向已满", "目標頁面方向已滿", "移動先の方向に空きがありません", "All directions on the target page are occupied";
    TargetPageIsFull => "目标页面已满", "目標頁面已滿", "移動先が満杯です", "Target page is full";
    Yes => "是", "是", "はい", "Yes";
    No => "否", "否", "いいえ", "No";
    Songlist => "songlist", "songlist", "songlist", "songlist";
    ProjectSettings => "谱面工程设置", "譜面工程設定", "譜面プロジェクト設定", "Project settings";
    ProjectMetadataTab => "工程属性", "工程屬性", "プロジェクト", "Project";
    VideoBackgroundTab => "视频背景", "視訊背景", "映像背景", "Video BG";
    ExplicitRatingText => "显式定级文本", "顯式定級文字", "定数テキストをそのまま表示", "Explicit rating text";
    DifficultyBaseBpm => "难度基准 BPM", "難度基準 BPM", "難易度基準 BPM", "Difficulty base BPM";
    CurrentDifficultyRatingHint => "当前难度定级请在右上角乐曲信息面板中编辑。", "目前難度定級請在右上角樂曲資訊面板中編輯。", "現在の難易度の定数は右上の楽曲情報パネルで編集できます。", "Edit the current difficulty rating in the top-right song info panel.";
    ProjectDefaultScope => "工程默认", "工程預設", "プロジェクト既定", "Project default";
    CurrentDifficultyScope => "当前难度覆盖", "目前難度覆寫", "現在の難易度で上書き", "Difficulty override";
    EnableVideoBackground => "启用视频背景", "啟用視訊背景", "映像背景を有効にする", "Enable video background";
    VideoFile => "视频文件", "視訊檔案", "映像ファイル", "Video file";
    NoVideoSelected => "未选择视频文件", "未選擇視訊檔案", "映像ファイル未選択", "No video selected";
    ChooseVideoFile => "选择视频…", "選擇視訊…", "映像を選択…", "Choose video…";
    Clear => "清除", "清除", "クリア", "Clear";
    VideoOffsetHint => "+250 延后 250 ms，-250 提前 250 ms", "+250 延後 250 ms，-250 提前 250 ms", "+250 で 250 ms 遅く、-250 で 250 ms 早く", "+250 delays video by 250 ms, -250 starts it 250 ms early";
    VideoOffsetMs => "视频偏移（ms）", "視訊偏移（ms）", "映像オフセット（ms）", "Video offset (ms)";
    VideoOpacity => "视频不透明度", "視訊不透明度", "映像の不透明度", "Video opacity";
    VideoDarken => "视频暗化", "視訊暗化", "映像の暗さ", "Video darken";
    LoopVideoPlayback => "循环播放", "循環播放", "ループ再生", "Loop video";
    FollowPlaybackRate => "跟随播放倍速", "跟隨播放倍速", "再生速度に合わせる", "Follow playback rate";
    ClearDifficultyOverride => "清除难度覆盖（继承工程）", "清除難度覆寫（繼承工程）", "難易度の上書きを解除", "Clear difficulty override";
    InheritingProjectVideo => "当前难度正在继承工程默认视频背景设置。", "目前難度正在繼承工程預設視訊背景設定。", "現在の難易度はプロジェクト既定の映像背景を継承しています。", "This difficulty inherits the project default video background.";
    VideoLoading => "正在加载视频…", "正在載入視訊…", "映像を読み込み中…", "Loading video…";
    VideoOffsetLabel => "视频偏移", "視訊偏移", "映像オフセット", "Video offset";
    SaveProjectArcade => "保存工程设置", "儲存工程設定", "プロジェクト設定を保存", "Save project settings";
    VideoLoadFailed => "无法加载视频背景", "無法載入視訊背景", "映像背景を読み込めません", "Could not load video background";
    ChartSaved => "已保存谱面", "已儲存譜面", "譜面を保存しました", "Chart saved";
    FileWatchingEnabled => "已开启文件监听", "已開啟文件監聽", "ファイル監視を開始しました", "File watching enabled";
    FileWatchingDisabled => "已关闭文件监听", "已關閉文件監聽", "ファイル監視を停止しました", "File watching disabled";
    ChooseASkinPackFolder => "选择第三方皮肤包文件夹", "選擇第三方皮膚包資料夾", "スキンのフォルダーを選択", "Choose a skin pack folder";
    McpWillStartOnLaunch => "已开启启动时自动运行 MCP", "已開啟啟動時自動運行 MCP", "起動時に MCP を開始します", "MCP will start on launch";
    McpWillNotStartOnLaunch => "已关闭启动时自动运行 MCP", "已關閉啟動時自動運行 MCP", "MCP の自動起動を無効にしました", "MCP will not start on launch";
    PendingProposalRejectedAndCleared => "已拒绝并清除待审提案", "已拒絕並清除待審提案", "提案を却下して消去しました", "Pending proposal rejected and cleared";
    SaveYourEditsOrPressCtrlShift => "请保存当前编辑，或用 Ctrl+Shift+R 强制重载", "請儲存目前編輯，或用 Ctrl+Shift+R 強制重新載入", "編集を保存するか、Ctrl+Shift+R で強制的に再読み込みしてください", "Save your edits, or press Ctrl+Shift+R to force a reload";
    ChartReloaded => "已重载谱面", "已重新載入譜面", "譜面を再読み込みしました", "Chart reloaded";
    ChooseProjectFolder => "选择 Arcaea 自制谱工程文件夹", "選擇 Arcaea 自制譜工程資料夾", "譜面プロジェクトのフォルダーを選択", "Choose a chart project folder";
    ProjectFolderOpened => "已打开工程目录", "已打開工程目錄", "プロジェクトフォルダーを開きました", "Project folder opened";
    DifficultyNotFound => "难度不存在", "難度不存在", "難易度が見つかりません", "Difficulty not found";
    SaveTheCurrentChartBeforeContinuing => "请保存当前谱面后继续", "請儲存目前譜面後繼續", "現在の譜面を保存してから続けてください", "Save the current chart before continuing";
    StopObsFirst => "请先停止 OBS 快速录制", "請先停止 OBS 快速錄制", "先に OBS 録画を停止してください", "Stop OBS recording first";
    PendingProposalRejected => "已拒绝待审提案", "已拒絕待審提案", "提案を却下しました", "Pending proposal rejected";
    AudioSettings => "音频设置", "音訊設定", "オーディオ設定", "Audio settings";
    EnterAValidScrollSpeed => "流速必须是有效数值", "流速必須是有效數值", "有効な速度を入力してください", "Enter a valid scroll speed";
    SubdivisionMustBeGreaterThan0And => "节拍细分须大于 0 且不超过 64", "節拍細分須大於 0 且不超過 64", "拍の分割数は 0 より大きく 64 以下にしてください", "Subdivision must be greater than 0 and at most 64";
    TimingNoLongerExists => "Timing 已不存在", "Timing 已不存在", "この Timing は存在しません", "Timing no longer exists";
    CoordinateFormat05150 => "坐标格式例如 -0.5>1.5/0.25;0.5", "坐標格式例如 -0.5>1.5/0.25;0.5", "座標の例：-0.5>1.5/0.25;0.5", "Coordinate format: -0.5>1.5/0.25;0.5";
    EnterAValidVolume => "音量须为有效数值", "音量須為有效數值", "有効な音量を入力してください", "Enter a valid volume";
    UserAgreement => "用户协议", "用戶協議", "利用規約", "User agreement";
    First256Issues => "\n仅显示前 256 条", "\n僅顯示前 256 條", "\n先頭の 256 件を表示します", "\nShowing the first 256 issues";
    ChartParsingFailed => "谱面解析失败", "譜面解析失敗", "譜面を解析できません", "Chart parsing failed";
    FormatIssues => "格式问题：", "格式問題：", "形式の問題：", "Format issues:";
    ChartReadError => "谱面读取错误", "譜面讀取錯誤", "譜面の読み込みエラー", "Chart read error";
    ChartImportWarnings => "谱面解析出现问题", "譜面解析出現問題", "譜面読み込み時の警告", "Chart import warnings";
    ArcoFoundTheFollowingIssuesDuringImport => "Arco 导入谱面时发现以下问题：", "Arco 導入譜面時發現以下問題：", "読み込み中に次の問題が見つかりました：", "Arco found the following issues during import:";
    Agree => "同意", "同意", "同意する", "Agree";
    Decline => "拒绝", "拒絕", "同意しない", "Decline";
    OkMessage => "确认", "確認", "確認", "OK";
    LoadAChartFirst => "请先加载谱面", "請先載入譜面", "先に譜面を読み込んでください", "Load a chart first";
    Default => "默认", "預設", "既定", "Default";
    Blue => "蓝", "藍", "青", "Blue";
    Red => "红", "紅", "赤", "Red";
    Green => "绿", "綠", "緑", "Green";
    Gray => "灰", "灰", "灰", "Gray";
    Nstandalone => "\n单独创建", "\n單獨創建", "\n単独作成", "\nStandalone";
    NonArc => "\n加在 Arc 上", "\n加在 Arc 上", "\nArc 上に作成", "\nOn Arc";
    WelcomeToArco => "欢迎使用 Arco", "歡迎使用 Arco", "Arco へようこそ", "Welcome to Arco";
    WelcomeDescription => "选择歌曲工程文件夹，开始编辑谱面。", "選擇歌曲工程資料夾，開始編輯譜面。", "楽曲のプロジェクトフォルダーを選んで編集を始めましょう。", "Choose a song project folder to start editing.";
    OpenChartFolder => "打开谱面文件夹", "打開譜面資料夾", "譜面フォルダーを開く", "Open chart folder";
    Composer => "曲师", "曲師", "作曲者", "Composer";
    Subdivision => "节拍细分", "節拍細分", "拍の分割", "Subdivision";
    PlaybackRate => "乐曲播放速度", "樂曲播放速度", "再生速度", "Playback rate";
    ScrollSpeed => "音符流速", "音符流速", "ノーツ速度", "Scroll speed";
    BaseBpm => "基准 BPM", "基準 BPM", "基準 BPM", "Base BPM";
    Offset => "偏移", "偏移", "オフセット", "Offset";
    ChartTime => "谱面时间", "譜面時間", "譜面時刻", "Chart time";
    AudioTime => "音频时间", "音訊時間", "音声時刻", "Audio time";
    ByType => "按类别", "按類別", "種類順", "By type";
    ByTime => "按时间", "按時間", "時刻順", "By time";
    OpenTheAffFileToEditFirst => "请先打开要编辑的 AFF 文件", "請先打開要編輯的 AFF 文件", "編集する AFF ファイルを開いてください", "Open the AFF file to edit first";
    OpenAChartFirst => "请先打开谱面", "請先打開譜面", "先に譜面を開いてください", "Open a chart first";
    FileChangedOnDiskCtrlShiftR => "磁盘谱面已修改 · Ctrl+Shift+R 放弃内存更改并重载", "磁盤譜面已修改 · Ctrl+Shift+R 放棄記憶體更改並重新載入", "ディスク上の譜面が変更されました · Ctrl+Shift+R で編集を破棄して再読込", "File changed on disk · Ctrl+Shift+R to discard edits and reload";
    ReloadedChartFromDisk => "已重载磁盘谱面", "已重新載入磁盤譜面", "譜面を再読み込みしました", "Reloaded chart from disk";
    ChartPreview => "预览谱面", "預覽譜面", "譜面プレビュー", "Chart preview";
    Project => "工程", "工程", "プロジェクト", "Project";
    Playing => "播放预览", "播放預覽", "再生中", "Playing";
    SaveTheCurrentChartBeforeOpeningAnother => "请保存当前谱面后再打开其他文件", "請儲存目前譜面後再打開其他文件", "別のファイルを開く前に譜面を保存してください", "Save the current chart before opening another file";
    ArcoStarted => "Arco 已启动", "Arco 已啟動", "Arco を起動しました", "Arco started";
    WaitingForObsToStopRecording => "等待 OBS 停止录制", "等待 OBS 停止錄制", "OBS の録画停止を待っています", "Waiting for OBS to stop recording";
    CannotStartLiveMcpWithoutAnEvent => "当前无事件循环代理，无法启动实时 MCP 服务", "目前無事件循環代理，無法啟動實時 MCP 服務", "イベントループがないため MCP を起動できません", "Cannot start live MCP without an event loop proxy";
    McpServerIsNotRunning => "MCP 服务未运行", "MCP 服務未運行", "MCP は停止中です", "MCP server is not running";
    InvalidOffscreenPreviewSize => "无效离屏预览尺寸", "無效離屏預覽尺寸", "オフスクリーンサイズが無効です", "Invalid offscreen preview size";
    SaveTheCurrentChartFirst => "请先保存当前谱面", "請先儲存目前譜面", "先に譜面を保存してください", "Save the current chart first";
    EnterAProjectFolderOrAffPath => "请输入工程目录或 AFF 路径", "請輸入工程目錄或 AFF 路徑", "プロジェクトフォルダーまたは AFF のパスを入力してください", "Enter a project folder or AFF path";
    Opened => "已打开", "已打開", "開きました", "Opened";
    DirectoryNotFound => "目录不存在", "目錄不存在", "フォルダーがありません", "Directory not found";
    DirectoryOpened => "已打开目录", "已打開目錄", "フォルダーを開きました", "Directory opened";
    UseRecoverAutosaveOrRecoverBackup => "recover autosave 或 recover backup", "recover autosave 或 recover backup", "recover autosave または recover backup を指定してください", "Use recover autosave or recover backup";
    SaveYourEditsOrAppendToThe => "请先保存当前编辑，或在命令末尾加 !", "請先儲存目前編輯，或在命令末尾加 !", "編集を保存するか、コマンドの末尾に ! を付けてください", "Save your edits, or append ! to the command";
    SkinReloaded => "皮肤已重载", "皮膚已重新載入", "スキンを再読み込みしました", "Skin reloaded";
    UsageLuaToolIdOrNameParam => "用法: lua <工具ID或名称> [参数=值 ...]", "用法: lua <工具ID或名稱> [參數=值 ...]", "使い方：lua <ツール ID または名前> [パラメーター=値 ...]", "Usage: lua <tool ID or name> [param=value ...]";
    LuaToolNotFound => "未找到指定的外置工具", "未找到指定的外置工具", "外部ツールが見つかりません", "External tool not found";
    McpPortMustBe102465535 => "MCP 端口范围应为 1024–65535", "MCP 連接埠范圍應為 1024–65535", "MCP ポートは 1024～65535 にしてください", "MCP port must be 1024–65535";
    StoppedEnterMcpStartToStart => "未运行（输入 mcp-start 启动）", "未運行（輸入 mcp-start 啟動）", "停止中（mcp-start で起動）", "Stopped (enter mcp-start to start)";
    NoPendingProposal => "当前没有待审提案", "目前沒有待審提案", "未確認の提案はありません", "No pending proposal";
    ProjectCommandHelp => "工程命令见 README 的 PROJECT 操作表", "工程命令見 README 的 PROJECT 操作表", "README の PROJECT コマンド一覧を参照してください", "See the PROJECT command list in the README";
    AffAudiooffsetUpdated => "AFF AudioOffset 已更新", "AFF AudioOffset 已更新", "AFF の AudioOffset を更新しました", "AFF AudioOffset updated";
    BpmMustBeFinite => "BPM 必须是有限数", "BPM 必須是有限數", "BPM は有限の数値にしてください", "BPM must be finite";
    ProjectAttributesWrittenToProjectArcade => "工程属性已写入 Project.arcade", "工程屬性已寫入 Project.arcade", "プロジェクト属性を Project.arcade に保存しました", "Project attributes written to Project.arcade";
    FpsMustBe1Or11000 => "FPS 须为 -1 或 1–1000", "FPS 須為 -1 或 1–1000", "FPS は -1 または 1～1000 にしてください", "FPS must be -1 or 1–1000";
    AudioApiUnavailable => "该音频 API 当前不可用", "該音訊 API 目前不可用", "このオーディオ API は使用できません", "Audio API unavailable";
    AsioDriverUnavailable => "该 ASIO 驱动当前不可用", "該 ASIO 驅動目前不可用", "この ASIO ドライバーは使用できません", "ASIO driver unavailable";
    UseSortTimingOrSortType => "sort timing 或 sort type", "sort timing 或 sort type", "sort timing または sort type を指定してください", "Use sort timing or sort type";
    SkinFolderNotFound => "皮肤文件夹不存在", "皮膚資料夾不存在", "スキンフォルダーがありません", "Skin folder not found";
    UseSideLightConflictColorlessOrLephon => "side light、conflict、colorless 或 lephon", "side light、conflict、colorless 或 lephon", "side light、conflict、colorless、lephon のいずれかを指定してください", "Use side light, conflict, colorless or lephon";
    UseNoteSideFollowLightOrConflict => "请使用 note-side follow、light 或 conflict", "請使用 note-side follow、light 或 conflict", "note-side に follow、light、conflict のいずれかを指定してください", "Use note-side follow, light or conflict";
    InvalidSettingValue => "设置的值无效", "設定的值無效", "設定値が無効です", "Invalid setting value";
    Automatic => "自动", "自動", "自動", "Automatic";
    AudioBufferMustBe0AutoOr => "音频缓冲须为 0（自动）或 32–16384 帧", "音訊緩沖須為 0（自動）或 32–16384 幀", "音声バッファは 0（自動）または 32～16384 フレームにしてください", "Audio buffer must be 0 (auto) or 32–16384 frames";
    InvalidArgumentFormat => "参数格式无效", "參數格式無效", "引数の形式が無効です", "Invalid argument format";
    EnterOnOrOff => "请填写 on 或 off", "請填寫 on 或 off", "on または off を指定してください", "Enter on or off";
    ConnectingToObs => "正在连接 OBS", "正在連接 OBS", "OBS に接続中", "Connecting to OBS";
    ObsIsConnectedOrConnecting => "OBS 已连接或正在连接", "OBS 已連接或正在連接", "OBS に接続済み、または接続中です", "OBS is connected or connecting";
    DisconnectingObs => "正在断开 OBS", "正在斷開 OBS", "OBS を切断中", "Disconnecting OBS";
    ObsDisconnected => "OBS 未连接", "OBS 未連接", "OBS 未接続", "OBS disconnected";
    ConnectToObsFirst => "请先连接 OBS", "請先連接 OBS", "先に OBS に接続してください", "Connect to OBS first";
    ObsIsAlreadyRecording => "OBS 已有录制在进行", "OBS 已有錄制在進行", "OBS はすでに録画中です", "OBS is already recording";
    OpenAProjectWithAudioFirst => "请先打开含音频的工程", "請先打開含音訊的工程", "音声付きのプロジェクトを開いてください", "Open a project with audio first";
    StartingQuickRecording => "正在开始快速录制", "正在開始快速錄制", "クイック録画を開始中", "Starting quick recording";
    StopQuickRecording => "停止快速录制", "停止快速錄制", "クイック録画を停止", "Stop quick recording";
    QuickRecordingInProgress => "OBS 快速录制中", "OBS 快速錄制中", "クイック録画中", "Quick recording in progress";
    ObsIsRecordingExternally => "OBS 正在进行外部录制", "OBS 正在進行外部錄制", "OBS は外部で録画中です", "OBS is recording externally";
    ObsConnected => "OBS 已连接", "OBS 已連接", "OBS 接続済み", "OBS connected";
    ObsConnecting => "OBS 正在连接", "OBS 正在連接", "OBS に接続中", "OBS connecting";
    DisconnectObsFirst => "请先断开 OBS", "請先斷開 OBS", "先に OBS を切断してください", "Disconnect OBS first";
    ObsPortCannotBe0 => "OBS 端口不能为 0", "OBS 連接埠不能為 0", "OBS ポートに 0 は指定できません", "OBS port cannot be 0";
    UseObsAuthOnOrOff => "obs-auth on 或 off", "obs-auth on 或 off", "obs-auth on または off を指定してください", "Use obs-auth on or off";
    UnknownObsCommand => "未知 OBS 命令", "未知 OBS 命令", "不明な OBS コマンドです", "Unknown OBS command";
    ObsSettingsSaved => "OBS 设置已保存", "OBS 設定已儲存", "OBS 設定を保存しました", "OBS settings saved";
    ObsDisconnectedObsSession => "OBS 连接已断开", "OBS 連接已斷開", "OBS を切断しました", "OBS disconnected";
    ObsStoppedRecording => "OBS 已停止录制", "OBS 已停止錄制", "OBS が録画を停止しました", "OBS stopped recording";
    ObsStartedRecording => "OBS 已开始录制", "OBS 已開始錄制", "OBS が録画を開始しました", "OBS started recording";
    QuickRecordingFinished => "OBS 快速录制已结束", "OBS 快速錄制已結束", "クイック録画が終了しました", "Quick recording finished";
    AnOperationIsInProgress => "有正在进行的操作", "有正在進行的操作", "操作中です", "An operation is in progress";
    ScriptMissingOrNameIsAmbiguous => "脚本工具缺失或名称重复", "腳本工具缺失或名稱重復", "スクリプトがないか、名前が重複しています", "Script missing or name is ambiguous";
    AppRam => "应用 RAM", "應用 RAM", "アプリ RAM", "App RAM";
    RenderApi => "渲染 API", "渲染 API", "描画 API", "Render API";
    FrameRate => "渲染帧率", "渲染幀率", "フレームレート", "Frame rate";
    FrameTime => "帧时间", "幀時間", "フレーム時間", "Frame time";
}

pub fn loaded_externaltools_lua_scripts(
    locale: FontLocale,
    script_count: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("已加载 {script_count} 个外置工具"),
        FontLocale::ZhHk => format!("已載入 {script_count} 個外置工具"),
        FontLocale::JaJp => format!("読み込み済みの外部ツール：{script_count} 件"),
        FontLocale::EnUs => format!("Loaded external tools: {script_count}"),
    }
}
pub fn output_hz(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("当前输出 {} · {} Hz", arg0, arg1),
        FontLocale::ZhHk => format!("當前輸出 {} · {} Hz", arg0, arg1),
        FontLocale::JaJp => format!("出力：{} · {} Hz", arg0, arg1),
        FontLocale::EnUs => format!("Output: {} · {} Hz", arg0, arg1),
    }
}
pub fn device_frames_pcm_input_frames(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("有效设备 {} 帧 · PCM 输入 {} 帧", arg0, arg1),
        FontLocale::ZhHk => format!("有效設備 {} 幀 · PCM 輸入 {} 幀", arg0, arg1),
        FontLocale::JaJp => format!("デバイス {} フレーム · PCM 入力 {} フレーム", arg0, arg1),
        FontLocale::EnUs => format!("Device: {} frames · PCM input: {} frames", arg0, arg1),
    }
}
pub fn output_delay_ms_underruns(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("预计出声延迟 {:.1} ms · 欠载 {} 次", arg0, arg1),
        FontLocale::ZhHk => format!("預計出聲延遲 {:.1} ms · 欠載 {} 次", arg0, arg1),
        FontLocale::JaJp => format!("出力遅延 {:.1} ms · アンダーラン {} 回", arg0, arg1),
        FontLocale::EnUs => format!("Output delay: {:.1} ms · Underruns: {}", arg0, arg1),
    }
}
pub fn steps(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("{}（{} 步操作）", arg0, arg1),
        FontLocale::ZhHk => format!("{}（{} 步操作）", arg0, arg1),
        FontLocale::JaJp => format!("{}（{} ステップ）", arg0, arg1),
        FontLocale::EnUs => format!("{} ({} steps)", arg0, arg1),
    }
}
pub fn lua_tool_count(locale: FontLocale, script_count: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("外置工具 · {script_count} 个"),
        FontLocale::ZhHk => format!("外置工具 · {script_count} 個"),
        FontLocale::JaJp => format!("外部ツール：{script_count} 件"),
        FontLocale::EnUs => format!("External tools: {script_count}"),
    }
}

pub fn external_tool_selection(locale: FontLocale, count: usize) -> String {
    if count == 0 {
        return Text::NoSelection.get(locale).into();
    }
    match locale {
        FontLocale::ZhCn => format!("已选 {count} 个物件"),
        FontLocale::ZhHk => format!("已選取 {count} 個物件"),
        FontLocale::JaJp => format!("{count} 個のノーツを選択中"),
        FontLocale::EnUs => format!("{count} selected"),
    }
}
pub fn check_complete_errors(locale: FontLocale, count: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("检查完成，共 {count} 个错误"),
        FontLocale::ZhHk => format!("檢查完成，共 {count} 個錯誤"),
        FontLocale::JaJp => format!("チェック完了：エラー {count} 件"),
        FontLocale::EnUs => format!("Check complete · Errors: {count}"),
    }
}
pub fn could_not_save_shortcuts(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("快捷键保存失败 · {error}"),
        FontLocale::ZhHk => format!("快捷鍵儲存失敗 · {error}"),
        FontLocale::JaJp => format!("ショートカットを保存できません · {error}"),
        FontLocale::EnUs => format!("Could not save shortcuts · {error}"),
    }
}
pub fn must_be_a_non_negative_integer(locale: FontLocale, name: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("{name}须为有效的非负整数"),
        FontLocale::ZhHk => format!("{name}須為有效的非負整數"),
        FontLocale::JaJp => format!("{name}には 0 以上の整数を入力してください"),
        FontLocale::EnUs => format!("{name} must be a non-negative integer"),
    }
}
pub fn must_be_an_integer(locale: FontLocale, name: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("{name}须为有效整数"),
        FontLocale::ZhHk => format!("{name}須為有效整數"),
        FontLocale::JaJp => format!("{name}には整数を入力してください"),
        FontLocale::EnUs => format!("{name} must be an integer"),
    }
}
pub fn must_be_a_finite_number(locale: FontLocale, name: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("{name}须为有效数值"),
        FontLocale::ZhHk => format!("{name}須為有效數值"),
        FontLocale::JaJp => format!("{name}には有効な数値を入力してください"),
        FontLocale::EnUs => format!("{name} must be a valid number"),
    }
}
pub fn submenu(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("当前子层 · {}", arg0),
        FontLocale::ZhHk => format!("當前子層 · {}", arg0),
        FontLocale::JaJp => format!("サブメニュー · {}", arg0),
        FontLocale::EnUs => format!("Submenu · {}", arg0),
    }
}
pub fn page_of(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("第 {} / {} 页", arg0, arg1),
        FontLocale::ZhHk => format!("第 {} / {} 頁", arg0, arg1),
        FontLocale::JaJp => format!("{} / {} ページ", arg0, arg1),
        FontLocale::EnUs => format!("Page {} of {}", arg0, arg1),
    }
}
pub fn show(locale: FontLocale, condition: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("显示：{condition}"),
        FontLocale::ZhHk => format!("顯示：{condition}"),
        FontLocale::JaJp => format!("表示：{condition}"),
        FontLocale::EnUs => format!("Show: {condition}"),
    }
}
pub fn action(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("动作：{}", arg0),
        FontLocale::ZhHk => format!("動作：{}", arg0),
        FontLocale::JaJp => format!("動作：{}", arg0),
        FontLocale::EnUs => format!("Action: {}", arg0),
    }
}
pub fn invalid_entry_parameter(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
    parameter: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("{} / {} · 参数 {parameter} 的值无效", arg0, arg1),
        FontLocale::ZhHk => format!("{} / {} · 參數 {parameter} 的值無效", arg0, arg1),
        FontLocale::JaJp => format!("{} / {} · {parameter} の値が無効です", arg0, arg1),
        FontLocale::EnUs => format!("{} / {} · Invalid value for {parameter}", arg0, arg1),
    }
}
pub fn invalid_parameter(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("参数 {} 的值无效", arg0),
        FontLocale::ZhHk => format!("參數 {} 的值無效", arg0),
        FontLocale::JaJp => format!("{} の値が無効です", arg0),
        FontLocale::EnUs => format!("Invalid value for {}", arg0),
    }
}
pub fn skin_loaded(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已加载皮肤包 · {}", arg0),
        FontLocale::ZhHk => format!("已載入皮膚包 · {}", arg0),
        FontLocale::JaJp => format!("スキンを読み込みました · {}", arg0),
        FontLocale::EnUs => format!("Skin loaded · {}", arg0),
    }
}
pub fn default_skin_folder_restored(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已恢复默认皮肤目录 · {}", arg0),
        FontLocale::ZhHk => format!("已還原預設皮膚目錄 · {}", arg0),
        FontLocale::JaJp => format!("既定のスキンフォルダーに戻しました · {}", arg0),
        FontLocale::EnUs => format!("Default skin folder restored · {}", arg0),
    }
}
pub fn clipboard_unavailable(locale: FontLocale, e: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("无法访问剪贴板: {e}"),
        FontLocale::ZhHk => format!("無法訪問剪貼板: {e}"),
        FontLocale::JaJp => format!("クリップボードにアクセスできません：{e}"),
        FontLocale::EnUs => format!("Clipboard unavailable: {e}"),
    }
}
pub fn copy_failed(locale: FontLocale, e: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("复制失败: {e}"),
        FontLocale::ZhHk => format!("復制失敗: {e}"),
        FontLocale::JaJp => format!("コピーできません：{e}"),
        FontLocale::EnUs => format!("Copy failed: {e}"),
    }
}
pub fn copied_mcp_address(locale: FontLocale, endpoint: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已复制 MCP 地址 · {endpoint}"),
        FontLocale::ZhHk => format!("已復制 MCP 地址 · {endpoint}"),
        FontLocale::JaJp => format!("MCP アドレスをコピーしました · {endpoint}"),
        FontLocale::EnUs => format!("Copied MCP address · {endpoint}"),
    }
}
pub fn could_not_save_settings(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("设置保存失败 · {error}"),
        FontLocale::ZhHk => format!("設定儲存失敗 · {error}"),
        FontLocale::JaJp => format!("設定を保存できません · {error}"),
        FontLocale::EnUs => format!("Could not save settings · {error}"),
    }
}
pub fn diagnostic_line(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("\n- 第 {} 行：{}", arg0, arg1),
        FontLocale::ZhHk => format!("\n- 第 {} 行：{}", arg0, arg1),
        FontLocale::JaJp => format!("\n- {} 行目：{}", arg0, arg1),
        FontLocale::EnUs => format!("\n- Line {}: {}", arg0, arg1),
    }
}
pub fn diagnostic_location(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
    arg2: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("\n- 第 {} 行第 {} 列，{}", arg0, arg1, arg2),
        FontLocale::ZhHk => format!("\n- 第 {} 行第 {} 列，{}", arg0, arg1, arg2),
        FontLocale::JaJp => format!("\n- {} 行 {} 列：{}", arg0, arg1, arg2),
        FontLocale::EnUs => format!("\n- Line {}, column {}: {}", arg0, arg1, arg2),
    }
}
pub fn audio_nchart(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("音乐时间: {}\n谱面时间: {}", arg0, arg1),
        FontLocale::ZhHk => format!("音樂時間: {}\n譜面時間: {}", arg0, arg1),
        FontLocale::JaJp => format!("音声：{}\n譜面：{}", arg0, arg1),
        FontLocale::EnUs => format!("Audio: {}\nChart: {}", arg0, arg1),
    }
}
pub fn nposition(
    locale: FontLocale,
    x: impl std::fmt::Display,
    y: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("\n坐标: ({x:.2},{y:.2})"),
        FontLocale::ZhHk => format!("\n坐標: ({x:.2},{y:.2})"),
        FontLocale::JaJp => format!("\n座標：({x:.2},{y:.2})"),
        FontLocale::EnUs => format!("\nPosition: ({x:.2},{y:.2})"),
    }
}
pub fn radial_item_index(locale: FontLocale, index: usize) -> String {
    match locale {
        FontLocale::ZhCn => format!("第 {index} 项"),
        FontLocale::ZhHk => format!("第 {index} 項"),
        FontLocale::JaJp => format!("{index} 番目"),
        FontLocale::EnUs => format!("Item {index}"),
    }
}

pub fn ntool(locale: FontLocale, tool: impl std::fmt::Debug) -> String {
    match locale {
        FontLocale::ZhCn => format!("\n点立得: {tool:?}"),
        FontLocale::ZhHk => format!("\n點立得: {tool:?}"),
        FontLocale::JaJp => format!("\nツール：{tool:?}"),
        FontLocale::EnUs => format!("\nTool: {tool:?}"),
    }
}
pub fn nrange_starts_at(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("\n段落选择起点: {}", arg0),
        FontLocale::ZhHk => format!("\n段落選擇起點: {}", arg0),
        FontLocale::JaJp => format!("\n範囲の起点：{}", arg0),
        FontLocale::EnUs => format!("\nRange starts at: {}", arg0),
    }
}
pub fn snapshot_restored_ctrl_s_to_save_to(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("已打开恢复快照 {} · Ctrl+S 写入主谱面", arg0),
        FontLocale::ZhHk => format!("已打開還原快照 {} · Ctrl+S 寫入主譜面", arg0),
        FontLocale::JaJp => format!(
            "スナップショット {} を復元しました · Ctrl+S で譜面に保存",
            arg0
        ),
        FontLocale::EnUs => format!(
            "Snapshot {} restored · Ctrl+S to save to the main chart",
            arg0
        ),
    }
}
pub fn could_not_reload_chart(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("无法重载磁盘谱面 · {error}"),
        FontLocale::ZhHk => format!("無法重新載入磁盤譜面 · {error}"),
        FontLocale::JaJp => format!("譜面を再読み込みできません · {error}"),
        FontLocale::EnUs => format!("Could not reload chart · {error}"),
    }
}
pub fn could_not_access_chart(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("无法访问磁盘谱面 · {error}"),
        FontLocale::ZhHk => format!("無法訪問磁盤譜面 · {error}"),
        FontLocale::JaJp => format!("譜面にアクセスできません · {error}"),
        FontLocale::EnUs => format!("Could not access chart · {error}"),
    }
}
pub fn autosave_failed(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("自动保存失败 · {error}"),
        FontLocale::ZhHk => format!("自動儲存失敗 · {error}"),
        FontLocale::JaJp => format!("自動保存できません · {error}"),
        FontLocale::EnUs => format!("Autosave failed · {error}"),
    }
}
pub fn audio_cover_bpm_chart_sounds(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
    audio: impl std::fmt::Display,
    cover: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!(
            "音频 {audio} · 封面 {cover} · BPM {} · {} 个谱面音效",
            arg0, arg1
        ),
        FontLocale::ZhHk => format!(
            "音訊 {audio} · 封面 {cover} · BPM {} · {} 個譜面音效",
            arg0, arg1
        ),
        FontLocale::JaJp => format!(
            "音声 {audio} · ジャケット {cover} · BPM {} · 譜面効果音 {} 件",
            arg0, arg1
        ),
        FontLocale::EnUs => format!(
            "Audio {audio} · Cover {cover} · BPM {} · {} chart sounds",
            arg0, arg1
        ),
    }
}
pub fn drag_status(editor: &arco_editor::Editor) -> Text {
    match (editor.drag_mode(), editor.is_dragging_note()) {
        (arco_editor::DragMode::Time, false) => Text::DragTime,
        (arco_editor::DragMode::Position, false) => Text::DragPosition,
        (arco_editor::DragMode::Time, true) => Text::DraggingTime,
        (arco_editor::DragMode::Position, true) => Text::DraggingPosition,
    }
}

pub fn window_title(
    locale: FontLocale,
    version: &str,
    arg0: impl std::fmt::Display,
    name: impl std::fmt::Display,
    dirty: impl std::fmt::Display,
    group: impl std::fmt::Display,
    status: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!(
            "Arco {version} · {name}{dirty} · {} ms · 组 {group} · {status}",
            arg0
        ),
        FontLocale::ZhHk => format!(
            "Arco {version} · {name}{dirty} · {} ms · 組 {group} · {status}",
            arg0
        ),
        FontLocale::JaJp => format!(
            "Arco {version} · {name}{dirty} · {} ms · グループ {group} · {status}",
            arg0
        ),
        FontLocale::EnUs => format!(
            "Arco {version} · {name}{dirty} · {} ms · Group {group} · {status}",
            arg0
        ),
    }
}
pub fn live_mcp_server_started(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("实时 MCP 服务已启动 · {}", arg0),
        FontLocale::ZhHk => format!("實時 MCP 服務已啟動 · {}", arg0),
        FontLocale::JaJp => format!("リアルタイム MCP を開始しました · {}", arg0),
        FontLocale::EnUs => format!("Live MCP server started · {}", arg0),
    }
}
pub fn could_not_load_skin(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("皮肤读取失败 · {error}"),
        FontLocale::ZhHk => format!("皮膚讀取失敗 · {error}"),
        FontLocale::JaJp => format!("スキンを読み込めません · {error}"),
        FontLocale::EnUs => format!("Could not load skin · {error}"),
    }
}
pub fn could_not_save_project(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("工程保存失败 · {error}"),
        FontLocale::ZhHk => format!("工程儲存失敗 · {error}"),
        FontLocale::JaJp => format!("プロジェクトを保存できません · {error}"),
        FontLocale::EnUs => format!("Could not save project · {error}"),
    }
}
pub fn could_not_load_script(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    err: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("脚本加载失败 {} · {err}", arg0),
        FontLocale::ZhHk => format!("腳本載入失敗 {} · {err}", arg0),
        FontLocale::JaJp => format!("スクリプト {} を読み込めません · {err}", arg0),
        FontLocale::EnUs => format!("Could not load script {} · {err}", arg0),
    }
}
pub fn pick_a_point(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("交互采点 · {}", arg0),
        FontLocale::ZhHk => format!("交互采點 · {}", arg0),
        FontLocale::JaJp => format!("点を指定 · {}", arg0),
        FontLocale::EnUs => format!("Pick a point · {}", arg0),
    }
}
pub fn script_preview_ready_right_click_to_accept(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("脚本预览已就绪 · {}（右键可接受或拒绝）", arg0),
        FontLocale::ZhHk => format!("腳本預覽已就緒 · {}（右鍵可接受或拒絕）", arg0),
        FontLocale::JaJp => format!(
            "スクリプトのプレビューができました · {}（右クリックで適用・却下）",
            arg0
        ),
        FontLocale::EnUs => format!(
            "Script preview ready · {} (right-click to accept or reject)",
            arg0
        ),
    }
}
pub fn proposal_applied_added_changed_removed(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
    arg2: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("已应用提案 · 新增 {} / 修改 {} / 删除 {}", arg0, arg1, arg2),
        FontLocale::ZhHk => format!("已應用提案 · 新增 {} / 修改 {} / 刪除 {}", arg0, arg1, arg2),
        FontLocale::JaJp => format!(
            "提案を適用しました · 追加 {} / 変更 {} / 削除 {}",
            arg0, arg1, arg2
        ),
        FontLocale::EnUs => format!(
            "Proposal applied · Added {} / changed {} / removed {}",
            arg0, arg1, arg2
        ),
    }
}
pub fn mcp_server_running_access(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("MCP 服务运行中 · {} · 权限 {}", arg0, arg1),
        FontLocale::ZhHk => format!("MCP 服務運行中 · {} · 權限 {}", arg0, arg1),
        FontLocale::JaJp => format!("MCP 稼働中 · {} · 権限 {}", arg0, arg1),
        FontLocale::EnUs => format!("MCP server running · {} · Access: {}", arg0, arg1),
    }
}
pub fn mcp_server_started_access(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    endpoint: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("MCP 服务已启动 · {endpoint} · 权限 {}", arg0),
        FontLocale::ZhHk => format!("MCP 服務已啟動 · {endpoint} · 權限 {}", arg0),
        FontLocale::JaJp => format!("MCP 起動 · {endpoint} · 権限 {}", arg0),
        FontLocale::EnUs => format!("MCP server started · {endpoint} · Access: {}", arg0),
    }
}
pub fn mcp_server_stopped_port(locale: FontLocale, port: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已停止 MCP 服务（端口 {port}）"),
        FontLocale::ZhHk => format!("已停止 MCP 服務（連接埠 {port}）"),
        FontLocale::JaJp => format!("MCP を停止しました（ポート {port}）"),
        FontLocale::EnUs => format!("MCP server stopped (port {port})"),
    }
}
pub fn check_complete_issues(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    count: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("检查完成 · {count} 个问题 · {}", arg0),
        FontLocale::ZhHk => format!("檢查完成 · {count} 個問題 · {}", arg0),
        FontLocale::JaJp => format!("チェック完了 · 問題 {count} 件 · {}", arg0),
        FontLocale::EnUs => format!("Check complete · {count} issues · {}", arg0),
    }
}
pub fn reloaded_lua_tools(locale: FontLocale, count: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已重载 {count} 个外置工具"),
        FontLocale::ZhHk => format!("已重新載入 {count} 個外置工具"),
        FontLocale::JaJp => format!("外部ツールを {count} 件再読み込みしました"),
        FontLocale::EnUs => format!("Reloaded external tools: {count}"),
    }
}
pub fn script_executed(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("已执行脚本 · {}", arg0),
        FontLocale::ZhHk => format!("已執行腳本 · {}", arg0),
        FontLocale::JaJp => format!("スクリプトを実行しました · {}", arg0),
        FontLocale::EnUs => format!("Script executed · {}", arg0),
    }
}
pub fn permission_options(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!(
            "当前 AI 权限 · {} ({})（可选: readonly / propose / full）",
            arg0, arg1
        ),
        FontLocale::ZhHk => format!(
            "當前 AI 權限 · {} ({})（可選: readonly / propose / full）",
            arg0, arg1
        ),
        FontLocale::JaJp => format!("AI 権限：{} ({}) · readonly / propose / full", arg0, arg1),
        FontLocale::EnUs => format!(
            "AI permissions: {} ({}) · Options: readonly / propose / full",
            arg0, arg1
        ),
    }
}
pub fn ai_permissions_set_to(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("AI 权限已切换为 · {} ({})", arg0, arg1),
        FontLocale::ZhHk => format!("AI 權限已切換為 · {} ({})", arg0, arg1),
        FontLocale::JaJp => format!("AI 権限を {} ({}) に変更しました", arg0, arg1),
        FontLocale::EnUs => format!("AI permissions set to {} ({})", arg0, arg1),
    }
}
pub fn mcp_port_set_to(locale: FontLocale, port: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("MCP 端口已设为 {port}"),
        FontLocale::ZhHk => format!("MCP 連接埠已設為 {port}"),
        FontLocale::JaJp => format!("MCP ポートを {port} に設定しました"),
        FontLocale::EnUs => format!("MCP port set to {port}"),
    }
}
pub fn running(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("运行中 · {}", arg0),
        FontLocale::ZhHk => format!("運行中 · {}", arg0),
        FontLocale::JaJp => format!("稼働中 · {}", arg0),
        FontLocale::EnUs => format!("Running · {}", arg0),
    }
}
pub fn mcp_ai_permissions(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    status: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("MCP {status} · AI 权限 {}", arg0),
        FontLocale::ZhHk => format!("MCP {status} · AI 權限 {}", arg0),
        FontLocale::JaJp => format!("MCP {status} · AI 権限 {}", arg0),
        FontLocale::EnUs => format!("MCP {status} · AI permissions: {}", arg0),
    }
}
pub fn settings_saved(locale: FontLocale, name: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("设置已保存 · {name}"),
        FontLocale::ZhHk => format!("設定已儲存 · {name}"),
        FontLocale::JaJp => format!("設定を保存しました · {name}"),
        FontLocale::EnUs => format!("Settings saved · {name}"),
    }
}
pub fn menu_settings_error(locale: FontLocale, error: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("右键轮盘配置读取失败 · {error}"),
        FontLocale::ZhHk => format!("右鍵轉盤配置讀取失敗 · {error}"),
        FontLocale::JaJp => format!("円形メニュー設定を読み込めません · {error}"),
        FontLocale::EnUs => format!("Could not read radial menu settings · {error}"),
    }
}
pub fn unknown_command(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    arg1: impl std::fmt::Display,
    label: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("{} / {label} · 未知命令 {}", arg0, arg1),
        FontLocale::ZhHk => format!("{} / {label} · 未知命令 {}", arg0, arg1),
        FontLocale::JaJp => format!("{} / {label} · 不明なコマンド {}", arg0, arg1),
        FontLocale::EnUs => format!("{} / {label} · Unknown command {}", arg0, arg1),
    }
}
pub fn menu_commands_use_the_current_selection(
    locale: FontLocale,
    arg0: impl std::fmt::Display,
    label: impl std::fmt::Display,
) -> String {
    match locale {
        FontLocale::ZhCn => format!("{} / {label} · 轮盘命令使用当前选区", arg0),
        FontLocale::ZhHk => format!("{} / {label} · 輪盤命令使用當前選區", arg0),
        FontLocale::JaJp => format!("{} / {label} · 現在の選択範囲を使用します", arg0),
        FontLocale::EnUs => format!(
            "{} / {label} · Menu commands use the current selection",
            arg0
        ),
    }
}
pub fn unknown_parameter(locale: FontLocale, name: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("未知参数 {name}"),
        FontLocale::ZhHk => format!("未知參數 {name}"),
        FontLocale::JaJp => format!("不明なパラメーター {name}"),
        FontLocale::EnUs => format!("Unknown parameter {name}"),
    }
}
pub fn missing_parameter(locale: FontLocale, arg0: impl std::fmt::Display) -> String {
    match locale {
        FontLocale::ZhCn => format!("缺少参数 {}", arg0),
        FontLocale::ZhHk => format!("缺少參數 {}", arg0),
        FontLocale::JaJp => format!("パラメーター {} がありません", arg0),
        FontLocale::EnUs => format!("Missing parameter {}", arg0),
    }
}
