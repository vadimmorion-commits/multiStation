# Предложения: медиа и библиотека, сеть, альтернативные транспорты (2026-12-22)

Только наблюдение, анализ и предложения по функциональности и реализации — код не менялся.
Сверено с планами `docs/plans/family-library-plan-2026-12-22.md`, `docs/plans/media-player.md`,
`docs/plans/network-helper-plan-2026-12-22.md`, `docs/plans/roadmap-2026-12-22.md` (Поток 1, строки 56–80 и 124–166),
`docs/plans/wave-4-blocks-2026-12-22.md` (блоки 4–5) и с кодом рабочей копии.

---

## 1. Медиа-разделы и семейная библиотека

### Что уже есть в коде
- Локальная медиатека: таблица `local_media` (поля тегов, `has_cover`, `mtime`, `duration`), `media_positions`,
  `playlists`, `playlist_items` (`src/db.rs:382–396`); список с позицией воспроизведения — `src/api.rs:1235`.
- Маршруты (`src/api.rs:77–190`): сканирование и статус (`/api/media/local/scan`, `scan/status`, `scan/cancel`,
  `cleanup`), список/добавление/удаление, поток с Range и скачивание (`/api/media/local/{id}/stream`, `/download`,
  `/cover`), позиция (`/api/media/{id}/position`), плейлисты (`/api/playlists/*`), избранное
  (`/api/media/favorites`, `organizer/favorites.rs`), корзина/передача в файлы (`media_actions::trash`,
  `import_file`), фото-рамка и папки фото (`src/photos.rs`: `/api/photos/folders`, `frame`, `raw`, `scan-suggest`),
  плагины/потоки (`src/plugins.rs`: `/api/plugins*`).
- Разбор тегов без внешних библиотек: `src/media_tags.rs` — MP3/ID3v2, FLAC, Ogg Vorbis/Opus, M4A/MP4,
  лимит заголовка 32 МБ, обложки (`Cover`).
- «Поделиться» из «Медиа»: `MediaShareDialog.tsx` → `media_actions::import_file` (`MAX_SHARE_BYTES = 256 МБ`,
  `src/media_actions.rs:14`) → `files::store_file` (куски по 256 КБ, `src/files.rs:14`) → сообщение в чат/контакт.
- UI: `web/src/components/MediaSection.tsx` (3238 строк) — вкладки фото/видео/музыка/потоки/плагины, бейдж
  `sharedWithFamily` на карточках, мини-плеер (`GlobalMiniPlayer.tsx`), фото-окно и PiP-видео (`PhotoFrame`,
  `VideoPipWindow`); Android — `src/media_bridge.rs` (MediaStore).
- Семейная библиотека **не реализована**: нет `media_publish`, `/api/peer/media/*`, `family_catalog`
  (поиск по `src/` пуст), т.е. `family-library-plan-2026-12-22.md` не начат.

### Критика планов
- `media-player.md` устарел: он описывает оверлей `assets/app.js` и «к реализации не приступали», тогда как
  React-приложение уже имеет MediaSection с реальными API. План нужно закрыть или переписать под `web/src`.
- `family-library-plan` выбран правильный путь (каталог на владельце, кэш у смотрящего, поток с владельца — не
  через журнал). Но:
  1. «Роль ребёнка заявляется самим смотрящим устройством» — дыра: ребёнок может прислать `role=adult` и увидеть
     `adult_only`. Решение: владелец проверяет роль по своей таблице `role_policy` для `device_id` запроса (если
     роли не знает — считает ребёнком и скрывает `adult_only`), а не доверяет параметру запроса. Заодно записать
     это в `docs/plans/threat-model.md`.
  2. «Через посредника видео не стримим (base64, 16 МБ)» — честно для первой версии, но `base64`+16 МБ — тупик для
     видео; оставить «Скопировать к себе» (чанками, через уже существующий `files`-механизм), а поток — только
     прямой (LAN/IPv6/VPN/адрес из reach). Явно написать это в UI («вне дома — только скачать»).
  3. Нет плана миграции локальной медиатеки к общему ключу: `pub_id`/`rev`/`fp`/`album_key`/`show_key`/`season`/
     `episode` предлагаю добавить в `local_media` через `add_column` (как уже делает `src/chat.rs:157`), а дельты
     (`media_changes`) заполнять триггерами `AFTER INSERT/UPDATE/DELETE ON local_media` — тогда любой путь записи
     (скан, правка тегов, удаление) автоматически попадает в дельту, не нужно помнить о каждом вызове.
  4. Не решено, что показывать при **частично** доступной семье, и как не дублировать обложки: кэш обложек 200 МБ
     норм, но нужен ключ `(device_id, pub_id, rev)` и LRU-вытеснение (`data/cache/family_covers`).
  5. Не сказано про права на скачивание: «поток» и «Скопировать к себе» — разные права (`media.read` vs
     `media.copy`), для `adult_only` оба скрыты; подпись запроса и активное устройство — уже есть, проверку
     `access::require_grant` переиспользовать.

