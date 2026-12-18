@echo off
chcp 65001 >nul
cd /d "%~dp0"
if not exist "target\release\dpp.exe" (
  echo Сборка dpp.exe...
  cargo build --release --offline
  if errorlevel 1 (
    echo Сборка не удалась.
    pause
    exit /b 1
  )
)
echo Запуск DPP. Не закрывайте это окно, пока пользуетесь приложением.
target\release\dpp.exe ui --data-dir data
if errorlevel 1 pause
