; picos's changes to Tauri's NSIS installer (tauri.conf.json,
; bundle > windows > nsis > installerHooks).
;
; Tauri's file associations make picos the class of every extension it
; lists (HKCU\Software\Classes\.jpg = picos.jpeg), whatever the rank in
; tauri.conf.json says; the rank only reaches macOS. Its uninstaller then
; writes the old class back as a value even where there was none, which
; hides Windows' own class (jpegfile), and leaves a `<class>_backup` value
; on every extension. picos only wants to be offered in "Open with", so
; these hooks put each extension's class back after installing, list picos
; in the extension's OpenWithProgids instead, and clean up after
; uninstalling. The user's default apps (UserChoice) are never touched.

; Every extension and class in tauri.conf.json's fileAssociations. The
; `installer_hooks` test in app/src-tauri/tests keeps the two lists equal.
!macro PICOS_FOR_EACH_ASSOCIATION MACRO
  !insertmacro ${MACRO} "jpg" "picos.jpeg"
  !insertmacro ${MACRO} "jpeg" "picos.jpeg"
  !insertmacro ${MACRO} "jpe" "picos.jpeg"
  !insertmacro ${MACRO} "jfif" "picos.jpeg"
  !insertmacro ${MACRO} "png" "picos.png"
  !insertmacro ${MACRO} "gif" "picos.gif"
  !insertmacro ${MACRO} "webp" "picos.webp"
  !insertmacro ${MACRO} "bmp" "picos.bmp"
  !insertmacro ${MACRO} "ico" "picos.ico"
  !insertmacro ${MACRO} "tif" "picos.tiff"
  !insertmacro ${MACRO} "tiff" "picos.tiff"
  !insertmacro ${MACRO} "avif" "picos.avif"
  !insertmacro ${MACRO} "jxl" "picos.jxl"
  !insertmacro ${MACRO} "heic" "picos.heif"
  !insertmacro ${MACRO} "heif" "picos.heif"
  !insertmacro ${MACRO} "dng" "picos.dng"
  !insertmacro ${MACRO} "cr2" "picos.cr2"
  !insertmacro ${MACRO} "cr3" "picos.cr3"
  !insertmacro ${MACRO} "nef" "picos.nef"
  !insertmacro ${MACRO} "arw" "picos.arw"
  !insertmacro ${MACRO} "orf" "picos.orf"
  !insertmacro ${MACRO} "rw2" "picos.rw2"
  !insertmacro ${MACRO} "pef" "picos.pef"
  !insertmacro ${MACRO} "srw" "picos.srw"
  !insertmacro ${MACRO} "raf" "picos.raf"
  !insertmacro ${MACRO} "mp4" "picos.mp4"
  !insertmacro ${MACRO} "m4v" "picos.mp4"
  !insertmacro ${MACRO} "mov" "picos.mov"
  !insertmacro ${MACRO} "webm" "picos.webm"
!macroend

; After installing: give the extension back the class it had (none, when
; the backup is empty or names picos itself, left by an older picos), and
; offer picos in "Open with".
!macro PICOS_OFFER_IN_OPEN_WITH EXT CLASS
  ReadRegStr $R0 SHCTX "Software\Classes\.${EXT}" "${CLASS}_backup"
  ${If} $R0 == ""
  ${OrIf} $R0 == "${CLASS}"
    DeleteRegValue SHCTX "Software\Classes\.${EXT}" ""
  ${Else}
    WriteRegStr SHCTX "Software\Classes\.${EXT}" "" "$R0"
  ${EndIf}
  DeleteRegValue SHCTX "Software\Classes\.${EXT}" "${CLASS}_backup"
  WriteRegNone SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "${CLASS}"
!macroend

; Before uninstalling: Tauri's uninstaller sets the extension's class to
; `<class>_backup`, so make that the class the extension has now, which
; another app may have changed since picos was installed.
!macro PICOS_KEEP_CLASS EXT CLASS
  ReadRegStr $R0 SHCTX "Software\Classes\.${EXT}" ""
  ${If} $R0 == "${CLASS}"
    StrCpy $R0 ""
  ${EndIf}
  WriteRegStr SHCTX "Software\Classes\.${EXT}" "${CLASS}_backup" "$R0"
!macroend

; After uninstalling: an empty class goes back to no class at all, and
; everything picos added goes, including keys it left empty.
!macro PICOS_CLEAN_UP EXT CLASS
  ReadRegStr $R0 SHCTX "Software\Classes\.${EXT}" ""
  ${If} $R0 == ""
    DeleteRegValue SHCTX "Software\Classes\.${EXT}" ""
  ${EndIf}
  DeleteRegValue SHCTX "Software\Classes\.${EXT}" "${CLASS}_backup"
  DeleteRegValue SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "${CLASS}"
  DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\.${EXT}\OpenWithProgids"
  DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\.${EXT}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $R0
  !insertmacro PICOS_FOR_EACH_ASSOCIATION PICOS_OFFER_IN_OPEN_WITH
  Pop $R0
  !insertmacro UPDATEFILEASSOC
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Push $R0
  !insertmacro PICOS_FOR_EACH_ASSOCIATION PICOS_KEEP_CLASS
  Pop $R0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Push $R0
  !insertmacro PICOS_FOR_EACH_ASSOCIATION PICOS_CLEAN_UP
  Pop $R0
  !insertmacro UPDATEFILEASSOC
!macroend
