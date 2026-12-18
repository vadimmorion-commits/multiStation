# Журнал изменений

Формат: [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/),
версии — [SemVer](https://semver.org/lang/ru/).

## [0.2.0] — 2026-12-18

### Добавлено
- Обновление приложения из интерфейса: «Настройки → О программе →
  Проверить обновления / Обновить» (`GET /api/update/check`,
  `POST /api/update/apply`). Скачивает новый бинарник с GitHub Releases,
  проверяет SHA-256, подменяет файл и перезапускает приложение.
- Версия узла в `GET /api/status` (`node.version`).
- Сборщик инсталлятора `scripts/build_installer.ps1` (ZIP с `install.cmd`:
  установка в `%LOCALAPPDATA%\MultiStation`, ярлыки, запись в «Установка и
  удаление программ», `uninstall.cmd`) и release-workflow
  `.github/workflows/release.yml`.
- Выбор разрешённых технологий связи в расширенных настройках сети
  (`GET/POST /api/transport/settings`): можно оставить только локальную сеть.

## [0.1.0] — 2026-12-18

### Добавлено
- Архитектурная основа для будущих внешних модулей (`src/integrations.rs`):
  флаги `ads` / `analytics` / `ai` (по умолчанию выключены), интерфейс
  `AdProvider`, таблицы `accounts`, `groups`, `entitlements`, роуты
  `/api/integrations` и `/api/entitlements`.
- Документация: `CONTRIBUTING.md`, `SECURITY.md`, ADR в `docs/architecture/`.
- CI-проверки: `.github/workflows/ci.yml`.
- Профиль `release` со `strip`, LTO, `opt-level = "s"` — бинарник уменьшен
  примерно вдвое.
