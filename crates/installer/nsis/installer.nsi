; Set the compression algorithm.
!if "{{compression}}" == "off"
  SetCompress off
!else if "{{compression}}" == ""
  SetCompressor /SOLID lzma
!else
  SetCompressor /SOLID "{{compression}}"
!endif

Unicode true

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include WordFunc.nsh
!include "FileAssociation.nsh"
!include "StrFunc.nsh"
!include "StrFunc.nsh"
!include LogicLib.nsh
!include nsDialogs.nsh
${StrCase}
${StrLoc}
!define /ifndef WS_GROUP 0x00020000

!define MANUFACTURER "{{manufacturer}}"
!define PRODUCTNAME "{{product_name}}"
!define VERSION "{{version}}"
!define VERSIONWITHBUILD "{{version_with_build}}"
!define SHORTDESCRIPTION "{{short_description}}"
!define INSTALLMODE "{{install_mode}}"
!define LICENSE "{{license}}"
!define INSTALLERICON "{{installer_icon}}"
!define SIDEBARIMAGE "{{sidebar_image}}"
!define HEADERIMAGE "{{header_image}}"
!define MAINBINARYNAME "{{main_binary_name}}"
!define MAINBINARYSRCPATH "{{main_binary_path}}"
!define IDENTIFIER "{{identifier}}"
!define COPYRIGHT "{{copyright}}"
!define OUTFILE "{{out_file}}"
!define ARCH "{{arch}}"
!define PLUGINSPATH "{{additional_plugins_path}}"
!define ALLOWDOWNGRADES "{{allow_downgrades}}"
!define DISPLAYLANGUAGESELECTOR "{{display_language_selector}}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server"
!define LEGACYUNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUPRODUCTKEY "Software\${MANUFACTURER}\${PRODUCTNAME}"
!define UNINSTALLERSIGNCOMMAND "{{uninstaller_sign_cmd}}"
!define ESTIMATEDSIZE "{{estimated_size}}"

Var OptionsPageVisited
Var NativeRadio
Var DockerRadio
Var PathCheckbox
Var AutostartCheckbox
Var InstallDockerButton
Var CheckDockerButton
Var DockerAvailable
Var InstallEngine
Var InstallAddPath
Var InstallAutostart
Var TrustCertCheckbox
Var InstallTrustCert
Var MediaInternalRadio
Var MediaExternalRadio
Var MediaLibraryRadio
Var MediaFolderEdit
Var MediaBrowseButton
Var DatabaseInternalRadio
Var DatabaseInsideRadio
Var DatabaseBesideRadio
Var InstallMediaMode
Var InstallMediaDir
Var InstallLibraryDefaults
Var LibraryDefaultsCheckbox
Var InstallDatabaseMode
Var StoragePageVisited
Var InstallAllUsers
Var InstallConfigDir
Var InstallShimDir
Var InstallPortable
Var InstallDataDir
Var InstallInternalMediaDir
Var InstallInternalDatabaseDir
Var InstallOverrideDir
Var InstallPortableMode
Var InstallPortableDir
Var PortableCheckbox
Var PortableDirEdit
Var PortableBrowseButton
Var PassiveMode
Var ExistingUninstallKey
Var UnInstallPortable
Var HttpPortEdit
Var HttpsPortEdit
Var InstallHttpPort
Var InstallHttpsPort
Var PortCheckExit
Var PortCheckOutput
Var PathScriptExit
Var PathScriptOutput
Var FinishLibraryCheckbox
Var ExistingFound
Var AutoNew
Var ExistingScope
Var ExistingDir
Var ExistingVersion
Var ExistingUninstallString
Var ExistingKeyName
Var InstallAction
Var UpdateRequested
Var ExplicitAllUsers
Var ExplicitCurrentUser
Var ActionUpdateRadio
Var ActionReconfigureRadio
Var ActionReinstallRadio
Var ActionNewRadio
Var ServerWasRunning
Var TrayWasRunning
Var DatabaseBackupError

Name "${PRODUCTNAME}"
BrandingText "${COPYRIGHT}"
OutFile "${OUTFILE}"

VIProductVersion "${VERSIONWITHBUILD}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${SHORTDESCRIPTION}"
VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

; Plugins path, currently exists for linux only
!if "${PLUGINSPATH}" != ""
    !addplugindir "${PLUGINSPATH}"
!endif

!if "${UNINSTALLERSIGNCOMMAND}" != ""
  !uninstfinalize '${UNINSTALLERSIGNCOMMAND}'
!endif

; Handle install mode, `perUser`, `perMachine` or `both`
!if "${INSTALLMODE}" == "perMachine"
  RequestExecutionLevel highest
!endif

!if "${INSTALLMODE}" == "currentUser"
  RequestExecutionLevel user
!endif

!if "${INSTALLMODE}" == "both"
  !define MULTIUSER_MUI
  !define MULTIUSER_INSTALLMODE_INSTDIR "Wepics\Server"
  !define MULTIUSER_INSTALLMODE_COMMANDLINE
  !if "${ARCH}" == "x64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !else if "${ARCH}" == "arm64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !endif
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_KEY "${UNINSTKEY}"
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_VALUENAME "CurrentUser"
  !define MULTIUSER_INSTALLMODEPAGE_SHOWUSERNAME
  !define MULTIUSER_INSTALLMODE_FUNCTION RestorePreviousInstallLocation
  !define MULTIUSER_EXECUTIONLEVEL Highest
  !include MultiUser.nsh
!endif

; installer icon
!if "${INSTALLERICON}" != ""
  !define MUI_ICON "${INSTALLERICON}"
!endif

; installer sidebar image
!if "${SIDEBARIMAGE}" != ""
  !define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBARIMAGE}"
!endif

; installer header image
!if "${HEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE
  !define MUI_HEADERIMAGE_BITMAP  "${HEADERIMAGE}"
!endif

