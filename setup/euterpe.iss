; Makes the installer for Windows with Inno Setup 6:
;   iscc /DVersion=0.1.0 setup\euterpe.iss
; It installs for one user, so Windows asks for no administrator.

#ifndef Version
  #error Give the version with /DVersion=
#endif

[Setup]
AppId={{C55C2BFC-64D3-404A-BE0C-3D040C0C5F0D}
AppName=Euterpe
AppVersion={#Version}
AppPublisher=Kayera
AppPublisherURL=https://github.com/kayerajava/Euterpe
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Euterpe
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=..\assets\euterpe.ico
UninstallDisplayIcon={app}\Euterpe.exe
UninstallDisplayName=Euterpe
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
OutputDir=..\target\setup
OutputBaseFilename=Euterpe-{#Version}-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[CustomMessages]
en.Files=Open .euterpe songs with Euterpe
tr.Files=.euterpe şarkılarını Euterpe ile aç
en.Song=Euterpe song
tr.Song=Euterpe şarkısı

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "files"; Description: "{cm:Files}"

[Files]
Source: "..\target\release\euterpe.exe"; DestDir: "{app}"; DestName: "Euterpe.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\assets\fonts\OFL.txt"; DestDir: "{app}"; DestName: "Inter-OFL.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Euterpe"; Filename: "{app}\Euterpe.exe"
Name: "{autodesktop}\Euterpe"; Filename: "{app}\Euterpe.exe"; Tasks: desktop

[Registry]
Root: HKA; Subkey: "Software\Classes\.euterpe"; ValueType: string; ValueData: "Euterpe.Song"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: files
Root: HKA; Subkey: "Software\Classes\Euterpe.Song"; ValueType: string; ValueData: "{cm:Song}"; Flags: uninsdeletekey; Tasks: files
Root: HKA; Subkey: "Software\Classes\Euterpe.Song\DefaultIcon"; ValueType: string; ValueData: "{app}\Euterpe.exe"; Tasks: files
Root: HKA; Subkey: "Software\Classes\Euterpe.Song\shell\open\command"; ValueType: string; ValueData: """{app}\Euterpe.exe"" ""%1"""; Tasks: files

[Run]
Filename: "{app}\Euterpe.exe"; Description: "{cm:LaunchProgram,Euterpe}"; Flags: nowait postinstall skipifsilent
