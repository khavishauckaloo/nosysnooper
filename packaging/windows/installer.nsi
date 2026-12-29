; NosySnooper for Windows 10 and 11. Installed for the signed-in user only, so
; no administrator rights are needed.
;   makensis /DBIN=<folder with the built programs> /DOUT=<setup.exe> installer.nsi
Unicode True
!include "MUI2.nsh"
!include "LogicLib.nsh"

Name "NosySnooper"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\NosySnooper"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\NosySnooper"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define WEBVIEW "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

!define MUI_ICON "nosysnooper.ico"
!define MUI_UNICON "nosysnooper.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\nosysnooper-desktop.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open NosySnooper"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!macro StopPrograms
  nsExec::Exec 'taskkill /F /IM nosysnooper-desktop.exe'
  nsExec::Exec 'taskkill /F /IM nosysnooperd.exe'
  Sleep 800
!macroend

Section "Install"
  !insertmacro StopPrograms
  SetOutPath "$INSTDIR"
  File "${BIN}\nosysnooper-desktop.exe"
  File "${BIN}\nosysnooperd.exe"
  File "${BIN}\nosysnooper.exe"
  File /nonfatal "${BIN}\WebView2Loader.dll"
  File "nosysnooper.png"
  File "nosysnooper.ico"
  File "uninstall.ps1"
  File "reset-pin.ps1"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\NosySnooper.lnk" "$INSTDIR\nosysnooper-desktop.exe" "" "$INSTDIR\nosysnooper.ico"
  CreateShortcut "$DESKTOP\NosySnooper.lnk" "$INSTDIR\nosysnooper-desktop.exe" "" "$INSTDIR\nosysnooper.ico"
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "NosySnooper"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "1.0.0"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "Khavish Auckaloo"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\nosysnooper.ico"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
  ; Starting at sign-in is a setting in the app and is off until the owner turns it on.

  ; The window is drawn by Microsoft's WebView2, part of Windows 11 and most of 10.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ReadRegStr $1 HKCU "${WEBVIEW}" "pv"
  ${If} "$0$1" == ""
    MessageBox MB_ICONINFORMATION "NosySnooper needs the Microsoft Edge WebView2 Runtime. Install it from microsoft.com, then open NosySnooper." /SD IDOK
  ${EndIf}
  Exec '"$INSTDIR\nosysnooperd.exe"'
SectionEnd

Section "Uninstall"
  !insertmacro StopPrograms
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Also delete your incidents, photos and settings?" /SD IDNO IDNO keep
    RMDir /r "$LOCALAPPDATA\NosySnooper"
  keep:
  DeleteRegValue HKCU "${RUN}" "NosySnooper"
  DeleteRegValue HKCU "${RUN}" "NosySnooperTray"
  DeleteRegKey HKCU "${ENTRY}"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\NosySnooper"
  Delete "$SMPROGRAMS\NosySnooper.lnk"
  Delete "$DESKTOP\NosySnooper.lnk"
  RMDir /r "$INSTDIR"
SectionEnd
