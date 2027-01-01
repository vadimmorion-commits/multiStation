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
# Установщик Windows (блок 28): MultiStation-Setup-<версия>.exe из подписанного манифеста.
$setupNames = @($manifest.assets.PSObject.Properties.Name | Where-Object { $_ -like 'MultiStation-Setup-*.exe' })
if ($setupNames.Count -eq 0) { throw 'В подписанном манифесте нет установщика MultiStation-Setup-*.exe: соберите релиз scripts/build_installer.ps1' }
$names = @('release-manifest.json', 'release-manifest.sig.json', 'dpp-windows-x64.exe', 'release-status.json', 'release-status.sig.json') + $setupNames + $apkNames
foreach ($n in $names) { if (-not (Test-Path (Join-Path $dist $n))) { throw "В dist нет файла ${n}: сначала запустите scripts/build_installer.ps1" } }
Write-Host "Публикуем версию $ver"
$verify = @()   # адреса, которые проверим после загрузки

# Текст раздела версии из CHANGELOG.md (без заголовка); $null, если раздела нет.
function Get-ChangelogSection([string]$Path, [string]$Ver) {
  if (-not (Test-Path -LiteralPath $Path)) { return $null }
  $lines = [System.IO.File]::ReadAllLines($Path, [System.Text.Encoding]::UTF8)
  $start = -1; $end = $lines.Count
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($start -lt 0) { if ($lines[$i] -match ('^##\s+\[?' + [regex]::Escape($Ver) + '\]?(\s|$)')) { $start = $i + 1 } }
    elseif ($lines[$i] -match '^##\s') { $end = $i; break }
  }
  if ($start -lt 0 -or $end -le $start) { return $null }
  $text = ($lines[$start..($end - 1)] -join "`n").Trim()
  if ($text) { return $text } else { return $null }
}

# --- GitHub Releases (нужен gh и вход через gh auth login) ---
if ($cfg.github) {
  $repo = $cfg.github.repo; $tag = "v$ver"
  gh release view $tag --repo $repo 2>$null | Out-Null
  if ($LASTEXITCODE -ne 0) {
    # Заметки к релизу: раздел версии из CHANGELOG.md, если его нет, то «Релиз X.Y.Z».
    $notes = Get-ChangelogSection (Join-Path $root 'CHANGELOG.md') $ver
    if (-not $notes) { $notes = "Релиз $ver" }
    $notesFile = Join-Path $env:TEMP "dpp-notes-$([guid]::NewGuid().ToString('N')).md"
    [System.IO.File]::WriteAllText($notesFile, $notes, (New-Object System.Text.UTF8Encoding $false))
    try {
      gh release create $tag --repo $repo --title "MultiStation $ver" --notes-file $notesFile --latest
      if ($LASTEXITCODE -ne 0) { throw 'gh release create failed' }
    } finally { Remove-Item -LiteralPath $notesFile -Force -ErrorAction SilentlyContinue }
  }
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
      Copy-Item (Join-Path $siteDir 'img') $pagesDir -Recurse -Force
      $ver_info = [ordered]@{ version = $ver; sha256 = $manifest.assets.'dpp-windows-x64.exe' }
      $setupFile = Join-Path $dist $setupNames[0]
      $ver_info['setup'] = [ordered]@{ name = $setupNames[0]; sha256 = $manifest.assets.($setupNames[0]); size = (Get-Item $setupFile).Length }
      if ($apkNames.Count -gt 0) {
        $apkFile = Join-Path $dist $apkNames[0]
        $ver_info['apk'] = [ordered]@{ name = $apkNames[0]; sha256 = $manifest.assets.($apkNames[0]); size = (Get-Item $apkFile).Length }
      }
      $ver_info | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $pagesDir 'version.json') -Encoding UTF8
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
    # Cloudflare Workers не принимает статические файлы больше 25 МиБ: такие режутся на части,
    # а scripts/mirror-worker.js отдаёт их одним файлом по прежнему адресу.
    $partSize = 20MB
    $split = [ordered]@{}
    foreach ($n in $names) {
      $f = Join-Path $dist $n
      $size = (Get-Item $f).Length
      if ($size -le 25MB) { Copy-Item $f $site; continue }
      $source = [System.IO.File]::OpenRead($f)
      try {
        $buffer = New-Object byte[] $partSize
        $count = 0
        while (($read = $source.ReadAtLeast($buffer, $buffer.Length, $false)) -gt 0) {
          $part = [System.IO.File]::Create((Join-Path $site "$n.part$count"))
          try { $part.Write($buffer, 0, $read) } finally { $part.Dispose() }
          $count++
        }
      } finally { $source.Dispose() }
      $split[$n] = [ordered]@{ size = $size; parts = $count }
      Write-Host "Cloudflare: $n больше 25 МиБ, разрезан на части: $count"
    }
    Copy-Item (Join-Path $PSScriptRoot 'mirror-worker.js') $work
    Set-Content (Join-Path $work 'split.js') "export default $($split | ConvertTo-Json -Depth 3);" -Encoding utf8NoBOM
    [ordered]@{
      name = $cfg.pages.project
      main = 'mirror-worker.js'
      compatibility_date = '2026-12-16'
      assets = [ordered]@{ directory = 'site'; binding = 'ASSETS' }
    } | ConvertTo-Json -Depth 3 | Set-Content (Join-Path $work 'wrangler.json') -Encoding utf8NoBOM
    # Запускаем из временного каталога со своими настройками: wrangler.jsonc из репозитория иначе выложил бы админку.
    Push-Location $work
    npx --yes wrangler deploy --config (Join-Path $work 'wrangler.json')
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
