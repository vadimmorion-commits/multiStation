# Единый выпуск релиза MultiStation: проверки, чистая копия, сборка, подпись, GitHub, зеркала.
#
# Использование (из корня репозитория, PowerShell 7 или Windows PowerShell 5.1):
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1                 # боевой выпуск версии из Cargo.toml
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -DryRun         # пробный прогон: собирает, проверяет, ничего не публикует
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -DryRun -SkipBuild -ChecksAsWarnings
#   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Resume         # продолжить прерванный выпуск
#
# Параметры:
#   -Version X.Y.Z       версия (по умолчанию из Cargo.toml); должна совпадать с Cargo.toml и Cargo.lock
#   -DryRun              ничего не публикует, не пушит, не создаёт теги и релизы, а печатает, что сделал бы
#   -SkipBuild           только вместе с -DryRun: без чистой копии и сборки, проверки идут по dist\ основной папки
#   -ChecksAsWarnings    только вместе с -DryRun: непройденные проверки печатаются как предупреждения, прогон идёт дальше,
#                        а в конце скрипт выходит с кодом 2 и списком того, на чём остановился бы боевой выпуск
#   -Resume              продолжить с места остановки по файлу состояния %USERPROFILE%\.dpp-release\release-state.json
#
# Подтверждения обязательны (ключа «да на всё» нет): перед тегом и GitHub нужно ввести номер версии,
# перед зеркалами ещё раз ввести «да». Необратимые стадии (тег, GitHub, зеркала) при -Resume не повторяются.
# Скрипт не читает и не печатает секреты: release.key и mirrors.json только проверяются на существование,
# пароли ключа Android не нужны (APK собирается заранее вручную, см. docs/manual-release.md).
[CmdletBinding()]
param(
  [ValidatePattern('^\d+\.\d+\.\d+$')]
  [string]$Version,
  [switch]$DryRun,
  [switch]$SkipBuild,
  [switch]$ChecksAsWarnings,
  [switch]$Resume
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Отпечаток SHA-256 сертификата официального ключа Android (см. docs/manual-release.md).
$ApkCertSha256 = '0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250'
$RemoteName = 'morion'
$ReleaseBranch = 'master'
# Неотслеживаемые файлы и папки, которые не мешают выпуску (не попадают в коммит и в чистую копию).
$AllowedUntracked = @('.mlai/', 'wrangler.jsonc')
# Папка site/ публикуется из чистой копии (зафиксированная версия), её незафиксированные правки игнорируются.
$IgnoredPrefix = 'site/'

$StateDir = Join-Path $env:USERPROFILE '.dpp-release'
$StateFile = Join-Path $StateDir 'release-state.json'
$TotalStages = 11

$script:SoftFailures = New-Object System.Collections.Generic.List[string]

# ---------------------------------------------------------------- вспомогательные функции

function Write-Info([string]$Text) { Write-Host "  $Text" }
function Write-Good([string]$Text) { Write-Host "  $Text" -ForegroundColor Green }
function Write-Dry([string]$Text) { Write-Host "  [пробный прогон] $Text" -ForegroundColor Magenta }

# Непройденная проверка: в боевом режиме всегда остановка. Мягко (предупреждение) только при -DryRun -ChecksAsWarnings.
function Fail-Check([string]$Text) {
  if ($DryRun -and $ChecksAsWarnings) {
    $script:SoftFailures.Add($Text)
    Write-Warning "ПРОВЕРКА НЕ ПРОЙДЕНА (продолжаю из-за -ChecksAsWarnings): $Text"
  } else {
    throw $Text
  }
}

# Запуск внешней программы. В Windows PowerShell 5.1 вывод в stderr при ErrorActionPreference=Stop
# превращается в исключение, поэтому на время вызова режим ослабляется, а результат проверяется по коду выхода.
function Invoke-Native {
  param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string[]]$Arguments = @(),
    [switch]$Capture,
    [switch]$Silent
  )
  $old = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  $out = @()
  try {
    if ($Capture -or $Silent) {
      $out = @(& $Exe @Arguments 2>&1 | ForEach-Object { "$_" })
    } else {
      & $Exe @Arguments 2>&1 | ForEach-Object { Write-Host "    $_" }
    }
    $code = $LASTEXITCODE
  } finally {
    $ErrorActionPreference = $old
  }
  if ($Silent) { $out = @() }
  return [pscustomobject]@{ Code = $code; Output = $out }
}

function Get-GitValue([string[]]$Arguments) {
  $r = Invoke-Native -Exe 'git' -Arguments $Arguments -Capture
  if ($r.Code -ne 0) { throw "git $($Arguments -join ' ') завершился с кодом $($r.Code)" }
  return (($r.Output | Select-Object -First 1) -as [string]).Trim()
}

# PowerShell для дочерних скриптов: pwsh, если установлен (читает UTF-8 без BOM), иначе тот же, что запустил нас.
function Get-ChildShell {
  $pw = Get-Command pwsh -ErrorAction SilentlyContinue
  if ($pw) { return $pw.Source }
  return (Get-Process -Id $PID).Path
}

function Read-Utf8([string]$Path) { return [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8) }
function Write-Utf8([string]$Path, [string]$Text) {
  [System.IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding $false))
}

