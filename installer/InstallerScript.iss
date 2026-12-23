#define AppVersion "2.0.6"

[Setup]
AppId={{8a7c41d3-2f95-4b10-9c4b-7d2e8f1a3c91}
AppName=ESP32 Hardware Monitor
AppVersion={#AppVersion}
AppPublisher=RD-MN
DefaultDirName={code:GetDefaultDir}
UsePreviousAppDir=no
UsePreviousGroup=yes
UsePreviousTasks=yes
DefaultGroupName=ESP32 Hardware Monitor
AllowNoIcons=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=no
PrivilegesRequired=admin
OutputDir=..\dist\installer
OutputBaseFilename=ESP32_Hardware_Monitor_v2_Setup
SetupIconFile=..\assets\icon.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\esp32-hwm-host.exe

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
Type: filesandordirs; Name: "{app}\lhm-bridge"

[Files]
Source: "..\dist\release\esp32-hwm-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\release\lhm-bridge\*"; DestDir: "{app}\lhm-bridge"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\ESP32 Hardware Monitor"; Filename: "{app}\esp32-hwm-host.exe"
Name: "{group}\{cm:UninstallProgram,ESP32 Hardware Monitor}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\ESP32 Hardware Monitor"; Filename: "{app}\esp32-hwm-host.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\esp32-hwm-host.exe"; Description: "{cm:LaunchProgram,ESP32 Hardware Monitor}"; Flags: nowait postinstall skipifsilent shellexec
Filename: "{app}\esp32-hwm-host.exe"; Flags: nowait skipifnotsilent shellexec; Check: ShouldAutoRelaunchSilent

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""ESP32HWM_V2_AutoStart"" /f"; Flags: runhidden; RunOnceId: "RemoveAutoStartTask"

[Code]
const
  UNINST_SUBKEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8a7c41d3-2f95-4b10-9c4b-7d2e8f1a3c91}_is1';
  APP_WND_CLASS = 'ESP32HWM_MsgWnd';
  APP_MUTEX_NAME = 'ESP32HardwareMonitorV2Mutex';
  APP_EXE_NAME = 'esp32-hwm-host.exe';
  AUTOSTART_TASK_NAME = 'ESP32HWM_V2_AutoStart';
  NEW_VERSION = '{#AppVersion}';
  WM_CLOSE = $0010;
  PROCESS_TERMINATE = $0001;
  PROCESS_QUERY_LIMITED_INFORMATION = $1000;
  SYNCHRONIZE = $00100000;
  WAIT_OBJECT_0 = $00000000;
  MODE_FRESH = 0;
  MODE_UPDATE = 1;
  MODE_REINSTALL = 2;
  MODE_DOWNGRADE = 3;

function GetWindowThreadProcessId(hWnd: HWND; var lpdwProcessId: Cardinal): Cardinal;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function OpenProcess(dwDesiredAccess: Cardinal; bInheritHandle: BOOL; dwProcessId: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function QueryFullProcessImageNameW(hProcess: THandle; dwFlags: Cardinal; lpExeName: string; var lpdwSize: Cardinal): BOOL;
  external 'QueryFullProcessImageNameW@kernel32.dll stdcall';
function WaitForSingleObject(hHandle: THandle; dwMilliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function TerminateProcess(hProcess: THandle; uExitCode: Cardinal): BOOL;
  external 'TerminateProcess@kernel32.dll stdcall';
function CloseHandle(hObject: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

var
  DetectedDir: string;
  DetectedVersion: string;
  DetectedSource: string;
  IsExistingInstall: Boolean;
  HasCliDirOverride: Boolean;
  WasAppRunning: Boolean;
  InstallMode: Integer;

function TrimQuotes(S: string): string;
begin
  Result := Trim(S);
  while (Length(Result) >= 2) and (Result[1] = '"') and (Result[Length(Result)] = '"') do
    Result := Trim(Copy(Result, 2, Length(Result) - 2));
end;

function NormalizeDisplayVersion(Ver: string): string;
var
  I, Dots: Integer;
begin
  Result := Trim(Ver);
  Dots := 0;
  for I := 1 to Length(Result) do
    if Result[I] = '.' then
      Dots := Dots + 1;
  if (Dots = 3) and (Copy(Result, Length(Result) - 1, 2) = '.0') then
    Delete(Result, Length(Result) - 1, 2);
end;

function ReadExeVersion(Dir: string): string;
var
  Ver: string;
begin
  Result := '';
  if (Dir <> '') and GetVersionNumbersString(AddBackslash(Dir) + APP_EXE_NAME, Ver) then
    Result := NormalizeDisplayVersion(Ver);
end;

function HasDirCliParam(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    if CompareText(Copy(ParamStr(I), 1, 5), '/DIR=') = 0 then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

function TryReadRegistryKey(RootKey: Integer; var Dir, Ver: string): Boolean;
var
  RawDir, RawVer: string;
begin
  Result := False;
  RawDir := '';
  if not RegQueryStringValue(RootKey, UNINST_SUBKEY, 'Inno Setup: App Path', RawDir) then
    RegQueryStringValue(RootKey, UNINST_SUBKEY, 'InstallLocation', RawDir);
  RawDir := RemoveBackslashUnlessRoot(TrimQuotes(RawDir));
  if RawDir = '' then
    Exit;

  Dir := RawDir;
  RawVer := '';
  if not RegQueryStringValue(RootKey, UNINST_SUBKEY, 'DisplayVersion', RawVer) then
    RawVer := '';
  Ver := NormalizeDisplayVersion(RawVer);
  if Ver = '' then
    Ver := ReadExeVersion(Dir);
  Result := True;
end;

function TryDetectFromRegistry(var Dir, Ver: string): Boolean;
begin
  Result := TryReadRegistryKey(HKLM64, Dir, Ver);
  if not Result then
    Result := TryReadRegistryKey(HKLM32, Dir, Ver);
  if not Result then
    Result := TryReadRegistryKey(HKCU, Dir, Ver);
end;

function TryDetectFromRunningProcess(var Dir, Ver: string): Boolean;
var
  Hwnd: HWND;
  Pid, BufSize: Cardinal;
  ProcHandle: THandle;
  ExePath: string;
begin
  Result := False;
  Hwnd := FindWindowByClassName(APP_WND_CLASS);
  if Hwnd = 0 then
    Exit;

  Pid := 0;
  GetWindowThreadProcessId(Hwnd, Pid);
  if Pid = 0 then
    Exit;

  ProcHandle := OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, Pid);
  if ProcHandle = 0 then
    Exit;

  try
    BufSize := 1024;
    SetLength(ExePath, BufSize);
    if QueryFullProcessImageNameW(ProcHandle, 0, ExePath, BufSize) then
    begin
      SetLength(ExePath, BufSize);
      if (CompareText(ExtractFileName(ExePath), APP_EXE_NAME) = 0) and FileExists(ExePath) then
      begin
        Dir := RemoveBackslashUnlessRoot(ExtractFileDir(ExePath));
        Ver := ReadExeVersion(Dir);
        Result := Dir <> '';
      end;
    end;
  finally
    CloseHandle(ProcHandle);
  end;
end;

function TryDetectFromScheduledTask(var Dir, Ver: string): Boolean;
var
  Service, Folder, Task, Actions, Action: Variant;
  I, Count: Integer;
  ExePath: string;
begin
  Result := False;
  try
    Service := CreateOleObject('Schedule.Service');
    Service.Connect;
    Folder := Service.GetFolder('\');
    Task := Folder.GetTask(AUTOSTART_TASK_NAME);
    Actions := Task.Definition.Actions;
    Count := Actions.Count;
    for I := 1 to Count do
    begin
      Action := Actions.Item(I);
      try
        ExePath := TrimQuotes(Action.Path);
      except
        ExePath := '';
      end;
      if (ExePath <> '') and (CompareText(ExtractFileName(ExePath), APP_EXE_NAME) = 0) and FileExists(ExePath) then
      begin
        Dir := RemoveBackslashUnlessRoot(ExtractFileDir(ExePath));
        Ver := ReadExeVersion(Dir);
        Result := Dir <> '';
        Exit;
      end;
    end;
  except
    Result := False;
  end;
end;

procedure DetectExistingInstall();
var
  RegDir, RegVer, AltDir, AltVer: string;
  InstalledPacked, NewPacked: Int64;
  Cmp: Integer;
begin
  DetectedDir := '';
  DetectedVersion := '';
  DetectedSource := '';
  IsExistingInstall := False;
  HasCliDirOverride := HasDirCliParam();

  if TryDetectFromRegistry(RegDir, RegVer) then
  begin
    if FileExists(AddBackslash(RegDir) + APP_EXE_NAME) then
    begin
      DetectedDir := RegDir;
      DetectedVersion := RegVer;
      DetectedSource := 'registry';
      IsExistingInstall := True;
    end
    else if TryDetectFromRunningProcess(AltDir, AltVer) then
    begin
      DetectedDir := AltDir;
      DetectedVersion := AltVer;
      DetectedSource := 'running';
      IsExistingInstall := True;
    end
    else if TryDetectFromScheduledTask(AltDir, AltVer) then
    begin
      DetectedDir := AltDir;
      DetectedVersion := AltVer;
      DetectedSource := 'task';
      IsExistingInstall := True;
    end
    else
    begin
      DetectedDir := RegDir;
      DetectedVersion := RegVer;
      DetectedSource := 'registry';
      IsExistingInstall := True;
    end;
  end
  else if TryDetectFromRunningProcess(AltDir, AltVer) then
  begin
    DetectedDir := AltDir;
    DetectedVersion := AltVer;
    DetectedSource := 'running';
    IsExistingInstall := True;
  end
  else if TryDetectFromScheduledTask(AltDir, AltVer) then
  begin
    DetectedDir := AltDir;
    DetectedVersion := AltVer;
    DetectedSource := 'task';
    IsExistingInstall := True;
  end;

  if not IsExistingInstall then
    InstallMode := MODE_FRESH
  else if StrToVersion(DetectedVersion, InstalledPacked) and StrToVersion(NEW_VERSION, NewPacked) then
  begin
    Cmp := ComparePackedVersion(InstalledPacked, NewPacked);
    if Cmp < 0 then
      InstallMode := MODE_UPDATE
    else if Cmp = 0 then
      InstallMode := MODE_REINSTALL
    else
      InstallMode := MODE_DOWNGRADE;
  end
  else
    InstallMode := MODE_UPDATE;
end;

function InitializeSetup(): Boolean;
var
  Msg: string;
begin
  Result := True;
  DetectExistingInstall();
  if InstallMode = MODE_DOWNGRADE then
  begin
    Msg := 'ESP32 Hardware Monitor ' + DetectedVersion + ' is already installed at:' + #13#10 +
      DetectedDir + #13#10 + #13#10 + 'Do you want to downgrade to version ' + NEW_VERSION + '?';
    if SuppressibleMsgBox(Msg, mbConfirmation, MB_YESNO, IDNO) <> IDYES then
      Result := False;
  end;
end;

function GetDefaultDir(Param: string): string;
begin
  if IsExistingInstall and (DetectedDir <> '') then
    Result := DetectedDir
  else
    Result := ExpandConstant('{autopf}\ESP32 Hardware Monitor');
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;
  if IsExistingInstall and (not HasCliDirOverride) then
  begin
    if (PageID = wpSelectDir) or (PageID = wpSelectProgramGroup) or (PageID = wpSelectTasks) then
      Result := True;
  end;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if IsExistingInstall and (CurPageID = wpReady) then
  begin
    case InstallMode of
      MODE_UPDATE:
        begin
          WizardForm.PageNameLabel.Caption := 'Update ESP32 Hardware Monitor';
          WizardForm.PageDescriptionLabel.Caption := 'Existing installation detected. Click Update to upgrade in place.';
          WizardForm.ReadyLabel.Caption := 'Click Update to continue upgrading your installation.';
          WizardForm.NextButton.Caption := '&Update';
        end;
      MODE_REINSTALL:
        begin
          WizardForm.PageNameLabel.Caption := 'Reinstall / Repair ESP32 Hardware Monitor';
          WizardForm.PageDescriptionLabel.Caption := 'Version ' + NEW_VERSION + ' is already installed. Click Reinstall to repair files in place.';
          WizardForm.ReadyLabel.Caption := 'Click Reinstall to continue repairing your installation.';
          WizardForm.NextButton.Caption := '&Reinstall';
        end;
      MODE_DOWNGRADE:
        begin
          WizardForm.PageNameLabel.Caption := 'Downgrade ESP32 Hardware Monitor';
          WizardForm.PageDescriptionLabel.Caption := 'Click Downgrade to replace the installed version in place.';
          WizardForm.ReadyLabel.Caption := 'Click Downgrade to continue replacing your installation.';
          WizardForm.NextButton.Caption := '&Downgrade';
        end;
    end;
  end;
end;

function UpdateReadyMemo(
  Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: string
): string;
var
  ActionLine, SourceNote, S: string;
begin
  if not IsExistingInstall then
  begin
    S := '';
    if MemoDirInfo <> '' then
      S := S + MemoDirInfo + NewLine + NewLine;
    if MemoGroupInfo <> '' then
      S := S + MemoGroupInfo + NewLine + NewLine;
    if MemoTasksInfo <> '' then
      S := S + MemoTasksInfo;
    Result := Trim(S);
    Exit;
  end;

  case InstallMode of
    MODE_UPDATE:
      begin
        if DetectedVersion <> '' then
          ActionLine := 'Update v' + DetectedVersion + ' -> v' + NEW_VERSION
        else
          ActionLine := 'Update to v' + NEW_VERSION;
      end;
    MODE_REINSTALL:
      ActionLine := 'Reinstall / Repair v' + NEW_VERSION;
    MODE_DOWNGRADE:
      ActionLine := 'Downgrade v' + DetectedVersion + ' -> v' + NEW_VERSION;
  else
    ActionLine := 'Install v' + NEW_VERSION;
  end;

  SourceNote := '';
  if DetectedSource = 'running' then
    SourceNote := ' (detected via running application)'
  else if DetectedSource = 'task' then
    SourceNote := ' (detected via Windows scheduled task)';

  S := 'Action:' + NewLine + Space + ActionLine + NewLine + NewLine;
  S := S + 'Install location:' + NewLine + Space + WizardDirValue + SourceNote + NewLine + NewLine;
  S := S + 'Settings:' + NewLine + Space + 'Preserved (config.json untouched)';

  if (FindWindowByClassName(APP_WND_CLASS) <> 0) or CheckForMutexes(APP_MUTEX_NAME) then
    S := S + NewLine + NewLine + 'Running application:' + NewLine + Space +
      'ESP32 Hardware Monitor will be closed automatically and relaunched after installation.';

  Result := S;
end;

function StopRunningApp(var ClosedAny: Boolean): Boolean;
var
  Attempt, WaitedMs: Integer;
  Hwnd: HWND;
  Pid: Cardinal;
  ProcHandle: THandle;
begin
  ClosedAny := (FindWindowByClassName(APP_WND_CLASS) <> 0) or CheckForMutexes(APP_MUTEX_NAME);

  for Attempt := 1 to 3 do
  begin
    Hwnd := FindWindowByClassName(APP_WND_CLASS);
    if Hwnd = 0 then
      Break;

    Pid := 0;
    GetWindowThreadProcessId(Hwnd, Pid);
    ProcHandle := 0;
    if Pid <> 0 then
      ProcHandle := OpenProcess(SYNCHRONIZE or PROCESS_TERMINATE or PROCESS_QUERY_LIMITED_INFORMATION, False, Pid);

    PostMessage(Hwnd, WM_CLOSE, 0, 0);

    if ProcHandle <> 0 then
    begin
      try
        if WaitForSingleObject(ProcHandle, 6000) <> WAIT_OBJECT_0 then
        begin
          TerminateProcess(ProcHandle, 0);
          WaitForSingleObject(ProcHandle, 3000);
        end;
      finally
        CloseHandle(ProcHandle);
      end;
    end
    else
    begin
      WaitedMs := 0;
      while (WaitedMs < 3000) and (FindWindowByClassName(APP_WND_CLASS) <> 0) do
      begin
        Sleep(150);
        WaitedMs := WaitedMs + 150;
      end;
    end;
  end;

  if ClosedAny then
    Sleep(400);

  WaitedMs := 0;
  while (WaitedMs < 2000) and CheckForMutexes(APP_MUTEX_NAME) do
  begin
    Sleep(200);
    WaitedMs := WaitedMs + 200;
  end;

  Result := (not CheckForMutexes(APP_MUTEX_NAME)) and (FindWindowByClassName(APP_WND_CLASS) = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
begin
  if not StopRunningApp(WasAppRunning) then
    Result := 'ESP32 Hardware Monitor is still running and could not be closed automatically. Please close it from the system tray and click Retry.'
  else
    Result := '';
end;

function InitializeUninstall(): Boolean;
var
  DummyClosed: Boolean;
begin
  Result := StopRunningApp(DummyClosed);
  if not Result then
    SuppressibleMsgBox(
      'ESP32 Hardware Monitor is still running and could not be closed automatically. Please exit it from the system tray and run Uninstall again.',
      mbError, MB_OK, IDOK
    );
end;

function ShouldAutoRelaunchSilent(): Boolean;
begin
  Result := WasAppRunning;
end;
