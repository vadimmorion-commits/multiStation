# План по пулу работы MLAI (2026-12-23)

Источник: `docs/plans/mlai-work-pool-2026-12-23.md`.
Зона блока А: `android/`, `src/android.rs`, `src/media_bridge.rs`, `scripts/build_android_*`, новые `scripts/verify_android_*`.
Отчёты: А1–А6 — `docs/plans/android-report-g.md` … `android-report-l.md` (буквы a–f заняты прошлой волной);
Б1–Б4 — один файл `docs/plans/independent-review-2026-12-23.md`.
Коммит — только свои файлы явным `git add <пути>`, без push/stash/reset. Для cargo — отдельный `CARGO_TARGET_DIR` вне репозитория.

## Блок А. Android

### Блок 1 — А1. WebView: файлы, диалоги, разрешения, загрузки (срочно) → `android-report-g.md`  ✅
- [x] `WebChromeClient`: `onShowFileChooser` (один и несколько файлов, `accept`, `ValueCallback<Array<Uri>>`).
- [x] `WebChromeClient`: `onJsAlert` / `onJsConfirm` / `onJsPrompt` — системные диалоги.
- [x] `WebChromeClient`: `onPermissionRequest` (микрофон и камера, запрос разрешения Android при первом
      использовании, ответ по результату; разрешения в манифесте — только с реальной функцией).
- [x] `setDownloadListener`: сохранение в «Загрузки» (MediaStore), имя из `Content-Disposition`, уведомление о
      прогрессе; проверить `blob:` и `data:`.
- [x] Проверка на эмуляторе: загрузить файл на вкладке «Файлы», скачать файл контакта, «обновление из файла».

### Блок 2 — А2. Сканер QR приглашения в семью → `android-report-h.md` (выполнен; проверено на эмуляторе 2026-12-23) ✅
- [x] Принимать `dpp://invite/…` и голый код приглашения семьи (формат `src/sync.rs`: `build_invite`, `join_network`).
      Сделано в `QrScannerActivity.kt` (`handleText`, `parseInvite`); срок действия проверяется по `expires_at`.
- [x] Передать код в веб: `MainActivity.kt` — мост `__dppScanner.scan()/scanInvite()`, событие `dpp:scan` +
      `__dppOnScan` + `__dppLastScan`, deep link `dpp://invite/…`; для приглашения открывается «Сеть и каналы» и
      заполняется `[data-testid="family-join"] input`. Контракт — в `android-report-h.md`. Веб-часть сделана:
      `web/src/components/FamilyPanel.tsx` — кнопка «Сканировать QR-код» (`data-testid="family-scan"`, только при
      `__dppScanner.scanInvite`), подписка на `dpp:scan`, `__dppOnScan`, разбор `__dppLastScan` при монтировании.
- [x] Проверить сканирование QR версии 16–19 с экрана ПК (1280×720 и 390×844), а также сценарии на эмуляторе.
      QR v16–19 декодированы ZXing 3.6.0: 8/8 (1280×720 и 390×844, текст совпадает побайтно); реальная камера
      на headless-эмуляторе не проверяема (чёрный кадр). На эмуляторе (APK 45 415 711 байт, 12:40): ручной ввод
      приглашения 135, 444 (deep link) и 615 символов (v19) → поле «Присоединиться» заполнено, событие `dpp:scan`;
      просроченный и битый код отклонены; `dppc2.…` принят в `scan()` и отклонён в `scanInvite()`; в
      `MainActivity.kt` (`inviteFillJs`) добавлен запасной поиск поля для старой встроенной UI и ожидание до 15 с.
      Подробности — `android-report-h.md`.
- [x] Веб-кнопка и повторная проверка на пересобранном APK (второй заход 2026-12-23): `web` — `npm run lint` и
      `npm run build` ок; `build_android_lib.sh all` ок; `build_android_apk.sh --debug --skip-native` BUILD SUCCESSFUL
      (`dist/MultiStation-0.2.9-android.apk`, 60 287 631 байт, 13:29). Эмулятор: кнопка «Сканировать QR-код» в
      «Сеть и каналы» открывает сканер в режиме приглашения; код 244 симв. → «Приглашение в семью распознано» →
      «Готово» → поле «Присоединиться» = код (len 244, в фокусе, `__dppOnScan` — function). Сканер из
      `SettingsActivity` (кнопка «Настройки» → «ОТКРЫТЬ СКАНЕР QR-КОДА» → «Готово») — подпись «Распознано
      приглашение в семью (скопировано в буфер)». Подробности — `android-report-h.md`.