### Мои предложения по функциональности и реализации

**1.1 Семейная библиотека (по плану, с поправками) — приоритет 1.**
- Схема: `media_publish(pub_pub_id TEXT PK, folder_path, label, visibility CHECK(IN('all','adult_only')),
  enabled, rev, created_at)` на владельце; в `local_media` — `pub_id` (случайный, не хэш пути), `rev`, `fp`
  (SHA-256 первых+последних 64 КБ + размер — дешёвый отпечаток без чтения всего файла), `album_key`, `show_key`,
  `season`, `episode`. `media_changes(rev INTEGER PK AUTOINCREMENT, pub_id, item_id, op)` через триггеры.
  На смотрящем: `family_catalog(device_id, pub_id, item_id, title, kind, artist, album, duration, bytes, streamable,
  PRIMARY KEY(device_id, pub_id, item_id))`, `family_catalog_state(device_id PK, rev, cursor, ok_at, fail_count)`.
- Протокол (`/api/peer/media/*`, подписанные запросы, как `fam_post`): `state` → `{rev, published: bool}`;
  `catalog {since_rev, cursor}` → страница ≤ 2000 записей (gzip), без путей и mtime; `cover|stream` с Range;
  удалённый/снятый с публикации пункт приходит как `{op:"deleted"}`. `media_rev` добавить в `peer_pull`.
- Права: на владельце `requester_role = role_policy[device_id]` (неизвестно → child), `adult_only` → 404.
  Публикация — только взрослым, перед первым включением папки диалог с числом файлов и размером.
- Прокси смотрящего: локальный `GET /api/media/family/{device_id}/{pub_id}/{item_id}/stream` → запрос с Range к
  владельцу; на сетевую ошибку/таймаут 2 с — 200 `{available:false}` (UI тихо скрывает), два провала подряд →
  `fail_count=2` и одно уведомление, успех после офлайна — второе. Никаких 401/500 в списке.
- UI: сегмент «Эта машина | Семья» в шапке `MediaSection.tsx`; при недоступной семье сегмент выключен с подписью
  «Другие устройства сейчас не на связи»; карточки с бейджем устройства; флажок «показать серыми» для офлайн-записей.
- Тесты на двух узлах (как в плане): каталог без путей; пусто без публикации; Range 206; офлайн → 200
  `available:false` без ошибок в консоли; ребёнок не видит `adult_only` (и при подделанном `role` в запросе);
  отзыв публикации → 403; дельта после переименования; дедуп по `fp` («есть на: A, B»).

**1.2 Единая «работа» библиотеки: один скан и один каталог.**
- Сейчас `local_media` (видео/музыка/фото) и `photos.rs` (папки фото, рамка) — две подсистемы; `photos::scan_suggest`
  и `/api/media/local/scan` могут пересканировать одни и те же папки, а теги/обложки считаются только для музыки.
- Предложение: один сканер (`local_media_scan`, уже есть) — единственный писатель `local_media`; `photos.rs` читает
  из `local_media` (`kind='photo'`), свой список папок убрать в настройку сканера; `local_media` добавить `width`,
  `height`, `taken_at` (EXIF через уже существующий `organizer::exif::parse`) для сортировки фото по датам/событиям —
  это то, что нужно семейной библиотеке для «фото по событиям».
- Обложки для видео: кадр не генерируется (нет `thumbs.rs`); предложить `GET /api/media/local/{id}/poster` — для
  видео брать встроенную обложку из MP4 (`covr`/`moov`) или первый кадр только на клиенте (без ffmpeg в ядре).
  Не тянуть новую зависимость ради превью.