; Define registry key to store installer language
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${MANUPRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages, must be ordered as they appear
; 1. Welcome Page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME

; 2. License Page (if defined)
!if "${LICENSE}" != ""
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !insertmacro MUI_PAGE_LICENSE "${LICENSE}"
!endif

; 3. Existing installation action page (shown only when an installation was detected)
Page custom PageReinstall PageLeaveReinstall

; 4. Install mode (if it is set to `both`)
!if "${INSTALLMODE}" == "both"
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipInstallModePage
  !insertmacro MULTIUSER_PAGE_INSTALLMODE
  !undef MUI_PAGE_CUSTOMFUNCTION_PRE
!endif
Function PageReinstall
  Call SkipIfPassive
  ${If} $ExistingFound != "1"
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "Existing installation" "Choose how to handle the existing Wepics Server installation."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 26u "Found Wepics Server $ExistingVersion$\r$\n$ExistingDir"
  Pop $0
  ${NSD_CreateRadioButton} 10u 34u 100% 12u "Update (keep configuration and data, skip configuration screens)"
  Pop $ActionUpdateRadio
  System::Call 'user32::GetWindowLongW(p$ActionUpdateRadio, i -16) i .s'
  Pop $2
  IntOp $2 $2 | ${WS_GROUP}
  System::Call 'user32::SetWindowLongW(p$ActionUpdateRadio, i -16, i $2)'
  ${NSD_CreateRadioButton} 10u 50u 100% 12u "Reconfigure existing installation"
  Pop $ActionReconfigureRadio
  ${NSD_CreateRadioButton} 10u 66u 100% 12u "Reinstall existing installation (keep data)"
  Pop $ActionReinstallRadio
  ${NSD_CreateRadioButton} 10u 82u 100% 12u "Install another copy (portable/custom folder or other scope)"
  Pop $ActionNewRadio

  ${If} $InstallAction == "reconfigure"
    SendMessage $ActionReconfigureRadio ${BM_SETCHECK} ${BST_CHECKED} 0
  ${ElseIf} $InstallAction == "reinstall"
    SendMessage $ActionReinstallRadio ${BM_SETCHECK} ${BST_CHECKED} 0
  ${ElseIf} $InstallAction == "new"
    SendMessage $ActionNewRadio ${BM_SETCHECK} ${BST_CHECKED} 0
  ${Else}
    SendMessage $ActionUpdateRadio ${BM_SETCHECK} ${BST_CHECKED} 0
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function PageLeaveReinstall
  ${NSD_GetState} $ActionReconfigureRadio $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallAction "reconfigure"
    Call UseExistingTarget
    Call LoadExistingConfig
  ${Else}
    ${NSD_GetState} $ActionReinstallRadio $0
    ${If} $0 == ${BST_CHECKED}
      StrCpy $InstallAction "reinstall"
      Call UseExistingTarget
    ${Else}
      ${NSD_GetState} $ActionNewRadio $0
      ${If} $0 == ${BST_CHECKED}
        StrCpy $InstallAction "new"
        StrCpy $InstallPortableMode "1"
        StrCpy $InstallPortableDir "$LOCALAPPDATA\Programs\Wepics\Server2"
      ${Else}
        StrCpy $InstallAction "update"
        Call UseExistingTarget
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

!macro CheckExistingKey ROOT SCOPE KEY
  ReadRegStr $R0 ${ROOT} "${KEY}" "UninstallString"
  ${If} $R0 != ""
    StrCpy $ExistingFound "1"
    StrCpy $ExistingScope "${SCOPE}"
    StrCpy $ExistingKeyName "${KEY}"
    StrCpy $ExistingUninstallString "$R0"
    ReadRegStr $R1 ${ROOT} "${KEY}" "DisplayVersion"
    ${If} $R1 == ""
      StrCpy $ExistingVersion "unknown"
    ${Else}
      StrCpy $ExistingVersion "$R1"
    ${EndIf}
    ReadRegStr $R2 ${ROOT} "${KEY}" "InstallLocation"
    ${If} $R2 == ""
      ReadRegStr $R2 ${ROOT} "${MANUPRODUCTKEY}" ""
    ${EndIf}
    ${If} $R2 != ""
      StrCpy $R3 $R2 1 0
      ${If} $R3 == '"'
        StrCpy $R2 $R2 -1 1
      ${EndIf}
    ${EndIf}
    ${If} $R2 == ""
      ${If} "${SCOPE}" == "System"
        StrCpy $R2 "$PROGRAMFILES64\Wepics\Server"
      ${Else}
        StrCpy $R2 "$LOCALAPPDATA\Programs\Wepics\Server"
      ${EndIf}
    ${EndIf}
    StrCpy $ExistingDir "$R2"
  ${EndIf}
!macroend

Function DetectExistingInstallation
  StrCpy $ExistingFound "0"
  StrCpy $ExistingScope ""
  StrCpy $ExistingDir ""
  StrCpy $ExistingVersion ""
  StrCpy $ExistingUninstallString ""
  StrCpy $ExistingKeyName ""

  !if "${INSTALLMODE}" == "perMachine"
    !insertmacro CheckExistingKey HKLM "System" "${UNINSTKEY}"
    ${If} $ExistingFound == "0"
      !insertmacro CheckExistingKey HKLM "System" "${LEGACYUNINSTKEY}"
    ${EndIf}
  !else if "${INSTALLMODE}" == "currentUser"
    !insertmacro CheckExistingKey HKCU "User" "${UNINSTKEY}"
    ${If} $ExistingFound == "0"
      !insertmacro CheckExistingKey HKCU "User" "${LEGACYUNINSTKEY}"
    ${EndIf}
  !else
    ${If} $MultiUser.InstallMode == "AllUsers"
      !insertmacro CheckExistingKey HKLM "System" "${UNINSTKEY}"
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKLM "System" "${LEGACYUNINSTKEY}"
      ${EndIf}
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKCU "User" "${UNINSTKEY}"
      ${EndIf}
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKCU "User" "${LEGACYUNINSTKEY}"
      ${EndIf}
    ${Else}
      !insertmacro CheckExistingKey HKCU "User" "${UNINSTKEY}"
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKCU "User" "${LEGACYUNINSTKEY}"
      ${EndIf}
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKLM "System" "${UNINSTKEY}"
      ${EndIf}
      ${If} $ExistingFound == "0"
        !insertmacro CheckExistingKey HKLM "System" "${LEGACYUNINSTKEY}"
      ${EndIf}
    ${EndIf}
  !endif
FunctionEnd

Function UseExistingTarget
  ${If} $ExistingScope == "System"
    !if "${INSTALLMODE}" == "both"
      Call MultiUser.InstallMode.AllUsers
    !endif
  ${Else}
    !if "${INSTALLMODE}" == "both"
      Call MultiUser.InstallMode.CurrentUser
    !endif
  ${EndIf}
  StrCpy $INSTDIR "$ExistingDir"
  StrCpy $InstallPortableMode "0"
  StrCpy $InstallPortableDir "$INSTDIR"
FunctionEnd

Function UninstallExistingForReinstall
  ${If} $ExistingFound != "1"
    Return
  ${EndIf}
  ${If} ${FileExists} "$ExistingDir\uninstall.exe"
    ExecWait '"$ExistingDir\uninstall.exe" /S _?=$ExistingDir' $0
    ${If} $0 != 0
      IfSilent +2 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "The existing Wepics Server uninstaller returned an error ($0). The installation will continue."
    ${EndIf}
  ${EndIf}
FunctionEnd

Function LoadExistingConfig
  InitPluginsDir
  ${If} $ExistingScope == "System"
    StrCpy $R0 "$PROGRAMDATA\Wepics\Server\Configs"
  ${Else}
    StrCpy $R0 "$APPDATA\Wepics\Server\Configs"
  ${EndIf}
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_CONFIG_DIR", t "$R0")'
  StrCpy $R0 "$PLUGINSDIR\wepics-existing.ini"
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_EXISTING_OUT", t "$R0")'
  FileOpen $0 "$PLUGINSDIR\wepics-read-config.ps1" w
  FileWrite $0 '$$ErrorActionPreference = "SilentlyContinue"$\r$\n'
  FileWrite $0 '$$dir = $$env:WEPICS_CONFIG_DIR$\r$\n'
  FileWrite $0 '$$lt = ""$\r$\n'
  FileWrite $0 '$$st = ""$\r$\n'
  FileWrite $0 '$$lp = Join-Path $$dir "launcher.toml"$\r$\n'
  FileWrite $0 '$$sp = Join-Path $$dir "server.toml"$\r$\n'
  FileWrite $0 'if (Test-Path $$lp) { $$lt = Get-Content $$lp -Raw }$\r$\n'
  FileWrite $0 'if (Test-Path $$sp) { $$st = Get-Content $$sp -Raw }$\r$\n'
  FileWrite $0 'function Get-Value($$text, $$section, $$key) {$\r$\n'
  FileWrite $0 '  if (-not $$text) { return "" }$\r$\n'
  FileWrite $0 '  $$pattern = "(?ms)^\[" + [regex]::Escape($$section) + "\]\s*(.*?)(?=^\[|\z)"$\r$\n'
  FileWrite $0 '  $$m = [regex]::Match($$text, $$pattern)$\r$\n'
  FileWrite $0 '  if (-not $$m.Success) { return "" }$\r$\n'
  FileWrite $0 '  $$km = [regex]::Match($$m.Groups[1].Value, "(?m)^\s*" + [regex]::Escape($$key) + "\s*=\s*(.+?)\s*$$")$\r$\n'
  FileWrite $0 '  if (-not $$km.Success) { return "" }$\r$\n'
  FileWrite $0 '  $$v = $$km.Groups[1].Value.Trim()$\r$\n'
  FileWrite $0 '  $$q1 = [string][char]34$\r$\n'
  FileWrite $0 '  $$q2 = [string][char]39$\r$\n'
  FileWrite $0 '  if ($$v.Length -ge 2) {$\r$\n'
  FileWrite $0 '    if (($$v.StartsWith($$q1) -and $$v.EndsWith($$q1)) -or ($$v.StartsWith($$q2) -and $$v.EndsWith($$q2))) { $$v = $$v.Substring(1, $$v.Length - 2) }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  return $$v$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileWrite $0 '$$engine = Get-Value $$lt "engine" "mode"$\r$\n'
  FileWrite $0 'if (-not $$engine) { $$engine = "native" }$\r$\n'
  FileWrite $0 '$$http = Get-Value $$st "serve" "http_port"$\r$\n'
  FileWrite $0 'if (-not $$http) { $$http = Get-Value $$lt "server" "http_port" }$\r$\n'
  FileWrite $0 'if (-not $$http) { $$http = "33680" }$\r$\n'
  FileWrite $0 '$$https = Get-Value $$st "serve" "https_port"$\r$\n'
  FileWrite $0 'if (-not $$https) { $$https = Get-Value $$lt "server" "https_port" }$\r$\n'
  FileWrite $0 'if (-not $$https) { $$https = "33643" }$\r$\n'
  FileWrite $0 '$$mediaMode = Get-Value $$lt "storage" "media"$\r$\n'
  FileWrite $0 'if (-not $$mediaMode) { $$mediaMode = "internal" }$\r$\n'
  FileWrite $0 '$$mediaDir = Get-Value $$lt "native" "media"$\r$\n'
  FileWrite $0 'if (-not $$mediaDir) { $$mediaDir = Get-Value $$st "path" "media" }$\r$\n'
  FileWrite $0 'if (-not $$mediaDir) { $$mediaDir = Join-Path $$env:USERPROFILE "Pictures\Wepics" }$\r$\n'
  FileWrite $0 '$$dbMode = Get-Value $$lt "storage" "database"$\r$\n'
  FileWrite $0 'if (-not $$dbMode) { $$dbMode = "internal" }$\r$\n'
  FileWrite $0 '$$auto = Get-Value $$lt "startup" "enabled"$\r$\n'
  FileWrite $0 'if ($$auto -eq "true") { $$auto = "1" } else { $$auto = "0" }$\r$\n'
  FileWrite $0 '$$out = @("[existing]", "engine=$$engine", "http_port=$$http", "https_port=$$https", "media_mode=$$mediaMode", "media_dir=$$mediaDir", "database_mode=$$dbMode", "autostart=$$auto")$\r$\n'
  FileWrite $0 'Set-Content -Path $$env:WEPICS_EXISTING_OUT -Value $$out -Encoding ASCII$\r$\n'
  FileClose $0
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\wepics-read-config.ps1"'
  Pop $0
  Pop $1
  ${If} ${FileExists} "$PLUGINSDIR\wepics-existing.ini"
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "engine"
    ${If} $0 != ""
      StrCpy $InstallEngine "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "http_port"
    ${If} $0 != ""
      StrCpy $InstallHttpPort "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "https_port"
    ${If} $0 != ""
      StrCpy $InstallHttpsPort "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "media_mode"
    ${If} $0 != ""
      StrCpy $InstallMediaMode "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "media_dir"
    ${If} $0 != ""
      StrCpy $InstallMediaDir "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "database_mode"
    ${If} $0 != ""
      StrCpy $InstallDatabaseMode "$0"
    ${EndIf}
    ReadINIStr $0 "$PLUGINSDIR\wepics-existing.ini" "existing" "autostart"
    ${If} $0 != ""
      StrCpy $InstallAutostart "$0"
    ${EndIf}
    StrCpy $OptionsPageVisited "1"
    StrCpy $StoragePageVisited "1"
  ${EndIf}
  Delete "$PLUGINSDIR\wepics-read-config.ps1"
  Delete "$PLUGINSDIR\wepics-existing.ini"
FunctionEnd
; 5. Engine and install options
Function DetectDocker
  StrCpy $DockerAvailable "0"
  nsExec::ExecToStack 'cmd /C where docker >NUL 2>NUL'
  Pop $0
  ${If} $0 == 0
    StrCpy $DockerAvailable "1"
  ${Else}
    ${If} ${FileExists} "$PROGRAMFILES64\Docker\Docker\Docker Desktop.exe"
      StrCpy $DockerAvailable "1"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function InstallDockerClick
  MessageBox MB_OK "Docker Desktop will be installed with winget in a new console window. When it finishes, click Check again."
  ExecShell "open" "cmd.exe" "/K winget install -e --id Docker.DockerDesktop --source winget --accept-package-agreements --accept-source-agreements"
FunctionEnd

Function CheckDockerClick
  Call DetectDocker
  ${If} $DockerAvailable == "1"
    EnableWindow $DockerRadio 1
    EnableWindow $InstallDockerButton 0
    EnableWindow $CheckDockerButton 0
  ${Else}
    MessageBox MB_ICONINFORMATION "Docker is still not available. Finish installing Docker Desktop, start it, then click Check again."
  ${EndIf}
FunctionEnd

Function BrowsePortableClick
  ${NSD_GetText} $PortableDirEdit $0
  nsDialogs::SelectFolderDialog "Select the portable installation folder" "$0"
  Pop $0
  ${If} $0 != "error"
    ${NSD_SetText} $PortableDirEdit "$0"
  ${EndIf}
FunctionEnd

Function PortableToggleClick
  ${NSD_GetState} $PortableCheckbox $0
  ${If} $0 == ${BST_CHECKED}
    EnableWindow $PortableDirEdit 1
    EnableWindow $PortableBrowseButton 1
    EnableWindow $PathCheckbox 0
    EnableWindow $AutostartCheckbox 0
    SendMessage $PathCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
    SendMessage $AutostartCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
  ${Else}
    EnableWindow $PortableDirEdit 0
    EnableWindow $PortableBrowseButton 0
    EnableWindow $PathCheckbox 1
    EnableWindow $AutostartCheckbox 1
    Call GetDefaultInstallDir
    StrCpy $InstallPortableDir "$R0"
    ${NSD_SetText} $PortableDirEdit "$InstallPortableDir"
  ${EndIf}
FunctionEnd

Function GetDefaultInstallDir
  Call ComputeInstallAllUsers
  ${If} $InstallAllUsers == "1"
    StrCpy $R0 "$PROGRAMFILES64\Wepics\Server"
  ${Else}
    StrCpy $R0 "$LOCALAPPDATA\Programs\Wepics\Server"
  ${EndIf}
FunctionEnd

Function PageOptions
  Call SkipForUpdate
  !insertmacro MUI_HEADER_TEXT "Installation Options" "Choose the engine, PATH, startup and portable folder options."
  Call DetectDocker
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  ${NSD_CreateLabel} 0 0 100% 10u "Engine"
  Pop $0
  ${NSD_CreateRadioButton} 10u 12u 100% 12u "Native (portable binary)"
  Pop $NativeRadio
  ${NSD_CreateRadioButton} 10u 28u 100% 12u "Docker (container image)"
  Pop $DockerRadio
  ${If} $DockerAvailable == "1"
    ${NSD_CreateLabel} 10u 44u 100% 12u "Docker was found on this system."
    Pop $0
    StrCpy $InstallDockerButton 0
    StrCpy $CheckDockerButton 0
  ${Else}
    ${NSD_CreateLabel} 10u 44u 100% 12u "Docker was not found. Install Docker Desktop to enable this option."
    Pop $0
    EnableWindow $DockerRadio 0
    ${NSD_CreateButton} 10u 60u 100u 14u "Install Docker Desktop (winget)"
    Pop $InstallDockerButton
    ${NSD_OnClick} $InstallDockerButton InstallDockerClick
    ${NSD_CreateButton} 115u 60u 70u 14u "Check again"
    Pop $CheckDockerButton
    ${NSD_OnClick} $CheckDockerButton CheckDockerClick
  ${EndIf}

  ${NSD_CreateCheckbox} 0 80u 100% 12u "Add wepics to PATH"
  Pop $PathCheckbox
  ${NSD_CreateCheckbox} 0 94u 100% 12u "Start Wepics Server automatically"
  Pop $AutostartCheckbox
  ${NSD_CreateCheckbox} 0 108u 100% 12u "Trust the local self-signed HTTPS certificate"
  Pop $TrustCertCheckbox

  ${NSD_CreateCheckbox} 0 124u 100% 12u "Install to my own folder (portable, all-in-one)"
  Pop $PortableCheckbox
  ${NSD_CreateText} 10u 140u 200u 12u "$InstallPortableDir"
  Pop $PortableDirEdit
  ${NSD_CreateButton} 215u 139u 50u 14u "Browse..."
  Pop $PortableBrowseButton
  ${NSD_OnClick} $PortableCheckbox PortableToggleClick
  ${NSD_OnClick} $PortableBrowseButton BrowsePortableClick

  ${If} $OptionsPageVisited == "1"
    ${If} $InstallEngine == "docker"
      SendMessage $DockerRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $NativeRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
    ${If} $InstallAddPath == "1"
      SendMessage $PathCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
    ${If} $InstallAutostart == "1"
      SendMessage $AutostartCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
    ${If} $InstallTrustCert == "1"
      SendMessage $TrustCertCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
    ${If} $InstallPortableMode == "1"
      SendMessage $PortableCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
      EnableWindow $PortableDirEdit 1
      EnableWindow $PortableBrowseButton 1
      EnableWindow $PathCheckbox 0
      EnableWindow $AutostartCheckbox 0
      SendMessage $PathCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
      SendMessage $AutostartCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
    ${Else}
      EnableWindow $PortableDirEdit 0
      EnableWindow $PortableBrowseButton 0
    ${EndIf}
  ${Else}
    StrCpy $InstallEngine "native"
    StrCpy $InstallAddPath "1"
    StrCpy $InstallAutostart "0"
    StrCpy $InstallTrustCert "0"
    ${If} $InstallPortableMode == "1"
      SendMessage $PortableCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
      EnableWindow $PortableDirEdit 1
      EnableWindow $PortableBrowseButton 1
      EnableWindow $PathCheckbox 0
      EnableWindow $AutostartCheckbox 0
      SendMessage $PathCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
      SendMessage $AutostartCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
    ${Else}
      StrCpy $InstallPortableMode "0"
      Call GetDefaultInstallDir
      StrCpy $InstallPortableDir "$R0"
      EnableWindow $PortableDirEdit 0
      EnableWindow $PortableBrowseButton 0
    ${EndIf}
    ${NSD_SetText} $PortableDirEdit "$InstallPortableDir"
    SendMessage $NativeRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    SendMessage $PathCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
    SendMessage $AutostartCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function PageOptionsLeave
  ${NSD_GetState} $PathCheckbox $0
  StrCpy $InstallAddPath $0
  ${NSD_GetState} $AutostartCheckbox $0
  StrCpy $InstallAutostart $0
  ${NSD_GetState} $TrustCertCheckbox $0
  StrCpy $InstallTrustCert $0
  ${NSD_GetState} $DockerRadio $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallEngine "docker"
  ${Else}
    StrCpy $InstallEngine "native"
  ${EndIf}
  ${NSD_GetState} $PortableCheckbox $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallPortableMode "1"
    ${NSD_GetText} $PortableDirEdit $InstallPortableDir
    ${If} $InstallPortableDir == ""
      Call GetDefaultInstallDir
      StrCpy $InstallPortableDir "$R0"
    ${EndIf}
    StrCpy $INSTDIR "$InstallPortableDir"
  ${Else}
    StrCpy $InstallPortableMode "0"
    Call GetDefaultInstallDir
    StrCpy $InstallPortableDir "$R0"
    StrCpy $INSTDIR "$InstallPortableDir"
  ${EndIf}
  StrCpy $OptionsPageVisited "1"
FunctionEnd

Page custom PageOptions PageOptionsLeave

; 6. Choose install directory
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForExisting
!define MUI_PAGE_CUSTOMFUNCTION_SHOW DirectoryPageShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryPageLeave
!insertmacro MUI_PAGE_DIRECTORY

Function DirectoryPageShow
  Call GetDefaultInstallDir
  ${If} $InstallPortableMode == "1"
    EnableWindow $mui.DirectoryPage.Directory 1
    EnableWindow $mui.DirectoryPage.BrowseButton 1
    SendMessage $mui.DirectoryPage.Directory ${WM_SETTEXT} 0 "STR:$INSTDIR"
  ${Else}
    StrCpy $INSTDIR "$R0"
    SendMessage $mui.DirectoryPage.Directory ${WM_SETTEXT} 0 "STR:$INSTDIR"
    EnableWindow $mui.DirectoryPage.Directory 0
    EnableWindow $mui.DirectoryPage.BrowseButton 0
  ${EndIf}
FunctionEnd

Function DirectoryPageLeave
  ${If} $InstallPortableMode == "1"
    StrCpy $InstallPortableDir "$INSTDIR"
  ${Else}
    Call GetDefaultInstallDir
    StrCpy $INSTDIR "$R0"
    StrCpy $InstallPortableDir "$INSTDIR"
  ${EndIf}
  ${If} $ExistingFound == "1"
  ${AndIf} $InstallAction == "new"
  ${AndIf} $INSTDIR == $ExistingDir
    MessageBox MB_OK|MB_ICONEXCLAMATION "An existing Wepics Server installation already uses this folder. Choose another folder (portable/custom) or Select Update/Reconfigure/Reinstall."
    Abort
  ${EndIf}
FunctionEnd

; 7. Server ports
Page custom PagePorts PagePortsLeave

Function WritePortsScript
  InitPluginsDir
  FileOpen $0 "$PLUGINSDIR\wepics-ports.ps1" w
  FileWrite $0 '$$ErrorActionPreference = "SilentlyContinue"$\r$\n'
  FileWrite $0 '$$h = $$env:WEPICS_HTTP_PORT$\r$\n'
  FileWrite $0 '$$s = $$env:WEPICS_HTTPS_PORT$\r$\n'
  FileWrite $0 'if ($$h -notmatch "^\d+$$" -or $$s -notmatch "^\d+$$") { Write-Output "invalid"; exit 1 }$\r$\n'
  FileWrite $0 '$$hp = [int]$$h$\r$\n'
  FileWrite $0 '$$sp = [int]$$s$\r$\n'
  FileWrite $0 'if ($$hp -lt 1 -or $$hp -gt 65535 -or $$sp -lt 1 -or $$sp -gt 65535 -or $$hp -eq $$sp) { Write-Output "invalid"; exit 1 }$\r$\n'
  FileWrite $0 'Add-Type -AssemblyName System.Windows.Forms | Out-Null$\r$\n'
  FileWrite $0 'function Get-PortOwner([int]$$port) {$\r$\n'
  FileWrite $0 '  $$p = $$null$\r$\n'
  FileWrite $0 '  $$c = Get-NetTCPConnection -State Listen -LocalPort $$port -ErrorAction SilentlyContinue | Select-Object -First 1$\r$\n'
  FileWrite $0 '  if ($$c) { $$p = $$c.OwningProcess }$\r$\n'
  FileWrite $0 '  else {$\r$\n'
  FileWrite $0 '    $$l = netstat -ano -p TCP | Select-String -Pattern ":$$port\s" | Select-Object -First 1$\r$\n'
  FileWrite $0 '    if ($$l) { $$p = ($$l.Line -split "\s+")[-1] }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  if (-not $$p) { return $$null }$\r$\n'
  FileWrite $0 '  $$proc = Get-Process -Id $$p -ErrorAction SilentlyContinue$\r$\n'
  FileWrite $0 '  if ($$proc) {$\r$\n'
  FileWrite $0 '    $$path = ""$\r$\n'
  FileWrite $0 '    try { $$path = $$proc.Path } catch { }$\r$\n'
  FileWrite $0 '    return [pscustomobject]@{ Port = $$port; Pid = [int]$$p; Name = $$proc.ProcessName; Path = $$path }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  return [pscustomobject]@{ Port = $$port; Pid = [int]$$p; Name = "?"; Path = "" }$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileWrite $0 'while ($$true) {$\r$\n'
  FileWrite $0 '  $$owner = $$null$\r$\n'
  FileWrite $0 '  foreach ($$port in @($$hp, $$sp)) {$\r$\n'
  FileWrite $0 '    $$o = Get-PortOwner $$port$\r$\n'
  FileWrite $0 '    if ($$o) { $$owner = $$o; break }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  if (-not $$owner) { exit 0 }$\r$\n'
  FileWrite $0 '  $$isWepics = ($$owner.Name -like "*wepics-server*") -or ([IO.Path]::GetFileName($$owner.Path) -like "wepics-server*")$\r$\n'
  FileWrite $0 '  if ($$isWepics) {$\r$\n'
  FileWrite $0 '    $$msg = "Port $$($$owner.Port) is used by another Wepics Server.`nPID: $$($$owner.Pid)`nName: $$($$owner.Name)`nPath: $$($$owner.Path)`n`nYes = stop that server and continue.`nNo = choose different ports on this page.`nCancel = abort installation."$\r$\n'
  FileWrite $0 '    $$r = [System.Windows.Forms.MessageBox]::Show($$msg, "Wepics Server", [System.Windows.Forms.MessageBoxButtons]::YesNoCancel, [System.Windows.Forms.MessageBoxIcon]::Warning)$\r$\n'
  FileWrite $0 '    if ($$r -eq [System.Windows.Forms.DialogResult]::Yes) {$\r$\n'
  FileWrite $0 '      Stop-Process -Id $$owner.Pid -Force -ErrorAction SilentlyContinue$\r$\n'
  FileWrite $0 '      Start-Sleep -Milliseconds 600$\r$\n'
  FileWrite $0 '      continue$\r$\n'
  FileWrite $0 '    } elseif ($$r -eq [System.Windows.Forms.DialogResult]::No) {$\r$\n'
  FileWrite $0 '      exit 2$\r$\n'
  FileWrite $0 '    } else {$\r$\n'
  FileWrite $0 '      exit 3$\r$\n'
  FileWrite $0 '    }$\r$\n'
  FileWrite $0 '  } else {$\r$\n'
  FileWrite $0 '    $$msg = "Port $$($$owner.Port) is used by another process.`nPID: $$($$owner.Pid)`nName: $$($$owner.Name)`nPath: $$($$owner.Path)`n`nChoose different ports on this page."$\r$\n'
  FileWrite $0 '    [System.Windows.Forms.MessageBox]::Show($$msg, "Wepics Server", [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Warning) | Out-Null$\r$\n'
  FileWrite $0 '    exit 4$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileClose $0
FunctionEnd

Function CheckPorts
  Call WritePortsScript
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_HTTP_PORT", t "$InstallHttpPort")'
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_HTTPS_PORT", t "$InstallHttpsPort")'
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\wepics-ports.ps1"'
  Pop $PortCheckExit
  Pop $PortCheckOutput
FunctionEnd

Function PagePorts
  Call SkipForUpdate
  !insertmacro MUI_HEADER_TEXT "Server Ports" "Choose the HTTP and HTTPS ports for Wepics Server."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 10u "HTTP port"
  Pop $0
  ${NSD_CreateText} 0 12u 80u 12u "$InstallHttpPort"
  Pop $HttpPortEdit
  ${NSD_CreateLabel} 0 34u 100% 10u "HTTPS port"
  Pop $0
  ${NSD_CreateText} 0 46u 80u 12u "$InstallHttpsPort"
  Pop $HttpsPortEdit
  ${NSD_CreateLabel} 0 72u 100% 34u "Defaults: HTTP 33680, HTTPS 33643. If a port is occupied, you can stop another Wepics Server or choose different ports."
  Pop $0
  nsDialogs::Show
FunctionEnd

Function PagePortsLeave
  ${NSD_GetText} $HttpPortEdit $InstallHttpPort
  ${NSD_GetText} $HttpsPortEdit $InstallHttpsPort
  Call CheckPorts
  StrCmp $PortCheckExit "0" ports_ok
  StrCmp $PortCheckExit "2" ports_change
  StrCmp $PortCheckExit "3" ports_cancel
  StrCmp $PortCheckExit "4" ports_change
  MessageBox MB_OK|MB_ICONEXCLAMATION "HTTP and HTTPS ports must be numbers from 1 to 65535 and must be different."
  Abort
  ports_change:
    Abort
  ports_cancel:
    Quit
  ports_ok:
FunctionEnd

Function ComputeInstallAllUsers
  !if "${INSTALLMODE}" == "perMachine"
    StrCpy $InstallAllUsers "1"
  !else if "${INSTALLMODE}" == "currentUser"
    StrCpy $InstallAllUsers "0"
  !else
    ${If} $MultiUser.InstallMode == "AllUsers"
      StrCpy $InstallAllUsers "1"
    ${Else}
      StrCpy $InstallAllUsers "0"
    ${EndIf}
  !endif
FunctionEnd

Function BackupDatabase
  StrCpy $DatabaseBackupError ""
  ${If} $ExistingFound != "1"
    Return
  ${EndIf}
  InitPluginsDir
  SetOutPath $PLUGINSDIR
  File /oname=wepics-db-backup.exe "${MAINBINARYSRCPATH}"
  SetOutPath $INSTDIR

  ${If} $InstallPortable == "1"
    StrCpy $R9 "$INSTDIR\data\config\server.toml"
    StrCpy $R8 "$INSTDIR\data\database\wepics.db"
  ${ElseIf} $InstallAllUsers == "1"
    StrCpy $R9 "$PROGRAMDATA\Wepics\Server\Configs\server.toml"
    StrCpy $R8 "$PROGRAMDATA\Wepics\Server\Database\wepics.db"
  ${Else}
    StrCpy $R9 "$APPDATA\Wepics\Server\Configs\server.toml"
    StrCpy $R8 "$LOCALAPPDATA\Wepics\Server\Database\wepics.db"
  ${EndIf}
  ${IfNot} ${FileExists} "$R9"
    StrCpy $R9 "$APPDATA\Wepics\Server\Configs\config.toml"
    ${If} $InstallPortable == "1"
      StrCpy $R9 "$INSTDIR\data\config\config.toml"
    ${ElseIf} $InstallAllUsers == "1"
      StrCpy $R9 "$PROGRAMDATA\Wepics\Server\Configs\config.toml"
    ${EndIf}
  ${EndIf}

  StrCpy $R7 "$ExistingVersion"
  ${If} $R7 == ""
  ${OrIf} $R7 == "unknown"
    StrCpy $R7 "old"
  ${EndIf}
  nsExec::ExecToStack '"$PLUGINSDIR\wepics-db-backup.exe" backup --server-config "$R9" --fallback-database "$R8" --label "$R7"'
  Pop $0
  Pop $1
  Delete "$PLUGINSDIR\wepics-db-backup.exe"
  ${If} $0 != 0
    StrCpy $DatabaseBackupError "$1"
    DetailPrint "Database backup failed: $1"
  ${Else}
    DetailPrint "$1"
  ${EndIf}
FunctionEnd

Function ComputeInstallLayout
  Call ComputeInstallAllUsers
  ${If} $InstallPortableMode == "1"
    StrCpy $InstallPortable "1"
  ${Else}
    ${If} $InstallAllUsers == "1"
      StrCpy $R8 "$PROGRAMFILES64\Wepics\Server"
    ${Else}
      StrCpy $R8 "$LOCALAPPDATA\Programs\Wepics\Server"
    ${EndIf}
    StrCpy $InstallPortable "0"
    StrCmp $INSTDIR $R8 +2 0
      StrCpy $InstallPortable "1"
  ${EndIf}
  ${If} $InstallPortable == "1"
    StrCpy $InstallConfigDir "$INSTDIR\data\config"
    StrCpy $InstallShimDir "$INSTDIR\shims"
    StrCpy $InstallDataDir "$INSTDIR\data"
    StrCpy $InstallInternalMediaDir "$INSTDIR\data\media"
    StrCpy $InstallInternalDatabaseDir "$INSTDIR\data\database"
    StrCpy $InstallOverrideDir "$INSTDIR\data\site-override"
  ${ElseIf} $InstallAllUsers == "1"
    StrCpy $InstallConfigDir "$PROGRAMDATA\Wepics\Server\Configs"
    StrCpy $InstallShimDir "$PROGRAMFILES64\Wepics\Shims"
    StrCpy $InstallDataDir "$PROGRAMDATA\Wepics\Server"
    StrCpy $InstallInternalMediaDir "$PROGRAMDATA\Wepics\Server\Media"
    StrCpy $InstallInternalDatabaseDir "$PROGRAMDATA\Wepics\Server\Database"
    StrCpy $InstallOverrideDir "$PROGRAMDATA\Wepics\Server\SiteOverride"
  ${Else}
    StrCpy $InstallConfigDir "$APPDATA\Wepics\Server\Configs"
    StrCpy $InstallShimDir "$LOCALAPPDATA\Programs\Wepics\Shims"
    StrCpy $InstallDataDir "$LOCALAPPDATA\Wepics\Server"
    StrCpy $InstallInternalMediaDir "$LOCALAPPDATA\Wepics\Server\Media"
    StrCpy $InstallInternalDatabaseDir "$LOCALAPPDATA\Wepics\Server\Database"
    StrCpy $InstallOverrideDir "$LOCALAPPDATA\Wepics\Server\SiteOverride"
  ${EndIf}
FunctionEnd

Function MediaInternalClick
  EnableWindow $MediaFolderEdit 0
  EnableWindow $MediaBrowseButton 0
  EnableWindow $LibraryDefaultsCheckbox 0
FunctionEnd

Function MediaExternalClick
  EnableWindow $MediaFolderEdit 1
  EnableWindow $MediaBrowseButton 1
  EnableWindow $LibraryDefaultsCheckbox 0
FunctionEnd

Function MediaLibraryClick
  EnableWindow $MediaFolderEdit 0
  EnableWindow $MediaBrowseButton 0
  EnableWindow $LibraryDefaultsCheckbox 1
FunctionEnd

Function BrowseMediaClick
  ${NSD_GetText} $MediaFolderEdit $0
  nsDialogs::SelectFolderDialog "Select the media folder" "$0"
  Pop $0
  ${If} $0 != "error"
    ${NSD_SetText} $MediaFolderEdit "$0"
  ${EndIf}
FunctionEnd

Function PageStorage
  Call SkipForUpdate
  !insertmacro MUI_HEADER_TEXT "Storage Options" "Choose where the media library and database will be stored."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}

  Call ComputeInstallLayout
  StrCpy $R0 "$InstallInternalMediaDir"
  StrCpy $R1 "$InstallInternalDatabaseDir"

  ${NSD_CreateLabel} 0 0 100% 10u "Where should the media library live?"
  Pop $0
  ${NSD_CreateRadioButton} 10u 11u 100% 12u "Internal ($R0)"
  Pop $MediaInternalRadio
  System::Call 'user32::GetWindowLongW(p$MediaInternalRadio, i -16) i .s'
  Pop $2
  IntOp $2 $2 | ${WS_GROUP}
  System::Call 'user32::SetWindowLongW(p$MediaInternalRadio, i -16, i $2)'
  ${NSD_CreateRadioButton} 10u 23u 100% 12u "External folder:"
  Pop $MediaExternalRadio
  ${NSD_CreateText} 30u 35u 190u 12u "$InstallMediaDir"
  Pop $MediaFolderEdit
  ${NSD_CreateButton} 225u 33u 50u 14u "Browse..."
  Pop $MediaBrowseButton
  ${NSD_CreateRadioButton} 10u 49u 100% 12u "Virtual Library (Pictures, Videos, Music; edit with wepics library)"
  Pop $MediaLibraryRadio
  ${NSD_CreateCheckbox} 10u 61u 100% 12u "Add Pictures, Videos and Music folders as library sources"
  Pop $LibraryDefaultsCheckbox
  ${NSD_OnClick} $MediaBrowseButton BrowseMediaClick
  ${NSD_OnClick} $MediaInternalRadio MediaInternalClick
  ${NSD_OnClick} $MediaExternalRadio MediaExternalClick
  ${NSD_OnClick} $MediaLibraryRadio MediaLibraryClick

  ${NSD_CreateLabel} 0 77u 100% 10u "Where should the database (metadata) live?"
  Pop $0
  ${NSD_CreateRadioButton} 10u 88u 100% 12u "Internal ($R1\wepics.db)"
  Pop $DatabaseInternalRadio
  System::Call 'user32::GetWindowLongW(p$DatabaseInternalRadio, i -16) i .s'
  Pop $2
  IntOp $2 $2 | ${WS_GROUP}
  System::Call 'user32::SetWindowLongW(p$DatabaseInternalRadio, i -16, i $2)'
  ${NSD_CreateRadioButton} 10u 101u 100% 12u "Inside the media folder (<media>\.wepics\wepics.db)"
  Pop $DatabaseInsideRadio
  ${NSD_CreateRadioButton} 10u 114u 100% 12u "Beside the media folder (<parent>\<media>.wepics\wepics.db)"
  Pop $DatabaseBesideRadio

  ${If} $StoragePageVisited == "1"
    ${If} $InstallMediaMode == "external"
      SendMessage $MediaExternalRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${ElseIf} $InstallMediaMode == "library"
      SendMessage $MediaLibraryRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $MediaInternalRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
    ${If} $InstallLibraryDefaults == "1"
      SendMessage $LibraryDefaultsCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $LibraryDefaultsCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
    ${EndIf}
    ${If} $InstallDatabaseMode == "inside"
      SendMessage $DatabaseInsideRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${ElseIf} $InstallDatabaseMode == "beside"
      SendMessage $DatabaseBesideRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $DatabaseInternalRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}
  ${Else}
    StrCpy $InstallMediaMode "internal"
    StrCpy $InstallLibraryDefaults "0"
    StrCpy $InstallDatabaseMode "internal"
    StrCpy $InstallMediaDir "$PROFILE\Pictures\Wepics"
    SendMessage $MediaInternalRadio ${BM_SETCHECK} ${BST_CHECKED} 0
    SendMessage $LibraryDefaultsCheckbox ${BM_SETCHECK} ${BST_UNCHECKED} 0
    SendMessage $DatabaseInternalRadio ${BM_SETCHECK} ${BST_CHECKED} 0
  ${EndIf}

  ${If} $InstallMediaMode == "external"
    EnableWindow $MediaFolderEdit 1
    EnableWindow $MediaBrowseButton 1
  ${Else}
    EnableWindow $MediaFolderEdit 0
    EnableWindow $MediaBrowseButton 0
  ${EndIf}
  ${If} $InstallMediaMode == "library"
    EnableWindow $LibraryDefaultsCheckbox 1
  ${Else}
    EnableWindow $LibraryDefaultsCheckbox 0
  ${EndIf}

  nsDialogs::Show
