# Сборка релиза MultiStation для Windows: установщик Inno Setup и переносимый exe (блок 28).
# Использование: pwsh -ExecutionPolicy Bypass -File scripts/build_installer.ps1 [-SkipTests]
#
# Результат в dist\:
#   MultiStation-Setup-<версия>.exe  установщик (Program Files, ярлыки, удаление, обновление поверх);
#   dpp-windows-x64.exe              переносимая программа (portable) и файл автообновления версий 0.2.x;
#   release-manifest.json + .sig.json  подписанный манифест: exe, установщик и APK (если есть);
#   release-status.json + .sig.json    подписанный статус релизов.
# Внутрь установщика кладётся отдельный подписанный манифест только для dpp.exe: манифест релиза содержит хеш самого
# установщика и поэтому не может лежать внутри него.
# Нужен Inno Setup 6.5+ (winget install JRSoftware.InnoSetup) или путь к ISCC.exe в переменной ISCC.
param(
  [switch]$SkipTests
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$ver = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
if (-not $ver) { throw 'Cannot read version from Cargo.toml' }
Write-Host "MultiStation version: $ver"

function Find-Iscc {
  if ($env:ISCC -and (Test-Path -LiteralPath $env:ISCC)) { return $env:ISCC }
  $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA 'Programs'))) {
    if (-not $base) { continue }
    $p = Join-Path $base 'Inno Setup 6\ISCC.exe'
    if (Test-Path -LiteralPath $p) { return $p }
  }
  return $null
}
$iscc = Find-Iscc
if (-not $iscc) { throw 'Не найден Inno Setup (ISCC.exe). Установите: winget install JRSoftware.InnoSetup, или укажите путь в переменной ISCC.' }
Write-Host "Inno Setup: $iscc"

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
$bytes = [System.IO.File]::ReadAllBytes($exe)
$text = [System.Text.Encoding]::Latin1.GetString($bytes)
if ($text.Contains('DPP_ALLOW_UNOFFICIAL')) { throw 'В релизном exe найдена DPP_ALLOW_UNOFFICIAL: сборка с фичей dev-unofficial запрещена. Выполните cargo clean -p dpp --release и соберите без --features.' }

if (-not (Test-Path (Join-Path $root 'icons\multistation.ico'))) {
  & (Join-Path $root 'scripts\make_ico.ps1')
}
& (Join-Path $root 'scripts\embed_icon.ps1') -Exe $exe
if ($LASTEXITCODE -ne 0) { throw 'icon embed failed' }

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
# Убираются только файлы, которые создаёт этот скрипт: в dist могут лежать прежние выпуски и пробные сборки.
foreach ($name in @('dpp-windows-x64.exe', "MultiStation-Setup-$ver.exe", 'release-manifest.json', 'release-manifest.sig.json', 'release-status.json', 'release-status.sig.json', 'installer-manifest')) {
  $old = Join-Path $dist $name
  if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }
}
# APK для Android (scripts/build_android_apk.sh), если он собран, входит в подписанный манифест.
$androidApk = Join-Path $dist "MultiStation-$ver-android.apk"
$extraAssets = @()
if (Test-Path $androidApk) { $extraAssets += $androidApk }

$portable = Join-Path $dist 'dpp-windows-x64.exe'
Copy-Item $exe $portable

$keyFile = if ($env:DPP_RELEASE_KEY) { $env:DPP_RELEASE_KEY } else { Join-Path $env:USERPROFILE '.dpp-release\release.key' }
$signed = Test-Path $keyFile
if ($signed) {
  # Зеркала обновлений из scripts/mirrors.txt попадают в подписанный манифест.
  $mirrorsFile = Join-Path $PSScriptRoot 'mirrors.txt'
  if (Test-Path $mirrorsFile) {
    $list = Get-Content $mirrorsFile -Encoding UTF8 | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') }
    $env:DPP_RELEASE_MIRRORS = ($list -join ',')
  }
} else {
  Write-Warning "Ключ подписи не найден ($keyFile): релиз НЕ подписан, автообновление его отклонит."
}

# dpp.exe — приложение без консоли: ждём явно, иначе файлы ещё не записаны.
function Invoke-ReleaseSign([string]$OutDir, [string[]]$Files) {
  $quoted = $Files | ForEach-Object { "`"$_`"" }
  $p = Start-Process -FilePath $exe -Wait -PassThru -WindowStyle Hidden -ArgumentList (@('release-sign', '--key', "`"$keyFile`"", '--version', $ver, '--out-dir', "`"$OutDir`"") + $quoted)
  if ($p.ExitCode -ne 0 -or -not (Test-Path (Join-Path $OutDir 'release-manifest.sig.json'))) { throw "release signing failed ($OutDir)" }
}

# 1. Манифест для установщика: только dpp.exe (кладётся рядом с программой в Program Files).
$inner = Join-Path $dist 'installer-manifest'
$isccArgs = @('/Q', "/DAppVersion=$ver", "/DSourceExe=$portable", "/DOutputDir=$dist")
if ($signed) {
  New-Item -ItemType Directory -Force -Path $inner | Out-Null
  Invoke-ReleaseSign $inner @($portable)
  $isccArgs += "/DManifestDir=$inner"
}

# 2. Установщик.
# ISCC — консольная программа: оператор & ждёт её и сам берёт в кавычки пути с пробелами.
& $iscc @isccArgs (Join-Path $root 'installer\multistation.iss')
$code = $LASTEXITCODE
$setup = Join-Path $dist "MultiStation-Setup-$ver.exe"
if ($code -ne 0 -or -not (Test-Path $setup)) { throw "Inno Setup: сборка установщика не удалась (код $code)" }
if (Test-Path $inner) { Remove-Item -Recurse -Force $inner }

# 3. Подпись релиза ключом владельца (ключ хранится вне репозитория): программа, установщик и APK.
if ($signed) {
  Invoke-ReleaseSign $dist (@($portable, $setup) + $extraAssets)
  # Подписанный статус релизов: последняя версия и отозванные (scripts/revoked.txt, по версии в строке).
  $revokedFile = Join-Path $PSScriptRoot 'revoked.txt'
  $revoked = if (Test-Path $revokedFile) { (Get-Content $revokedFile -Encoding UTF8 | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') }) -join ',' } else { '' }
  $p = Start-Process -FilePath $exe -Wait -PassThru -WindowStyle Hidden -ArgumentList @('release-status', '--key', "`"$keyFile`"", '--latest', $ver, '--revoked', "`"$revoked`"", '--valid-days', '60', '--out-dir', "`"$dist`"")
  if ($p.ExitCode -ne 0 -or -not (Test-Path (Join-Path $dist 'release-status.sig.json'))) { throw 'release status signing failed' }
}

Write-Host ''
Write-Host 'Built:'
Write-Host "  $setup  (установщик: Program Files, ярлыки, удаление)"
Write-Host "  $portable  (portable и автообновление версий 0.2.x)"
if ($signed) { Write-Host "  $(Join-Path $dist 'release-manifest.json')  (подписан)" }
