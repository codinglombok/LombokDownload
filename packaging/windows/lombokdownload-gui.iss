; Inno Setup script for the LombokDownload desktop app (GUI + CLI + NMH).
;
; CI compiles it on a windows-latest runner:
;   ISCC /DAppVersion=x.y.z packaging\windows\lombokdownload-gui.iss
; The /DAppVersion value comes from the pushed tag (v-prefixed) and is also
; stamped into the staged binary names, so installer and assets stay in sync.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{7141F62F-3B76-4811-A015-5AFDECF5CF12}
AppName=LombokDownload
AppVersion={#AppVersion}
AppPublisher=codinglombok
AppPublisherURL=https://github.com/codinglombok
AppSupportURL=https://github.com/codinglombok/LombokDownload/issues
DefaultDirName={autopf}\LombokDownload
DefaultGroupName=LombokDownload
UninstallDisplayIcon={app}\lombokdownload-gui.exe
SetupIconFile=..\icon\lombokdownload.ico
OutputDir=..\..\dist
OutputBaseFilename=LombokDownload-setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequiredOverridesAllowed=dialog commandline
ChangesEnvironment=no

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; \
    GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\..\dist-gui\lombokdownload-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist-gui\lombokdownload.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist-gui\lombokdownload-nmh.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist-gui\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist-gui\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist-gui\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\LombokDownload"; Filename: "{app}\lombokdownload-gui.exe"
Name: "{group}\LombokDownload CLI"; Filename: "{app}\lombokdownload.exe"; Parameters: "--help"
Name: "{group}\Uninstall LombokDownload"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LombokDownload"; Filename: "{app}\lombokdownload-gui.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\lombokdownload-gui.exe"; Description: "Launch LombokDownload"; \
    Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\logs"
