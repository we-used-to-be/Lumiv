Unicode true
RequestExecutionLevel user
ManifestDPIAware true
!ifdef LUMIV_SETUP_ZLIB
  SetCompressor /SOLID zlib
!else
  SetCompressor /SOLID lzma
!endif
SetDateSave off
CRCCheck force
ShowInstDetails show
ShowUninstDetails show
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef APP_EXE
  !error "Pass -DAPP_EXE=<exact x64 lumiv.exe>."
!endif
!ifndef SETUP_OUT
  !define SETUP_OUT "Lumiv-Setup.exe"
!endif
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\LumivViewer.Setup"
!define CLASSES "Software\Classes"
!define PHOTO "LumivViewer.Setup.Photo"
!define MOVIE "LumivViewer.Setup.Video"
!define CAP "Software\LumivViewer\SetupCapabilities"
!define REGAPPS "Software\RegisteredApplications"
!define APPNAME "LumivViewer.Setup"
!define LINK "$SMPROGRAMS\Lumiv（安装版）.lnk"
!define MARKER "$INSTDIR\Lumiv-Setup.ini"
!define OWNER "LumivViewer.Setup.v1"

Name "Lumiv 图片和视频查看器"
OutFile "${SETUP_OUT}"
InstallDir "$LOCALAPPDATA\Programs\Lumiv"
Icon "..\assets\lumiv.ico"
UninstallIcon "..\assets\lumiv.ico"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "Lumiv"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Lumiv and the respective third-party contributors"
VIAddVersionKey /LANG=2052 "CompanyName" "Lumiv Project"
VIAddVersionKey /LANG=2052 "OriginalFilename" "Lumiv-Setup.exe"
VIAddVersionKey /LANG=2052 "FileDescription" "Lumiv Windows x64 离线安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "把 Lumiv 安装到当前 Windows 用户的本地程序目录。无需联网或管理员权限，不改变默认应用。$\r$\n$\r$\n若 Lumiv 正在运行，请先关闭。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Lumiv.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_FINISHPAGE_RUN_TEXT "现在启动 Lumiv"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var LockHandle
Var OpenCommand
Var UninstallCommand

!macro Preconditions prefix
Function ${prefix}GuardPlain
  Exch $0
  Push $1
  System::Call 'kernel32::GetFileAttributesW(w r0)i.r1'
  ${If} $1 != -1
    IntOp $1 $1 & 0x400
    ${If} $1 != 0
      MessageBox MB_OK|MB_ICONSTOP "安装路径含有链接或重解析点，已停止以免修改其他目录。$\r$\n$0" /SD IDOK
      SetErrorLevel 5
      Abort
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
Function ${prefix}AcquireSetupLock
  ; Keep the handle in a register, only push GetLastError onto the stack.
  ; This keeps the mutex's already-exists decision independent of push order.
  System::Call 'kernel32::SetLastError(i 0)'
  System::Call 'kernel32::CreateMutexW(p 0,i 0,w "Local\LumivViewer.Setup.v1")p.r9 ?e'
  Pop $0
  StrCpy $LockHandle $9
  ${If} $LockHandle = 0
  ${OrIf} $0 = 183
    MessageBox MB_OK|MB_ICONSTOP "另一个 Lumiv 安装或卸载正在运行。" /SD IDOK
    SetErrorLevel 1618
    Abort
  ${EndIf}
FunctionEnd
Function ${prefix}CheckPaths
  Push "$LOCALAPPDATA\Programs"
  Call ${prefix}GuardPlain
  Push "$INSTDIR"
  Call ${prefix}GuardPlain
  Push "${MARKER}"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\Lumiv.exe"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\Lumiv.stage"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\Uninstall.exe"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\Uninstall.stage"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\COPYRIGHT-library.html"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\COPYRIGHT-library.txt"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\mingw-notices.txt"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\rust-MIT.txt"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\windows-rs-MIT.txt"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\Lumiv-GPL.txt"
  Call ${prefix}GuardPlain
  Push "$INSTDIR\notices\Lumiv.md"
  Call ${prefix}GuardPlain
