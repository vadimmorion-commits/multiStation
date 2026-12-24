# Отчёт А3 — проверка новых серверных функций на телефоне

Дата: 2026-12-23. План: `docs/plans/mlai-work-pool-plan-2026-12-23.md` (Блок 3), источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А3).
Сборка: `dist/MultiStation-0.2.9-android.apk` (debug, 60 287 631 байт, 13:29), эмулятор Android 16 (API 36, x86_64); `/api/platform` → `os:"android"`, `version:"0.2.9"`.
Скрипты проверки — `target/tmp/android-e2e/a3_step1.sh` … `a3_step7_media_org.sh`, `a3_battery.sh`, `a3_db_check.mjs`, `a3_db_extra.mjs`; снимки и ответы — `target/tmp/android-e2e/a3/`.

## 1. Обновление поверх 0.2.9 с существующей базой

Ход проверки:
- Установлен релиз 0.2.9. В нём созданы: сеть «A3 base», групповой чат «A3 base chat» (3 сообщения `base message 1..3`, реакция 👍 на первое, прочтение), уведомление «A3 old notification» (`kind=messages`, тело `from 0.2.9`). Снята база «до»: 74 таблицы, `chat_prefs` и `org_*` нет, `notifications.silent` нет; events: `conversation/upsert=1, device/add=1, message/create=3, message_status/read=3, reaction/add=1`.
- Debug-подпись не совпадает с релизной, поэтому `adb uninstall` → установка новой сборки → старая база положена в `files/dpp`. Каталог `files/dpp` сначала дал создать самому приложению (иначе `mkdir` под root получает SELinux-контекст без категорий и приложение падает с `EACCES` на `app_webview/webview_data.lock` — это грабли теста, не приложения); затем `chown 10152:10152` и `chcon u:object_r:app_data_file:s0:c152,c256,c512,c768`.
- Первый запуск: `platform.db` 4096 → 790 528 байт (+ WAL), в logcat нет `FATAL EXCEPTION`, `chat startup` и ошибок миграции.

Снимок «после» (`a3/db-new.json`):
- Таблиц 74 → 89. Добавлены 15: `chat_prefs`, `chat_pending_deletes`, `chat_blob_gc`, `conversation_reads`, `conversation_local`, `conversation_clears`, `message_stars`, `message_hidden`, `media_favorites`, `family_contact_cleared`, `org_batches`, `org_dirs_created`, `org_ops`, `org_profiles`, `org_quarantine`.
- `notifications.silent` добавлена; старое уведомление на месте (`kind=messages`, `title=A3 old notification`, `silent=0`).
- Новые колонки: `conversations.created_by` (заполнен `2aec1c96-9fa7-4c65-8bdf-a7cb18e75640`), `pinned_seq`, `cleared_upto`, `deleted_at`, `pinned_deps`; `messages.deleted_at`, `edited_at`, `create_seq` (перепроигран из журнала: 3, 4, 5), `attachment_kind`; `files.tags`; `devices.transport`; `family_contact_messages.status/attempts/next_retry_at/last_error/deadline_at/origin_device/status_at`; `syshelp_journal.status`. `backups` с шифрованием был и в 0.2.9 (`backups_has_encrypted:true` в обоих снимках — не новизна).
- `settings`: добавлены `chat_replay_v1 = 2026-12-23T12:53:53.174Z` (время первого запуска после обновления) и `organizer.builtin_profiles_seeded`; прежние ключи (`identity`, `network_id`, `network_key`, `analytics.*`, `release_status_*`) целы.
- Данные целы: conversations 1, messages 3, events 9 (распределение по типам совпадает со снимком «до»), notifications 1. Реакция 👍 в `message_reactions` (одна строка) и в API (`reactions:[{count:1, mine:true}]`; в консоли Windows эмодзи печатается как `??`). Три старых `message_status/read` перепроиграны в `message_status`: `unread:0` в `/api/chats`. `conversation_reads` пуст (0), `chat_prefs` пуст — потерь нет.
- API после обновления: `GET /api/chats` → чат «A3 base chat», `unread:0`, `message_count:3`; `GET /api/chats/{id}/messages` → 3 сообщения `base message 1..3` с `create_seq`/реакцией; `POST /api/notifications/emit` доступен (маршрут есть, ответ 200 — проверялся при подготовке базы в 0.2.9; после обновления схема `notifications.silent` проверена по базе).

