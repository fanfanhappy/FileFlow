; Refuse an upgrade/uninstall while this installation is running.
; The upstream silent installer may force-close it; FileFlow must wait for a
; user-controlled safe exit instead, so journals and active writes can finish.
Var FileFlowGuardSession

!macro FileFlowRequireClosed
  !define FileFlowGuardID ${__LINE__}
  IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 fileflow_closed_${FileFlowGuardID}
  !insertmacro RestartManager_StartSession $FileFlowGuardSession
  ${If} $FileFlowGuardSession == ""
    SetErrorLevel 1602
    Abort "无法检查 FileFlow 运行状态，请关闭程序后重试。"
  ${EndIf}
  !insertmacro RestartManager_RegisterFile $FileFlowGuardSession "$INSTDIR\${MAINBINARYNAME}.exe"
  ${If} $0 != 0
    !insertmacro RestartManager_EndSession $FileFlowGuardSession
    SetErrorLevel 1602
    Abort "无法检查 FileFlow 运行状态，请关闭程序后重试。"
  ${EndIf}
  System::Call 'RSTRTMGR::RmGetList(p $FileFlowGuardSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
  !insertmacro RestartManager_EndSession $FileFlowGuardSession
  ${If} $0 != 0
    IfSilent +2 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "FileFlow 仍在运行。请先从系统托盘安全退出，等待文件操作完成后再重试。"
    SetErrorLevel 1602
    Abort "请先从系统托盘安全退出 FileFlow。"
  ${EndIf}
  fileflow_closed_${FileFlowGuardID}:
  !undef FileFlowGuardID
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro FileFlowRequireClosed
!macroend
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro FileFlowRequireClosed
!macroend
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_FINISHPAGE_RUN_NOTCHECKED
!macroend
