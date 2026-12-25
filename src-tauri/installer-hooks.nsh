; Refuse an upgrade/uninstall while this installation is running.
; The upstream silent installer may force-close it; FileFlow must wait for a
; user-controlled safe exit instead, so journals and active writes can finish.
Var FileFlowGuardSession

!define MUI_TEXTCOLOR "1E293B"
!define MUI_BGCOLOR "FFFFFF"
!define MUI_INSTFILESPAGE_COLORS "334155 F4F6FA"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 FileFlow"
!define MUI_WELCOMEPAGE_TEXT "让文件各归其位，安全可控。$\r$\n$\r$\n本向导将为当前用户安装 FileFlow，并配置快捷方式。$\r$\n$\r$\n所有文件操作均留在本机，安装不会自动整理文件或修改目录权限。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "选择程序安装位置。你的整理方案、操作历史和恢复记录保存在独立的用户数据目录，升级或重装均会保留。"

!macro FileFlowRequireClosed
  !define FileFlowGuardID ${__LINE__}
  fileflow_check_loop_${FileFlowGuardID}:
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
  IfFileExists "$INSTDIR\FileFlow.Shell.dll" 0 fileflow_no_shell_${FileFlowGuardID}
  !insertmacro RestartManager_RegisterFile $FileFlowGuardSession "$INSTDIR\FileFlow.Shell.dll"
  fileflow_no_shell_${FileFlowGuardID}:
  System::Call 'RSTRTMGR::RmGetList(p $FileFlowGuardSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
  !insertmacro RestartManager_EndSession $FileFlowGuardSession
  ${If} $0 != 0
    IfSilent fileflow_silent_abort_${FileFlowGuardID} 0
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "FileFlow 仍在运行。$\r$\n$\r$\n请先右键系统托盘中的 FileFlow 图标选择「退出」，再点击「重试」继续安装。" IDRETRY fileflow_check_loop_${FileFlowGuardID}
    fileflow_silent_abort_${FileFlowGuardID}:
    SetErrorLevel 1602
    Abort "请先从系统托盘安全退出 FileFlow。"
  ${EndIf}
  fileflow_closed_${FileFlowGuardID}:
  !undef FileFlowGuardID
!macroend

!macro FileFlowDeleteOwnedRegKey keyPath
  ReadRegStr $0 HKCU "${keyPath}" "FileFlowOwner"
  ${If} $0 == "app.fileflow.desktop"
    DeleteRegKey HKCU "${keyPath}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro FileFlowRequireClosed
!macroend
!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro FileFlowRequireClosed
  ; Unregister modern Win11 context-menu sparse identity BEFORE deleting DLLs/manifest from $INSTDIR.
  nsExec::ExecToStack 'powershell.exe -NoProfile -WindowStyle Hidden -Command "Get-AppxPackage -Name FileFlow.ContextMenu -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue"'
  Pop $0
  Pop $1
!macroend
!macro NSIS_HOOK_POSTUNINSTALL
  ; Clean up optional per-user Windows integrations created by FileFlow (verified by FileFlowOwner) so uninstall leaves no dead entries.
  !insertmacro FileFlowDeleteOwnedRegKey "Software\Classes\*\shell\FileFlow.Organize"
  !insertmacro FileFlowDeleteOwnedRegKey "Software\Classes\Directory\shell\FileFlow.Organize"
  !insertmacro FileFlowDeleteOwnedRegKey "Software\Classes\Directory\Background\shell\FileFlow.Organize"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "FileFlow"
  Delete "$APPDATA\Microsoft\Windows\SendTo\使用 FileFlow 整理.lnk"
!macroend
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_FINISHPAGE_TITLE "安装完成，准备开始"
  !define MUI_FINISHPAGE_TEXT "FileFlow 已安装就绪。$\r$\n$\r$\n点击「完成」即可启动，升级用户的原有方案、权限和历史均已完整保留。"
  !define MUI_FINISHPAGE_RUN_TEXT "立即启动 FileFlow"
!macroend
