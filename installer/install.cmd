@echo off
setlocal
set "SRC=%~dp0"
if not exist "%SRC%dpp.exe" (
  echo dpp.exe not found next to install.cmd
  pause
  exit /b 1
)
set "DEST=%LOCALAPPDATA%\MultiStation"
if not exist "%DEST%" mkdir "%DEST%"
taskkill /IM dpp.exe /F >nul 2>&1
copy /Y "%SRC%dpp.exe" "%DEST%\dpp.exe" >nul
if errorlevel 1 (
  echo Failed to copy dpp.exe
  pause
  exit /b 1
)
set "VER=0"
for /f "tokens=2" %%v in ('"%DEST%\dpp.exe" --version') do set "VER=%%v"

powershell -NoProfile -ExecutionPolicy Bypass -Command "$ws = New-Object -ComObject WScript.Shell; $lnk = $ws.CreateShortcut([Environment]::GetFolderPath('Desktop') + '\MultiStation.lnk'); $lnk.TargetPath = '%DEST%\dpp.exe'; $lnk.Arguments = 'ui'; $lnk.WorkingDirectory = '%DEST%'; $lnk.IconLocation = '%DEST%\dpp.exe,0'; $lnk.Description = 'MultiStation'; $lnk.Save(); $start = [Environment]::GetFolderPath('Programs') + '\MultiStation'; New-Item -ItemType Directory -Force -Path $start | Out-Null; $lnk2 = $ws.CreateShortcut($start + '\MultiStation.lnk'); $lnk2.TargetPath = '%DEST%\dpp.exe'; $lnk2.Arguments = 'ui'; $lnk2.WorkingDirectory = '%DEST%'; $lnk2.IconLocation = '%DEST%\dpp.exe,0'; $lnk2.Save()"

reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /v DisplayName /t REG_SZ /d "MultiStation" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /v DisplayVersion /t REG_SZ /d "%VER%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /v Publisher /t REG_SZ /d "MultiStation" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /v InstallLocation /t REG_SZ /d "%DEST%" /f >nul
reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /v UninstallString /t REG_SZ /d "\"%DEST%\uninstall.cmd\"" /f >nul

if exist "%SRC%release-manifest.json" copy /Y "%SRC%release-manifest.json" "%DEST%\release-manifest.json" >nul
if exist "%SRC%release-manifest.sig.json" copy /Y "%SRC%release-manifest.sig.json" "%DEST%\release-manifest.sig.json" >nul
copy /Y "%SRC%uninstall.cmd" "%DEST%\uninstall.cmd" >nul

echo MultiStation %VER% installed to %DEST%
start "" "%DEST%\dpp.exe" ui
endlocal
