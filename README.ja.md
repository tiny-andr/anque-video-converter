# AV1 Batch Converter

[English](README.md) | [简体中文](README.zh-CN.md) | **日本語**

動画をまとめて AV1 に変換する Windows 用の小さなツールです。

![AV1 Batch Converter ダークテーマ](docs/screenshot-dark-ja.png)

## 機能

- **バッチ キュー** —— フォルダ追加、ファイル追加、ドラッグ＆ドロップ、`list.txt` の読み込み
- **アクセラレーター自動検出** —— NVIDIA / AMD / Intel / CPU を起動時に実測
- **並列変換** —— 同時 1〜16 ファイル
- **画質プリセットと出力解像度** —— 画質 高 / 中 / 低、解像度 元の解像度 / 4K / 1080P / 720P（縮小のみ、拡大しません）

## 動作環境

- Windows 10 または 11
- ffmpeg は exe に同梱済みなので、別途インストールは不要
  （exe の隣の `ffmpeg\` か `PATH` にあるものを優先して使います）
- ハードウェア アクセラレーションを使う場合は ffmpeg が扱える GPU
  （AV1 エンコードには新しいカードが必要: RTX 40 シリーズ、RX 7000 シリーズ、Arc 以降）

### 出力

既定の出力先は `%USERPROFILE%\Videos`（UI には完全なパスで表示）。変更でき、
選択は保存されます。変換結果はそこに書き込まれ、元ファイルは削除も変更もされません。命名:

- `.mp4` 以外の元ファイル → `<元の名前>.mp4`
- `.mp4` の元ファイル → `<元の名前>.av1.mp4`
- 同名あり → `<元の名前> (2).mp4`（上書きしません）

変換は `.av1part` の一時ファイル経由で、完了後に名前を変えるので、
途中で失敗しても中途半端なファイルは残りません。

## ソースからビルド

`av1_batch_converter.pyw` がプログラム全体です —— Python + tkinter で、
`pywinstyles`（任意、タイトルバーのテーマ用）と `tkinterdnd2`（ドラッグ＆ドロップ用）
以外に実行時依存はありません。

```bat
python -m pip install pyinstaller tkinterdnd2 pywinstyles
python vendor\fetch_ffmpeg.py
pyinstaller av1_batch_converter.spec --noconfirm --distpath dist --workpath build
```

`build.bat` でも同じことができます（先に ffmpeg を自動ダウンロードして検証します）。
生成物は `dist\av1_batch_converter.exe` です。

## ライセンス

[MIT](LICENSE)。同梱の ffmpeg は **GPLv3**（© FFmpeg developers）で、exe と一緒に配布されます。
