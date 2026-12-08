# Checks the Windows code without opening a desktop window.
$ErrorActionPreference='Stop'
[Diagnostics.Process]::GetCurrentProcess().PriorityClass='BelowNormal'
$root=Join-Path $env:LOCALAPPDATA 'MySimpleAI-DevTools'
$rust=Join-Path $root 'rust-gnu\bin'
$mingw=(Get-ChildItem -LiteralPath $root -Directory -Filter 'llvm-mingw-*-msvcrt-x86_64' | Select-Object -First 1).FullName
if (!$mingw) { throw 'Required portable LLVM MinGW is missing.' }
$bin=Join-Path $mingw 'bin'
$env:PATH="$rust;$bin;$env:PATH"
$env:CARGO_HOME=Join-Path $root 'cargo'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=Join-Path $bin 'x86_64-w64-mingw32-clang.exe'
$env:CC_x86_64_pc_windows_gnu=$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
$env:AR_x86_64_pc_windows_gnu=Join-Path $bin 'llvm-ar.exe'
$env:LIBRARY_PATH=Join-Path $root 'rust-gnu\lib\rustlib\x86_64-pc-windows-gnu\lib\self-contained'
$env:RUSTFLAGS='-C link-self-contained=yes'
$env:CARGO_PROFILE_DEV_DEBUG='0'
$env:CARGO_TERM_PROGRESS_WHEN='never'
$env:CARGO_TARGET_DIR=Join-Path $PSScriptRoot 'apps\src-tauri\target\bots-check'
if ($args -contains '-Smoke' -or $args -contains '-Candidate') {
  $node=Join-Path $root 'node\node.exe'
  & $node "$PSScriptRoot/tests/native-bots-smoke.mjs" @args
}
elseif ($args -contains '-Test') { cargo test --manifest-path "$PSScriptRoot/apps/src-tauri/Cargo.toml" --locked --offline --target x86_64-pc-windows-gnu --lib -j 2 }
else { cargo check --manifest-path "$PSScriptRoot/apps/src-tauri/Cargo.toml" --locked --offline --target x86_64-pc-windows-gnu --lib -j 2 }
exit $LASTEXITCODE