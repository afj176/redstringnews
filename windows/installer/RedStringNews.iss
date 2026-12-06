; The Windows installer for Red String News (Inno Setup 6). windows/package.ps1 builds it:
;   ISCC /DAppVersion=1.2.3 /DSource=<published app folder> /O<output folder> RedStringNews.iss
; It installs for the current user, with no administrator prompt, into
; %LOCALAPPDATA%\Programs\Red String News, adds a Start menu entry and an uninstaller, and
; installs a newer version over an older one. The newsroom's own data, in
; %LOCALAPPDATA%\RedStringNews (data.md 1.1), is never touched, not even by the uninstaller.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef Source
  #define Source "..\out\RedStringNews"
#endif

[Setup]
; Never change AppId: it is how Windows knows a new version replaces the installed one.
AppId={{8A794118-6246-48A8-892F-325588952317}
AppName=Red String News
AppVersion={#AppVersion}
AppVerName=Red String News {#AppVersion}
AppPublisher=Red String News
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\Red String News
DefaultGroupName=Red String News
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 version 1809 or later, which the Windows App SDK needs.
MinVersion=10.0.17763
SetupIconFile=..\RedString\Assets\newsroom.ico
UninstallDisplayIcon={app}\RedString.exe
UninstallDisplayName=Red String News
OutputBaseFilename=RedStringNews-windows-x64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Close a running copy (it may be in the notification area) before replacing its files.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Red String News"; Filename: "{app}\RedString.exe"
Name: "{autodesktop}\Red String News"; Filename: "{app}\RedString.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\RedString.exe"; Description: "{cm:LaunchProgram,Red String News}"; Flags: nowait postinstall skipifsilent
; An update from inside the app (updates.md 6.2) runs silently with /RELAUNCH=yes and opens the app again.
Filename: "{app}\RedString.exe"; Flags: nowait; Check: Relaunch

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|no}') = 'yes';
end;
