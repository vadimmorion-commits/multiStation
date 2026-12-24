# Отчёт А4 — скриншоты Android

Дата: 2026-12-23. План: `docs/plans/mlai-work-pool-plan-2026-12-23.md` (Блок 4), источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А4).

Сборка: `dist/MultiStation-0.2.9-android.apk` (debug, 60 287 631 байт, 13:29), установлен на эмулятор `dpp_test`
(Android 16, API 36, x86_64). `/api/platform` → `os:"android"`, `version:"0.2.9"`.

## Как снято

- Эмулятор переключён на `adb shell wm size 1080x2400` и `wm density 411` → WebView-вьюпорт 421×700 CSS px,
  `devicePixelRatio` 2.56875. После съёмки размеры возвращены (`wm size reset`, `wm density reset`), приложение
  остановлено, настройки UI возвращены в `ru` / `dark-obsidian`.
- CDP: `adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>`; снимок — `Page.captureScreenshot`
  (1082×1799), уменьшение LANCZOS до ширины 420 px → 420×698. Скрипты: `target/tmp/android-e2e/a4/cdp.cjs`
  (минимальный CDP-клиент через встроенный WebSocket Node 24), `capture.cjs` (язык, тема, навигация, снимок),
  `resize.py` (PIL).
- Язык и тема — через `localStorage["multistation_dpp_settings_v1"]` (`lang: ru|en`, `theme: dark-obsidian|light-meadow`)
  и `location.reload()`. Для каждого из 4 экранов подтверждено `data-theme` и `lang` документа, а также
  `document.documentElement.scrollWidth == innerWidth == 421` (горизонтальной прокрутки нет).
- Данные — те же, что в отчёте `android-report-i.md`: сеть «A3 base» (узел-владелец, устройств 1), чат
  «A3 base chat» (3 сообщения `base message 1..3`, реакция 👍), видео `a3_test` (7.5 МБ) в MediaStore.

## Файлы (16 шт., все 420×698 PNG)

Путь: `docs/ui/screenshots/<язык>/<тема>/android/<экран>.png`.

| Экран | Что показано |
|---|---|
| `network-family.png` | «Сеть и каналы» → вкладка «Семья и устройства» (Family & devices): карточка семьи «A3 base» (владелец, устройств 1), «Пригласить устройство» с кодом `dpp://invite/…`, предупреждение о работе кода в одной сети. |
| `chats-message-menu.png` | «Чаты и звонки» (Chats & Calls): чат «A3 base chat», открыто меню сообщения (`chat-msg-menu-btn`): реакции, «Ответить», «Копировать», «В избранное», «В заметки», «Закрепить», «Изменить», «Удалить…» (Delete…). |
| `my-pc.png` | «Положение и мой ПК» (Location & My PC) → вкладка «Мой ПК» (My PC): «Состояние компьютера» — «Питание: неизвестно», «Применено твиков: 0 · снимков диска: 0 · изменения системы доступны только в Windows» (спокойное состояние на Android), ниже «Диск: большие файлы…», «Драйверы». |
| `media.png` | «Медиа» (Media) → «Локальный медиасервер», вкладка «Видео», «Без папки 1», карточка `a3_test` (7.5 МБ) из MediaStore. |

Комбинации: `ru` и `en` × `dark-obsidian` (тёмная) и `light-meadow` (светлая). Размеры файлов — 63…145 КБ.

## Наблюдения

- На всех экранах виден баннер «Неофициальная сборка: подлинность не подтверждена подписью.» (Unofficial build…) —
  особенность debug-сборки; на релизной подписанной сборке его нет.
- На экране «Мой ПК» прокрутка на 55 px к блоку «Состояние компьютера»; на 420 px `h2` заголовок «Положение и
  мой ПК» длиннее ширины и переносится — прокрутки по горизонтали нет.
- Вкладки «Сеть и каналы» (4 шт.) прокручиваются внутри своей полосы; на ширине 420 px видна часть «Чёрный список» —
  это внутренний скролл, не overflow страницы.

## Находка вне блока

- `android/app/build.gradle.kts:7` — `val dppVersion = "0.2.4"` захардкожена и не берётся из `Cargo.toml`.
  Установленный APK 0.2.9 (`/api/platform` → `version:"0.2.9"`) в `dumpsys package` имеет `versionName=0.2.4`.
  Для блока 5 (`scripts/verify_android_apk.sh`: `versionName` = версия `Cargo.toml` 0.2.9) это даст расхождение —
  нужно брать версию из `Cargo.toml` (как `scripts/build_android_apk.sh:48`). Не исправлялось (блок 4 — только скриншоты).
