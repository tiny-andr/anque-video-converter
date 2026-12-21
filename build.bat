@echo off
setlocal EnableExtensions
pushd "%~dp0"

echo [1/3] Checking the pinned ffmpeg binary ...
where python >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Python 3 was not found on PATH. It is only used to fetch ffmpeg.
    goto :fail
)
python "vendor\fetch_ffmpeg.py"
if errorlevel 1 (
    echo [ERROR] could not obtain vendor\ffmpeg\ffmpeg.exe
    goto :fail
)

echo.
echo [2/3] Building Anque Video Converter 1.0.4 with Rust + egui ...
where cargo >nul 2>nul
if errorlevel 1 (
    echo [ERROR] cargo was not found. Install Rust from https://rustup.rs first.
    goto :fail
)
cargo build --release --locked --features bundled
if errorlevel 1 (
    echo [ERROR] cargo build failed
    goto :fail
)

echo.
echo [3/3] Staging dist\ ...
if not exist "dist" mkdir "dist"
copy /Y "target\release\anque_video_converter.exe" "dist\anque_video_converter.exe" >nul
if errorlevel 1 (
    echo [ERROR] could not copy the executable into dist
    goto :fail
)
copy /Y "LICENSE" "dist\LICENSE.txt" >nul
copy /Y "vendor\ffmpeg\LICENSE" "dist\FFmpeg-LICENSE.txt" >nul
copy /Y "vendor\ffmpeg\README-ffmpeg.txt" "dist\FFmpeg-README.txt" >nul

echo.
echo [OK] dist\anque_video_converter.exe is ready. ffmpeg is embedded inside it.
echo      License notices are in dist\.
popd
exit /b 0

:fail
echo.
echo Build failed.
popd
exit /b 1