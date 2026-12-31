; L'installateur Windows. Se fabrique depuis Linux avec `windows.sh` : makensis -INPUTCHARSET UTF8 -DVERSION=1.0.0 -DSORTIE=…
; Pour la personne connectée seulement : aucun mot de passe demandé, et le logiciel peut se mettre à jour seul.
; Un Windows 64 bits est de toute façon nécessaire au logiciel.
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor lzma
!include MUI2.nsh
!include FileFunc.nsh

!define NOM "Hetsika"
!define EXE "Hetsika.exe"
!define FICHE "Software\Microsoft\Windows\CurrentVersion\Uninstall\Hetsika"
!define GENRE "Hetsika.Projet"
; Dossier où le logiciel range ce qu'il garde.
!define DONNEES "$LOCALAPPDATA\Hetsika\data"

Name "${NOM}"
OutFile "${SORTIE}"
InstallDir "$LOCALAPPDATA\Programs\Hetsika"
InstallDirRegKey HKCU "${FICHE}" "InstallLocation"
BrandingText "${NOM} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1036 "ProductName" "${NOM}"
VIAddVersionKey /LANG=1036 "FileDescription" "Installation de ${NOM}"
VIAddVersionKey /LANG=1036 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1036 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1036 "LegalCopyright" "${NOM}"

!define MUI_ICON "..\crates\motion-app\assets\icone.ico"
!define MUI_UNICON "..\crates\motion-app\assets\icone.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "installateur.bmp"
!define MUI_WELCOMEPAGE_TITLE "Installer ${NOM}"
!define MUI_WELCOMEPAGE_TEXT "Hetsika sera ajouté au menu Démarrer et sur ton Bureau, et tes projets s'ouvriront d'un double-clic.$\r$\n$\r$\nTu n'auras à le faire qu'une fois : ensuite, le logiciel se met à jour tout seul.$\r$\n$\r$\nTes projets et tes réglages sont conservés."
!define MUI_FINISHPAGE_TITLE "${NOM} est installé"
!define MUI_FINISHPAGE_TEXT "Tu le retrouveras dans le menu Démarrer et sur ton Bureau."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Ouvrir ${NOM} maintenant"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"

; On ne remplace ni n'efface un programme ouvert.
!macro FERME
encore:
    IfFileExists "$INSTDIR\${EXE}" 0 ferme
    ClearErrors
    FileOpen $0 "$INSTDIR\${EXE}" a
    IfErrors 0 libre
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NOM} est ouvert. Enregistre ton projet, ferme le logiciel, puis clique sur Réessayer." /SD IDCANCEL IDRETRY encore
    Abort
libre:
    FileClose $0
ferme:
!macroend

Section
    !insertmacro FERME
    SetOutPath "$INSTDIR"
    File "..\dist\${EXE}"
    File "..\dist\LISEZMOI.txt"
    File "..\dist\LICENCES.txt"
    WriteUninstaller "$INSTDIR\Désinstaller.exe"
    CreateShortcut "$SMPROGRAMS\${NOM}.lnk" "$INSTDIR\${EXE}"
    CreateShortcut "$DESKTOP\${NOM}.lnk" "$INSTDIR\${EXE}"
    ; Un projet s'ouvre d'un double-clic.
    WriteRegStr HKCU "Software\Classes\.motion" "" "${GENRE}"
    WriteRegStr HKCU "Software\Classes\${GENRE}" "" "Projet ${NOM}"
    WriteRegStr HKCU "Software\Classes\${GENRE}\DefaultIcon" "" "$INSTDIR\${EXE},0"
    WriteRegStr HKCU "Software\Classes\${GENRE}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
    ; La liste des applications installées, dans les paramètres de Windows.
    WriteRegStr HKCU "${FICHE}" "DisplayName" "${NOM}"
    WriteRegStr HKCU "${FICHE}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${FICHE}" "DisplayIcon" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "${FICHE}" "Publisher" "${NOM}"
    WriteRegStr HKCU "${FICHE}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${FICHE}" "UninstallString" '"$INSTDIR\Désinstaller.exe"'
    WriteRegStr HKCU "${FICHE}" "QuietUninstallString" '"$INSTDIR\Désinstaller.exe" /S'
    WriteRegDWORD HKCU "${FICHE}" "NoModify" 1
    WriteRegDWORD HKCU "${FICHE}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${FICHE}" "EstimatedSize" $0
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section Uninstall
    !insertmacro FERME
    Delete "$INSTDIR\${EXE}"
    Delete "$INSTDIR\${EXE}.neuf"
    Delete "$INSTDIR\${EXE}.ancien"
    Delete "$INSTDIR\LISEZMOI.txt"
    Delete "$INSTDIR\LICENCES.txt"
    Delete "$INSTDIR\Désinstaller.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\${NOM}.lnk"
    Delete "$DESKTOP\${NOM}.lnk"
    DeleteRegKey HKCU "${FICHE}"
    DeleteRegKey HKCU "Software\Classes\${GENRE}"
    ReadRegStr $0 HKCU "Software\Classes\.motion" ""
    StrCmp $0 "${GENRE}" 0 +2
    DeleteRegKey HKCU "Software\Classes\.motion"
    ; Ce que le logiciel sait refaire tout seul.
    RMDir /r "${DONNEES}\versions"
    RMDir /r "${DONNEES}\apercus"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Effacer aussi tes réglages, « Mes sons », « Mes personnages » et « Mes modèles » ?$\r$\n$\r$\nTes projets et tes vidéos exportées ne sont jamais effacés." /SD IDNO IDNO garde
    RMDir /r "${DONNEES}"
    RMDir "$LOCALAPPDATA\Hetsika"
garde:
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd
