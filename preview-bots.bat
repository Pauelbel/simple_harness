@echo off
setlocal
cd /d "%~dp0apps" || exit /b 1
set "NODE=%LOCALAPPDATA%\MySimpleAI-DevTools\node\node.exe"
if not exist "%NODE%" set "NODE=node"
echo Simple Harness Bots: http://127.0.0.1:1432
start "" "http://127.0.0.1:1432"
"%NODE%" node_modules\vite\bin\vite.js preview --host 127.0.0.1 --port 1432 --strictPort