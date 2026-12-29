; Installateur Windows (Inno Setup 6). Installation dans le profil de l'utilisateur : pas besoin d'être administrateur.
; iscc /DVersion=2.4.0 /DExe=chemin\kesal-findarr.exe windows\findarr.iss
#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Exe
  #define Exe "..\server\target\release\kesal-findarr.exe"
#endif

[Setup]
AppId={{6E0D8E0B-5B1B-4C0E-9B3B-3C0A7B8D4F21}
AppName=Findarr
AppVersion={#Version}
AppPublisher=kesal-findarr
AppPublisherURL=https://github.com/keketrial/kesal-findarr
DefaultDirName={localappdata}\Programs\Findarr
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=output
OutputBaseFilename=Findarr-Setup
SetupIconFile=..\server\assets\findarr.ico
UninstallDisplayIcon={app}\kesal-findarr.exe
LicenseFile=..\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
en.Autostart=Start Findarr with Windows
fr.Autostart=Démarrer Findarr avec Windows
es.Autostart=Iniciar Findarr con Windows

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "kesal-findarr.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Findarr"; Filename: "{app}\kesal-findarr.exe"
Name: "{autodesktop}\Findarr"; Filename: "{app}\kesal-findarr.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Findarr"; ValueData: """{app}\kesal-findarr.exe"" --background"; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\kesal-findarr.exe"; Description: "{cm:LaunchProgram,Findarr}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\kesal-findarr.exe"; Parameters: "stop"; RunOnceId: "stop"

[Code]
// Mise à jour : arrêt propre de l'ancienne version avant de remplacer le programme.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\kesal-findarr.exe')) then
    Exec(ExpandConstant('{app}\kesal-findarr.exe'), 'stop', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