### Блок 3 — А3. Проверка новых серверных функций на телефоне → `android-report-i.md` (выполнен; проверено на эмуляторе 2026-12-23) ✅
- [x] Обновление поверх 0.2.9 с существующей базой: перепроигрывание событий чатов, миграции `chat_prefs`,
      `notifications.silent`, `org_*`; `media_bridge` с новыми колонками. Проверено: 74 → 89 таблиц (+15),
      `chat_replay_v1` и `organizer.builtin_profiles_seeded` записаны, чат с 3 сообщениями, реакцией и
      непрочитанным 0 цел; фото и видео (> 5 МБ) из MediaStore видны в `/api/photos/*` и `/api/media/local`
      (`mtime`, `content://…`). Подробности — `android-report-i.md`.
- [x] Фоновая синхронизация, foreground-сервис, батарея и Doze. `DppService` — foreground (`specialUse`,
      0x40000000); в deep Doze сервис и локальный API живы (200 за 0,019 с). Синхронизация со вторым узлом не
      проверялась. Найден дефект: при включении экономии энергии `/api/platform` отдаёт `percent:-1`
      (`DppService.kt:106-112`).
- [x] `GET /api/syshelp/status` и `/api/autostart` — 200 с `supported:false` / `is_windows:false`; POST
      `/api/autostart` → 400 `autostart is not supported on this system`.
- [x] Упорядочивание на Android выключено и отвечает спокойно. Описать, что ломается. Факт: не выключено —
      `/api/organizer/*` работает, профиль с `/sdcard/...` строит план (2 файла); в UI кнопка не скрыта.
      Описание ограничений и рисков — в `android-report-i.md`.

### Блок 4 — А4. Скриншоты Android → `android-report-j.md` (выполнен; снято на эмуляторе 2026-12-23) ✅
- [x] `docs/ui/screenshots/<язык>/<тема>/android/<экран>.png`, 420 px, светлая и тёмная темы, RU и EN:
      «Сеть» (семья), «Чаты» (меню сообщения, удаление), «Мой ПК» (только Windows), «Медиа». Снято 16 файлов
      (4 экрана × RU/EN × `dark-obsidian`/`light-meadow`) по 420×698 с WebView эмулятора через CDP; горизонтальной
      прокрутки нет. Подробности — `android-report-j.md`.

### Блок 5 — А5. Скрипт проверки APK → `android-report-k.md` (выполнен; проверено на эмуляторе 2026-12-23) ✅
- [x] `scripts/verify_android_apk.sh`: SHA-256 подписи `0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250`,
      `versionName` = версия из `Cargo.toml`, `minSdk` (26); `--allow-unofficial` для отладочной подписи;
      `Signing.kt` должен содержать тот же отпечаток.
- [x] `android/app/build.gradle.kts`: `dppVersion` читается из `Cargo.toml` (находка блока 4); APK пересобран
      (`build_android_apk.sh --debug`), `versionName=0.2.9`; на эмуляторе `os=android, version=0.2.9`.

### Блок 6 — А6. Клиент посредника из друзей и соседей (sqr если останется время) → `android-report-l.md`
- [x] `/api/peer/tunnel/contact/poll` и `/reply`, подпись ключом семьи контакта (`src/tunnel.rs`) — реализовано ранее,
  проверено на эмуляторе: контакт `friend`, `client:true` + `hub_contacts:true` → `connected_contact_hubs: 1`,
  запрос постороннего через посредника доставлен (HTTP 200), код Android содержит relay-адрес `/t/c-…`.
- [x] Foreground-сервис с долгим опросом, экономный по батарее — `DppService` в foreground, опрос идёт в фоне,
  при Doze и `low_power` запросы доходят; замечание: гейтинга опроса по `low_power`/`peer_allowed` в `src/tunnel.rs` нет.
- Подробности — `docs/plans/android-report-l.md`.