# Текст раздела версии из CHANGELOG.md (без заголовка «## [X.Y.Z] — дата»); $null, если раздела нет или он пуст.
function Get-ChangelogSection([string]$Path, [string]$Ver) {
  if (-not (Test-Path -LiteralPath $Path)) { return $null }
  $lines = [System.IO.File]::ReadAllLines($Path, [System.Text.Encoding]::UTF8)
  $head = '^##\s+\[?' + [regex]::Escape($Ver) + '\]?(\s|$)'
  $start = -1
  $end = $lines.Count
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($start -lt 0) {
      if ($lines[$i] -match $head) { $start = $i + 1 }
    } elseif ($lines[$i] -match '^##\s') {
      $end = $i
      break
    }
  }
  if ($start -lt 0 -or $end -le $start) { return $null }
  $text = ($lines[$start..($end - 1)] -join "`n").Trim()
  if (-not $text) { return $null }
  return $text
}

function Get-FileSha256([string]$Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }

function Read-Confirmation([string]$Prompt, [string]$Expected) {
  if ($DryRun) {
    Write-Dry "здесь скрипт остановился бы и спросил: «$Prompt» (продолжение только после ввода: $Expected)"
    return
  }
  $answer = Read-Host $Prompt
  if ($null -eq $answer -or $answer.Trim() -ne $Expected) {
    throw "Подтверждение не получено (нужно было ввести «$Expected»). Остановлено, эта стадия не выполнялась."
  }
}

# ---------------------------------------------------------------- файл состояния (вне репозитория)

function New-State([string]$Ver) {
  return [pscustomobject]@{
    version  = $Ver
    commit   = $null
    repo     = $null
    worktree = $null
    junction = $null
    apk      = $null
    started  = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    finished = $null
    stages   = @()
  }
}

function Read-State {
  if (-not (Test-Path -LiteralPath $StateFile)) { return $null }
  $s = (Read-Utf8 $StateFile) | ConvertFrom-Json
  $s.stages = @($s.stages | Where-Object { $_ })
  return $s
}

function Save-State {
  if ($DryRun) { return }   # пробный прогон не трогает состояние настоящего выпуска
  if (-not (Test-Path -LiteralPath $StateDir)) { New-Item -ItemType Directory -Force -Path $StateDir | Out-Null }
  $tmp = "$StateFile.tmp"
  Write-Utf8 $tmp ($script:State | ConvertTo-Json -Depth 5)
  Move-Item -LiteralPath $tmp -Destination $StateFile -Force
}

function Get-StageRecord([string]$Name) {
  return @($script:State.stages | Where-Object { $_.name -eq $Name }) | Select-Object -First 1
}

function Set-StageDone([string]$Name) {
  if (Get-StageRecord $Name) { return }
  $script:State.stages = @($script:State.stages) + @([pscustomobject]@{ name = $Name; time = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss') })
  Save-State
}

# Стадия: заголовок, пропуск выполненной (по файлу состояния), тело, отметка и результат.
function Invoke-Stage {
  param(
    [int]$Number,
    [string]$Name,
    [string]$Title,
    [scriptblock]$Body,
    [switch]$Irreversible,
    [switch]$NoState
  )
  Write-Host ''
  Write-Host ("=== Стадия {0}/{1}: {2} ===" -f $Number, $TotalStages, $Title) -ForegroundColor Cyan
  if (-not $NoState) {
    $rec = Get-StageRecord $Name
    if ($rec) {
      if ($Irreversible) {
        Write-Host "  Пропуск: необратимая стадия уже выполнена $($rec.time), повторно не запускается." -ForegroundColor Yellow
      } else {
        Write-Host "  Пропуск: уже выполнена $($rec.time)." -ForegroundColor Yellow
      }
      return
    }
  }
  & $Body
  if (-not $NoState) { Set-StageDone $Name }
  Write-Good 'Результат: стадия завершена.'
}

# ---------------------------------------------------------------- APK

function Find-ApkSigner {
  $sdks = @()
  if ($env:ANDROID_HOME) { $sdks += $env:ANDROID_HOME }
  if ($env:LOCALAPPDATA) { $sdks += (Join-Path $env:LOCALAPPDATA 'Android\Sdk') }
  foreach ($sdk in $sdks) {
    $bt = Join-Path $sdk 'build-tools'
    if (-not (Test-Path -LiteralPath $bt)) { continue }
    $found = @(Get-ChildItem -LiteralPath $bt -Directory | ForEach-Object {
        $bat = Join-Path $_.FullName 'apksigner.bat'
        if (Test-Path -LiteralPath $bat) {
          $v = [version]'0.0'
          if ($_.Name -match '^(\d+)(\.\d+)?(\.\d+)?') {
            $txt = $Matches[0]
            if ($txt -notmatch '\.') { $txt = "$txt.0" }
            $v = [version]$txt
          }
          [pscustomobject]@{ Path = $bat; Ver = $v }
        }
      } | Sort-Object Ver -Descending)
    if ($found.Count -gt 0) { return $found[0].Path }
  }
  return $null
}

# apksigner нужна Java. Если её не видно, берётся JDK из %LOCALAPPDATA%\Android\jdk17 (как в build_android_apk.sh).
function Set-JavaForApkSigner {
  if ($env:JAVA_HOME -and (Test-Path -LiteralPath (Join-Path $env:JAVA_HOME 'bin\java.exe'))) { return }
  if (Get-Command java -ErrorAction SilentlyContinue) { return }
  $jdkRoot = Join-Path $env:LOCALAPPDATA 'Android\jdk17'
  $cands = @()
  if (Test-Path -LiteralPath (Join-Path $jdkRoot 'bin\java.exe')) { $cands += $jdkRoot }
  $cands += @(Get-ChildItem -LiteralPath $jdkRoot -Directory -ErrorAction SilentlyContinue |
      Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'bin\java.exe') } | ForEach-Object { $_.FullName })
  if ($cands.Count -gt 0) {
    $env:JAVA_HOME = $cands[0]
    $env:PATH = (Join-Path $cands[0] 'bin') + ';' + $env:PATH
    Write-Info "Java для apksigner: $($cands[0])"
  }
}

