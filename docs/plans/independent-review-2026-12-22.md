# Независимая проверка `review-handoff-2026-12-22.md` — 2026-12-22

Наблюдатель: MLAI (участвовал в ранних этапах проекта, сейчас только читал код).
Режим: **код не изменялся**; все замечания — ниже.
Проверено: `HEAD` = `4b085c2` + рабочая копия (52 изменённых/новых пути не закоммичены).
Запущено в этой проверке: `cargo test --offline --test chat --test organizer` — chat: 8 passed, 0 failed; organizer: 33 passed, 0 failed.

## Коротко

1. **Половина «сделано» из таблицы handoff не закоммичена.** В `HEAD` (`4b085c2`) нет `src/chat.rs`, `tests/chat.rs`, `src/organizer/*`, новых правок `src/syshelp.rs`, `web/src/lib/humanError.ts`, `web/src/components/ChatsSection.tsx` (нового) и др. — всё это лежит только в рабочей копии. Ревьюер по коммиту `4b085c2` этого не увидит. Нужно закоммитить волну и вписать её хэш в handoff (и в задание ревьюеру).
2. **Три неточности в таблице handoff** (детали ниже): «службы в „Моём ПК“ не сделаны» — сделаны минимум одна служба (`disable_diagtrack`) и гибернация; «обмен файлами с контактами только для входящих» — исходящий шаринг есть в `HEAD` с `f422708`; «не проверено на двух живых узлах» — автотесты чатов поднимают два настоящих HTTP-узла.
3. **Реальные пробелы и риски:** закрепление сообщения (`chat_pin`) не проверяет роль; семейный QR (`dpp://invite/…`) не сканируется приложением Android (хотя текст в UI это обещает); присоединение требует повторного нажатия после одобрения владельцем; код приглашения по умолчанию ведёт на LAN-адрес; на Android в WebView не работают выбор файла и скачивание; переключателя автозапуска (и фонового режима) в UI нет; в семье из одного устройства статус своих сообщений навсегда «в очереди».

## Сверка таблицы «найдено → статус»