**1.3 «Поделиться» без копии в память (S).**
- `import_file` читает файл целиком в `Vec<u8>` (до 256 МБ) и только потом режет на куски 256 КБ
  (`src/media_actions.rs:288–296`). Предложение: `files::store_file_from_path(node, name, mime, path, share)` —
  читать кусками по `CHUNK_SIZE` в `spawn_blocking`, хэш считать по потоку (`sha2::Sha256::update`), лимит
  поднять до 2 ГБ (для видео), на диск ничего не копировать; `import_file` и загрузка файлов используют его же.
- Это же снимает ограничение «видео >256 МБ нельзя поделиться» и готовит почву для «Скопировать к себе» из
  семейной библиотеки (там лимит не нужен, т.к. чтение с владельца потоком).

**1.4 Плейлисты и позиции — перенести из «локально» в общее (S–M, по желанию).**
- `media_positions` и `playlists` уже серверные (SQLite) — это хорошо; но в семейной библиотеке чужой трек
  нельзя положить в плейлист (нет его `local_media.id`). Предложение: в `playlist_items` добавить `source` +
  `foreign_item_id` (`device_id:pub_id:item_id`), при воспроизведении разрешать по источнику; позицию для чужих
  треков хранить по тому же ключу в `media_positions` (`media_id` уже TEXT — подойдёт `family:<device>:<id>`).

**1.5 Что не делать:** не переносить медиатеку в журнал событий (план прав), не встраивать ffmpeg/транскодирование,
не делать общий «облачный» индекс — только каталог с владельца по запросу.

---

## 2. Сеть: настройка, автопомощь, схема сети

### Что уже есть в коде
- Транспорт и адреса: `server.rs:75–80` — локальный API на `127.0.0.1:port`, peer-порт на `0.0.0.0:peer_port`
  (**только IPv4**); `advertise_url` по умолчанию `http://<lan_ip>:<peer_port>`; `reach.rs` — IPv6/UPnP/CGNAT;
  `discovery.rs` — UDP 43100 раз в 3 с, в анонсе `device_id`, `name`, `peer_url`, `network_id`, `ts`;
  `tunnel.rs` — посредник-хаб (`/api/peer/contact/*`, выкл. по умолчанию).
- Маршруты: `/api/network` (инфо + код приглашения), `/api/network/create`, `/invite`, `/lan-info`, `/api/reach`
  (GET/POST), `/api/transport/settings|plan|probe`.
- UI: `NetworkSection.tsx` (вкладки `family | lan_help | blacklist | transports`), `LanSetupAssistant.tsx` (463 строки),
  `NetworkTopologyMap.tsx` (836 строк, рисуется в `FamilyPanel.tsx:585`), `web/src/data/transports.ts` (8 «слоёв»
  и `planTransportRoute` :176 — статическая таблица приоритетов), `web/src/api.ts:724` `fetchLanInfo`.
- Состояние сети `networkCondition` в `web/src/App.tsx:175` — ручной `useState('normal')`, не определяется и не
  сохраняется; влияет только на подсказки UI.
- `proxy_url` (`src/extras.rs:27–39`) сохраняется и проверяется по схеме, но **никуда не применяется**:
  HTTP-клиент `node.http` создаётся в `src/db.rs:742` без прокси, а в `NetworkSection.tsx:51` `proxy_tunnel`
  числится в `READY_TRANSPORTS`. Это прямое расхождение «UI обещает — код не делает».

### Критика плана помощника сети
План (`network-helper-plan-2026-12-22.md`) точный: шаги 1–2 (блок 4 волны) и 3–5 (блок 5) — правильный порядок,
перечисленные 14 проблем подтверждаются кодом (ложный тост, команда с `&`, `0.0.0.0`, `thread::sleep` и т.д.).
Что я бы добавил/поправил:
- «Dual-stack» на Windows тоньше, чем `bind("[::]:port")`: у IPv6-сокета Windows по умолчанию `IPV6_V6ONLY=1`,
  поэтому нужен явный `tokio::net::TcpSocket::new_v6()` + `set_only_v6(false)` + `listen()`, и только при ошибке —
  fallback на `0.0.0.0`. Иначе IPv4-устройства LAN перестанут достучаться — это регрессия хуже текущей.
- «Самопроверка порта» и «снаружи» из плана — разные вещи; в `diagnose` их нужно развести кодами:
  `port_local` (подключение к своему `advertise_url`), `port_external` (через другое устройство/хаб — `unknown`,
  пока никто не проверил), `advertise_actual` (совпадает ли хост в `advertise_url` с текущим LAN-IP).
