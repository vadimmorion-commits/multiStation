# Рисует значок программы: icons/multistation.ico, favicon.ico, favicon.svg, icon-256.png и PNG для Android.
# Тёмная плитка с голубым кантом. Векторные значки Android (res/drawable) и BrandMark в вебе повторяют этот рисунок.
# Запуск: powershell -ExecutionPolicy Bypass -File scripts/make_ico.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Add-Type -AssemblyName System.Drawing

$dark = [System.Drawing.ColorTranslator]::FromHtml('#0F172A')
$blue = [System.Drawing.ColorTranslator]::FromHtml('#38BDF8')
$white = [System.Drawing.Color]::White

function New-IconPng([int]$size, [bool]$circle = $false) {
  $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = 'AntiAlias'
  $g.PixelOffsetMode = 'HighQuality'
  $g.ScaleTransform([single]($size / 64.0), [single]($size / 64.0))
  # В мелких размерах линии толще, центральная точка убрана.
  $small = $size -le 24

  $path = New-Object System.Drawing.Drawing2D.GraphicsPath
  if ($circle) {
    $path.AddEllipse(0, 0, 64, 64)
  } else {
    $d = 28
    $path.AddArc(0, 0, $d, $d, 180, 90)
    $path.AddArc(64 - $d, 0, $d, $d, 270, 90)
    $path.AddArc(64 - $d, 64 - $d, $d, $d, 0, 90)
    $path.AddArc(0, 64 - $d, $d, $d, 90, 90)
    $path.CloseFigure()
  }
  $g.FillPath((New-Object System.Drawing.SolidBrush($dark)), $path)
  # Кант: внутренняя половина обводки двойной ширины.
  $rim = if ($small) { 5 } else { 4 }
  $g.SetClip($path)
  $g.DrawPath((New-Object System.Drawing.Pen($blue, [single](2 * $rim))), $path)
  $g.ResetClip()

  $k = if ($circle) { 0.76 } else { 0.84 }
  $g.TranslateTransform(32, 32)
  $g.ScaleTransform($k, $k)
  $g.TranslateTransform(-32, -32)

  $pen = New-Object System.Drawing.Pen($blue, [single]$(if ($small) { 6.5 } else { 5 }))
  $pen.LineJoin = 'Round'
  $pts = [System.Drawing.PointF[]]@(
    (New-Object System.Drawing.PointF(32, 13)),
    (New-Object System.Drawing.PointF(52, 48)),
    (New-Object System.Drawing.PointF(12, 48))
  )
  $g.DrawPolygon($pen, $pts)
  $r = if ($small) { 9.5 } else { 8.5 }
  $nodeBrush = New-Object System.Drawing.SolidBrush($white)
  foreach ($p in $pts) {
    $g.FillEllipse($nodeBrush, [single]($p.X - $r), [single]($p.Y - $r), [single](2 * $r), [single](2 * $r))
  }
  if (-not $small) {
    $g.FillEllipse((New-Object System.Drawing.SolidBrush($blue)), [single]25, [single]29.5, [single]14, [single]14)
  }

  $g.Dispose()
  $ms = New-Object System.IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  return , $ms.ToArray()
}

$sizes = @(16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256)
$pngs = foreach ($s in $sizes) { , (New-IconPng $s) }
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
  $dim = [byte]($sizes[$i] % 256)
  $bw.Write($dim); $bw.Write($dim); $bw.Write([byte]0); $bw.Write([byte]0)
  $bw.Write([uint16]1); $bw.Write([uint16]32)
  $bw.Write([uint32]$pngs[$i].Length)
  $bw.Write([uint32]$offset)
  $offset += $pngs[$i].Length
}
foreach ($png in $pngs) { $bw.Write([byte[]]$png) }
$bw.Flush()
$ico = $ms.ToArray()
[System.IO.File]::WriteAllBytes((Join-Path $root 'icons\multistation.ico'), $ico)
[System.IO.File]::WriteAllBytes((Join-Path $root 'web\public\favicon.ico'), $ico)
[System.IO.File]::WriteAllBytes((Join-Path $root 'web\public\icon-256.png'), (New-IconPng 256))

$svg = @'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect x="2" y="2" width="60" height="60" rx="12" fill="#0F172A" stroke="#38BDF8" stroke-width="4"/>
  <g transform="translate(5.12 5.12) scale(.84)">
    <path d="M32 13L52 48H12Z" fill="none" stroke="#38BDF8" stroke-width="5" stroke-linejoin="round"/>
    <circle cx="32" cy="13" r="8.5" fill="#fff"/>
    <circle cx="52" cy="48" r="8.5" fill="#fff"/>
    <circle cx="12" cy="48" r="8.5" fill="#fff"/>
    <circle cx="32" cy="36.5" r="7" fill="#38BDF8"/>
  </g>
</svg>
'@
[System.IO.File]::WriteAllText((Join-Path $root 'web\public\favicon.svg'), $svg)

$densities = @{ mdpi = 48; hdpi = 72; xhdpi = 96; xxhdpi = 144; xxxhdpi = 192 }
foreach ($d in $densities.Keys) {
  $dir = Join-Path $root "android\app\src\main\res\mipmap-$d"
  [System.IO.File]::WriteAllBytes((Join-Path $dir 'ic_launcher.png'), (New-IconPng $densities[$d]))
  [System.IO.File]::WriteAllBytes((Join-Path $dir 'ic_launcher_round.png'), (New-IconPng $densities[$d] $true))
}
Write-Host "Значки обновлены ($($ico.Length) байт в .ico)"