| Строка handoff | Вердикт | Что в коде |
|---|---|---|
| Подключение устройств: код и QR, «Создать семью», «Ждут подключения», отключение | подтверждено, с оговорками | `web/src/components/FamilyPanel.tsx` (код/QR, `joinPending`, `approve/reject/revoke`), `web/src/lib/qr.ts` (свой кодировщик), `src/sync.rs` (`build_invite`, `join_network`), `src/api.rs` (`/api/network/create|invite|join`, `device_approve`). Оговорки — в разделе «Пробелы для настройки без помощи» |
| Синхронизация раз в 5 минут, автозапуск, работа в фоне по умолчанию, очередь повторов 7 дней | подтверждено | `src/sync.rs:730-733` (`DEFAULT_SYNC_INTERVAL_SECS = 300`, диапазон 30..86 400), фоновый цикл в `src/server.rs`; `src/autostart.rs` (только взрослый) + тест `tests/mvp1.rs:4047`; `src/contacts.rs:847` (`MESSAGE_TTL_SECS = 7 * 24 * 3600`); `src/desktop.rs:4`. **Но:** в `web/src` нет ни одного вызова `/api/autostart` и `/api/desktop` — включить автозапуск или выключить фоновый режим из интерфейса нельзя |
| Чаты: статусы с сервера, заглушки скрыты | подтверждено | `src/chat.rs:881` (`delivery_status` по `peer_have`), `peer_have` пишется в `src/sync.rs:678-684`; `SHOW_CALL_BUTTONS = false` в `web/src/components/ChatsSection.tsx:60`; вложения/голос не подключены (`ChatsSection.tsx:54`). Демо-функции остались: `handleSimulateIncomingMessage` в `web/src/App.tsx:1073`, показывается при `showDemo={settings.showTechDetails}` (`App.tsx:1528`); заголовок «Чаты и видеозвонки» — `web/src/i18n.ts:179,524` |
| Удаление у всех, правка, закрепление, реакции, избранное | подтверждено | `src/chat.rs:1062-1405` (`message_edit_handler`, `message_delete_handler`, `chat_clear`, `chat_delete`, `chat_pin`, `message_star`, реакции), события с надгробиями в `project()`; `src/organizer/favorites.rs` + `/api/media/favorites`. Тесты `tests/chat.rs` (8 шт., включая `child_profile_limits_and_error_codes`) |
| Мягкие ошибки (`humanError`, тосты, «устройство вышло из сети») | подтверждено в вебе | `web/src/lib/humanError.ts` (261 строка) + `web/src/lib/notify.ts`, 15 использований; `web/e2e/friendly-errors.spec.ts`. Серверные тексты по-прежнему смешаны: русские в `chat.rs`/`organizer/api.rs`, английские в `api.rs`/`sync.rs` (напр. `"only the network owner can approve devices"`, `"autostart can be changed only by an adult"`) |
| «Мой ПК»: падание без админа, неточный откат, чтение реестра | исправлено, но «службы не сделаны» — **неточно** | `src/syshelp.rs`: `capture_before`/`execute_apply`/`execute_restore` (1540-1608), `rollback_step` (1610-1630), `rollback_session`, `preview_tweak`, `require_adult` во всех функциях (1330). В каталоге 10 твиков: 8 `Registry`, `disable_diagtrack` (`TweakKind::Service`, 296), `disable_hibernation` (474). Не сделаны действительно: журнал событий, точка восстановления, твики автозапуска |
| Помощник сети — только план | подтверждено | `/api/network/diagnose` в `src/` отсутствует; есть `docs/plans/network-helper-plan-2026-12-22.md`. Ложного тоста «связывание отправлено» в `web/src` уже нет |
| Резервные копии только на том же диске | подтверждено | `src/backup.rs:83` — `node.data_dir.join("backups")`, настройки другого каталога нет |
| Android WebView: нет WebChromeClient, загрузок, микрофона | подтверждено | `android/app/src/main/kotlin/com/dpp/multistation/MainActivity.kt` — только `WebView` + `WebViewClient`; нет `WebChromeClient`, `onShowFileChooser`, `onPermissionRequest`, `DownloadListener`. Следствия для текущего веб-UI — в разделе «Android» |
| Обмен файлами с контактами «только для входящих» — не сделано | **неточно** | В `HEAD` (коммит `f422708`) есть исходящие: `src/api.rs:241-243` (`/api/contacts/{id}/shares`, `/shares/{file_id}`, `/shared`, `/shared/{file_id}/download`), `src/contacts.rs` (`share_add`, `share_remove`, `peer_shares`), UI в `web/src/components/ContactsPanel.tsx:56,71` |
| Упорядочивание: нет движка/отката/карантина — сделано фундамент и предпросмотр | подтверждено | `src/organizer/{io,plan,profiles,template,exif,dates,favorites,api}.rs`; `apply` отвечает 501 (`src/organizer/api.rs:251`); `PathGuard` — `src/organizer/io.rs:265-440`; 33 теста в `tests/organizer.rs`. В каталоге `src/syshelp.rs` служба уже есть (см. выше) |
| Семейная библиотека — только план; календарь через журнал — не сделано | подтверждено | В `web/src` нет компонента семейной библиотеки; таблиц/маршрутов под неё нет |

## Android: что из нового ломается (вопрос a)

1. **Выбор файла.** В `web/src/components/FilesSection.tsx:184` `<input type="file">` для «Выбрать файл» и в `OfflineUpdate.tsx:270` (`<input type="file" multiple accept=".exe,.apk,.json">`; показывается в `SettingsSection.tsx` безусловно, платформенной проверки в `web/src` нет). В WebView без `WebChromeClient.onShowFileChooser` нажатие не открывает выбор — молча ничего не происходит.
2. **Скачивание.** `web/src/components/ContactsPanel.tsx:60` — `<a href="…/download" download>`. Без `DownloadListener` в WebView ссылка не скачивает файл.
3. **QR приглашения в семью.** `FamilyPanel.tsx:385` пишет «QR-код удобен для приложения MultiStation на телефоне», но `QrScannerActivity.kt` принимает только префикс `dppc2.` (коды контактов) и на `dpp://invite/…` отвечает «Это не код dppc2.…». Веб-UI сканера не имеет. Итог: семейный QR сейчас нельзя отсканировать ничем.
4. **Микрофон/камера.** `onPermissionRequest` не реализован — будущие звонки/голос в WebView получат отказ (сейчас кнопки скрыты, так что не горит).
5. **Не ломается, но проверить на телефоне:** `DevicesSection.tsx:233` вызывает `/api/syshelp/status` — на Android `computer_status` вызывает `require_adult` и `current_power(ops)`; стоит убедиться, что ответ на Android — корректный `is_windows:false`, а не 500. `/api/autostart` на Android вернёт `supported:false` (UI его не вызывает).
6. Хорошая новость: `window.confirm` из `RecoveryPanel.tsx` убран — теперь `ChatConfirmDialog` (`RecoveryPanel.tsx:6,95`), так что в WebView диалоги больше не «проглатываются».