- Смена сети (п. 8 плана) — не просто «обновить при смене»: `advertise_url` задаётся один раз в `Node::open`
  (`server.rs:90–92`), поэтому нужно `reach::refresh_advertise(node)` в `maintenance` (сравнение с `discovery::local_ip()`,
  запись события `device/address`, чтобы семья узнала новый адрес без ручного переприглашения).
- «Отчёт сыну» без адресов — верно, но в отчёт стоит включать *типы* (`lan`, `global6`, `upnp`, `cgnat`) и коды
  проверок, иначе диагностировать по нему нельзя.
- Не тратить силы на «мастер с картинками под 10 роутеров» (п. 10) до того, как `diagnose` начнёт давать
  проверенные коды: тексты — после движка.

### Мои предложения по функциональности и реализации

**2.1 Движок диагностики `src/netdiag.rs` (блок 5, приоритет 1).**
- Чистая функция `diagnose(env: &dyn NetEnv) -> DiagReport`, где `NetEnv` даёт: локальные адреса и интерфейсы,
  `advertise_url`, время/часовой пояс, профиль сети и правила брандмауэра (PowerShell `Get-NetConnectionProfile`,
  `Get-NetFirewallRule`/`Get-NetFirewallApplicationFilter` в JSON — не `netsh`, он локализован), соседей из
  `discovery` и TCP-проверку каждого, UPnP-статус из `reach`, признак CGNAT, ответ `/api/peer/health` соседа
  (в т.ч. `Date` для расхождения часов). Настоящий `NetEnv` кэширует PowerShell-запросы на 60 с; тесты —
  подменный `NetEnv` (таблица сценариев из плана).
- Формат ответа `GET /api/network/diagnose`: `{condition: normal|restricted|lan_only|offline, checks: [{id, status:
  ok|warn|fail|unknown, code, action: null|{kind: copy|auto|open_tab, label_key, payload}}], report_code}` —
  стабильные `id`/`code` для тестов и переводов. `condition` считать здесь и сохранять в настройку — тогда
  `networkCondition` в `App.tsx` перестаёт быть ручным переключателем (оставить ручной override в «Подробно»).
- Проверки: `clock`, `address_actual`, `advertise_actual`, `ipv6_listener` (слушает ли `[::]`), `firewall_rule`,
  `network_profile` (Public/Private), `port_local`, `discovery_peers`, `tcp_peers`, `upnp_mapping`, `cgnat`,
  `port_external` (через хаб/семью, иначе `unknown`), `hub_reachable` (если включён посредник).

**2.2 Автопомощь: действия с откатом (S–M).**
- Правило брандмауэра ставить через **тот же UAC-помощник**, что предложен для «Мой ПК» (`dpp.exe syshelp-helper`,
  фиксированный список op) — не плодить второй механизм повышения прав. Op: `FirewallEnsureRule{port, exe_path}` и
  `FirewallRemoveRule{name}`; команда собирается из типизированных аргументов (`New-NetFirewallRule -DisplayName
  "DPP <port>" -Direction Inbound -Program <exe> -Protocol TCP -LocalPort <port> -Profile Private,Domain`).
  Таблица `firewall_rules(name, port, created_at)`; при старте — удалить осиротевшие правила DPP, которых нет в
  таблице/настройках; кнопка «Убрать правила»; всё в `applog`.
- UPnP: хранить выданные маппинги `(proto, external_port, internal_port, created_at)` в таблице, при старте удалять
  чужие `dpp-*` маппинги старше суток; при отказе IGD — понятный код `upnp_unsupported`.
- Двойной адрес: после `reach::refresh_advertise` — рассылать `device/address` только семье (подписанное событие),
  чтобы адрес обновлялся и у тех, кто не в LAN.

**2.3 Схема сети — из декорации в данные (M).**
- Сейчас `NetworkTopologyMap.tsx` рисует по статическим `TRANSPORT_SPECS` и списку устройств; реальные связи не
  видны. Предложение: `GET /api/network/topology` → `{nodes: [{device_id, name, kind: this|family|hub|lan_peer,
  online, address_kind: lan|internet|ipv6|tunnel|unknown, role}], edges: [{from, to, via: direct|hub,
  status: ok|fail|unknown, rtt_ms, checked_at}]}`. Рёбра — из последних `probe_route`/`reach`/`tunnel` статусов
  (кэш 60 с в памяти), без активного «пинга» при каждом открытии: при открытии карты — один фоновый `probe` для
  неизвестных пар. Неизвестные рёбра — пунктиром и «не проверено», а не зелёным.
