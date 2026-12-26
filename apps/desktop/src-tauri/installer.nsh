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
      !insertmacro CheckIfAppIsRunning "$R1\foliofern-studio.exe" "FolioFern Studio"
      DetailPrint "Replacing FolioFern Studio. Your settings and history stay."
      ExecWait '"$R1\uninstall.exe" /S _?=$R1'
      Delete "$R1\uninstall.exe"
      RMDir "$R1"
    ${EndIf}
  ${EndIf}
  Pop $R1
  SetOutPath $INSTDIR
!macroend

; The built-in association macro replaces the file class for each extension.
; Register Open With on our own executable so Windows keeps the person's choices.
!define QUIREHUT_APP "Software\Classes\Applications\QuireHut.exe"
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${QUIREHUT_APP}\shell\open\command" "" '"$INSTDIR\QuireHut.exe" "%1"'
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".pdf" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".md" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".markdown" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mdown" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".jpg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".jpeg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".jfif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".png" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".webp" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".tif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".tiff" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".bmp" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".gif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".heic" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".heif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".avif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".svg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ico" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".psd" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".docx" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".xlsx" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".pptx" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".odt" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ods" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".odp" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".doc" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".xls" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ppt" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".rtf" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".csv" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".html" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".htm" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".txt" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mp4" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mov" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mkv" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".avi" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".webm" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".m4v" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mpeg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mpg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ts" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mts" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".m2ts" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".flv" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ogv" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".wmv" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".3gp" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mp3" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".wav" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".flac" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".aac" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".m4a" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ogg" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".oga" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".opus" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".mka" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".wma" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".aif" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".aiff" ""
  WriteRegStr SHCTX "${QUIREHUT_APP}\SupportedTypes" ".ac3" ""
  !insertmacro UPDATEFILEASSOC
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ReadRegStr $R0 SHCTX "${QUIREHUT_APP}\shell\open\command" ""
  ${If} $R0 == '"$INSTDIR\QuireHut.exe" "%1"'
    DeleteRegKey SHCTX "${QUIREHUT_APP}"
    !insertmacro UPDATEFILEASSOC
  ${EndIf}
!macroend
