@echo off
setlocal

rem Update signing key: outside the repository, never commit it.
set "KEY=%USERPROFILE%\.tauri\sage-data-bridge.key"

if not exist "%KEY%" (
  echo Missing update signing key: %KEY%
  exit /b 1
)
if not exist "%KEY%.password" (
  echo Missing its password file: %KEY%.password
  exit /b 1
)

set "TAURI_PRIVATE_KEY=%KEY%"
set /p TAURI_KEY_PASSWORD=<"%KEY%.password"

cd /d "%~dp0"
call npm run tauri -- build
exit /b %ERRORLEVEL%
