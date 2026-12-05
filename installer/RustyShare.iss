#ifndef AppVersion
  #error AppVersion must be set by publish.ps1
#endif
#ifndef ReleaseDir
  #error ReleaseDir must be set by publish.ps1
#endif
#define RustyShareAppId "3CC56F62-8A49-4963-80B3-CF95F68F5B05"

[Setup]
AppId={{{#RustyShareAppId}}
AppName=RustyShare
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisher=RustyShare
AppPublisherURL=https://github.com/fmoghaddampoor/RustyShare
DefaultDirName={localappdata}\Programs\RustyShare
DefaultGroupName=RustyShare
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UninstallDisplayIcon={app}\rustyshare.exe
OutputBaseFilename=RustyShare-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Dirs]
Name: "{app}"; BeforeInstall: UninstallPrevious

[Files]
Source: "{#ReleaseDir}\rustyshare.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ReleaseDir}\rustyshare-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\browser\manifest.json"; DestDir: "{app}\browser"; Flags: ignoreversion
Source: "..\browser\background.js"; DestDir: "{app}\browser"; Flags: ignoreversion

[Icons]
Name: "{group}\RustyShare"; Filename: "{app}\rustyshare.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\RustyShare"; Filename: "{app}\rustyshare.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\rustyshare.exe"; Flags: nowait; StatusMsg: "Starting RustyShare…"
Filename: "{win}\explorer.exe"; Parameters: "/select,""{group}\RustyShare.lnk"""; Description: "Show shortcut so you can pin it to Start"; Flags: nowait postinstall skipifsilent unchecked

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#RustyShareAppId}}_is1';
  SHCNE_UPDATEITEM = $00002000;
  SHCNF_PATHW = $0005;

procedure SHChangeNotify(EventId: Integer; Flags: Cardinal; Item1: String; Item2: Integer);
  external 'SHChangeNotify@shell32.dll stdcall';

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, ExpandConstant('{app}\rustyshare.exe'), 0);
    SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, ExpandConstant('{group}\RustyShare.lnk'), 0);
    SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, ExpandConstant('{userdesktop}\RustyShare.lnk'), 0);
  end;
end;

procedure RegisterExtraCloseApplicationsResources;
var
  PreviousDir: String;
begin
  if RegQueryStringValue(HKCU, UninstallKey, 'InstallLocation', PreviousDir) and (PreviousDir <> '') then
  begin
    PreviousDir := AddBackslash(PreviousDir);
    RegisterExtraCloseApplicationsResource(False, PreviousDir + 'rustyshare.exe');
    RegisterExtraCloseApplicationsResource(False, PreviousDir + 'rustyshare-mcp.exe');
  end;
end;

procedure UninstallPrevious;
var
  Uninstaller, PreviousDir: String;
  ExitCode, Attempt: Integer;
begin
  if not RegKeyExists(HKCU, UninstallKey) then
    Exit;

  if not RegQueryStringValue(HKCU, UninstallKey, 'UninstallString', Uninstaller) then
    RaiseException('The previous RustyShare installation has no registered uninstaller.');
  Uninstaller := RemoveQuotes(Uninstaller);
  if not FileExists(Uninstaller) then
    RaiseException('The previous RustyShare uninstaller could not be found.');

  PreviousDir := AddBackslash(ExtractFileDir(Uninstaller));
  Log('Uninstalling the previous RustyShare installation.');
  if not Exec(Uninstaller, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '',
    SW_HIDE, ewWaitUntilTerminated, ExitCode) then
    RaiseException('Could not run the previous RustyShare uninstaller: ' + SysErrorMessage(ExitCode));
  if ExitCode <> 0 then
    RaiseException('The previous RustyShare uninstaller exited with code ' + IntToStr(ExitCode) + '.');

  // The uninstaller can return before its temporary process has finished cleanup.
  for Attempt := 1 to 40 do
  begin
    if not RegKeyExists(HKCU, UninstallKey) and
       not FileExists(PreviousDir + 'rustyshare.exe') and
       not FileExists(PreviousDir + 'rustyshare-mcp.exe') then
    begin
      Log('The previous RustyShare installation was removed.');
      Exit;
    end;
    Sleep(250);
  end;
  RaiseException('The previous RustyShare installation could not be fully removed.');
end;