FunctionEnd
Function ${prefix}EnsureNotRunning
  IfFileExists "$INSTDIR\Lumiv.exe" 0 done
  ; OPEN_EXISTING with write access, no truncation or process termination.
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\Lumiv.exe",i 0x40000000,i 7,p 0,i 3,i 0x80,p 0)p.r0'
  ${If} $0 = -1
    MessageBox MB_OK|MB_ICONEXCLAMATION "Lumiv 正在运行，或程序文件不能写入。请关闭 Lumiv 后重试；本次未继续。" /SD IDOK
    SetErrorLevel 32
    Abort
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r0)'
  done:
FunctionEnd
!macroend
!insertmacro Preconditions ""
!insertmacro Preconditions "un."

Function .onInit
  SetShellVarContext current
  SetRegView 64
  ; Fixed per-user directory; neither a prior executable nor /D selects it.
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Lumiv"
  StrCpy $OpenCommand '$\"$INSTDIR\Lumiv.exe$\" $\"%1$\"'
  StrCpy $UninstallCommand '$\"$INSTDIR\Uninstall.exe$\"'
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Lumiv 需要 64 位 Windows 10 或 Windows 11。" /SD IDOK
    SetErrorLevel 1633
    Abort
  ${EndIf}
  Call AcquireSetupLock
  Call CheckInstallOwner
  Call EnsureNotRunning
FunctionEnd

Function CheckInstallOwner
  Call CheckPaths
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR")i.r0'
  ${If} $0 != -1
    ReadINIStr $1 "${MARKER}" "Install" "Owner"
    ${If} $1 != "${OWNER}"
      Goto collision
    ${EndIf}
    ; A pre-GPL installation does not own the two new notice paths.
    ReadINIStr $1 "${MARKER}" "Install" "GPLNotices"
    ${If} $1 != "1"
      IfFileExists "$INSTDIR\notices\Lumiv-GPL.txt" collision
      IfFileExists "$INSTDIR\notices\Lumiv.md" collision
    ${EndIf}
    ReadINIStr $1 "${MARKER}" "Install" "TextCopyright"
    ${If} $1 != "1"
      IfFileExists "$INSTDIR\notices\COPYRIGHT-library.txt" collision
    ${EndIf}
    ReadINIStr $1 "${MARKER}" "Install" "Uninstalled"
    ${If} $1 == "1"
      ; Someone may have added one of our usual filenames after uninstall.
      IfFileExists "$INSTDIR\Lumiv.exe" collision
      IfFileExists "$INSTDIR\Lumiv.stage" collision
      IfFileExists "$INSTDIR\Uninstall.exe" collision
      IfFileExists "$INSTDIR\Uninstall.stage" collision
      IfFileExists "$INSTDIR\notices\COPYRIGHT-library.html" collision
      IfFileExists "$INSTDIR\notices\COPYRIGHT-library.txt" collision
      IfFileExists "$INSTDIR\notices\mingw-notices.txt" collision
      IfFileExists "$INSTDIR\notices\rust-MIT.txt" collision
      IfFileExists "$INSTDIR\notices\windows-rs-MIT.txt" collision
      IfFileExists "$INSTDIR\notices\Lumiv-GPL.txt" collision
      IfFileExists "$INSTDIR\notices\Lumiv.md" collision
    ${EndIf}
  ${EndIf}
  ; An unknown ARP entry may have no InstallLocation at all.
  ClearErrors
  EnumRegValue $2 HKCU "${ARP}" 0
  IfErrors check_subkeys
  Goto verify_arp
  check_subkeys:
  ClearErrors
  EnumRegKey $2 HKCU "${ARP}" 0
  IfErrors arp_ok
  verify_arp:
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  ReadRegStr $1 HKCU "${ARP}" "UninstallString"
  ReadINIStr $2 "${MARKER}" "Install" "Owner"
  StrCmp $0 "$INSTDIR" 0 collision
  StrCmp $1 "$UninstallCommand" 0 collision
  StrCmp $2 "${OWNER}" 0 collision
  arp_ok:
  Return
  collision:
    MessageBox MB_OK|MB_ICONSTOP "同名目录或安装记录不属于此安装包。为避免覆盖现有文件，安装已停止。" /SD IDOK
    SetErrorLevel 5
    Abort
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  StrCmp $INSTDIR "$LOCALAPPDATA\Programs\Lumiv" 0 refusal
  StrCpy $OpenCommand '$\"$INSTDIR\Lumiv.exe$\" $\"%1$\"'
  StrCpy $UninstallCommand '$\"$INSTDIR\Uninstall.exe$\"'
  Call un.AcquireSetupLock
  Call un.CheckPaths
  ReadINIStr $0 "${MARKER}" "Install" "Owner"
  StrCmp $0 "${OWNER}" 0 refusal
  ReadINIStr $0 "${MARKER}" "Install" "Uninstalled"
  StrCmp $0 "1" refusal
  Call un.EnsureNotRunning
  Return
  refusal:
    MessageBox MB_OK|MB_ICONSTOP "无法确认安装目录属于 Lumiv。未删除任何文件。" /SD IDOK
    SetErrorLevel 5
    Abort
