#ifndef AppVersion
  #error AppVersion must be set by publish.ps1
#endif
#ifndef ReleaseDir
  #error ReleaseDir must be set by publish.ps1
#endif

[Setup]
AppId={{3CC56F62-8A49-4963-80B3-CF95F68F5B05}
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
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#ReleaseDir}\rustyshare.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ReleaseDir}\rustyshare-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\RustyShare"; Filename: "{app}\rustyshare.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\RustyShare"; Filename: "{app}\rustyshare.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\rustyshare.exe"; Description: "Launch RustyShare"; Flags: nowait postinstall skipifsilent
