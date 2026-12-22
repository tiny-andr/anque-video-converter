@echo off
setlocal EnableExtensions
pushd "%~dp0"

echo [1/4] Checking the pinned ffmpeg and libmpv runtimes ...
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
python "vendor\fetch_libmpv.py"
if errorlevel 1 (
    echo [ERROR] could not obtain vendor\libmpv\libmpv-2.dll
    goto :fail
)

set "APP_VERSION="
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do set "APP_VERSION=%%~v"
if not defined APP_VERSION (
    echo [ERROR] could not read the version from Cargo.toml
    goto :fail
)

echo.
echo [2/4] Building Anque Video Converter %APP_VERSION% with Rust + egui ...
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
echo [3/4] Staging dist\ ...
if not exist "dist" mkdir "dist"
copy /Y "target\release\anque_video_converter.exe" "dist\anque_video_converter.exe" >nul
if errorlevel 1 (
    echo [ERROR] could not copy the executable into dist
    goto :fail
)
copy /Y "LICENSE" "dist\LICENSE.txt" >nul
copy /Y "vendor\ffmpeg\LICENSE" "dist\FFmpeg-LICENSE.txt" >nul
copy /Y "vendor\ffmpeg\README-ffmpeg.txt" "dist\FFmpeg-README.txt" >nul
copy /Y "vendor\libmpv\libmpv-2.dll" "dist\libmpv-2.dll" >nul
if errorlevel 1 (
    echo [ERROR] could not copy libmpv-2.dll into dist
    goto :fail
)

echo.
echo [4/4] Building the Windows installer ...
set "ISCC_EXE="
if defined ISCC if exist "%ISCC%" set "ISCC_EXE=%ISCC%"
if not defined ISCC_EXE (
    where iscc >nul 2>nul
    if not errorlevel 1 set "ISCC_EXE=iscc.exe"
)
if not defined ISCC_EXE if exist "%USERPROFILE%\InnoSetup6\ISCC.exe" set "ISCC_EXE=%USERPROFILE%\InnoSetup6\ISCC.exe"
if not defined ISCC_EXE if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE (
    echo [ERROR] Inno Setup 6 was not found. Install it or set ISCC to the full path of ISCC.exe.
    goto :fail
)
"%ISCC_EXE%" /DMyAppVersion=%APP_VERSION% "installer\anque-video-converter.iss"
if errorlevel 1 (
    echo [ERROR] Inno Setup compilation failed
    goto :fail
)
set "INSTALLER=dist\AnqueVideoConverter-Setup-%APP_VERSION%.exe"
if not exist "%INSTALLER%" (
    echo [ERROR] installer was not produced: %INSTALLER%
    goto :fail
)

echo.
echo [OK] %INSTALLER% is ready.
echo      Update payload: dist\anque_video_converter.exe (ffmpeg is embedded inside it).
echo      License notices are in dist\.
popd
exit /b 0

:fail
echo.
echo Build failed.
popd
exit /b 1
