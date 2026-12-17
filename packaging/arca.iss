; Arca's preview installer.
;
; Built by scripts/package-release.ps1 when Inno Setup 6 (ISCC.exe) is present,
; unsigned on purpose: the maintainer's distribution decision ships alpha and
; preview releases without a certificate and publishes SHA-256 checksums beside
; them. Nothing here imports a certificate or changes a trust store.
;
; Status: NOT YET COMPILED on the development host, which has no Inno Setup
; installation. The script is kept minimal for that reason - no [Code] section,
; no custom icon, only the directives the packaging step passes in - and
; docs/verification.md records the gap. A release run that finds ISCC.exe
; compiles it and adds it to the checksums.

#ifndef AppVersion
  #define AppVersion "0.1.0-alpha.1"
#endif
#ifndef OutputDir
  #define OutputDir "target\dist"
#endif
#ifndef AppExe
  #define AppExe "target\release\arca-app.exe"
#endif

[Setup]
AppId={{7C4B3A2E-9A47-4E1B-9E0C-2E1B7C5D9A11}
AppName=Arca
AppVersion={#AppVersion}
AppVerName=Arca {#AppVersion}
AppPublisher=Arca contributors
DefaultDirName={autopf}\Arca
DisableProgramGroupPage=yes
OutputDir={#OutputDir}
OutputBaseFilename=arca-{#AppVersion}-x64-setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
UninstallDisplayName=Arca
LicenseFile={#SourcePath}\..\LICENSE

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: {#AppExe}; DestDir: "{app}"; DestName: "Arca.exe"; Flags: ignoreversion
Source: "{#SourcePath}\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourcePath}\..\docs\third-party-notices.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Arca"; Filename: "{app}\Arca.exe"
Name: "{autoprograms}\Arca"; Filename: "{app}\Arca.exe"

[Run]
Filename: "{app}\Arca.exe"; Description: "Open Arca"; Flags: nowait postinstall skipifsilent