## Безопасность (вопрос b)

- **Роли.** В `src/syshelp.rs` все операции (`apply_tweak`, `rollback_*`, `preview`, `computer_status`, `set_settings`, `journal`, `snapshot`, `disk_changes`) вызывают `require_adult` (1330) — закрыто. В `src/organizer/api.rs:30` — свой `require_adult` на всех маршрутах. В `src/chat.rs` роль проверяется только в `chat_clear`/`chat_delete` (`scope=all` → `require_moderator`, строки 1210, 1244; тест `child_profile_limits_and_error_codes` проходит).
- **Дыра: `chat_pin` (`src/chat.rs:1261-1295`) не проверяет роль.** Ребёнок может закрепить/открепить сообщение во всей семье (событие `conversation/pin` уходит всем устройствам). Лечится вызовом `require_moderator` (как в `chat_clear`).
- **Членство в чатах не проверяется нигде:** `chats_list`/`chat_messages`/`chat_create`/`chat_message_create` не смотрят ни на `members`, ни на роль — ребёнок видит и пишет во все семейные чаты. Если это осознанно (семейные чаты общие) — стоит записать в `docs/threat-model.md`; если нет — фильтровать по `members`/роли (в handoff это отмечено как «группы с ролями ещё нет»).
- **Удаление у всех:** сервер разрешает автору удалить своё сообщение в любой момент; 5-минутное окно есть только в UI. Это не дыра, но стоит зафиксировать в `docs/chat-api.md`.
- **Защита путей (`PathGuard`, `src/organizer/io.rs:265-440`)** выглядит крепкой: лексический запрет `..`/абсолютных/префиксов/`:` (ADS), каноникализация существующего предка, проверка вхождения по компонентам без регистра на Windows, запрет системных корней. Сейчас `apply` = 501, так что запись не выполняется вовсе. Пожелание к тестам: добавить junction/точку монтирования Windows (в `plan.rs` обход пропускает `is_symlink()`, но reparse-точки стоит проверить явным тестом) и UNC-путь.
- **Откат «Моего ПК»:** `before` снимается до записи (`capture_before`, 1548-1600), при ошибке применяется `execute_restore`; `rollback_step` помечает `rolled_back=1` по `tweak_id AND action='apply' AND rolled_back=0` (без `session_id`) — при текущей модели «одно применение твика» корректно. `rollback_session` ограничивает риск (PowerDecision) — на батарее может блокировать, это ожидаемо.

## Где осталась имитация (вопрос c)

- `handleSimulateIncomingMessage` — `web/src/App.tsx:1073` (кнопка только при `showTechDetails`).
- Заголовок «Чаты и видеозвонки» — `web/src/i18n.ts:179,524`, `web/src/data/seedData.ts:935`; реальных звонков нет (`SHOW_CALL_BUTTONS = false`).
- Упорядочивание в вебе: UI (`SmartOrganizerModal` и т.п.) не вызывает `/api/organizer/*` (в `web/src` нет обращений) — серверный фундамент есть, интерфейс всё ещё имитация.
- Избранное медиа в UI по-прежнему в `localStorage` (`web/src/components/MediaSection.tsx:203,247`, ключ `multistation_media_favorites_v1`), хотя серверный `/api/media/favorites` (`src/organizer/favorites.rs`) уже есть — две несинхронизированные правды.
- Семейная библиотека, помощник сети, твики журнала событий/точки восстановления/автозапуска — только планы.
- `docs/plans/review-handoff-2026-12-22.md` строка про «обмен файлами с контактами только для входящих» устарела (см. таблицу).

## Чего не хватает родственнику без помощи (вопрос d)