FunctionEnd

Function PageStorageLeave
  ${NSD_GetText} $MediaFolderEdit $InstallMediaDir
  ${NSD_GetState} $MediaExternalRadio $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallMediaMode "external"
  ${Else}
    ${NSD_GetState} $MediaLibraryRadio $0
    ${If} $0 == ${BST_CHECKED}
      StrCpy $InstallMediaMode "library"
    ${Else}
      StrCpy $InstallMediaMode "internal"
    ${EndIf}
  ${EndIf}
  ${NSD_GetState} $DatabaseInsideRadio $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $InstallDatabaseMode "inside"
  ${Else}
    ${NSD_GetState} $DatabaseBesideRadio $0
    ${If} $0 == ${BST_CHECKED}
      StrCpy $InstallDatabaseMode "beside"
    ${Else}
      StrCpy $InstallDatabaseMode "internal"
    ${EndIf}
  ${EndIf}
  ${If} $InstallMediaMode == "library"
    ${NSD_GetState} $LibraryDefaultsCheckbox $0
    StrCpy $InstallLibraryDefaults $0
  ${Else}
    StrCpy $InstallLibraryDefaults "0"
  ${EndIf}
  StrCpy $StoragePageVisited "1"
FunctionEnd

Page custom PageStorage PageStorageLeave

