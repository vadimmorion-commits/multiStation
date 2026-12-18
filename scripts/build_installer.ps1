# Сборка Windows-инсталлятора MultiStation.
# Использование: powershell -ExecutionPolicy Bypass -File scripts/build_installer.ps1 [-SkipTests]
param(
  [switch]$SkipTests
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$ver = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
if (-not $ver) { throw 'Cannot read version from Cargo.toml' }
Write-Host "MultiStation version: $ver"

if (-not $SkipTests) {
  Push-Location web
  if (-not (Test-Path node_modules)) { npm ci }
  npm run lint
  if ($LASTEXITCODE -ne 0) { Pop-Location; throw 'tsc failed' }
  npm run build
  if ($LASTEXITCODE -ne 0) { Pop-Location; throw 'web build failed' }
  Pop-Location
}

cargo build --release --offline
if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }

$exe = Join-Path $root 'target\release\dpp.exe'
if (-not (Test-Path $exe)) { throw "Missing $exe" }

if (-not (Test-Path (Join-Path $root 'icons\multistation.ico'))) {
  & (Join-Path $root 'scripts\make_ico.ps1')
}
& (Join-Path $root 'scripts\embed_icon.ps1') -Exe $exe
if ($LASTEXITCODE -ne 0) { throw 'icon embed failed' }

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'MultiStation'
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item $exe (Join-Path $stage 'dpp.exe')
Copy-Item (Join-Path $root 'installer\install.cmd') (Join-Path $stage 'install.cmd')
Copy-Item (Join-Path $root 'installer\uninstall.cmd') (Join-Path $stage 'uninstall.cmd')
$installCmd = Get-Content (Join-Path $stage 'install.cmd') -Raw
$installCmd = $installCmd -replace 'set "VER=[^"]+"', "set `"VER=$ver`""
Set-Content -Path (Join-Path $stage 'install.cmd') -Value $installCmd -Encoding ASCII
@"
MultiStation v$ver
==================
1. Распакуйте архив (если он ещё в ZIP) и запустите install.cmd.
2. Приложение установится в %LOCALAPPDATA%\MultiStation и откроется.
3. Ярлык появится на рабочем столе и в меню «Пуск».
4. Удаление: «Параметры → Приложения» или uninstall.cmd в папке установки.
5. Обновление: внутри приложения «Настройки → О программе → Проверить обновления».
"@ | Set-Content -Path (Join-Path $stage 'README.txt') -Encoding UTF8

$zip = Join-Path $dist "MultiStation-$ver-windows-x64.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
Copy-Item $exe (Join-Path $dist 'dpp-windows-x64.exe')
Copy-Item $exe (Join-Path $dist "MultiStation-$ver-setup-x64.exe")

Write-Host ''
Write-Host 'Built:'
Write-Host "  $zip"
Write-Host "  $(Join-Path $dist 'dpp-windows-x64.exe')  (asset for auto-update)"
Write-Host "  $(Join-Path $dist "MultiStation-$ver-setup-x64.exe")  (portable exe installer)"
