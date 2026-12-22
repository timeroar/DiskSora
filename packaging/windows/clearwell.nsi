Unicode true
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\Clearwell"
Name "Clearwell"
OutFile "${SETUP_PATH}"
RequestExecutionLevel admin
InstallDir "$PROGRAMFILES64\Clearwell"
Page license
LicenseData "${PAYLOAD}\LICENSE"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_ICONSTOP "Clearwell requires 64-bit Windows."
        Abort
    ${EndIf}
    StrCpy $INSTDIR "$PROGRAMFILES64\Clearwell"
FunctionEnd

Section
    SetShellVarContext all
    SetRegView 64
    SetOutPath "$INSTDIR"
    File /r "${PAYLOAD}\*"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Clearwell.lnk" "$INSTDIR\dupclean.exe"
    WriteRegStr HKLM "${ARP}" "DisplayName" "Clearwell"
    WriteRegStr HKLM "${ARP}" "Publisher" "timeroar"
    WriteRegStr HKLM "${ARP}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKLM "${ARP}" "DisplayIcon" "$INSTDIR\dupclean.exe"
    WriteRegStr HKLM "${ARP}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${ARP}" "NoModify" 1
    WriteRegDWORD HKLM "${ARP}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    SetRegView 64
    StrCpy $INSTDIR "$PROGRAMFILES64\Clearwell"
    Delete "$INSTDIR\dupclean.exe"
    Delete "$INSTDIR\README.txt"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\licenses\RID-Uninstaller.txt"
    Delete "$INSTDIR\licenses\czkawka_core.txt"
    Delete "$INSTDIR\licenses\GPUI-Apache-2.0.txt"
    Delete "$INSTDIR\licenses\Lucide.txt"
    Delete "$INSTDIR\licenses\rawler-LGPL-2.1.txt"
    RMDir "$INSTDIR\licenses"
    Delete "$SMPROGRAMS\Clearwell.lnk"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"
    DeleteRegKey HKLM "${ARP}"
SectionEnd
