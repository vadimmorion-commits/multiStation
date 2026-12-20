# Встраивает icons\multistation.ico в готовый exe как основную иконку (через WinAPI UpdateResource).
# Запуск: powershell -ExecutionPolicy Bypass -File scripts/embed_icon.ps1 -Exe target\release\dpp.exe
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [string]$Ico = ""
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Ico) { $Ico = Join-Path $root 'icons\multistation.ico' }
if (-not [System.IO.Path]::IsPathRooted($Exe)) { $Exe = Join-Path $root $Exe }
$Exe = [System.IO.Path]::GetFullPath($Exe)
if (-not (Test-Path $Exe)) { throw "exe not found: $Exe" }
if (-not (Test-Path $Ico)) { throw "ico not found: $Ico (run scripts/make_ico.ps1)" }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class IconRes {
  [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  static extern IntPtr BeginUpdateResource(string fileName, bool deleteExisting);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int size);
  [DllImport("kernel32.dll", SetLastError = true)]
  static extern bool EndUpdateResource(IntPtr h, bool discard);

  public static void Embed(string exe, byte[] ico) {
    int count = BitConverter.ToUInt16(ico, 4);
    var images = new List<byte[]>();
    var grp = new List<byte>();
    grp.AddRange(BitConverter.GetBytes((ushort)0));
    grp.AddRange(BitConverter.GetBytes((ushort)1));
    grp.AddRange(BitConverter.GetBytes((ushort)count));
    for (int i = 0; i < count; i++) {
      int e = 6 + 16 * i;
      int size = BitConverter.ToInt32(ico, e + 8);
      int off = BitConverter.ToInt32(ico, e + 12);
      var img = new byte[size];
      Array.Copy(ico, off, img, 0, size);
      images.Add(img);
      grp.AddRange(new byte[] { ico[e], ico[e+1], ico[e+2], ico[e+3], ico[e+4], ico[e+5], ico[e+6], ico[e+7] });
      grp.AddRange(BitConverter.GetBytes((uint)size));   // dwBytesInRes — 4 байта (иначе запись группы сломана и Windows показывает значок по умолчанию)
      grp.AddRange(BitConverter.GetBytes((ushort)(i + 1)));
    }
    IntPtr h = BeginUpdateResource(exe, false);
    if (h == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    try {
      for (int i = 0; i < images.Count; i++) {
        if (!UpdateResource(h, (IntPtr)3, (IntPtr)(i + 1), 1033, images[i], images[i].Length))
          throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
      }
      var g = grp.ToArray();
      if (!UpdateResource(h, (IntPtr)14, (IntPtr)1, 1033, g, g.Length))
        throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    } catch {
      EndUpdateResource(h, true);
      throw;
    }
    if (!EndUpdateResource(h, false)) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
  }
}
'@

$icoBytes = [System.IO.File]::ReadAllBytes($Ico)
[IconRes]::Embed($Exe, $icoBytes)
Write-Host "Icon embedded: $Exe"