FunctionEnd

!macro WriteAssoc ext progid
  ; Microsoft permits REG_SZ with empty data in OpenWithProgids.
  WriteRegStr HKCU "${CLASSES}\${ext}\OpenWithProgids" "${progid}" ""
  WriteRegStr HKCU "${CAP}\FileAssociations" "${ext}" "${progid}"
!macroend
!macro DeleteAssoc ext progid
  DeleteRegValue HKCU "${CLASSES}\${ext}\OpenWithProgids" "${progid}"
!macroend
!include "Associations.nsh"

Section "Lumiv（必选）" SEC_CORE
  SectionIn RO
  Call CheckInstallOwner
  Call EnsureNotRunning
  ClearErrors
  SetOutPath "$INSTDIR"
  WriteINIStr "${MARKER}" "Install" "Owner" "${OWNER}"
  WriteINIStr "${MARKER}" "Install" "Uninstalled" "0"
  WriteINIStr "${MARKER}" "Install" "GPLNotices" "1"
  IfErrors failed
  File /oname=Lumiv.stage "${APP_EXE}"
  IfErrors failed
  ; Generate the uninstaller before swapping out the current program.
  WriteUninstaller "$INSTDIR\Uninstall.stage"
  IfErrors failed
  System::Call 'kernel32::MoveFileExW(w "$INSTDIR\Uninstall.stage",w "$INSTDIR\Uninstall.exe",i 9)i.r0'
  StrCmp $0 0 failed
  System::Call 'kernel32::MoveFileExW(w "$INSTDIR\Lumiv.stage",w "$INSTDIR\Lumiv.exe",i 9)i.r0'
  StrCmp $0 0 failed
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayName" "Lumiv"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" '$\"$INSTDIR\Lumiv.exe$\",0'
  WriteRegStr HKCU "${ARP}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${ARP}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  IfErrors installed_warning
  ClearErrors
  SetOutPath "$INSTDIR\notices"
  File "..\notices\COPYRIGHT-library.txt"
  IfErrors installed_warning
  WriteINIStr "${MARKER}" "Install" "TextCopyright" "1"
  File "..\notices\mingw-notices.txt"
  File "..\notices\rust-MIT.txt"
  File "..\notices\windows-rs-MIT.txt"
  File /oname=Lumiv-GPL.txt "..\LICENSE"
  File "..\notices\Lumiv.md"
  IfErrors installed_warning
  SetOutPath "$INSTDIR"
  ; Preserve a pre-existing or user-replaced shortcut. Timestamp is the
  ; installer-owned link stamp; uninstall only removes a matching link.
  IfFileExists "${LINK}" finished
  ClearErrors
  CreateShortCut "${LINK}" "$INSTDIR\Lumiv.exe" "" "$INSTDIR\Lumiv.exe" 0
  IfErrors installed_warning
  GetFileTime "${LINK}" $0 $1
  IfErrors finished
  WriteINIStr "${MARKER}" "Shortcut" "High" "$0"
  WriteINIStr "${MARKER}" "Shortcut" "Low" "$1"
  Goto finished
  failed:
    Delete "$INSTDIR\Lumiv.stage"
    Delete "$INSTDIR\Uninstall.stage"
    MessageBox MB_OK|MB_ICONSTOP "无法完成安装。若原有程序未被替换，可继续使用；请关闭 Lumiv 后重试。" /SD IDOK
    SetErrorLevel 1
    Abort
  installed_warning:
    MessageBox MB_OK|MB_ICONEXCLAMATION "程序已解包，但快捷方式、许可文件或卸载登记可能未写全。可从本地程序目录启动或重新运行安装包。" /SD IDOK
  finished:
SectionEnd

Section /o "加入打开方式和默认应用候选（不改变系统默认）" SEC_ASSOC
  ; The installed ProgIDs are different from the portable scripts' ProgIDs.
  ClearErrors
  ReadRegStr $0 HKCU "${CLASSES}\${PHOTO}\shell\open\command" ""
  ${IfNot} ${Errors}
  ${AndIf} $0 != "$OpenCommand"
    Goto association_conflict
  ${EndIf}
  ClearErrors
  ReadRegStr $0 HKCU "${CLASSES}\${MOVIE}\shell\open\command" ""
  ${IfNot} ${Errors}
  ${AndIf} $0 != "$OpenCommand"
    Goto association_conflict
  ${EndIf}
  ClearErrors
  ReadRegStr $0 HKCU "${REGAPPS}" "${APPNAME}"
  ${IfNot} ${Errors}
  ${AndIf} $0 != "${CAP}"
    Goto association_conflict
  ${EndIf}
  ClearErrors
  WriteRegStr HKCU "${CLASSES}\${PHOTO}" "" "Lumiv 图片（安装版）"
  WriteRegStr HKCU "${CLASSES}\${PHOTO}\DefaultIcon" "" '$\"$INSTDIR\Lumiv.exe$\",-101'
  WriteRegStr HKCU "${CLASSES}\${PHOTO}\shell\open\command" "" "$OpenCommand"
  WriteRegStr HKCU "${CLASSES}\${MOVIE}" "" "Lumiv 视频（安装版）"
  WriteRegStr HKCU "${CLASSES}\${MOVIE}\DefaultIcon" "" '$\"$INSTDIR\Lumiv.exe$\",-102'
  WriteRegStr HKCU "${CLASSES}\${MOVIE}\shell\open\command" "" "$OpenCommand"
  !insertmacro PhotoExtensions WriteAssoc "${PHOTO}"
  !insertmacro MovieExtensions WriteAssoc "${MOVIE}"
  WriteRegStr HKCU "${CAP}" "ApplicationName" "Lumiv（安装版）"
  WriteRegStr HKCU "${CAP}" "ApplicationDescription" "Lumiv 本地图片与视频查看器"
  WriteRegStr HKCU "${REGAPPS}" "${APPNAME}" "${CAP}"
  IfErrors association_warning
  System::Call 'shell32::SHChangeNotify(i 0x08000000,i 0,p 0,p 0)'
  Goto association_done
  association_conflict:
    MessageBox MB_OK|MB_ICONEXCLAMATION "同名候选已指向其他位置，未覆盖。Lumiv 本身已安装。" /SD IDOK
    Goto association_done
  association_warning:
    MessageBox MB_OK|MB_ICONEXCLAMATION "Lumiv 已安装，但打开方式登记可能未全部写入。没有修改系统默认。" /SD IDOK
  association_done:
SectionEnd

