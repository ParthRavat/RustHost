; Wolfkrypt Host Installer Script
; Inno Setup 6.x

#define MyAppName "Wolfkrypt Host"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "Wolfkrypt"
#define MyAppURL "https://wolfkrypt.com"
#define MyAppExeName "wolfkrypt-host.exe"

[Setup]
; Application info
AppId={{A1B2C3D4-E5F6-7890-ABCD-EF1234567890}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}

; Installation settings
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE
OutputDir=Output
OutputBaseFilename=WolfkryptSetup
SetupIconFile=..\assets\icon.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern

; Architecture
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

; Privileges
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog

; Uninstaller
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startmenu"; Description: "Create Start Menu shortcut"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
; Main executable
Source: "..\dist\wolfkrypt-host.exe"; DestDir: "{app}"; Flags: ignoreversion

; FFmpeg DLLs
Source: "..\dist\avcodec-*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\avformat-*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\avutil-*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\swresample-*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\swscale-*.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\avdevice-*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\avfilter-*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\postproc-*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

; SDL2 DLL (if not statically linked)
Source: "..\dist\SDL2.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

; Assets
Source: "..\dist\assets\*"; DestDir: "{app}\assets"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist

; VC++ Runtime (if needed)
Source: "..\dist\vcruntime*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\dist\msvcp*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
// Check for WinUSB driver availability
function InitializeSetup(): Boolean;
begin
  Result := True;
  // WinUSB is built into Windows 10+, no driver install needed for AOA
end;