1. **Приглашение работает только в одной Wi-Fi сети:** `invite.url` = `advertise_url` узла-владельца (`src/sync.rs:73`), по умолчанию — LAN-адрес (`src/server.rs:88-89`, `detect_lan_ip`). Для связи через интернет нужен туннель/публичный адрес, и в мастере приглашения это не объясняется и не проверяется.
2. **Телефон не может отсканировать QR семьи** (см. Android, п. 3) — код придётся копировать с ПК на телефон вручную.
3. **Двухшаговое присоединение без автоповтора:** после одобрения владельцем устройство остаётся в `joinPending` (`FamilyPanel.tsx:179`) и должно ещё раз нажать «Присоединиться»; опроса статуса нет.
4. **Нет переключателей автозапуска и фонового режима в UI** — только API (`/api/autostart`, `/api/desktop`); «чтобы у родителя работало после перезагрузки» руками из интерфейса не включить.
5. **Резервная копия на другом диске** не сделана (только `data_dir/backups`).

## Предложения по доработкам

1. Закоммитить волну, вписать её хэш и команду проверки (`cargo test --offline --test chat --test organizer`) в `review-handoff-2026-12-22.md`; поправить три неточности таблицы.
2. `chat_pin`: добавить `require_moderator` (или `is_adult`); тест «ребёнок не может закрепить».
3. Android: `WebChromeClient` с `onShowFileChooser`, `onPermissionRequest`, `onJsAlert/onJsConfirm` и `DownloadListener`; в `QrScannerActivity` принимать `dpp://invite/…` и открывать форму «Войти в семью» с подставленным кодом; либо на время убрать из `FamilyPanel.tsx:385` обещание про QR для телефона.
4. Присоединение: пока `joinPending` — опрашивать `/api/network/join` (или `/api/network/status`) раз в 5 с и завершать вход автоматически; на стороне владельца — бейдж «ждут подключения» без ручного обновления.
5. В мастере приглашения явно писать «код работает в одной Wi-Fi сети» и давать поле/кнопку для интернет-адреса (связать с планом помощника сети).
6. Статус доставки: если других активных устройств нет (`peers.is_empty()`), показывать «только на этом устройстве», а не «в очереди» (`chat.rs:881`); добавить тест на `delivery_status` после синхронизации двух узлов.
7. Медиа-избранное: перевести `MediaSection` с `localStorage` на `/api/media/favorites` (или писать в оба места), иначе серверный API мёртв.
8. Автозапуск/фоновый режим: переключатели в настройках (взрослый, только Windows) — модель в ядре уже есть.
9. Чаты и роли: либо фильтровать `chats_list`/`chat_messages` по `members`, либо явно описать в `docs/threat-model.md`, что семейные чаты общие для взрослых и детей.
10. Тесты: `chat_pin` для ребёнка, `delivery_status`, junction/UNC в `PathGuard`.

## Что проверено и чего нет

- Запущено: `cargo test --offline --test chat --test organizer` — 8 + 33 passed, 0 failed (на рабочей копии, не на `HEAD`).
- Браузерная проверка (`http://127.0.0.1:3000/`, сервер поднят вне этой сессии; Playwright MCP, 390×844 и 1280×900): «Обзор» и вкладка «Чаты и звонки» открываются, горизонтального переполнения нет (`scrollWidth == clientWidth`), ошибок консоли 0. Проверено на текущей рабочей копии.
- `web/src/lib/humanError.ts:73`: ветка `status === 401` — часть общей таблицы HTTP-статусов (`0, 401, 403, 404, 409, 413, 429, 400/422, 5xx` → человеческий текст), а не подгонка под тест; `web/e2e/friendly-errors.spec.ts:65` лишь проверяет эту общую реакцию на 401 от сервера. Код не менялся.
- `src/organizer/exif.rs:146`: `e.typ != 2 && e.typ != 7` — стандартные типы TIFF/EXIF: 2 = ASCII, 7 = UNDEFINED (им часть камер пишет текстовые теги вроде `DateTimeOriginal`); `type_size` (`exif.rs:74`) для них тоже байт на элемент. Это общее правило чтения строковых EXIF-полей, а не подгонка под тест. Код не менялся.
- Не запускалось в этой проверке: полный `cargo test --offline` (lib + `tests/mvp1.rs`), `npm run build`/lint, сборка APK/эмулятор, два живых узла, реальный реестр Windows.
