[Setup]
AppId={{8a7c41d3-2f95-4b10-9c4b-7d2e8f1a3c91}
AppName=ESP32 Hardware Monitor
AppVersion=2.0.4
AppPublisher=RD-MN
AppMutex=ESP32HardwareMonitorV2Mutex
DefaultDirName={autopf}\ESP32 Hardware Monitor
DefaultGroupName=ESP32 Hardware Monitor
AllowNoIcons=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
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

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""ESP32HWM_V2_AutoStart"" /f"; Flags: runhidden; RunOnceId: "RemoveAutoStartTask"
