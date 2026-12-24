# Предложения по трём темам: «Мой ПК», чаты, видеосвязь (2026-12-22)

Только функциональность и реализация по коду. Сверено с планами `docs/plans/pc-care-plan-2026-12-22.md`,
`docs/plans/chat-plan-2026-12-22.md`, `docs/plans/roadmap-2026-12-22.md` (разделы про звонки, строки 126–166)
и с текущим кодом рабочей копии. Код не менялся — это документ-предложение.

---

## 1. «Мой ПК» — оптимизация Windows

### Что уже есть в коде
- `src/syshelp.rs` (2577 строк): 10 твиков каталога (`disable_telemetry_policy` :273, `disable_diagtrack` :296,
  `disable_consumer_features` :313 и др.), `preview`/`preview_tweak`/`preview_package`, `apply_step` :1633,
  `rollback_step` :1687, `rollback_session`/`execute_restore` :1539, `computer_status`, `drivers`, диск
  (scan/snapshot/changes), `require_adult` на операциях (:1374).
- Таблицы `syshelp_journal`, `syshelp_tweaks_state`, `syshelp_snapshots`, `syshelp_snapshot_items`
  (`src/db.rs:567–592`); маршруты `/api/syshelp/*` (`src/api.rs:234–264`).
- Проверка прав администратора: только `SystemOps::is_elevated` (`src/api.rs:2441`).

### Критика предложенного плана
- Шаг 0 сделан наполовину: helper-процесса для повышения прав нет (`syshelp-helper` в коде отсутствует), поэтому
  HKLM-твики в обычном запуске фактически недоступны — пользователь должен сам запустить `dpp.exe` от админа.
- Точка восстановления Windows ненадёжна (на Home и при выключенной защите системы не создаётся). Надёжнее
  хранить `before`-значения (уже есть `capture_before`) плюс экспорт ключа в `.reg` как страховку.
- Нет запретного списка: универсальный механизм твиков сейчас мог бы записать что угодно в реестр.
- «Профили» из плана дублируют «пакеты» твиков (`tweaks/package/apply` и `tweaks/session/rollback` уже есть) — не делать.
- Очистка диска («Мой ПК») в плане описана как пожелание; в коде есть только анализ диска (крупные файлы/дубли/изменения),
  безопасного удаления временных файлов нет.

### Мои предложения (функции → реализация)
1. **Deny-list (S).** В `src/syshelp.rs`: `PROTECTED_REG_PATHS` и `PROTECTED_SERVICES`, проверка в `preview_tweak`
   и до записи в `apply_step` (ошибка `protected_target`). Закрыть: `Policies\Microsoft\Windows Defender`,
   `WindowsUpdate`, `FirewallPolicy`, `Winlogon`, `Image File Execution Options`, службы `RpcSs`, `Dnscache`,
   `BFE`, `AudioSrv`, `WinDefend`. Тест на каждый путь.
2. **Helper повышения прав (M).** Подкоманда `dpp.exe syshelp-helper` (разбор в `src/main.rs` до старта сервера).
   Родитель пишет JSON-запрос в `%LOCALAPPDATA%\dpp\syshelp\req-<nonce>.json` (только id шага и типизированные
   операции, никаких строк командной строки), запускает себя через `ShellExecuteExW` с `runas`, ждёт
   `\\.\pipe\dpp-syshelp-<nonce>` ≤ 30 с. Helper исполняет только фиксированный набор op (`RegSet`, `RegDelete`,
   `ServiceStart`, `PowercfgSet`), отвечает `{ok, results}`, пишет в `syshelp_journal` с `elevated=1`. Функцию
   `run_helper(req, transport)` сделать с инъекцией транспорта — тогда тесты без реального UAC (чужой nonce,
   таймаут, op вне списка).
3. **Страховка реестра (S).** Перед первым изменением ключа — `reg export <key> data/syshelp_backups/<session>/<tweak>.reg`
   (через `SystemOps`), путь в журнал. Откат по-прежнему по `before`.
