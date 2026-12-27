; The Windows installer, built by .github/workflows/build.yml:
;
;   makensis /DVERSION=1.2.3 /DSOURCE=folder /DOUT=file.exe onepaint.nsi
;
; SOURCE holds onepaint.exe and the text files. Installs for the current user
; only, so neither the install nor an update asks for an administrator.
;
; onepaint.exe updates itself by running this with /UPDATE
; (apps/onepaint/src/update.rs): no questions, wait for the app to close,
; replace it, open it again. The app knows it was installed this way by the
; uninstall.exe next to it.

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\onepaint"
!define PROGID "onepaint.drawing"

Name "onepaint"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\onepaint"
InstallDirRegKey HKCU "Software\onepaint" "InstallDir"
SetCompressor /SOLID lzma
BrandingText "onepaint ${VERSION}"
VIProductVersion "${VERSION4}"
VIAddVersionKey "ProductName" "onepaint"
VIAddVersionKey "FileDescription" "onepaint installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "AGPL-3.0"

!define MUI_ICON "..\icons\onepaint.ico"
!define MUI_UNICON "..\icons\onepaint.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\onepaint.exe"

Var Update

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipForUpdate
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function SkipForUpdate
  ${If} $Update == 1
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  StrCpy $Update 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
    SetAutoClose true
  ${EndIf}
FunctionEnd

; Windows won't replace a running exe, so wait until it can be written: up to
; 30 seconds in an update (the app is closing), else ask at once.
!macro WaitForApp un
Function ${un}WaitForApp
  StrCpy $R0 0
  ${If} $Update == 1
  ${OrIf} ${Silent}
    StrCpy $R1 60
  ${Else}
    StrCpy $R1 0
  ${EndIf}
  check:
    IfFileExists "$INSTDIR\onepaint.exe" 0 free
    ClearErrors
    FileOpen $R2 "$INSTDIR\onepaint.exe" a
    IfErrors busy
    FileClose $R2
    Goto free
  busy:
    IntOp $R0 $R0 + 1
    ${If} $R0 > $R1
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "onepaint is open. Close it, then choose Retry." /SD IDCANCEL IDRETRY check
      SetErrorLevel 2
      Abort "onepaint was still open, so nothing was changed."
    ${EndIf}
    Sleep 500
    Goto check
  free:
FunctionEnd
!macroend
!insertmacro WaitForApp ""
!insertmacro WaitForApp "un."

Section "onepaint"
  Call WaitForApp
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "${SOURCE}\onepaint.exe"
  File "${SOURCE}\README.md"
  File "${SOURCE}\LICENSE"
  File "${SOURCE}\THIRD_PARTY_NOTICES.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\onepaint" "InstallDir" "$INSTDIR"

  CreateShortcut "$SMPROGRAMS\onepaint.lnk" "$INSTDIR\onepaint.exe"

  WriteRegStr HKCU "${UNINST}" "DisplayName" "onepaint"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\onepaint.exe"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Algorisys"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/algorisys-oss/onepaint"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST}" "EstimatedSize" $0

  ; .happypaint files open here, unless another app already has them; then
  ; onepaint is only listed under "Open with".
  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "happypaint drawing"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\onepaint.exe,0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\onepaint.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.happypaint\OpenWithProgids" "${PROGID}" ""
  ReadRegStr $0 HKCR ".happypaint" ""
  ${If} $0 == ""
    WriteRegStr HKCU "Software\Classes\.happypaint" "" "${PROGID}"
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  ${If} $Update == 1
    Exec '"$INSTDIR\onepaint.exe"'
  ${EndIf}
SectionEnd

Function un.onInit
  StrCpy $Update 0
FunctionEnd

; Drawings, settings and brushes are left alone.
Section "Uninstall"
  Call un.WaitForApp
  Delete "$INSTDIR\onepaint.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\onepaint.lnk"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\onepaint"
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  DeleteRegValue HKCU "Software\Classes\.happypaint\OpenWithProgids" "${PROGID}"
  ReadRegStr $0 HKCU "Software\Classes\.happypaint" ""
  ${If} $0 == "${PROGID}"
    DeleteRegValue HKCU "Software\Classes\.happypaint" ""
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