; 7. Start menu shortcut page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
Var AppStartMenuFolder
!insertmacro MUI_PAGE_STARTMENU Application $AppStartMenuFolder

; 7. Installation page
!insertmacro MUI_PAGE_INSTFILES

; 8. Finish page
;
; Don't auto jump to finish page after installation page,
; because the installation page has useful info that can be used debug any issues with the installer.
!define MUI_FINISHPAGE_NOAUTOCLOSE
; Use show readme button in the finish page as a button create a desktop shortcut
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
; Show run app after installation.
!define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINBINARYNAME}.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "start --tray"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishPageShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishPageLeave
Function FinishPageShow
  ${If} $InstallMediaMode == "library"
    ${NSD_CreateCheckbox} 120u 150u 195u 10u "Open Wepics Library Setup"
    Pop $FinishLibraryCheckbox
    SendMessage $FinishLibraryCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0
  ${EndIf}
FunctionEnd
Function FinishPageLeave
  ${If} $InstallMediaMode == "library"
    SendMessage $FinishLibraryCheckbox ${BM_GETCHECK} 0 0 $0
    ${If} $0 == ${BST_CHECKED}
      ExecShell "open" "$SYSDIR\cmd.exe" '/K ""$INSTDIR\${MAINBINARYNAME}.exe" library"'
    ${EndIf}
  ${EndIf}