4. **Безопасная очистка (M).** Новый блок `cleanup` в `src/syshelp.rs` (отдельный файл `src/syshelp/cleanup.rs`,
   если модуль станет тесным): `cleanup_scan()` → группы `{id, path, bytes, files, older_than_days}` по белому
   списку (`%TEMP%`, `%LOCALAPPDATA%\Temp`, `C:\Windows\Temp` старше 7 дней, `SoftwareDistribution\Download`
   старше 14 дней, thumbcache, кэши браузеров только при закрытом браузере). `cleanup_run(ids)` удаляет только
   внутри разрешённых корней после канонизации (подход `organizer::io::PathGuard`), не следует reparse points
   (`is_symlink()`), занятые файлы пропускает, `Downloads` не трогает. Маршруты `POST /api/syshelp/cleanup/scan`,
   `POST /api/syshelp/cleanup/run`; на батарее — через то же `PowerDecision`, что disk/scan. Тесты на temp-каталогах
   + junction.
5. **Здоровье системы (S–M).** `GET /api/syshelp/health`: последние 7 дней ошибок System через
   `powershell -NoProfile -Command "Get-WinEvent -FilterHashtable @{LogName='System';Level=1,2;StartTime=...} | Select Id,TimeCreated,ProviderName | ConvertTo-Json"`:
   Event 41 (внезапное выключение), 7/51/153 (диск), 17/18/19 (WHEA), 1001 (BugCheck). Таймаут 10 с, кэш в памяти 1 ч,
   только id/время/провайдер (без текста сообщений — там пути и имена). Выдавать человеческое объяснение и действие
   («диск сообщает о сбоях — сделайте копию»).
6. **Автозагрузка и службы — только чтение + отключение как твик (M).** `GET /api/syshelp/autoruns` (HKCU/HKLM
   `Run`/`RunOnce`, папки Startup, `schtasks /query /fo csv`), `GET /api/syshelp/services?filter=auto` (имя, состояние,
   тип запуска). Отключение автозаписи — через существующий механизм твика с `capture_before` и откатом, не отдельным
   способом записи.
7. **Порядок:** 1 (S) → 2 (M) → 4 (M) → 5 (S–M) → 6 (M). Профили не делать.

---

## 2. Чаты

### Что уже есть в коде
- Проекции и события: `conversation/{upsert,clear,delete,pin,read_upto}`, `message/{create,edit,delete}`, реакции,
  звёзды; `chat_pending_deletes`, `chat_hidden_local` (view), `chat_blob_gc`, `chat_prefs`, FTS5 secure-delete
  (`src/chat.rs:175–233`); `startup` :959, `replay_chat_events` :996, `flush_redactions` :1052.
- Маршруты (`src/api.rs:198–209`, поиск `:115`): список/создание/удаление чатов, сообщения, read, clear, pin, mute,
  правка/удаление сообщения, реакции, звезда, `/api/starred`.
- Права: `may_delete_for_all` (:249 — только автор), `may_moderate` (:255 — создатель); `chat_clear`/`chat_delete`
  используют модератора; `chat_pin` роль не проверяет (замечание в `docs/plans/independent-review-2026-12-22.md`).
- UI: `web/src/components/ChatsSection.tsx`; вложения и голос не отправляются (комментарий :58–60), `SHOW_CALL_BUTTONS=false`;
  заглушение — локальное (`chat_prefs`), поле `muted`/`muteSupported` приходит в `GET /api/chats` (`web/src/api.ts:129–132`).
- Доставка/прочтение считается на сервере: `peer_seqs` + `others_read` в `chat_messages` (`src/chat.rs:1340+`).

### Критика плана
- План в части «кнопки вложений скрыть» уже выполнен; реально не сделаны: группы с ролями (шаг 4), «Другие семьи»
  в одном списке (шаг 7), компакция журнала, вложения/голос, проверка роли в `chat_pin`.
- Заглушение «на сервере, на устройство и чат» из плана — спорно: у каждого устройства свой звук, поэтому локальное
  `chat_prefs` правильнее; событие в журнал только засорит репликацию. Чего не хватает — уведомления (`notifications::emit`,
  Android-push) должны учитывать `chat_prefs.muted`.
- Отдельная очередь исходящих для семьи не нужна: события и так реплицируются через sync; для контактов retry уже есть
  (`POST /api/contacts/{id}/messages/{message_id}/retry`, `src/api.rs:247`).
