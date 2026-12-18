# Журнал изменений

Формат: [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/),
версии — [SemVer](https://semver.org/lang/ru/).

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
