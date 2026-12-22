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
# В релизной сборке не должно быть переменной разработчика DPP_ALLOW_UNOFFICIAL (фича dev-unofficial).
$needle = [System.Text.Encoding]::ASCII.GetBytes('DPP_ALLOW_UNOFFICIAL')
$bytes = [System.IO.File]::ReadAllBytes($exe)
$text = [System.Text.Encoding]::Latin1.GetString($bytes)
if ($text.Contains('DPP_ALLOW_UNOFFICIAL')) { throw 'В релизном exe найдена DPP_ALLOW_UNOFFICIAL: сборка с фичей dev-unofficial запрещена. Выполните cargo clean -p dpp --release и соберите без --features.' }

if (-not (Test-Path (Join-Path $root 'icons\multistation.ico'))) {
  & (Join-Path $root 'scripts\make_ico.ps1')
}
& (Join-Path $root 'scripts\embed_icon.ps1') -Exe $exe
if ($LASTEXITCODE -ne 0) { throw 'icon embed failed' }

$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'MultiStation'
# APK для Android (scripts/build_android_apk.sh) переживает очистку dist и входит в подписанный манифест.
$androidApk = Join-Path $dist "MultiStation-$ver-android.apk"
$androidSaved = Join-Path $env:TEMP "MultiStation-$ver-android.apk"
if (Test-Path $androidApk) { Copy-Item $androidApk $androidSaved -Force }
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
$signArgs = @()
if (Test-Path $androidSaved) {
  Copy-Item $androidSaved $androidApk
  Remove-Item $androidSaved -Force
  $signArgs += "`"$androidApk`""
}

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

# Подпись релиза ключом владельца (ключ хранится вне репозитория).
Copy-Item $exe (Join-Path $dist 'dpp-windows-x64.exe')
$keyFile = if ($env:DPP_RELEASE_KEY) { $env:DPP_RELEASE_KEY } else { Join-Path $env:USERPROFILE '.dpp-release\release.key' }
if (Test-Path $keyFile) {
  # Зеркала обновлений из scripts/mirrors.txt попадают в подписанный манифест.
  $mirrorsFile = Join-Path $PSScriptRoot 'mirrors.txt'
  if (Test-Path $mirrorsFile) {
    $list = Get-Content $mirrorsFile -Encoding UTF8 | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') }
    $env:DPP_RELEASE_MIRRORS = ($list -join ',')
  }
  # dpp.exe — приложение без консоли: ждём явно, иначе файлы ещё не записаны.
  $p = Start-Process -FilePath $exe -Wait -PassThru -WindowStyle Hidden -ArgumentList (@('release-sign', '--key', "`"$keyFile`"", '--version', $ver, '--out-dir', "`"$dist`"", "`"$(Join-Path $dist 'dpp-windows-x64.exe')`"") + $signArgs)
  if ($p.ExitCode -ne 0 -or -not (Test-Path (Join-Path $dist 'release-manifest.sig.json'))) { throw 'release signing failed' }
  # Подписанный статус релизов: последняя версия и отозванные (scripts/revoked.txt, по версии в строке).
  $revokedFile = Join-Path $PSScriptRoot 'revoked.txt'
  $revoked = if (Test-Path $revokedFile) { (Get-Content $revokedFile -Encoding UTF8 | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') }) -join ',' } else { '' }
  $p = Start-Process -FilePath $exe -Wait -PassThru -WindowStyle Hidden -ArgumentList @('release-status', '--key', "`"$keyFile`"", '--latest', $ver, '--revoked', "`"$revoked`"", '--valid-days', '60', '--out-dir', "`"$dist`"")
  if ($p.ExitCode -ne 0 -or -not (Test-Path (Join-Path $dist 'release-status.sig.json'))) { throw 'release status signing failed' }
  Copy-Item (Join-Path $dist 'release-manifest.json') $stage
  Copy-Item (Join-Path $dist 'release-manifest.sig.json') $stage
} else {
  Write-Warning "Ключ подписи не найден ($keyFile): релиз НЕ подписан, автообновление его отклонит."
}

$zip = Join-Path $dist "MultiStation-$ver-windows-x64.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
Copy-Item $exe (Join-Path $dist "MultiStation-$ver-setup-x64.exe")

Write-Host ''
Write-Host 'Built:'
Write-Host "  $zip"
Write-Host "  $(Join-Path $dist 'dpp-windows-x64.exe')  (asset for auto-update)"
Write-Host "  $(Join-Path $dist "MultiStation-$ver-setup-x64.exe")  (portable exe installer)"
