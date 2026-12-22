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
    "clear_queue" => { en: "Clear file list", zh: "清空文件列表", ja: "ファイル一覧をクリア" },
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
    "status_queue_cleared" => { en: "File list cleared", zh: "文件列表已清空", ja: "ファイル一覧をクリアしました" },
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
    "list_count" => { en: "{n} file(s)", zh: "{n} 个文件", ja: "{n} ファイル" },
    "list_summary" => { en: "{done}/{total} finished", zh: "已完成 {done}/{total}", ja: "完了 {done}/{total}" },
    "list_pending" => { en: "Pending", zh: "待处理", ja: "処理待ち" },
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
    "menu_reveal" => { en: "Open source file folder", zh: "打开源文件所在文件夹", ja: "元ファイルのフォルダを開く" },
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
        "parallel" => { en: "Parallel", zh: "同时处理", ja: "同時処理" },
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

    // ------------------------------------------------------------ P0 output content
    "output_content_section" => { en: "Output content", zh: "输出内容", ja: "出力内容" },
    "content_full_video" => { en: "Full video — picture and sound together", zh: "完整视频 —— 画面与声音保存在一起", ja: "完全な動画 — 映像と音声をまとめて保存" },
    "content_audio_only" => { en: "Audio only — extract the soundtrack", zh: "仅音频 —— 只提取声音", ja: "音声のみ — 音声トラックだけを書き出す" },
    "content_video_only" => { en: "Video only — no audio track", zh: "仅画面 —— 输出不含音轨的视频", ja: "映像のみ — 音声トラックなし" },
    "content_separate" => { en: "Save separately — video file plus soundtrack sidecar", zh: "分开保存 —— 输出视频文件，另存一条独立音轨", ja: "別々に保存 — 動画ファイルと独立した音声ファイル" },
    "content_full_video_short" => { en: "Full", zh: "完整视频", ja: "完全" },
    "content_audio_only_short" => { en: "Audio", zh: "仅音频", ja: "音声のみ" },
    "content_video_only_short" => { en: "Video", zh: "仅画面", ja: "映像のみ" },
    "content_separate_short" => { en: "Separate", zh: "分开保存", ja: "別々" },
    "audio_card_micro" => { en: "Audio export", zh: "仅导出音频", ja: "音声のみ書き出し" },
    "audio_card_suffix" => { en: "Audio", zh: "音频", ja: "オーディオ" },
    "audio_format_section" => { en: "Audio format", zh: "音频格式", ja: "音声フォーマット" },
    "sidecar_format_section" => { en: "Soundtrack format", zh: "独立音轨格式", ja: "音声ファイルの形式" },
    // ------------------------------------------------------------ Separate fast path
    "copy_video_label" => { en: "Copy video stream only (fast)", zh: "仅复制视频流（高速）", ja: "映像ストリームのみコピー（高速）" },
    "copy_video_card_title" => { en: "Source video · {container}", zh: "原视频流 · {container}", ja: "元の映像 · {container}" },
    "copy_video_card_micro" => { en: "Target container", zh: "目标封装", ja: "出力コンテナ" },
    "tip_template_copy" => { en: "Stream-copy mode keeps the source video codec. The template now chooses only the target container and how audio is handled.", zh: "直拷模式保留源视频编码；模板此时只决定目标封装和音频处理方式。", ja: "コピーモードでは元の映像コーデックを保持します。テンプレートは出力コンテナと音声の扱いだけを決めます。" },
    "tip_copy_video" => { en: "On by default. Video packets are copied without re-encoding, so picture quality and resolution stay those of the source. Audio is still encoded and the soundtrack is still saved separately. Trimming needs this switch off.", zh: "默认开启。视频流直接复制、不重新编码，画质和分辨率保持源文件；音频照常处理，独立音轨照常另存。需要剪辑时请先关闭。", ja: "既定でオン。映像ストリームを再エンコードせずコピーするため、画質と解像度は元のままです。音声は従来どおり処理し、独立した音声ファイルも保存します。トリミングする場合はオフにしてください。" },
    "copy_video_short" => { en: "Video stream copy", zh: "视频流直拷", ja: "映像ストリームコピー" },
    "footer_audio_format" => { en: "audio", zh: "音频", ja: "音声" },
    "task_sum_copy_video" => { en: "Video: stream copy (fast)", zh: "视频流直拷（高速）", ja: "映像: ストリームコピー（高速）" },
    "task_sum_sidecar_format" => { en: "Independent audio: {format}", zh: "独立音轨 {format}", ja: "独立音声: {format}" },
    "advanced_summary_copy" => { en: "Stream copy · loudness off", zh: "视频流直拷 · 响度关", ja: "ストリームコピー · 音量調整オフ" },
    "advanced_summary_copy_loud" => { en: "Stream copy · loudness on", zh: "视频流直拷 · 响度开", ja: "ストリームコピー · 音量調整オン" },
    "log_start_copy_video" => { en: "Start conversion: {total} files, max {n} concurrent, copy video stream only (fast), target container {container}, audio encoded as usual, independent soundtrack {audio}", zh: "开始转换：{total} 个文件，最大并发 {n}，仅复制视频流（高速），目标封装 {container}，音频照常编码，独立音轨 {audio}", ja: "変換開始: {total} ファイル、最大同時実行 {n}、映像ストリームのみコピー（高速）、出力コンテナ {container}、音声は通常どおりエンコード、独立音声 {audio}" },
    "log_copy_video_on" => { en: "Encoding mode: copy video stream only (fast). Video is copied without re-encoding; audio is processed as usual.", zh: "编码方式：仅复制视频流（高速）。视频流直接复制，不重新编码；音频照旧处理。", ja: "エンコード方式: 映像ストリームのみコピー（高速）。映像は再エンコードせずコピーし、音声は通常どおり処理します。" },
    "log_copy_video_off" => { en: "Encoding mode: re-encode video. The selected video encoder, quality and resolution apply again.", zh: "编码方式：重新编码视频。恢复使用所选的视频编码器、质量和分辨率。", ja: "エンコード方式: 映像を再エンコードします。選択した映像エンコーダー、画質、解像度が再び適用されます。" },
    "log_copy_container_switched" => { en: "Target container switched to {container} (only the container and audio handling come from the template; video stays stream-copied).", zh: "目标封装切换为 {container}（模板只提供封装与音频处理，视频仍直接复制）。", ja: "出力コンテナを {container} に切り替えました（テンプレートからはコンテナと音声処理のみを使用し、映像はストリームコピーのままです）。" },
    "copy_video_blocked_title" => { en: "Stream copy handles whole files only", zh: "仅复制视频流只处理完整文件", ja: "映像ストリームコピーは全体ファイル専用です" },
    "copy_video_blocked_body" => { en: "Trimming needs the picture re-encoded. Turn off “Copy video stream only (fast)” first; the encoding options will become available.", zh: "剪辑需要重新编码画面。请先关闭「仅复制视频流（高速）」；关闭后编码相关选项即可使用。", ja: "トリミングには映像の再エンコードが必要です。先に「映像ストリームのみコピー（高速）」をオフにすると、エンコード関連の設定が使えるようになります。" },
    "copy_video_auto_off_trim" => { en: "This draft contains a trim range, so video will be re-encoded and the fast stream-copy switch is off.", zh: "当前草稿含有剪辑区间，将重新编码视频，「仅复制视频流（高速）」已关闭。", ja: "この下書きにはトリミング範囲があるため、映像を再エンコードします。「映像ストリームのみコピー（高速）」はオフです。" },
    "audio_quality" => { en: "Audio quality", zh: "音频质量", ja: "音声品質" },
    "audio_log_label" => { en: "Audio export", zh: "仅音频导出", ja: "音声のみ書き出し" },
    "lossless_grade" => { en: "Lossless", zh: "无损", ja: "ロスレス" },
    "lossless_log_detail" => { en: "Lossless encoding", zh: "无损编码", ja: "可逆圧縮" },

    // ------------------------------------------------------------ P0 additional processing
    "advanced_section" => { en: "Additional processing", zh: "附加处理", ja: "追加処理" },
    "advanced_summary_plain" => { en: "Re-encode · loudness off", zh: "重新编码 · 响度关", ja: "再エンコード · 音量調整オフ" },
    "advanced_summary_remux" => { en: "Remux only · loudness off", zh: "仅换封装 · 响度关", ja: "再封装のみ · 音量調整オフ" },
    "advanced_summary_loud" => { en: "Re-encode · loudness on", zh: "重新编码 · 响度开", ja: "再エンコード · 音量調整オン" },
    "advanced_summary_audio" => { en: "Encode audio · loudness off", zh: "编码音频 · 响度关", ja: "音声エンコード · 音量調整オフ" },
    "encoding_mode_section" => { en: "Encoding mode", zh: "编码方式", ja: "エンコード方式" },
    "encoding_reencode" => { en: "Re-encode", zh: "重新编码", ja: "再エンコード" },
    "encoding_remux" => { en: "Remux only", zh: "仅换封装", ja: "再封装のみ" },
    "tip_reencode" => { en: "Convert the picture and sound with the selected encoder and quality; needed for trimming, resolution changes and loudness levelling.", zh: "用所选编码器和质量重新编码画面与声音；剪辑、改分辨率和响度均衡都需要它。", ja: "選択したエンコーダーと画質で映像と音声を変換します。トリミング、解像度変更、音量調整にも必要です。" },
    "tip_remux" => { en: "Change the container without re-encoding: every original video, audio and subtitle stream is copied. Whole files only — cannot be combined with trim or loudness levelling.", zh: "不重新编码，只换容器：原文件的视频、音频、字幕流全部直接复制。只处理完整文件，不能与剪辑或响度均衡同用。", ja: "再エンコードせずコンテナだけを変更し、元の映像・音声・字幕ストリームをすべてコピーします。全体ファイルのみ対象で、トリミングや音量調整とは併用できません。" },
    "remux_whole_only_note" => { en: "Whole files only · no trim or loudness", zh: "仅处理完整文件 · 不可剪辑或响度均衡", ja: "全体ファイルのみ · トリミング・音量調整不可" },
    "remux_log_label" => { en: "Remux only", zh: "仅换封装", ja: "再封装のみ" },
    "remux_log_detail" => { en: "stream copy (no re-encode)", zh: "直接复制音视频流，不重新编码", ja: "ストリームコピー（再エンコードなし）" },
    "loudness_section" => { en: "Loudness levelling", zh: "响度均衡", ja: "ラウドネス調整" },
    "loudness_target_short" => { en: "-14 LUFS", zh: "-14 LUFS", ja: "-14 LUFS" },
    "tip_loudness" => { en: "One fixed network-friendly target: integrated loudness -14 LUFS, true peak -1.5 dBTP, range 11 LU. Off by default.", zh: "固定使用一个适合网络视频的目标：综合响度 -14 LUFS、真峰值 -1.5 dBTP、响度范围 11 LU。默认关闭。", ja: "ネット動画向けの固定ターゲット：統合ラウドネス -14 LUFS、トゥルーピーク -1.5 dBTP、範囲 11 LU。既定はオフです。" },
    "tip_loudness_disabled_remux" => { en: "Loudness levelling needs an audio re-encode, so it is unavailable with Remux only.", zh: "响度均衡需要重新编码音频，因此「仅换封装」下不可用。", ja: "ラウドネス調整は音声の再エンコードが必要なため、「再封装のみ」では使用できません。" },
    "remux_blocked_title" => { en: "Remux only handles whole files", zh: "仅换封装只处理完整文件", ja: "再封装のみは全体ファイル専用です" },
    "remux_blocked_body" => { en: "It cannot be combined with trimming or loudness levelling. Switch back to Re-encode first.", zh: "不能与剪辑或响度均衡同用。请先切回「重新编码」。", ja: "トリミングや音量調整とは併用できません。先に「再エンコード」に戻してください。" },
    "remux_blocked_trim_batch" => { en: "{name} has a trim range. Clear it or switch back to Re-encode before using Remux only.", zh: "{name} 已设置剪辑区间。请先清除剪辑，或切回「重新编码」，再使用仅换封装。", ja: "{name} にトリミング範囲が設定されています。範囲を解除するか「再エンコード」に戻してから「再封装のみ」を使ってください。" },
    "finish_dialog_title" => { en: "Finish the open panel first", zh: "请先完成当前面板", ja: "先に開いているパネルを閉じてください" },
    "finish_dialog_body" => { en: "Apply or cancel the Trim / Subtitles panel before starting a conversion.", zh: "请先应用或取消当前的剪辑或字幕面板，再开始转换。", ja: "変換を開始する前に、開いているトリミング／字幕パネルを適用するかキャンセルしてください。" },
    "log_output_content_switched" => { en: "Output content: {label}", zh: "输出内容：{label}", ja: "出力内容: {label}" },
    "log_audio_format_switched" => { en: "Audio format: {label}", zh: "音频格式：{label}", ja: "音声フォーマット: {label}" },
    "log_remux_on" => { en: "Encoding mode: Remux only (whole files, streams copied). Loudness levelling turned off.", zh: "编码方式：仅换封装（整个文件直接复制流），已关闭响度均衡。", ja: "エンコード方式: 再封装のみ（全体ファイルをストリームコピー）。ラウドネス調整はオフにしました。" },
    "log_remux_off" => { en: "Encoding mode: Re-encode.", zh: "编码方式：重新编码。", ja: "エンコード方式: 再エンコード。" },
    "log_loudness_on" => { en: "Loudness levelling on: {filter}", zh: "响度均衡已开启：{filter}", ja: "ラウドネス調整オン: {filter}" },
    "log_loudness_off" => { en: "Loudness levelling off.", zh: "响度均衡已关闭。", ja: "ラウドネス調整オフ。" },

    // ------------------------------------------------------------ P0 trim window
    "action_trim" => { en: "Trim…", zh: "剪辑…", ja: "トリミング…" },
    "tip_action_trim" => { en: "Open the Trim window with picture preview. Exact to the frame, last frame included; the kept range is re-encoded on Start.", zh: "打开带画面预览的剪辑窗。逐帧精确、包含末帧；开始转换时会重新编码保留区间。", ja: "プレビュー付きのトリミング画面を開きます。フレーム単位で正確、末尾フレームも含み、開始時に範囲を再エンコードします。" },
    "chip_trim" => { en: "Trim {start}–{end}", zh: "剪辑 {start}–{end}", ja: "トリミング {start}–{end}" },
    "trim_title" => { en: "Trim", zh: "剪辑", ja: "トリミング" },
    "trim_play" => { en: "Play preview", zh: "播放预览", ja: "プレビュー再生" },
    "trim_pause" => { en: "Pause preview", zh: "暂停预览", ja: "プレビュー一時停止" },
    "trim_summary" => { en: "Keeps {start}–{end} · {count} frames", zh: "保留 {start}–{end} · {count} 帧", ja: "{start}–{end} を保持 · {count} フレーム" },
    "trim_current_frame" => { en: "frame {frame}", zh: "第 {frame} 帧", ja: "{frame} フレーム目" },
    "trim_start_label" => { en: "START · first kept frame", zh: "起点 · 保留的首帧", ja: "開始 · 残す最初のフレーム" },
    "trim_end_label" => { en: "END · last frame included", zh: "终点 · 包含末帧", ja: "終了 · 最後のフレームを含む" },
    "trim_frame_number" => { en: "frame {frame} of {total}", zh: "第 {frame} 帧 / 共 {total} 帧", ja: "全 {total} フレーム中 {frame} 番目" },
    "trim_start_nudge_tip" => { en: "Move the start one frame earlier or later", zh: "起点向前或向后移动 1 帧", ja: "開始位置を 1 フレームずつ移動" },
    "trim_end_nudge_tip" => { en: "Move the included end frame one frame earlier or later", zh: "末帧向前或向后移动 1 帧（仍包含末帧）", ja: "含まれる末尾フレームを 1 フレームずつ移動" },
    "trim_apply" => { en: "Apply trim", zh: "应用剪辑", ja: "トリミングを適用" },
    "trim_cancel" => { en: "Cancel", zh: "取消", ja: "キャンセル" },
    "trim_clear" => { en: "Clear trim", zh: "清除剪辑", ja: "トリミングを解除" },
    "trim_missing_title" => { en: "Source is no longer there", zh: "源文件已不在原位置", ja: "元ファイルが見つかりません" },
    "trim_missing_body" => { en: "{name} was moved or deleted, so it cannot be opened.", zh: "{name} 已被移动或删除，无法打开。", ja: "{name} は移動または削除されたため開けません。" },
    "preview_probing" => { en: "Reading video timing…", zh: "正在读取影片时长与帧率…", ja: "動画の長さとフレームレートを読み取り中…" },
    "preview_starting" => { en: "Starting preview…", zh: "正在启动预览…", ja: "プレビューを準備中…" },
    "log_trim_applied" => { en: "Trim set for {name}: source frames {start}–{end} inclusive ({count} frames kept). Re-encode on Start.", zh: "{name} 已设置剪辑：源自 {start}–{end} 帧（首尾均包含，共保留 {count} 帧）。开始转换时重新编码。", ja: "{name} のトリミングを設定: 元の {start}–{end} フレーム（両端を含む {count} フレーム）。開始時に再エンコードします。" },
    "status_trim_applied" => { en: "Trim attached to {name} · {count} frames kept", zh: "已为 {name} 应用剪辑 · 保留 {count} 帧", ja: "{name} にトリミングを設定 · {count} フレームを保持" },
    "log_trim_cleared" => { en: "Trim cleared for {name}; the whole file will be processed.", zh: "已清除 {name} 的剪辑；将处理整个文件。", ja: "{name} のトリミングを解除しました。ファイル全体を処理します。" },

    // ------------------------------------------------------------ P0 subtitles
    "action_subtitles" => { en: "Subtitles…", zh: "字幕…", ja: "字幕…" },
    "tip_action_subtitles" => { en: "Soft-embed external subtitles or extract embedded text subtitles for this file.", zh: "为这个文件软封装外部字幕，或提取内嵌的文字字幕。", ja: "外部字幕をソフト字幕として埋め込むか、内蔵のテキスト字幕を抽出します。" },
    "chip_subtitles" => { en: "Subs {detail}", zh: "字幕 {detail}", ja: "字幕 {detail}" },
    "subs_title" => { en: "Subtitles", zh: "字幕", ja: "字幕" },
    "subs_external_section" => { en: "External subtitle files · soft embed", zh: "外部字幕文件 · 软封装", ja: "外部字幕ファイル · ソフト埋め込み" },
    "subs_embedded_section" => { en: "Subtitles inside this file", zh: "文件内嵌的字幕", ja: "ファイルに内蔵された字幕" },
    "subs_add_files" => { en: "Add subtitles…", zh: "添加字幕…", ja: "字幕を追加…" },
    "chip_remove_subtitles" => { en: "Remove {n} subtitle(s)", zh: "移除 {n} 条字幕", ja: "字幕 {n} 件を削除" },
    "log_subs_marked_removed" => { en: "{name}: {n} embedded subtitle track(s) marked for removal in the remuxed copy.", zh: "{name}：已标记在仅换封装输出中移除 {n} 条内嵌字幕轨。", ja: "{name}: 再封装出力から内蔵字幕 {n} 件を削除するよう指定しました。" },
    "subs_remove_track" => { en: "Remove", zh: "移除", ja: "削除" },
    "subs_restore_track" => { en: "Restore", zh: "恢复", ja: "復元" },
    "subs_remove_all" => { en: "Remove all", zh: "全部移除", ja: "すべて削除" },
    "subs_restore_all" => { en: "Restore all", zh: "全部恢复", ja: "すべて復元" },
    "subs_remove_tip" => { en: "Mark this embedded subtitle to be left out when remuxing. The source file is never changed.", zh: "标记移除此内嵌字幕轨（仅换封装时不带入）；源文件不会被修改。", ja: "この内蔵字幕を再封装時に含めないよう指定します。元ファイルは変更されません。" },
    "encoder_note_low_speed" => { en: "low speed", zh: "较慢", ja: "低速" },
    "subs_none_found" => { en: "No same-name .srt / .ass / .vtt subtitles found beside this video. Use \u{201c}Add subtitles\u{2026}\u{201d} at the top right to choose a file.", zh: "视频旁没有发现同名的 .srt / .ass / .vtt 字幕。可以点右上角「添加字幕…」选择文件。", ja: "この動画の近くに同名の .srt / .ass / .vtt 字幕が見つかりません。右上の「字幕を追加…」からファイルを選んでください。" },
    "subs_apply" => { en: "Apply subtitles", zh: "应用字幕", ja: "字幕を適用" },
    "subs_incompatible" => { en: "{file} is not supported by {target}; choose another template or deselect it.", zh: "{file} 的格式不被 {target} 支持；请换一个输出模板，或取消选择这个字幕。", ja: "{file} は {target} でサポートされていません。テンプレートを変えるか選択を外してください。" },
    "subs_audio_only_title" => { en: "Subtitles need a video output", zh: "仅音频输出不包含字幕", ja: "字幕には映像出力が必要です" },
    "subs_audio_only_body" => { en: "Subtitles are only for outputs with a picture. Switch Output content away from Audio only to attach or extract them.", zh: "字幕只随带画面的视频输出。请先把「输出内容」从“仅音频”切换到其他模式，再设置或提取字幕。", ja: "字幕は映像のある出力にのみ含まれます。出力内容を「音声のみ」以外に切り替えてから設定してください。" },
    "subs_scanning" => { en: "Looking for embedded subtitle streams…", zh: "正在查找内嵌字幕流…", ja: "内蔵字幕ストリームを確認中…" },
    "subs_no_embedded" => { en: "No embedded subtitles in this file.", zh: "这个文件里没有内嵌字幕。", ja: "このファイルには内蔵字幕がありません。" },
    "subs_bitmap_refused" => { en: "picture subtitle · cannot become text", zh: "图形字幕 · 无法提取为文字", ja: "画像字幕 · テキスト抽出不可" },
    "subs_extract_as" => { en: "Extract as {ext}", zh: "提取为 {ext}", ja: "{ext} で抽出" },
    "subs_extracting" => { en: "Extracting {label}…", zh: "正在提取 {label}…", ja: "{label} を抽出中…" },
    "sub_extracted_title" => { en: "Subtitle extracted", zh: "字幕已提取", ja: "字幕を抽出しました" },
    "sub_extracted_body" => { en: "{path} · {size}", zh: "已保存到 {path} · {size}", ja: "{path} · {size} に保存しました" },
    "sub_extract_failed_title" => { en: "Subtitle extraction failed", zh: "字幕提取失败", ja: "字幕の抽出に失敗しました" },
    "status_subtitle_extracted" => { en: "Subtitle saved: {name}", zh: "字幕已保存：{name}", ja: "字幕を保存しました: {name}" },
    "log_subs_applied" => { en: "Subtitles for {name}: {n} external file(s) will be soft-embedded.", zh: "{name} 的字幕：将软封装 {n} 个外部字幕文件。", ja: "{name} の字幕: {n} 個の外部字幕をソフト埋め込みします。" },
    "log_subs_cleared" => { en: "External subtitles removed for {name}.", zh: "已清除 {name} 的外部字幕。", ja: "{name} の外部字幕を解除しました。" },
    "log_subtitle_extracting" => { en: "Extracting embedded subtitle {label}…", zh: "正在提取内嵌字幕 {label}…", ja: "内蔵字幕 {label} を抽出中…" },
    "log_subtitle_extracted" => { en: "Subtitle extracted to {path} ({size})", zh: "字幕已提取到 {path}（{size}）", ja: "字幕を {path} に抽出しました（{size}）" },
    "log_subtitle_extract_failed" => { en: "Subtitle extraction failed: {detail}", zh: "字幕提取失败：{detail}", ja: "字幕の抽出に失敗しました: {detail}" },
    "mb_subtitle_incompatible_title" => { en: "A subtitle does not fit this output", zh: "有字幕不兼容当前输出模板", ja: "この出力テンプレートに合わない字幕があります" },
    "mb_subtitle_incompatible_msg" => { en: "{file}: {sub} cannot be embedded in {target}. Open its Subtitles panel to choose another file, or pick a compatible template. Nothing was started.", zh: "{file}：{sub} 无法封装进 {target}。请打开该文件的字幕面板更换字幕，或换一个兼容模板。尚未开始转换。", ja: "{file}: {sub} は {target} に埋め込めません。字幕パネルで別のファイルを選ぶか、対応テンプレートに変更してください。変換は開始していません。" },
    // ------------------------------------------------------------ task queue
    // Task families returned by `TaskKind::label_key`.
    "task_kind_convert" => { en: "Convert", zh: "格式转换", ja: "変換" },
    "task_kind_remux" => { en: "Remux only", zh: "仅换封装", ja: "再封装のみ" },
    "task_kind_audio_only" => { en: "Extract audio", zh: "提取音频", ja: "音声を抽出" },
    "task_kind_video_only" => { en: "Video only", zh: "仅画面", ja: "映像のみ" },
    "task_kind_separate" => { en: "Separate", zh: "分开保存", ja: "別々に保存" },
    "task_kind_merge" => { en: "Merge", zh: "顺序合并", ja: "結合" },
    "task_template_title" => { en: "Task template", zh: "任务模板", ja: "タスクテンプレート" },
    "task_template_pick" => { en: "Choose a template", zh: "选择模板", ja: "テンプレートを選択" },
    "step_1_pick_template" => { en: "Step 1 · Pick a template", zh: "第一步 · 选模板", ja: "ステップ1 · テンプレートを選択" },
    "step_2_add_files" => { en: "Step 2 · Add files, adjust settings, then add to the queue.", zh: "第二步 · 添加文件并调节参数，然后加入队列。", ja: "ステップ2 · ファイルを追加して設定を調整し、キューに追加。" },
    "step_3_tune_params" => { en: "Step 3 · Fine-tune settings", zh: "第三步 · 微调参数", ja: "ステップ3 · 設定を微調整" },
    "step_4_enqueue" => { en: "Step 4 · Add to queue", zh: "第四步 · 加入队列", ja: "ステップ4 · キューに追加" },

    // Queue lifecycle returned by `Lifecycle::key`.
    "lifecycle_stopped" => { en: "Stopped", zh: "已停止", ja: "停止済み" },
    "lifecycle_running" => { en: "Tasks running", zh: "任务执行中", ja: "タスクを実行中" },
    "lifecycle_paused" => { en: "Paused", zh: "已暂停", ja: "一時停止中" },

    // Queue actions. Pause and Stop reuse `pause_conversion` / `stop_conversion`.
    "btn_start" => { en: "Start", zh: "开始", ja: "開始" },
    "btn_pause" => { en: "Pause", zh: "暂停", ja: "一時停止" },
    "btn_resume" => { en: "Resume", zh: "继续", ja: "再開" },
    "btn_add_to_queue" => { en: "Add to Queue", zh: "加入到任务队列", ja: "タスクキューに追加" },
    "btn_update_snapshot" => { en: "Update Task Snapshot", zh: "更新任务快照", ja: "タスクスナップショットを更新" },
    "btn_cancel_edit" => { en: "Cancel Edit", zh: "取消编辑", ja: "編集をキャンセル" },
    "draft_section_title" => { en: "New Task Draft", zh: "新建任务草稿", ja: "新しいタスクの下書き" },
    "tasks_section_title" => { en: "Task Queue", zh: "任务队列", ja: "タスクキュー" },
    "collapse_section" => { en: "Collapse", zh: "收起", ja: "折りたたむ" },
    "expand_section" => { en: "Expand", zh: "展开", ja: "展開" },
    "tasks_empty" => { en: "No tasks yet. Add files, then add them to the task queue.", zh: "还没有任务。添加文件并加入到任务队列。", ja: "タスクはまだありません。ファイルを追加してタスクキューに入れてください。" },
    "editing_banner" => { en: "Editing task snapshot", zh: "正在编辑任务快照", ja: "タスクスナップショットを編集中" },
    "edit_restart_warning" => { en: "Part of this task has already run. After updating, all files will run again from the beginning next time.", zh: "该任务已执行过一部分，更新后下次将从头重跑全部文件", ja: "このタスクは一部実行済みです。更新すると、次回はすべてのファイルが最初からやり直しになります。" },
    "task_locked_tip" => { en: "This task is running. Stop it to edit the task.", zh: "任务执行中，停止后可编辑任务", ja: "このタスクは実行中です。編集するには停止してください。" },

    // Task badges. A completed task stays in the queue and shows this in place.
    "task_status_done" => { en: "Completed", zh: "已完成", ja: "完了" },
    // Follows the first input's filename on a multi-file task card; {n} counts
    // only the additional inputs, not the first one.
    "task_more_files" => { en: "and {n} more file(s)", zh: "与额外 {n} 个文件", ja: "と追加 {n} ファイル" },
    // Self-describing task-card summaries: every snapshot value carries its
    // own plain-language label instead of relying on a column legend.
    "task_sum_quality" => { en: "Quality: {grade}", zh: "质量{grade}", ja: "品質: {grade}" },
    "audio_quality_source" => { en: "same as source", zh: "跟随源文件", ja: "元ファイルに合わせる" },
    "task_sum_audio_quality" => { en: "Audio quality: {grade}", zh: "音频质量{grade}", ja: "音声品質: {grade}" },
    "task_sum_profile" => { en: "Profile: {profile}", zh: "档位 {profile}", ja: "プロファイル: {profile}" },
    "task_sum_resolution" => { en: "Resolution: {value}", zh: "分辨率{value}", ja: "解像度: {value}" },
    "task_sum_resolution_source" => { en: "Resolution: follows source", zh: "分辨率跟随源文件", ja: "解像度: 元ファイルに合わせる" },
    "task_sum_name_keep" => { en: "File name: keep original", zh: "保持原文件名", ja: "ファイル名: 元の名前を保持" },
    "task_sum_name_random" => { en: "File name: add 4-letter random suffix", zh: "文件名加4位字母随机后缀", ja: "ファイル名: 4文字のランダム接尾辞を追加" },
    "task_status_queued" => { en: "Pending", zh: "待处理", ja: "処理待ち" },
    "task_status_future" => { en: "Upcoming", zh: "将执行", ja: "実行予定" },
    "task_status_interrupted" => { en: "Interrupted · can resume", zh: "已中断，可继续", ja: "中断済み · 再開できます" },
    "task_status_failed" => { en: "Failed", zh: "失败", ja: "失敗" },
    "task_status_partial" => { en: "Partly failed", zh: "部分失败", ja: "一部失敗" },

    // ------------------------------------------------------------ friendly failures
    // `fail_human_*` explains what happened in plain words; `fail_fix_*` says what
    // the user can do. The raw engine text is shown separately and untouched.
    "fail_human_ffmpeg_missing" => { en: "The conversion engine is missing or could not be started.", zh: "转换引擎缺失或无法启动。", ja: "変換エンジンが見つからないか、起動できませんでした。" },
    "fail_fix_ffmpeg_missing" => { en: "Reinstall the app, or put ffmpeg.exe back in the app's folder, then try again.", zh: "请重新安装软件，或把 ffmpeg.exe 放回软件所在文件夹后重试。", ja: "アプリを再インストールするか、ffmpeg.exe をアプリのフォルダに戻してから再試行してください。" },

    "fail_human_source_missing" => { en: "The source video is missing or can't be opened.", zh: "找不到原视频，或者它已经打不开了。", ja: "元の動画が見つからないか、開けません。" },
    "fail_fix_source_missing" => { en: "Check that the file is still in its original place and hasn't been renamed, then add it again.", zh: "请确认文件还在原处、没有改名，然后重新添加。", ja: "ファイルが元の場所にあり、名前が変わっていないか確認してから、もう一度追加してください。" },

    "fail_human_encoder_unavailable" => { en: "The selected encoding method isn't available on this computer.", zh: "这台电脑无法使用所选的编码方式。", ja: "このパソコンでは、選択したエンコード方法を使えません。" },
    "fail_fix_encoder_unavailable" => { en: "Choose another encoding option or template, or update the graphics driver and re-detect.", zh: "请换一种编码加速方式或模板，也可以更新显卡驱动后重新检测。", ja: "別のエンコード方法かテンプレートを選ぶか、GPU ドライバーを更新して再検出してください。" },

    "fail_human_video_integrity" => { en: "The converted picture doesn't match the original, so the result wasn't kept.", zh: "转换后的画面和原视频对不上，结果没有保留。", ja: "変換後の映像が元の動画と一致しないため、結果は保存されませんでした。" },
    "fail_fix_video_integrity" => { en: "Try again with a different template or encoding option. If it keeps happening, the source video may be damaged.", zh: "请换个模板或编码方式重试；如果反复出现，原视频可能已经损坏。", ja: "別のテンプレートかエンコード方法で再試行してください。何度も起きる場合は、元の動画が破損している可能性があります。" },

    "fail_human_audio_failed" => { en: "The sound couldn't be exported correctly.", zh: "声音没能正确导出。", ja: "音声を正しく書き出せませんでした。" },
    "fail_fix_audio_failed" => { en: "Try another audio format or template, or turn off loudness levelling and try again.", zh: "请换一种音频格式或模板，或者关闭响度均衡后重试。", ja: "別の音声形式かテンプレートを選ぶか、ラウドネス調整をオフにして再試行してください。" },

    "fail_human_output_unwritable" => { en: "The output folder can't be written to.", zh: "无法写入输出文件夹。", ja: "出力先フォルダに書き込めません。" },
    "fail_fix_output_unwritable" => { en: "Choose another output folder, and make sure the disk has enough free space and isn't read-only.", zh: "请换一个输出文件夹，并确认磁盘空间足够、不是只读的。", ja: "別の出力先フォルダを選び、ディスクの空き容量が十分で、書き込み禁止になっていないか確認してください。" },

    "fail_human_output_publish_failed" => { en: "The finished file couldn't be saved to the output folder.", zh: "完成的文件没能保存到输出文件夹。", ja: "完成したファイルを出力先フォルダに保存できませんでした。" },
    "fail_fix_output_publish_failed" => { en: "The file may be open in another program or locked. Close it, or choose another output folder, then try again.", zh: "目标文件可能正被其他程序打开或占用，请先关闭它，或换一个输出文件夹后重试。", ja: "出力先のファイルが別のアプリで開かれているか、使用中の可能性があります。閉じるか、別の出力先フォルダを選んで再試行してください。" },

    "fail_human_subtitle_unsupported" => { en: "This subtitle can't be used with the chosen output format.", zh: "所选的输出格式不支持当前字幕。", ja: "選択した出力形式では、この字幕を使えません。" },
    "fail_fix_subtitle_unsupported" => { en: "Choose another subtitle file or template, or deselect this subtitle, then try again.", zh: "请换一个字幕文件或模板，或取消选择这条字幕后再试。", ja: "別の字幕ファイルかテンプレートを選ぶか、この字幕の選択を外してから再試行してください。" },

    "fail_human_no_audio" => { en: "This video has no sound, so there is nothing to extract.", zh: "这个视频没有声音，无法提取音频。", ja: "この動画には音声がないため、音声を書き出せません。" },
    "fail_fix_no_audio" => { en: "Choose a video that has sound, or pick a template that doesn't extract audio.", zh: "请选择带声音的视频，或换一个不需要提取音频的模板。", ja: "音声のある動画を選ぶか、音声を取り出さないテンプレートを選んでください。" },

    "fail_human_invalid_combination" => { en: "Some of these settings can't be used together.", zh: "这些设置不能同时使用。", ja: "これらの設定は同時に使えません。" },
    "fail_fix_invalid_combination" => { en: "Remux only and video stream copy handle whole files only. Clear the trim range, or turn off stream copy / switch back to re-encode, then try again.", zh: "仅换封装和仅复制视频流都只能处理完整文件；请清除剪辑区间，或关闭视频流直拷／切回重新编码后再试。", ja: "再封装のみと映像ストリームコピーは全体ファイル専用です。トリミング範囲を解除するか、ストリームコピーをオフ／再エンコードに戻してから再試行してください。" },

    "fail_human_encoder_failed" => { en: "Conversion failed while processing the video.", zh: "处理视频时转换失败。", ja: "動画の処理中に変換が失敗しました。" },
    "fail_fix_encoder_failed" => { en: "Try again with a different encoding option or template. The technical details below can help pinpoint the cause.", zh: "请换一种编码方式或模板重试；下方的技术细节有助于定位原因。", ja: "別のエンコード方法かテンプレートで再試行してください。下の技術的な詳細が原因の特定に役立ちます。" },

    "fail_human_unknown" => { en: "Something went wrong during conversion.", zh: "转换时出现了未知问题。", ja: "変換中に原因不明の問題が発生しました。" },
    "fail_fix_unknown" => { en: "Try again. If it still fails, copy the technical details and check the log.", zh: "请重试一次；如果仍然失败，可以复制技术细节并查看日志。", ja: "もう一度お試しください。それでも失敗する場合は、技術的な詳細をコピーしてログを確認してください。" },

    // ------------------------------------------------------------ error details
    "err_reason_label" => { en: "Reason", zh: "原因", ja: "原因" },
    "err_raw_label" => { en: "Actual error", zh: "实际错误", ja: "実際のエラー" },
    "btn_copy_raw" => { en: "Copy technical details", zh: "复制技术细节", ja: "技術的な詳細をコピー" },
    "btn_copied" => { en: "Copied", zh: "已复制", ja: "コピーしました" },

    // ------------------------------------------------------------ task UI additions
    "editing_banner_detail" => { en: "Task {n} · {kind} · {files} files · {name}", zh: "任务 {n} · {kind} · {files} 个文件 · {name}", ja: "タスク {n} · {kind} · {files} ファイル · {name}" },
    "tasks_checked_stats" => { en: "Selected {checked}/{total}", zh: "已选 {checked}/{total}", ja: "選択 {checked}/{total}" },
    "invert_selection" => { en: "Invert", zh: "反选", ja: "選択を反転" },
    "task_status_unchecked" => { en: "Not selected", zh: "未勾选", ja: "未選択" },
    "task_failed_count" => { en: "{n} failed", zh: "{n} 个失败", ja: "{n} 件失敗" },
    "task_chip_loudness" => { en: "Loudness", zh: "响度", ja: "ラウドネス" },
    "task_chip_trim" => { en: "Trim {n}", zh: "剪辑 {n}", ja: "トリミング {n}" },
    "task_chip_subs" => { en: "Subtitles {n}", zh: "字幕 {n}", ja: "字幕 {n}" },
    "editing_inputs_title" => { en: "Task snapshot · inputs", zh: "任务快照 · 输入文件", ja: "タスクスナップショット · 入力" },
    "editing_badge" => { en: "Editing", zh: "编辑中", ja: "編集中" },
    "task_enqueue_empty_hint" => { en: "Load files first", zh: "请先载入文件", ja: "先にファイルを追加してください" },
        "edit_switch_dirty" => { en: "Finish or cancel the current snapshot edit first.", zh: "请先更新或取消当前快照编辑。", ja: "先に現在のスナップショット編集を更新またはキャンセルしてください。" },
    "log_task_edit_started" => { en: "Editing task snapshot {n}", zh: "开始编辑任务 {n} 的快照", ja: "タスク {n} のスナップショット編集を開始" },
    "status_edit_cancelled" => { en: "Snapshot edit cancelled", zh: "已取消快照编辑", ja: "スナップショット編集をキャンセルしました" },
    "log_task_snapshot_updated" => { en: "Updated task snapshot {n}: {name}", zh: "已更新任务 {n} 的参数快照：{name}", ja: "タスク {n} のスナップショットを更新しました: {name}" },
    "status_task_updated" => { en: "Updated task {n} snapshot", zh: "已更新任务 {n} 的快照", ja: "タスク {n} のスナップショットを更新しました" },
    "log_task_enqueued" => { en: "Added task to queue: {name} ({n} files)", zh: "已加入任务队列：{name}（{n} 个文件）", ja: "タスクキューに追加: {name}（{n} ファイル）" },
    "status_task_enqueued" => { en: "Added to task queue · {n} task(s)", zh: "已加入任务队列 · 共 {n} 个任务", ja: "タスクキューに追加 · {n} 件" },
    "log_task_preflight_failed" => { en: "Task {name} could not start: {err}", zh: "任务 {name} 无法开始：{err}", ja: "タスク {name} を開始できません: {err}" },
    "draft_pending_title" => { en: "Draft files are not in the queue yet", zh: "草稿里的文件还没加入任务队列", ja: "下書きのファイルがまだキューに入っていません" },
    "draft_pending_body" => { en: "Click \u{201c}Add to Queue\u{201d} in the right sidebar first.", zh: "请先点击右栏底部的「加入到任务队列」。", ja: "先に右パネル下部の「タスクキューに追加」をクリックしてください。" },
    "draft_pending_short" => { en: "Draft files not added to the task queue", zh: "草稿文件尚未加入任务队列", ja: "下書きのファイルがまだキューに追加されていません" },
    "no_tasks_queued_title" => { en: "No tasks to run", zh: "没有可执行的任务", ja: "実行できるタスクがありません" },
    "no_tasks_queued_body" => { en: "Load files and add them to the task queue first.", zh: "请先载入文件并加入到任务队列。", ja: "先にファイルを追加してタスクキューに入れてください。" },
    "finish_edit_before_start" => { en: "Update or cancel the snapshot edit first", zh: "请先更新或取消快照编辑", ja: "先にスナップショット編集を更新するかキャンセルしてください" },
    "edit_locked_status" => { en: "Stop the current run before editing the queue", zh: "请先停止当前运行再编辑队列", ja: "キューを編集する前に実行を停止してください" },
    "task_progress_title" => { en: "Task {task}/{tasks} · {name} · files {done}/{total}", zh: "任务 {task}/{tasks} · {name} · 文件 {done}/{total}", ja: "タスク {task}/{tasks} · {name} · ファイル {done}/{total}" },
    "footer_tasks_summary" => { en: "{checked}/{total} tasks selected", zh: "已选 {checked}/{total} 个任务", ja: "{total} 件中 {checked} 件選択" },
    "draft_mode_tag" => { en: "New task draft", zh: "新任务草稿", ja: "新タスク下書き" },
    "task_snapshot_title" => { en: "Task snapshot · Task {n}", zh: "任务快照 · 任务 {n}", ja: "タスクスナップショット · タスク {n}" },
    "unsaved_changes" => { en: "Unsaved changes", zh: "有未保存的修改", ja: "保存されていない変更があります" },
    "discard_edit_title" => { en: "Discard unsaved snapshot changes?", zh: "放弃未保存的快照修改？", ja: "保存されていないスナップショットの変更を破棄しますか？" },
    "discard_edit_msg" => { en: "Your changes to this task snapshot will be lost.", zh: "你对这个任务快照的修改将不会保存。", ja: "このタスクスナップショットへの変更は保存されません。" },
    "discard_edit_confirm" => { en: "Discard changes", zh: "放弃修改", ja: "変更を破棄" },
    "discard_edit_keep" => { en: "Keep editing", zh: "继续编辑", ja: "編集を続ける" },
    "task_kind_convert_desc" => { en: "Re-encode into the selected format", zh: "重新编码成你选的格式", ja: "選択した形式に再エンコード" },
    "task_kind_remux_desc" => { en: "Copy streams into another container without re-encoding", zh: "不重新编码，只换封装", ja: "再エンコードせずコンテナだけ変更" },
    "task_kind_audio_only_desc" => { en: "Extract only the sound track", zh: "只提取声音", ja: "音声だけを書き出す" },
    "task_kind_video_only_desc" => { en: "Keep only the picture, drop audio", zh: "只保留画面，去掉声音", ja: "映像のみを残す" },
    "task_kind_separate_desc" => { en: "Save the video and a separate audio file", zh: "主成片和单独音轨分开保存", ja: "映像と音声を別々に保存" },
    "task_kind_merge_desc" => { en: "Join ordered clips into one video", zh: "把多段按顺序拼成一个成片", ja: "順番に結合して 1 本にする" },
    "menu_edit_snapshot" => { en: "Edit task snapshot", zh: "编辑任务快照", ja: "タスクスナップショットを編集" },
    "task_output_missing_title" => { en: "This task's output folder isn't available yet", zh: "这个任务的输出文件夹还不可用", ja: "このタスクの出力フォルダはまだ利用できません" },
    "task_output_missing_body" => { en: "The folder {path} doesn't exist yet. It will be created when the task runs.", zh: "文件夹 {path} 还不存在，任务开始处理时会自动创建。", ja: "フォルダ {path} はまだ存在しません。タスクの実行時に自動作成されます。" },
    "menu_move_front" => { en: "Move to top", zh: "移到最前", ja: "先頭へ移動" },
    "menu_move_back" => { en: "Move to bottom", zh: "移到最后", ja: "最後へ移動" },
    "menu_remove_task" => { en: "Remove task", zh: "移除任务", ja: "タスクを削除" },
    "clear_tasks" => { en: "Clear tasks", zh: "清空任务队列", ja: "タスクをクリア" },
    "parallel_short" => { en: "Concurrency", zh: "并发", ja: "同時実行" },
    "completed_group_stats" => { en: "{n} done", zh: "完成 {n} 个文件", ja: "{n} 件完了" },
    "completed_group_stats_failed" => { en: "{done} done · {failed} failed", zh: "完成 {done} · 失败 {failed}", ja: "完了 {done} · 失敗 {failed}" },
    "completed_tasks_stats" => { en: "Completed tasks · {n}", zh: "已完成任务 · {n}", ja: "完了したタスク · {n}" },
    "completed_tasks_stats_failed" => { en: "Completed tasks · {n} · {failed} failed", zh: "已完成任务 · {n} · 失败 {failed}", ja: "完了したタスク · {n} · 失敗 {failed}" },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task_model::{FailureReason, Lifecycle, TaskKind};

    #[test]
    fn i18n_covers_task_model_keys() {
        let mut keys: Vec<&'static str> = TaskKind::ALL.iter().map(|kind| kind.label_key()).collect();
        keys.extend([Lifecycle::Stopped, Lifecycle::Running, Lifecycle::Paused].map(Lifecycle::key));
        for reason in [
            FailureReason::FfmpegMissing,
            FailureReason::SourceMissing,
            FailureReason::EncoderUnavailable,
            FailureReason::VideoIntegrity,
            FailureReason::AudioFailed,
            FailureReason::OutputUnwritable,
            FailureReason::OutputPublishFailed,
            FailureReason::SubtitleUnsupported,
            FailureReason::NoAudioTrack,
            FailureReason::InvalidCombination,
            FailureReason::EncoderFailed,
            FailureReason::Unknown,
        ] {
            keys.push(reason.human_key());
            keys.push(reason.suggestion_key());
        }
        for key in keys {
            for lang in [Lang::En, Lang::Zh, Lang::Ja] {
                assert_ne!(tr(lang, key), "?", "{key} missing for {lang:?}");
            }
        }
    }

    #[test]
    fn i18n_covers_task_queue_ui_keys() {
        for key in [
            "task_template_title",
            "task_template_pick",
            "btn_start",
            "btn_pause",
            "btn_resume",
            "btn_add_to_queue",
            "btn_update_snapshot",
            "btn_cancel_edit",
            "step_1_pick_template",
            "step_2_add_files",
            "step_3_tune_params",
            "step_4_enqueue",
            "draft_section_title",
            "tasks_section_title",
            "collapse_section",
            "expand_section",
            "tasks_empty",
            "editing_banner",
            "edit_restart_warning",
            "task_locked_tip",
            "task_status_done",
            "task_more_files",
            "invert_selection",
            "task_sum_quality",
            "audio_quality_source",
            "task_sum_audio_quality",
            "task_sum_profile",
            "task_sum_resolution",
            "task_sum_resolution_source",
            "task_sum_name_keep",
            "task_sum_name_random",
            "menu_reveal",
            "show_output",
            "task_status_queued",
            "task_status_future",
            "task_status_interrupted",
            "task_status_failed",
            "task_status_partial",
            "err_reason_label",
            "err_raw_label",
            "btn_copy_raw",
            "btn_copied",
            "copy_video_label",
            "copy_video_card_title",
            "copy_video_card_micro",
            "tip_template_copy",
            "tip_copy_video",
            "copy_video_short",
            "footer_audio_format",
            "task_sum_copy_video",
            "task_sum_sidecar_format",
            "advanced_summary_copy",
            "advanced_summary_copy_loud",
            "log_start_copy_video",
            "log_copy_video_on",
            "log_copy_video_off",
            "log_copy_container_switched",
            "copy_video_blocked_title",
            "copy_video_blocked_body",
            "copy_video_auto_off_trim",
            "task_output_missing_title",
            "task_output_missing_body",
        ] {
            for lang in [Lang::En, Lang::Zh, Lang::Ja] {
                assert_ne!(tr(lang, key), "?", "{key} missing for {lang:?}");
            }
        }
    }
}