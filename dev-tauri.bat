@echo off
setlocal
set "TOOLS=%LOCALAPPDATA%\MySimpleAI-DevTools"
set "RUST=%TOOLS%\rust-gnu"
set "MINGW=%MYSIMPLE_MINGW_BIN%"
if not defined MINGW (
  for /d %%D in ("%TOOLS%\llvm-mingw-*-msvcrt-x86_64") do if exist "%%~fD\bin\x86_64-w64-mingw32-clang.exe" set "MINGW=%%~fD\bin"
)
if not exist "%RUST%\bin\cargo.exe" (
  echo Portable GNU Rust was not found under "%RUST%".
  exit /b 1
)
if not exist "%MINGW%\x86_64-w64-mingw32-clang.exe" (
  echo Portable LLVM-MinGW was not found under "%TOOLS%".
  exit /b 1
)
set "PATH=%TOOLS%\node;%MINGW%;%RUST%\bin;%PATH%"
where node.exe >nul 2>nul || (
  echo Node.js was not found.
  exit /b 1
)

set "CARGO_HOME=%TOOLS%\cargo"
set "CARGO_TARGET_DIR=%~dp0apps\src-tauri\target\dev-gnu"
set "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=%MINGW%\x86_64-w64-mingw32-clang.exe"
set "CC_x86_64_pc_windows_gnu=%MINGW%\x86_64-w64-mingw32-clang.exe"
set "AR_x86_64_pc_windows_gnu=%MINGW%\llvm-ar.exe"
set "LIBRARY_PATH=%RUST%\lib\rustlib\x86_64-pc-windows-gnu\lib\self-contained"
set "RUSTFLAGS=-C link-self-contained=yes"
set "CARGO_PROFILE_DEV_DEBUG=0"
set "CARGO_BUILD_JOBS=12"
set "CARGO_TERM_PROGRESS_WHEN=never"
cd /d "%~dp0apps" || exit /b 1

if not "%~1"=="" goto :start_dev
set "DEV_EXE=%CARGO_TARGET_DIR%\x86_64-pc-windows-gnu\debug\my-simple-ai.exe"
if not exist "%DEV_EXE%" goto :start_dev
powershell.exe -NoProfile -NonInteractive -Command ^
  "if (-not (Get-Process -Name my-simple-ai -ErrorAction SilentlyContinue | Where-Object Path -eq $env:DEV_EXE)) { exit 1 };" ^
  "try { $url = (Get-Content 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).build.devUrl; $page = Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 -Uri $url -ErrorAction Stop; if ($page.Content.Contains('/@vite/client')) { exit 0 } } catch {}; exit 1"
if errorlevel 1 goto :start_dev
echo Simple Harness [Notebook DEV] is already running. Opening its window.
"%DEV_EXE%"
exit /b %ERRORLEVEL%

:start_dev
if not exist "node_modules\@tauri-apps\cli\tauri.js" (
  if exist "%TOOLS%\npm\bin\npm-cli.js" (
    node "%TOOLS%\npm\bin\npm-cli.js" ci
  ) else (
    call npm ci
  )
  if errorlevel 1 exit /b 1
)
if /i "%~1"=="--test-windows" goto :test_windows
node node_modules\@tauri-apps\cli\tauri.js dev --target x86_64-pc-windows-gnu --config src-tauri\dev.windows.json %* -- --locked
exit /b %ERRORLEVEL%

:test_windows
cd /d "%~dp0" || exit /b 1
node tests\release-plugins-smoke.mjs --chat-check
if errorlevel 1 exit /b 1
node tests\release-plugins-smoke.mjs --staged --lifecycle
exit /b %ERRORLEVEL%
