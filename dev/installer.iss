; The installer: NimbleBar-<version>-Setup.exe, made by Inno Setup.
; dev\installer.cmd builds it, from the contents of the release zip, so both
; downloads hold the same files.
;
; It installs for the current user only and asks for no administrator
; rights. The folder is under %LOCALAPPDATA%\Programs because NimbleBar
; keeps its settings beside its exe and must be able to write there.

#ifndef Version
  #error Run dev\installer.cmd, which gives the version and the files
#endif

[Setup]
; src\win\update.rs has the same id: an update shows its version in Windows'
; list of installed apps. Never change it.
AppId={{C152B838-0264-44AA-BB98-ACC2638E07D9}
AppName=NimbleBar
AppVersion={#Version}
AppVerName=NimbleBar {#Version}
AppPublisher=SoftFreedom
AppPublisherURL=https://github.com/SoftFreedom/NimbleBar
AppUpdatesURL=https://github.com/SoftFreedom/NimbleBar/releases
AppCopyright=Copyright (C) 2026 SoftFreedom
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\NimbleBar
DisableProgramGroupPage=yes
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName=NimbleBar
UninstallDisplayIcon={app}\nimblebar.exe
; NimbleBar is closed below, by itself, so that Windows' taskbar comes back.
CloseApplications=no
RestartApplications=no
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\nimblebar.ico
; "Start with Windows" may have been changed in NimbleBar since: a newer
; version only turns it on if asked again, and never off.
UsePreviousTasks=no
OutputDir={#Output}
OutputBaseFilename=NimbleBar-{#Version}-Setup

[Tasks]
Name: startup; Description: "Start NimbleBar with &Windows"; Flags: unchecked

[Files]
; As an update does it (src\update.rs, "place"): programs, documents and
; licences are replaced, examples and scripts only added, and nothing in
; settings is ever overwritten. Settings and scripts, which the user may have
; changed, are removed only if they say so (below).
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs
Source: "{#Files}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs
Source: "{#Files}\examples\*"; DestDir: "{app}\examples"; Flags: onlyifdoesntexist recursesubdirs
Source: "{#Files}\battery-scripts\*"; DestDir: "{app}\battery-scripts"; Flags: onlyifdoesntexist recursesubdirs uninsneveruninstall
Source: "{#Files}\phone\*"; DestDir: "{app}\phone"; Flags: onlyifdoesntexist recursesubdirs uninsneveruninstall
Source: "{#Files}\settings\*"; DestDir: "{app}\settings"; Flags: onlyifdoesntexist recursesubdirs uninsneveruninstall

[Icons]
Name: "{userprograms}\NimbleBar"; Filename: "{app}\nimblebar.exe"

[Registry]
; The same value NimbleBar's own "Start with Windows" writes
; (src\win\autostart.rs). Removed below, since NimbleBar may have written it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "NimbleBar"; ValueData: """{app}\nimblebar.exe"""; Tasks: startup

[Run]
Filename: "{app}\nimblebar.exe"; Description: "Start NimbleBar now"; Flags: postinstall nowait skipifsilent

[UninstallDelete]
; Files a later version brought with an update.
Type: filesandordirs; Name: "{app}\docs"
Type: filesandordirs; Name: "{app}\licenses"
Type: filesandordirs; Name: "{app}\nimblebar-update"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

var
  DeleteSettings: Boolean;

{ Quit the NimbleBar in this folder and give Windows' taskbar back. }
procedure CloseNimbleBar;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\nimblebar.exe')) then
    Exec(ExpandConstant('{app}\nimblebar.exe'), '--close-for-setup', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ Whether a folder is NimbleBar's own: new, empty, or with NimbleBar or the
  settings of an earlier one in it. Uninstalling deletes whole folders in it
  (docs, licenses), so it must never be one with somebody's files. }
function OursOrEmpty(Dir: String): Boolean;
var
  Found: TFindRec;
begin
  Result := FileExists(AddBackslash(Dir) + 'nimblebar.exe') or
    FileExists(AddBackslash(Dir) + 'settings\nimblebar.ini') or
    DirExists(AddBackslash(Dir) + 'settings\pin-sets') or
    FileExists(AddBackslash(Dir) + 'settings\icons\Put your icons here.txt');
  if Result then
    Exit;
  Result := True;
  if FindFirst(AddBackslash(Dir) + '*', Found) then
  try
    repeat
      if (Found.Name <> '.') and (Found.Name <> '..') then
        Result := False;
    until not Result or not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

function NotOurs(Dir: String): String;
begin
  Result := 'There are other files in ' + Dir + '.' + #13#10#13#10 +
    'NimbleBar needs a folder of its own. Choose an empty or a new one.';
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := (CurPageID <> wpSelectDir) or OursOrEmpty(WizardDirValue);
  if not Result then
    MsgBox(NotOurs(WizardDirValue), mbError, MB_OK);
end;

{ Asked again here for a silent install, which has no pages. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not OursOrEmpty(ExpandConstant('{app}')) then
    Result := NotOurs(ExpandConstant('{app}'))
  else
    CloseNimbleBar;
end;

{ Remove "Start with Windows", unless it starts another copy. }
procedure RemoveStartup;
var
  Value: String;
begin
  if RegQueryStringValue(HKCU, RunKey, 'NimbleBar', Value) then
    if CompareText(RemoveQuotes(Trim(Value)), ExpandConstant('{app}\nimblebar.exe')) = 0 then
      RegDeleteValue(HKCU, RunKey, 'NimbleBar');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
  begin
    CloseNimbleBar;
    RemoveStartup;
    { "No" is what Enter chooses, and what an uninstall without questions does. }
    if DirExists(ExpandConstant('{app}\settings')) or DirExists(ExpandConstant('{app}\data')) then
      DeleteSettings := SuppressibleMsgBox('Delete your NimbleBar settings too?' + #13#10#13#10 +
        'That is everything in the "settings" and "data" folders: your pins, icons and settings, and the saved Home Assistant token and Hue key.' + #13#10#13#10 +
        'The scripts in "battery-scripts" and "phone" go with them.' + #13#10#13#10 +
        'Choose No to keep them in ' + ExpandConstant('{app}') + '.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES;
  end;
  if (Step = usPostUninstall) then
  begin
    if DeleteSettings then
    begin
      DelTree(ExpandConstant('{app}\settings'), True, True, True);
      DelTree(ExpandConstant('{app}\data'), True, True, True);
      DelTree(ExpandConstant('{app}\battery-scripts'), True, True, True);
      DelTree(ExpandConstant('{app}\phone'), True, True, True);
    end;
    { Goes only if it is empty. }
    RemoveDir(ExpandConstant('{app}'));
  end;
end;
