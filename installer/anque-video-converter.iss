; Anque Video Converter installer script
; Build: build.bat (passes /DMyAppVersion=<version>) or:
; "C:\Users\Administrator\InnoSetup6\ISCC.exe" /DMyAppVersion=1.0.4 installer\anque-video-converter.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif

#define MyAppName "Anque Video Converter"
#define MyAppExe "anque_video_converter.exe"
#define MyAppPublisher "tiny-andr"
#define MyAppURL "https://github.com/tiny-andr/anque-video-converter"
#define MyAppMenuLabel "使用 Anque Video Converter 打开"

[Setup]
AppId={{2BDCDC4F-F882-4B95-A8E9-E55921A010BD}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=AnqueVideoConverter-Setup-{#MyAppVersion}
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExe}
UninstallDisplayName={#MyAppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no
VersionInfoCompany={#MyAppPublisher}
VersionInfoProductName={#MyAppName}
VersionInfoDescription={#MyAppName} Installer
VersionInfoVersion={#MyAppVersion}
VersionInfoCopyright=MIT License. Bundles FFmpeg (GPLv3) by FFmpeg developers.

[Languages]
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\{#MyAppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\FFmpeg-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\FFmpeg-README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

; Per-user Explorer verbs for the same ten video extensions the app imports.
; The app refreshes these on launch (portable/moved copies included); the
; installer also makes them available before first launch and removes only our
; own AnqueVideoConverter.Open key on uninstall. Explorer passes one selected
; file per launched process; --shell-open hands every path to one window.
[Registry]
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mp4\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mp4\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mp4\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mp4\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mov\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mov\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mov\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mov\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mkv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mkv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mkv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mkv\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.avi\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.avi\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.avi\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.avi\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wmv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wmv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wmv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.wmv\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flv\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.flv\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.webm\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.webm\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.webm\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.webm\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4v\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4v\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4v\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m4v\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.mts\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m2ts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: ""; ValueData: "{#MyAppMenuLabel}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m2ts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m2ts\shell\AnqueVideoConverter.Open"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#MyAppExe},0"
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.m2ts\shell\AnqueVideoConverter.Open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" --shell-open ""%1"""; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
