# Рисует icons/multistation.ico (16..256 px) по мотивам web/public/favicon.svg.
# Запуск: powershell -ExecutionPolicy Bypass -File scripts/make_ico.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'icons\multistation.ico'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $out) | Out-Null

Add-Type -AssemblyName System.Drawing

function New-IconPng([int]$size) {
  $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.Clear([System.Drawing.Color]::Transparent)
  $s = [single]($size / 64.0)

  $path = New-Object System.Drawing.Drawing2D.GraphicsPath
  $r = [single](16 * $s)
  $w = [single]$size
  $path.AddArc([single]0, [single]0, $r, $r, 180, 90)
  $path.AddArc([single]($w - $r), [single]0, $r, $r, 270, 90)
  $path.AddArc([single]($w - $r), [single]($w - $r), $r, $r, 0, 90)
  $path.AddArc([single]0, [single]($w - $r), $r, $r, 90, 90)
  $path.CloseFigure()
  $bg = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 15, 23, 42))
  $g.FillPath($bg, $path)

  $penDash = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(72, 56, 189, 248), [single](2.5 * $s))
  $penDash.DashPattern = [single[]]@(1.6, 1.6)
  $g.DrawEllipse($penDash, [single](11 * $s), [single](11 * $s), [single](42 * $s), [single](42 * $s))

  $penTri = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(178, 56, 189, 248), [single](2.5 * $s))
  $penTri.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
  $pts = [System.Drawing.PointF[]]@(
    (New-Object System.Drawing.PointF([single](32 * $s), [single](16 * $s))),
    (New-Object System.Drawing.PointF([single](45 * $s), [single](40 * $s))),
    (New-Object System.Drawing.PointF([single](19 * $s), [single](40 * $s)))
  )
  $g.DrawPolygon($penTri, $pts)

  $cyan = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 56, 189, 248))
  $white = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 248, 250, 252))
  $g.FillEllipse($cyan, [single](25.5 * $s), [single](24.5 * $s), [single](13 * $s), [single](13 * $s))
  $g.FillEllipse($white, [single](28 * $s), [single](11 * $s), [single](8 * $s), [single](8 * $s))
  $g.FillEllipse($white, [single](42 * $s), [single](37 * $s), [single](8 * $s), [single](8 * $s))
  $g.FillEllipse($white, [single](14 * $s), [single](37 * $s), [single](8 * $s), [single](8 * $s))

  $g.Dispose()
  $ms = New-Object System.IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  $bytes = $ms.ToArray()
  $ms.Dispose()
  return $bytes
}

$sizes = @(256, 64, 48, 32, 16)
$pngs = New-Object System.Collections.ArrayList
foreach ($s in $sizes) {
  $bytes = [byte[]](New-IconPng $s)
  [void]$pngs.Add($bytes)
  Write-Host "  rendered ${s}px: $($bytes.Length) bytes"
}

$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
  $s = $sizes[$i]
  $png = [byte[]]$pngs[$i]
  $dim = if ($s -ge 256) { 0 } else { $s }
  $bw.Write([byte]$dim); $bw.Write([byte]$dim)
  $bw.Write([byte]0); $bw.Write([byte]0)
  $bw.Write([uint16]1); $bw.Write([uint16]32)
  $bw.Write([uint32]$png.Length)
  $bw.Write([uint32]$offset)
  $offset += $png.Length
}
foreach ($png in $pngs) { $bw.Write([byte[]]$png) }
$bw.Flush()
$all = $ms.ToArray()
[System.IO.File]::WriteAllBytes($out, $all)
Write-Host "ICO written: $out ($($all.Length) bytes)"