### Блок А7 — А7. Рекомендации по месту (блок 22 волны 5) → `android-report-m.md` (выполнен; проверено на эмуляторе 2026-12-23) ✅
- [x] `StorageAdvisor.kt`, `StorageAdvisorActivity.kt`: отчёт о занятом месте, давно не открытые приложения, дубликаты фото/видео/загрузок по SHA-256; только чтение, всё на телефоне.
- [x] Удаление — только системные окна: дубликаты через `MediaStore.createDeleteRequest` (Android 11+), приложения — через «Сведения о приложении»; кэш чужих приложений, «ускорители», «очистить всё» не делаются.
- [x] Перенос медиа на домашний узел и упорядочивание добавленных папок — на потом.
- [x] Вход: `SettingsActivity.kt`; манифест: `PACKAGE_USAGE_STATS`, `.StorageAdvisorActivity` (`exported=false`).

## Блок Б. Независимое ревью (только чтение) → `docs/plans/independent-review-2026-12-23.md`

### Блок 7 — Б1. Закоммиченное состояние (через `git show`/`git log`)
- [x] `f49cb85` и `dffb732`: `src/chat.rs`, `src/syshelp.rs`, `src/events.rs`, `src/sync.rs`, `src/contacts.rs`,
      `src/organizer/` — удаление у всех/`redacted`, роли (обход `require_adult`/`require_moderator`),
      откат «Моего ПК».
- Сделано 2026-12-23, код не менялся; отчёт — `docs/plans/independent-review-2026-12-23.md` (разделы «Коротко» и таблица).

### Блок 8 — Б2. Состязательная проверка
- [x] Журнал событий: повтор, подделка подписи, чужое устройство, переполнение размера.
- [x] Пути (`..`, UNC, ADS, junction) в организаторе.
- [x] Ограничитель запросов и чёрный список (`src/dos.rs`, `src/knocks.rs`).
- [x] Миграции БД с версии 0.2.9; при необходимости — отдельный тест `tests/mlai_review_*.rs`.
- Сделано 2026-12-23, код не менялся. Замечания — в локальном отчёте ревью (не публикуется, пока они не закрыты).
  Тест миграции с 0.2.9 не добавлялся (по плану — при необходимости; не запускался).

### Блок 9 — Б3. Сверка заявлений и кода
- [x] `CHANGELOG.md` («[Не выпущено]»), `docs/chat-api.md`, `docs/plans/known-limitations.md` против кода.
- Сделано 2026-12-23, код не менялся; отчёт — `docs/plans/independent-review-2026-12-23.md`. Найдено: в
  `docs/chat-api.md:48` неверные маршруты `/api/peer/pull|push` (в коде `/api/peer/sync/pull|push`).

### Блок 10 — Б4. После коммита волны 4 (ждёт сообщения оркестратора)
- [x] Упорядочивание: `src/organizer/apply.rs`, `io.rs`, `plan.rs`, `remap.rs`, `api.rs`, `SmartOrganizerModal.tsx`.
- [x] Сеть: `src/server.rs`, `src/api.rs` (`lan_firewall_command`), `src/dos.rs`, `src/knocks.rs`, `src/reach.rs`,
      `LanSetupAssistant.tsx`.
- Сделано 2026-12-23 (коммит волны 4 `4eaf5c9` уже в истории), код не менялся; отчёт —
  `docs/plans/independent-review-2026-12-23.md`. Не проверено: полный построчный разбор `apply.rs`/`plan.rs`/`io.rs`,
  мастера в браузере.

## Отчёт

### Блок 1 (А1) — готов, `docs/plans/android-report-g.md`
- `MainActivity.kt`: `onShowFileChooser` (один/несколько файлов, accept), `onJsAlert/Confirm/Prompt` (AlertDialog),
  `onPermissionRequest` (микрофон/камера, запрос разрешений, grant), `setDownloadListener` + `handleDownload`
  (data/blob/http, MediaStore, имена из `download`-атрибута, уведомления) + отладка WebView (CDP) в debug.
- `AndroidManifest.xml`: `RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS`, `WRITE_EXTERNAL_STORAGE` (≤28).
- Эмулятор `dpp_test` (debug APK 0.2.9): выбор файла в «Файлах», «обновление из файла», alert/confirm/prompt,
  getUserMedia (аудио/видео на тестовой странице localhost — ok; на странице узла — `NotAllowedError` из-за
  `permissions-policy` сервера), загрузки data/blob/http с правильными именами. Подробности — в отчёте.
- Находка вне зоны: `src/api.rs:385` `permissions-policy: camera=(), microphone=(), geolocation=()` блокирует
  микрофон/камеру в вебе; предложение вебу: `camera=(self), microphone=(self)`.
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

