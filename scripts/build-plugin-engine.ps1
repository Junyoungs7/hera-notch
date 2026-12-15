# ARA Hera plugin engine (bin/hera.exe) release build WITH the frontend embedded.
#   powershell -NoProfile -File scripts\build-plugin-engine.ps1   -> src-tauri\target\release\hera.exe + sha256
# Plain `cargo build --release` makes a tauri DEV build: windows open devUrl localhost:5173 and dist is not embedded
# (0.2.2-0.2.4 incident 2026-12-02: the drag probe overlay showed Edge "can't reach this page" on every text drag).
# Daytime: CARGO_BUILD_JOBS=4, below-normal priority. Do not run cargo test here (Sophos).
# (ASCII only: Windows PowerShell 5.1 reads BOM-less files as ANSI.)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
  npm run build
  if ($LASTEXITCODE) { throw "npm run build failed" }
  $env:CARGO_BUILD_JOBS = '4'
  $t0 = Get-Date
  $p = Start-Process cargo -ArgumentList 'build', '--release', '--features', 'custom-protocol' -WorkingDirectory (Join-Path $root 'src-tauri') -NoNewWindow -PassThru
  $null = $p.Handle # without the cached handle ExitCode stays empty and a failed build printed ok with the old exe (2026-12-03)
  $p.PriorityClass = 'BelowNormal'; $p.WaitForExit()
  if ($p.ExitCode -ne 0) { throw "cargo build failed ($($p.ExitCode))" }
  $exe = Join-Path $root 'src-tauri\target\release\hera.exe'
  if ((Get-Item $exe).LastWriteTime -lt $t0) { throw "hera.exe was not rebuilt - stale exe, do not ship" }
  # frontend embedded? the dist js name must be an asset key inside the exe (a dev build has none)
  $js = (Get-ChildItem (Join-Path $root 'dist\assets') -Filter *.js | Select-Object -First 1).Name
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
  if ($text.IndexOf("/assets/$js") -lt 0) { throw "hera.exe has no /assets/$js - it is a DEV build, do not ship" }
  "ok  $((Get-FileHash $exe -Algorithm SHA256).Hash.ToLower())  $exe"
} finally { Pop-Location }
