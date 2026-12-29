; Instalador por usuario de Woffices Docs (Inno Setup 6).
; No requiere privilegios de administrador y nunca roba la asociación predeterminada de .pdf.

#ifndef AppVersion
  #error "Falta /DAppVersion=X.Y.Z. Ejecuta .\build-installer.ps1."
#endif

#define AppName "Woffices Docs"
#define AppPublisher "Woffices"
#define AppExeName "woffices.exe"
#define AppProgId "WofficesDocs.pdf"
#define AppCapabilities "Software\Woffices\Docs\Capabilities"

[Setup]
AppId={{8F6D7C2A-3E1B-4C95-9A42-6D1E5B7C2A10}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=WofficesDocs-{#AppVersion}-x64-setup
SetupIconFile=..\assets\logo-woffices.ico
UninstallDisplayIcon={app}\{#AppExeName}
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "openwithpdf"; Description: "Añadir «Abrir con Woffices Docs» para archivos .pdf (sin cambiar el lector predeterminado)"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\pdf-document.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; ProgID y entrada «Abrir con» por usuario (opt-in)
Root: HKCU; Subkey: "Software\Classes\{#AppProgId}"; ValueType: string; ValueName: ""; ValueData: "Documento PDF ({#AppName})"; Flags: uninsdeletekey; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\{#AppProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\pdf-document.ico"",0"; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\{#AppProgId}\shell\open"; ValueType: string; ValueName: ""; ValueData: "Abrir con {#AppName}"; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\{#AppProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\.pdf\OpenWithProgIds"; ValueType: string; ValueName: "{#AppProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwithpdf

; Applications\woffices.exe para aparecer en el diálogo «Abrir con» de Windows 10/11
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"",0"; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\Classes\Applications\{#AppExeName}\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""; Tasks: openwithpdf

; Capacidades para aparecer en Configuración > Aplicaciones predeterminadas
Root: HKCU; Subkey: "{#AppCapabilities}"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"; Flags: uninsdeletekey; Tasks: openwithpdf
Root: HKCU; Subkey: "{#AppCapabilities}"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Biblioteca y lector local-first de documentos PDF."; Tasks: openwithpdf
Root: HKCU; Subkey: "{#AppCapabilities}\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "{#AppProgId}"; Tasks: openwithpdf
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "{#AppCapabilities}"; Flags: uninsdeletevalue; Tasks: openwithpdf

; App Paths para localizar woffices.exe desde Ejecutar o el shell
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName}"; Flags: uninsdeletekey; Tasks: openwithpdf

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
