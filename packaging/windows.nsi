; Installeur Windows : pour l'utilisateur courant, sans droits d'administrateur.
Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
SetCompressorDictSize 64
ManifestDPIAware true
RequestExecutionLevel user
!include MUI2.nsh
!include WinVer.nsh

Name "Ferrox"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Ferrox"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Ferrox"
VIAddVersionKey "FileDescription" "Installation de Ferrox"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "${APP}/ferrox.ico"
!define MUI_UNICON "${APP}/ferrox.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\ferrox.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ferrox"
!define CAPS "Software\Ferrox\Capabilities"

!macro FERMER
  ; Un exécutable en cours d'utilisation ne peut pas être remplacé.
  ${If} ${FileExists} "$INSTDIR\ferrox.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\ferrox.exe" a
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Ferrox est ouvert. Fermez-le, puis relancez." /SD IDOK
      Abort
    ${EndIf}
    FileClose $0
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Ferrox demande Windows 10 ou 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  !insertmacro FERMER
  SetOutPath "$INSTDIR"
  File /r "${APP}/*.*"
  WriteUninstaller "$INSTDIR\desinstaller.exe"
  CreateShortcut "$SMPROGRAMS\Ferrox.lnk" "$INSTDIR\ferrox.exe" "" "$INSTDIR\ferrox.ico"
  CreateShortcut "$DESKTOP\Ferrox.lnk" "$INSTDIR\ferrox.exe" "" "$INSTDIR\ferrox.ico"

  WriteRegStr HKCU "${UNINST}" "DisplayName" "Ferrox"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\ferrox.ico"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\desinstaller.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1

  ; Rend Ferrox sélectionnable comme navigateur par défaut dans les Paramètres de Windows.
  WriteRegStr HKCU "Software\Classes\FerroxHTML" "" "Page web"
  WriteRegStr HKCU "Software\Classes\FerroxHTML\DefaultIcon" "" "$INSTDIR\ferrox.ico"
  WriteRegStr HKCU "Software\Classes\FerroxHTML\shell\open\command" "" '"$INSTDIR\ferrox.exe" -- "%1"'
  WriteRegStr HKCU "${CAPS}" "ApplicationName" "Ferrox"
  WriteRegStr HKCU "${CAPS}" "ApplicationDescription" "Navigateur web personnalisable"
  WriteRegStr HKCU "${CAPS}\URLAssociations" "http" "FerroxHTML"
  WriteRegStr HKCU "${CAPS}\URLAssociations" "https" "FerroxHTML"
  WriteRegStr HKCU "${CAPS}\FileAssociations" ".html" "FerroxHTML"
  WriteRegStr HKCU "${CAPS}\FileAssociations" ".htm" "FerroxHTML"
  WriteRegStr HKCU "Software\RegisteredApplications" "Ferrox" "${CAPS}"
SectionEnd

Section "Uninstall"
  !insertmacro FERMER
  ; Les données de l'utilisateur (%LOCALAPPDATA%\Ferrox) sont conservées.
  Delete "$SMPROGRAMS\Ferrox.lnk"
  Delete "$DESKTOP\Ferrox.lnk"
  RMDir /r "$INSTDIR\locales"
  Delete "$INSTDIR\*.dll"
  Delete "$INSTDIR\*.pak"
  Delete "$INSTDIR\ferrox.exe"
  Delete "$INSTDIR\ferrox.ico"
  Delete "$INSTDIR\icudtl.dat"
  Delete "$INSTDIR\v8_context_snapshot.bin"
  Delete "$INSTDIR\vk_swiftshader_icd.json"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\CREDITS.html"
  Delete "$INSTDIR\desinstaller.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "Software\Classes\FerroxHTML"
  DeleteRegKey HKCU "Software\Ferrox"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Ferrox"
SectionEnd
