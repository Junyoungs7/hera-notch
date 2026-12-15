# Notch test build (--sim): debug profile, frontend embedded (custom-protocol), identifier dev.hera.notchsim
# so it never shares the single-instance lock, ports or %APPDATA%\dev.hera.dock with the real Hera / ARA engine.
#   powershell -NoProfile -File scripts\notch-sim\build-sim.ps1   -> <target>\debug\hera.exe
# Daytime: CARGO_BUILD_JOBS=4, below-normal priority. Never cargo test here (Sophos). ASCII only (PS 5.1).
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
Push-Location $root
try {
  npm run build
  if ($LASTEXITCODE) { throw "npm run build failed" }
  $env:CARGO_BUILD_JOBS = '4'
  $env:TAURI_CONFIG = '{"identifier":"dev.hera.notchsim"}'
  if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = 'D:\AI\hera-island\src-tauri\target' }
  $t0 = Get-Date
  $p = Start-Process cargo -ArgumentList 'build', '--features', 'custom-protocol' -WorkingDirectory (Join-Path $root 'src-tauri') -NoNewWindow -PassThru
  $null = $p.Handle
  $p.PriorityClass = 'BelowNormal'; $p.WaitForExit()
  if ($p.ExitCode -ne 0) { throw "cargo build failed ($($p.ExitCode))" }
  $exe = Join-Path $env:CARGO_TARGET_DIR 'debug\hera.exe'
  if ((Get-Item $exe).LastWriteTime -lt $t0) { throw "hera.exe was not rebuilt" }
  $js = (Get-ChildItem (Join-Path $root 'dist\assets') -Filter *.js | Select-Object -First 1).Name
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
  if ($text.IndexOf("/assets/$js") -lt 0) { throw "hera.exe has no /assets/$js - DEV build" }
  if ($text.IndexOf("dev.hera.notchsim") -lt 0) { throw "identifier override missing - would collide with the real Hera" }
  "ok  $exe"
} finally { Pop-Location }