### Блок 2 (А2) — выполнен (проверено на эмуляторе 2026-12-23), `docs/plans/android-report-h.md`
- `QrScannerActivity.kt`: приём `dpp://invite/<base64url(json)>[.network_key]` и `dppc2.…`; проверка полей
  (`network_id`, `invite_secret`, `url`) и срока (`expires_at`); описание приглашения; результат с `EXTRA_KIND`;
  режим «только приглашение» (`EXTRA_MODE`); `reject` сбрасывает ранее принятый код.
- `MainActivity.kt`: мост `window.__dppScanner` (`scan()`, `scanInvite()`), `REQ_SCAN = 15`, `deliverScan` —
  `CustomEvent('dpp:scan')`, `__dppLastScan`, `__dppOnScan`; `inviteFillJs` открывает «Сеть и каналы» и заполняет
  `[data-testid="family-join"] input`; deep link `dpp://invite/…` (`handleDeepLink`, `onNewIntent`); `pendingScan` до
  `onPageFinished`; шаг прогресса вынесен в `PROGRESS_STEP`.
- `SettingsActivity.kt`: подпись и результат сканера учитывают вид кода; `AndroidManifest.xml`: intent-filter
  `VIEW/DEFAULT/BROWSABLE` для `dpp://invite`.
- Сборка второго захода: `build_android_lib.sh all` — ок (4m14s); `build_android_apk.sh --debug --skip-native` —
  BUILD SUCCESSFUL (1m17s); `dist/MultiStation-0.2.9-android.apk` — 60 287 631 байт, 13:29 (установлен на
  эмуляторе, размер 60 287 631).
- `web/src/components/FamilyPanel.tsx`: кнопка «Сканировать QR-код» (`data-testid="family-scan"`) в форме входа в
  семью, подписка на `dpp:scan`, `window.__dppOnScan`, разбор `window.__dppLastScan` при монтировании
  (`consumedScan` не даёт повторно применить тот же код при перемонтировании); `web/dist` пересобран и вшит в
  `libdpp.so`.
- Проверка на эмуляторе выполнена (сценарии в чек-боксах выше): QR v16–19 декодированы ZXing 3.6.0 — 8/8;
  реальная камера на headless-эмуляторе не проверена (чёрный кадр); кнопка «Сканировать QR-код» и сканер из
  `SettingsActivity` проверены на APK 13:29 (пп. 8–9 отчёта). Playwright-e2e веба для кнопки не запускались (в
  браузере кнопка скрыта).
- `MainActivity.kt` (`inviteFillJs`): запасной поиск поля ввода для старой встроенной UI (placeholder/aria-label
  `dpp://invite`, «Код приглашения», «Invite code») и ожидание до 15 с (было 6 с).
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

### Блок 4 (А4) — выполнен (снято на эмуляторе 2026-12-23), `docs/plans/android-report-j.md`
- 16 скриншотов: `docs/ui/screenshots/{ru,en}/{dark-obsidian,light-meadow}/android/{network-family,chats-message-menu,my-pc,media}.png`
  (420×698). Сняты с WebView debug-APK 0.2.9 на эмуляторе (Android 16, API 36): `wm size 1080x2400`, `wm density 411`
  (вьюпорт 421×700 CSS px, dpr 2.57), `Page.captureScreenshot` 1082×1799 → LANCZOS до 420 px; горизонтальной прокрутки нет.
- Данные блока 3: сеть «A3 base» (1 устройство), чат «A3 base chat» (3 сообщения), видео `a3_test` (7.5 МБ, MediaStore).
- Находка: `android/app/build.gradle.kts:7` — `dppVersion = "0.2.4"` захардкожена; APK 0.2.9 имеет `versionName=0.2.4`
  (`/api/platform` при этом `0.2.9`). Для блока 5 (`versionName` = версия `Cargo.toml`) версию нужно брать из `Cargo.toml`.
- Артефакты: `target/tmp/android-e2e/a4/{cdp.cjs,capture.cjs,resize.py}`; эмулятор остановлен, размеры экрана сброшены.
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

### Блок 5 (А5) — выполнен (проверено на эмуляторе 2026-12-23), `docs/plans/android-report-k.md`
- `scripts/verify_android_apk.sh` — проверяет отпечаток подписи SHA-256 (official `0ce4fd24…`), совпадение с
  `Signing.kt`, `versionName` = версия `Cargo.toml`, `minSdk=26`; `--allow-unofficial` превращает неофициальную
  (отладочную) подпись в предупреждение; без аргумента берёт `dist/MultiStation-<версия>-android.apk`.