- Нажатие на узел — карточка с `diagnose`-кодами по этому устройству и кнопкой «Проверить связь» (`probe`).
- Недоступные транспорты (`ygg`, `onion`, `proxy_tunnel`) убрать из `READY_TRANSPORTS` до их реализации —
  честность важнее вида «8 уровней»; оставить их только во вкладке «Транспорты» с пометкой «в разработке».
- `planTransportRoute` в `transports.ts` держать синхронно с `src/transport.rs::plan` (сейчас это две разные
  таблицы приоритетов: в TS 8 слоёв, в Rust 5) — источник правды серверный `/api/transport/plan`, клиент рисует
  ответ, а не свою копию.

**2.4 `proxy_url` — либо применять, либо снять с полки.**
- До реализации маршрутизации (раздел 3) убрать `proxy_tunnel` из READY и подписать «в разработке». Когда
  реализуем — прокси ставится на `reqwest::Client::builder().proxy(...)` при сборке `node.http` (`db.rs:742`) и
  только по явному включению, с проверкой соединения к прокси в `diagnose`.

**2.5 Тесты:** `netdiag` — сценарии CGNAT, нет шлюза, правило блокирует, UDP виден/ TCP закрыт, часы расходятся;
подменный `NetEnv`; тест `TcpSocket::new_v6 + set_only_v6(false)` на loopback (`[::1]` и `127.0.0.1` оба отвечают)
с fallback при отключённом IPv6; Playwright 420 px — вкладки и карта на реальном `/api/network/topology`.

---

## 3. Альтернативные транспорты: Tor, Yggdrasil, relay

### Что уже есть и что предложено
- В коде: `src/transport.rs` — enum `Transport { Lan, Ygg, Onion, Https, Bundle }`, `plan(payload, available)` и
  `next_after` (только перебор — попытки реального подключения нет); `transport_api.rs` — настройка
  `enabled_transports` и `probe_route`, который просто делает GET `/api/peer/health` по `advertise_url` (Ygg/Onion
  адресов и диалеров нет). В `web/src/data/transports.ts` — 8 «слоёв» (WebRTC P2P, Yggdrasil, Tor onion, proxy,
  BLE/LoRa mesh, USB bundle); `README`/roadmap (строки ~150–160) предлагают `contact_route`, включение явно
  пользователем, по умолчанию выключено.
- Зависимости: `reqwest 0.12` (`Cargo.toml:16`) с `default-features = false, features = ["json", "rustls-tls"]` —
  **фичи `socks` нет**, крейтов `tokio-socks`/`arti` в `vendor/` нет (есть только `quinn*`). Значит,
  `socks5://` в `proxy_url` сейчас — мёртвая настройка; любое SOCKS-подключение требует либо новых вендоренных
  крейтов, либо своего маленького клиента поверх `tokio::net::TcpStream`.
- `tunnel.rs` — уже работающий «HTTPS-посредник» (хаб семьи, `allowed_prefix /api/peer/contact/`).

### Критическая оценка: что подходит, а что нет
Аргументы по каждому варианту (сценарий — семья, где прямой интернет может быть ограничен/заблокирован):

| Вариант | Что даёт | Ограничения | Цена в коде |
|---|---|---|---|
| **Свой хаб/посредник** (`tunnel.rs`, VPS или ПК семьи) | работает через обычный HTTPS 443, уже есть | один адрес/домен может быть заблокирован; весь трафик через хаб; медиа через него не гоним | S: список зеркал/доменов, диагностика |
| **Yggdrasil** (оверлей IPv6) | каждому узлу `200::/7`-адрес, приложение не меняется — только dual-stack peer-порт и адрес в `advertise_url` | нужен внешний демон Yggdrasil + TUN (Windows: Wintun), зависит от пиров, латентность выше LAN | S–M (после dual-stack) |
| **Tor (onion-сервис, внешний tor.exe)** | скрытый сервис без белого IP, устойчив к блокировке IP; обмен текстом/событиями | 0,5–2 с на запрос, ~1–2 МБ/с, не для видео/звонков; onion узел должен работать постоянно; Tor в ряде мест блокируется без мостов | M (SOCKS5-клиент + скрытый сервис + route per contact) |
| **Tor как клиент через SOCKS5** (только исходящие) | семья за NAT может достучаться до onion-узла без своего onion | то же по скорости; DNS-утечка при неправильном `socks5://` вместо `socks5h://` | M (тот же клиент) |
| **obfs4/WebTunnel/Snowflake** | обход блокировки самого Tor | это не транспорт приложения, а мосты Tor — настраиваются в `torrc` пользователя, не в коде | 0 (документация) |
| **WireGuard/свой VPS как VPN** | прозрачно для всего приложения, быстро | настройка не для среднего пользователя; сервер надо держать | 0 (инструкция в FAQ) |
| **WebRTC/QUIC (TURN/STUN)** | P2P для звонков и больших файлов | TURN-lite ≈ 800 строк, уже разобрано в предложении по видеосвязи; `quinn` вендорен, но это не TURN | отдельная задача |
| **BLE/LoRa mesh, USB bundle** | без интернета вообще | BLE/LoRa — отдельный стек и драйверы, не для этого года; USB bundle (файл) — уже есть как `Bundle` | не трогать сейчас |

