@echo off
setlocal
set "APP=%~dp0apps\src-tauri\target\bots-ready\Simple Harness.exe"
set "NEW=%~dp0apps\src-tauri\target\bots-ready-v11"
if exist "%NEW%\Simple Harness.exe" if exist "%NEW%\WebView2Loader.dll" if exist "%NEW%\agent-runtime\python.exe" set "APP=%NEW%\Simple Harness.exe"
if not exist "%APP%" (
  echo The separate Windows preview has not been built in this copy.
  echo Run dev-tauri.bat to build and open it for development.
  pause
  exit /b 1
)
for %%I in ("%APP%") do start "" /D "%%~dpI." "%APP%"