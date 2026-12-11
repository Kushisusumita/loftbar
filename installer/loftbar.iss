; The installer: built with Inno Setup by the release workflow.
;   ISCC /DAppVersion=0.1.0 installer\loftbar.iss
; It installs for the current user only, into a folder that user can write to, because
; Loftbar updates itself in place. No administrator rights are asked for.

#ifndef AppVersion
  #error Pass the version on the command line: /DAppVersion=x.y.z
#endif

[Setup]
; The same identifier is named in crates/app/src/update.rs, which keeps the version
; Windows lists for the program true after it has updated itself.
AppId={{6F3D9B52-41C7-4E0B-9A5E-2D7C8B1F0A63}
AppName=Loftbar
AppVersion={#AppVersion}
AppPublisher=Kushisusumita
AppPublisherURL=https://github.com/Kushisusumita/loftbar
AppSupportURL=https://github.com/Kushisusumita/loftbar/issues
AppUpdatesURL=https://github.com/Kushisusumita/loftbar/releases
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Loftbar
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
OutputDir=..\dist
OutputBaseFilename=loftbar-setup
SetupIconFile=..\crates\app\assets\loftbar.ico
UninstallDisplayIcon={app}\loftbar.exe
UninstallDisplayName=Loftbar
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; A copy that is running is asked to close before its file is replaced.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "autostart"; Description: "{cm:AutoStartProgram,Loftbar}"; Flags: unchecked

[Files]
Source: "..\target\release\loftbar.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Loftbar"; Filename: "{app}\loftbar.exe"

[Registry]
; The same value Loftbar's own "Start with Windows" switch writes.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Loftbar"; ValueData: """{app}\loftbar.exe"""; Tasks: autostart

[Run]
Filename: "{app}\loftbar.exe"; Description: "{cm:LaunchProgram,Loftbar}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Ask the running copy to save its settings and leave before its file is removed.
Filename: "{app}\loftbar.exe"; Parameters: "--quit"; Flags: runhidden; RunOnceId: "LoftbarQuit"

[Code]
// Removes the "start with Windows" entry on uninstall, but only if it starts the copy
// being removed: a portable copy elsewhere keeps its own.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  if CurUninstallStep = usUninstall then
    if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Loftbar', Command) then
      if Pos(Lowercase(ExpandConstant('{app}')), Lowercase(Command)) > 0 then
        RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Loftbar');
end;