Section "Uninstall"
  Call un.CheckPaths
  Call un.EnsureNotRunning
  IfFileExists "$INSTDIR\Lumiv.exe" 0 app_removed
  ClearErrors
  Delete "$INSTDIR\Lumiv.exe"
  IfErrors cannot_remove
  app_removed:
  ; Check commands before touching the roles or shared extension branches.
  ReadRegStr $0 HKCU "${CLASSES}\${PHOTO}\shell\open\command" ""
  ReadRegStr $1 HKCU "${CLASSES}\${MOVIE}\shell\open\command" ""
  ${If} $0 == "$OpenCommand"
    !insertmacro PhotoExtensions DeleteAssoc "${PHOTO}"
    DeleteRegKey HKCU "${CLASSES}\${PHOTO}"
  ${EndIf}
  ${If} $1 == "$OpenCommand"
    !insertmacro MovieExtensions DeleteAssoc "${MOVIE}"
    DeleteRegKey HKCU "${CLASSES}\${MOVIE}"
  ${EndIf}
  ${If} $0 == "$OpenCommand"
  ${AndIf} $1 == "$OpenCommand"
    ReadRegStr $2 HKCU "${REGAPPS}" "${APPNAME}"
    ${If} $2 == "${CAP}"
      DeleteRegValue HKCU "${REGAPPS}" "${APPNAME}"
      DeleteRegKey HKCU "${CAP}"
    ${EndIf}
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000,i 0,p 0,p 0)'
  ClearErrors
  GetFileTime "${LINK}" $0 $1
  IfErrors keep_link
  ReadINIStr $2 "${MARKER}" "Shortcut" "High"
  ReadINIStr $3 "${MARKER}" "Shortcut" "Low"
  ${If} $2 != ""
  ${AndIf} $0 == $2
  ${AndIf} $1 == $3
    Delete "${LINK}"
  ${EndIf}
  keep_link:
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  ReadRegStr $1 HKCU "${ARP}" "UninstallString"
  ${If} $0 == "$INSTDIR"
  ${AndIf} $1 == '$\"$INSTDIR\Uninstall.exe$\"'
    DeleteRegKey HKCU "${ARP}"
  ${EndIf}
  Delete "$INSTDIR\notices\COPYRIGHT-library.html"
  ReadINIStr $0 "${MARKER}" "Install" "TextCopyright"
  ${If} $0 == "1"
    Delete "$INSTDIR\notices\COPYRIGHT-library.txt"
  ${EndIf}
  Delete "$INSTDIR\notices\mingw-notices.txt"
  Delete "$INSTDIR\notices\rust-MIT.txt"
  Delete "$INSTDIR\notices\windows-rs-MIT.txt"
  Delete "$INSTDIR\notices\Lumiv-GPL.txt"
  Delete "$INSTDIR\notices\Lumiv.md"
  RMDir "$INSTDIR\notices"
  Delete "$INSTDIR\Lumiv.stage"
  Delete "$INSTDIR\Uninstall.stage"
  Delete "$INSTDIR\Uninstall.exe"
  WriteINIStr "${MARKER}" "Install" "Uninstalled" "1"
  DeleteINIStr "${MARKER}" "Shortcut" "High"
  DeleteINIStr "${MARKER}" "Shortcut" "Low"
  ; Preserve both unknown files and the ownership marker if the directory
  ; still has anything else. A later install can safely reuse the location.
  ClearErrors
  FindFirst $4 $5 "$INSTDIR\*"
  IfErrors uninstall_done
  remaining:
    StrCmp $5 "" remove_owned_dir
    StrCmp $5 "." more
    StrCmp $5 ".." more
    StrCmp $5 "Lumiv-Setup.ini" more
    FindClose $4
    Goto uninstall_done
  more:
    ClearErrors
    FindNext $4 $5
    IfErrors remove_owned_dir
    Goto remaining
  remove_owned_dir:
    FindClose $4
    Delete "${MARKER}"
    RMDir "$INSTDIR"
    Goto uninstall_done
  cannot_remove:
    MessageBox MB_OK|MB_ICONEXCLAMATION "无法删除程序文件。请关闭 Lumiv，然后重试；登记和偏好未修改。" /SD IDOK
    SetErrorLevel 32
    Abort
  uninstall_done:
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_CORE} "为当前 Windows 用户安装程序、开始菜单快捷方式和卸载入口。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_ASSOC} "让 Lumiv 可在打开方式和默认应用中选择。不自动接管任何图片或视频格式。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END
