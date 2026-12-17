; The Windows installer of a1pa (Inno Setup 6.6 or later), built by .github/workflows/release.yml.
;
; It installs exactly what tools/install.ps1 installs, by running that same script on the files it
; carries: a1pa.exe, a1pa-tui.exe and the dictation engine's libraries (transcribe.dll and the ggml
; modules) in %LOCALAPPDATA%\Programs\a1pa, the version before kept in "previous", the new one on
; trial (crates/engine/src/versions.rs), and the Start menu shortcut. One script, so an install by
; hand and an install by this program never differ. For the current user only: no administrator
; rights, no prompt.
;
; Compile: ISCC.exe /DFrom=<build folder> /DAppVersion=<version> /DFileVersion=<n.n.n> /O<out> a1pa.iss
; The build folder is the release build's (target\release): both programs and their libraries.

#if VER < EncodeVer(6, 6, 0)
  #error Inno Setup 6.6 or later is needed (its dark style and its captured output).
#endif
#ifndef From
  #error Pass the build folder: /DFrom=<target\release>.
#endif
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef FileVersion
  #define FileVersion "0.0.0"
#endif
#define Root AddBackslash(SourcePath) + "..\.."

[Setup]
; Never changes: Windows knows the installed a1pa by it.
AppId={{43E8E558-28CB-484F-A343-3180314F8A84}
AppName=a1pa
AppVersion={#AppVersion}
AppVerName=a1pa {#AppVersion}
AppPublisher=a1pa
VersionInfoVersion={#FileVersion}
; The folder tools/install.ps1 installs to; nothing to choose.
DefaultDirName={localappdata}\Programs\a1pa
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The uninstaller in a folder of its own: tools/install.ps1 and the way back of versions.rs take
; every program and library at the top of the folder for a part of the version.
UninstallFilesDir={app}\uninstall
UninstallDisplayIcon={app}\a1pa.exe
UninstallDisplayName=a1pa
SetupIconFile={#Root}\crates\app\assets\logo\a1pa.ico
WizardStyle=modern dynamic
WizardSizePercent=100
; The logo where the wizard would show its stock pictures (the sizes made by tools/logo.sh).
WizardSmallImageFile={#Root}\packaging\linux\icons\hicolor\64x64\apps\a1pa.png,{#Root}\packaging\linux\icons\hicolor\128x128\apps\a1pa.png
WizardSmallImageFileDynamicDark={#Root}\packaging\linux\icons\hicolor\64x64\apps\a1pa.png,{#Root}\packaging\linux\icons\hicolor\128x128\apps\a1pa.png
WizardImageFile={#Root}\packaging\linux\icons\hicolor\128x128\apps\a1pa.png
WizardImageFileDynamicDark={#Root}\packaging\linux\icons\hicolor\128x128\apps\a1pa.png
WizardImageStretch=no
; The language of Windows when it is French or English, without asking.
ShowLanguageDialog=auto
; Both programs share most of their code: one solid stream compresses it once.
Compression=lzma2/ultra64
SolidCompression=yes
; The script never stops a running a1pa: it renames it aside.
CloseApplications=no
RestartApplications=no
OutputBaseFilename=a1pa-{#AppVersion}-windows-x64-setup
SetupLogging=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
en.LaunchApp=Start a1pa
fr.LaunchApp=Lancer a1pa
en.InstallFailed=a1pa could not be installed. The version in place, if any, is unchanged.
fr.InstallFailed=a1pa n'a pas pu être installé. La version en place, s'il y en a une, est inchangée.
en.EarlierRunning=An earlier version of a1pa is running: quit it (Ctrl+Q, or Quit on its icon by the clock if its window is closed) and start a1pa again to use this one.
fr.EarlierRunning=Une version précédente d'a1pa est ouverte : quittez-la (Ctrl+Q, ou Quitter sur son icône près de l'horloge si sa fenêtre est fermée), puis relancez a1pa pour utiliser celle-ci.

[Files]
; Carried, never copied by Setup itself: tools/install.ps1 puts them in place.
Source: "{#Root}\tools\install.ps1"; Flags: dontcopy
Source: "{#From}\transcribe.dll"; Flags: dontcopy
Source: "{#From}\ggml*.dll"; Flags: dontcopy
Source: "{#From}\a1pa.exe"; Flags: dontcopy
Source: "{#From}\a1pa-tui.exe"; Flags: dontcopy

[Run]
Filename: "{app}\a1pa.exe"; Description: "{cm:LaunchApp}"; Flags: postinstall nowait skipifsilent; Check: not EarlierRunning

[UninstallDelete]
; The whole folder: the version, the one before, the trial marks, what was set aside. The
; conversations and the config live elsewhere and stay.
Type: filesandordirs; Name: "{app}"
Type: files; Name: "{userprograms}\a1pa.lnk"; Check: IsDefaultDir

[Code]
var
  Running: Boolean;

function IsDefaultDir: Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(ExpandConstant('{app}')),
    ExpandConstant('{localappdata}\Programs\a1pa')) = 0;
end;

function EarlierRunning: Boolean;
begin
  Result := Running;
end;

function Joined(const Lines: TArrayOfString): String;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to GetArrayLength(Lines) - 1 do
    if Trim(Lines[I]) <> '' then
      Result := Result + #13#10 + Lines[I];
end;

// The install itself, before Setup's own step: an error here stops Setup cleanly, with nothing
// registered, and the script has already undone every step it took.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Folder, Params: String;
  Code, I: Integer;
  Output: TExecOutput;
begin
  Result := '';
  ExtractTemporaryFiles('{tmp}\*');
  Folder := ExpandConstant('{tmp}');
  Params := '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + Folder +
    '\install.ps1" -NoBuild -From "' + Folder + '"';
  // Another folder (/DIR=, a test's): no shortcut, as the script does for -Dir.
  if not IsDefaultDir then
    Params := Params + ' -Dir "' + RemoveBackslashUnlessRoot(ExpandConstant('{app}')) + '"';
  if not ExecAndCaptureOutput(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    Params, Folder, SW_HIDE, ewWaitUntilTerminated, Code, Output) then
  begin
    Result := CustomMessage('InstallFailed') + #13#10#13#10 + SysErrorMessage(Code);
    exit;
  end;
  Log('install.ps1:' + Joined(Output.StdOut) + Joined(Output.StdErr));
  if Code <> 0 then
  begin
    Result := CustomMessage('InstallFailed') + #13#10 + Joined(Output.StdErr);
    exit;
  end;
  // The line tools/install.ps1 writes when a version runs from the folder.
  for I := 0 to GetArrayLength(Output.StdOut) - 1 do
    if Pos('An earlier version is running', Output.StdOut[I]) = 1 then
      Running := True;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpFinished) and Running then
  begin
    // The caption ends with a line break already: one more leaves a single blank line.
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10 +
      CustomMessage('EarlierRunning');
    WizardForm.AdjustLabelHeight(WizardForm.FinishedLabel);
  end;
end;

// Cancel cancels, without asking twice.
procedure CancelButtonClick(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  Confirm := False;
end;
