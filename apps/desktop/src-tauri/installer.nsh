; The application was called FolioFern Studio until version 0.2.0, and Windows would keep that one beside this one.
; Its own uninstaller removes it. Settings, history and unsaved work stand elsewhere and are left alone.
; This comes before the new files, because the old uninstaller also gives back the kinds of files it opened.
!macro NSIS_HOOK_PREINSTALL
  Push $R1
  ReadRegStr $R1 SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\FolioFern Studio" "InstallLocation"
  ${If} $R1 != ""
    ; The place is stored between quotation marks.
    StrCpy $R1 $R1 -1 1
    ${If} ${FileExists} "$R1\uninstall.exe"
    ${AndIf} $R1 != $INSTDIR
      !insertmacro CheckIfAppIsRunning "$R1\${MAINBINARYNAME}.exe" "FolioFern Studio"
      DetailPrint "Replacing FolioFern Studio. Your settings and history stay."
      ExecWait '"$R1\uninstall.exe" /S _?=$R1'
      Delete "$R1\uninstall.exe"
      RMDir "$R1"
    ${EndIf}
  ${EndIf}
  Pop $R1
  SetOutPath $INSTDIR
!macroend
