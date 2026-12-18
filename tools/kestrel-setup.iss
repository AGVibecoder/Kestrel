; Installer for Kestrel. Built by publish-github-release.py, which passes:
;   /DStage=<folder with the files to install> /DTag=v1.1 /DNumVersion=1.1.0.0 /DOutDir=... /DOutName=...
; Files are installed as they are; settings, saves and caches are never part of it.

#ifdef LocalGraphics
#define Product "Kestrel Graphics Local"
#else
#define Product "Kestrel 3.7.1"
#endif
#define Publisher "AGVibecoder"
#define Url "https://github.com/AGVibecoder/Kestrel"

[Setup]
#ifdef LocalGraphics
AppId={{28321D67-3AA2-47EF-84DD-F82B96C68546}
#else
AppId={{966F07B2-3622-4467-AD18-21D87C36FA0A}
#endif
AppName={#Product}
AppVersion={#Tag}
AppVerName=Kestrel {#Tag}
AppPublisher={#Publisher}
AppPublisherURL={#Url}
AppSupportURL={#Url}
VersionInfoVersion={#NumVersion}
VersionInfoProductName={#Product}
VersionInfoProductTextVersion={#Tag}
VersionInfoCompany={#Publisher}
VersionInfoDescription={#Product} installer
VersionInfoCopyright=GPL-3.0-or-later
OutputDir={#OutDir}
OutputBaseFilename={#OutName}
SetupIconFile=..\launcher\launcher.ico
UninstallDisplayIcon={app}\launcher.ico
UninstallDisplayName=Kestrel {#Tag}
LicenseFile=..\LICENSE
; The launcher writes its settings beside itself, so it goes in a folder the user owns.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#Product}
DisableDirPage=no
DisableProgramGroupPage=yes
DirExistsWarning=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

; The launcher links the files listed in bin\OptiScalerRuntime\shared.txt
; into that folder on the first OptiScaler launch; the uninstaller did not
; install them, so it removes them by name.
[UninstallDelete]
Type: filesandordirs; Name: "{app}\bin\OptiScalerRuntime"

[Icons]
Name: "{autoprograms}\{#Product}"; Filename: "{app}\Kestrel Launcher.exe"; WorkingDir: "{app}"; IconFilename: "{app}\launcher.ico"
Name: "{autodesktop}\{#Product}"; Filename: "{app}\Kestrel Launcher.exe"; WorkingDir: "{app}"; IconFilename: "{app}\launcher.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\Kestrel Launcher.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,Kestrel Launcher}"; Flags: nowait postinstall skipifsilent
; An update started by the launcher (/RELAUNCH=1) opens it again by itself.
Filename: "{app}\Kestrel Launcher.exe"; WorkingDir: "{app}"; Flags: nowait; Check: RelaunchAfterUpdate

[Code]
// The v1.0 launcher starts an update with: --update-dir "<its folder>" --wait-pid <id> --version <tag>
function OldUpdateDir: String;
var
  I: Integer;
begin
  Result := '';
  for I := 1 to ParamCount - 1 do
    if CompareText(ParamStr(I), '--update-dir') = 0 then
      Result := RemoveBackslashUnlessRoot(ParamStr(I + 1));
end;

function RelaunchAfterUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:RELAUNCH|0}') = '1');
end;

procedure InitializeWizard;
begin
  if OldUpdateDir <> '' then
    WizardForm.DirEdit.Text := OldUpdateDir;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (OldUpdateDir <> '') and ((PageID = wpLicense) or (PageID = wpSelectDir) or (PageID = wpSelectTasks));
end;
