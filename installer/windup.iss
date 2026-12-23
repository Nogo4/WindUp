; The installer of WindUp and its editor. Build it with `installer\build.ps1`.
;
; Everything goes in the user's own folders, so it never asks for administrator rights. It leaves
; the config and the settings of Windows alone. What starts with Windows is up to the editor; only
; uninstalling changes it.

#define Programs "..\target\release"
; From the program itself, so that `editor/Cargo.toml` stays the only place to change it.
#define Version GetStringFileInfo(Programs + "\windup-editor.exe", "ProductVersion")
#if Version == ""
  #error windup-editor.exe has no version: build it with installer\build.ps1
#endif

[Setup]
; Never change it: this is how an update finds the version already there.
AppId=WindUp
AppName=WindUp
AppVersion={#Version}
AppVerName=WindUp {#Version}
AppPublisher=Nogo4
AppPublisherURL=https://github.com/Nogo4/WindUp
AppSupportURL=https://github.com/Nogo4/WindUp/issues
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={autopf}\WindUp
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
; Windows 11
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Held by the editor (`editor/src/main.rs`), which may have changes that are not saved.
AppMutex=Local\WindUp.Editor
; WindUp is stopped below. Closed by Windows instead, it would leave the taskbar hidden.
CloseApplications=no
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\windup-editor.exe
UninstallDisplayName=WindUp
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=WindUp-Setup-{#Version}

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
en.StopFailed=WindUp is running and could not be stopped. Stop it, then try again.
fr.StopFailed=WindUp est en cours d'exécution et n'a pas pu être arrêté. Arrêtez-le, puis réessayez.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Side by side: the editor starts the `windup.exe` next to it.
Source: "{#Programs}\windup.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Programs}\windup-editor.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\editor\ui\fonts\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
; Only the editor, which starts and stops WindUp: alone, WindUp would open a terminal.
Name: "{autoprograms}\WindUp Editor"; Filename: "{app}\windup-editor.exe"
Name: "{autodesktop}\WindUp Editor"; Filename: "{app}\windup-editor.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\windup-editor.exe"; Description: "{cm:LaunchProgram,WindUp Editor}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Logs and the browser data of the editor. What WindUp still has to put back after a crash
; (`recovery.txt`, `wallpapers.toml`) stays, like the config.
Type: filesandordirs; Name: "{localappdata}\windup\editor"
Type: files; Name: "{localappdata}\windup\windup.log"
Type: files; Name: "{localappdata}\windup\transition.log"
Type: dirifempty; Name: "{localappdata}\windup"

[Code]
{ Asks WindUp to stop, and waits until the taskbar, the windows and the wallpapers are back. }
function StopWindUp: Boolean;
var
  Code: Integer;
  WindUp: String;
begin
  WindUp := ExpandConstant('{app}\windup.exe');
  Result := not FileExists(WindUp)
    or (Exec(WindUp, '--stop', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not StopWindUp then
    Result := CustomMessage('StopFailed');
end;

function InitializeUninstall: Boolean;
begin
  Result := StopWindUp;
  if not Result then
    SuppressibleMsgBox(CustomMessage('StopFailed'), mbError, MB_OK, IDOK);
end;

{ The editor may have put WindUp in what starts with Windows (`editor/src/startup.rs`). An entry
  for another copy, such as one built from the sources, stays. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command: String;
begin
  if (Step = usUninstall)
    and RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'WindUp', Command)
    and (Pos(Lowercase(ExpandConstant('"{app}\windup-editor.exe"')), Lowercase(Command)) = 1) then
  begin
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'WindUp');
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run', 'WindUp');
  end;
end;
