@echo off
setlocal
set "DEST=%LOCALAPPDATA%\MultiStation"
taskkill /IM dpp.exe /F >nul 2>&1
timeout /t 1 /nobreak >nul
powershell -NoProfile -ExecutionPolicy Bypass -Command "Remove-Item -Force -ErrorAction SilentlyContinue ([Environment]::GetFolderPath('Desktop') + '\MultiStation.lnk'); Remove-Item -Recurse -Force -ErrorAction SilentlyContinue ([Environment]::GetFolderPath('Programs') + '\MultiStation')"
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MultiStation" /f >nul 2>&1
if exist "%DEST%\data" (
  echo User data is kept in %DEST%\data
)
del /F /Q "%DEST%\dpp.exe" 2>nul
del /F /Q "%DEST%\uninstall.cmd" 2>nul
echo MultiStation uninstalled
endlocal
