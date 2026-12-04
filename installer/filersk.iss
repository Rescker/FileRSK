; Script de instalação do FileRSK (per-user, sem exigir administrador)

#ifndef MyAppVersion
  #define MyAppVersion "1.0.10"
#endif

[Setup]
AppId={{B4A1E9D2-5B24-4C8B-9F7A-2E7B1F9A0101}
AppName=FileRSK
AppVersion={#MyAppVersion}
AppVerName=FileRSK v{#MyAppVersion}
AppPublisher=FileRSK
DefaultDirName={autopf}\FileRSK
DefaultGroupName=FileRSK
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=output
OutputBaseFilename=FileRSK-Setup-{#MyAppVersion}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\filersk.exe
UninstallDisplayName=FileRSK
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\filersk.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\FileRSK"; Filename: "{app}\filersk.exe"
Name: "{autodesktop}\FileRSK"; Filename: "{app}\filersk.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\filersk.exe"; Description: "{cm:LaunchProgram,FileRSK}"; Flags: nowait postinstall skipifsilent

[INI]
Filename: "{localappdata}\FileRSK\prefs.ini"; Section: "ui"; Key: "lang"; String: "en"; Languages: english
Filename: "{localappdata}\FileRSK\prefs.ini"; Section: "ui"; Key: "lang"; String: "pt"; Languages: brazilianportuguese

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\FileRSK');
    if DirExists(DataDir) then
    begin
      if MsgBox('Deseja remover também os dados locais do FileRSK (fila, sites e logs em ' + DataDir + ')?',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        DelTree(DataDir, True, True, True);
      end;
    end;
  end;
end;