FunctionEnd
!insertmacro MUI_PAGE_FINISH

; Uninstaller Pages
; 1. Confirm uninstall page
{{#if appdata_paths}}
Var DeleteAppDataCheckbox
Var DeleteAppDataCheckboxState
!define /ifndef WS_EX_LAYOUTRTL         0x00400000
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ConfirmShow
Function un.ConfirmShow
    FindWindow $1 "#32770" "" $HWNDPARENT ; Find inner dialog
    ${If} $(^RTL) == 1
      System::Call 'USER32::CreateWindowEx(i${__NSD_CheckBox_EXSTYLE}|${WS_EX_LAYOUTRTL},t"${__NSD_CheckBox_CLASS}",t "$(deleteAppData)",i${__NSD_CheckBox_STYLE},i 50,i 100,i 400, i 25,i$1,i0,i0,i0)i.s'
    ${Else}
      System::Call 'USER32::CreateWindowEx(i${__NSD_CheckBox_EXSTYLE},t"${__NSD_CheckBox_CLASS}",t "$(deleteAppData)",i${__NSD_CheckBox_STYLE},i 0,i 100,i 400, i 25,i$1,i0,i0,i0)i.s'
    ${EndIf}
    Pop $DeleteAppDataCheckbox
    SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1
    SendMessage $DeleteAppDataCheckbox ${WM_SETFONT} $1 1
FunctionEnd
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ConfirmLeave
Function un.ConfirmLeave
    SendMessage $DeleteAppDataCheckbox ${BM_GETCHECK} 0 0 $DeleteAppDataCheckboxState
FunctionEnd
{{/if}}
!insertmacro MUI_UNPAGE_CONFIRM

; 2. Uninstalling Page
!insertmacro MUI_UNPAGE_INSTFILES

;Languages
{{#each languages}}
!insertmacro MUI_LANGUAGE "{{this}}"
{{/each}}
!insertmacro MUI_RESERVEFILE_LANGDLL
{{#each language_files}}
  !include "{{this}}"
{{/each}}

!macro SetContext
  !if "${INSTALLMODE}" == "currentUser"
    SetShellVarContext current
  !else if "${INSTALLMODE}" == "perMachine"
    SetShellVarContext all
  !endif

  ${If} ${RunningX64}
    !if "${ARCH}" == "x64"
      SetRegView 64
    !else if "${ARCH}" == "arm64"
      SetRegView 64
    !else
      SetRegView 32
    !endif
  ${EndIf}
!macroend

Function .onInit
  StrCpy $PassiveMode "0"
  StrCpy $UpdateRequested "0"
  StrCpy $ExplicitAllUsers "0"
  StrCpy $ExplicitCurrentUser "0"
  StrCpy $InstallAction "new"
  StrCpy $AutoNew "0"
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  IfErrors +2 0
    StrCpy $PassiveMode 1
  ${GetOptions} $CMDLINE "/U" $R0
  IfErrors +2 0
    StrCpy $UpdateRequested "1"
  ${GetOptions} $CMDLINE "/UPDATE" $R0
  IfErrors +2 0
    StrCpy $UpdateRequested "1"
  ${GetOptions} $CMDLINE "/AllUsers" $R0
  IfErrors +2 0
    StrCpy $ExplicitAllUsers "1"
  ${GetOptions} $CMDLINE "/CurrentUser" $R0
  IfErrors +2 0
    StrCpy $ExplicitCurrentUser "1"

  !if "${DISPLAYLANGUAGESELECTOR}" == "true"
    !insertmacro MUI_LANGDLL_DISPLAY
  !endif

  !insertmacro SetContext

  StrCpy $InstallEngine "native"
  StrCpy $InstallAddPath "1"
  StrCpy $InstallAutostart "0"
  StrCpy $InstallTrustCert "0"
  StrCpy $InstallMediaMode "internal"
  StrCpy $InstallMediaDir "$PROFILE\Pictures\Wepics"
  StrCpy $InstallLibraryDefaults "0"
  StrCpy $InstallDatabaseMode "internal"
  StrCpy $StoragePageVisited "0"
  StrCpy $InstallPortableMode "0"
  StrCpy $InstallPortableDir "$LOCALAPPDATA\Programs\Wepics\Server"
  StrCpy $InstallHttpPort "33680"
  StrCpy $InstallHttpsPort "33643"
  ${GetOptions} $CMDLINE "/HTTPPORT" $R0
  IfErrors http_cli_done 0
    StrCpy $InstallHttpPort "$R0"
  http_cli_done:
  ${GetOptions} $CMDLINE "/HTTPSPORT" $R0
  IfErrors https_cli_done 0
    StrCpy $InstallHttpsPort "$R0"
  https_cli_done:
  ${GetOptions} $CMDLINE "/PORTABLE" $R0
  IfErrors portable_cli_done 0
    StrCpy $InstallPortableMode "1"
    StrCpy $InstallPortableDir "$R0"
    StrCpy $INSTDIR "$R0"
  portable_cli_done:
  ${GetOptions} $CMDLINE "/DOCKER" $R0
  IfErrors +2 0
    StrCpy $InstallEngine "docker"
  ${GetOptions} $CMDLINE "/NOPATH" $R0
  IfErrors +2 0
    StrCpy $InstallAddPath "0"
  ${GetOptions} $CMDLINE "/NOAUTOSTART" $R0
  IfErrors +2 0
    StrCpy $InstallAutostart "0"

  ${If} $INSTDIR == ""
    ; Set default install location
    !if "${INSTALLMODE}" == "perMachine"
      ${If} ${RunningX64}
        !if "${ARCH}" == "x64"
          StrCpy $INSTDIR "$PROGRAMFILES64\Wepics\Server"
        !else if "${ARCH}" == "arm64"
          StrCpy $INSTDIR "$PROGRAMFILES64\Wepics\Server"
        !else
          StrCpy $INSTDIR "$PROGRAMFILES\Wepics\Server"
        !endif
      ${Else}
        StrCpy $INSTDIR "$PROGRAMFILES\Wepics\Server"
      ${EndIf}
    !else if "${INSTALLMODE}" == "currentUser"
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Wepics\Server"
    !endif

    Call RestorePreviousInstallLocation
  ${EndIf}

  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_INIT
  !endif

  Call DetectExistingInstallation
  ${If} $ExistingFound == "1"
    ${If} $InstallPortableMode == "1"
      StrCpy $AutoNew "1"
    ${EndIf}
    ${If} $ExplicitAllUsers == "1"
    ${AndIf} $ExistingScope != "System"
      StrCpy $AutoNew "1"
    ${EndIf}
    ${If} $ExplicitCurrentUser == "1"
    ${AndIf} $ExistingScope != "User"
      StrCpy $AutoNew "1"
    ${EndIf}

    ${If} $UpdateRequested == "1"
      StrCpy $InstallAction "update"
      Call UseExistingTarget
    ${ElseIf} $AutoNew == "1"
      StrCpy $InstallAction "new"
    ${Else}
      StrCpy $InstallAction "update"
      Call UseExistingTarget
    ${EndIf}
  ${ElseIf} $UpdateRequested == "1"
    IfSilent silent_no_update 0
    MessageBox MB_OK|MB_ICONSTOP "No existing Wepics Server installation was found to update."
    Abort
    silent_no_update:
      SetErrorLevel 2
      Quit
  ${EndIf}
FunctionEnd


Section EarlyChecks
  ; Abort silent installer if downgrades is disabled
  !if "${ALLOWDOWNGRADES}" == "false"
  IfSilent 0 silent_downgrades_done
    ; If downgrading
    ${If} $R0 == -1
      System::Call 'kernel32::AttachConsole(i -1)i.r0'
      ${If} $0 != 0
        System::Call 'kernel32::GetStdHandle(i -11)i.r0'
        System::call 'kernel32::SetConsoleTextAttribute(i r0, i 0x0004)' ; set red color
        FileWrite $0 "$(silentDowngrades)"
      ${EndIf}
      Abort
    ${EndIf}
  silent_downgrades_done:
  !endif

SectionEnd

{{#if preinstall_section}}
{{unescape_newlines preinstall_section}}
{{/if}}

!macro CheckIfAppIsRunning
  nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
  Pop $R0
  ${If} $R0 = 0
      IfSilent kill 0
      ${IfThen} $PassiveMode != 1 ${|} MessageBox MB_OKCANCEL "$(appRunningOkKill)" IDOK kill IDCANCEL cancel ${|}
      kill:
        nsis_tauri_utils::KillProcess "${MAINBINARYNAME}.exe"
        Pop $R0
        Sleep 500
        ${If} $R0 = 0
          Goto app_check_done
        ${Else}
          IfSilent silent ui
          silent:
            System::Call 'kernel32::AttachConsole(i -1)i.r0'
            ${If} $0 != 0
              System::Call 'kernel32::GetStdHandle(i -11)i.r0'
              System::call 'kernel32::SetConsoleTextAttribute(i r0, i 0x0004)' ; set red color
              FileWrite $0 "$(appRunning)$\n"
            ${EndIf}
            Abort
          ui:
            Abort "$(failedToKillApp)"
        ${EndIf}
      cancel:
        Abort "$(appRunning)"
  ${EndIf}
  app_check_done:
!macroend

Function WriteLauncherConfig
  Call ComputeInstallLayout
  StrCpy $R9 "$InstallAllUsers"
  CreateDirectory "$InstallConfigDir"
  CreateDirectory "$InstallOverrideDir"

  FileOpen $0 "$InstallConfigDir\launcher.toml" w
  FileWrite $0 "[engine]$\r$\n"
  FileWrite $0 "mode = $\"$InstallEngine$\"$\r$\n"
  FileWrite $0 "$\r$\n[server]$\r$\n"
  FileWrite $0 "http_port = $InstallHttpPort$\r$\n"
  FileWrite $0 "https_port = $InstallHttpsPort$\r$\n"
  FileWrite $0 "$\r$\n[native]$\r$\n"
  ${If} $InstallPortable == "1"
    FileWrite $0 "install_dir = '$INSTDIR'$\r$\n"
  ${EndIf}
  FileWrite $0 "$\r$\n[startup]$\r$\n"
  ${If} $InstallAutostart == "1"
    FileWrite $0 "enabled = true$\r$\n"
  ${Else}
    FileWrite $0 "enabled = false$\r$\n"
  ${EndIf}
  ${If} $R9 == "1"
    FileWrite $0 "with_tray = false$\r$\n"
  ${Else}
    FileWrite $0 "with_tray = true$\r$\n"
  ${EndIf}
  FileWrite $0 "engine = $\"$InstallEngine$\"$\r$\n"
  FileClose $0

  ${If} $InstallPortable == "0"
    CreateDirectory "$InstallDataDir"
    CreateDirectory "$InstallInternalMediaDir"
    CreateDirectory "$InstallInternalDatabaseDir"
  ${EndIf}

  ; Let the launcher resolve and write the storage paths into launcher.toml
  ; and into the server's server.toml.
  ${If} $InstallMediaMode == "external"
    StrCpy $R0 '$\"$INSTDIR\${MAINBINARYNAME}.exe$\" storage --media external --media-dir $\"$InstallMediaDir$\" --database $InstallDatabaseMode'
  ${ElseIf} $InstallMediaMode == "library"
    StrCpy $R0 '$\"$INSTDIR\${MAINBINARYNAME}.exe$\" storage --media library --database $InstallDatabaseMode'
    ${If} $InstallLibraryDefaults == "1"
      StrCpy $R0 '$R0 --default-sources'
    ${EndIf}
  ${Else}
    StrCpy $R0 '$\"$INSTDIR\${MAINBINARYNAME}.exe$\" storage --media internal --database $InstallDatabaseMode'
  ${EndIf}
  nsExec::ExecToStack $R0
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "Wepics could not configure the storage folders:$\r$\n$1"
  ${EndIf}
  StrCpy $R0 '$\"$INSTDIR\${MAINBINARYNAME}.exe$\" ports --http $InstallHttpPort --https $InstallHttpsPort'
  nsExec::ExecToStack $R0
  Pop $0
  Pop $1
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "Wepics could not write the server ports:$\r$\n$1"
  ${EndIf}

  ${If} $R9 == "1"
    nsExec::ExecToStack 'icacls "C:\ProgramData\Wepics" /grant "*S-1-5-32-545:(OI)(CI)M" /T /Q'
    Pop $0
    Pop $1
  ${EndIf}

  ${If} $InstallTrustCert == "1"
    ${If} $R9 == "1"
      nsExec::ExecToStack '"$INSTDIR\${MAINBINARYNAME}.exe" trust-cert --system'
    ${Else}
      nsExec::ExecToStack '"$INSTDIR\${MAINBINARYNAME}.exe" trust-cert'
    ${EndIf}
    Pop $0
    Pop $1
  ${EndIf}
FunctionEnd

Function WriteShims
  CreateDirectory "$InstallShimDir"
  ${If} $InstallPortable == "1"
    StrCpy $R0 "..\wepics-launcher.exe"
    StrCpy $R1 "..\app\wepics.exe"
  ${Else}
    StrCpy $R0 "..\Server\wepics-launcher.exe"
    StrCpy $R1 "..\App\wepics.exe"
  ${EndIf}
  FileOpen $0 "$InstallShimDir\wepics-launcher.cmd" w
  FileWrite $0 "@echo off$\r$\n$\"%~dp0$R0$\" %*$\r$\n"
  FileClose $0
  FileOpen $0 "$InstallShimDir\wepics.cmd" w
  FileWrite $0 "@echo off$\r$\nsetlocal$\r$\nset $\"APP=%~dp0$R1$\"$\r$\nif exist $\"%APP%$\" ($\r$\n  $\"%APP%$\" %*$\r$\n) else ($\r$\n  $\"%~dp0$R0$\" %*$\r$\n)$\r$\n"
  FileClose $0
FunctionEnd

; NSIS strings are limited to 1024 characters, so ReadRegStr returns an empty
; string for a long PATH. Read the raw registry value through PowerShell instead,
; preserve its value kind, and never write PATH when reading it fails.
!macro WritePathUpdateScript
  InitPluginsDir
  FileOpen $0 "$PLUGINSDIR\wepics-path.ps1" w
  FileWrite $0 '$$ErrorActionPreference = "Stop"$\r$\n'
  FileWrite $0 '$$op = $$env:WEPICS_PATH_OP$\r$\n'
  FileWrite $0 '$$scope = $$env:WEPICS_PATH_SCOPE$\r$\n'
  FileWrite $0 'if ($$scope -eq "User") {$\r$\n'
  FileWrite $0 '  $$root = [Microsoft.Win32.Registry]::CurrentUser$\r$\n'
  FileWrite $0 '  $$sub = "Environment"$\r$\n'
  FileWrite $0 '} elseif ($$scope -eq "Machine") {$\r$\n'
  FileWrite $0 '  $$root = [Microsoft.Win32.Registry]::LocalMachine$\r$\n'
  FileWrite $0 '  $$sub = "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"$\r$\n'
  FileWrite $0 '} else { exit 2 }$\r$\n'
  FileWrite $0 '$$dirs = @()$\r$\n'
  FileWrite $0 'foreach ($$d in ($$env:WEPICS_PATH_DIRS -split "\|")) {$\r$\n'
  FileWrite $0 '  if (-not [string]::IsNullOrWhiteSpace($$d)) { $$dirs += $$d.Trim() }$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileWrite $0 'if ($$dirs.Count -eq 0) { exit 2 }$\r$\n'
  FileWrite $0 'function Normalize-PathEntry($$value) {$\r$\n'
  FileWrite $0 '  if ($$null -eq $$value) { return "" }$\r$\n'
  FileWrite $0 '  $$t = ([string]$$value).Trim()$\r$\n'
  FileWrite $0 '  $$q = [string][char]34$\r$\n'
  FileWrite $0 '  if (($$t.Length -ge 2) -and $$t.StartsWith($$q) -and $$t.EndsWith($$q)) { $$t = $$t.Substring(1, $$t.Length - 2) }$\r$\n'
  FileWrite $0 '  $$t = $$t.TrimEnd([char]92)$\r$\n'
  FileWrite $0 '  if ($$t -eq "") { return "" }$\r$\n'
  FileWrite $0 '  return $$t.ToLowerInvariant()$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileWrite $0 '$$targets = @()$\r$\n'
  FileWrite $0 'foreach ($$d in $$dirs) {$\r$\n'
  FileWrite $0 '  $$n = Normalize-PathEntry $$d$\r$\n'
  FileWrite $0 '  if ($$n -eq "") { exit 2 }$\r$\n'
  FileWrite $0 '  $$targets += $$n$\r$\n'
  FileWrite $0 '}$\r$\n'
  FileWrite $0 'try { $$key = $$root.OpenSubKey($$sub, $$true) } catch { exit 3 }$\r$\n'
  FileWrite $0 'if ($$null -eq $$key) { exit 3 }$\r$\n'
  FileWrite $0 'try {$\r$\n'
  FileWrite $0 '  $$raw = $$key.GetValue("Path", $$null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)$\r$\n'
  FileWrite $0 '  if ($$null -eq $$raw) { $$kind = [Microsoft.Win32.RegistryValueKind]::ExpandString } else { $$kind = $$key.GetValueKind("Path") }$\r$\n'
  FileWrite $0 '} catch { $$key.Close(); exit 4 }$\r$\n'
  FileWrite $0 '$$rawText = if ($$null -eq $$raw) { "" } else { [string]$$raw }$\r$\n'
  FileWrite $0 'if ($$op -eq "remove") {$\r$\n'
  FileWrite $0 '  if ($$null -eq $$raw) { $$key.Close(); exit 0 }$\r$\n'
  FileWrite $0 '  $$kept = New-Object System.Collections.Generic.List[string]$\r$\n'
  FileWrite $0 '  $$changed = $$false$\r$\n'
  FileWrite $0 '  foreach ($$entry in ($$rawText -split ";")) {$\r$\n'
  FileWrite $0 '    $$norm = Normalize-PathEntry $$entry$\r$\n'
  FileWrite $0 '    if (($$norm -ne "") -and ($$targets -contains $$norm)) { $$changed = $$true } else { $$kept.Add([string]$$entry) }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  if (-not $$changed) { $$key.Close(); exit 0 }$\r$\n'
  FileWrite $0 '  $$newText = $$kept -join ";"$\r$\n'
  FileWrite $0 '} elseif ($$op -eq "add") {$\r$\n'
  FileWrite $0 '  $$dir = $$dirs[0]$\r$\n'
  FileWrite $0 '  $$target = $$targets[0]$\r$\n'
  FileWrite $0 '  if ($$rawText -ne "") {$\r$\n'
  FileWrite $0 '    foreach ($$entry in ($$rawText -split ";")) {$\r$\n'
  FileWrite $0 '      if ((Normalize-PathEntry $$entry) -eq $$target) { $$key.Close(); exit 0 }$\r$\n'
  FileWrite $0 '    }$\r$\n'
  FileWrite $0 '  }$\r$\n'
  FileWrite $0 '  if ($$rawText -eq "") { $$newText = $$dir }$\r$\n'
  FileWrite $0 '  elseif ($$rawText.EndsWith(";")) { $$newText = $$rawText + $$dir }$\r$\n'
  FileWrite $0 '  else { $$newText = $$rawText + ";" + $$dir }$\r$\n'
  FileWrite $0 '} else { $$key.Close(); exit 2 }$\r$\n'
  FileWrite $0 'try { $$key.SetValue("Path", $$newText, $$kind) } catch { $$key.Close(); exit 5 }$\r$\n'
  FileWrite $0 '$$key.Close()$\r$\n'
  FileWrite $0 'exit 0$\r$\n'
  FileClose $0
!macroend

!macro RunPathUpdate
  !insertmacro WritePathUpdateScript
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\wepics-path.ps1"'
  Pop $PathScriptExit
  Pop $PathScriptOutput
!macroend

Function AddInstallToPath
  StrCpy $R0 "User"
  !if "${INSTALLMODE}" == "perMachine"
    StrCpy $R0 "Machine"
  !else if "${INSTALLMODE}" == "currentUser"
    StrCpy $R0 "User"
  !else
    ${If} $MultiUser.InstallMode == "AllUsers"
      StrCpy $R0 "Machine"
    ${Else}
      StrCpy $R0 "User"
    ${EndIf}
  !endif
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_OP", t "add")'
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_SCOPE", t "$R0")'
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_DIRS", t "$InstallShimDir")'
  !insertmacro RunPathUpdate
  StrCmp $PathScriptExit "0" path_add_done
  IfSilent path_add_done
  MessageBox MB_OK|MB_ICONEXCLAMATION "Wepics could not update PATH. Your PATH was left unchanged.$\r$\n$PathScriptOutput"
  path_add_done:
FunctionEnd

Function WriteAutostart
  !if "${INSTALLMODE}" == "perMachine"
    nsExec::ExecToStack 'schtasks /Create /TN "Wepics Server" /SC ONSTART /RU SYSTEM /RL HIGHEST /TR "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" start --wait" /F'
    Pop $0
    Pop $1
  !else if "${INSTALLMODE}" == "currentUser"
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" start --tray"
  !else
    ${If} $MultiUser.InstallMode == "AllUsers"
      nsExec::ExecToStack 'schtasks /Create /TN "Wepics Server" /SC ONSTART /RU SYSTEM /RL HIGHEST /TR "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" start --wait" /F'
      Pop $0
      Pop $1
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics"
    ${Else}
      WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" start --tray"
    ${EndIf}
  !endif
FunctionEnd

Function DisableAutostart
  ; Clear a stale entry from an earlier installation when autostart is not
  ; selected, so an unchecked box really disables it.
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics"
  !if "${INSTALLMODE}" == "perMachine"
    nsExec::ExecToStack 'schtasks /Delete /TN "Wepics Server" /F'
    Pop $0
    Pop $1
  !else if "${INSTALLMODE}" == "both"
    ${If} $MultiUser.InstallMode == "AllUsers"
      nsExec::ExecToStack 'schtasks /Delete /TN "Wepics Server" /F'
      Pop $0
      Pop $1
    ${EndIf}
  !endif
FunctionEnd

!macro CheckIfServerIsRunning
  nsis_tauri_utils::FindProcess "wepics-server.exe"
  Pop $R0
  ${If} $R0 = 0
      IfSilent server_kill 0
      ${IfThen} $PassiveMode != 1 ${|} MessageBox MB_OKCANCEL "$(appRunningOkKill)" IDOK server_kill IDCANCEL server_cancel ${|}
      server_kill:
        nsis_tauri_utils::KillProcess "wepics-server.exe"
        Pop $R0
        Sleep 500
        ${If} $R0 = 0
          Goto server_check_done
        ${Else}
          IfSilent server_silent server_ui
          server_silent:
            Abort
          server_ui:
            Abort "$(failedToKillApp)"
        ${EndIf}
      server_cancel:
        Abort "$(appRunning)"
  ${EndIf}
  server_check_done:
!macroend

Section Install
  StrCpy $ServerWasRunning "0"
  StrCpy $TrayWasRunning "0"
  ${If} $InstallAction == "update"
    nsis_tauri_utils::FindProcess "wepics-server.exe"
    Pop $R0
    ${If} $R0 == 0
      StrCpy $ServerWasRunning "1"
    ${EndIf}
    nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
    Pop $R0
    ${If} $R0 == 0
      StrCpy $TrayWasRunning "1"
    ${EndIf}
  ${EndIf}

  SetOutPath $INSTDIR

  !insertmacro CheckIfAppIsRunning
  !insertmacro CheckIfServerIsRunning
  Call ComputeInstallLayout
  ${If} $InstallAction != "new"
    Call BackupDatabase
    ${If} $DatabaseBackupError != ""
      Abort "Could not back up the Wepics database before updating:$\r$\n$DatabaseBackupError"
    ${EndIf}
  ${EndIf}
  ${If} $InstallAction == "reinstall"
    Call UninstallExistingForReinstall
    CreateDirectory "$INSTDIR"
    SetOutPath "$INSTDIR"
  ${EndIf}

  ; Remove previous resource trees. Portable/all-in-one installs keep the
  ; archive's lowercase snake_case names; installed layouts use UpperCamelCase.
  RMDir /r "$INSTDIR\Site"
  RMDir /r "$INSTDIR\Tools"
  RMDir /r "$INSTDIR\site"
  RMDir /r "$INSTDIR\tools"

  ; Copy main executable
  File "${MAINBINARYSRCPATH}"

  ; Create resources directory structure
  {{#each resources_dirs}}
    CreateDirectory "$INSTDIR\\{{this}}"
  {{/each}}

  ; Copy resources
  {{#each resources}}
    File /a "/oname={{this}}" "{{@key}}"
  {{/each}}

  ; Copy external binaries
  {{#each binaries}}
    File /a "/oname={{this}}" "{{@key}}"
  {{/each}}

  ${If} $InstallPortable == "0"
    ${If} ${FileExists} "$INSTDIR\site\*.*"
      Rename "$INSTDIR\site" "$INSTDIR\Site"
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\tools\*.*"
      Rename "$INSTDIR\tools" "$INSTDIR\Tools"
    ${EndIf}
  ${EndIf}

  ; Update keeps the existing launcher/server configuration and integration.
  ${If} $InstallAction == "update"
    Call WriteShims
  ${Else}
    ; Write launcher.toml only after the user has confirmed the installation
    Call WriteLauncherConfig
    Call WriteShims
    ${If} $InstallPortable == "0"
      ${If} $InstallAddPath == "1"
        Call AddInstallToPath
      ${EndIf}
      ${If} $InstallAutostart == "1"
        Call WriteAutostart
      ${Else}
        Call DisableAutostart
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; Create uninstaller (a portable folder keeps its own local uninstaller,
  ; without registering itself as the machine-wide Wepics Server).
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ${If} $InstallPortable == "0"
    ; Create file associations
    {{#each file_associations as |association| ~}}
      {{#each association.extensions as |ext| ~}}
         !insertmacro APP_ASSOCIATE "{{ext}}" "{{or association.name ext}}" "{{association-description association.description ext}}" "$INSTDIR\${MAINBINARYNAME}.exe,0" "Open with ${PRODUCTNAME}" "$INSTDIR\${MAINBINARYNAME}.exe $\"%1$\""
      {{/each}}
    {{/each}}

    ; Register deep links
    {{#each deep_link_protocols as |protocol| ~}}
      WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "URL Protocol" ""
      WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "" "URL:${BUNDLEID} protocol"
      WriteRegStr SHCTX "Software\Classes\\{{protocol}}\DefaultIcon" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\",0"
      WriteRegStr SHCTX "Software\Classes\\{{protocol}}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
    {{/each}}

    ; Save $INSTDIR in registry for future installations
    WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $INSTDIR

    !if "${INSTALLMODE}" == "both"
      ; Save install mode to be selected by default for the next installation such as updating
      ; or when uninstalling
      WriteRegStr SHCTX "${UNINSTKEY}" $MultiUser.InstallMode 1
    !endif

    ; Registry information for add/remove programs
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
    WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr SHCTX "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
    WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
    WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
    WriteRegDWORD SHCTX "${UNINSTKEY}" "NoModify" "1"
    WriteRegDWORD SHCTX "${UNINSTKEY}" "NoRepair" "1"
    WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" "${ESTIMATEDSIZE}"
    DeleteRegKey SHCTX "${LEGACYUNINSTKEY}"

    ; Create start menu shortcut (GUI)
    !insertmacro MUI_STARTMENU_WRITE_BEGIN Application
      Call CreateStartMenuShortcut
    !insertmacro MUI_STARTMENU_WRITE_END

    ; Create shortcuts for silent and passive installers, which
    ; can be disabled by passing `/NS` flag
    ; GUI installer has buttons for users to control creating them
    IfSilent check_ns_flag 0
    ${IfThen} $PassiveMode == 1 ${|} Goto check_ns_flag ${|}
    Goto shortcuts_done
    check_ns_flag:
      ${GetOptions} $CMDLINE "/NS" $R0
      IfErrors 0 shortcuts_done
        Call CreateDesktopShortcut
        Call CreateStartMenuShortcut
    shortcuts_done:
  ${EndIf}

  ; Update restores the server/tray state that existed before the update.
  ${If} $InstallAction == "update"
    ${If} $ServerWasRunning == "1"
      ${If} $TrayWasRunning == "1"
        Exec '"$INSTDIR\${MAINBINARYNAME}.exe" start --tray'
      ${Else}
        Exec '"$INSTDIR\${MAINBINARYNAME}.exe" start'
      ${EndIf}
    ${ElseIf} $TrayWasRunning == "1"
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe" tray'
    ${EndIf}
  ${EndIf}

  ; Auto close this page for passive mode
  ${IfThen} $PassiveMode == 1 ${|} SetAutoClose true ${|}
SectionEnd

Function .onInstSuccess
  ; Check for `/R` flag only in silent and passive installers because
  ; GUI installer has a toggle for the user to (re)start the app
  IfSilent check_r_flag 0
  ${IfThen} $PassiveMode == 1 ${|} Goto check_r_flag ${|}
  Goto run_done
  check_r_flag:
    ${GetOptions} $CMDLINE "/R" $R0
    IfErrors run_done 0
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
  run_done:
FunctionEnd

Function un.onInit
  !insertmacro SetContext

  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_UNINIT
  !endif

  StrCpy $UnInstallPortable "1"
  ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Wepics\Server"
    StrCpy $UnInstallPortable "0"
  ${ElseIf} $INSTDIR == "$PROGRAMFILES64\Wepics\Server"
    StrCpy $UnInstallPortable "0"
  ${EndIf}

  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Function un.RemoveShimFromPath
  StrCpy $R0 ""
  StrCpy $R1 "User"
  StrCpy $R2 ""
  ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Wepics\Server"
    StrCpy $R0 "$LOCALAPPDATA\Programs\Wepics\Shims"
    StrCpy $R1 "User"
    StrCpy $R2 "$LOCALAPPDATA\Programs\Wepics\Shims|$INSTDIR\Shims|$INSTDIR\shims"
  ${ElseIf} $INSTDIR == "$PROGRAMFILES64\Wepics\Server"
    StrCpy $R0 "$PROGRAMFILES64\Wepics\Shims"
    StrCpy $R1 "Machine"
    StrCpy $R2 "$PROGRAMFILES64\Wepics\Shims|$INSTDIR\Shims|$INSTDIR\shims"
  ${Else}
    StrCpy $R0 "$INSTDIR\shims"
    StrCpy $R1 "User"
    StrCpy $R2 "$INSTDIR\shims"
  ${EndIf}
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_OP", t "remove")'
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_SCOPE", t "$R1")'
  System::Call 'kernel32::SetEnvironmentVariable(t "WEPICS_PATH_DIRS", t "$R2")'
  !insertmacro RunPathUpdate
  Delete "$R0\wepics.cmd"
  Delete "$R0\wepics-launcher.cmd"
  Delete "$R0\wepics-server.cmd"
  RMDir /r "$R0"
  ; Also clean the old in-install shim locations.
  Delete "$INSTDIR\Shims\wepics.cmd"
  Delete "$INSTDIR\Shims\wepics-launcher.cmd"
  Delete "$INSTDIR\shims\wepics.cmd"
  Delete "$INSTDIR\shims\wepics-launcher.cmd"
  Delete "$INSTDIR\shims\wepics-server.cmd"
  RMDir /r "$INSTDIR\Shims"
  RMDir /r "$INSTDIR\shims"
FunctionEnd

Section Uninstall
  !insertmacro CheckIfAppIsRunning
  !insertmacro CheckIfServerIsRunning
  Call un.RemoveShimFromPath

  ; Delete the app directory and its content from disk
  ; Copy main executable
  Delete "$INSTDIR\${MAINBINARYNAME}.exe"

  ; Delete resources
  {{#each resources}}
    Delete "$INSTDIR\\{{this}}"
  {{/each}}

  ; Delete external binaries
  {{#each binaries}}
    Delete "$INSTDIR\\{{this}}"
  {{/each}}

  ${If} $UnInstallPortable == "0"
    ; Delete app associations
    {{#each file_associations as |association| ~}}
      {{#each association.extensions as |ext| ~}}
        !insertmacro APP_UNASSOCIATE "{{ext}}" "{{or association.name ext}}"
      {{/each}}
    {{/each}}

    ; Delete deep links
    {{#each deep_link_protocols as |protocol| ~}}
      ReadRegStr $R7 SHCTX "Software\Classes\\{{protocol}}\shell\open\command" ""
      !if $R7 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
        DeleteRegKey SHCTX "Software\Classes\\{{protocol}}"
      !endif
    {{/each}}
  ${EndIf}

  ; Delete launcher config, shims and uninstaller
  Delete "$INSTDIR\launcher.toml"
  Delete "$INSTDIR\wepics.cmd"
  Delete "$INSTDIR\wepics.sh"
  Delete "$INSTDIR\wepics-launcher.cmd"
  Delete "$INSTDIR\wepics-launcher.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\Site"
  RMDir /r "$INSTDIR\Tools"
  RMDir /r "$INSTDIR\public"
  RMDir /r "$INSTDIR\site"
  RMDir /r "$INSTDIR\tools"
  RMDir /r "$INSTDIR\Shims"
  RMDir /r "$INSTDIR\shims"
  RMDir /r "$INSTDIR\data\config"
  ${If} $UnInstallPortable == "0"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics"
    DeleteRegValue HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "Wepics"
    nsExec::ExecToStack 'schtasks /Delete /TN "Wepics Server" /F'
    Pop $0
    Pop $1
  ${EndIf}

  {{#each resources_dirs}}
  RMDir /REBOOTOK "$INSTDIR\\{{this}}"
  {{/each}}
  RMDir "$INSTDIR"

  ${If} $UnInstallPortable == "0"
    ; Remove start menu shortcut
    !insertmacro MUI_STARTMENU_GETFOLDER Application $AppStartMenuFolder
    Delete "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
    Delete "$SMPROGRAMS\$AppStartMenuFolder\Wepics.lnk"
    RMDir "$SMPROGRAMS\$AppStartMenuFolder"

    ; Remove desktop shortcuts
    Delete "$DESKTOP\${PRODUCTNAME}.lnk"

    ; Remove registry information for add/remove programs
    !if "${INSTALLMODE}" == "both"
      DeleteRegKey SHCTX "${UNINSTKEY}"
    !else if "${INSTALLMODE}" == "perMachine"
      DeleteRegKey HKLM "${UNINSTKEY}"
    !else
      DeleteRegKey HKCU "${UNINSTKEY}"
    !endif

    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"

    ; Delete app data
    {{#if appdata_paths}}
    ${If} $DeleteAppDataCheckboxState == 1
        SetShellVarContext current
        {{#each appdata_paths}}
        RmDir /r "{{unescape_dollar_sign this}}"
        {{/each}}
    ${EndIf}
    {{/if}}
  ${EndIf}

  ${GetOptions} $CMDLINE "/P" $R0
  IfErrors +2 0
    SetAutoClose true
SectionEnd

Function RestorePreviousInstallLocation
  !if "${INSTALLMODE}" == "perMachine"
    StrCpy $INSTDIR "$PROGRAMFILES64\Wepics\Server"
  !else if "${INSTALLMODE}" == "currentUser"
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Wepics\Server"
  !else
    ${If} $MultiUser.InstallMode == "AllUsers"
      StrCpy $INSTDIR "$PROGRAMFILES64\Wepics\Server"
    ${Else}
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Wepics\Server"
    ${EndIf}
  !endif
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode == 1  ${|} Abort ${|}
FunctionEnd

Function SkipInstallModePage
  ${If} $PassiveMode == 1
  ${OrIf} $InstallAction != "new"
    Abort
  ${EndIf}
FunctionEnd

Function SkipForUpdate
  ${If} $PassiveMode == 1
  ${OrIf} $InstallAction == "update"
    Abort
  ${EndIf}
FunctionEnd

Function SkipForExisting
  ${If} $PassiveMode == 1
  ${OrIf} $InstallAction != "new"
    Abort
  ${EndIf}
FunctionEnd

Function CreateDesktopShortcut
  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "tray --foreground"
  ApplicationID::Set "$DESKTOP\${PRODUCTNAME}.lnk" "${IDENTIFIER}"
FunctionEnd

Function CreateStartMenuShortcut
  CreateDirectory "$SMPROGRAMS\$AppStartMenuFolder"
  CreateShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "tray --foreground"
  ApplicationID::Set "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "${IDENTIFIER}"
  CreateShortcut "$SMPROGRAMS\$AppStartMenuFolder\Wepics.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "tray --foreground"
  ApplicationID::Set "$SMPROGRAMS\$AppStartMenuFolder\Wepics.lnk" "${IDENTIFIER}"
FunctionEnd
