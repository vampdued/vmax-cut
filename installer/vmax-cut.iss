; VMAX Cut v3 — Per-User Windows Installer (Inno Setup 6)
; See docs/adr/0006-inno-installer-and-github-updater.md for design decisions.

#ifndef MyAppVersion
  #define MyAppVersion "3.0.0"
#endif
#ifndef MyNumericVersion
  #define MyNumericVersion "3.0.0.0"
#endif
#ifndef StageDir
  #define StageDir "..\dist\installer-stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "VMAXCut-v" + MyAppVersion + "-win64-setup"
#endif

#define MyAppName "VMAX Cut"
#define MyAppPublisher "VMAX Cut"
#define MyAppURL "https://github.com/vampdued/vmax-cut"
#define MyAppExeName "vmax-cut.exe"

[Setup]
; Permanent AppId GUID — never change across versions so upgrades replace cleanly in-place.
AppId={{7B6F8A2E-9D14-4C3B-8F02-2C9E5A14B8D1}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
VersionInfoVersion={#MyNumericVersion}
VersionInfoTextVersion={#MyAppVersion}
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyNumericVersion}
VersionInfoProductTextVersion={#MyAppVersion}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\brand\vmax-cut.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
CloseApplications=yes
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assocproject"; Description: "Associate .vmaxcut project files with VMAX Cut"; GroupDescription: "Windows Explorer integration:"
Name: "openwithvideo"; Description: "Register ""Open with VMAX Cut"" for video files (.mp4, .mkv, .mov, .webm, .avi, .ts)"; GroupDescription: "Windows Explorer integration:"; Flags: unchecked

[Files]
; NOTE: Never create a sibling data/ folder inside {app} — config.rs uses data/ presence to activate Portable Mode.
Source: "{#StageDir}\vmax-cut.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\assets\brand\*"; DestDir: "{app}\assets\brand"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Classes\.vmaxcut"; ValueType: string; ValueName: ""; ValueData: "VMAXCut.Project"; Flags: uninsdeletevalue; Tasks: assocproject
Root: HKCU; Subkey: "Software\Classes\VMAXCut.Project"; ValueType: string; ValueName: ""; ValueData: "VMAX Cut Project"; Flags: uninsdeletekey; Tasks: assocproject
Root: HKCU; Subkey: "Software\Classes\VMAXCut.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppExeName},0"; Tasks: assocproject
Root: HKCU; Subkey: "Software\Classes\VMAXCut.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: assocproject
Root: HKCU; Subkey: "Software\Classes\Applications\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\Applications\vmax-cut.exe\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppExeName},0"; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\Applications\vmax-cut.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.mp4\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.mkv\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.mov\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.webm\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.avi\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo
Root: HKCU; Subkey: "Software\Classes\.ts\OpenWithList\vmax-cut.exe"; Flags: uninsdeletekey; Tasks: openwithvideo

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Flags: nowait postinstall; Check: ShouldRelaunchAfterUpdate

[Code]
function ShouldRelaunchAfterUpdate(): Boolean;
begin
  Result := Pos('/VMAXUPDATE', UpperCase(GetCmdTail())) > 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  RoamingDir: string;
  LocalCacheDir: string;
begin
  if (CurUninstallStep = usPostUninstall) and (not UninstallSilent()) then
  begin
    RoamingDir := ExpandConstant('{userappdata}\vmax-cut');
    LocalCacheDir := ExpandConstant('{localappdata}\vmax-cut');
    if DirExists(RoamingDir) or DirExists(LocalCacheDir) then
    begin
      if MsgBox(
        'Do you also want to delete your VMAX Cut settings, recent files, and cached data?'#13#10#13#10 +
        'Choose No to keep your preferences for a future reinstall.',
        mbConfirmation,
        MB_YESNO or MB_DEFBUTTON2
      ) = IDYES then
      begin
        if DirExists(RoamingDir) then
          DelTree(RoamingDir, True, True, True);
        if DirExists(LocalCacheDir) then
          DelTree(LocalCacheDir, True, True, True);
      end;
    end;
  end;
end;