# Проверка подписи APK: все сертификаты подписантов должны иметь официальный отпечаток.
function Test-ApkCertificate([string]$Apk) {
  $signer = Find-ApkSigner
  if (-not $signer) {
    Fail-Check 'Не найден apksigner.bat (%LOCALAPPDATA%\Android\Sdk\build-tools\*\apksigner.bat): подпись APK проверить нечем.'
    return
  }
  Write-Info "apksigner: $signer"
  Set-JavaForApkSigner
  $r = Invoke-Native -Exe $signer -Arguments @('verify', '--print-certs', $Apk) -Capture
  if ($r.Code -ne 0) {
    $r.Output | Select-Object -First 10 | ForEach-Object { Write-Info $_ }
    Fail-Check "apksigner verify не прошёл (код $($r.Code)) для $Apk"
    return
  }
  $digests = @($r.Output | ForEach-Object {
      if ($_ -match 'certificate SHA-256 digest:\s*([0-9a-fA-F:]+)') { ($Matches[1] -replace ':', '').ToLowerInvariant() }
    })
  if ($digests.Count -eq 0) {
    Fail-Check 'apksigner не напечатал отпечаток SHA-256 сертификата.'
    return
  }
  $bad = @($digests | Where-Object { $_ -ne $ApkCertSha256 })
  if ($bad.Count -gt 0) {
    if (@($r.Output | Where-Object { $_ -match 'CN=Android Debug' }).Count -gt 0) { Write-Warning 'В подписи CN=Android Debug: это отладочная сборка.' }
    Fail-Check "APK подписан не официальным ключом: отпечаток $($bad[0]), ожидался $ApkCertSha256. Такой APK в релиз класть нельзя."
    return
  }
  Write-Good "Подпись APK: официальный ключ ($ApkCertSha256)."
}

# ---------------------------------------------------------------- список файлов релиза

function Get-ReleaseFileNames {
  $names = @(
    "MultiStation-Setup-$Version.exe",
    'dpp-windows-x64.exe',
    'release-manifest.json',
    'release-manifest.sig.json',
    'release-status.json',
    'release-status.sig.json'
  )
  if ($script:State.apk) { $names += "MultiStation-$Version-android.apk" }
  return $names
}

# ---------------------------------------------------------------- начало: параметры и состояние

if ($SkipBuild -and -not $DryRun) { throw '-SkipBuild допускается только вместе с -DryRun: боевой выпуск всегда собирается заново в чистой копии.' }
if ($ChecksAsWarnings -and -not $DryRun) { throw '-ChecksAsWarnings допускается только вместе с -DryRun: в боевом режиме любая непройденная проверка останавливает выпуск.' }

