# Публикация последнего релиза на все зеркала одной командой.
# Запускать после scripts/build_installer.ps1 (файлы берутся из dist/).
# Настройки и секреты лежат ВНЕ репозитория: %USERPROFILE%\.dpp-release\mirrors.json
# Включаются только те площадки, чей раздел есть в файле. Пример файла: scripts/mirrors.example.json
# На каждой площадке остаётся только последний релиз: старые файлы заменяются или удаляются.
param([string]$Config = (Join-Path $env:USERPROFILE '.dpp-release\mirrors.json'))
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root 'dist'
if (-not (Test-Path $Config)) { throw "Нет файла настроек $Config (пример: scripts/mirrors.example.json)" }
$cfg = Get-Content $Config -Raw -Encoding UTF8 | ConvertFrom-Json
$manifest = Get-Content (Join-Path $dist 'release-manifest.json') -Raw | ConvertFrom-Json
$ver = $manifest.version
# APK для Android публикуется вместе с остальными файлами, если он есть в подписанном манифесте.
$apkNames = @($manifest.assets.PSObject.Properties.Name | Where-Object { $_ -like '*.apk' })
$names = @('release-manifest.json', 'release-manifest.sig.json', 'dpp-windows-x64.exe', 'release-status.json', 'release-status.sig.json') + $apkNames
foreach ($n in $names) { if (-not (Test-Path (Join-Path $dist $n))) { throw "В dist нет файла ${n}: сначала запустите scripts/build_installer.ps1" } }
Write-Host "Публикуем версию $ver"
$verify = @()   # адреса, которые проверим после загрузки

# --- GitHub Releases (нужен gh и вход через gh auth login) ---
if ($cfg.github) {
  $repo = $cfg.github.repo; $tag = "v$ver"
  gh release view $tag --repo $repo 2>$null | Out-Null
  if ($LASTEXITCODE -ne 0) { gh release create $tag --repo $repo --title "MultiStation $ver" --notes "Релиз $ver" --latest; if ($LASTEXITCODE -ne 0) { throw 'gh release create failed' } }
  $files = $names | ForEach-Object { Join-Path $dist $_ }
  gh release upload $tag @files --repo $repo --clobber
  if ($LASTEXITCODE -ne 0) { throw 'gh release upload failed' }
  $verify += "https://github.com/$repo/releases/latest/download"
}

# --- Codeberg (Forgejo API): один релиз с тегом latest, старые вложения удаляются ---
if ($cfg.codeberg) {
  $c = $cfg.codeberg
  $token = (Get-Content $c.token_file -Raw).Trim()
  $api = "https://codeberg.org/api/v1/repos/$($c.user)/$($c.repo)"
  $h = @{ Authorization = "token $token" }
  try { $rel = Invoke-RestMethod "$api/releases/tags/latest" -Headers $h }
  catch {
    $body = @{ tag_name = 'latest'; name = 'Последний релиз'; body = "Версия $ver" } | ConvertTo-Json
    try { $rel = Invoke-RestMethod "$api/releases" -Method Post -Headers $h -ContentType 'application/json' -Body $body }
    catch { throw "Не удалось создать релиз latest: в репозитории нужен хотя бы один коммит (добавьте README). $_" }
  }
  foreach ($a in (Invoke-RestMethod "$api/releases/$($rel.id)/assets" -Headers $h)) {
    Invoke-RestMethod "$api/releases/$($rel.id)/assets/$($a.id)" -Method Delete -Headers $h | Out-Null
  }
  Invoke-RestMethod "$api/releases/$($rel.id)" -Method Patch -Headers $h -ContentType 'application/json' -Body (@{ body = "Версия $ver" } | ConvertTo-Json) | Out-Null
  foreach ($n in $names) {
    $r = curl.exe -sS -f -X POST -H "Authorization: token $token" -F "attachment=@$(Join-Path $dist $n)" "$api/releases/$($rel.id)/assets?name=$n"
    if ($LASTEXITCODE -ne 0) { throw "Codeberg: не загрузился $n" }
  }
  $verify += "https://codeberg.org/$($c.user)/$($c.repo)/releases/download/latest"

  # Страница скачивания (site/) выкладывается в ветку pages того же репозитория; version.json берётся из манифеста.
  $siteDir = Join-Path $root 'site'
  if (Test-Path (Join-Path $siteDir 'index.html')) {
    $pagesDir = Join-Path $env:TEMP "dpp-landing-$([guid]::NewGuid().ToString('N'))"
    $auth = "http.extraHeader=Authorization: token $token"
    $remote = "https://codeberg.org/$($c.user)/$($c.repo).git"
    try {
      git -c $auth clone -q -b pages --single-branch $remote $pagesDir
      if ($LASTEXITCODE -ne 0) { throw 'Codeberg: не склонировалась ветка pages (создайте её и webhook git-pages)' }
      Copy-Item (Join-Path $siteDir 'index.html') $pagesDir -Force
      @{ version = $ver; sha256 = $manifest.assets.'dpp-windows-x64.exe' } | ConvertTo-Json | Set-Content (Join-Path $pagesDir 'version.json') -Encoding UTF8
      Push-Location $pagesDir
      git add -A
      git diff --cached --quiet
      if ($LASTEXITCODE -ne 0) {
        git -c user.name=MultiStation -c user.email=noreply@codeberg.org commit -q -m "Страница скачивания: версия $ver"
        git -c $auth push -q origin pages
        if ($LASTEXITCODE -ne 0) { Pop-Location; throw 'Codeberg: не удалось обновить страницу' }
        Write-Host 'Страница скачивания обновлена'
      } else { Write-Host 'Страница скачивания без изменений' }
      Pop-Location
    } finally { Remove-Item -Recurse -Force $pagesDir -ErrorAction SilentlyContinue }
  }
}