## 2. media_bridge и колонки локальной медиатеки

- Фото: PNG 160×120 (54 752 б) → `/sdcard/Pictures/a3_test.png`, `content call … scan_file` → строка MediaStore `_id=31`, `image/png`. Снимок MediaStore отправляется в ядро при старте сервиса и далее раз в 120 с (`DppService.kt`, `MEDIA_POLL_MS`), поэтому приложение перезапущено. `GET /api/photos/scan-suggest` → `{"candidates":[{"audio":0,"count":2,"path":"mediastore:Pictures","total":2,"videos":0}]}`; после `POST /api/photos/folders {"folders":["mediastore:Pictures"]}` `GET /api/photos/frame` → `a3_test.png (content://media/external/images/media/31)` и `dpp-test.png (…/19)`. Папки возвращены к `[]`.
- Видео: ffmpeg-тест 640×480, 10 с, 7 888 403 б (7,5 МБ) → `/sdcard/Movies/a3_test.mp4`, строка MediaStore `_id=32`, `video/mp4`. `POST /api/media/local/scan` → `{"running":true,"started":true}`; статус: `total:1, indexed:1, in_library:1, phase:"done"`; `GET /api/media/local` → `a3_test.mp4`, `size:7888403`, `mtime:1798031474`, `id:lm-cf91d355d5e8d311`. В базе `local_media`: `path:"content://media/external/video/media/32"`, `mtime:1798031474` — колонка `mtime` заполнена из MediaStore.
- Контроль: видео 4,7 МБ (первый прогон) скан не взял — порог `MIN_VIDEO_BYTES = 5 * 1024 * 1024` (`src/photos.rs:52`), ожидаемо. Скан, запущенный сразу после появления файла и до перезапуска приложения, дал 0 — это ожидание следующего снимка MediaStore (до 120 с).
- Тестовые файлы удалены с устройства; тестовое уведомление не создавалось.

## 3. Фоновая работа: foreground-сервис, батарея, Doze

- Сервис: `dumpsys activity services com.dpp.multistation` → `ServiceRecord com.dpp.multistation/.DppService`, `isForeground=true`, `foregroundId=1001`, `foregroundServiceType=0x40000000` (specialUse), канал «Узел MultiStation» (IMPORTANCE_LOW).
- Doze (API 36): `dumpsys deviceidle enable all` → `dumpsys battery unplug` → `input keyevent KEYCODE_SLEEP` → `dumpsys deviceidle force-idle`. Через 15 с: `dumpsys deviceidle get deep` → `IDLE`, `get light` → `IDLE`. В deep Doze процесс жив (`pidof`), `GET /api/platform` → 200 за 0,019 с, `GET /api/status` → 200, `isForeground=true`, `foregroundServiceType=0x40000000`, `dumpsys netpolicy` фон не ограничивает. После `unforce` + `battery reset` + `KEYCODE_WAKEUP` → deep `ACTIVE`, API 200.
- Синхронизация с другим узлом под Doze не проверялась: на эмуляторе один узел, второго пира нет. Подтверждено только, что процесс, foreground-сервис и локальный API переживают deep Doze.
- Батарея: `GET /api/platform` → `device.battery {"low_power":false,"percent":100}`. После `dumpsys battery set level 37` и `unplug` через 3 с percent остался 100 (обновление за это время не пришло). После `cmd power set-mode 1` (экономия энергии) → `{"low_power":true,"percent":-1}` — **дефект**: broadcast `ACTION_POWER_SAVE_MODE_CHANGED` не содержит `level`/`scale`, а `pushPowerState(intent)` (`android/app/src/main/kotlin/com/dpp/multistation/DppService.kt:106-112`) берёт заряд только из переданного intent. После `set-mode 0` + `battery reset` → `{"low_power":false,"percent":-1}`: заряд остаётся −1 до следующего `ACTION_BATTERY_CHANGED`. Как чинить: брать заряд из sticky-интента батареи (`registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))`) или помнить последний percent, а из PSM-intent менять только `isPowerSaveMode`.

## 4. GET /api/syshelp/status и /api/autostart

