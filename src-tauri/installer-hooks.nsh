; Refuse an upgrade/uninstall while this installation is running.
; The upstream silent installer may force-close it; FileFlow must wait for a
; user-controlled safe exit instead, so journals and active writes can finish.
Var FileFlowGuardSession

!define MUI_TEXTCOLOR "344E63"
!define MUI_BGCOLOR "FFFFFF"
!define MUI_INSTFILESPAGE_COLORS "5F7890 F6F8FB"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 FileFlow"
!define MUI_WELCOMEPAGE_TEXT "让文件各归其位。$\r$\n$\r$\n本向导将为当前用户安装 FileFlow，并设置程序位置和快捷方式。$\r$\n$\r$\n首次打开后，可通过四步配置向导选择用途、添加只读目录并开始扫描。$\r$\n$\r$\n文件操作留在本机。安装不会整理文件、授予目录写入权限或开启自动监控。$\r$\n$\r$\n继续前请先从托盘退出旧版 FileFlow。"
!define MUI_DIRECTORYPAGE_TEXT_TOP "选择程序的安装位置。规则、历史和恢复凭据保存在独立的用户数据目录，升级将保留这些数据。"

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
  !define MUI_FINISHPAGE_TITLE "安装完成，准备开始"
  !define MUI_FINISHPAGE_TEXT "FileFlow 已安装。$\r$\n$\r$\n首次打开时，按照引导选择一个目录，即可先扫描、再预览整理变化。$\r$\n$\r$\n已有用户的方案、权限和历史保持原样。$\r$\n$\r$\n现在启动由你选择；不勾选也可稍后从开始菜单打开。"
  !define MUI_FINISHPAGE_RUN_TEXT "启动 FileFlow，开始设置"
!macroend