- 5-минутное окно «удалить у всех» живёт только в UI (`UNDO_WINDOW_MS` в `ChatsSection.tsx`), сервер разрешает автору
  удалить всегда (ревью). Оставить так (родитель может убрать позже), но зафиксировать в `docs/chat-api.md`.

### Мои предложения (функции → реализация)
1. **Группы и роли (M, первым).**
   - Таблица `conversation_members(conversation_id, device_id, role CHECK(role IN ('owner','admin','member')), added_by,
     added_at, removed_at)`. Событие `conversation/member` (`payload {device_id, role|null}`), проекция в `chat::project`.
     Первый создатель — `owner`. Старые чаты без строк — «все активные устройства семьи» (совместимость, как сейчас).
   - `may_delete_for_all` → автор **или** admin/owner чата; `may_moderate` → owner/admin; `chat_pin` → через
     `require_moderator` (закрывает замечание ревью). `chat_mute` без роли (локально).
   - API: `GET/PUT /api/chats/{id}/members`; в `GET /api/chats` — `members[]`, `my_role`; `post_policy: "all"|"admins"`
     проверять в `chat_message_create`. Ребёнок (`roles.rs::default_policy`) не может создавать группы и добавлять взрослых.
   - Тесты в `tests/chat.rs`: owner добавляет/удаляет, admin удаляет чужое сообщение, member — нет, ребёнок не создаёт
     группу, повторное добавление идемпотентно.
2. **Вложения и голос (M).**
   - `POST /api/chats/{id}/attachments`: сырое тело, лимит 25 МБ (файл/фото) и 2 МБ/2 мин (голос), обрыв по размеру до
     записи на диск; кладёт в существующее blob-хранилище (`files.rs`), возвращает `{hash, size, mime, kind:
     'image'|'file'|'voice', duration_ms?}`. `chat_message_create` уже принимает `attachment_hash` — добавить проверку,
     что хэш есть в блобах; скачивание — существующий `/api/files/{id}/stream` (`src/api.rs:212`).
   - Голос: `MediaRecorder` (audio/webm;codecs=opus), `duration_ms` в payload; на клиенте — плеер и полоса по длительности.
     Удаление сообщения уже кладёт хэш в `chat_blob_gc` — блоб удалится, если других ссылок нет.
   - В `ChatsSection.tsx` включить кнопки вложений/голоса отдельным флагом (не трогая `SHOW_CALL_BUTTONS`).
   - Тесты: загрузка → сообщение → скачивание → удаление (блоб исчез); превышение лимита; несуществующий хэш → 400.
3. **«Другие семьи» в одном списке (S–M).**
   - Добавить `GET /api/contacts/threads` (contact_id, name, last_body, last_at, unread) из таблиц контактов; на клиенте
     объединить с `/api/chats` по `last_at`, для контактов отправлять в `/api/contacts/{id}/messages` (уже есть),
     локальные id и черновики — через существующий `isLocalChatId`. Хранилища не смешивать: у контактов своя защита
     (`contact_enc`), события семьи туда не идут.
4. **Уведомления и заглушение (S).** В `notifications::emit` (и в Android-push) не показывать/не звонить для чата,
   у которого в `chat_prefs` этого устройства `muted=1` (или `muted_until` в будущем).
5. **Компакция журнала (M, позже).** Удалять события `message/reaction`, `conversation/read_upto` старше 90 дней, но
   только до минимального seq, подтверждённого всеми активными устройствами (`peer_seqs` по каждому устройству минус
   запас); таблицы-проекции (`messages`, `message_reactions`) не трогать. Ручной `POST /api/admin/compact`, без авто-старта.

---

## 3. Видеосвязь (не реализовано)

### Что есть сейчас
- Сервер: `POST /api/calls/signal`, `GET /api/calls/signals` (`src/api.rs:57–58`, :3425–3500). Виды `ring|offer|answer|
  ice|hangup|decline|busy` пишутся как событие `call/<kind>` в **реплицируемый журнал** (`src/events.rs:590–605` →
  таблица `call_signals`), выборка `LIMIT 200`, без TTL и очистки.
- Клиент: `web/src/components/CallOverlay.tsx` — имитация (таймер и имя, без `getUserMedia`/`RTCPeerConnection`);
  кнопки скрыты `SHOW_CALL_BUTTONS = false` (`ChatsSection.tsx:60`); в `App.tsx:281–302, 872` — состояние звонка и
  presence `in_call`; `web/src/api.ts:822` — `sendCallSignal`.