$existing = Read-State
if ($Resume) {
  if (-not $existing) { throw "Нечего продолжать: нет файла состояния $StateFile" }
  if ($existing.finished) { throw "Выпуск $($existing.version) уже завершён ($($existing.finished)). Для новой версии запустите без -Resume." }
  if ($PSBoundParameters.ContainsKey('Version') -and $Version -ne $existing.version) {
    throw "В файле состояния выпуск версии $($existing.version), а указана -Version $Version."
  }
  $Version = $existing.version
  $script:State = $existing
  Write-Host "Продолжение выпуска $Version (начат $($existing.started)). Выполненные стадии: $((@($existing.stages) | ForEach-Object { $_.name }) -join ', ')"
} else {
  if ($existing -and -not $existing.finished) {
    $done = (@($existing.stages) | ForEach-Object { $_.name }) -join ', '
    $msg = "Есть незавершённый выпуск $($existing.version) (выполнено: $done). Продолжите его с -Resume. Если он брошен намеренно, удалите вручную файл $StateFile и папку копии $($existing.worktree)."
    if ($DryRun) { Write-Warning $msg } else { throw $msg }
  }
  if (-not $Version) {
    $m = [regex]::Match((Read-Utf8 (Join-Path $root 'Cargo.toml')), '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $m.Success) { throw 'Не удалось прочитать версию из Cargo.toml' }
    $Version = $m.Groups[1].Value
  }
  $script:State = New-State $Version
}

$Tag = "v$Version"
$mode = if ($DryRun) { 'ПРОБНЫЙ ПРОГОН (ничего не публикуется)' } else { 'БОЕВОЙ ВЫПУСК' }
Write-Host "MultiStation $Version, $mode" -ForegroundColor Cyan
if ($DryRun -and $SkipBuild) { Write-Host 'Сборка пропущена (-SkipBuild): проверки идут по dist\ основной папки.' -ForegroundColor Magenta }
if ($DryRun -and $ChecksAsWarnings) { Write-Host 'Непройденные проверки будут предупреждениями (-ChecksAsWarnings), итоговый код выхода 2.' -ForegroundColor Magenta }

# Папки, с которыми работают стадии после копии.
function Update-Context {
  if ($DryRun -and $SkipBuild) {
    $script:SrcRoot = $root
  } elseif ($script:State.worktree) {
    $script:SrcRoot = $script:State.worktree
  } else {
    $script:SrcRoot = $null
  }
  $script:Dist = if ($script:SrcRoot) { Join-Path $script:SrcRoot 'dist' } else { $null }
}
Update-Context

if ($Resume) {
  $head = Get-GitValue @('rev-parse', 'HEAD')
  if ($script:State.commit -and $head -ne $script:State.commit) {
    throw "HEAD ($head) не совпадает с коммитом начатого выпуска ($($script:State.commit)). Верните ветку на этот коммит или начните выпуск заново."
  }
  $cleanupDone = [bool](Get-StageRecord 'cleanup')
  if ($script:State.worktree -and -not $cleanupDone -and -not (Test-Path -LiteralPath $script:State.worktree)) {
    throw "Чистая копия $($script:State.worktree) из файла состояния не найдена."
  }
}

# ---------------------------------------------------------------- уборка (используется и стадией 11, и при сбое пробного прогона)

function Remove-ReleaseWorktree {
  $wt = $script:State.worktree
  if (-not $wt) { Write-Info 'Чистая копия не создавалась, убирать нечего.'; return }
  $parent = Split-Path -Parent $root
  if ((Split-Path -Parent $wt) -ne $parent -or (Split-Path -Leaf $wt) -notlike 'multiStation-release-*') {
    throw "Отказ от удаления: $wt не похожа на копию, созданную этим скриптом."
  }
  $j = $script:State.junction
  if ($j -and (Test-Path -LiteralPath $j)) {
    $item = Get-Item -LiteralPath $j -Force
    if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
      # rmdir без /s удаляет только саму ссылку, содержимое web\node_modules основной папки не трогается.
      $r = Invoke-Native -Exe 'cmd.exe' -Arguments @('/c', 'rmdir', $j) -Capture
      if ($r.Code -ne 0 -or (Test-Path -LiteralPath $j)) { throw "Не удалось удалить ссылку $j. Удалите её вручную: cmd /c rmdir `"$j`"" }
      Write-Good "Ссылка удалена: $j"
    }
  }
  if (Test-Path -LiteralPath $wt) {
    $r = Invoke-Native -Exe 'git' -Arguments @('worktree', 'remove', '--force', $wt)
    if ($r.Code -ne 0) { throw "git worktree remove не удался. Удалите вручную: git worktree remove --force `"$wt`"" }
    Write-Good "Копия удалена: $wt"
  }
  Invoke-Native -Exe 'git' -Arguments @('worktree', 'prune') -Silent | Out-Null
}

# ---------------------------------------------------------------- стадии

try {

  Invoke-Stage -Number 1 -Name 'checks' -Title 'Проверки' -Body {
    $r = Invoke-Native -Exe 'git' -Arguments @('-c', 'core.quotepath=false', 'status', '--porcelain') -Capture
    if ($r.Code -ne 0) { throw 'git status не выполнился' }
    $dirty = @()
    foreach ($line in $r.Output) {
      if (-not $line -or $line.Length -lt 4) { continue }
      $code = $line.Substring(0, 2)
      $path = $line.Substring(3).Trim('"')
      if ($path.StartsWith($IgnoredPrefix)) { Write-Warning "Игнорируется: $line (site/ публикуется из зафиксированной версии)"; continue }
      if ($code -eq '??') {
        $ok = @($AllowedUntracked | Where-Object { if ($_.EndsWith('/')) { $path.StartsWith($_) } else { $path -eq $_ } }).Count -gt 0
        if ($ok) { Write-Info "Разрешено (неотслеживаемое): $path"; continue }
      }
      $dirty += $line
    }
    if ($dirty.Count -gt 0) {
      Fail-Check ("Рабочее дерево не чистое, зафиксируйте или уберите изменения:`n    " + ($dirty -join "`n    "))
    } else { Write-Good 'Рабочее дерево чистое.' }

    $branch = Get-GitValue @('rev-parse', '--abbrev-ref', 'HEAD')
    if ($branch -ne $ReleaseBranch) { Fail-Check "Текущая ветка $branch, а выпуск делается из $ReleaseBranch." } else { Write-Good "Ветка $branch." }
    $script:State.commit = Get-GitValue @('rev-parse', 'HEAD')
    Write-Info "Коммит выпуска: $($script:State.commit)"

    $cargoToml = Read-Utf8 (Join-Path $root 'Cargo.toml')
    $m = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([^"]+)"')
    $tomlVer = if ($m.Success) { $m.Groups[1].Value } else { '' }
    $m = [regex]::Match((Read-Utf8 (Join-Path $root 'Cargo.lock')), '(?m)^name = "dpp"\r?\nversion = "([^"]+)"')
    $lockVer = if ($m.Success) { $m.Groups[1].Value } else { '' }
    if ($tomlVer -ne $Version -or $lockVer -ne $Version) {
      Fail-Check "Версия не совпадает: -Version $Version, Cargo.toml $tomlVer, Cargo.lock $lockVer."
    } else { Write-Good "Версия $Version в Cargo.toml и Cargo.lock." }

    $url = Get-GitValue @('remote', 'get-url', $RemoteName)
    $um = [regex]::Match($url, 'github\.com[:/]+([^/]+)/([^/]+?)(\.git)?/?$')
    if (-not $um.Success) { throw "Не удалось понять репозиторий GitHub из адреса remote $RemoteName" }
    $script:State.repo = "$($um.Groups[1].Value)/$($um.Groups[2].Value)"
    Write-Info "Репозиторий GitHub: $($script:State.repo)"

    # Последний тег vX.Y.Z: и локальные, и на remote (локально тег может быть ещё не скачан).
    $tagNames = @((Invoke-Native -Exe 'git' -Arguments @('tag', '--list', 'v*') -Capture).Output | ForEach-Object { "$_".Trim() })
    $remoteTags = Invoke-Native -Exe 'git' -Arguments @('ls-remote', '--tags', $RemoteName) -Capture
    $onRemote = @()
    if ($remoteTags.Code -ne 0) {
      Fail-Check "Нет доступа к remote $RemoteName (git ls-remote, код $($remoteTags.Code)): теги там не проверены."
    } else {
      $onRemote = @($remoteTags.Output | ForEach-Object { if ("$_" -match 'refs/tags/([^\s^]+)$') { $Matches[1] } })
    }
    $last = $null
    foreach ($t in ($tagNames + $onRemote)) {
      if ($t -match '^v(\d+\.\d+\.\d+)$') { $v = [version]$Matches[1]; if (-not $last -or $v -gt $last) { $last = $v } }
    }
    if ($onRemote -contains $Tag) { Fail-Check "Тег $Tag уже есть на $RemoteName (версия уже выпускалась?)." }
    elseif ($tagNames -contains $Tag) { Fail-Check "Локальный тег $Tag уже есть, но не на ${RemoteName}: проверьте его (git show $Tag) и удалите, если он лишний." }
    if ($last -and -not ([version]$Version -gt $last)) {
      Fail-Check "Версия $Version не выше последнего тега v$last (локальные и $RemoteName)."
    } else { Write-Good "Последний тег (локальные и ${RemoteName}): $(if ($last) { "v$last" } else { 'нет' }), версия $Version выше." }

    if (Get-ChangelogSection (Join-Path $root 'CHANGELOG.md') $Version) { Write-Good "В CHANGELOG.md есть раздел $Version." }
    else { Fail-Check "В CHANGELOG.md нет раздела «## [$Version]» с текстом: из него берутся заметки к релизу." }

    # Только проверка существования: содержимое секретов скрипт не читает.
    $keyFile = if ($env:DPP_RELEASE_KEY) { $env:DPP_RELEASE_KEY } else { Join-Path $StateDir 'release.key' }
    if (Test-Path -LiteralPath $keyFile -PathType Leaf) { Write-Good "Ключ подписи релиза найден: $keyFile" } else { Fail-Check "Нет ключа подписи релиза: $keyFile" }
    $mirrors = Join-Path $StateDir 'mirrors.json'
    if (Test-Path -LiteralPath $mirrors -PathType Leaf) { Write-Good "Настройки зеркал найдены: $mirrors" } else { Fail-Check "Нет настроек зеркал: $mirrors" }

    if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Fail-Check 'Не найден gh (GitHub CLI).' }
    else {
      $gh = Invoke-Native -Exe 'gh' -Arguments @('auth', 'status') -Silent   # вывод не печатается: в нём сведения о токене
      if ($gh.Code -ne 0) { Fail-Check 'gh auth status не прошёл: выполните gh auth login.' } else { Write-Good 'gh: вход выполнен.' }
    }

    # build_installer.ps1 сохранён в UTF-8 без BOM: Windows PowerShell 5.1 читает его как ANSI и не может разобрать.
    # Установщик собирается Inno Setup (блок 28): build_installer.ps1 ищет ISCC так же.
    $isccFound = ($env:ISCC -and (Test-Path -LiteralPath $env:ISCC)) -or (Get-Command iscc.exe -ErrorAction SilentlyContinue) -or
      (@(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA 'Programs')) | Where-Object { $_ -and (Test-Path -LiteralPath (Join-Path $_ 'Inno Setup 6\ISCC.exe')) }).Count -gt 0
    if ($isccFound) { Write-Good 'Inno Setup (ISCC) найден.' } else { Fail-Check 'Не найден Inno Setup (ISCC.exe): winget install JRSoftware.InnoSetup или переменная ISCC.' }
    if (Get-Command pwsh -ErrorAction SilentlyContinue) { Write-Good 'pwsh найден: дочерние скрипты запускаются в PowerShell 7.' }
    else { Fail-Check 'Не найден pwsh (PowerShell 7): build_installer.ps1 без BOM не разбирается в Windows PowerShell 5.1.' }

    $unoff = @('Process', 'User', 'Machine') | Where-Object { [Environment]::GetEnvironmentVariable('DPP_ALLOW_UNOFFICIAL', $_) }
    if (@($unoff).Count -gt 0) { Fail-Check "В окружении задана DPP_ALLOW_UNOFFICIAL (уровень: $($unoff -join ', ')). Уберите её перед выпуском." }
    else { Write-Good 'DPP_ALLOW_UNOFFICIAL в окружении нет.' }
  }

  Invoke-Stage -Number 2 -Name 'worktree' -Title 'Чистая копия репозитория' -Body {
    if ($DryRun -and $SkipBuild) { Write-Dry "пропущено (-SkipBuild): копия не создаётся, используется $root"; return }
    $suffix = if ($DryRun) { "$Version-dryrun" } else { $Version }
    $wt = Join-Path (Split-Path -Parent $root) "multiStation-release-$suffix"
    if (Test-Path -LiteralPath $wt) { throw "Папка $wt уже существует. Удалите её (git worktree remove --force `"$wt`") или продолжите выпуск с -Resume." }
    $r = Invoke-Native -Exe 'git' -Arguments @('worktree', 'add', '--detach', $wt, $script:State.commit)
    if ($r.Code -ne 0) { throw 'git worktree add не удался' }
    $script:State.worktree = $wt
    Save-State
    Update-Context
    $nm = Join-Path $root 'web\node_modules'
    if (Test-Path -LiteralPath $nm) {
      $j = Join-Path $wt 'web\node_modules'
      New-Item -ItemType Junction -Path $j -Target $nm | Out-Null
      $script:State.junction = $j
      Save-State
      Write-Good "Ссылка на web\node_modules: $j"
    } else {
      Write-Warning "В основной папке нет web\node_modules: сборка в копии сама выполнит npm ci."
    }
    Write-Good "Копия на коммите $($script:State.commit): $wt"
  }

  # APK кладётся в dist копии ДО сборки: build_installer.ps1 сохраняет его и вносит в подписанный манифест.
  Invoke-Stage -Number 3 -Name 'apk' -Title 'APK для Android (до сборки, чтобы попал в манифест)' -Body {
    $apkName = "MultiStation-$Version-android.apk"
    $src = Join-Path $root "dist\$apkName"
    if (Test-Path -LiteralPath $src) {
      Write-Info "Найден $src ($([math]::Round((Get-Item -LiteralPath $src).Length / 1MB, 1)) МБ)"
      Test-ApkCertificate $src
      if (-not ($DryRun -and $SkipBuild)) {
        if (-not (Test-Path -LiteralPath $script:Dist)) { New-Item -ItemType Directory -Force -Path $script:Dist | Out-Null }
        Copy-Item -LiteralPath $src -Destination (Join-Path $script:Dist $apkName) -Force
        Write-Good "APK скопирован в $script:Dist"
      }
      $script:State.apk = $true
    } else {
      Write-Warning "APK не найден: $src. Релиз выйдет без Android-версии."
      Read-Confirmation -Prompt 'Продолжить выпуск без APK? Введите «да»' -Expected 'да'
      $script:State.apk = $false
    }
    Save-State
  }

  Invoke-Stage -Number 4 -Name 'build' -Title 'Сборка (scripts\build_installer.ps1 в чистой копии)' -Body {
    if ($DryRun -and $SkipBuild) { Write-Dry 'пропущено (-SkipBuild): сборка не запускается.'; return }
    $shell = Get-ChildShell
    $scriptPath = Join-Path $script:SrcRoot 'scripts\build_installer.ps1'
    Write-Info "Запуск: $shell -File $scriptPath"
    $r = Invoke-Native -Exe $shell -Arguments @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $scriptPath)
    if ($r.Code -ne 0) { throw "build_installer.ps1 завершился с кодом $($r.Code)" }
  }

  Invoke-Stage -Number 5 -Name 'manifest' -Title 'Проверка манифеста и подписей' -Body {
    $dist = $script:Dist
    $names = Get-ReleaseFileNames
    $missing = @($names | Where-Object { -not (Test-Path -LiteralPath (Join-Path $dist $_)) })
    if ($missing.Count -gt 0) { Fail-Check "В $dist нет файлов: $($missing -join ', ')" }

    $manPath = Join-Path $dist 'release-manifest.json'
    if (-not (Test-Path -LiteralPath $manPath)) { Fail-Check 'Манифест не найден, проверка пропущена.'; return }
    $manRaw = Read-Utf8 $manPath
    if ($manRaw -match 'Vadym') { Fail-Check 'В release-manifest.json есть строка Vadym (личные данные).' } else { Write-Good 'Строки Vadym в манифесте нет.' }
    $statusPath = Join-Path $dist 'release-status.json'
    if ((Test-Path -LiteralPath $statusPath) -and ((Read-Utf8 $statusPath) -match 'Vadym')) { Fail-Check 'В release-status.json есть строка Vadym.' }

    $man = $manRaw | ConvertFrom-Json
    if ($man.version -ne $Version) { Fail-Check "Манифест выпущен для версии $($man.version), а выпускается $Version." }
    else { Write-Good "Версия в манифесте: $($man.version)" }
    $assets = @($man.assets.PSObject.Properties)
    foreach ($a in $assets) {
      $f = Join-Path $dist $a.Name
      if (-not (Test-Path -LiteralPath $f)) { Fail-Check "Файл из манифеста отсутствует в dist: $($a.Name)"; continue }
      $h = Get-FileSha256 $f
      if ($h -ne ([string]$a.Value).ToLowerInvariant()) { Fail-Check "SHA-256 не совпадает с манифестом: $($a.Name) (файл $h, манифест $($a.Value))" }
      else { Write-Good "SHA-256 совпадает: $($a.Name)" }
    }
    $mustBeSigned = @('dpp-windows-x64.exe', "MultiStation-Setup-$Version.exe")
    if ($script:State.apk) { $mustBeSigned += "MultiStation-$Version-android.apk" }
    foreach ($n in $mustBeSigned) {
      if (-not ($assets | Where-Object { $_.Name -eq $n })) { Fail-Check "Файла $n нет в подписанном манифесте." }
    }

    foreach ($sig in @('release-manifest.sig.json', 'release-status.sig.json')) {
      $p = Join-Path $dist $sig
      if (-not (Test-Path -LiteralPath $p)) { continue }   # уже учтено в списке отсутствующих
      $s = (Read-Utf8 $p) | ConvertFrom-Json
      if (@($s.signatures | Where-Object { $_ }).Count -lt 1) { Fail-Check "В $sig нет подписей." } else { Write-Good "Подпись есть: $sig ($(@($s.signatures).Count) шт.)" }
    }
    if (Test-Path -LiteralPath $statusPath) {
      $st = (Read-Utf8 $statusPath) | ConvertFrom-Json
      if ($st.latest -ne $Version) { Fail-Check "В release-status.json последняя версия $($st.latest), а выпускается $Version." }
      else {
        $until = "$($st.valid_until)"
        if ($until -match '^\d+$') { $until = [DateTimeOffset]::FromUnixTimeSeconds([long]$until).LocalDateTime.ToString('yyyy-MM-dd') }
        Write-Good "Статус релизов: последняя версия $($st.latest), действует до $until"
      }
    }
  }

  $tagDone = [bool](Get-StageRecord 'tag')
  $ghDone = [bool](Get-StageRecord 'github')

  # Подтверждения не сохраняются в состоянии: при -Resume их снова спросят, если впереди необратимые шаги.
  Invoke-Stage -Number 6 -Name 'confirm1' -Title 'ОСТАНОВКА 1: проверьте файлы релиза' -NoState -Body {
    if ($tagDone -and $ghDone) { Write-Info 'Тег и релиз GitHub уже сделаны, подтверждение не нужно.'; return }
    $rows = foreach ($n in (Get-ReleaseFileNames)) {
      $f = Join-Path $script:Dist $n
      if (Test-Path -LiteralPath $f) {
        [pscustomobject]@{ 'Файл' = $n; 'МБ' = [math]::Round((Get-Item -LiteralPath $f).Length / 1MB, 2); 'SHA-256' = Get-FileSha256 $f }
      } else {
        [pscustomobject]@{ 'Файл' = $n; 'МБ' = '-'; 'SHA-256' = 'НЕТ ФАЙЛА' }
      }
    }
    $rows | Format-Table -AutoSize | Out-String -Width 220 | Write-Host
    Write-Info "Дальше: тег $Tag, push в $RemoteName, релиз на GitHub ($($script:State.repo)). Это необратимо."
    Read-Confirmation -Prompt "Введите номер версии ($Version), чтобы опубликовать" -Expected $Version
  }

  Invoke-Stage -Number 7 -Name 'tag' -Title "Тег $Tag и push в $RemoteName" -Irreversible -Body {
    if ($DryRun) {
      Write-Dry "git tag $Tag $($script:State.commit)"
      Write-Dry "git push $RemoteName $ReleaseBranch --tags"
      return
    }
    $local = Invoke-Native -Exe 'git' -Arguments @('rev-parse', '-q', '--verify', "refs/tags/$Tag^{commit}") -Capture
    if ($local.Code -eq 0) {
      $at = (($local.Output | Select-Object -First 1) -as [string]).Trim()
      if ($at -ne $script:State.commit) { throw "Локальный тег $Tag уже есть и указывает на $at, а не на $($script:State.commit)." }
      Write-Info "Локальный тег $Tag уже стоит на нужном коммите."
    } else {
      $r = Invoke-Native -Exe 'git' -Arguments @('tag', $Tag, $script:State.commit)
      if ($r.Code -ne 0) { throw "git tag $Tag не удался" }
    }
    $master = Get-GitValue @('rev-parse', $ReleaseBranch)
    if ($master -ne $script:State.commit) { throw "Ветка $ReleaseBranch ($master) ушла с коммита выпуска ($($script:State.commit))." }
    $r = Invoke-Native -Exe 'git' -Arguments @('push', $RemoteName, $ReleaseBranch, '--tags')
    if ($r.Code -ne 0) { throw "git push $RemoteName $ReleaseBranch --tags не удался (тег создан локально; после исправления запустите -Resume)" }
  }

  Invoke-Stage -Number 8 -Name 'github' -Title 'Релиз на GitHub' -Irreversible -Body {
    $repo = $script:State.repo
    $notes = Get-ChangelogSection (Join-Path $script:SrcRoot 'CHANGELOG.md') $Version
    if (-not $notes) { throw "В CHANGELOG.md копии нет раздела $Version" }
    $files = @(Get-ReleaseFileNames | ForEach-Object { Join-Path $script:Dist $_ })
    if ($DryRun) {
      Write-Dry "gh release create $Tag --repo $repo --title `"MultiStation $Version`" --notes-file <раздел $Version из CHANGELOG.md> --latest --verify-tag"
      foreach ($f in $files) { Write-Dry "    $f" }
      Write-Dry 'Заметки к релизу (начало):'
      ($notes -split "`n") | Select-Object -First 6 | ForEach-Object { Write-Dry "    $_" }
      return
    }
    $notesFile = Join-Path $env:TEMP "dpp-release-notes-$Version-$([guid]::NewGuid().ToString('N')).md"
    Write-Utf8 $notesFile $notes
    try {
      $view = Invoke-Native -Exe 'gh' -Arguments @('release', 'view', $Tag, '--repo', $repo) -Silent
      if ($view.Code -eq 0) {
        Write-Warning "Релиз $Tag уже есть на GitHub, но стадия не отмечена выполненной (прошлый запуск прервался)."
        Read-Confirmation -Prompt 'Догрузить файлы в существующий релиз с заменой (gh release upload --clobber)? Введите «да»' -Expected 'да'
        $r = Invoke-Native -Exe 'gh' -Arguments (@('release', 'upload', $Tag) + $files + @('--repo', $repo, '--clobber'))
        if ($r.Code -ne 0) { throw 'gh release upload не удался' }
      } else {
        $ghArgs = @('release', 'create', $Tag, '--repo', $repo, '--title', "MultiStation $Version", '--notes-file', $notesFile, '--latest', '--verify-tag') + $files
        $r = Invoke-Native -Exe 'gh' -Arguments $ghArgs
        if ($r.Code -ne 0) { throw 'gh release create не удался' }
      }
    } finally {
      Remove-Item -LiteralPath $notesFile -Force -ErrorAction SilentlyContinue
    }
    Write-Good "https://github.com/$repo/releases/tag/$Tag"
  }

  Invoke-Stage -Number 9 -Name 'mirrors' -Title 'ОСТАНОВКА 2 и зеркала (scripts\publish_mirrors.ps1 из копии)' -Irreversible -Body {
    $scriptPath = Join-Path $script:SrcRoot 'scripts\publish_mirrors.ps1'
    Write-Info 'Дальше: Codeberg, Cloudflare, страница скачивания и остальные площадки из mirrors.json. Старые файлы там заменяются.'
    Read-Confirmation -Prompt 'Публиковать на зеркала? Введите «да»' -Expected 'да'
    if ($DryRun) { Write-Dry "$(Get-ChildShell) -NoProfile -ExecutionPolicy Bypass -File $scriptPath"; return }
    $r = Invoke-Native -Exe (Get-ChildShell) -Arguments @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $scriptPath)
    if ($r.Code -ne 0) { throw "publish_mirrors.ps1 завершился с кодом $($r.Code). Разберитесь с ошибкой; повтор: запустите его вручную из $($script:SrcRoot), затем -Resume." }
  }

  Invoke-Stage -Number 10 -Name 'verify' -Title 'Проверка: манифест с GitHub совпадает с локальным' -Body {
    $repo = $script:State.repo
    $urls = @(
      "https://github.com/$repo/releases/download/$Tag/release-manifest.json",
      "https://github.com/$repo/releases/latest/download/release-manifest.json"
    )
    if ($DryRun) { foreach ($u in $urls) { Write-Dry "скачать $u и сравнить SHA-256 с $(Join-Path $script:Dist 'release-manifest.json')" }; return }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $local = Get-FileSha256 (Join-Path $script:Dist 'release-manifest.json')
    foreach ($u in $urls) {
      $ok = $false
      for ($try = 1; $try -le 3 -and -not $ok; $try++) {
        $tmp = Join-Path $env:TEMP "dpp-release-verify-$([guid]::NewGuid().ToString('N'))"
        try {
          Invoke-WebRequest -Uri $u -OutFile $tmp -UseBasicParsing -MaximumRedirection 5
          $ok = (Get-FileSha256 $tmp) -eq $local
        } catch { $ok = $false }
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        if (-not $ok -and $try -lt 3) { Write-Info "Пока не совпадает ($u), повтор через 15 с"; Start-Sleep -Seconds 15 }
      }
      if (-not $ok) { throw "С GitHub отдаётся другой или недоступный release-manifest.json: $u" }
      Write-Good "Совпадает: $u"
    }
  }

  Invoke-Stage -Number 11 -Name 'cleanup' -Title 'Уборка' -Body {
    Remove-ReleaseWorktree
    $script:State.finished = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    Save-State
  }

} catch {
  Write-Host ''
  Write-Host "ОШИБКА: $($_.Exception.Message)" -ForegroundColor Red
  if ($DryRun) {
    # Пробный прогон за собой убирает: копия создавалась только для него.
    try { Remove-ReleaseWorktree } catch { Write-Warning "Уборка пробной копии не удалась: $($_.Exception.Message)" }
  } else {
    Write-Host "Выпуск остановлен. Состояние: $StateFile. После исправления: scripts\release.ps1 -Resume" -ForegroundColor Yellow
    if ($script:State.worktree) { Write-Host "Чистая копия оставлена для продолжения: $($script:State.worktree)" -ForegroundColor Yellow }
  }
  exit 1
}

Write-Host ''
if ($script:SoftFailures.Count -gt 0) {
  Write-Host "ПРОБНЫЙ ПРОГОН: боевой выпуск остановился бы на $($script:SoftFailures.Count) проверках:" -ForegroundColor Yellow
  foreach ($f in $script:SoftFailures) { Write-Host "  - $f" -ForegroundColor Yellow }
  exit 2
}
if ($DryRun) { Write-Host "Пробный прогон $Version завершён: все проверки пройдены, ничего не опубликовано." -ForegroundColor Green }
else { Write-Host "Выпуск $Version завершён." -ForegroundColor Green }
exit 0