Ключевой вывод: **Tor не должен быть «ступенью лесенки» для медиа и звонков** — только явным маршрутом для
конкретных контактов и для маленьких данных (текст, события семьи, файлы до ~10 МБ). Yggdrasil — самый дешёвый
способ получить реальный альтернативный IP-путь при условии, что сделан dual-stack (§2). Свой хаб остаётся
основным резервом и для него дешевле всего добавить зеркала.

### Мои предложения по функциональности и реализации

**3.1 Маршрутизация по контакту (S–M, основа для всего).**
- Таблица `contact_route(contact_id TEXT, transport CHECK(IN('auto','direct','hub','tor','ygg')), address TEXT,
  enabled INTEGER, updated_at, PRIMARY KEY(contact_id, transport))` (уже предложена в roadmap). Функция
  `route::for_contact(node, contact_id) -> RoutePlan` — чистая логика без сети, тестируемая: `auto` = direct →
  hub (если включён) → `unknown`; `tor` = только onion через SOCKS5, **без запасного прямого пути** (kill-switch,
  иначе смысл Tor пропадает); `hub` = только посредник; `ygg` = только адрес `200::/7`.
- Единая точка исходящих запросов: сейчас `sync::signed_get`/`fam_post` и `contacts.rs` зовут `node.http` напрямую —
  завести `net::peer_request(node, contact_id, method, path)` который выбирает клиент по `RoutePlan`; только через
  него ходят сообщения контактам и файлы. Тогда «только через Tor» гарантируется в одном месте, а не в каждом вызове.

**3.2 SOCKS5-клиент без новых вендоренных крейтов (M).**
- `src/socks5.rs`: `async fn connect(proxy: &str, host: &str, port: u16) -> Result<TcpStream>` — приветствие
  `05 01 00`, `CONNECT` с `ATYP=03 (домен)` (чтобы DNS решал выходной узел — аналог `socks5h`, без утечки), разбор
  ответа, таймаут 15 с; поддержка только «без пароля» (Tor) и `user:pass` (для обычных прокси — 1 раунд RFC 1929).
  ~150 строк, только `tokio`.
- Как встроить в `reqwest`: (а) минимальный путь — включить фичу `socks` у `reqwest` + вендорить `tokio-socks`
  (нужно согласие владельца на новый крейт; это правильный путь, т.к. `reqwest` сам не умеет пользовательский
  коннектор для SOCKS); (б) без новых крейтов — для `.onion` использовать свой HTTP/1.1 поверх `socks5::connect`
  только для peer-эндпоинтов (их немного: health, events/pull, contact message, call signal, media catalog);
  (в) держать `socks5` в `proxy_url` только через (а) или (б). Рекомендую (а) — попросить согласие на `tokio-socks`,
  это ~2 небольших крейта; (б) — запасной вариант, если вендорить нельзя.
- Проверка: `GET /api/network/diagnose` добавляет `socks_proxy` (подключиться к `127.0.0.1:9050`, handshake,
  CONNECT к `check.torproject.org:443` или просто к onion-адресу) — статус `ok|fail|unknown`; без Tor-демона
  пользователь видит «Tor не запущен», а не таймаут в чате.