- `android/app/build.gradle.kts:5` — `dppVersion` из `Cargo.toml` (регулярка `^version = "…"`), было `"0.2.4"`.
- Проверка: старый APK → exit 1 (`versionName '0.2.4'`, debug-подпись); после `bash scripts/build_android_apk.sh --debug`
  (BUILD SUCCESSFUL, новый `dist/MultiStation-0.2.9-android.apk` 35 486 085 байт) →
  `verify_android_apk.sh --allow-unofficial dist/MultiStation-0.2.9-android.apk` exit 0: `versionName: 0.2.9`,
  `minSdk: 26`, `warn` по debug-подписи. Строгий режим (без флага) → exit 1 только по подписи: нужен ключ владельца.
- Эмулятор `dpp_test` (Android 16, API 36): `adb install -r` — Success, процесс жив, `dumpsys package` →
  `versionName=0.2.9 versionCode=2 minSdk=26 targetSdk=36`; `GET /api/platform` (с токеном `ui-session.json`) →
  `os=android, version=0.2.9`, `GET /` → 200; `FATAL EXCEPTION` в logcat нет. Эмулятор остановлен (`adb emu kill`).
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

### Блок А7 — выполнен (проверено на эмуляторе 2026-12-23), `docs/plans/android-report-m.md`
- `StorageAdvisor.kt`: `buildReport` (StatFs, MediaStore Images/Video/Downloads, WhatsApp/Telegram по bucket, размер
  приложений через `StorageStatsManager` только при доступе «Статистика использования»), `findIdleApps` (порог 90 дней,
  до 10 приложений, по размеру), `findDuplicates` (группы по размеру → SHA-256, отменяемо).
- `StorageAdvisorActivity.kt`: три карточки — «Отчёт о занятом месте», «Давно не открытые приложения», «Дубликаты фото,
  видео и загрузок»; разрешения — только по кнопке; удаление дубликатов — только `MediaStore.createDeleteRequest`
  (Android 11+), на API < 30 кнопки нет; приложения — только «Открыть сведения о приложении».
- `SettingsActivity.kt` (кнопка входа), `AndroidManifest.xml` (`PACKAGE_USAGE_STATS`, активность `exported=false`).
- Проверка: эмулятор `dpp_test` (Android 16, API 36), debug-APK; отчёт, доступ к статистике, список давних приложений,
  переход в сведения, дубликаты, системный диалог ALLOW/DENY, запрос медиа-прав (отказ/ALLOW ALL). Подробности —
  в `docs/plans/android-report-m.md`. Не проверено: Android ≤10, частичный доступ, arm64-сборка.
- Скриншоты: `docs/ui/screenshots/ru/light-meadow/android/storage-advisor*.png`.
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

### Блок 6 (А6) — выполнен (проверено на эмуляторе 2026-12-23), `docs/plans/android-report-l.md`
- Эмулятор `dpp_test` (debug-APK 0.2.9, в `libdpp.so` есть `contact/poll` и `contact/reply`), ПК-стенд: `Hub-LAN`
  (3911/4011, `--advertise-url http://<LAN-IP хоста>:4011`) и `Stranger` (3920/4020).
- Android: сеть «A6 net», контакт с хабом `friend`, `client:true` + `hub_contacts:true` → `GET /api/tunnel`:
  `connected_contact_hubs: ["<id хаба>"]`; код Android: `["http://10.0.2.16:4000", "http://<LAN-IP хоста>:4011/t/c-<id>"]`;
  прямой адрес Android с хоста недоступен (curl `000`) — доставка шла через посредника.
- `Stranger` `POST /api/contacts/request` с кодом Android → HTTP 200 (~3–4 с), на Android контакт `Stranger net`,
  `guest`, `intro` совпадает (до фона, при выключенном экране, в deep Doze, в `low_power`).
- Фон/батарея: `DppService` foreground, процесс жив; `Wake Locks: size=0`, partial wakelock 673 мс, будильников нет,
  `FATAL EXCEPTION` нет; MulticastLock 100% замера (существующий `DppService`).
- Замечания (не исправлялось): нет гейтинга опроса по `low_power`/`peer_allowed` (`src/tunnel.rs`); `contacts::refresh`
  не обновляет адреса контакта; стенд с `10.0.2.2` давал 502 (адрес хаба недостижим с хоста).
- Код не менялся; изменения только в этом плане и отчёте, не закоммичены.
