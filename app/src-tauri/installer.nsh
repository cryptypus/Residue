; "Analyze with Residue" and "Run in sandbox" when a file is clicked with the right button. The app can switch them off, and an update leaves that alone.
Var ResidueIsNew

; Apps that were watched keep the library open until they close. It cannot be replaced then, but it can be moved.
!macro MOVE_ASIDE NAME
  Push $0
  ${If} ${FileExists} "$INSTDIR\${NAME}"
    GetTempFileName $0
    Delete "$0"
    Rename "$INSTDIR\${NAME}" "$0"
    Delete "$0"
    ClearErrors
  ${EndIf}
  Pop $0
!macroend

!macro MOVE_LIBRARIES_ASIDE
  !insertmacro MOVE_ASIDE "residue-probe64.dll"
  !insertmacro MOVE_ASIDE "residue-probe32.dll"
  !insertmacro MOVE_ASIDE "residue-worker.exe"
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro MOVE_LIBRARIES_ASIDE
  StrCpy $ResidueIsNew 1
  IfFileExists "$INSTDIR\residue-app.exe" 0 +2
    StrCpy $ResidueIsNew 0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $ResidueIsNew == 1
    WriteRegStr HKCU "Software\Classes\*\shell\Residue" "" "Analyze with Residue"
    WriteRegStr HKCU "Software\Classes\*\shell\Residue" "Icon" '"$INSTDIR\residue-app.exe",0'
    WriteRegStr HKCU "Software\Classes\*\shell\Residue\command" "" '"$INSTDIR\residue-app.exe" --analyze "%1"'
    WriteRegStr HKCU "Software\Classes\*\shell\ResidueSandbox" "" "Run in sandbox"
    WriteRegStr HKCU "Software\Classes\*\shell\ResidueSandbox" "Icon" '"$INSTDIR\residue-app.exe",0'
    WriteRegStr HKCU "Software\Classes\*\shell\ResidueSandbox\command" "" '"$INSTDIR\residue-app.exe" --sandbox "%1"'
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro MOVE_LIBRARIES_ASIDE
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\*\shell\Residue"
    DeleteRegKey HKCU "Software\Classes\*\shell\ResidueSandbox"
  ${EndIf}
!macroend
