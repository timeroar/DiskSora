Unicode true
!include "x64.nsh"
!include "MUI2.nsh"
!define MUI_ICON "..\..\crates\disksora-desktop\winres\disksora.ico"
!define MUI_UNICON "${MUI_ICON}"
!define MUI_ABORTWARNING
SetCompressor /SOLID lzma
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "DiskSora"
VIAddVersionKey "FileDescription" "DiskSora Setup"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 timeroar"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\DiskSora"
Name "DiskSora"
OutFile "${SETUP_PATH}"
RequestExecutionLevel admin
InstallDir "$PROGRAMFILES64\DiskSora"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD}\LICENSE"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\DiskSora.exe"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopShortcut)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopShortcut
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
LangString DesktopShortcut ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopShortcut ${LANG_SIMPCHINESE} "创建桌面快捷方式"

Function DesktopShortcut
    SetShellVarContext all
    SetRegView 64
    CreateShortcut "$DESKTOP\DiskSora.lnk" "$INSTDIR\DiskSora.exe"
    WriteRegDWORD HKLM "${ARP}" "DesktopShortcut" 1
FunctionEnd

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "DiskSora requires 64-bit Windows."
        Abort
    ${EndIf}
    StrCpy $INSTDIR "$PROGRAMFILES64\DiskSora"
FunctionEnd

Section
    SetShellVarContext all
    SetRegView 64
    SetOutPath "$INSTDIR"
    File /r "${PAYLOAD}\*"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\DiskSora.lnk" "$INSTDIR\DiskSora.exe"
    WriteRegStr HKLM "${ARP}" "URLInfoAbout" "https://github.com/timeroar/DiskSora"
    WriteRegStr HKLM "${ARP}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKLM "${ARP}" "DisplayName" "DiskSora"
    WriteRegStr HKLM "${ARP}" "Publisher" "timeroar"
    WriteRegStr HKLM "${ARP}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKLM "${ARP}" "DisplayIcon" "$INSTDIR\DiskSora.exe"
    WriteRegStr HKLM "${ARP}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${ARP}" "NoModify" 1
    WriteRegDWORD HKLM "${ARP}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    SetRegView 64
    StrCpy $INSTDIR "$PROGRAMFILES64\DiskSora"
    Delete "$INSTDIR\DiskSora.exe"
    Delete "$INSTDIR\README.txt"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\licenses\RID-Uninstaller.txt"
    Delete "$INSTDIR\licenses\czkawka_core.txt"
    Delete "$INSTDIR\licenses\GPUI-Apache-2.0.txt"
    Delete "$INSTDIR\licenses\Lucide.txt"
    Delete "$INSTDIR\licenses\rawler-LGPL-2.1.txt"
    RMDir "$INSTDIR\licenses"
    ReadRegDWORD $0 HKLM "${ARP}" "DesktopShortcut"
    ${If} $0 == 1
        Delete "$DESKTOP\DiskSora.lnk"
    ${EndIf}
    Delete "$SMPROGRAMS\DiskSora.lnk"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "${ARP}"
SectionEnd
