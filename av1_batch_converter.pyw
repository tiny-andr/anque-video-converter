#!/usr/bin/env python3
import os
import re
import sys
import json
import math
import ctypes
import shutil
import subprocess
import threading
import time
import uuid

# Workaround: tkinterdnd2 tries to import tkinter.tix, which was removed in Python 3.13
import tkinter
sys.modules["tkinter.tix"] = tkinter

import tkinter as tk
import tkinter.font as tkfont
from concurrent.futures import ThreadPoolExecutor, as_completed
from tkinter import ttk, filedialog, messagebox
from tkinterdnd2 import TkinterDnD, DND_FILES

try:
    import pywinstyles
except ImportError:
    pywinstyles = None

# Per-monitor DPI awareness: keeps text crisp on mixed 100% / 150% displays.
ENABLE_PER_MONITOR_DPI = True

# Every size below is a 96-DPI design unit. sc() and font_px() translate them into
# the pixels of the monitor the window is actually on (see apply_dpi_scaling).
DPI_REFERENCE = 96.0
# Wide enough for the bottom row (buttons + four settings) in every language.
WINDOW_SIZE = (1000, 650)
MIN_SIZE = (960, 450)
# Left padding before each setting group on the bottom configuration row.
SETTING_GAP = 15
ICON_SIZE = 26
PAD = 10
GAP = 5
FONT_BODY = ("Segoe UI", 9)
FONT_TITLE = ("Segoe UI", 14)
FONT_ICON = ("Segoe UI", 10)
FONT_MONO = ("Cascadia Mono", 9)

# Tk reads the scaling factor once, from the primary monitor, and never revisits it.
# Keeping our own copy lets both the text and the hand-written pixel literals follow
# the monitor the window is on.
_dpi_scale = 1.0

# Starting theme: "dark" | "light". The button in the top-right corner toggles it at runtime.
# Backdrop styles: "dark" / "light" (solid client area) | "mica" / "acrylic" | "normal"
# Note: tkinter paints an opaque client area, so Mica/Acrylic only reach the titlebar.
DEFAULT_THEME = "dark"


# --------------------------------------------------------------------- localization

APP_TITLE = "AV1 Batch Converter"
APP_VERSION = "1.0.2"

LANGUAGES = ["zh", "ja", "en"]
LANG_LABELS = {"zh": "中", "ja": "日", "en": "EN"}

STRINGS = {
    "en": {
        "add_folder": "Add Folder",
        "add_files": "Add Files",
        "load_list": "Load list.txt",
        "remove_selected": "Remove Selected",
        "clear_list": "Clear List",
        "start_conversion": "Start Conversion",
        "stop_conversion": "Stop",
        "max_concurrent": "Max concurrent:",
        "encoder": "Encoder:",
        "resolution": "Resolution:",
        "quality": "Quality:",
        "resolution_source": "Source",
        "resolution_2160p": "4K",
        "resolution_1080p": "1080P",
        "resolution_720p": "720P",
        "quality_high": "High",
        "quality_medium": "Medium",
        "quality_low": "Low",
        "log_title": "Log",
        "tip_drag": "Tip: Drag and drop files or folders here to add them",
        "tip_theme": "Switch theme",
        "tip_language": "Switch language",
        "tip_encoder": "Pick an acceleration device; grey means unavailable",
        "tip_resolution": "Output size: Source keeps the original; 4K / 1080P / 720P only scale down, never upscale",
        "tip_quality": "Quality preset: High keeps more detail, Low saves space; Medium is the original setting",
        "ready": "Ready",
        "not_running": "Not running",
        "stopping": "Stopping...",
        "stopped_by_user": "Stopped by user",
        "done": "Done",
        "processing": "Processing {done}/{total}",
        "status_added_folder": "Added {n} videos from folder",
        "status_added_files": "Added {n} files (total {total})",
        "status_added_drop": "Added {n} items from drop (total {total})",
        "status_loaded_files": "Loaded {n} files from {path}",
        "status_removed": "Removed {n} items (total {total})",
        "status_list_cleared": "List cleared",
        "status_loaded_cmdline": "Loaded {n} files from command line",
        "status_cannot_add": "Cannot add files while conversion is running",
        "status_nothing_selected": "Select a file first",
        "log_no_encoder": "No usable encoder found - none of the listed encoders could start.",
        "log_ffmpeg_bundled": "ffmpeg: bundled with the program",
        "log_ffmpeg_beside": "ffmpeg: beside the program ({path})",
        "log_ffmpeg_path": "ffmpeg: from PATH ({path})",
        "log_ffmpeg_missing_src": "ffmpeg: not found, neither bundled nor on PATH",
        "log_ffmpeg_version": "ffmpeg version: {ver}",
        "log_acceleration": "Acceleration: {label}",
        "log_available": "available",
        "log_unavailable": "unavailable",
        "log_encoder_codec": "  encoder    : {codec}",
        "log_quality_args": "  quality    : {args}",
        "log_resolution": "  resolution : {value}",
        "log_resolution_source": "Source (original size, no scaling)",
        "log_resolution_target": "{label} (max {w}x{h}, no upscaling) -> -vf {filter}",
        "log_common_args": "  common     : {args}",
        "log_encoder_switched": "Encoder switched to {label}",
        "log_quality_switched": "Quality switched to {label}",
        "log_resolution_switched": "Resolution switched to {label}",
        "log_start": "Start conversion: {total} files, max {n} concurrent, encoder {label}, quality {quality}, resolution {resolution}",
        "log_cpu_slow": "Note: CPU encoding (SVT-AV1) is far slower than a GPU encoder.",
        "log_queued": "Queued: {path}",
        "log_stop_requested": "Stop requested, skipping remaining submissions",
        "log_added_folder": "Added folder: {path} ({n} videos)",
        "log_added_files": "Added {n} files via file dialog",
        "log_dropped_folder": "Dropped folder: {path} ({n} videos)",
        "log_drop_complete": "Drop complete: {n} items added",
        "log_loaded_list": "Loaded list file: {path} ({n} entries)",
        "log_removed": "Removed {n} selected items",
        "log_initial_folder": "Initial folder argument: {path}",
        "log_done": "Done: {path}",
        "log_failed": "Failed: {path}",
        "log_ffmpeg_missing": "Could not run ffmpeg. Failed: {path}",
        "log_replace_failed": "Failed to replace original file {path}: {err}",
        "log_exception": "Exception: {path}\n{err}",
        "mb_no_files_title": "No files",
        "mb_no_files_msg": "Please add some video files first.",
        "mb_busy_title": "Busy",
        "mb_busy_msg": "Conversion already running.",
        "mb_no_encoder_title": "No encoder",
        "mb_no_encoder_msg": "No usable encoder was detected. Either ffmpeg is missing, or it cannot start any AV1 encoder on this machine.",
        "mb_stopped_title": "Stopped",
        "mb_stopped_msg": "Batch conversion stopped by user.",
        "mb_done_title": "Done",
        "mb_done_msg": "Batch conversion finished.",
        "mb_info_title": "Info",
        "mb_select_msg": "Please select one or more items to remove.",
        "mb_error_title": "Error",
        "mb_load_failed": "Failed to load list:\n{err}",
        "fd_select_folder": "Select folder containing videos",
        "fd_select_videos": "Select video files",
        "fd_video_files": "Video files",
        "fd_all_files": "All files",
        "fd_text_files": "Text files",
        "fd_select_list": "Select list.txt",
        "output_dir": "Output folder:",
        "output_dir_choose": "Choose...",
        "output_dir_clear": "Default",
        "tip_output_dir": "Converted videos are written here. Change it if you like.",
        "tip_output_clear": "Reset to the default output folder",
        "list_stats": "{n} files - {size}",
        "list_summary": "{done}/{total} finished",
        "list_pending": "queued",
        "list_running": "{pct}  {eta} left",
        "list_done": "done - {path}",
        "list_failed": "failed",
        "status_waiting": "Waiting for a free slot - {n} running",
        "status_eta": "{pct} - {eta} left",
        "status_eta_unknown": "working - measuring speed...",
        "log_output_dir": "Output folder: {path}",
        "log_output_overwrites": "WARNING: the output folder is the source folder - converted files land next to their originals.",
        "log_output_planned": "Will write: {src} -> {dst}",
        "log_eta_note": "Time left is a rough estimate and can jump, especially on the first file.",
        "log_canceled": "Canceled: {path}",
        "log_missing_source": "Source file is gone, skipped: {path}",
        "log_output_unavailable": "Output folder is missing or cannot be created: {path}",
        "mb_close_busy_title": "Conversion running",
        "mb_close_busy_msg": "A batch is still running. Stop it and quit?",
        "mb_missing_source_title": "Some files are missing",
        "mb_missing_source_msg": "{n} added files no longer exist and were removed from the list.",
        "mb_output_failed_title": "Output folder problem",
        "mb_output_failed_msg": "Cannot write to the output folder:\n{path}\n\nChoose another folder and try again.",
        "fd_select_output": "Select the output folder",
        "menu_remove": "Remove from list",
        "menu_clear": "Clear list",
        "menu_reveal": "Show in folder",
        "menu_copy": "Copy path",
        "menu_open_output": "Open output folder",
    },
    "zh": {
        "add_folder": "添加文件夹",
        "add_files": "添加文件",
        "load_list": "载入 list.txt",
        "remove_selected": "移除选中",
        "clear_list": "清空列表",
        "start_conversion": "开始转换",
        "stop_conversion": "停止",
        "max_concurrent": "最大并发:",
        "encoder": "编码器:",
        "resolution": "分辨率:",
        "quality": "质量:",
        "resolution_source": "跟随源文件",
        "resolution_2160p": "4K",
        "resolution_1080p": "1080P",
        "resolution_720p": "720P",
        "quality_high": "高",
        "quality_medium": "中",
        "quality_low": "低",
        "log_title": "日志",
        "tip_drag": "提示：把文件或文件夹拖到这里添加",
        "tip_theme": "切换主题",
        "tip_language": "切换语言",
        "tip_encoder": "选择加速编码设备，灰色表示不可用",
        "tip_resolution": "输出分辨率：跟随源文件保持原尺寸；4K / 1080P / 720P 只缩小，不放大",
        "tip_quality": "质量档位：高保留更多细节，低更省空间；中为原来的档位",
        "ready": "就绪",
        "not_running": "未运行",
        "stopping": "正在停止...",
        "stopped_by_user": "已被用户停止",
        "done": "完成",
        "processing": "处理中 {done}/{total}",
        "status_added_folder": "已从文件夹添加 {n} 个视频",
        "status_added_files": "已添加 {n} 个文件（共 {total}）",
        "status_added_drop": "已从拖放添加 {n} 项（共 {total}）",
        "status_loaded_files": "已从 {path} 载入 {n} 个文件",
        "status_removed": "已移除 {n} 项（共 {total}）",
        "status_list_cleared": "列表已清空",
        "status_loaded_cmdline": "已从命令行载入 {n} 个文件",
        "status_cannot_add": "转换中无法添加文件",
        "status_nothing_selected": "请先选中一个文件",
        "log_no_encoder": "未找到可用的编码器 —— 列表里的编码器都无法启动。",
        "log_ffmpeg_bundled": "ffmpeg：随程序自带",
        "log_ffmpeg_beside": "ffmpeg：与程序同目录（{path}）",
        "log_ffmpeg_path": "ffmpeg：来自 PATH（{path}）",
        "log_ffmpeg_missing_src": "ffmpeg：未找到，自带和 PATH 里都没有",
        "log_ffmpeg_version": "ffmpeg 版本：{ver}",
        "log_acceleration": "加速设备: {label}",
        "log_available": "可用",
        "log_unavailable": "不可用",
        "log_encoder_codec": "  编码器    : {codec}",
        "log_quality_args": "  质量参数  : {args}",
        "log_resolution": "  分辨率    : {value}",
        "log_resolution_source": "跟随源文件（保持原尺寸，不缩放）",
        "log_resolution_target": "{label}（上限 {w}x{h}，不放大）→ -vf {filter}",
        "log_common_args": "  公共参数  : {args}",
        "log_encoder_switched": "已切换编码器为 {label}",
        "log_quality_switched": "质量档位切换为 {label}",
        "log_resolution_switched": "分辨率切换为 {label}",
        "log_start": "开始转换：{total} 个文件，最大并发 {n}，编码器 {label}，质量 {quality}，分辨率 {resolution}",
        "log_cpu_slow": "注意：CPU 编码（SVT-AV1）比 GPU 慢得多，请耐心等待。",
        "log_queued": "已排队: {path}",
        "log_stop_requested": "已请求停止，跳过剩余任务",
        "log_added_folder": "已添加文件夹: {path}（{n} 个视频）",
        "log_added_files": "已通过文件对话框添加 {n} 个文件",
        "log_dropped_folder": "拖入文件夹: {path}（{n} 个视频）",
        "log_drop_complete": "拖放完成：新增 {n} 项",
        "log_loaded_list": "已载入列表文件: {path}（{n} 条）",
        "log_removed": "已移除 {n} 个选中项",
        "log_initial_folder": "命令行文件夹参数: {path}",
        "log_done": "完成: {path}",
        "log_failed": "失败: {path}",
        "log_ffmpeg_missing": "无法运行 ffmpeg。失败: {path}",
        "log_replace_failed": "替换原文件失败 {path}: {err}",
        "log_exception": "异常: {path}\n{err}",
        "mb_no_files_title": "没有文件",
        "mb_no_files_msg": "请先添加要转换的视频文件。",
        "mb_busy_title": "忙碌中",
        "mb_busy_msg": "转换已在运行。",
        "mb_no_encoder_title": "没有可用的编码器",
        "mb_no_encoder_msg": "未检测到可用的编码器。可能是找不到 ffmpeg，或者这台机器上没有任何 AV1 编码器能启动。",
        "mb_stopped_title": "已停止",
        "mb_stopped_msg": "批量转换已被用户停止。",
        "mb_done_title": "完成",
        "mb_done_msg": "批量转换已完成。",
        "mb_info_title": "提示",
        "mb_select_msg": "请先选中要移除的项目。",
        "mb_error_title": "错误",
        "mb_load_failed": "载入列表失败:\n{err}",
        "fd_select_folder": "选择包含视频的文件夹",
        "fd_select_videos": "选择视频文件",
        "fd_video_files": "视频文件",
        "fd_all_files": "所有文件",
        "fd_text_files": "文本文件",
        "fd_select_list": "选择 list.txt",
        "output_dir": "输出目录:",
        "output_dir_choose": "选择...",
        "output_dir_clear": "默认",
        "tip_output_dir": "转换后的视频写到这里，可以改",
        "tip_output_clear": "恢复默认输出目录",
        "list_stats": "{n} 个文件 · {size}",
        "list_summary": "已完成 {done}/{total}",
        "list_pending": "排队中",
        "list_running": "{pct} · 还要 {eta}",
        "list_done": "完成 · {path}",
        "list_failed": "失败",
        "status_waiting": "等待空闲槽位 —— 正在跑 {n} 个",
        "status_eta": "{pct} · 还要 {eta}",
        "status_eta_unknown": "转换中 —— 正在测速...",
        "log_output_dir": "输出目录: {path}",
        "log_output_overwrites": "注意：输出目录就是源文件所在目录，转换结果会和原文件放在一起。",
        "log_output_planned": "将写入: {src} -> {dst}",
        "log_eta_note": "剩余时间只是粗略估计，会跳来跳去，第一个文件尤其不准。",
        "log_canceled": "已取消: {path}",
        "log_missing_source": "源文件已不存在，跳过: {path}",
        "log_output_unavailable": "输出目录不存在且无法创建: {path}",
        "mb_close_busy_title": "转换进行中",
        "mb_close_busy_msg": "批量转换还没结束，要停止转换并退出吗？",
        "mb_missing_source_title": "部分文件不存在",
        "mb_missing_source_msg": "有 {n} 个已添加的文件已不存在，已从列表中移除。",
        "mb_output_failed_title": "输出目录有问题",
        "mb_output_failed_msg": "无法写入这个输出目录：\n{path}\n\n请换一个目录再试。",
        "fd_select_output": "选择输出目录",
        "menu_remove": "从列表移除",
        "menu_clear": "清空列表",
        "menu_reveal": "打开所在文件夹",
        "menu_copy": "复制路径",
        "menu_open_output": "打开输出文件夹",
    },
    "ja": {
        "add_folder": "フォルダを追加",
        "add_files": "ファイルを追加",
        "load_list": "list.txt を読み込む",
        "remove_selected": "選択を削除",
        "clear_list": "リストをクリア",
        "start_conversion": "変換開始",
        "stop_conversion": "停止",
        "max_concurrent": "最大同時実行数:",
        "encoder": "エンコーダー:",
        "resolution": "解像度:",
        "quality": "画質:",
        "resolution_source": "元の解像度",
        "resolution_2160p": "4K",
        "resolution_1080p": "1080P",
        "resolution_720p": "720P",
        "quality_high": "高",
        "quality_medium": "中",
        "quality_low": "低",
        "log_title": "ログ",
        "tip_drag": "ヒント: ファイルやフォルダをここにドラッグして追加",
        "tip_theme": "テーマを切り替え",
        "tip_language": "言語を切り替え",
        "tip_encoder": "加速デバイスを選択（グレーは使用不可）",
        "tip_resolution": "出力解像度: 元の解像度はそのまま、4K / 1080P / 720P は縮小のみで拡大しません",
        "tip_quality": "画質プリセット: 高いほど高画質、低いほど省容量。中は元の設定です",
        "ready": "準備完了",
        "not_running": "実行中ではありません",
        "stopping": "停止しています...",
        "stopped_by_user": "ユーザーにより停止",
        "done": "完了",
        "processing": "処理中 {done}/{total}",
        "status_added_folder": "フォルダから {n} 件の動画を追加しました",
        "status_added_files": "{n} 件追加しました（合計 {total}）",
        "status_added_drop": "ドロップから {n} 件追加しました（合計 {total}）",
        "status_loaded_files": "{path} から {n} 件読み込みました",
        "status_removed": "{n} 件削除しました（合計 {total}）",
        "status_list_cleared": "リストをクリアしました",
        "status_loaded_cmdline": "コマンドラインから {n} 件読み込みました",
        "status_cannot_add": "変換中はファイルを追加できません",
        "status_nothing_selected": "先にファイルを選択してください",
        "log_no_encoder": "使用可能なエンコーダーが見つかりません - 一覧のエンコーダーはどれも起動できませんでした。",
        "log_ffmpeg_bundled": "ffmpeg: 同梱",
        "log_ffmpeg_beside": "ffmpeg: プログラムと同じ場所（{path}）",
        "log_ffmpeg_path": "ffmpeg: PATH から（{path}）",
        "log_ffmpeg_missing_src": "ffmpeg: 見つかりません（同梱・PATH ともになし）",
        "log_ffmpeg_version": "ffmpeg バージョン: {ver}",
        "log_acceleration": "加速デバイス: {label}",
        "log_available": "使用可能",
        "log_unavailable": "使用不可",
        "log_encoder_codec": "  エンコーダー  : {codec}",
        "log_quality_args": "  品質パラメータ: {args}",
        "log_resolution": "  解像度        : {value}",
        "log_resolution_source": "元の解像度（そのまま、拡縮なし）",
        "log_resolution_target": "{label}（最大 {w}x{h}、拡大なし）→ -vf {filter}",
        "log_common_args": "  共通パラメータ: {args}",
        "log_encoder_switched": "エンコーダーを {label} に切り替えました",
        "log_quality_switched": "画質を {label} に切り替えました",
        "log_resolution_switched": "解像度を {label} に切り替えました",
        "log_start": "変換開始: {total} ファイル、最大同時実行 {n}、エンコーダー {label}、画質 {quality}、解像度 {resolution}",
        "log_cpu_slow": "注意: CPU エンコード（SVT-AV1）は GPU よりはるかに遅いです。",
        "log_queued": "キューに追加: {path}",
        "log_stop_requested": "停止が要求されました。残りのタスクをスキップします",
        "log_added_folder": "フォルダを追加: {path}（{n} 件の動画）",
        "log_added_files": "ファイルダイアログから {n} 件追加しました",
        "log_dropped_folder": "ドロップされたフォルダ: {path}（{n} 件の動画）",
        "log_drop_complete": "ドロップ完了: {n} 件追加",
        "log_loaded_list": "リストファイルを読み込みました: {path}（{n} 件）",
        "log_removed": "選択した {n} 件を削除しました",
        "log_initial_folder": "コマンドラインのフォルダ引数: {path}",
        "log_done": "完了: {path}",
        "log_failed": "失敗: {path}",
        "log_ffmpeg_missing": "ffmpeg を実行できませんでした。失敗: {path}",
        "log_replace_failed": "元のファイルの置換に失敗しました {path}: {err}",
        "log_exception": "例外: {path}\n{err}",
        "mb_no_files_title": "ファイルがありません",
        "mb_no_files_msg": "先に変換する動画ファイルを追加してください。",
        "mb_busy_title": "実行中",
        "mb_busy_msg": "変換はすでに実行中です。",
        "mb_no_encoder_title": "使用可能なエンコーダーがありません",
        "mb_no_encoder_msg": "使用可能なエンコーダーが検出されませんでした。ffmpeg が見つからないか、この環境で AV1 エンコーダーを起動できない可能性があります。",
        "mb_stopped_title": "停止しました",
        "mb_stopped_msg": "バッチ変換はユーザーにより停止されました。",
        "mb_done_title": "完了",
        "mb_done_msg": "バッチ変換が完了しました。",
        "mb_info_title": "情報",
        "mb_select_msg": "削除する項目を選択してください。",
        "mb_error_title": "エラー",
        "mb_load_failed": "リストの読み込みに失敗しました:\n{err}",
        "fd_select_folder": "動画を含むフォルダを選択",
        "fd_select_videos": "動画ファイルを選択",
        "fd_video_files": "動画ファイル",
        "fd_all_files": "すべてのファイル",
        "fd_text_files": "テキストファイル",
        "fd_select_list": "list.txt を選択",
        "output_dir": "出力先フォルダ:",
        "output_dir_choose": "選択...",
        "output_dir_clear": "既定",
        "tip_output_dir": "変換後の動画はここに書き出されます。変更できます。",
        "tip_output_clear": "既定の出力先に戻す",
        "list_stats": "{n} ファイル · {size}",
        "list_summary": "完了 {done}/{total}",
        "list_pending": "待機中",
        "list_running": "{pct} · 残り {eta}",
        "list_done": "完了 · {path}",
        "list_failed": "失敗",
        "status_waiting": "空きを待っています - {n} 件実行中",
        "status_eta": "{pct} · 残り {eta}",
        "status_eta_unknown": "変換中 - 速度を計測しています...",
        "log_output_dir": "出力先フォルダ: {path}",
        "log_output_overwrites": "注意: 出力先が元ファイルと同じフォルダです。変換結果は元ファイルの隣に保存されます。",
        "log_output_planned": "書き出し: {src} -> {dst}",
        "log_eta_note": "残り時間はおおよその目安で、変動します。特に最初のファイルでは不正確です。",
        "log_canceled": "キャンセル: {path}",
        "log_missing_source": "元ファイルが見つかりません。スキップ: {path}",
        "log_output_unavailable": "出力先フォルダが存在せず、作成できません: {path}",
        "mb_close_busy_title": "変換中です",
        "mb_close_busy_msg": "バッチ変換がまだ実行中です。停止して終了しますか？",
        "mb_missing_source_title": "一部のファイルが見つかりません",
        "mb_missing_source_msg": "{n} 件のファイルが存在しないため、リストから削除しました。",
        "mb_output_failed_title": "出力先の問題",
        "mb_output_failed_msg": "この出力先に書き込めません:\n{path}\n\n別のフォルダを選んでください。",
        "fd_select_output": "出力先フォルダを選択",
        "menu_remove": "リストから削除",
        "menu_clear": "リストをクリア",
        "menu_reveal": "フォルダを開く",
        "menu_copy": "パスをコピー",
        "menu_open_output": "出力先フォルダを開く",
    },
}


