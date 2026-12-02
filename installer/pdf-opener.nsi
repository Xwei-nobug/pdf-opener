Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define PRODUCT_NAME "PDF便捷打开工具"
!define PRODUCT_VERSION "1.0.0"
!define PRODUCT_PUBLISHER "Xwei"
!define PRODUCT_EXE "pdf-opener.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT_NAME}"

Name "${PRODUCT_NAME} ${PRODUCT_VERSION}"
OutFile "..\dist\pdf-opener-setup-${PRODUCT_VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
InstallDirRegKey HKCU "Software\${PRODUCT_NAME}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${PRODUCT_NAME} ${PRODUCT_VERSION}"

!define MUI_ICON "..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY

Var AssocCheckbox
Var AssocState
Page custom AssocPageCreate AssocPageLeave

!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_RUN "$INSTDIR\${PRODUCT_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即打开 PDF便捷打开工具"
!define MUI_FINISHPAGE_TEXT "安装完成。$\r$\n$\r$\n如果勾选了“设为默认 PDF 应用”，Windows 11 会打开默认应用设置，请选择“PDF便捷打开工具”一次。$\r$\n文件图标会沿用系统原来的 WPS 等图标，不会改变。"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

Function AssocPageCreate
  !insertmacro MUI_HEADER_TEXT "PDF 打开方式" "选择安装后的默认 PDF 应用"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 34u "是否将“${PRODUCT_NAME}”设为默认 PDF 应用？$\r$\n文件图标会沿用系统原来的 WPS 等图标，不会改变。"
  Pop $0
  ${NSD_CreateCheckbox} 0 48u 100% 14u "设为默认 PDF 应用（Windows 11 可能需要在设置中确认一次）"
  Pop $AssocCheckbox
  ${NSD_SetState} $AssocCheckbox ${BST_CHECKED}
  nsDialogs::Show
FunctionEnd

Function AssocPageLeave
  ${NSD_GetState} $AssocCheckbox $AssocState
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"
  File "..\src-tauri\target\release\${PRODUCT_EXE}"

  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\${PRODUCT_EXE}"
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}\卸载 ${PRODUCT_NAME}.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\${PRODUCT_NAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${PRODUCT_EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ; 注册到“打开方式”，并按用户选择尝试设为默认。
  ${If} $AssocState == ${BST_CHECKED}
    ExecWait '"$INSTDIR\${PRODUCT_EXE}" --install-and-default'
  ${Else}
    ExecWait '"$INSTDIR\${PRODUCT_EXE}" --install-association'
  ${EndIf}
SectionEnd

Section "Uninstall"
  ExecWait '"$INSTDIR\${PRODUCT_EXE}" --uninstall'

  Delete "$INSTDIR\${PRODUCT_EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\卸载 ${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${PRODUCT_NAME}"
SectionEnd
