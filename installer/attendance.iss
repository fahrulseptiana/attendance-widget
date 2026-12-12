; Inno Setup script for the Attendance desktop widget.
;
; Build with installer\build.ps1 (recommended: it reads the version from
; Cargo.toml) or directly:
;   iscc /DAppVersion=1.0.0 installer\attendance.iss
; The setup executable lands in dist\.

#define AppName      "Attendance"
#define AppExeName   "attendance-widget.exe"
#define AppPublisher "Fahrul Septiana"
#define AppId        "{{6F1E4C5B-9A2D-4E7C-8F3B-2D5A1C9E4B70}}"

; Passed in by build.ps1; the fallback keeps a plain ISCC run working.
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppCopyright=© {#AppPublisher}
VersionInfoVersion={#AppVersion}
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppName} Setup
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExeName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename={#AppName}-{#AppVersion}-setup
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start {#AppName} when I sign in"; GroupDescription: "Startup:"; Flags: checkedonce
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce

[Files]
Source: "..\target\release\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; One entry directly in the current user's Start Menu — no program-group folder,
; and no uninstall shortcut (that lives in Settings -> Apps).
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
; Current user's desktop, unless the task is unticked.
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[InstallDelete]
; Earlier builds put the shortcut inside a Start Menu folder; drop it on upgrade.
Type: filesandordirs; Name: "{userprograms}\{#AppName}"

[Registry]
; Auto-start for the current user; removed again on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; \
    ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExeName}"" --autostart"; \
    Flags: uninsdeletevalue; Tasks: autostart
; Unticking the task (for example on reinstall) also removes an older entry.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; \
    ValueType: string; ValueName: "{#AppName}"; ValueData: ""; \
    Flags: deletevalue; Tasks: not autostart

[Run]
Filename: "{app}\{#AppExeName}"; Description: "Launch {#AppName}"; \
    Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Belt and braces: the uninstaller leaves the directory behind if anything kept
; a handle on it, so remove whatever is left.
Type: filesandordirs; Name: "{app}"

[UninstallRun]
; A running widget keeps its exe open, which would leave the install directory
; behind. Stop it before the files are removed. The command is best effort: if
; nothing is running, taskkill's error is ignored.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#AppExeName}"; \
    Flags: runhidden; RunOnceId: "StopWidget"

[Code]
{ The widget registers its notification app id and the attendance: protocol on
  startup; clean those up as well. The user's config in %APPDATA%\attendance-widget
  is deliberately left in place, it holds their form URLs. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\attendance');
    RegDeleteKeyIncludingSubkeys(
      HKCU, 'Software\Classes\AppUserModelId\Fahrul.Attendance.Widget');
  end;
end;
