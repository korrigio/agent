; Based on `src-tauri/windows/installer-hooks.nsh` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on
; 2027-01-02: the comment.
;
; The installer of Tauri registers only UninstallString, with which `winget uninstall` opens a window. This registers the command without
; one. The uninstaller deletes the whole key. It goes on in a copy of itself, so the command comes back before everything is removed.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${UNINSTKEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
!macroend