def system_language():
    """Windows UI language mapped to a supported language, English otherwise."""
    try:
        langid = ctypes.windll.kernel32.GetUserDefaultUILanguage()
    except Exception:
        return "en"
    primary = langid & 0x03FF
    if primary == 0x04:
        return "zh"
    if primary == 0x11:
        return "ja"
    return "en"


# Acceleration backends, in preference order - the first available one is picked at
# startup. Availability is probed by actually running the encoder once, because
# "has an Intel iGPU" does not mean "can encode AV1" (only Arc / Meteor Lake+ can),
# and a missing AMD runtime DLL looks exactly like "no AMD card".
#
# "args" is the medium quality tier - the original single setting, unchanged.
# "quality_args" carries the high / low tiers. Only the quality knob moves between
# tiers (CQ / QP / global_quality or CRF); speed presets stay put so a tier changes
# how much detail is kept, not how long the encode takes. Each step is 6 points on
# the encoder's own scale: high is ~2x the bitrate budget of medium, low ~half.
# The scales are NOT interchangeable across encoders - NVENC/AMF/QSV are tuned to
# stay close to each other, while the CPU encoders use CRF 24 / 30 / 36.
ENCODER_BACKENDS = [
    {
        "key": "nvidia",
        "label": "NVIDIA GPU (NVENC)",
        "codec": "av1_nvenc",
        "args": ["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"],
        "quality_args": {
            "high": ["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
            "low": ["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"],
        },
    },
    {
        "key": "amd",
        "label": "AMD GPU (AMF)",
        "codec": "av1_amf",
        "args": ["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
        "quality_args": {
            "high": ["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
            "low": ["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34"],
        },
    },
    {
        "key": "intel",
        "label": "Intel iGPU (QSV)",
        "codec": "av1_qsv",
        "args": ["-preset", "7", "-global_quality", "28"],
        "quality_args": {
            "high": ["-preset", "7", "-global_quality", "22"],
            "low": ["-preset", "7", "-global_quality", "34"],
        },
    },
    {
        "key": "cpu",
        "label": "CPU (SVT-AV1)",
        "codec": "libsvtav1",
        "args": ["-preset", "6", "-crf", "30"],
        "quality_args": {
            "high": ["-preset", "6", "-crf", "24"],
            "low": ["-preset", "6", "-crf", "36"],
        },
    },
    {
        # Second CPU option. The ffmpeg build shipped inside this exe is gyan.dev's
        # "essentials" variant, which carries every hardware AV1 encoder but not
        # libsvtav1; it does carry libaom-av1. Listing both means the bundled build
        # still has a working CPU path, while anyone running against a full ffmpeg
        # keeps getting SVT-AV1 because it is probed first.
        "key": "cpu_aom",
        "label": "CPU (libaom AV1)",
        "codec": "libaom-av1",
        "args": ["-cpu-used", "6", "-crf", "30"],
        "quality_args": {
            "high": ["-cpu-used", "6", "-crf", "24"],
            "low": ["-cpu-used", "6", "-crf", "36"],
        },
    },
]

BACKENDS_BY_KEY = {backend["key"]: backend for backend in ENCODER_BACKENDS}

# Quality tiers, shown in this order. "medium" is the original hard-coded setting,
# so an existing install keeps its behaviour until the user picks something else.
QUALITY_PRESETS = (
    {"key": "high", "label_key": "quality_high"},
    {"key": "medium", "label_key": "quality_medium"},
    {"key": "low", "label_key": "quality_low"},
)
QUALITY_BY_KEY = {preset["key"]: preset for preset in QUALITY_PRESETS}
DEFAULT_QUALITY = "medium"

# Output resolution is configured separately from quality. "source" adds no filter
# at all (bit-for-bit same ffmpeg arguments as before). The others are upper bounds:
# the frame is fitted inside the box, aspect ratio is preserved, dimensions stay
# even for yuv420p, and a source smaller than the box is left at its own size.
RESOLUTION_PRESETS = (
    {"key": "source", "label_key": "resolution_source", "size": None},
    {"key": "2160p", "label_key": "resolution_2160p", "size": (3840, 2160)},
    {"key": "1080p", "label_key": "resolution_1080p", "size": (1920, 1080)},
    {"key": "720p", "label_key": "resolution_720p", "size": (1280, 720)},
)
RESOLUTION_BY_KEY = {preset["key"]: preset for preset in RESOLUTION_PRESETS}
DEFAULT_RESOLUTION = "source"

# Appended after the per-backend encoder arguments.
COMMON_ARGS = ["-g", "240", "-movflags", "+faststart", "-c:a", "aac", "-b:a", "128k"]

# Two synthetic frames are enough to tell whether a hardware encoder can initialize.
# Measured well under half a second per backend on this machine.
PROBE_INPUT = ["-f", "lavfi", "-i", "testsrc2=s=256x256:r=30", "-frames:v", "2"]
PROBE_TIMEOUT = 20


# --------------------------------------------------------------------- ffmpeg

def _program_dir():
    """Folder the program lives in.

    A onefile build unpacks itself into a temp folder, so anything that should
    sit next to the program has to be resolved from the exe's own directory.
    """
    if getattr(sys, "frozen", False):
        return os.path.dirname(os.path.abspath(sys.executable))
    return os.path.dirname(os.path.abspath(__file__))


def _ffmpeg_candidates():
    program = _program_dir()
    # 1. Dropped in beside the program by the user: an explicit override.
    yield os.path.join(program, "ffmpeg", "ffmpeg.exe"), "beside"
    # 2. Packed into the exe and unpacked to the temp folder for this run.
    bundle = getattr(sys, "_MEIPASS", None)
    if bundle:
        yield os.path.join(bundle, "ffmpeg", "ffmpeg.exe"), "bundled"
    # 3. The source tree layout, so running the .pyw directly uses the same build.
    yield os.path.join(program, "vendor", "ffmpeg", "ffmpeg.exe"), "vendor"


def resolve_ffmpeg():
    """Return (command, source).

    source is "beside", "bundled", "vendor", "path" or "missing". Bundled copies
    win over PATH deliberately: a stale or broken ffmpeg on PATH would otherwise
    shadow a known-good one that ships with the program.
    """
    for path, source in _ffmpeg_candidates():
        if os.path.isfile(path):
            return path, source
    found = shutil.which("ffmpeg")
    if found:
        return found, "path"
    return "ffmpeg", "missing"


FFMPEG_CMD, FFMPEG_SOURCE = resolve_ffmpeg()


def ffmpeg_version():
    """First line of `ffmpeg -version`, or "" when it cannot be run."""
    try:
        result = subprocess.run(
            [FFMPEG_CMD, "-hide_banner", "-version"],
            capture_output=True, text=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            timeout=15,
        )
    except (OSError, subprocess.SubprocessError):
        return ""
    return result.stdout.splitlines()[0].strip() if result.stdout else ""


def probe_backend(backend):
    """True if the encoder really initializes here (device present and codec supported)."""
    cmd = [
        FFMPEG_CMD, "-hide_banner", "-loglevel", "error",
        *PROBE_INPUT,
        "-c:v", backend["codec"], *backend["args"],
        "-f", "null", "-",
    ]
    try:
        result = subprocess.run(
            cmd, capture_output=True, text=True,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            timeout=PROBE_TIMEOUT,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return result.returncode == 0


def detect_backends():
    """Probe every backend and return {key: usable}."""
    return {backend["key"]: probe_backend(backend) for backend in ENCODER_BACKENDS}


def quality_args(backend, quality_key=DEFAULT_QUALITY):
    """Encoder arguments for one quality tier; unknown keys fall back to medium."""
    if quality_key != DEFAULT_QUALITY:
        tier = (backend.get("quality_args") or {}).get(quality_key)
        if tier:
            return list(tier)
    return list(backend["args"])


def scale_filter(resolution_key=DEFAULT_RESOLUTION):
    """The -vf scale filter for a resolution preset, or None to keep the source."""
    preset = RESOLUTION_BY_KEY.get(resolution_key) or RESOLUTION_BY_KEY[DEFAULT_RESOLUTION]
    size = preset["size"]
    if not size:
        return None
    width, height = size
    # min(iw, W) / min(ih, H) caps the box at both the target and the source, so the
    # filter can only shrink. decrease then fits the frame inside that box without
    # distorting it; force_divisible_by=2 keeps width and height even for yuv420p.
    return ("scale=w='min(%d,iw)':h='min(%d,ih)':"
            "force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos"
            % (width, height))


def build_ffmpeg_args(backend_key, quality_key=DEFAULT_QUALITY,
                      resolution_key=DEFAULT_RESOLUTION):
    """Full encoder argument list for the given backend, quality tier and resolution."""
    backend = BACKENDS_BY_KEY.get(backend_key) or BACKENDS_BY_KEY["nvidia"]
    args = ["-c:v", backend["codec"], *quality_args(backend, quality_key)]
    vf = scale_filter(resolution_key)
    if vf:
        args += ["-vf", vf]
    return [*args, *COMMON_ARGS]

VIDEO_EXTS = {".mp4", ".mov", ".mkv", ".avi", ".wmv", ".flv", ".webm", ".m4v", ".mts", ".m2ts"}

# Text colour for a state the user has to fix (missing or unusable output folder).
OUTPUT_MISSING_COLOUR = "#e81123"

OUTPUT_EXT = ".mp4"
# Partially written encodes always land on a temp name; only a finished file is ever
# moved to its final name, so an interrupted batch cannot leave a broken video behind.
PART_SUFFIX = ".av1part"

# Windows 11 dark palette, tuned to sit on top of the Mica base layer.
DARK = {
    "bg": "#202020",
    "surface": "#2b2b2b",
    "surface_hi": "#333333",
    "sunken": "#1a1a1a",
    "border": "#3d3d3d",
    "text": "#f3f3f3",
    "text_dim": "#a6a6a6",
    "accent_fallback": "#0078d4",
    "pressed": "#3f3f3f",
    "active_border": "#4a4a4a",
    "disabled_bg": "#252525",
    "disabled_fg": "#6b6b6b",
}

# Windows 11 light palette.
LIGHT = {
    "bg": "#f3f3f3",
    "surface": "#ffffff",
    "surface_hi": "#ebebeb",
    "sunken": "#ffffff",
    "border": "#d1d1d1",
    "text": "#1b1b1b",
    "text_dim": "#616161",
    "accent_fallback": "#0078d4",
    "pressed": "#d6d6d6",
    "active_border": "#b8b8b8",
    "disabled_bg": "#e6e6e6",
    "disabled_fg": "#a0a0a0",
}

PALETTES = {"dark": DARK, "light": LIGHT}


def _accent_color():
    """Read the system accent color, fall back to Fluent blue."""
    if pywinstyles is None:
        return DARK["accent_fallback"]
    try:
        color = pywinstyles.get_accent_color()
        if re.fullmatch(r"#[0-9a-fA-F]{6}", color):
            return color
    except Exception:
        pass
    return DARK["accent_fallback"]


def _enable_dpi_awareness():
    """Make the process per-monitor DPI aware, as early as possible.

    PerMonitorV2 (-4) is the only mode where a window gets its own DPI and keeps
    getting told when it moves between monitors; SetProcessDpiAwareness(2) is the
    older per-monitor mode, and SetProcessDPIAware() the system-aware fallback.
    Without any of them Windows bitmap-stretches the window on a 4K screen, which
    is the classic "everything is tiny" look.
    """
    if not ENABLE_PER_MONITOR_DPI or os.name != "nt":
        return
    try:
        if ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
            return
    except Exception:
        pass
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except Exception:
        try:
            ctypes.windll.user32.SetProcessDPIAware()
        except Exception:
            pass


def dpi_scale():
    """Current monitor scale, 1.0 being the 96-DPI reference."""
    return _dpi_scale


def sc(px):
    """A 96-DPI design pixel expressed in the current monitor's pixels."""
    return int(round(px * _dpi_scale))


def font_px(spec, weight=None):
    """
    A (family, points) design font as an explicitly pixel-sized font tuple.

    Tk converts a point size to pixels when the font is first created and then
    caches the result, so changing 'tk scaling' afterwards does nothing to fonts
    that already exist. Sizing in pixels (Tk reads a negative size as pixels) keeps
    the conversion in our hands, which is what makes a rescale re-appliable.
    """
    family, points = spec[0], spec[1]
    size = -max(6, int(round(points * DPI_REFERENCE / 72.0 * _dpi_scale)))
    return (family, size, weight) if weight else (family, size)


def _window_dpi(root=None):
    """DPI of the monitor the window is on, or of the system default."""
    if os.name != "nt":
        return DPI_REFERENCE
    user32 = ctypes.windll.user32
    if root is not None:
        try:
            parent = user32.GetParent(root.winfo_id())
        except Exception:
            parent = 0
        for hwnd in (parent, root.winfo_id()):
            if not hwnd:
                continue
            try:
                dpi = user32.GetDpiForWindow(hwnd)
            except Exception:
                dpi = 0
            if dpi:
                return float(dpi)
    try:
        return float(user32.GetDpiForSystem())
    except Exception:
        return DPI_REFERENCE


def apply_dpi_scaling(root=None, dpi=None):
    """
    Point the text scaling and every sc() literal at the window's monitor.

    Tk resolves its scaling factor once, from the primary monitor, so on a mixed
    100% / 150% desktop the window keeps 100% metrics even after it is dragged onto
    the 4K screen - which is exactly what made the text look tiny there. The factor
    is cached in _dpi_scale so sc() and font_px() follow the same monitor.
    """
    global _dpi_scale
    dpi = float(dpi) if dpi else _window_dpi(root)
    _dpi_scale = dpi / DPI_REFERENCE
    if root is not None:
        try:
            root.tk.call("tk", "scaling", dpi / 72.0)
        except Exception:
            pass
    return dpi


def apply_window_theme(root, mode=DEFAULT_THEME):
    """Apply the Windows 11 dark or light look. Returns the resolved palette."""
    mode = mode if mode in PALETTES else DEFAULT_THEME
    theme = dict(PALETTES[mode])
    theme["mode"] = mode
    theme["accent"] = _accent_color()
    theme["select_fg"] = "#ffffff" if mode == "dark" else "#ffffff"

    if pywinstyles is not None:
        for style in (mode, "dark" if mode == "dark" else "light"):
            try:
                pywinstyles.apply_style(root, style)
                break
            except Exception:
                continue

    root.configure(bg=theme["bg"])

    for name in ("TkDefaultFont", "TkTextFont"):
        try:
            tkfont.nametofont(name).configure(family=FONT_BODY[0], size=font_px(FONT_BODY)[1])
        except Exception:
            pass
    try:
        tkfont.nametofont("TkFixedFont").configure(family=FONT_MONO[0],
                                                   size=font_px(FONT_MONO)[1])
    except Exception:
        pass

    st = ttk.Style()
    try:
        st.theme_use("clam")
    except Exception:
        pass

    st.configure(
        ".",
        background=theme["bg"],
        foreground=theme["text"],
        fieldbackground=theme["surface"],
        troughcolor=theme["surface"],
        bordercolor=theme["border"],
        lightcolor=theme["surface"],
        darkcolor=theme["surface"],
        selectbackground=theme["accent"],
        selectforeground="#ffffff",
        font=font_px(FONT_BODY),
    )
    st.configure("TFrame", background=theme["bg"])
    st.configure("TLabel", background=theme["bg"], foreground=theme["text"])
    st.configure("TLabelframe", background=theme["bg"], bordercolor=theme["border"],
                 relief="solid", borderwidth=1)
    st.configure("TLabelframe.Label", background=theme["bg"], foreground=theme["text"])

    st.configure("TButton", background=theme["surface"], foreground=theme["text"],
                 bordercolor=theme["border"], lightcolor=theme["surface"],
                 darkcolor=theme["surface"], padding=(sc(10), sc(5)), relief="flat",
                 focuscolor=theme["bg"])
    st.map("TButton",
           background=[("disabled", theme["disabled_bg"]), ("pressed", theme["pressed"]),
                       ("active", theme["surface_hi"])],
           bordercolor=[("focus", theme["accent"]), ("active", theme["active_border"])],
           foreground=[("disabled", theme["disabled_fg"])])

    st.configure("TProgressbar", background=theme["accent"], troughcolor=theme["surface"],
                 bordercolor=theme["surface"], lightcolor=theme["accent"],
                 darkcolor=theme["accent"], thickness=sc(6))
    st.configure("TSpinbox", fieldbackground=theme["surface"], background=theme["surface"],
                 foreground=theme["text"], arrowcolor=theme["text"],
                 bordercolor=theme["border"], relief="flat", padding=(sc(4), sc(3)))
    st.map("TSpinbox",
           bordercolor=[("focus", theme["accent"])],
           arrowcolor=[("disabled", theme["disabled_fg"])])
    # A readonly Combobox paints its text on the field background, so both have to be
    # themed - clam's default is a white field, which makes light text invisible.
    st.configure("TCombobox", fieldbackground=theme["surface"], background=theme["surface"],
                 foreground=theme["text"], arrowcolor=theme["text"],
                 bordercolor=theme["border"], lightcolor=theme["surface"],
                 darkcolor=theme["surface"], relief="flat", padding=(sc(4), sc(3)))
    st.map("TCombobox",
           fieldbackground=[("readonly", theme["surface"]), ("disabled", theme["bg"])],
           foreground=[("readonly", theme["text"]), ("disabled", theme["text_dim"])],
           background=[("readonly", theme["surface"]), ("active", theme["surface_hi"])],
           arrowcolor=[("disabled", theme["text_dim"])],
           bordercolor=[("focus", theme["accent"])])

    st.configure("TScrollbar", background=theme["surface"], troughcolor=theme["bg"],
                 bordercolor=theme["bg"], arrowcolor=theme["text"], relief="flat",
                 lightcolor=theme["surface"], darkcolor=theme["surface"])
    st.map("TScrollbar",
           background=[("pressed", theme["pressed"]), ("active", theme["surface_hi"])])

    root.option_add("*Menu.background", theme["surface"])
    root.option_add("*Menu.foreground", theme["text"])
    root.option_add("*Menu.activeBackground", theme["surface_hi"])
    root.option_add("*Menu.activeForeground", theme["text"])
    root.option_add("*Text.background", theme["sunken"])
    root.option_add("*Text.foreground", theme["text"])
    root.option_add("*Text.insertBackground", theme["text"])
    root.option_add("*Text.selectBackground", theme["accent"])
    root.option_add("*Text.selectForeground", "#ffffff")
    root.option_add("*Listbox.background", theme["sunken"])
    root.option_add("*Listbox.foreground", theme["text"])
    root.option_add("*Listbox.selectBackground", theme["accent"])
    root.option_add("*Listbox.selectForeground", "#ffffff")

    return theme


# ------------------------------------------------------------ conversion plumbing
#
# Nothing below touches Tk, so it can be exercised without a window. The GUI owns
# threads and widgets; these functions own the two things that are easy to get wrong:
# where a file is written, and what ffmpeg is currently doing.

TIME_RE = re.compile(r"time=(\d+):(\d{2}):(\d{2})(?:\.(\d+))?")
DURATION_RE = re.compile(r"Duration:\s*(\d+):(\d{2}):(\d{2})(?:\.(\d+))?")


def parse_clock(hours, minutes, seconds, fraction=None):
    """Seconds from the h:mm:ss[.ff] pieces of an ffmpeg line, or None."""
    try:
        total = int(hours) * 3600 + int(minutes) * 60 + int(seconds)
    except (TypeError, ValueError):
        return None
    if fraction:
        total += float("0." + fraction)
    return float(total)


def parse_duration(text):
    """Media length in seconds from an ffmpeg banner line, or None for N/A."""
    match = DURATION_RE.search(text or "")
    if not match:
        return None
    seconds = parse_clock(*match.groups())
    return seconds if seconds and seconds > 0 else None


def parse_progress_time(line):
    """The 'time=' position ffmpeg reports while encoding, in seconds, or None."""
    match = TIME_RE.search(line or "")
    if not match:
        return None
    return parse_clock(*match.groups())


def format_seconds(seconds):
    """'42s' below a minute, '3m20s' below an hour, '1h03m' above - for ETAs."""
    if seconds is None or seconds != seconds or seconds < 0:
        return "--"
    seconds = int(round(seconds))
    if seconds < 60:
        return "%ds" % seconds
    if seconds < 3600:
        return "%dm%02ds" % (seconds // 60, seconds % 60)
    return "%dh%02dm" % (seconds // 3600, (seconds % 3600) // 60)


def format_size(num_bytes):
    """Human size, switching unit at 1024 except for MB/GB where 1000 reads truer."""
    if not num_bytes or num_bytes < 0:
        return "0 MB"
    if num_bytes < 1024 * 1024:
        return "%.0f KB" % (num_bytes / 1024.0)
    if num_bytes < 1024 ** 3:
        return "%.1f MB" % (num_bytes / 1024.0 / 1024.0)
    return "%.2f GB" % (num_bytes / 1024.0 / 1024.0 / 1024.0)


def _read_lines(stream, handler):
    """Feed a child's output to `handler` line by line until it closes."""
    if stream is None:
        return
    try:
        for line in iter(stream.readline, ""):
            handler(line)
    except (ValueError, OSError):
        pass
    finally:
        try:
            stream.close()
        except Exception:
            pass


class ProgressTracker:
    """Turn ffmpeg's live output into a percentage and a time remaining.

    ffmpeg is asked for `-progress pipe:1`, which prints `out_time_us=<µs>` lines a
    couple of times a second, plus `progress=end` when it is done. The total length
    comes from the `Duration:` line of the same output.
    """

    def __init__(self):
        self.total = None
        self.position = 0.0
        self.finished = False

    def feed(self, line):
        """Feed one output line. Returns (percent or None, position seconds)."""
        line = line.strip()
        if "Duration:" in line and self.total is None:
            self.total = parse_duration(line)
        elif line.startswith("out_time_us=") or line.startswith("out_time_ms="):
            raw = line.split("=", 1)[1].strip()
            try:
                value = float(raw)
            except ValueError:
                # libaom reports out_time_us=N/A between frames; keep the last
                # known position instead of blanking the percentage to "--".
                return self.percent(), self.position
            # out_time_ms is really microseconds (an ffmpeg naming wart); both keys
            # carry the same value, so treat either as microseconds.
            self.position = max(0.0, value / 1000000.0)
        elif line.startswith("out_time="):
            seconds = parse_progress_time(line)
            if seconds is not None:
                self.position = seconds
        elif line.startswith("progress="):
            if line.split("=", 1)[1].strip() == "end":
                self.finished = True
                if self.total:
                    self.position = max(self.position, self.total)
        elif "time=" in line:
            # Only reached when ffmpeg was not asked for -progress; keeps old logs working.
            seconds = parse_progress_time(line)
            if seconds is not None:
                self.position = seconds
        return self.percent(), self.position

    def percent(self):
        # No position yet means "nothing to show", not "0%": a long NVENC pass can
        # report Duration seconds before its first out_time_us and would otherwise
        # sit at a fake 0%.
        if not self.total or not self.position:
            return None
        return max(0.0, min(100.0, self.position / self.total * 100.0))


def ffmpeg_command(ffmpeg, source, backend_args, work_path):
    """Arguments for one encode.

    -progress pipe:1 gives the GUI something to show; -nostats keeps the old
    stderr noise out of the pipe now that nobody parses it. The temp file replaces
    the final name, so a crashed run never leaves a complete-looking video.

    -f mp4 is not optional: the work file ends in .av1part, and ffmpeg picks the
    muxer from the extension, so without it every encode fails with
    "Unable to choose an output format".
    """
    return [
        ffmpeg,
        "-hide_banner",
        "-loglevel", "error",
        "-nostats",
        "-progress", "pipe:1",
        "-i", source,
        *backend_args,
        "-f", "mp4",
        "-y", work_path,
    ]


def probe_duration(ffmpeg, source):
    """Length of the media in seconds, from ffmpeg's own input info.

    The encode runs at -loglevel error, which also suppresses the banner that
    carries the Duration line - so a separate no-output `ffmpeg -i <file>` call
    prints just the input details. Returns None when it cannot be read.
    """
    try:
        proc = subprocess.Popen(
            [ffmpeg, "-hide_banner", "-i", source],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
            universal_newlines=True, encoding="utf-8", errors="replace",
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except OSError:
        return None
    total = None
    try:
        for line in iter(proc.stderr.readline, ""):
            if "Duration:" in line:
                total = parse_duration(line)
                break
    except (ValueError, OSError):
        pass
    finally:
        try:
            proc.kill()
        except Exception:
            pass
        try:
            proc.wait(timeout=10)
        except Exception:
            pass
    return total


def default_output_name(source, reserved=None):
    """`<name>.mp4`, without clobbering a source file or another output.

    A source that is already called `<name>.mp4` cannot be written in place - that
    would delete the very file being decoded - so it becomes `<name>.av1.mp4`.
    Names are compared case-insensitively because this runs on Windows, and
    `reserved` carries the names this batch is already going to produce.
    """
    reserved = reserved or set()
    name = os.path.basename(source)
    base, ext = os.path.splitext(name)
    candidate = base + OUTPUT_EXT
    if ext.lower() == OUTPUT_EXT and _same_name(name, candidate):
        candidate = base + ".av1" + OUTPUT_EXT
    elif candidate.lower() in {r.lower() for r in reserved}:
        candidate = base + ".av1" + OUTPUT_EXT
    return candidate


def _same_name(path_a, path_b):
    return os.path.normcase(path_a) == os.path.normcase(path_b)


def unique_output_path(output_dir, name):
    """(final path, path free for writing) - `x (2).mp4` when `x.mp4` exists.

    The writing path is always a distinct `.av1part` name, never the final one, so
    the final file only ever appears through a rename of a finished encode.
    """
    stem, ext = os.path.splitext(name)
    candidate = name
    index = 2
    while True:
        final = os.path.join(output_dir, candidate)
        if not os.path.exists(final):
            return final, unique_work_path(final)
        candidate = "%s (%d)%s" % (stem, index, ext)
        index += 1


def unique_work_path(final_path):
    """A free `<final>.av1part` (or `<final> (2).av1part`) to encode into."""
    stem, ext = os.path.splitext(final_path)
    work = final_path + PART_SUFFIX
    index = 2
    while os.path.exists(work):
        work = "%s (%d)%s%s" % (stem, index, ext, PART_SUFFIX)
        index += 1
    return work


def plan_outputs(sources, output_dir):
    """Map each source to its final destination before a batch starts.

    Two folders can both hold `episode.mp4`; writing both to one output folder would
    silently lose one, so the second one gets a numbered name. An existing file in
    the output folder is never replaced either - that too gets a numbered name. The
    plan is fixed up front so the file list can show exactly what will be produced.
    """
    folder_for = {}
    for source in sources:
        folder = os.path.normcase(os.path.normpath(output_dir or os.path.dirname(source)))
        if folder not in folder_for:
            try:
                folder_for[folder] = {n.lower() for n in os.listdir(folder)}
            except OSError:
                folder_for[folder] = set()
    used = set()
    planned = {}
    for source in sources:
        folder = output_dir or os.path.dirname(source)
        taken = folder_for[os.path.normcase(os.path.normpath(folder))]
        name = default_output_name(source)
        stem, ext = os.path.splitext(name)
        index = 2
        while name.lower() in used or name.lower() in taken:
            name = "%s (%d)%s" % (stem, index, ext)
            index += 1
        used.add(name.lower())
        planned[source] = os.path.join(folder, name)
    return planned


def open_in_explorer(path):
    """Reveal a file, or open a folder, in Windows Explorer."""
    target = os.path.normpath(path)
    if os.path.isfile(target):
        subprocess.Popen(["explorer", "/select,", target])
    else:
        folder = target if os.path.isdir(target) else os.path.dirname(target)
        if folder and os.path.isdir(folder):
            subprocess.Popen(["explorer", folder])


# ------------------------------------------------------------------- settings file

def settings_path():
    """Per-user config file, or None when the app is not packed.

    Packed builds keep it in %APPDATA%; running from source keeps it beside the
    script so a development checkout never touches the user's real settings.
    """
    if getattr(sys, "frozen", False):
        base = os.environ.get("APPDATA") or os.path.expanduser("~")
    else:
        base = _program_dir()
    return os.path.join(base, "av1_batch_converter.json")


def load_settings(path=None):
    """Saved settings, or {} when there is no readable file."""
    path = path or settings_path()
    if not path:
        return {}
    try:
        with open(path, "r", encoding="utf-8") as handle:
            data = json.load(handle)
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def save_settings(settings, path=None):
    """Write settings atomically; returns False instead of raising on failure."""
    path = path or settings_path()
    if not path:
        return False
    temp = path + ".tmp"
    try:
        folder = os.path.dirname(path)
        if folder:
            os.makedirs(folder, exist_ok=True)
        with open(temp, "w", encoding="utf-8") as handle:
            json.dump(settings, handle, ensure_ascii=False, indent=2)
        os.replace(temp, path)
        return True
    except OSError:
        try:
            if os.path.exists(temp):
                os.remove(temp)
        except OSError:
            pass
        return False


def _saved_int(settings, key, fallback, low, high):
    """An integer setting clamped to a sane range, falling back on junk."""
    try:
        value = int(settings.get(key, fallback))
    except (TypeError, ValueError):
        return fallback
    return max(low, min(high, value))


def _saved_choice(settings, key, choices, fallback):
    """A saved preset key that still exists in `choices`, else the default."""
    value = settings.get(key)
    if isinstance(value, str) and value in choices:
        return value
    return fallback


def _saved_path(settings, key):
    """A saved directory, kept only if it still exists."""
    value = settings.get(key)
    if isinstance(value, str) and value.strip() and os.path.isdir(value):
        return value
    return ""


def default_output_dir():
    """The default output folder: %USERPROFILE%\\Videos, as a full real path.

    Expanded here so the box shows e.g. C:\\Users\\Administrator\\Videos, not a
    placeholder token. The user is free to type or browse for another folder.
    """
    profile = os.environ.get("USERPROFILE") or os.path.expanduser("~")
    return os.path.join(profile, "Videos")


def resolve_output_dir(text):
    """What an output folder entry means: blank falls back to the default."""
    return (text or "").strip() or default_output_dir()


def build_gui(initial_paths=None):
    """Create the window, sitting on the monitor the cursor is on.

    Tk defaults to the primary display, which is the wrong guess when the 4K
    screen is the second one - the window would open at 100% metrics on a 150%
    display and then sit there waiting for the user to drag it. Parking it on the
    cursor's monitor means the very first layout is already the right size.

    The root stays completely transparent until the UI is built, probed and
    painted once, so the default white Tk surface is never shown; see
    _reveal_when_painted().
    """
    root = TkinterDnD.Tk()
    transparent = True
    try:
        root.attributes("-alpha", 0.0)
    except tk.TclError:
        transparent = False
        root.withdraw()
    try:
        _center_on_cursor_monitor(root)
        app = ConverterGUI(root, initial_paths=initial_paths)
        _reveal_when_painted(root, transparent)
        return app
    except Exception:
        # Never leave an invisible ghost behind if construction fails.
        try:
            if transparent:
                root.attributes("-alpha", 1.0)
            root.destroy()
        except tk.TclError:
            pass
        raise


def _reveal_when_painted(root, transparent):
    """Show the finished window only after Tk has painted it at least once.

    -alpha 0 keeps the root mapped (so geometry and the DPI check behave exactly
    as before) but invisible. While it is still invisible:
      * update_idletasks lays out and paints the built widgets;
      * update runs the queued _sync_dpi(), which may rebuild them for the real
        monitor DPI, and paints again.
    Only then is the window made opaque, so the first frame the user can see is
    already the dark (or light) themed interface, not Tk's blank default canvas.
    """
    root.update_idletasks()
    root.update()
    root.update_idletasks()
    if transparent:
        root.attributes("-alpha", 1.0)
    else:
        root.deiconify()
    root.update_idletasks()


def _center_on_cursor_monitor(root):
    """Move the not-yet-mapped window onto the monitor holding the mouse pointer."""
    if os.name != "nt":
        return
    try:
        import ctypes.wintypes as wintypes
        user32 = ctypes.windll.user32
        point = wintypes.POINT()
        if not user32.GetCursorPos(ctypes.byref(point)):
            return
        monitor = user32.MonitorFromPoint(point, 2)  # MONITOR_DEFAULTTONEAREST
        if not monitor:
            return

        class MONITORINFO(ctypes.Structure):
            _fields_ = [("cbSize", wintypes.DWORD),
                        ("rcMonitor", wintypes.RECT),
                        ("rcWork", wintypes.RECT),
                        ("dwFlags", wintypes.DWORD)]

        info = MONITORINFO()
        info.cbSize = ctypes.sizeof(MONITORINFO)
        if not user32.GetMonitorInfoW(monitor, ctypes.byref(info)):
            return
        work = info.rcWork
        width, height = sc(WINDOW_SIZE[0]), sc(WINDOW_SIZE[1])
        x = work.left + max(0, (work.right - work.left - width) // 2)
        y = work.top + max(0, (work.bottom - work.top - height) // 2)
        root.geometry("+%d+%d" % (x, y))
    except Exception:
        # A window in the default place is worse than nothing but never fatal.
        pass


class Tooltip:
    """Themed tooltip that appears after a short hover delay."""

    def __init__(self, widget, text, theme_getter, delay=450):
        self.widget = widget
        self.text = text
        self.theme_getter = theme_getter
        self.delay = delay
        self.tip = None
        self._job = None
        widget.bind("<Enter>", self._on_enter, add="+")
        widget.bind("<Leave>", self._on_leave, add="+")
        widget.bind("<ButtonPress>", self._on_leave, add="+")

    def _on_enter(self, event=None):
        self._cancel()
        self._job = self.widget.after(self.delay, self._show)

    def _on_leave(self, event=None):
        self._cancel()
        self._hide()

    def _cancel(self):
        if self._job is not None:
            try:
                self.widget.after_cancel(self._job)
            except Exception:
                pass
            self._job = None

    def _show(self):
        if self.tip is not None:
            return
        theme = self.theme_getter()
        self.tip = tk.Toplevel(self.widget)
        self.tip.wm_overrideredirect(True)
        try:
            self.tip.wm_attributes("-topmost", True)
        except Exception:
            pass
        # text may be a callable so the tooltip follows the current language.
        text = self.text() if callable(self.text) else self.text
        tk.Label(
            self.tip,
            text=text,
            background=theme["surface"],
            foreground=theme["text"],
            font=font_px(FONT_BODY),
            padx=sc(8),
            pady=sc(4),
            relief="solid",
            borderwidth=1,
            highlightbackground=theme["border"],
            highlightthickness=1,
        ).pack()
        self.tip.update_idletasks()
        wx, wy = self.widget.winfo_rootx(), self.widget.winfo_rooty()
        ww, wh = self.widget.winfo_width(), self.widget.winfo_height()
        tw, th = self.tip.winfo_width(), self.tip.winfo_height()
        x = max(0, wx + (ww - tw) // 2)
        self.tip.wm_geometry(f"+{x}+{wy + wh + sc(4)}")

    def _hide(self):
        if self.tip is not None:
            try:
                self.tip.destroy()
            except Exception:
                pass
            self.tip = None


class ConverterGUI:
    def __init__(self, root, initial_paths=None):
        self.root = root
        self.root.title(APP_TITLE)

        # Tk only ever measures the primary monitor, so the scale is resolved here
        # and then re-checked once the window is mapped (it may open elsewhere).
        self._applied_scale = 0.0
        self._applied_dpi = apply_dpi_scaling(self.root)
        self._applied_scale = dpi_scale()
        self.root.geometry(f"{sc(WINDOW_SIZE[0])}x{sc(WINDOW_SIZE[1])}")
        self.root.minsize(sc(MIN_SIZE[0]), sc(MIN_SIZE[1]))
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)

        saved = load_settings()

        self.file_list = []
        self.stop_event = threading.Event()
        self.worker = None
        self._busy = False
        self._closing = False
        self._asking_close = False
        self._plan = {}
        self._active_output_dir = ""
        self._active_concurrency = 1
        self._fraction = {}
        self._batch_started = 0.0
        self._last_eta_update = 0.0
        # Active ffmpeg processes, keyed by the path being converted, so Stop can kill
        # them instead of waiting for hours-long encodes to finish.
        self._processes = {}
        self._process_lock = threading.Lock()
        self._watchdogs = {}

        # Per-row state for the file list: path -> dict(status, pct, eta, output).
        self._row_state = {}

        # Widget-independent state, so a rebuild after a DPI change keeps it.
        self.concurrent_var = tk.IntVar(value=_saved_int(saved, "concurrency", 1, 1, 16))
        self.encoder_availability = {}
        self._last_valid_encoder = None
        self._active_backend_key = None
        # Settings pickers: the chosen keys live on the object (not in a widget), so
        # a DPI rebuild keeps them. Each running batch snapshots them in _start.
        self.quality_key = _saved_choice(saved, "quality", QUALITY_BY_KEY, DEFAULT_QUALITY)
        self.resolution_key = _saved_choice(saved, "resolution", RESOLUTION_BY_KEY,
                                            DEFAULT_RESOLUTION)
        self._active_quality_key = self.quality_key
        self._active_resolution_key = self.resolution_key

        # Output folder: defaults to %USERPROFILE%\Videos (shown as the full path);
        # a saved choice wins. The user can type or browse for another folder.
        self.output_var = tk.StringVar(
            value=_saved_path(saved, "output_dir") or default_output_dir())
        self._output_after_job = None
        self.output_var.trace_add("write", self._on_output_var_changed)

        # Follow the Windows UI language on startup; the header button cycles it.
        self.language = system_language()
        self._status_key = "ready"
        self._status_args = {}

        self.theme_mode = saved.get("theme") if saved.get("theme") in PALETTES else DEFAULT_THEME
        self.theme = apply_window_theme(self.root, self.theme_mode)
        self._build_ui()
        # One-shot: opening on the monitor under the cursor changes the scale, and the
        # widgets built a moment ago are still at the old size.
        self.root.after(0, self._sync_dpi)
        self._probe_encoders()

        if initial_paths:
            self._handle_initial_paths(initial_paths)

        self.root.after(400, self._poll_monitor_dpi)

    def _build_ui(self):
        self.frame = ttk.Frame(self.root, padding=sc(PAD))
        self.frame.pack(fill=tk.BOTH, expand=True)

        header = ttk.Frame(self.frame)
        header.pack(fill=tk.X, pady=(0, sc(10)))
        self.title_label = ttk.Label(header, text=APP_TITLE, font=font_px(FONT_TITLE, "bold"))
        self.title_label.pack(side=tk.LEFT)
        self._build_theme_toggle(header)
        self._build_language_toggle(header)

        # Output folder first: defaults to %USERPROFILE%\Videos, editable below.
        output_row = ttk.Frame(self.frame)
        output_row.pack(fill=tk.X, pady=(0, sc(GAP)))
        self._output_row = output_row
        self.output_label = ttk.Label(output_row, text=self._t("output_dir"))
        self.output_label.pack(side=tk.LEFT, padx=(0, sc(GAP)))
        self.output_entry = ttk.Entry(output_row, textvariable=self.output_var)
        self.output_entry.pack(side=tk.LEFT, fill=tk.X, expand=True)
        self.output_entry.bind("<Button-1>", self._on_output_entry_click, add="+")
        self.output_label.configure(foreground=self._output_colour())
        self.output_entry.configure(foreground=self._output_colour())
        self.output_tooltip = Tooltip(self.output_entry, lambda: self._t("tip_output_dir"),
                                      lambda: self.theme)
        self.output_choose_btn = ttk.Button(output_row, text=self._t("output_dir_choose"),
                                            command=self._choose_output_dir)
        self.output_choose_btn.pack(side=tk.LEFT, padx=(sc(GAP), 0))
        self.output_clear_btn = ttk.Button(output_row, text=self._t("output_dir_clear"),
                                           command=self._reset_output_dir)
        self.output_clear_btn.pack(side=tk.LEFT, padx=(sc(GAP), 0))
        self.output_clear_tooltip = Tooltip(self.output_clear_btn,
                                            lambda: self._t("tip_output_clear"),
                                            lambda: self.theme)

        btn_frame = ttk.Frame(self.frame)
        btn_frame.pack(fill=tk.X, pady=sc(GAP))

        self.add_folder_btn = ttk.Button(btn_frame, text=self._t("add_folder"), command=self._add_folder)
        self.add_folder_btn.pack(side=tk.LEFT, padx=sc(GAP))
        self.add_files_btn = ttk.Button(btn_frame, text=self._t("add_files"), command=self._add_files)
        self.add_files_btn.pack(side=tk.LEFT, padx=sc(GAP))
        self.load_list_btn = ttk.Button(btn_frame, text=self._t("load_list"), command=self._load_list)
        self.load_list_btn.pack(side=tk.LEFT, padx=sc(GAP))
        self.remove_btn = ttk.Button(btn_frame, text=self._t("remove_selected"), command=self._remove_selected)
        self.remove_btn.pack(side=tk.LEFT, padx=sc(GAP))
        self.clear_btn = ttk.Button(btn_frame, text=self._t("clear_list"), command=self._clear_list)
        self.clear_btn.pack(side=tk.LEFT, padx=sc(GAP))

        # The list lives inside a frame of its own so rows can be re-rendered in place
        # (percentages change as a file encodes) without rebuilding the selection.
        list_wrap = ttk.Frame(self.frame)
        list_wrap.pack(fill=tk.BOTH, expand=True, pady=sc(GAP))
        self.listbox = tk.Listbox(
            list_wrap,
            selectmode=tk.EXTENDED,
            activestyle="none",
            bg=self.theme["sunken"],
            fg=self.theme["text"],
            selectbackground=self.theme["accent"],
            selectforeground="#ffffff",
            highlightthickness=1,
            highlightbackground=self.theme["border"],
            highlightcolor=self.theme["accent"],
            relief="flat",
            borderwidth=0,
            exportselection=False,
        )
        scrollbar = ttk.Scrollbar(list_wrap, orient=tk.VERTICAL, command=self.listbox.yview)
        self.listbox.configure(yscrollcommand=scrollbar.set)
        scrollbar.pack(side=tk.RIGHT, fill=tk.Y)
        self.listbox.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)

        # Delete / remove / double-click / right-click: everything a file list is
        # expected to answer to without reaching for a button.
        self.listbox.bind("<Delete>", self._on_delete_key)
        self.listbox.bind("<<ListboxSelect>>", self._on_list_selection)
        self.listbox.bind("<Double-Button-1>", self._on_list_double_click)
        self.listbox.bind("<Button-3>", self._on_list_right_click)

        self.tip_label = ttk.Label(
            self.frame,
            text=self._t("tip_drag"),
            foreground=self.theme["text_dim"],
        )
        self.tip_label.pack()

        self.listbox.drop_target_register(DND_FILES)
        self.listbox.dnd_bind('<<Drop>>', self._on_drop)

        status_row = ttk.Frame(self.frame)
        status_row.pack(fill=tk.X, pady=sc(2))
        self.status_var = tk.StringVar(value=self._t("ready"))
        self.status_label = ttk.Label(status_row, textvariable=self.status_var,
                                      font=font_px(FONT_BODY))
        self.status_label.pack(side=tk.LEFT, anchor=tk.W)
        self.list_stats_var = tk.StringVar(value="")
        self.list_stats_label = ttk.Label(status_row, textvariable=self.list_stats_var,
                                          font=font_px(FONT_BODY),
                                          foreground=self.theme["text_dim"])
        self.list_stats_label.pack(side=tk.RIGHT, anchor=tk.E)
        self._refresh_list_stats()

        self.progress = ttk.Progressbar(self.frame, mode="determinate")
        self.progress.pack(fill=tk.X, pady=sc(GAP))

        log_frame = ttk.LabelFrame(self.frame, text=self._t("log_title"))
        log_frame.pack(fill=tk.BOTH, expand=True, pady=sc(GAP))
        self.log_frame = log_frame

        # ScrolledText bundles a classic tk.Scrollbar, which Windows renders natively
        # and therefore ignores the dark theme. Use a ttk.Scrollbar instead.
        log_inner = ttk.Frame(log_frame)
        log_inner.pack(fill=tk.BOTH, expand=True)
        self.log_box = tk.Text(log_inner, state=tk.DISABLED, height=12)
        self.log_vbar = ttk.Scrollbar(log_inner, orient=tk.VERTICAL, command=self.log_box.yview)
        self.log_box.configure(yscrollcommand=self.log_vbar.set)
        self.log_vbar.pack(side=tk.RIGHT, fill=tk.Y)
        self.log_box.pack(side=tk.LEFT, fill=tk.BOTH, expand=True)
        self.log_box.configure(
            bg=self.theme["sunken"],
            fg=self.theme["text"],
            insertbackground=self.theme["text"],
            selectbackground=self.theme["accent"],
            selectforeground="#ffffff",
            highlightthickness=1,
            highlightbackground=self.theme["border"],
            highlightcolor=self.theme["accent"],
            relief="flat",
            borderwidth=0,
            font=font_px(FONT_MONO),
        )

        action_frame = ttk.Frame(self.frame)
        action_frame.pack(fill=tk.X, pady=sc(GAP))

        self.start_btn = ttk.Button(action_frame, text=self._t("start_conversion"), command=self._start)
        self.start_btn.pack(side=tk.LEFT, padx=sc(GAP))
        self.stop_btn = ttk.Button(action_frame, text=self._t("stop_conversion"), command=self._stop)
        self.stop_btn.pack(side=tk.LEFT, padx=sc(GAP))

        self.concurrent_label = ttk.Label(action_frame, text=self._t("max_concurrent"))
        self.concurrent_label.pack(side=tk.LEFT, padx=(sc(SETTING_GAP), sc(GAP)))
        self.concurrent_spin = ttk.Spinbox(action_frame, from_=1, to=16,
                                           textvariable=self.concurrent_var, width=5)
        self.concurrent_spin.pack(side=tk.LEFT)

        self.encoder_label = ttk.Label(action_frame, text=self._t("encoder"))
        self.encoder_label.pack(side=tk.LEFT, padx=(sc(SETTING_GAP), sc(GAP)))
        self.encoder_var = tk.StringVar()
        self.encoder_combo = ttk.Combobox(
            action_frame, textvariable=self.encoder_var, state="readonly", width=21,
            values=[b["label"] for b in ENCODER_BACKENDS],
        )
        self.encoder_combo.pack(side=tk.LEFT)
        self.encoder_combo.bind("<<ComboboxSelected>>", self._on_encoder_selected)
        # The dropdown is re-populated every time it opens, which drops per-item colors,
        # so re-apply them right before it is shown.
        self.encoder_combo.bind("<Button-1>", lambda e: self.root.after_idle(self._grey_unavailable_items), add="+")
        self.encoder_combo.bind("<Key-Down>", lambda e: self.root.after_idle(self._grey_unavailable_items), add="+")
        self.encoder_tooltip = Tooltip(self.encoder_combo, lambda: self._t("tip_encoder"), lambda: self.theme)

        # Resolution and quality sit to the right of the encoder picker. Both show
        # localized labels in the variable; the stable preset key is kept separately.
        self.resolution_label = ttk.Label(action_frame, text=self._t("resolution"))
        self.resolution_label.pack(side=tk.LEFT, padx=(sc(SETTING_GAP), sc(GAP)))
        self.resolution_var = tk.StringVar(value=self._choice_label(RESOLUTION_BY_KEY,
                                                                    self.resolution_key))
        self.resolution_combo = ttk.Combobox(
            action_frame, textvariable=self.resolution_var, state="readonly", width=12,
            values=[self._t(p["label_key"]) for p in RESOLUTION_PRESETS],
        )
        self.resolution_combo.pack(side=tk.LEFT)
        self.resolution_combo.bind("<<ComboboxSelected>>", self._on_resolution_selected)
        self.resolution_tooltip = Tooltip(self.resolution_combo,
                                          lambda: self._t("tip_resolution"), lambda: self.theme)

        self.quality_label = ttk.Label(action_frame, text=self._t("quality"))
        self.quality_label.pack(side=tk.LEFT, padx=(sc(SETTING_GAP), sc(GAP)))
        self.quality_var = tk.StringVar(value=self._choice_label(QUALITY_BY_KEY, self.quality_key))
        self.quality_combo = ttk.Combobox(
            action_frame, textvariable=self.quality_var, state="readonly", width=8,
            values=[self._t(p["label_key"]) for p in QUALITY_PRESETS],
        )
        self.quality_combo.pack(side=tk.LEFT)
        self.quality_combo.bind("<<ComboboxSelected>>", self._on_quality_selected)
        self.quality_tooltip = Tooltip(self.quality_combo,
                                       lambda: self._t("tip_quality"), lambda: self.theme)

    def _build_theme_toggle(self, parent):
        """Small icon button in the top-right corner that flips dark / light."""
        size = sc(ICON_SIZE)
        self.theme_btn = tk.Canvas(parent, width=size, height=size,
                                   highlightthickness=0, bd=0, cursor="hand2")
        self.theme_btn.pack(side=tk.RIGHT)
        self.theme_btn.bind("<Button-1>", lambda e: self._toggle_theme())
        self.theme_btn.bind("<Enter>", lambda e: self._draw_theme_icon(hover=True))
        self.theme_btn.bind("<Leave>", lambda e: self._draw_theme_icon(hover=False))
        self.theme_tooltip = Tooltip(self.theme_btn, lambda: self._t("tip_theme"), lambda: self.theme)
        self._draw_theme_icon()

    def _build_language_toggle(self, parent):
        """Icon button left of the theme button that cycles zh -> ja -> en."""
        size = sc(ICON_SIZE)
        self.lang_btn = tk.Canvas(parent, width=size, height=size,
                                  highlightthickness=0, bd=0, cursor="hand2")
        # Packed after the theme button, so it lands to its left.
        self.lang_btn.pack(side=tk.RIGHT)
        self.lang_btn.bind("<Button-1>", lambda e: self._toggle_language())
        self.lang_btn.bind("<Enter>", lambda e: self._draw_language_icon(hover=True))
        self.lang_btn.bind("<Leave>", lambda e: self._draw_language_icon(hover=False))
        self.lang_tooltip = Tooltip(self.lang_btn, lambda: self._t("tip_language"), lambda: self.theme)
        self._draw_language_icon()

    def _draw_language_icon(self, hover=False):
        canvas = self.lang_btn
        canvas.delete("all")
        theme = self.theme
        bg = theme["surface_hi"] if hover else theme["bg"]
        canvas.configure(bg=bg)
        size = sc(ICON_SIZE)
        centre = size / 2.0
        if hover:
            canvas.create_oval(1, 1, size - 1, size - 1,
                               fill=theme["surface_hi"], outline=theme["border"])
        canvas.create_text(centre, centre, text=LANG_LABELS.get(self.language, "EN"),
                           fill=theme["text"], font=font_px(FONT_ICON))

    def _toggle_language(self):
        index = LANGUAGES.index(self.language) if self.language in LANGUAGES else 0
        self.language = LANGUAGES[(index + 1) % len(LANGUAGES)]
        self._apply_language()
        self._draw_language_icon(hover=True)

    def _t(self, key, **kwargs):
        """Look up a UI string in the active language, falling back to English."""
        table = STRINGS.get(self.language) or STRINGS["en"]
        text = table.get(key)
        if text is None:
            text = STRINGS["en"].get(key, key)
        return text.format(**kwargs) if kwargs else text

    def _choice_label(self, presets_by_key, key):
        """Localized label of a saved quality / resolution key."""
        return self._t(presets_by_key[key]["label_key"])

    def _set_status(self, key, **kwargs):
        """Set the status bar from a translation key so it survives language switches."""
        self._status_key = key
        self._status_args = kwargs
        self.status_var.set(self._t(key, **kwargs))

    def _refresh_status(self):
        if self._status_key:
            self.status_var.set(self._t(self._status_key, **self._status_args))

    def _apply_language(self):
        """Re-render every visible string after a language change."""
        self.root.title(APP_TITLE)
        self.output_label.config(text=self._t("output_dir"))
        self.output_choose_btn.config(text=self._t("output_dir_choose"))
        self.output_clear_btn.config(text=self._t("output_dir_clear"))
        self.add_folder_btn.config(text=self._t("add_folder"))
        self.add_files_btn.config(text=self._t("add_files"))
        self.load_list_btn.config(text=self._t("load_list"))
        self.remove_btn.config(text=self._t("remove_selected"))
        self.clear_btn.config(text=self._t("clear_list"))
        self.start_btn.config(text=self._t("start_conversion"))
        self.stop_btn.config(text=self._t("stop_conversion"))
        self.concurrent_label.config(text=self._t("max_concurrent"))
        self.encoder_label.config(text=self._t("encoder"))
        self.resolution_label.config(text=self._t("resolution"))
        self.quality_label.config(text=self._t("quality"))
        # Combobox values are display labels too, so rebuild them in the new language
        # and re-select the same preset key.
        self.resolution_combo.config(
            values=[self._t(p["label_key"]) for p in RESOLUTION_PRESETS])
        self.resolution_var.set(self._choice_label(RESOLUTION_BY_KEY, self.resolution_key))
        self.quality_combo.config(values=[self._t(p["label_key"]) for p in QUALITY_PRESETS])
        self.quality_var.set(self._choice_label(QUALITY_BY_KEY, self.quality_key))
        self.tip_label.config(text=self._t("tip_drag"))
        self.log_frame.config(text=self._t("log_title"))
        self._refresh_list_rows()
        self._refresh_list_stats()
        self._refresh_status()

    def _draw_theme_icon(self, hover=False):
        canvas = self.theme_btn
        canvas.delete("all")
        theme = self.theme
        bg = theme["surface_hi"] if hover else theme["bg"]
        canvas.configure(bg=bg)
        size = sc(ICON_SIZE)
        if hover:
            canvas.create_oval(1, 1, size - 1, size - 1,
                               fill=theme["surface_hi"], outline=theme["border"])
        fg = theme["text"]
        # Every offset below is a fraction of the icon's half-width, so the glyph
        # keeps its proportions at any DPI. Ratios come from the original 26px art.
        c = size / 2.0
        if theme["mode"] == "dark":
            # Sun: currently dark, click to go light.
            r = c * 0.31
            canvas.create_oval(c - r, c - r, c + r, c + r, fill=fg, outline="")
            for i in range(8):
                angle = math.radians(i * 45)
                canvas.create_line(c + c * 0.50 * math.cos(angle), c + c * 0.50 * math.sin(angle),
                                   c + c * 0.73 * math.cos(angle), c + c * 0.73 * math.sin(angle),
                                   fill=fg, width=max(1.0, c * 0.108))
        else:
            # Moon: currently light, click to go dark.
            r = c * 0.42
            canvas.create_oval(c - r, c - r, c + r, c + r, fill=fg, outline="")
            canvas.create_oval(c - c * 0.115, c - c * 0.654,
                               c + c * 0.731, c + c * 0.192, fill=bg, outline="")

    def _poll_monitor_dpi(self):
        """
        Follow the window when it is dragged to a monitor with another scale.

        Windows reports the new DPI through GetDpiForWindow straight away, but Tk
        neither notices nor rescales, so this is polled rather than event driven.
        """
        if not self._alive():
            return
        try:
            self._sync_dpi()
        except Exception:
            pass
        self.root.after(700, self._poll_monitor_dpi)

    def _sync_dpi(self):
        """Rescale when the window sits on a monitor whose DPI differs from ours."""
        try:
            dpi = _window_dpi(self.root)
        except Exception:
            return False
        if abs(dpi - self._applied_dpi) < 1.0:
            return False
        previous = self._applied_scale
        self._applied_dpi = dpi
        apply_dpi_scaling(self.root, dpi)
        # Remember the new scale: _rescale_ui compares the next move against it to
        # work out the window size, so a move back to the first monitor would
        # otherwise keep the enlarged window.
        self._applied_scale = dpi_scale()
        self._rescale_ui(previous)
        return True

    def _alive(self):
        try:
            return bool(self.root.winfo_exists())
        except Exception:
            return False

    def _rescale_ui(self, previous_scale=None):
        """
        Rebuild the window at the new scale, keeping what the user had going.

        A rebuild rather than a touch-up, because Tk bakes point sizes and pack
        paddings into widgets when they are created - only fresh widgets come out
        right. Skipped while a batch is running so the log wiring stays intact.
        """
        if self._busy:
            return
        self.root.update_idletasks()
        old_w, old_h = self.root.winfo_width(), self.root.winfo_height()
        if old_w <= 1 or old_h <= 1:
            # Nothing laid out yet (window not mapped): fall back to the design size.
            old_w, old_h = sc(WINDOW_SIZE[0]), sc(WINDOW_SIZE[1])
        else:
            ratio = (_dpi_scale / previous_scale) if previous_scale else 1.0
            old_w, old_h = int(old_w * ratio), int(old_h * ratio)
        saved = list(self.file_list)
        log = self.log_box.get("1.0", "end-1c")
        concurrent = self.concurrent_var.get()
        selected = self._selected_backend_key()

        self.frame.destroy()
        # The ttk style carries the button font and paddings, and the named fonts feed
        # every widget that does not set its own - both have to be rebuilt at the new
        # scale before the widgets are created, or they come out at the old size.
        self.theme = apply_window_theme(self.root, self.theme_mode)
        self._build_ui()

        self.concurrent_var.set(concurrent)
        for path in saved:
            self.listbox.insert(tk.END, path)
        # Row text carries widths derived from the old scale; re-render them.
        self._refresh_list_rows()
        if log:
            self.log_box.configure(state=tk.NORMAL)
            self.log_box.insert("1.0", log)
            self.log_box.see("end")
            self.log_box.configure(state=tk.DISABLED)
        if selected:
            backend = BACKENDS_BY_KEY[selected]
            self.encoder_var.set(backend["label"])
            self._last_valid_encoder = backend["label"]
            self._active_backend_key = selected
        elif self._last_valid_encoder:
            self.encoder_var.set(self._last_valid_encoder)

        # Keep whatever size the user had, expressed in the new monitor's pixels.
        self.root.minsize(sc(MIN_SIZE[0]), sc(MIN_SIZE[1]))
        self.root.geometry(f"{max(sc(MIN_SIZE[0]), old_w)}"
                           f"x{max(sc(MIN_SIZE[1]), old_h)}")
        self._style_native_widgets()
        self._refresh_list_stats()
        self._refresh_status()
        self._grey_unavailable_items()
        self._bind_dropdown_events()
        self._draw_theme_icon()
        self._draw_language_icon()

    # ------------------------------------------------------------ output folder

    def _on_output_var_changed(self, *_):
        """Update the colour hint as the folder is typed or picked."""
        self._output_after_job_cancel()
        self.output_label.configure(foreground=self._output_colour())
        self.output_entry.configure(foreground=self._output_colour())
        # Save a moment after typing stops, not on every keystroke.
        self._output_after_job = self.root.after(600, self._save_settings)

    def _output_after_job_cancel(self):
        if self._output_after_job is not None:
            try:
                self.root.after_cancel(self._output_after_job)
            except Exception:
                pass
            self._output_after_job = None

    def _output_colour(self):
        """Normal text for a usable folder, red while the path is empty or missing."""
        theme = getattr(self, "theme", None) or PALETTES[DEFAULT_THEME]
        path = self.output_var.get().strip()
        if not path or not os.path.isdir(path):
            return OUTPUT_MISSING_COLOUR
        return theme["text"]

    def _choose_output_dir(self):
        if self._busy:
            return
        start = self.output_var.get().strip()
        if not start and self.file_list:
            start = os.path.dirname(self.file_list[0])
        folder = filedialog.askdirectory(title=self._t("fd_select_output"),
                                         initialdir=start or None,
                                         mustexist=True)
        if not folder:
            return
        folder = os.path.normpath(folder)
        self.output_var.set(folder)
        self._save_settings()
        self._refresh_list_stats()
        self._log(self._t("log_output_dir", path=folder))

    def _reset_output_dir(self):
        """Back to the default output folder (%USERPROFILE%\\Videos)."""
        if self._busy:
            return
        self.output_var.set(default_output_dir())
        self._save_settings()

    def _on_output_entry_click(self, event=None):
        """Clicking an emptied box asks for a folder right away."""
        if not self._busy and not self.output_var.get().strip():
            self.root.after_idle(self._choose_output_dir)
            return "break"
        return ""

    # ------------------------------------------------------------------ settings

    def _current_settings(self):
        return {
            "output_dir": self.output_var.get().strip(),
            "concurrency": self._concurrent_value(),
            "encoder": self._active_backend_key or "",
            "quality": self.quality_key,
            "resolution": self.resolution_key,
            "language": self.language,
            "theme": self.theme_mode,
        }

    def _save_settings(self):
        self._output_after_job = None
        save_settings(self._current_settings())

    def _concurrent_value(self):
        try:
            value = int(self.concurrent_var.get())
        except Exception:
            return 1
        return max(1, min(16, value))

    # ---------------------------------------------------------------- list model

    def _row_key(self, path):
        return path

    def _set_row(self, path, **fields):
        state = self._row_state.setdefault(path, {"status": "pending"})
        state.update(fields)
        self._render_row(path)

    def _render_row(self, path):
        """Rewrite one list row in place, keeping the scroll position and selection."""
        try:
            index = self.file_list.index(path)
        except ValueError:
            return
        if index >= self.listbox.size():
            return
        selected = index in self.listbox.curselection()
        self.listbox.delete(index)
        self.listbox.insert(index, self._row_text(path))
        if selected:
            self.listbox.selection_set(index)

    def _refresh_list_rows(self):
        if not hasattr(self, "listbox"):
            return
        self.listbox.delete(0, tk.END)
        for path in self.file_list:
            self.listbox.insert(tk.END, self._row_text(path))

    def _row_symbol(self, status):
        """Plain-ASCII-safe markers: half the fonts in a fresh Windows box lack ▶✓✗."""
        return {"running": ">>", "done": "[ok]", "failed": "[x]", "waiting": ".."}.get(
            status, "-")

    def _row_text(self, path):
        state = self._row_state.get(path) or {}
        status = state.get("status", "pending")
        name = path  # full path stays visible, same as the list always showed
        mark = self._row_symbol(status)
        if status == "running":
            pct = state.get("pct")
            pct_text = ("%d%%" % pct) if pct is not None else "--"
            return "%s %s  ·  %s" % (mark, name, self._t("list_running", pct=pct_text,
                                                        eta=format_seconds(state.get("eta"))))
        if status == "done":
            return "%s %s" % (mark, name)
        if status == "failed":
            return "%s %s  ·  %s" % (mark, name, self._t("list_failed"))
        if status == "waiting":
            return "%s %s  ·  %s" % (mark, name, self._t("status_waiting", n=state.get("n", 0)))
        return "%s %s" % (mark, name)

    def _refresh_list_stats(self):
        """Rows: what is queued, how big it is, and where it will land."""
        if not hasattr(self, "list_stats_var"):
            return
        if not self.file_list:
            self.list_stats_var.set("")
            return
        total_bytes = 0
        unknown = 0
        for path in self.file_list:
            try:
                total_bytes += os.path.getsize(path)
            except OSError:
                unknown += 1
        text = self._t("list_stats", n=len(self.file_list), size=format_size(total_bytes))
        if unknown:
            text += "  (%d ?)" % unknown
        done = sum(1 for p in self.file_list
                   if (self._row_state.get(p) or {}).get("status") in ("done", "failed"))
        if self._busy or done:
            text += "  ·  " + self._t("list_summary", done=done, total=len(self.file_list))
        output_dir = self.output_var.get().strip()
        if output_dir:
            text += "  ·  " + output_dir
        self.list_stats_var.set(text)

    # --------------------------------------------------------------- list events

    def _on_list_selection(self, event=None):
        """Enable Remove only when something is selected."""
        if not hasattr(self, "remove_btn"):
            return
        has_selection = bool(self.listbox.curselection())
        self.remove_btn.config(state=tk.NORMAL if has_selection and not self._busy
                               else tk.DISABLED)

    def _on_delete_key(self, event=None):
        self._remove_selected()
        return "break"

    def _on_list_double_click(self, event=None):
        index = self.listbox.nearest(event.y) if event is not None else -1
        if 0 <= index < len(self.file_list):
            open_in_explorer(self.file_list[index])

    def _on_list_right_click(self, event=None):
        index = self.listbox.nearest(event.y) if event is not None else -1
        if not (0 <= index < len(self.file_list)):
            return
        if index not in self.listbox.curselection():
            self.listbox.selection_clear(0, tk.END)
            self.listbox.selection_set(index)
            self._on_list_selection()
        menu = tk.Menu(self.root, tearoff=0)
        menu.add_command(label=self._t("menu_remove"),
                         command=self._remove_selected,
                         state=tk.DISABLED if self._busy else tk.NORMAL)
        menu.add_command(label=self._t("menu_reveal"),
                         command=lambda p=self.file_list[index]: open_in_explorer(p))
        menu.add_separator()
        menu.add_command(label=self._t("menu_copy"),
                         command=lambda p=self.file_list[index]: self._copy_text(p))
        menu.add_separator()
        menu.add_command(label=self._t("menu_clear"),
                         command=self._clear_list,
                         state=tk.DISABLED if self._busy else tk.NORMAL)
        if self.output_var.get().strip():
            menu.add_command(label=self._t("menu_open_output"),
                             command=lambda: open_in_explorer(self.output_var.get().strip()))
        try:
            menu.tk_popup(event.x_root, event.y_root)
        finally:
            menu.grab_release()

    def _copy_text(self, text):
        try:
            self.root.clipboard_clear()
            self.root.clipboard_append(text)
        except Exception:
            pass


    def _probe_encoders(self):
        """Detect usable encoders, pick the best one, and grey out the rest."""
        self._log_ffmpeg_source()
        self.encoder_availability = detect_backends()
        available = [b for b in ENCODER_BACKENDS if self.encoder_availability[b["key"]]]

        if not available:
            self.encoder_var.set("")
            self._log(self._t("log_no_encoder"))
            return

        chosen = available[0]
        self.encoder_var.set(chosen["label"])
        self._last_valid_encoder = chosen["label"]
        self._active_backend_key = chosen["key"]
        self._bind_dropdown_events()
        self._grey_unavailable_items()

        self._log(self._t("log_acceleration", label=chosen["label"]))
        for backend in ENCODER_BACKENDS:
            key = "log_available" if self.encoder_availability[backend["key"]] else "log_unavailable"
            self._log(f"  {backend['label']:<22} {self._t(key)}")
        self._log_encoder_info()

    def _log_ffmpeg_source(self):
        """Report which ffmpeg is in use and at what version.

        The bundled copy lives in the temp folder a onefile build unpacks to, so
        its path is noise; the version is what makes a bug report actionable.
        A copy the user placed themselves, or one found on PATH, is worth naming.
        """
        if FFMPEG_SOURCE == "missing":
            self._log(self._t("log_ffmpeg_missing_src"))
            return
        if FFMPEG_SOURCE in ("bundled", "vendor"):
            self._log(self._t("log_ffmpeg_bundled"))
        elif FFMPEG_SOURCE == "beside":
            self._log(self._t("log_ffmpeg_beside", path=FFMPEG_CMD))
        else:
            self._log(self._t("log_ffmpeg_path", path=FFMPEG_CMD))
        version = ffmpeg_version()
        if version:
            self._log(self._t("log_ffmpeg_version", ver=version))

    def _log_encoder_info(self):
        """Print the encoder and its exact arguments, including the quality settings."""
        backend = BACKENDS_BY_KEY.get(self._active_backend_key)
        if not backend:
            return
        self._log(self._t("log_encoder_codec", codec=backend["codec"]))
        self._log(self._t("log_quality_args", args=" ".join(quality_args(backend, self.quality_key))))
        preset = RESOLUTION_BY_KEY.get(self.resolution_key) or RESOLUTION_BY_KEY[DEFAULT_RESOLUTION]
        if preset["size"]:
            width, height = preset["size"]
            value = self._t("log_resolution_target", label=self._choice_label(RESOLUTION_BY_KEY, preset["key"]),
                            w=width, h=height, filter=scale_filter(preset["key"]))
        else:
            value = self._t("log_resolution_source")
        self._log(self._t("log_resolution", value=value))
        self._log(self._t("log_common_args", args=" ".join(COMMON_ARGS)))

    def _dropdown_listbox_path(self):
        """Widget path of the Listbox ttk.Combobox uses inside its popdown window.

        That Listbox is built by Tcl, not by tkinter, so it is not registered in the
        Python widget tree and nametowidget() cannot find it. Everything below talks
        to it through tk.call with the path instead.
        """
        popdown = self.root.tk.call("ttk::combobox::PopdownWindow", self.encoder_combo)
        return f"{popdown}.f.l"

    def _grey_unavailable_items(self):
        """Paint the dropdown list and colour unusable backends grey."""
        if not getattr(self, "encoder_availability", None):
            return
        try:
            path = self._dropdown_listbox_path()
        except Exception:
            return
        # The popdown Listbox is built by Tcl and is not reachable through ttk styles,
        # so it has to be painted directly. ttk re-applies its own options whenever the
        # dropdown opens, which is why this also runs from the <Map> handler.
        theme = self.theme
        try:
            self.root.tk.call(
                path, "configure",
                "-background", theme["sunken"],
                "-foreground", theme["text"],
                "-selectbackground", theme["accent"],
                "-selectforeground", theme["select_fg"],
                "-borderwidth", "0",
                "-highlightthickness", "1",
                "-highlightbackground", theme["border"],
                "-highlightcolor", theme["accent"],
            )
        except Exception:
            pass
        for index, backend in enumerate(ENCODER_BACKENDS):
            usable = self.encoder_availability.get(backend["key"], False)
            color = self.theme["text"] if usable else self.theme["text_dim"]
            try:
                self.root.tk.call(path, "itemconfigure", index, "-foreground", color)
            except Exception:
                # Items only exist after the dropdown has been opened once; the
                # <Map> handler installed by _bind_dropdown_events will retry then.
                return

    def _bind_dropdown_events(self):
        """Install dropdown handlers once - they must survive a failed recolor."""
        try:
            path = self._dropdown_listbox_path()
            # "bind" is a top-level Tcl command, not a widget subcommand, so the widget
            # path is its first argument.
            callback = self.root.register(self._on_dropdown_click)
            # ttk commits the pick on ButtonRelease-1 (see ttk::combobox::Release), so
            # that is the event that has to be vetoed - blocking Button-1 alone lets
            # the release go through and still selects the row.
            self.root.tk.call("bind", path, "<ButtonRelease-1>", f"{callback} %W %y")
            # ttk rebuilds the list items when the dropdown opens, which drops the
            # per-item colors, so recolor on <Map> too. Covers keyboard opening.
            recolor = self.root.register(lambda: self.root.after_idle(self._grey_unavailable_items))
            self.root.tk.call("bind", path, "<Map>", recolor)
        except Exception:
            pass

    def _on_dropdown_click(self, widget_path, y):
        """Refuse a click on a greyed-out entry; 'break' cancels ttk's own handling."""
        try:
            index = int(self.root.tk.call(widget_path, "nearest", y))
        except Exception:
            return ""
        if 0 <= index < len(ENCODER_BACKENDS):
            if not self.encoder_availability.get(ENCODER_BACKENDS[index]["key"]):
                self.root.bell()
                return "break"
        return ""

    def _on_encoder_selected(self, event=None):
        """Keep the selection on a usable backend even if it was set by keyboard."""
        label = self.encoder_var.get()
        backend = next((b for b in ENCODER_BACKENDS if b["label"] == label), None)
        if backend and self.encoder_availability.get(backend["key"]):
            self._last_valid_encoder = label
            if self._active_backend_key != backend["key"]:
                self._active_backend_key = backend["key"]
                self._log(self._t("log_encoder_switched", label=label))
                self._log_encoder_info()
            return
        if self._last_valid_encoder:
            self.encoder_var.set(self._last_valid_encoder)
            self.root.bell()

    def _on_quality_selected(self, event=None):
        """Remember the picked quality tier for the next batch and log its arguments."""
        label = self.quality_var.get()
        preset = next((p for p in QUALITY_PRESETS if self._t(p["label_key"]) == label), None)
        if preset is None:
            # Not one of ours (should not happen in a readonly box): restore it.
            self.quality_var.set(self._choice_label(QUALITY_BY_KEY, self.quality_key))
            return
        if preset["key"] == self.quality_key:
            return
        self.quality_key = preset["key"]
        self._log(self._t("log_quality_switched", label=label))
        self._log_encoder_info()
        self._save_settings()

    def _on_resolution_selected(self, event=None):
        """Remember the picked output resolution for the next batch and log it."""
        label = self.resolution_var.get()
        preset = next((p for p in RESOLUTION_PRESETS if self._t(p["label_key"]) == label), None)
        if preset is None:
            self.resolution_var.set(self._choice_label(RESOLUTION_BY_KEY, self.resolution_key))
            return
        if preset["key"] == self.resolution_key:
            return
        self.resolution_key = preset["key"]
        self._log(self._t("log_resolution_switched", label=label))
        self._log_encoder_info()
        self._save_settings()

    def _selected_backend_key(self):
        label = self.encoder_var.get()
        for backend in ENCODER_BACKENDS:
            if backend["label"] == label and self.encoder_availability.get(backend["key"]):
                return backend["key"]
        return None

    def _toggle_theme(self):
        self.theme_mode = "light" if self.theme_mode == "dark" else "dark"
        self.theme = apply_window_theme(self.root, self.theme_mode)
        self._style_native_widgets()
        self._draw_theme_icon(hover=True)
        self._refresh_list_rows()
        self._save_settings()

    def _style_native_widgets(self):
        """Re-apply colors to classic tk widgets, which the ttk theme cannot reach."""
        theme = self.theme
        self.listbox.configure(
            bg=theme["sunken"], fg=theme["text"],
            selectbackground=theme["accent"], selectforeground=theme["select_fg"],
            highlightbackground=theme["border"], highlightcolor=theme["accent"],
        )
        self.log_box.configure(
            bg=theme["sunken"], fg=theme["text"], insertbackground=theme["text"],
            selectbackground=theme["accent"], selectforeground=theme["select_fg"],
            highlightbackground=theme["border"], highlightcolor=theme["accent"],
        )
        self.tip_label.configure(foreground=theme["text_dim"])
        self.list_stats_label.configure(foreground=theme["text_dim"])
        # The output entry carries a state colour (red while the path is invalid).
        self.output_label.configure(foreground=self._output_colour())
        self.output_entry.configure(foreground=self._output_colour())
        # Greyed-out dropdown entries are painted with theme colors, so refresh them too.
        self._grey_unavailable_items()

    def _set_ui_busy(self, busy):
        self._busy = busy
        state = tk.DISABLED if busy else tk.NORMAL
        self.output_choose_btn.config(state=state)
        self.output_clear_btn.config(state=state)
        self.add_folder_btn.config(state=state)
        self.add_files_btn.config(state=state)
        self.load_list_btn.config(state=state)
        self.remove_btn.config(state=state)
        self.clear_btn.config(state=state)
        self._on_list_selection()
        self._refresh_list_stats()

    def _log(self, msg):
        self.log_box.config(state=tk.NORMAL)
        self.log_box.insert(tk.END, msg + "\n")
        self.log_box.see(tk.END)
        self.log_box.config(state=tk.DISABLED)

    # ------------------------------------------------------------- adding files

    def _add_paths(self, paths):
        """Append new sources and return (added, already listed) counts."""
        known = {os.path.normcase(p) for p in self.file_list}
        added = 0
        duplicates = 0
        for path in paths:
            path = os.path.normpath(path)
            key = os.path.normcase(path)
            if key in known:
                duplicates += 1
                continue
            known.add(key)
            self.file_list.append(path)
            self._row_state.setdefault(path, {"status": "pending"})
            self.listbox.insert(tk.END, self._row_text(path))
            added += 1
        self._refresh_list_stats()
        return added, duplicates

    def _videos_in_folder(self, folder):
        found = []
        for root_dir, _, files in os.walk(folder):
            for name in sorted(files):
                if os.path.splitext(name)[1].lower() in VIDEO_EXTS:
                    found.append(os.path.join(root_dir, name))
        return found

    def _add_folder(self):
        if self._busy:
            self._set_status("status_cannot_add")
            return
        folder = filedialog.askdirectory(title=self._t("fd_select_folder"))
        if not folder:
            return
        added, _ = self._add_paths(self._videos_in_folder(folder))
        self._set_status("status_added_folder", n=added)
        self._log(self._t("log_added_folder", path=folder, n=added))

    def _add_files(self):
        files = filedialog.askopenfilenames(
            title=self._t("fd_select_videos"),
            filetypes=[
                (self._t("fd_video_files"),
                 "*.mp4 *.mov *.mkv *.avi *.wmv *.flv *.webm *.m4v *.mts *.m2ts"),
                (self._t("fd_all_files"), "*.*"),
            ]
        )
        if not files:
            return
        added, _ = self._add_paths(files)
        self._set_status("status_added_files", n=added, total=len(self.file_list))
        self._log(self._t("log_added_files", n=added))

    def _on_drop(self, event):
        if self._busy:
            self._set_status("status_cannot_add")
            return
        try:
            # tk.splitlist is the only correct reader for a drop event: it keeps
            # paths with spaces in one piece and unescapes {..} groups.
            paths = list(self.root.tk.splitlist(event.data))
        except tk.TclError:
            paths = [event.data.strip("{}")]
        if not paths:
            return

        total_added = 0
        for path in paths:
            path = path.strip('"')
            if os.path.isdir(path):
                added, _ = self._add_paths(self._videos_in_folder(path))
                self._log(self._t("log_dropped_folder", path=path, n=added))
                total_added += added
            elif os.path.isfile(path):
                if path.lower().endswith(".txt"):
                    count_before = len(self.file_list)
                    self._load_list_file(path)
                    total_added += len(self.file_list) - count_before
                    continue
                if os.path.splitext(path)[1].lower() in VIDEO_EXTS:
                    added, _ = self._add_paths([path])
                    total_added += added

        self._set_status("status_added_drop", n=total_added, total=len(self.file_list))
        self._log(self._t("log_drop_complete", n=total_added))

    def _load_list(self):
        path = filedialog.askopenfilename(
            title=self._t("fd_select_list"),
            filetypes=[(self._t("fd_text_files"), "*.txt"), (self._t("fd_all_files"), "*.*")]
        )
        if not path:
            return
        self._load_list_file(path)

    def _load_list_file(self, path):
        entries = []
        try:
            with open(path, "r", encoding="utf-8") as f:
                for line in f:
                    line = line.strip()
                    if not line or line.startswith("#"):
                        continue
                    if not os.path.isabs(line):
                        base = os.path.dirname(path)
                        line = os.path.join(base, line)
                    if os.path.isfile(line):
                        entries.append(line)
            added, _ = self._add_paths(entries)
            self._set_status("status_loaded_files", n=added, path=path)
            self._log(self._t("log_loaded_list", path=path, n=added))
        except Exception as e:
            messagebox.showerror(self._t("mb_error_title"),
                                 self._t("mb_load_failed", err=e))

    def _remove_selected(self):
        if not self.file_list:
            return
        # Remove Selected removes the selection; with nothing selected it removes the
        # row under the keyboard focus, which is what people mean when they press it.
        selected = list(self.listbox.curselection())
        if not selected:
            active = self.listbox.index(tk.ACTIVE) if self.listbox.size() else None
            if active is not None and 0 <= active < len(self.file_list):
                selected = [active]
        if not selected:
            self._set_status("status_nothing_selected")
            return
        # Remove from back to front so indices stay valid
        removed = 0
        for idx in reversed(selected):
            if not (0 <= idx < len(self.file_list)):
                continue
            path = self.file_list.pop(idx)
            self._row_state.pop(path, None)
            self.listbox.delete(idx)
            removed += 1
        self._set_status("status_removed", n=removed, total=len(self.file_list))
        self._log(self._t("log_removed", n=removed))
        self._refresh_list_stats()
        self._on_list_selection()

    def _clear_list(self):
        if self._busy:
            self._set_status("status_cannot_add")
            return
        self.file_list.clear()
        self._row_state.clear()
        self.listbox.delete(0, tk.END)
        self._set_status("status_list_cleared")
        self._refresh_list_stats()
        self._on_list_selection()

    def _handle_initial_paths(self, paths):
        videos = []
        for p in paths:
            p = p.strip('"')
            if os.path.isdir(p):
                self._log(self._t("log_initial_folder", path=p))
                videos.extend(self._videos_in_folder(p))
            elif os.path.isfile(p):
                if p.lower().endswith(".txt"):
                    self._load_list_file(p)
                elif os.path.splitext(p)[1].lower() in VIDEO_EXTS:
                    videos.append(p)
        self._add_paths(videos)
        self._set_status("status_loaded_cmdline", n=len(self.file_list))

    def _start(self):
        if not self.file_list:
            messagebox.showwarning(self._t("mb_no_files_title"), self._t("mb_no_files_msg"))
            return
        if self.worker and self.worker.is_alive():
            messagebox.showinfo(self._t("mb_busy_title"), self._t("mb_busy_msg"))
            return

        # An emptied field falls back to the default folder rather than blocking.
        output_dir = resolve_output_dir(self.output_var.get())
        if not self.output_var.get().strip():
            self.output_var.set(output_dir)
        output_dir = os.path.normpath(output_dir)
        try:
            os.makedirs(output_dir, exist_ok=True)
        except OSError:
            messagebox.showerror(self._t("mb_output_failed_title"),
                                 self._t("mb_output_failed_msg", path=output_dir))
            self.output_entry.focus_set()
            return
        if not os.path.isdir(output_dir):
            messagebox.showerror(self._t("mb_output_failed_title"),
                                 self._t("mb_output_failed_msg", path=output_dir))
            return

        backend_key = self._selected_backend_key()
        if backend_key is None:
            messagebox.showwarning(self._t("mb_no_encoder_title"), self._t("mb_no_encoder_msg"))
            return

        # A file deleted since it was added would otherwise fail one by one.
        missing = [p for p in self.file_list if not os.path.isfile(p)]
        if missing:
            for path in missing:
                self._log(self._t("log_missing_source", path=path))
            self.file_list = [p for p in self.file_list if os.path.isfile(p)]
            self._row_state = {p: s for p, s in self._row_state.items() if p in self.file_list}
            self._refresh_list_rows()
            messagebox.showwarning(self._t("mb_missing_source_title"),
                                   self._t("mb_missing_source_msg", n=len(missing)))
            if not self.file_list:
                return

        # Snapshot for the worker thread - reading a Tk variable off the UI thread is not safe.
        # Quality and resolution are latched here too, so changing a picker mid-batch
        # only affects the next batch and never mixes settings inside one run.
        self._active_backend_key = backend_key
        self._active_quality_key = self.quality_key
        self._active_resolution_key = self.resolution_key
        self._active_output_dir = output_dir
        self._active_concurrency = self._concurrent_value()

        # The plan is fixed before anything starts, so no two files in this batch can
        # be written to the same name, and the log can say where every file goes.
        self._plan = plan_outputs(list(self.file_list), output_dir)
        for path in self.file_list:
            self._set_row(path, status="pending", pct=None, eta=None,
                          output=self._plan.get(path))

        # A brand-new event per batch: a Stop from the previous run must not leak in,
        # and an idempotent clear() would also erase a Stop pressed right after Start.
        self.stop_event = threading.Event()
        self._set_ui_busy(True)
        self._refresh_list_stats()
        self.worker = threading.Thread(target=self._convert_all, daemon=True)
        self.worker.start()

    def _stop(self):
        if not self.worker or not self.worker.is_alive():
            self._set_status("not_running")
            return
        self.stop_event.set()
        self._kill_running_processes()
        self._set_status("stopping")

    def _kill_running_processes(self):
        """Terminate every ffmpeg this batch started, and reap its work file."""
        with self._process_lock:
            running = list(self._processes.values())
            self._processes.clear()
        for proc, work_path in running:
            try:
                proc.terminate()
            except Exception:
                pass
            # Don't block the UI thread: wait for the process to let go in a thread.
            threading.Thread(target=self._reap_work_file, args=(proc, work_path),
                             daemon=True).start()

    def _reap_work_file(self, proc, path):
        try:
            proc.wait(timeout=10)
        except Exception:
            pass
        self._remove_work_file(path)

    def _remove_work_file(self, path):
        if not path:
            return
        for _ in range(10):
            try:
                if not os.path.exists(path):
                    return
                os.remove(path)
                return
            except OSError:
                # ffmpeg may still be shutting down and holding the file open.
                time.sleep(0.1)

    # --------------------------------------------------------------- conversion

    def _convert_all(self):
        """Worker thread: run the planned batch and report to the UI by callback."""
        stop_event = self.stop_event
        sources = list(self._plan.keys())
        total = len(sources)
        backend_key = self._active_backend_key
        quality_key = self._active_quality_key
        resolution_key = self._active_resolution_key
        backend = BACKENDS_BY_KEY.get(backend_key)
        label = backend["label"] if backend else "?"
        quality_label = self._choice_label(QUALITY_BY_KEY,
                                           quality_key if quality_key in QUALITY_BY_KEY else DEFAULT_QUALITY)
        resolution_label = self._choice_label(
            RESOLUTION_BY_KEY,
            resolution_key if resolution_key in RESOLUTION_BY_KEY else DEFAULT_RESOLUTION)

        self._ui_call(lambda: self.progress.config(maximum=total, value=0))
        self._ui_call(lambda: self._log(self._t(
            "log_start", total=total, n=self._active_concurrency, label=label,
            quality=quality_label, resolution=resolution_label)))
        self._ui_call(self._announce_output_folder)
        self._ui_call(lambda: self._refresh_list_stats())
        if backend and backend["codec"] == "libsvtav1":
            self._ui_call(lambda: self._log(self._t("log_cpu_slow")))
        self._ui_call(lambda: self._log(self._t("log_eta_note")))

        # Timing for the batch-level estimate: how far along each file is, in percent.
        started_at = time.monotonic()
        fraction = {source: 0.0 for source in sources}
        self._fraction = fraction
        self._batch_started = started_at

        def on_progress(source, pct, eta):
            fraction[source] = (pct or 0.0) / 100.0

        finished = {"count": 0}

        def process_one(source):
            self._ui_call(lambda s=source: self._set_row(s, status="running", pct=0, eta=None))
            self._ui_call(lambda s=source: self._log(self._t("log_queued", path=s)))
            result = self._convert_one(source, self._plan[source], backend_key, on_progress,
                                       quality_key, resolution_key)
            done, message = result[0], result[1]
            if stop_event.is_set():
                status = "pending"
            else:
                status = "done" if done else "failed"
            self._ui_call(lambda s=source, st=status: self._set_row(s, status=st,
                                                                   pct=None, eta=None))
            self._ui_call(lambda m=message: self._log(m))
            finished["count"] += 1
            count = finished["count"]
            self._ui_call(lambda: self.progress.config(value=count))
            self._ui_call(lambda c=count: self._set_status("processing", done=c, total=total))
            self._ui_call(lambda: self._refresh_list_stats())

        with ThreadPoolExecutor(max_workers=self._active_concurrency) as executor:
            futures = {}
            for source in sources:
                if stop_event.is_set():
                    self._ui_call(lambda: self._log(self._t("log_stop_requested")))
                    break
                futures[executor.submit(process_one, source)] = source
            for future in as_completed(futures):
                try:
                    future.result()
                except Exception as e:
                    self._ui_call(lambda err=e: self._log(str(err)))

        self._ui_call(self._finish_batch)

    def _announce_output_folder(self):
        """Log the destination plan once per batch, on the UI thread."""
        sources = list(self._plan.keys())
        output_dir = self._active_output_dir
        self._log(self._t("log_output_dir", path=output_dir))
        if output_dir and all(
                os.path.normcase(os.path.dirname(os.path.normpath(source))) ==
                os.path.normcase(os.path.normpath(output_dir)) for source in sources):
            self._log(self._t("log_output_overwrites"))
        for source in sources:
            self._log(self._t("log_output_planned", src=source, dst=self._plan[source]))

    def _ui_call(self, func):
        """Hand work to the Tk thread; the app may already be closing."""
        if self._closing:
            return
        try:
            self.root.after(0, func)
        except (RuntimeError, tk.TclError):
            pass

    def _finish_batch(self):
        if self._closing:
            return
        self._set_ui_busy(False)
        self._refresh_list_stats()
        if self.stop_event.is_set():
            self._set_status("stopped_by_user")
            if not self._closing:
                messagebox.showinfo(self._t("mb_stopped_title"), self._t("mb_stopped_msg"))
        else:
            self._set_status("done")
            if not self._closing:
                messagebox.showinfo(self._t("mb_done_title"), self._t("mb_done_msg"))

    def _convert_one(self, source, final_path, backend_key, on_progress,
                     quality_key=DEFAULT_QUALITY, resolution_key=DEFAULT_RESOLUTION):
        """Encode one file. Returns (ok, log message); never raises."""
        work_path = unique_work_path(final_path)
        cmd = ffmpeg_command(FFMPEG_CMD, source,
                             build_ffmpeg_args(backend_key, quality_key, resolution_key),
                             work_path)
        tracker = ProgressTracker()
        tracker.total = probe_duration(FFMPEG_CMD, source)
        errors = []
        # Run the encoder in the output folder: ffmpeg resolves a relative output
        # path against its own working directory, so leaving cwd to the caller's
        # choice would write "ep.mp4.av1part" somewhere else entirely and the rename
        # would then fail with "file not found".
        run_dir = os.path.dirname(os.path.normpath(final_path)) or None
        os.makedirs(run_dir or ".", exist_ok=True)
        last_reported = {"key": object()}

        def handle_line(line):
            pct, _position = tracker.feed(line)
            if pct is not None or tracker.position:
                # ffmpeg repeats the same counters on the next line (progress=...),
                # so only touch the UI when the number actually moved.
                if pct != last_reported["key"]:
                    last_reported["key"] = pct
                    on_progress(source, pct, None)
                    self._ui_call(lambda s=source, p=pct: self._update_running_row(s, p))
            elif line and "Duration:" not in line and not line.startswith(
                    ("frame=", "fps=", "stream_", "bitrate=", "total_size=", "out_time",
                     "speed=", "progress=", "dup_frames", "drop_frames")):
                errors.append(line)
            if pct is not None:
                self._report_batch_eta(source)

        def handle_stderr(line):
            # -loglevel error means anything on stderr is a real message.
            if line.strip():
                errors.append(line)

        try:
            creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
            proc = subprocess.Popen(
                cmd,
                cwd=run_dir,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                universal_newlines=True,
                encoding="utf-8",
                errors="replace",
                creationflags=creationflags,
            )
        except FileNotFoundError:
            return False, self._t("log_ffmpeg_missing", path=source)
        except OSError as e:
            return False, self._t("log_failed", path=source) + "\n%s" % e

        with self._process_lock:
            self._processes[source] = (proc, work_path)

        stderr_thread = threading.Thread(target=_read_lines, args=(proc.stderr, handle_stderr),
                                         daemon=True)
        stderr_thread.start()
        try:
            _read_lines(proc.stdout, handle_line)
            returncode = proc.wait()
        finally:
            stderr_thread.join(timeout=5)
            with self._process_lock:
                self._processes.pop(source, None)

        if self.stop_event.is_set():
            self._remove_work_file(work_path)
            return False, self._t("log_canceled", path=source)
        if returncode != 0:
            self._remove_work_file(work_path)
            detail = "".join(errors[-40:]).strip()
            return False, self._t("log_failed", path=source) + ("\n%s" % detail if detail else "")

        # Only a finished encode reaches this point, so the final name never points
        # at a half-written file. os.replace is atomic on one volume; across volumes
        # it falls back to a copy, which is still the right end state.
        try:
            os.makedirs(os.path.dirname(final_path) or ".", exist_ok=True)
            os.replace(work_path, final_path)
        except OSError:
            try:
                shutil.move(work_path, final_path)
            except OSError as e:
                self._remove_work_file(work_path)
                return False, self._t("log_replace_failed", path=final_path, err=e)
        return True, self._t("log_done", path=final_path)

    def _update_running_row(self, source, pct):
        if not self._busy:
            return
        pct = None if pct is None else int(pct)
        self._set_row(source, status="running", pct=pct)
        self._refresh_list_stats()

    def _report_batch_eta(self, source):
        """Throttled batch estimate: elapsed over fraction done, minus elapsed."""
        now = time.monotonic()
        if now - getattr(self, "_last_eta_update", 0.0) < 1.0:
            return
        self._last_eta_update = now
        fraction = getattr(self, "_fraction", {})
        if not fraction:
            return
        total_fraction = sum(fraction.values())
        if total_fraction <= 0.01:
            self._ui_call(lambda: self._set_status("status_eta_unknown"))
            return
        elapsed = now - getattr(self, "_batch_started", now)
        remaining = elapsed / total_fraction - elapsed
        pct = min(100, int(total_fraction / max(1, len(fraction)) * 100))
        self._ui_call(lambda p=pct, r=remaining: self._set_status(
            "status_eta", pct="%d%%" % p, eta=format_seconds(r)))

    # ------------------------------------------------------------------ closing

    def _on_close(self):
        """Stop a running batch and its ffmpeg children before the window goes."""
        if self._busy and self._asking_close:
            # Second close while the first dialog is still up: take that as "yes".
            self._kill_running_processes()
            return
        if self._busy:
            self._asking_close = True
            try:
                confirmed = messagebox.askyesno(self._t("mb_close_busy_title"),
                                                self._t("mb_close_busy_msg"))
            finally:
                self._asking_close = False
            if not confirmed:
                return
            self.stop_event.set()
            self._kill_running_processes()
        self._save_settings()
        self._closing = True
        try:
            self.root.destroy()
        except tk.TclError:
            pass


def main():
    _enable_dpi_awareness()
    initial = sys.argv[1:] if len(sys.argv) > 1 else None
    app = build_gui(initial_paths=initial)
    app.root.mainloop()


if __name__ == "__main__":
    main()
