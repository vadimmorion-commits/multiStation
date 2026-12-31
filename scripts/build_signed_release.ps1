# Подписанная сборка целиком: APK ключом Android (пароль спрашивается здесь и никуда не записывается), затем
# программа, установщик и подписанный манифест (scripts/build_installer.ps1).
# Перед запуском должны быть собраны web/dist и библиотеки Android (scripts/build_android_lib.sh all).
# Использование: pwsh -ExecutionPolicy Bypass -File scripts/build_signed_release.ps1 [-Keystore путь]
param(
  [string]$Keystore = (Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'my-release-key.jks')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path -LiteralPath $Keystore)) { throw "Нет файла ключа: $Keystore" }
$ver = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

$jdk = Get-ChildItem (Join-Path $env:LOCALAPPDATA 'Android\jdk17') -Directory | Select-Object -First 1
if (-not $jdk) { throw 'Не найден JDK 17' }
$env:JAVA_HOME = $jdk.FullName
$env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA 'Android\Sdk'

$secure = Read-Host 'Пароль ключа Android' -AsSecureString
try {
  $env:DPP_ANDROID_KEYSTORE = (Resolve-Path -LiteralPath $Keystore).Path
  $env:DPP_ANDROID_STORE_PASSWORD = [System.Net.NetworkCredential]::new('', $secure).Password
  $env:DPP_ANDROID_KEY_PASSWORD = $env:DPP_ANDROID_STORE_PASSWORD
  Push-Location (Join-Path $root 'android')
  try {
    .\gradlew.bat --no-daemon -q :app:assembleRelease
    if ($LASTEXITCODE -ne 0) { throw 'Сборка APK не удалась' }
  } finally { Pop-Location }
} finally {
  Remove-Item Env:DPP_ANDROID_STORE_PASSWORD, Env:DPP_ANDROID_KEY_PASSWORD, Env:DPP_ANDROID_KEYSTORE -ErrorAction SilentlyContinue
}

$apk = Join-Path $root "dist\MultiStation-$ver-android.apk"
Copy-Item (Join-Path $root 'android\app\build\outputs\apk\release\app-release.apk') $apk -Force
# Отпечаток сертификата должен совпасть с тем, что зашит в приложении, иначе оно сочтёт себя неофициальным.
$signer = Get-ChildItem (Join-Path $env:ANDROID_HOME 'build-tools\*\apksigner.bat') | Sort-Object FullName | Select-Object -Last 1
$expected = (Select-String -Path (Join-Path $root 'android\app\src\main\kotlin\com\dpp\multistation\Signing.kt') -Pattern 'OFFICIAL_CERT_SHA256 = "([0-9a-f]+)"').Matches[0].Groups[1].Value
$certs = & $signer.FullName verify --print-certs $apk
if (-not ($certs -match $expected)) { Remove-Item -LiteralPath $apk; throw 'APK подписан не тем ключом' }
Write-Host 'APK подписан официальным ключом.'

& (Join-Path $PSScriptRoot 'build_installer.ps1') -SkipTests