# --- Cloudflare (Workers со статическими файлами; Pages теперь часть Workers). Каждый деплой заменяет файлы целиком ---
if ($cfg.pages) {
  $work = Join-Path $env:TEMP "dpp-pages-$([guid]::NewGuid().ToString('N'))"
  $stage = Join-Path $work 'site'      # публикуется только этот каталог; служебные файлы wrangler остаются в $work
  $site = Join-Path $stage 'dpp'
  New-Item -ItemType Directory -Force $site | Out-Null
  try {
    foreach ($n in $names) { Copy-Item (Join-Path $dist $n) $site }
    # Запускаем из пустого каталога: wrangler.jsonc из репозитория иначе подхватился бы и выложил бы админку.
    Push-Location $work
    npx wrangler deploy --assets $stage --name $cfg.pages.project --compatibility-date 2026-12-16
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) { throw 'wrangler deploy failed' }
  } finally { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
  $verify += $cfg.pages.url.TrimEnd('/')
}

# --- Свой сервер по SSH: загрузка во временный каталог и атомарная подмена ---
if ($cfg.vps) {
  $v = $cfg.vps; $target = "$($v.user)@$($v.host)"
  $tmp = "$($v.dir).new"
  ssh $target "rm -rf '$tmp' && mkdir -p '$tmp'"
  if ($LASTEXITCODE -ne 0) { throw 'ssh mkdir failed' }
  $files = $names | ForEach-Object { Join-Path $dist $_ }
  scp @files "${target}:$tmp/"
  if ($LASTEXITCODE -ne 0) { throw 'scp failed' }
  # старый каталог уходит одним переименованием и сразу удаляется: на диске всегда один релиз
  ssh $target "rm -rf '$($v.dir).old'; if [ -d '$($v.dir)' ]; then mv '$($v.dir)' '$($v.dir).old'; fi; mv '$tmp' '$($v.dir)'; rm -rf '$($v.dir).old'"
  if ($LASTEXITCODE -ne 0) { throw 'ssh swap failed' }
  $verify += $v.url.TrimEnd('/')
}

# --- Проверка: то, что отдаёт каждый адрес, совпадает с тем, что залито ---
$bad = 0
foreach ($base in $verify) {
  foreach ($n in $names) {
    $tmpFile = Join-Path $env:TEMP "dpp-verify-$([guid]::NewGuid().ToString('N'))"
    try {
      Invoke-WebRequest "$base/$n" -OutFile $tmpFile -UseBasicParsing -MaximumRedirection 5
      $same = (Get-FileHash $tmpFile -Algorithm SHA256).Hash -eq (Get-FileHash (Join-Path $dist $n) -Algorithm SHA256).Hash
    } catch { $same = $false }
    Remove-Item $tmpFile -Force -ErrorAction SilentlyContinue
    if (-not $same) { $bad++; Write-Warning "${base}/${n}: не совпадает или недоступен" }
  }
  Write-Host "Проверено: $base"
}
if ($bad -gt 0) { throw "Проверка не прошла для $bad файлов" }
Write-Host 'Готово: все зеркала отдают тот же релиз.'