- Чего нет: `src/calls.rs`, `src/punch.rs`, `src/ladder.rs`, маршрутов `/api/peer/call/*`, SSE. В туннеле разрешён только
  `/api/peer/contact/` (`src/tunnel.rs:35`); peer-порт слушает только IPv4 `0.0.0.0` (`src/server.rs:76`).
- Для контактов есть `contact_enc` (общий ключ + `seal/open` с AAD, `src/contacts.rs:477–540`) и `e2ee.rs` для событий.
- План в `docs/plans/roadmap-2026-12-22.md:130–150`: WebRTC, сигнализация через хаб/контакты, STUN/TURN-lite на хабе,
  `src/calls.rs`, SSE, права `call.*`, решения владельца (relay через хаб — да; только голос контактам — да).

### Критика плана
- Направление верное, но старт слишком тяжёлый (TURN-lite ~800 строк, STUN, показ экрана сразу) и не выделяет главный
  сценарий: семья в одном доме, LAN/VPN, 2–4 устройства — там всё работает напрямую без STUN/TURN. Нужен MVP «голос
  по прямой сети», затем показ экрана, затем интернет.
- Главная проблема сейчас — журнал: ICE-кандидаты с IP-адресами реплицируются на все устройства семьи и остаются
  навсегда. Сигнализация не должна попадать ни в `events`, ни в БД — только память + TTL.
- Если сигнализация идёт транзитом через хаб, хаб видит SDP и может подменить DTLS-отпечаток (MITM медиа). Шифрования
  peer-канала недостаточно: SDP/кандидаты нужно **подписывать** ключом семейной сети (подпись события/сети уже есть в
  `events`/`e2ee`), получатель проверяет подпись до `setRemoteDescription`.
- Таблицу `call_signals` и проекцию `call/*` лучше убрать совсем; в журнал — необязательный итог `call/ended` без адресов.
- Права не отдельными строками `call.*`, а проверкой в `calls.rs` по политике `roles.rs`: ребёнок — только устройства
  семьи, показ экрана — только взрослый.

### Мои предложения (функции → реализация)
**Этап 1 — MVP: голос 1:1 в семье по прямой сети (S–M).**
- `src/calls.rs`:
  - `CallRegistry` в памяти: `HashMap<call_id, CallEntry{from, to, state, created_at, expires_at}>`, `Mutex`; чистка
    таймером: ring 45 с, прочие сигналы 120 с, запись живёт 5 мин после конца. БД нет.
  - `validate_signal(kind, payload)`: `to_device` — активный член семьи; SDP ≤ 16 КБ; candidate ≤ 1 КБ; `data` — только
    whitelisted поля; `call_id` — `call_<token>`. Рейт-лимит 30 сигналов/мин на устройство (счётчик в `CallRegistry`).
  - `fanout(node, signal)`: адресат на этом же узле → отдать в его SSE-канал; иначе `fam_post` на
    `/api/peer/call/signal` устройства; недоступен → `{"delivered": false, "reason": "offline"}`.
- Маршруты:
  - `POST /api/calls/signal` — вход из UI, вызывает `fanout` (без `events::create_local_event`).
  - `GET /api/calls/stream` — SSE (axum `Sse`), одно соединение на устройство, keep-alive 15 с.
  - `POST /api/peer/call/signal` — приём на peer-порту: подпись запроса как у остальных peer-маршрутов + проверка, что
    `from` — активный член группы; отдаёт в SSE.
  - `GET /api/calls/signals` удалить (или 410), проекцию `events.rs:590–605` и таблицу `call_signals` — `DROP TABLE IF EXISTS`
    в миграции.
- Транзит через хаб семьи: `POST /api/peer/call/relay` на хабе — авторизованный член семьи просит доставить сигнал
  устройству X; хаб делает `fam_post` к X и возвращает статус, ничего не хранит. В `src/tunnel.rs:35` добавить
  `/api/peer/call/` в `ALLOWED_PREFIX` (решение владельца «да»).