**3.3 Tor onion для узла (M).**
- Поддержка **внешнего** `tor.exe`/Tor Browser (свой демон не встраивать: `arti` — десятки крейтов, не вендорен,
  сборка офлайн сломается; вес бинарника вырастет на единицы МБ). Настройка `tor_socks = socks5h://127.0.0.1:9050`
  и `tor_onion_key` — путь к каталогу HiddenService; мастер пишет понятную инструкцию/готовый блок `torrc`:
  `HiddenServiceDir <data>/tor/hs`, `HiddenServicePort 443 127.0.0.1:<peer_port>` (внутри onion сервиса HTTP,
  TLS-терминации нет — канал защищён onion-шифрованием + подписанные запросы + `e2ee` событий; это осознанно и
  описано в `threat-model.md`). Наш узел читает файл `hostname` из каталога HS → публикует адрес `http://<id>.onion`
  в `device_addresses`/`contact_route` (подписанным событием только семье/контакту с `tor`).
- Приём: `POST /api/peer/...` уже принимает по peer-порту; он же слушается через onion. Проверка HMAC/подписи
  запроса не меняется. Rate-limit на отказы сохранить (`src/knocks.rs`).
- Ограничения в UI: для onion-контакта явно писать «текст и файлы до 10 МБ, без звонков и видео»; в `media`
  поток через onion запретить (как и через хаб — план библиотеки уже так говорит).

**3.4 Yggdrasil (S–M, после dual-stack §2).**
- Кода почти не нужно: `diagnose` проверяет, есть ли на интерфейсах адрес `200::/7`; если есть — предлагает
  «Использовать адрес Yggdrasil» (кнопка), сохраняет `advertise_url = http://[200:...]:peer_port` (или отдельный
  адрес в `contact_route.transport='ygg'`). Нужен только листенер `[::]` (иначе IPv6-адрес не примет соединения)
  и `refresh_advertise`. Демон Yggdrasil и его конфиг (публичные пиры) — вне приложения, инструкция в FAQ.
- Проверка: `/api/transport/probe` для `ygg` — доступность по IPv6-адресу через тот же `/api/peer/health`; в
  `topology` — ребро `via=ygg`.

**3.5 Хаб и зеркала (S).**
- `relay_urls` (список строк в настройках) вместо одного воркера Cloudflare; `fam_post` через хаб пробует по
  очереди, кэш «последний удачный» 5 мин; провижининг: если основной домен заблокирован, в `NetworkSection` —
  кнопка «Проверить резервные адреса» с `diagnose`-кодом `hub_reachable` по каждому; не хранить в отчёте адреса.
- Не вводить автоподбор «сначала Tor, потом хаб» молча: переключение транспорта — только явным выбором
  пользователя (или по кнопке «Попробовать обходной путь»), чтобы не было неожиданной утечки трафика через
  третьи сети.

**3.6 Порядок и тесты.**
- Порядок: 3.1 маршрутизация (S–M) → 3.2 SOCKS5 (M, с согласием на крейт) → 3.3 onion (M) → 3.5 зеркала (S) →
  3.4 Yggdrasil (после §2, S–M). WebRTC/звонки — отдельным блоком (см. `docs/plans/proposals-2026-12-22.md`).
- Тесты: `route::for_contact` (auto/direct/hub/tor/ygg, kill-switch для tor); `socks5::connect` против
  встроенного в тест фейкового SOCKS-сервера (проверить ATYP=03 и что домен ушёл как строка, а не резолвился);
  `diagnose` `socks_proxy` при выключенном Tor; два узла: контакт с `transport='tor'` — запрос к onion через
  фейковый SOCKS доходит и не идёт напрямую (счётчик на прямом слушателе = 0); переключение `auto` → `tor` не
  ломает очередь сообщений. UI: переключатель транспорта у контакта, надпись про ограничения, 420 px.

---

## Итог по приоритетам

1. **Сеть**: `netdiag.rs` + `/api/network/diagnose` (даёт факты для всего остального), затем dual-stack `[::]`
   с `set_only_v6(false)`, затем действия с откатом через UAC-помощник; карта — по данным `topology`.
2. **Медиа**: семейная библиотека по плану с проверкой роли на владельце и дельтами через триггеры; «Поделиться»
   потоково без чтения в память; один сканер медиатеки.
3. **Альтернативы**: `contact_route` + единая точка `net::peer_request`; SOCKS5 для Tor (внешний tor.exe, onion-
   сервис); зеркала хаба; Yggdrasil — после dual-stack. Tor — только текст/малые файлы и только по явному выбору.
