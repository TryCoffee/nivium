; The installer for Windows (Inno Setup 6.3 or newer), from what package.sh laid out:
;   ISCC.exe /DVersion=0.3.0 nivium.iss      in the folder that has Nivium\ and nivium.ico
; For the user alone, without administrator rights (for everybody: /ALLUSERS).
#ifndef Version
  #error /DVersion is missing
#endif

[Setup]
AppId={{0E7B8B0F-5D0A-4B6B-9C27-3D0B0C1B6A53}
AppName=Nivium
AppVersion={#Version}
AppVerName=Nivium {#Version}
AppPublisher=Nivium
AppPublisherURL=https://nivium.org
DefaultDirName={autopf}\Nivium
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=.
OutputBaseFilename=nivium-{#Version}-windows-x86_64-setup
SetupIconFile=nivium.ico
UninstallDisplayIcon={app}\Nivium.exe
UninstallDisplayName=Nivium
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=no
; An update ends the running browser, which keeps its tabs for the next start. "force" is for its page processes: they
; have no window, so nothing else is said to be able to end them.
CloseApplications=force
RestartApplications=no
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "polish"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
Type: filesandordirs; Name: "{app}\locales"

[Files]
Source: "Nivium\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Nivium"; Filename: "{app}\Nivium.exe"; AppUserModelID: "org.nivium.Nivium"
Name: "{autodesktop}\Nivium"; Filename: "{app}\Nivium.exe"; AppUserModelID: "org.nivium.Nivium"; Tasks: desktopicon

; Windows offers it as a browser (Settings, Default apps).
[Registry]
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Nivium"; ValueData: "Software\Clients\StartMenuInternet\Nivium\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium"; ValueType: string; ValueData: "Nivium"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\DefaultIcon"; ValueType: string; ValueData: "{app}\Nivium.exe,0"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\shell\open\command"; ValueType: string; ValueData: """{app}\Nivium.exe"""
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Nivium"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A small, private browser with a choice of engine for every tab"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\Nivium.exe,0"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "Nivium"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "NiviumURL"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "NiviumURL"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "NiviumURL"
Root: HKA; Subkey: "Software\Clients\StartMenuInternet\Nivium\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "NiviumURL"
Root: HKA; Subkey: "Software\Classes\NiviumURL"; ValueType: string; ValueData: "Nivium Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\NiviumURL"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\NiviumURL\DefaultIcon"; ValueType: string; ValueData: "{app}\Nivium.exe,0"
Root: HKA; Subkey: "Software\Classes\NiviumURL\shell\open\command"; ValueType: string; ValueData: """{app}\Nivium.exe"" ""%1"""

[Run]
Filename: "{app}\Nivium.exe"; Description: "{cm:LaunchProgram,Nivium}"; Flags: nowait postinstall skipifsilent

[Code]
{ Windows does not delete the files of a running program. The browser is asked to close; what is
  left of it after five seconds is ended. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code, Tries: Integer;
begin
  if CurUninstallStep <> usUninstall then
    exit;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/im Nivium.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for Tries := 1 to 20 do
  begin
    Exec(ExpandConstant('{cmd}'), '/c tasklist /fi "imagename eq Nivium.exe" | find /i "Nivium.exe"', '', SW_HIDE, ewWaitUntilTerminated, Code);
    if Code <> 0 then
      exit;
    Sleep(250);
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im Nivium.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1000);
end;