- `GET /api/syshelp/status` → 200: `os:"android"`, `is_windows:false`, `supported:false`, `system_changes_available:false`, `background_allowed:true`, `battery_threshold:30`, `role:"adult"`, `power":{"percent":null,"source":"unknown",…} (то же было в 0.2.9), новые поля `snapshots:0`, `elevated:false`, `tweaks_applied:0`.
- `GET /api/autostart` → 200 `{"autostart_enabled":false,"enabled":false,"supported":false}`; `POST {"enabled":true}` → 400 `{"error":"autostart is not supported on this system"}` (`src/autostart.rs:81`).
- `GET /api/platform` capabilities на Android: `autostart:false`, `drivers:false`, `firewall:false`, `fs_provider:false`, `notifications:false`, `system_tweaks:false`; `saf_folder:true`, `local_media_stream:true`, `media_index:true`, `media_scan_progress:true`, `media_store:true`, `tls:true`; `unavailable_on_android:["system_tweaks","drivers","local_fs_paths"]`.

## 5. Упорядочивание на Android

- Факт: **не выключено**. `GET /api/organizer/profiles` → 200, 5 встроенных профилей (`builtin-music-artist-album`, `builtin-photo-year-month`, `builtin-photo-year-month-day`, `builtin-video-year`, `builtin-documents-by-type`); `GET /api/organizer/journal` → 200 `{"batches":[]}`. В вебе кнопка упорядочивания в `MediaSection`/`FilesSection` не скрывается по платформе: проверки Android нет ни в `web/src/App.tsx`, ни в `web/src/components/MediaSection.tsx`, ни в `web/src/components/SmartOrganizerModal.tsx`.
- `POST /api/organizer/preview {}` → 400 `Шаблон, позиция 1: шаблон пустой. Пример: {год}/{месяц}` — отвечает спокойно.
- Профиль с путями видимой памяти (`POST /api/organizer/profiles`): `{name:"A3 android test", template:"{год}/{месяц}", sources:["/sdcard/Pictures"], dest_root:"/sdcard/A3Organized", mode:"copy", conflict_policy:"rename", duplicate_policy:"skip", types:["photo"]}` → 200, `profile_id=f49277ac-1434-4345-a671-711f81eaf9b8`.
  - Папки назначения нет → 400 `Папка назначения «/sdcard/A3Organized»: папка не найдена (/sdcard/A3Organized)`.
  - После `mkdir /sdcard/A3Organized`: `POST /api/organizer/preview {"profile_id":…}` → 200, batch `8bc99a26-fd93-4b93-8d61-a9a027b02f24`: `total:2, copy:2, move:0, bytes:54822, warnings:2, free_bytes:5647130624`; в базе `org_batches=1, org_ops=2`. Приложение (uid 10152) читает `/sdcard/Pictures` напрямую и строит план.
  - Профиль удалён (`DELETE /api/organizer/profiles/{id}` → 200), тестовые файлы и папка удалены. Пробная партия предпросмотра осталась в журнале эмулятора (не применялась).
- Что ломается / чего ждать:
  1. Встроенные профили на Android пустые (`sources:[]`, `dest_root:""`) — пользователю нужно вручную ввести `/sdcard/...`, и папка назначения должна уже существовать (иначе 400).
  2. Применение (apply) не проверялось — только предпросмотр. Запись в `/sdcard/A3Organized` прямым путём вне коллекций MediaStore на Android 11+ может быть запрещена scoped storage (нужен SAF/MediaStore) — главный риск.
  3. Решение за владельцем: скрывать упорядочивание в UI на Android или оставить, тогда описать в UI, что пути — `/sdcard/...`.

## Замечания

1. `android/app/src/main/kotlin/com/dpp/multistation/DppService.kt:106-112` — `pushPowerState` теряет заряд батареи при `ACTION_POWER_SAVE_MODE_CHANGED` (`percent` становится −1). Воспроизведено на эмуляторе (раздел 3); в этом блоке код не менялся (блок — проверка).
2. Упорядочивание на Android не выключено (раздел 5).
3. `backups_has_encrypted:true` был и в 0.2.9 — не результат миграции.
4. На Android `syshelp.power` заряд не читает (`percent:null`, `source:"unknown"`), хотя `/api/platform` его отдаёт — как и в 0.2.9, регрессии нет, но для syshelp на Android поле бесполезно.

## Что не проверено

- Реальная синхронизация сообщений с другим узлом под Doze (один эмулятор, второго пира нет).
- Применение плана упорядочивания (apply) и запись файлов в `/sdcard/A3Organized`.
