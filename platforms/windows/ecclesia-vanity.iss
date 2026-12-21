; Ecclesia Vanity: Inno Setup 6 Windows Installer Script
; Preferred build entrypoint (auto-increments release number & never overwrites previous installers):
;   powershell -File platforms\windows\build-installer.ps1

#define AppName "Ecclesia Vanity"
#ifndef AppVersion
  #define AppVersion "0.1.0-beta.1"
#endif
#ifndef NumericVersion
  #define NumericVersion "0.1.0.0"
#endif
#ifndef ReleaseDate
  #define ReleaseDate "2026-12-21"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif
#ifndef OutputBase
  #define OutputBase "EcclesiaVanity-v" + AppVersion + "-" + ReleaseDate + "-win-x64"
#endif
#define AppPublisher "Ecclesia Vanity Contributors"
#define AppURL "https://github.com/EccleSoftLabs/EcclesiaVanity"
#define AppExeName "ecclesia-vanity.exe"
#define CliExeName "ecclesia-vanity-cli.exe"

[Setup]
AppId={{8E3C9F12-6D4A-4B87-9C51-2A7F3E91B40D}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} v{#AppVersion} ({#ReleaseDate})
VersionInfoVersion={#NumericVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\Ecclesia Vanity
DefaultGroupName={#AppName}
AllowNoIcons=yes
OutputDir={#OutDir}
OutputBaseFilename={#OutputBase}
SetupIconFile=Assets\ecclesia-vanity.ico
UninstallDisplayIcon={app}\{#AppExeName}
ArchitecturesAllowed=x64compatible arm64
ArchitecturesInstallIn64BitMode=x64compatible arm64
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ChangesEnvironment=yes
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
MinVersion=10.0.19041
CloseApplications=force

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "Add `ecclesia-vanity-cli` CLI to user PATH (requires new terminal)"; GroupDescription: "System Integration:"

[Files]
Source: "dist\ecclesia-vanity.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\ecclesia-vanity-cli.exe"; DestDir: "{app}\bin"; DestName: "{#CliExeName}"; Flags: ignoreversion
Source: "Assets\ecclesia-vanity.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"; IconFilename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; App Paths registration
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

; Append `{app}\bin` to user PATH when selected
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{code:GetPathWithAppBin}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}\bin'))

[Code]
function NormalizePathEntry(const PathEntry: string): string;
begin
  Result := Trim(PathEntry);
  while (Length(Result) > 1) and (Result[Length(Result)] = '\') do
    Delete(Result, Length(Result), 1);
end;

function NeedsAddPath(Param: string): boolean;
var
  OrigPath: string;
  Target: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  if Trim(OrigPath) = '' then
  begin
    Result := True;
    exit;
  end;
  Target := Uppercase(NormalizePathEntry(Param));
  Result := Pos(';' + Target + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;

function GetPathWithAppBin(Param: string): string;
var
  OrigPath: string;
  BinDir: string;
begin
  BinDir := ExpandConstant('{app}\bin');
  if (not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath)) or (Trim(OrigPath) = '') then
  begin
    Result := BinDir;
  end
  else if OrigPath[Length(OrigPath)] = ';' then
  begin
    Result := OrigPath + BinDir;
  end
  else
  begin
    Result := OrigPath + ';' + BinDir;
  end;
end;

procedure RemoveDirFromUserPath(const DirToRemove: string);
var
  OrigPath, NewPath, Entry, Target: string;
  SepPos: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
    exit;

  Target := Uppercase(NormalizePathEntry(DirToRemove));
  NewPath := '';

  while Length(OrigPath) > 0 do
  begin
    SepPos := Pos(';', OrigPath);
    if SepPos > 0 then
    begin
      Entry := Copy(OrigPath, 1, SepPos - 1);
      Delete(OrigPath, 1, SepPos);
    end
    else
    begin
      Entry := OrigPath;
      OrigPath := '';
    end;

    if (Trim(Entry) <> '') and (Uppercase(NormalizePathEntry(Entry)) <> Target) then
    begin
      if NewPath <> '' then
        NewPath := NewPath + ';';
      NewPath := NewPath + Entry;
    end;
  end;

  RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', NewPath);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RemoveDirFromUserPath(ExpandConstant('{app}\bin'));
  end;
end;

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
