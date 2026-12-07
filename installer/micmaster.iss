#define AppVersion GetEnv("MICMASTER_VERSION")
#if AppVersion == ""
  #error Set MICMASTER_VERSION to the version being packaged.
#endif

[Setup]
AppId={{8E3A6C2B-5F1D-4B7E-9C2A-6D4F1E8B3A57}
AppName=MicMaster
AppVersion={#AppVersion}
AppVerName=MicMaster {#AppVersion}
AppPublisher=BarryAllen53
AppPublisherURL=https://github.com/BarryAllen53/micmaster
AppSupportURL=https://github.com/BarryAllen53/micmaster/issues
AppUpdatesURL=https://github.com/BarryAllen53/micmaster/releases
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\MicMaster
DefaultGroupName=MicMaster
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=micmaster-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE
UninstallDisplayIcon={app}\micmaster.exe
UninstallDisplayName=MicMaster
CloseApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\micmaster.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MicMaster"; Filename: "{app}\micmaster.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\MicMaster"; Filename: "{app}\micmaster.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\micmaster.exe"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,MicMaster}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\micmaster.exe"; Parameters: "--after-update {param:WAITPID|0}"; WorkingDir: "{app}"; Flags: nowait; Check: IsUpdate

[UninstallDelete]
Type: filesandordirs; Name: "{app}\update"
Type: files; Name: "{app}\micmaster.exe.old"

[Code]
const
  SYNCHRONIZE = $00100000;
  INSTANCE_MUTEX = 'Local\MicMaster.SingleInstance';

function OpenProcess(Access: Cardinal; Inherit: BOOL; Pid: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

function UpdatePid: Cardinal;
begin
  Result := StrToIntDef(ExpandConstant('{param:WAITPID|0}'), 0);
end;

function IsUpdate: Boolean;
begin
  Result := UpdatePid <> 0;
end;

function WaitForRunningCopy: Boolean;
begin
  Result := True;
  while CheckForMutexes(INSTANCE_MUTEX) do
  begin
    if SuppressibleMsgBox('MicMaster is running. Choose Exit MicMaster in its notification area menu, then choose Retry.', mbError, MB_RETRYCANCEL, IDCANCEL) = IDCANCEL then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

function InitializeSetup: Boolean;
var
  Handle: THandle;
begin
  if IsUpdate then
  begin
    Handle := OpenProcess(SYNCHRONIZE, False, UpdatePid);
    if Handle <> 0 then
    begin
      WaitForSingleObject(Handle, 30000);
      CloseHandle(Handle);
    end;
  end;
  Result := WaitForRunningCopy;
end;

function InitializeUninstall: Boolean;
begin
  Result := WaitForRunningCopy;
end;
