; Preserve the original .tex default backup across upgrades/reinstalls so
; uninstall still restores the user's pre-Lattice handler, and register
; Lattice.tex in .tex\OpenWithProgids for Explorer's "Open with" menu.
Var LatticeTexWasOwned
Var LatticeTexSavedBackup

!macro NSIS_HOOK_PREINSTALL
  StrCpy $LatticeTexWasOwned ""
  StrCpy $LatticeTexSavedBackup ""
  ReadRegStr $0 HKCU "Software\Classes\.tex" ""
  ${If} $0 == "Lattice.tex"
    StrCpy $LatticeTexWasOwned "1"
    ReadRegStr $LatticeTexSavedBackup HKCU "Software\Classes\.tex" "Lattice.tex_backup"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $LatticeTexWasOwned == "1"
    ${If} $LatticeTexSavedBackup != ""
      WriteRegStr HKCU "Software\Classes\.tex" "Lattice.tex_backup" "$LatticeTexSavedBackup"
    ${Else}
      DeleteRegValue HKCU "Software\Classes\.tex" "Lattice.tex_backup"
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "Software\Classes\.tex\OpenWithProgids" "Lattice.tex" ""
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Classes\.tex\OpenWithProgids" "Lattice.tex"
  DeleteRegKey /ifempty HKCU "Software\Classes\.tex\OpenWithProgids"
!macroend
