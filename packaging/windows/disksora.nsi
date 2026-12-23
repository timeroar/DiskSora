Unicode true
!include "x64.nsh"
!include "MUI2.nsh"
!define MUI_ICON "..\..\crates\disksora-desktop\winres\disksora.ico"
!define MUI_UNICON "${MUI_ICON}"
!define MUI_ABORTWARNING
SetCompressor /SOLID lzma
VIProductVersion "${APP_VERSION_NUMERIC}.0"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "ProductName" "DiskSora"
VIAddVersionKey "FileDescription" "DiskSora Setup"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 timeroar"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\DiskSora"
Name "DiskSora"
OutFile "${SETUP_PATH}"
RequestExecutionLevel admin
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD}\LICENSE"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckDirectory
!insertmacro MUI_PAGE_DIRECTORY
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

LangString FolderConflict ${LANG_ENGLISH} "Choose a separate folder for DiskSora to avoid overwriting existing files."
LangString FolderConflict ${LANG_SIMPCHINESE} "请选择单独的安装目录，以免覆盖已有文件。"

Var PreviousDir
Function CheckDirectory
    ${If} $INSTDIR == $PreviousDir
    ${AndIfNot} ${FileExists} "$INSTDIR\DiskSora.portable"
        Return
    ${EndIf}
    ; Only an empty folder or the registered installation is safe to use.
    FindFirst $0 $1 "$INSTDIR\*"
    ${While} $1 != ""
        ${If} $1 != "."
        ${AndIf} $1 != ".."
            FindClose $0
            MessageBox MB_ICONEXCLAMATION "$(FolderConflict)" /SD IDOK
            Abort
        ${EndIf}
        FindNext $0 $1
    ${EndWhile}
    FindClose $0
FunctionEnd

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
    SetRegView 64
    ReadRegStr $PreviousDir HKLM "${ARP}" "InstallLocation"
    ${If} $PreviousDir != ""
    ${AndIfNot} ${FileExists} "$PreviousDir\DiskSora.exe"
        StrCpy $PreviousDir ""
    ${EndIf}
    ; Preserve an explicit /D= override. Otherwise reuse the installed location.
    ${If} $INSTDIR == ""
        ${If} $PreviousDir != ""
            StrCpy $INSTDIR $PreviousDir
        ${Else}
            StrCpy $INSTDIR "$PROGRAMFILES64\DiskSora"
        ${EndIf}
    ${EndIf}
FunctionEnd

Section
    SetShellVarContext all
    SetRegView 64
    IfSilent 0 +2
    Call CheckDirectory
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
    ReadRegStr $0 HKLM "${ARP}" "InstallLocation"
    ${If} $0 != $INSTDIR
        Abort
    ${EndIf}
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
