//! Interface strings in Simplified Chinese, Japanese and English.
//!
//! `STRINGS` holds `(key, en, zh, ja)`. Placeholders like `{n}` are filled by
//! [`tf`]; `tests/core.rs` checks every language carries the same placeholders.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    Ja,
    En,
}

impl Lang {
    /// Cycle order of the header button: zh -> ja -> en -> zh.
    pub fn next(self) -> Lang {
        match self {
            Lang::Zh => Lang::Ja,
            Lang::Ja => Lang::En,
            Lang::En => Lang::Zh,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::Ja => "ja",
            Lang::En => "en",
        }
    }

    pub fn from_key(key: &str) -> Option<Lang> {
        match key {
            "zh" => Some(Lang::Zh),
            "ja" => Some(Lang::Ja),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    fn column(self) -> usize {
        match self {
            Lang::En => 1,
            Lang::Zh => 2,
            Lang::Ja => 3,
        }
    }
}

macro_rules! strings {
    ($( $key:literal => { en: $en:literal, zh: $zh:literal, ja: $ja:literal } ),* $(,)?) => {
        pub static STRINGS: &[(&str, &str, &str, &str)] = &[ $( ($key, $en, $zh, $ja) ),* ];
    };
}

strings! {
    // ------------------------------------------------------------ actions
    "add_folder" => { en: "Add Folder", zh: "添加文件夹", ja: "フォルダを追加" },
    "add_files" => { en: "Add Files", zh: "添加文件", ja: "ファイルを追加" },
    "load_list" => { en: "Load list.txt", zh: "载入 list.txt", ja: "list.txt を読み込む" },
    "remove_selected" => { en: "Remove Selected", zh: "移除选中", ja: "選択を削除" },
    "clear_queue" => { en: "Clear Queue", zh: "清空队列", ja: "キューをクリア" },
    "clear_completed" => { en: "Clear completed", zh: "清空已完成", ja: "完了済みをクリア" },
    "start_conversion" => { en: "Start Conversion", zh: "开始转换", ja: "変換開始" },
    "stop_conversion" => { en: "Stop", zh: "停止", ja: "停止" },
    "max_concurrent" => { en: "Max concurrent:", zh: "最大并发:", ja: "最大同時実行数:" },
    "encoder" => { en: "Encoder:", zh: "编码器:", ja: "エンコーダー:" },
    "resolution" => { en: "Resolution:", zh: "分辨率:", ja: "解像度:" },
    "quality" => { en: "Quality:", zh: "质量:", ja: "画質:" },
    "resolution_source" => { en: "Source", zh: "跟随源文件", ja: "元の解像度" },
    "resolution_source_short" => { en: "Source", zh: "原始", ja: "元のまま" },
    "elapsed" => { en: "Elapsed", zh: "用时", ja: "所要時間" },
    "err_exit" => { en: "ffmpeg exited with code {code}", zh: "ffmpeg 异常退出，代码 {code}", ja: "ffmpeg がコード {code} で終了しました" },
    "batch_stopped_summary" => { en: "Stopped: {done} succeeded, {failed} failed of {total}.", zh: "已停止：成功 {done} 个，失败 {failed} 个，共 {total} 个。", ja: "停止: {total} 件中 成功 {done} 件、失敗 {failed} 件。" },
    "resolution_2160p" => { en: "4K", zh: "4K", ja: "4K" },
    "resolution_1080p" => { en: "1080P", zh: "1080P", ja: "1080P" },
    "resolution_720p" => { en: "720P", zh: "720P", ja: "720P" },
    "quality_high" => { en: "High", zh: "高", ja: "高" },
    "quality_medium" => { en: "Medium", zh: "中", ja: "中" },
    "quality_low" => { en: "Low", zh: "低", ja: "低" },
    "log_title" => { en: "Log", zh: "日志", ja: "ログ" },
    "tip_drag" => { en: "Tip: Drag and drop files or folders here to add them", zh: "提示：把文件或文件夹拖到这里添加", ja: "ヒント: ファイルやフォルダをここにドラッグして追加" },
    "tip_theme" => { en: "Switch theme", zh: "切换主题", ja: "テーマを切り替え" },
    "tip_language" => { en: "Switch language", zh: "切换语言", ja: "言語を切り替え" },
    "tip_encoder" => { en: "Pick an acceleration device; grey means unavailable", zh: "选择加速编码设备，灰色表示不可用", ja: "加速デバイスを選択（グレーは使用不可）" },
    "tip_resolution" => { en: "Output size: Source keeps the original; 4K / 1080P / 720P only scale down, never upscale", zh: "输出分辨率：跟随源文件保持原尺寸；4K / 1080P / 720P 只缩小，不放大", ja: "出力解像度: 元の解像度はそのまま、4K / 1080P / 720P は縮小のみで拡大しません" },
    "tip_quality" => { en: "Quality preset: High keeps more detail, Low saves space; Medium is the original setting", zh: "质量档位：高保留更多细节，低更省空间；中为原来的档位", ja: "画質プリセット: 高いほど高画質、低いほど省容量。中は元の設定です" },
    "ready" => { en: "Ready", zh: "就绪", ja: "準備完了" },
    "not_running" => { en: "Not running", zh: "未运行", ja: "実行中ではありません" },
    "stopping" => { en: "Stopping...", zh: "正在停止...", ja: "停止しています..." },
    "stopped_by_user" => { en: "Stopped by user", zh: "已被用户停止", ja: "ユーザーにより停止" },
    "done" => { en: "Done", zh: "完成", ja: "完了" },
    "processing" => { en: "Processing {done}/{total}", zh: "处理中 {done}/{total}", ja: "処理中 {done}/{total}" },

    // ------------------------------------------------------------ status line
    "status_added_folder" => { en: "Added {n} videos from folder", zh: "已从文件夹添加 {n} 个视频", ja: "フォルダから {n} 件の動画を追加しました" },
    "status_added_files" => { en: "Added {n} files (total {total})", zh: "已添加 {n} 个文件（共 {total}）", ja: "{n} 件追加しました（合計 {total}）" },
    "status_added_drop" => { en: "Added {n} items from drop (total {total})", zh: "已从拖放添加 {n} 项（共 {total}）", ja: "ドロップから {n} 件追加しました（合計 {total}）" },
    "status_loaded_files" => { en: "Loaded {n} files from {path}", zh: "已从 {path} 载入 {n} 个文件", ja: "{path} から {n} 件読み込みました" },
    "status_removed" => { en: "Removed {n} items from the pending queue ({total} pending)", zh: "已从待转换队列移除 {n} 项（共 {total} 项）", ja: "変換待ちキューから {n} 件削除しました（残り {total} 件）" },
    "status_queue_cleared" => { en: "Pending queue cleared", zh: "待转换队列已清空", ja: "変換待ちキューをクリアしました" },
    "status_completed_cleared" => { en: "Completed list cleared", zh: "已完成列表已清空", ja: "完了済みリストをクリアしました" },
    "status_completed_removed" => { en: "Removed from completed", zh: "已从已完成列表移除", ja: "完了済みリストから削除しました" },
    "status_requeued" => { en: "Moved back to the pending queue ({n} pending)", zh: "已重新加入待转换队列（待转换 {n} 项）", ja: "変換待ちキューに戻しました（待ち {n} 件）" },
    "status_already_pending" => { en: "Already in the pending queue", zh: "该文件已在待转换队列中", ja: "すでに変換待ちキューにあります" },
    "status_loaded_cmdline" => { en: "Loaded {n} files from command line", zh: "已从命令行载入 {n} 个文件", ja: "コマンドラインから {n} 件読み込みました" },
    "status_cannot_add" => { en: "Cannot add files while conversion is running", zh: "转换中无法添加文件", ja: "変換中はファイルを追加できません" },
    "status_nothing_selected" => { en: "Select a file first", zh: "请先选中一个文件", ja: "先にファイルを選択してください" },

    // ------------------------------------------------------------ log
    "log_no_encoder" => { en: "No usable encoder found - none of the listed encoders could start.", zh: "未找到可用的编码器 —— 列表里的编码器都无法启动。", ja: "使用可能なエンコーダーが見つかりません - 一覧のエンコーダーはどれも起動できませんでした。" },
    "log_ffmpeg_bundled" => { en: "ffmpeg: bundled with the program", zh: "ffmpeg：随程序自带", ja: "ffmpeg: 同梱" },
    "log_ffmpeg_beside" => { en: "ffmpeg: beside the program ({path})", zh: "ffmpeg：与程序同目录（{path}）", ja: "ffmpeg: プログラムと同じ場所（{path}）" },
    "log_ffmpeg_path" => { en: "ffmpeg: from PATH ({path})", zh: "ffmpeg：来自 PATH（{path}）", ja: "ffmpeg: PATH から（{path}）" },
    "log_ffmpeg_missing_src" => { en: "ffmpeg: not found, neither bundled nor on PATH", zh: "ffmpeg：未找到，自带和 PATH 里都没有", ja: "ffmpeg: 見つかりません（同梱・PATH ともになし）" },
    "log_ffmpeg_version" => { en: "ffmpeg version: {ver}", zh: "ffmpeg 版本：{ver}", ja: "ffmpeg バージョン: {ver}" },
    "log_acceleration" => { en: "Acceleration: {label}", zh: "加速设备: {label}", ja: "加速デバイス: {label}" },
    "log_available" => { en: "available", zh: "可用", ja: "使用可能" },
    "log_unavailable" => { en: "unavailable", zh: "不可用", ja: "使用不可" },
    "log_encoder_codec" => { en: "  encoder    : {codec}", zh: "  编码器    : {codec}", ja: "  エンコーダー  : {codec}" },
    "log_quality_args" => { en: "  quality    : {args}", zh: "  质量参数  : {args}", ja: "  品質パラメータ: {args}" },
    "log_resolution" => { en: "  resolution : {value}", zh: "  分辨率    : {value}", ja: "  解像度        : {value}" },
    "log_resolution_source" => { en: "Source (original size, no scaling)", zh: "跟随源文件（保持原尺寸，不缩放）", ja: "元の解像度（そのまま、拡縮なし）" },
    "log_resolution_target" => { en: "{label} (max {w}x{h}, no upscaling) -> -vf {filter}", zh: "{label}（上限 {w}x{h}，不放大）→ -vf {filter}", ja: "{label}（最大 {w}x{h}、拡大なし）→ -vf {filter}" },
    "log_common_args" => { en: "  common     : {args}", zh: "  公共参数  : {args}", ja: "  共通パラメータ: {args}" },
    "log_encoder_switched" => { en: "Encoder switched to {label}", zh: "已切换编码器为 {label}", ja: "エンコーダーを {label} に切り替えました" },
    "log_quality_switched" => { en: "Quality switched to {label}", zh: "质量档位切换为 {label}", ja: "画質を {label} に切り替えました" },
    "log_resolution_switched" => { en: "Resolution switched to {label}", zh: "分辨率切换为 {label}", ja: "解像度を {label} に切り替えました" },
    "log_filename_mode_switched" => { en: "File name set to {mode}", zh: "文件名配置切换为 {mode}", ja: "ファイル名設定を {mode} に切り替えました" },
    "log_filename_forced_suffix" => { en: "Output folder matches an unfinished task's source folder — original-name output disabled; switched to a 4-letter random suffix.", zh: "输出目录与未完成任务的源目录相同，原文件名输出已禁用，已自动切换为 4 位字母随机后缀。", ja: "出力先が未完了タスクの元フォルダと同じため、元のファイル名出力を無効化し、4文字のランダム接尾辞に切り替えました。" },
    "log_start" => { en: "Start conversion: {total} files, max {n} concurrent, encoder {label}, output {target}, quality {quality}, resolution {resolution}", zh: "开始转换：{total} 个文件，最大并发 {n}，编码器 {label}，输出 {target}，质量 {quality}，分辨率 {resolution}", ja: "変換開始: {total} ファイル、最大同時実行 {n}、エンコーダー {label}、出力 {target}、画質 {quality}、解像度 {resolution}" },
    "log_cpu_slow" => { en: "Note: CPU encoding (SVT-AV1) is far slower than a GPU encoder.", zh: "注意：CPU 编码（SVT-AV1）比 GPU 慢得多，请耐心等待。", ja: "注意: CPU エンコード（SVT-AV1）は GPU よりはるかに遅いです。" },
    "log_queued" => { en: "Queued: {path}", zh: "已排队: {path}", ja: "キューに追加: {path}" },
    "log_stop_requested" => { en: "Stop requested, skipping remaining submissions", zh: "已请求停止，跳过剩余任务", ja: "停止が要求されました。残りのタスクをスキップします" },
    "log_added_folder" => { en: "Added folder: {path} ({n} videos)", zh: "已添加文件夹: {path}（{n} 个视频）", ja: "フォルダを追加: {path}（{n} 件の動画）" },
    "log_added_files" => { en: "Added {n} files via file dialog", zh: "已通过文件对话框添加 {n} 个文件", ja: "ファイルダイアログから {n} 件追加しました" },
    "log_dropped_folder" => { en: "Dropped folder: {path} ({n} videos)", zh: "拖入文件夹: {path}（{n} 个视频）", ja: "ドロップされたフォルダ: {path}（{n} 件の動画）" },
    "log_drop_complete" => { en: "Drop complete: {n} items added", zh: "拖放完成：新增 {n} 项", ja: "ドロップ完了: {n} 件追加" },
    "log_loaded_list" => { en: "Loaded list file: {path} ({n} entries)", zh: "已载入列表文件: {path}（{n} 条）", ja: "リストファイルを読み込みました: {path}（{n} 件）" },
    "log_removed" => { en: "Removed {n} selected items from the pending queue", zh: "已从待转换队列移除 {n} 个选中项", ja: "選択した {n} 件を変換待ちキューから削除しました" },
    "log_initial_folder" => { en: "Initial folder argument: {path}", zh: "命令行文件夹参数: {path}", ja: "コマンドラインのフォルダ引数: {path}" },
    "log_done" => { en: "Done: {path}", zh: "完成: {path}", ja: "完了: {path}" },
    "log_failed" => { en: "Failed: {path}", zh: "失败: {path}", ja: "失敗: {path}" },
    "log_ffmpeg_missing" => { en: "Could not run ffmpeg. Failed: {path}", zh: "无法运行 ffmpeg。失败: {path}", ja: "ffmpeg を実行できませんでした。失敗: {path}" },
    "log_replace_failed" => { en: "Failed to replace original file {path}: {err}", zh: "替换原文件失败 {path}: {err}", ja: "元のファイルの置換に失敗しました {path}: {err}" },
    "log_exception" => { en: "Exception: {path}\n{err}", zh: "异常: {path}\n{err}", ja: "例外: {path}\n{err}" },
    "log_output_dir" => { en: "Output folder: {path}", zh: "输出目录: {path}", ja: "出力先フォルダ: {path}" },
    "log_output_overwrites" => { en: "WARNING: the output folder is the source folder - converted files land next to their originals.", zh: "注意：输出目录就是源文件所在目录，转换结果会和原文件放在一起。", ja: "注意: 出力先が元ファイルと同じフォルダです。変換結果は元ファイルの隣に保存されます。" },
    "log_output_planned" => { en: "Will write: {src} -> {dst}", zh: "将写入: {src} -> {dst}", ja: "書き出し: {src} -> {dst}" },
        "log_canceled" => { en: "Canceled: {path}", zh: "已取消: {path}", ja: "キャンセル: {path}" },
    "log_missing_source" => { en: "Source file is gone, skipped: {path}", zh: "源文件已不存在，跳过: {path}", ja: "元ファイルが見つかりません。スキップ: {path}" },
    "log_output_unavailable" => { en: "Output folder is missing or cannot be created: {path}", zh: "输出目录不存在且无法创建: {path}", ja: "出力先フォルダが存在せず、作成できません: {path}" },

    // ------------------------------------------------------------ notices / dialogs
    "mb_no_files_title" => { en: "Nothing to convert", zh: "没有待转换的文件", ja: "変換するファイルがありません" },
    "mb_no_files_msg" => { en: "The pending queue is empty. Add some video files first.", zh: "待转换队列是空的，请先添加要转换的视频文件。", ja: "変換待ちキューが空です。先に変換する動画ファイルを追加してください。" },
    "mb_busy_title" => { en: "Busy", zh: "忙碌中", ja: "実行中" },
    "mb_busy_msg" => { en: "Conversion already running.", zh: "转换已在运行。", ja: "変換はすでに実行中です。" },
    "mb_no_encoder_title" => { en: "No encoder", zh: "没有可用的编码器", ja: "使用可能なエンコーダーがありません" },
    "mb_no_encoder_msg" => { en: "No usable {codec} encoder was detected. Either ffmpeg is missing, or it cannot start any {codec} encoder on this machine.", zh: "未检测到可用的 {codec} 编码器。可能是找不到 ffmpeg，或者这台机器上没有任何 {codec} 编码器能启动。", ja: "使用可能な {codec} エンコーダーが検出されませんでした。ffmpeg が見つからないか、この環境で {codec} エンコーダーを起動できない可能性があります。" },
    "mb_stopped_title" => { en: "Stopped", zh: "已停止", ja: "停止しました" },
    "mb_stopped_msg" => { en: "Batch conversion stopped by user.", zh: "批量转换已被用户停止。", ja: "バッチ変換はユーザーにより停止されました。" },
    "mb_done_title" => { en: "Done", zh: "完成", ja: "完了" },
    "mb_done_msg" => { en: "Batch conversion finished.", zh: "批量转换已完成。", ja: "バッチ変換が完了しました。" },
    "mb_info_title" => { en: "Info", zh: "提示", ja: "情報" },
    "mb_select_msg" => { en: "Please select one or more items to remove.", zh: "请先选中要移除的项目。", ja: "削除する項目を選択してください。" },
    "mb_error_title" => { en: "Error", zh: "错误", ja: "エラー" },
    "mb_load_failed" => { en: "Failed to load list:\n{err}", zh: "载入列表失败:\n{err}", ja: "リストの読み込みに失敗しました:\n{err}" },
    "fd_select_folder" => { en: "Select folder containing videos", zh: "选择包含视频的文件夹", ja: "動画を含むフォルダを選択" },
    "fd_select_videos" => { en: "Select video files", zh: "选择视频文件", ja: "動画ファイルを選択" },
    "fd_video_files" => { en: "Video files", zh: "视频文件", ja: "動画ファイル" },
    "fd_all_files" => { en: "All files", zh: "所有文件", ja: "すべてのファイル" },
    "fd_text_files" => { en: "Text files", zh: "文本文件", ja: "テキストファイル" },
    "fd_select_list" => { en: "Select list.txt", zh: "选择 list.txt", ja: "list.txt を選択" },
    "fd_select_output" => { en: "Select the output folder", zh: "选择输出目录", ja: "出力先フォルダを選択" },
    "output_dir" => { en: "Output folder:", zh: "输出目录:", ja: "出力先フォルダ:" },
    "output_dir_choose" => { en: "Choose...", zh: "选择...", ja: "選択..." },
    "output_dir_clear" => { en: "Default", zh: "默认", ja: "既定" },
    "tip_output_dir" => { en: "Converted videos are written here. Change it if you like.", zh: "转换后的视频写到这里，可以改", ja: "変換後の動画はここに書き出されます。変更できます。" },
    "tip_output_clear" => { en: "Reset to the default output folder", zh: "恢复默认输出目录", ja: "既定の出力先に戻す" },
    "list_stats" => { en: "{n} files - {size}", zh: "{n} 个文件 · {size}", ja: "{n} ファイル · {size}" },
    "list_summary" => { en: "{done}/{total} finished", zh: "已完成 {done}/{total}", ja: "完了 {done}/{total}" },
    "list_pending" => { en: "Pending", zh: "待转换", ja: "変換待ち" },
    "list_completed" => { en: "Completed", zh: "已完成", ja: "完了済み" },
    "list_running" => { en: "{pct}  {eta} left", zh: "{pct} · 还要 {eta}", ja: "{pct} · 残り {eta}" },
    "list_done" => { en: "done - {path}", zh: "完成 · {path}", ja: "完了 · {path}" },
    "list_failed" => { en: "failed", zh: "失败", ja: "失敗" },
    "status_waiting" => { en: "Waiting for a free slot - {n} running", zh: "等待空闲槽位 —— 正在跑 {n} 个", ja: "空きを待っています - {n} 件実行中" },
    "status_eta" => { en: "{pct} - {eta} left", zh: "{pct} · 还要 {eta}", ja: "{pct} · 残り {eta}" },
    "status_eta_unknown" => { en: "working - measuring speed...", zh: "转换中 —— 正在测速...", ja: "変換中 - 速度を計測しています..." },
    "mb_close_busy_title" => { en: "Conversion running", zh: "转换进行中", ja: "変換中です" },
    "mb_close_busy_msg" => { en: "A batch is still running. Stop it and quit?", zh: "批量转换还没结束，要停止转换并退出吗？", ja: "バッチ変換がまだ実行中です。停止して終了しますか？" },
    "mb_missing_source_title" => { en: "Some files are missing", zh: "部分文件不存在", ja: "一部のファイルが見つかりません" },
    "mb_missing_source_msg" => { en: "{n} added files no longer exist and were removed from the list.", zh: "有 {n} 个已添加的文件已不存在，已从列表中移除。", ja: "{n} 件のファイルが存在しないため、リストから削除しました。" },
    "mb_output_failed_title" => { en: "Output folder problem", zh: "输出目录有问题", ja: "出力先の問題" },
    "mb_output_failed_msg" => { en: "Cannot write to the output folder:\n{path}\n\nChoose another folder and try again.", zh: "无法写入这个输出目录：\n{path}\n\n请换一个目录再试。", ja: "この出力先に書き込めません:\n{path}\n\n別のフォルダを選んでください。" },
    "menu_remove" => { en: "Remove from queue", zh: "从队列移除", ja: "キューから削除" },
    "menu_remove_completed" => { en: "Remove from completed", zh: "从已完成中移除", ja: "完了済みから削除" },
    "menu_retry" => { en: "Retry conversion", zh: "重试转换", ja: "変換を再試行" },
    "menu_reveal" => { en: "Show in folder", zh: "打开所在文件夹", ja: "フォルダを開く" },
    "menu_copy" => { en: "Copy path", zh: "复制路径", ja: "パスをコピー" },
    "menu_open_output" => { en: "Open output folder", zh: "打开输出文件夹", ja: "出力先フォルダを開く" },

    // ------------------------------------------------------------ new interface copy
    "tagline" => { en: "Batch video converter", zh: "批量视频转码", ja: "動画をまとめて変換" },
    "sec_queue" => { en: "Pending queue", zh: "待转换队列", ja: "変換待ちキュー" },
    "sec_completed" => { en: "Completed", zh: "已完成", ja: "完了済み" },
    "completed_stats" => { en: "{n} items", zh: "共 {n} 项", ja: "{n} 件" },
    "completed_stats_failed" => { en: "{n} items · {failed} failed", zh: "共 {n} 项 · 失败 {failed} 项", ja: "{n} 件 · 失敗 {failed} 件" },
    "completed_empty" => { en: "Finished tasks appear here", zh: "转换结束的任务会出现在这里", ja: "変換が終わったタスクがここに表示されます" },
    "sec_output" => { en: "Output settings", zh: "输出设置", ja: "出力設定" },
    "empty_title" => { en: "Drop videos here", zh: "把视频拖到这里", ja: "ここに動画をドロップ" },
    "empty_body" => { en: "Or add files, add a folder, or load list.txt.", zh: "也可以添加文件、添加文件夹，或载入 list.txt。", ja: "ファイルやフォルダを追加するか、list.txt を読み込んでください。" },
    "drop_overlay_title" => { en: "Release to add to the queue", zh: "松开鼠标，加入队列", ja: "ドロップしてキューに追加" },
    "drop_overlay_sub" => { en: "Video files, folders and list.txt are accepted", zh: "支持视频文件、文件夹和 list.txt", ja: "動画ファイル、フォルダ、list.txt に対応" },
    "target_format" => { en: "Target format", zh: "目标格式", ja: "出力フォーマット" },
        "file_name_section" => { en: "File name", zh: "文件名配置", ja: "ファイル名設定" },
    "file_name_original" => { en: "Original name", zh: "原文件名", ja: "元のファイル名" },
    "file_name_random_suffix" => { en: "4-letter suffix", zh: "加4位字母随机后缀", ja: "4文字ランダム接尾辞" },
    "file_name_desc_original" => { en: "Keep the source's main name, output as .mp4", zh: "保留源文件主名，直接输出 .mp4", ja: "元のファイル名を保ち、.mp4 で出力" },
        "file_name_desc_blocked" => { en: "Same as source folder — random suffix is forced", zh: "输出目录与源目录相同，已强制加随机后缀", ja: "出力先が元フォルダと同じため接尾辞を強制" },
    "file_name_original_blocked_tip" => { en: "Output folder is the same as a task's source folder, so original-name output is disabled.", zh: "输出目录与任务来源目录相同，原文件名输出已被禁用。", ja: "出力先がタスクの元ファイルと同じフォルダのため、元のファイル名では出力できません。" },
    "format_av1_blurb" => { en: "Next-generation codec, roughly half the size of H.264 at the same quality.", zh: "新一代编码，同画质下体积约为 H.264 的一半。", ja: "次世代コーデック。同じ画質なら H.264 の約半分のサイズ。" },
    "encoder_section" => { en: "Acceleration", zh: "编码加速", ja: "エンコード支援" },
    "redetect_encoders" => { en: "Re-detect", zh: "重新检测", ja: "再検出" },
    "tip_redetect" => { en: "Test this template's encoders again — useful after installing or updating a GPU driver", zh: "重新实测当前模板的编码器 —— 安装或更新显卡驱动后可以点这里", ja: "このテンプレートのエンコーダーをもう一度試します — GPU ドライバーのインストールや更新後にお使いください" },
    "log_redetect_encoders" => { en: "Re-detecting encoders…", zh: "正在重新检测编码器…", ja: "エンコーダーを再検出中…" },
    "probing" => { en: "Checking encoders…", zh: "正在检测编码器…", ja: "エンコーダーを確認中…" },
    "encoder_unavailable_hint" => { en: "Not usable on this machine", zh: "这台机器上不可用", ja: "この環境では使用できません" },
    "encoder_ready" => { en: "Ready", zh: "就绪", ja: "使用可能" },
    "encoder_pref_note" => { en: "Hardware encoders are tried first, in order.", zh: "按顺序优先选用硬件编码器。", ja: "ハードウェアエンコーダーから順に選ばれます。" },
    "quality_desc_high" => { en: "Keep more detail", zh: "保留更多细节", ja: "より多くのディテールを保持" },
    "quality_desc_medium" => { en: "Balanced · default", zh: "均衡 · 默认", ja: "バランス · 既定" },
    "quality_desc_low" => { en: "Smaller files", zh: "体积更小", ja: "より小さなファイル" },
        "parallel" => { en: "Parallel", zh: "同时转换", ja: "同時変換数" },
    "parallel_unit" => { en: "files", zh: "个文件", ja: "ファイル" },
    "parallel_desc" => { en: "How many videos encode at the same time", zh: "同时编码的视频数量", ja: "同時にエンコードする本数" },
    "output_section" => { en: "Save to", zh: "保存到", ja: "保存先" },
    "output_missing_hint" => { en: "Folder not found — it will be created when conversion starts.", zh: "目录尚不存在 —— 开始转换时会自动创建。", ja: "フォルダがありません —— 変換開始時に作成します。" },
    "output_naming_note" => { en: "Originals are never changed or deleted.", zh: "原文件永远不会被修改或删除。", ja: "元のファイルは変更も削除もされません。" },
    "show_log" => { en: "Show log", zh: "显示日志", ja: "ログを表示" },
    "log_window_title" => { en: "Conversion log — Anque Video Converter", zh: "转换日志 — Anque Video Converter", ja: "変換ログ — Anque Video Converter" },
    "log_window_focus_tip" => { en: "Log window is open — click to bring it to the front", zh: "日志窗口已打开，点击切换到日志窗口", ja: "ログウィンドウは開いています。クリックで前面に表示" },
    "copy_log" => { en: "Copy all logs", zh: "复制全部日志", ja: "ログをすべてコピー" },
    "copied" => { en: "All copied", zh: "已全部复制", ja: "すべてコピーしました" },
    "clear_log" => { en: "Clear log", zh: "清空日志", ja: "ログを消去" },
    "eta_left" => { en: "{eta} left", zh: "还要 {eta}", ja: "残り {eta}" },
    "measuring" => { en: "Measuring speed…", zh: "正在测速…", ja: "速度を計測中…" },
    "time_left" => { en: "Time left", zh: "预计剩余", ja: "残りの目安" },
    "idle_detail" => { en: "Add videos to get started", zh: "添加视频后即可开始", ja: "動画を追加して開始" },
    "applies_next_batch" => { en: "Applies to the next batch — this one keeps {label}", zh: "下一批生效 —— 当前批次仍使用 {label}", ja: "次のバッチから適用 —— 現在のバッチは {label}" },
    "next_batch_badge" => { en: "Next batch", zh: "下一批生效", ja: "次のバッチ" },
    "batch_done_summary" => { en: "Finished {done} of {total}.", zh: "已完成 {done} / {total} 个文件。", ja: "{total} 件中 {done} 件を完了しました。" },
    "batch_done_summary_failed" => { en: "Finished: {done} succeeded, {failed} failed.", zh: "转换结束：成功 {done} 个，失败 {failed} 个。", ja: "完了: 成功 {done} 件、失敗 {failed} 件。" },
    "partial_done" => { en: "Partly done", zh: "部分完成", ja: "一部完了" },
    "all_failed" => { en: "Conversion failed", zh: "转换失败", ja: "変換に失敗しました" },
    "status_selected" => { en: "{n} selected", zh: "已选 {n} 项", ja: "{n} 件選択中" },
    "close_confirm_quit" => { en: "Stop and quit", zh: "停止并退出", ja: "停止して終了" },
    "close_confirm_cancel" => { en: "Keep converting", zh: "继续转换", ja: "変換を続ける" },
    "dismiss" => { en: "Dismiss", zh: "关闭提示", ja: "閉じる" },
    "clear_selection" => { en: "Clear selection", zh: "取消选择", ja: "選択を解除" },
    "open_output" => { en: "Open output folder", zh: "打开输出文件夹", ja: "出力先フォルダを開く" },
    "show_output" => { en: "Reveal output file", zh: "查看输出文件", ja: "出力ファイルを表示" },
    "failed_detail" => { en: "Show error details", zh: "查看错误详情", ja: "エラーの詳細を表示" },
    "probing_short" => { en: "Checking…", zh: "检测中…", ja: "確認中…" },
    "vram_note" => { en: "GPU encoders keep running at full speed; CPU encoding is slower but always available.", zh: "GPU 编码全速运行；CPU 编码较慢，但总能兜底。", ja: "GPU エンコードは高速、CPU エンコードは低速ですが常に利用できます。" },
    "batch_of" => { en: "{done} of {total} done", zh: "已完成 {done}/{total}", ja: "{done}/{total} 件完了" },

    // ------------------------------------------------------------ pause / resume
    // Pause freezes live encoder processes in memory. It does not save a
    // resumable checkpoint, so copy must never say "saved" or promise restart.
    "pause_conversion" => { en: "Pause", zh: "暂停", ja: "一時停止" },
    "resume_conversion" => { en: "Resume", zh: "继续转换", ja: "変換再開" },
    "paused" => { en: "Paused", zh: "已暂停", ja: "一時停止中" },
    "saved_progress" => { en: "Progress at pause", zh: "暂停时进度", ja: "一時停止時の進捗" },
    "paused_tooltip" => { en: "Paused at {pct}%. Resume continues from the encoder state held in memory.", zh: "已暂停在 {pct}%。继续时会从内存中的编码状态接着转。", ja: "{pct}% で一時停止しています。再開するとメモリ内のエンコード状態から続きます。" },
    "processing_status" => { en: "Processing", zh: "处理中", ja: "処理中" },
    "log_pause_complete" => { en: "Paused: {n} live FFmpeg processes are frozen in place.", zh: "已暂停：{n} 个正在运行的 FFmpeg 进程已就地冻结。", ja: "一時停止しました: 実行中の FFmpeg プロセス {n} 件をその場で凍結しました。" },
    "log_pause_memory_note" => { en: "Paused progress is kept in memory until you resume or stop. Closing the app discards unfinished work.", zh: "暂停进度只保留在内存中，直到继续或停止。关闭软件会丢弃未完成的部分。", ja: "一時停止中の進捗は再開または停止するまでメモリに保持されます。アプリを閉じると未完了分は失われます。" },
    "log_pause_failed" => { en: "Could not pause the batch: {err}", zh: "暂停失败：{err}", ja: "一時停止できませんでした: {err}" },
    "pause_failed_title" => { en: "Could not pause", zh: "无法暂停", ja: "一時停止できませんでした" },
    "log_resume_requested" => { en: "Resumed: the frozen encoder processes continue in place.", zh: "已继续转换：冻结的编码进程已原地恢复。", ja: "再開しました: 凍結したエンコードプロセスをその場で再開します。" },
    "log_resume_failed" => { en: "Could not resume the batch: {err}", zh: "继续转换失败：{err}", ja: "変換を再開できませんでした: {err}" },
    "resume_failed_title" => { en: "Could not resume", zh: "无法继续转换", ja: "変換を再開できませんでした" },
    "log_finalizing" => { en: "Finalizing {container}: {path}", zh: "正在生成 {container}：{path}", ja: "{container} を書き出し中: {path}" },
    "finalizing_container" => { en: "Finalizing {container}…", zh: "正在生成 {container}…", ja: "{container} を書き出し中…" },
    "log_paused_discarded" => { en: "Stopping paused batch: unfinished work is discarded and will return to Pending.", zh: "正在停止已暂停的批次：未完成的进度将丢弃，文件会回到待转换。", ja: "一時停止中のバッチを停止しています: 未完了の進捗を破棄し、変換待ちに戻します。" },
    "close_pause_title" => { en: "How should this conversion end?", zh: "要怎样结束这次转换？", ja: "この変換をどのように終了しますか？" },
    "close_pause_msg" => { en: "Closing the app terminates the encoders and discards unfinished progress, including a paused batch. Files already completed stay. Keep the app open to continue later.", zh: "关闭软件会终止编码并丢弃未完成的进度，包括已暂停的批次。已经完成的文件会保留。想之后再继续，请保持软件开着。", ja: "アプリを閉じるとエンコードを終了し、一時停止中のバッチを含む未完了の進捗を破棄します。完了済みのファイルは残ります。後で続けるにはアプリを開いたままにしてください。" },
    "keep_paused" => { en: "Keep paused", zh: "保持暂停", ja: "一時停止のままにする" },

    // ------------------------------------------------------------ version & updates
    "version_current" => { en: "Current version: v{version}", zh: "当前版本：v{version}", ja: "現在のバージョン: v{version}" },
    "version_tip_checking" => { en: "Checking for updates…", zh: "正在检查更新…", ja: "更新を確認中…" },
    "version_tip_uptodate" => { en: "You're using the latest version.", zh: "已是最新版本。", ja: "最新バージョンです。" },
    "version_tip_unavailable" => { en: "Couldn't check for updates. You can keep working.", zh: "暂时无法检查更新，不影响继续使用。", ja: "更新を確認できませんでした。このまま使用できます。" },
    "update_badge_available" => { en: "Update {version} available", zh: "新版本 {version} · 点击升级", ja: "新バージョン {version} に更新可能" },
    "update_badge_downloading" => { en: "Downloading update {pct}%", zh: "正在下载更新 {pct}%", ja: "更新をダウンロード中 {pct}%" },
    "update_badge_installing" => { en: "Installing update…", zh: "正在安装更新…", ja: "更新をインストール中…" },
    "update_badge_restarting" => { en: "Restarting new version…", zh: "正在重启新版本…", ja: "新しいバージョンを起動中…" },
    "update_tip_available" => { en: "Click to download, verify and install {version}. The app will restart automatically when it's done.", zh: "点击后下载、校验并安装 {version}，完成后会自动重启。", ja: "{version} をダウンロード・検証・インストールします。完了すると自動的に再起動します。" },
    "update_tip_running" => { en: "Keep the app open while the update is being installed.", zh: "更新期间请保持程序开启。", ja: "更新中はアプリを閉じないでください。" },
    "update_wait_title" => { en: "Conversion in progress", zh: "转换进行中", ja: "変換中です" },
    "update_wait_msg" => { en: "Finish or stop the current conversion before upgrading.", zh: "请先完成或停止当前转换，再安装更新。", ja: "現在の変換が完了するか停止してから更新してください。" },
    "update_running_title" => { en: "Upgrade in progress", zh: "正在升级", ja: "アップグレード中" },
    "update_running_msg" => { en: "Wait for the update to finish before starting a conversion.", zh: "请等待更新完成后再开始转换。", ja: "更新が完了してから変換を開始してください。" },
    "update_success_title" => { en: "Update installed", zh: "升级完成", ja: "アップグレード完了" },
    "update_success_body" => { en: "The new version is installed and running.", zh: "新版本已安装并成功启动。", ja: "新しいバージョンをインストールし、起動しました。" },
    "update_notes_heading" => { en: "Release notes", zh: "更新说明", ja: "リリースノート" },
    "update_get_started" => { en: "Get started", zh: "开始使用", ja: "使い始める" },
    "update_failed_title" => { en: "Update not installed", zh: "升级未完成", ja: "アップグレード未完了" },
    "update_failed_body" => { en: "Couldn't install {version}. Your current version v{current} is unchanged — you can keep working or try again.", zh: "未能安装 {version}。当前版本 v{current} 保持不变，可以继续使用或重试安装。", ja: "{version} をインストールできませんでした。現在のバージョン v{current} はそのままなので、使い続けることも再試行することもできます。" },
    "update_failed_download" => { en: "Download or verification failed", zh: "下载或校验失败", ja: "ダウンロードまたは検証に失敗しました" },
    "update_failed_install" => { en: "Installation or restart failed", zh: "安装或启动失败", ja: "インストールまたは再起動に失敗しました" },
    "update_retry" => { en: "Try again", zh: "重试升级", ja: "再試行" },
    "update_close" => { en: "Close", zh: "关闭", ja: "閉じる" },

    // ------------------------------------------------------------ output templates
    "output_template" => { en: "Output template", zh: "输出模板", ja: "出力テンプレート" },
    "template_last_used" => { en: "Last used", zh: "上次选用", ja: "前回使用" },
    "tip_template" => { en: "Choose an output template: video codec and container", zh: "选择输出模板：视频编码与封装", ja: "出力テンプレートを選択: ビデオコーデックとコンテナ" },
    "log_template_switched" => { en: "Output template switched to {target}", zh: "输出模板切换为 {target}", ja: "出力テンプレートを {target} に切り替えました" },
    "log_no_encoder_codec" => { en: "No usable encoder found for {codec}; none of its listed encoders could start.", zh: "未找到可用的 {codec} 编码器 —— 该编码下列出的编码器都无法启动。", ja: "使用可能な {codec} エンコーダーが見つかりません - 一覧のエンコーダーはどれも起動できませんでした。" },
    "log_profile_switched" => { en: "ProRes profile switched to {label}", zh: "ProRes 档位切换为 {label}", ja: "ProRes プロファイルを {label} に切り替えました" },
        "prores_profile_section" => { en: "ProRes profile", zh: "ProRes 档位", ja: "ProRes プロファイル" },
    "prores_desc_proxy" => { en: "Lowest bitrate · proxies for offline editing", zh: "码率最低 · 适合离线剪辑用代理素材", ja: "最低ビットレート · オフライン編集用プロキシ" },
    "prores_desc_lt" => { en: "Lighter than 422 · saves space for editing", zh: "比 422 更省空间 · 适合剪辑", ja: "422 より軽量 · 編集向けに容量を節約" },
    "prores_desc_422" => { en: "Standard ProRes 422 · balanced for editing", zh: "标准 ProRes 422 · 剪辑常用，兼顾体积", ja: "標準 ProRes 422 · 編集向けのバランス型" },
    "prores_desc_422_hq" => { en: "10-bit 4:2:2 master · larger files · default", zh: "10-bit 4:2:2 高质量母版 · 文件较大 · 默认", ja: "10-bit 4:2:2 高品質マスター · 大容量 · 既定" },
    "prores_desc_4444" => { en: "12-bit 4:4:4 · compositing and color work", zh: "12-bit 4:4:4 · 适合合成与调色", ja: "12-bit 4:4:4 · 合成やカラー作業向け" },
    "prores_desc_4444_xq" => { en: "Highest-bitrate 12-bit 4:4:4 · finishing masters", zh: "最高码率 12-bit 4:4:4 · 高端后期母版", ja: "最高ビットレート 12-bit 4:4:4 · ハイエンド仕上げ用マスター" },
}

/// Look up one string; unknown keys return a visible `?` placeholder.
pub fn tr(lang: Lang, key: &str) -> &'static str {
    for (k, en, zh, ja) in STRINGS {
        if *k == key {
            return match lang.column() {
                1 => en,
                2 => zh,
                _ => ja,
            };
        }
    }
    // Leak nothing: keys are static in every call site, so fall back to a
    // static placeholder rather than the key.
    "?"
}

/// Translate and fill `{name}` placeholders.
pub fn tf(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let mut text = tr(lang, key).to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}