- Клиент, новый `web/src/lib/calls.ts` — класс `CallSession`: `new RTCPeerConnection({iceServers: []})`;
  `getUserMedia({audio: {echoCancellation:true, noiseSuppression:true, autoGainControl:true}, video: mode==='video' ?
  {width:{ideal:640}, height:{ideal:360}, frameRate:{ideal:24}} : false})`; без trickle ICE — ждать сбора кандидатов
  ≤ 2 с и отправить один `offer`, затем `answer`. Состояния `idle→ringing→connecting→active→ended`, таймаут 45 с,
  `hangup` на `pagehide`. Раз в 5 с `pc.getStats()`: при потерях > 10 % — `sender.setParameters({encodings:[{maxBitrate:24000}]})`
  для Opus или выключить видео (`track.enabled=false`), т.е. авто-переход в «только голос».
- `CallOverlay.tsx` переписать под `CallSession` (реальные состояния, кнопки mute/камера/hangup/показ экрана, без фейковых
  имён и таймеров); `App.tsx` вместо своего таймера слушает `CallSession`.
- Кнопки звонка включать по возможностям узла: `capabilities.calls: true` в `GET /api/status`; тогда старые клиенты не
  покажут нерабочую кнопку.
- Роли: `can_call(policy, role, to_device)` — ребёнок только семья; показ экрана — только взрослый и с явным согласием
  на каждый сеанс на стороне показывающего.

**Этап 2 — показ экрана с ПК (S–M).** `getDisplayMedia({video:{displaySurface:'monitor'}})` →
`RTCRtpSender.replaceTrack(screenTrack)` в том же соединении; баннер «Идёт показ экрана» + красная кнопка «Остановить»;
без удалённого управления; ребёнку запрещено.

**Этап 3 — интернет (M, после этапа 1).** Сначала STUN на хабе семьи: UDP 3478, только Binding (RFC 5389, XOR-MAPPED-ADDRESS),
рейт-лимит по IP, ~150 строк; в `calls.ts` `iceServers: [{urls: ['stun:udp://<hub>:3478']}]`. TURN-lite — отдельно и позже
(только голос, квота полосы), если у сторон symmetric NAT.

**Этап 4 — звонки контактам (M).** `POST /api/peer/contact/call` по образцу `/api/peer/contact/message` (`src/contacts.rs`):
тело запечатано `contact_enc::seal` с AAD `contact-call:<id>`, одноразовый nonce, relay через хаб друга (`tunnel.rs`);
видео контакту через посредника по умолчанию выключено (решение владельца).

**Этап 5 — Android (M, MLAI).** В `MainActivity.kt`: `WebChromeClient.onPermissionRequest` выдаёт `RESOURCE_AUDIO_CAPTURE`/
`RESOURCE_VIDEO_CAPTURE`, runtime-разрешения `RECORD_AUDIO`/`CAMERA`, foreground-сервис с типами `microphone|camera`,
full-screen intent для входящего. Первая версия — голос и приём звонка; показ экрана с Android не делать.

**Тесты.**
- Rust, `calls.rs`: TTL ring/сигналов; лимит 30/мин; `to_device` не член семьи → 403; SDP > 16 КБ → 400; сигнал не
  появляется в `events` и `call_signals`; офлайн → `delivered:false`; хаб-транзит ничего не хранит.
- Playwright: нужен fixture «два узла» (второй `dpp.exe` со своим data-dir, соединённый кодом приглашения — сейчас
  `web/e2e` поднимает один узел); два контекста Chromium с `--use-fake-ui-for-media-stream --use-fake-device-for-media-stream`;
  сценарии ring → accept → `pc.connectionState === 'connected'`, decline, отмена, таймаут 45 с, и проверка отсутствия
  `call/*` с адресами в журнале.

**Чего не делать в первой версии:** групповые видеозвонки (mesh на 3–4 участника — позже), запись звонков, сторонние TURN,
удалённое управление, показ экрана с Android.

---

## Порядок, если брать в работу

1. «Мой ПК»: deny-list (S) и helper прав (M).
2. Чаты: роли/группы + `chat_pin` (M), вложения/голос (M), «Другие семьи» (S–M), уведомления с учётом `mute` (S).
3. Видеосвязь: убрать `call_signals` из журнала (S), затем MVP `calls.rs` + LAN-голос (M), показ экрана (S–M),
   STUN/транзит через хаб (M), контакты и Android — следующими блоками.
