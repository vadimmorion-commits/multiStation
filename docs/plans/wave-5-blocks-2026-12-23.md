# Волна 5: план блоками (2026-12-23)

Источники: `docs/plans/proposals-2026-12-22.md` (ОС, чаты, видеосвязь),
`docs/plans/proposals-media-network-2026-12-22.md` (медиа, сеть, альтернативные транспорты),
`docs/plans/wave-4-blocks-2026-12-22.md` (блок 4 не был выполнен — он стал блоком 1 этой волны).

Правило: один блок — один заход; каждый выполненный блок отмечается `[x]` и описывается в разделе «Отчёт».
Код меняется только в рамках выбранного блока.

## Очередь блоков

- [x] **Блок 1. Сеть: честный помощник и dual-stack** (S–M; волна-4 блок 4, шаги 1–2 `network-helper-plan`).
  - [x] Убрать фиктивные данные из `App.tsx`/`NetworkSection.tsx` (`onSimulateKnock`, устаревшие пропсы).
  - [x] `firewall_command` (`src/api.rs:690`) — PowerShell: `New-NetFirewallRule`, реальные `peer_port`/`discovery_port`,
        `-Profile Private,Domain`, привязка к `dpp.exe`, без `&`/`netsh`.
  - [x] Честные подписи: убрать `mDNS` из `transports.ts`; в `LanSetupAssistant.tsx` — реальные порты в шаге 2,
        «изоляция клиентов» без ложного «ок», если соседей нет.
  - [x] Peer-listener: dual-stack `[::]` с `set_only_v6(false)` и fallback на `0.0.0.0` (`src/server.rs:75–80`);
        IPv6 в `reach::extra_addresses` только если listener слушает IPv6.
  - [x] `std::thread::sleep` в async `discovery::probe` → `tokio::time::sleep`.
  - [x] Тесты: функция firewall_command; dual-stack/fallback listener (в первом заходе — только IPv4, дописаны по ревью);
        Playwright 420 px.
- [x] **Блок 2. Сеть: движок диагностики** (`src/netdiag.rs`, `GET /api/network/diagnose`, коды
  `ok|warn|fail|unknown`, `condition` из проверок; S–M).
- [ ] **Блок 3. Сеть: автопомощь и карта сети** (`GET /api/network/topology`, `READY_TRANSPORTS` без
  `proxy_tunnel`, правило брандмауэра через UAC-помощник блока 5, `refresh_advertise` при смене сети; M).
  - [x] Ядро: `GET /api/network/topology` (`src/topology.rs`), без адресов/ключей/полных id, без сетевых проб.
  - [x] Ядро: список транспортов без `proxy_tunnel` (в ядре его и не было), поле `ready` в `/api/transport/settings`.
  - [x] Ядро: `reach::refresh_advertise` при смене сети (фоновая задача 30 с, ручной `advertise_url` не трогается).
  - [ ] Веб: карта по `/api/network/topology` вместо статических `TRANSPORT_SPECS`, Playwright 420 px (следующий заход).
  - [ ] **Отложено до блока 5:** правило брандмауэра через UAC-помощник (`dpp.exe syshelp-helper` ещё нет); пока —
        копируемые команды из «Помощь по локальной сети».
- [ ] **Блок 4. «Мой ПК»: deny-list** (`PROTECTED_REG_PATHS`, `PROTECTED_SERVICES`, проверка в
  `preview_tweak`/`apply_step`, ошибка `protected_target`; S).
- [ ] **Блок 5. «Мой ПК»: UAC-помощник и страховка реестра** (`dpp.exe syshelp-helper`, named pipe + nonce,
  фиксированные op, экспорт `.reg`; M).
- [ ] **Блок 6. «Мой ПК»: безопасная очистка** (`cleanup_scan`/`cleanup_run`, белый список каталогов,
  маршруты `/api/syshelp/cleanup/*`, тесты на temp+junction; M).
- [ ] **Блок 7. «Мой ПК»: здоровье системы** (`GET /api/syshelp/health`, события System 41/7/51/153/17/18/19/1001,
  кэш 1 ч, без текстов сообщений; S–M).
- [ ] **Блок 8. «Мой ПК»: автозагрузка и службы** (чтение Run/Startup/schtasks/служб; отключение — твиком с
  откатом; M).
- [ ] **Блок 9. Чаты: группы и роли** (`conversation_members`, событие `conversation/member`, `may_delete_for_all`
  и `may_moderate`, `chat_pin` через модератора, тесты; M).
- [ ] **Блок 10. Чаты: вложения и голос** (`POST /api/chats/{id}/attachments`, лимиты 25 МБ / 2 МБ·2 мин,
  `MediaRecorder`, тесты; M).
- [ ] **Блок 11. Чаты: «Другие семьи» и mute в уведомлениях** (`GET /api/contacts/threads`, объединение списка
  на клиенте, учёт `chat_prefs.muted` в `notifications::emit`; S–M).
- [ ] **Блок 12. Чаты: компакция журнала** (удаление старых `message/*`, `reaction/*`, `read_upto` до
  подтверждённого `peer_seqs` минимума; M, позже).
- [ ] **Блок 13. Видеосвязь: MVP** (убрать `call_signals` из журнала/БД; `src/calls.rs` — память + TTL 45 с,
  SSE `/api/calls/stream`, `/api/peer/call/signal`, хаб-транзит, `web/src/lib/calls.ts` + переписанный
  `CallOverlay.tsx`, `capabilities.calls`; M).
- [ ] **Блок 14. Видеосвязь: показ экрана с ПК** (`getDisplayMedia`, только взрослый, согласие, баннер; S–M).
- [ ] **Блок 15. Видеосвязь: интернет, контакты, Android** (STUN на хабе; `contact_enc`-звонки; WebView-разрешения
  и foreground-сервис; M/L — можно дробить при старте).
- [ ] **Блок 16. Медиа: семейная библиотека — ядро** (`media_publish`, триггеры `media_changes`, `/api/peer/media/*`,
  проверка роли на владельце, кэш каталога; M).
- [ ] **Блок 17. Медиа: семейная библиотека — UI** (сегмент «Эта машина | Семья», офлайн-состояния,
  «Скопировать к себе», бейджи устройств; M).
- [ ] **Блок 18. Медиа: потоковое «Поделиться» и один сканер** (`store_file_from_path` без чтения в память,
  до 2 ГБ; `photos.rs` читает `local_media`; S–M).
- [ ] **Блок 19. Транспорты: маршрутизация контактов** (`contact_route`, `net::peer_request`, kill-switch для tor; S–M).
- [ ] **Блок 20. Транспорты: SOCKS5 и Tor onion** (`src/socks5.rs` или согласие на `tokio-socks`; внешний `tor.exe`,
  `torrc`-мастер, публикация `.onion`; M).
- [ ] **Блок 21. Транспорты: зеркала хаба и Yggdrasil** (`relay_urls`, `diagnose`-коды; адрес `200::/7` после
  dual-stack; S–M).

## Отчёт

### Блок 1 — Сеть: честный помощник и dual-stack (2026-12-23)
- `src/api.rs`: `lan_firewall_command(peer_port, discovery_port, exe)` — PowerShell `New-NetFirewallRule`,
  профили `Private,Domain`, привязка к `-Program` (апостроф экранируется `''`), без `netsh` и `&`;
  `network_lan_info` подставляет реальные порты узла и путь к exe. Тесты `firewall_command_is_powershell_and_escapes_path`,
  `firewall_command_without_program`.
- `src/server.rs`: `bind_peer_listener` — dual-stack `[::]` через `socket2` (`set_only_v6(false)`), при неудаче
  fallback на `0.0.0.0`; тест `peer_listener_accepts_ipv4_loopback` проверял только IPv4 (ни IPv6, ни откат) — заменён
  настоящими тестами, см. «исправления по ревью».
  `peer_dual_stack` (AtomicBool) в `src/db.rs::Node`.
- `src/reach.rs`: IPv6-адреса в `extra_addresses` объявляются только при `peer_dual_stack`.
- `src/discovery.rs`: `std::thread::sleep` в async `probe` → `tokio::time::sleep(...).await`.
- `Cargo.toml`/`Cargo.lock`: `socket2 = "0.6"` (уже был в `vendor/` как транзитивный).
- `web/src/App.tsx`, `web/src/components/NetworkSection.tsx`: удалены фиктивные `knocks`/`blacklist`/`onSimulateKnock`,
  прочие мёртвые пропсы и импорты.
- `web/src/data/transports.ts`: убран `mDNS`, указан UDP Broadcast :43100.
- `web/src/components/LanSetupAssistant.tsx`: реальные порты в шаге 2, «Проверяем сеть...», честная
  формулировка проверки изоляции при отсутствии соседей.
- `web/src/components/NetworkSection.tsx`: `READY_TRANSPORTS` без `proxy_tunnel` (он не работает; замена — блок 3).
- Проверки: `cargo test --offline --lib` — 99 passed, 0 failed; `cargo test --offline --test mvp1` — 70 passed, 0 failed;
  `npm run lint` и `npm run build` — ок;
  Playwright (раздел «Сеть и каналы» → «Помощь по локальной сети» на рабочем узле, режим RU): 420 px — 414/420,
  390 px — 384/390, 1280 px — 1274/1280, переполнения нет, ошибок консоли 0; на экране `New-NetFirewallRule`,
  реальные порты `TCP 4061 / UDP 43100`, «Запустите проверку выше», «Проверить нельзя… AP Isolation», без `netsh` и `mDNS`.
  Штатный `mcp__mlai__browser` в этой среде падает на `_pw_impl_instance_` (воспроизведено и на пустой
  HTML-странице по HTTP — сбой инструмента, не приложения; режим `file:` у него работает), проверка выполнена
  через Playwright MCP; превью на `localhost:3000` — Vite-дев-сервер без прокси `/api`, поэтому проверялся
  узел `dpp serve` (3961).

#### Блок 1 — исправления по независимому ревью (2026-12-23)
Ревью нашло, что первый заход открыл больше, чем обещал отчёт. Исправлено (каждое с тестом):
1. **[важно] Доступ из интернета.** `[::]` слушался всегда, и при глобальном IPv6 peer-порт был виден всему интернету
   даже при выключенном «Доступе снаружи» (по умолчанию выключен). Теперь `dos_guard_impl` первым делом отклоняет
   (403, без записи в «стуки» и ограничитель) запросы не из своей сети — `reach::is_local_source`: loopback, частные
   IPv4, link-local, CGNAT 100.64/10, ULA `fc00::/7`, `::ffff:` своей сети — пока `reach::external_allowed` ложно:
   `reach_enabled`, `tunnel_hub`/`tunnel_hub_contacts` или `advertise_url` с публичным IP/доменом (VPS, ручной проброс,
   Yggdrasil). Последние три — сознательное расширение правила ревью: без них узел на VPS и посредник семьи перестали бы
   принимать семью. Настройки читаются на каждый такой запрос (переключение сразу). Журнал: счётчик и не чаще одной
   записи в минуту (`DosGuard::note_external_rejected`). Тесты: `api::external_access_tests::*`,
   `reach::tests::local_sources_are_lan_link_local_ula_and_mapped_lan`, `advertised_public_address_detection`,
   `dos::tests::external_rejections_are_logged_at_most_once_a_minute`.
2. **Команда брандмауэра.** Оба правила с `-RemoteAddress LocalSubnet`, перед каждым `Remove-NetFirewallRule -DisplayName …
   -ErrorAction SilentlyContinue`; путь экранируется `ps_single_quoted` — удваиваются все кавычки PowerShell (`'`,
   U+2018, U+2019, U+201A, U+201B; двойные кавычки внутри `'…'` безопасны). Тест разбирает строку так же, как
   токенизатор PowerShell, на путях `O’Brien`, `O'Brien`, смеси кавычек, `$env:`/`` ` ``. `network_lan_info` отдаёт
   `is_windows`, `dual_stack`, `firewall_command: null` на не-Windows; `reach::status` — `dual_stack`, `ipv6` только при
   dual-stack. Важно: правило с `LocalSubnet` не пускает интернет — для «Доступа снаружи» на Windows нужно отдельное
   правило (блок 3, UAC-помощник блока 5 волны).
3. **IPv6 по /64.** `dos::rate_key`, `knocks::source_key`/`canonical_source`: глобальный IPv6 — ключ /64 (в списках
   `2001:db8:1:2::/64`), IPv4 и IPv6 своей сети — полный адрес. `is_blacklisted` ловит и старые записи точного
   IPv6-адреса, `unblacklist` снимает обе. Таблица ограничителя: предел 8192, чистка по времени раз в минуту, при
   заполнении — не чаще раза в секунду, затем вытеснение по выборке 16 записей (заблокированные — последними). Заодно
   исправлено: прежняя чистка `retain(... && blocked_until < now)` выбрасывала заблокированных, то есть снимала блок.
   `knocks::prune_attempts` (старше 7 суток, вызывается в минутном цикле `server::start`), предел автозаписей
   чёрного списка 5000 (`trim_auto_blacklist`, ручные не трогаются), индексы на `knock_attempts`. Тесты:
   `dos::tests::*`, `knocks::tests::*`, `organizer::ipv6_knocks_and_blacklist_work_per_64_and_ipv4_entries_still_match`.
4. **TLS-режим.** `server::serve_tls`: `TlsListener` оборачивается `tap_io` и подаётся в
   `into_make_service_with_connect_info::<SocketAddr>()` (для своего типа слушателя axum `Connected` не реализует).
   Заодно `TlsListener` делает рукопожатия параллельно (до 256) с пределом 10 с: раньше молчащий клиент останавливал
   приём всех соединений. Тест `server::tests::tls_peer_requests_carry_real_client_address` — настоящее TLS-соединение,
   ответ содержит адрес и порт клиента; перед ним висит молчащее соединение.
5. **Привязка `[::]`.** SO_REUSEADDR под `cfg(not(windows))`; причина отката на `0.0.0.0` — одна строка в stderr и
   журнал (`record_peer_bind`). Тесты: `dual_stack_listener_accepts_ipv6_and_ipv4_loopback` (подключение по `[::1]` и
   127.0.0.1, флаг; без IPv6 loopback — SKIP с сообщением), `peer_listener_falls_back_to_ipv4_when_ipv6_port_is_taken`,
   `peer_bind_result_sets_flag_and_logs_fallback_once`. **Поправка 2026-12-23 (замечание владельца):** первый вариант
   теста подставлял ошибку вместо занятого порта — это было неверно. Выяснилось, почему порт «не занимался»: на Windows
   dual-stack `[::]` без SO_EXCLUSIVEADDRUSE молча привязывается рядом с чужим сокетом на `[::]`/`[::1]`/`127.0.0.1`
   того же порта (даже эксклюзивным) — это ошибка узла, а не теста. Теперь `bind_dual_stack` на Windows ставит
   SO_EXCLUSIVEADDRUSE; тест занимает `[::]:порт` обычным v6only-сокетом, dual-stack привязка падает, откат на
   `0.0.0.0` того же порта, приём по 127.0.0.1, флаг узла `false`, причина в журнале. Плюс (только Windows)
   `peer_listener_does_not_share_port_with_foreign_ipv6_loopback_socket` (чужой `[::1]`) и
   `exclusive_dual_stack_rebinds_after_connections_in_time_wait` (перезапуск не теряет IPv6).
7. **«Доступ снаружи» в брандмауэре Windows (2026-12-23).** `network_lan_info` дополнительно отдаёт
   `firewall_command_external` (только при `reach::external_allowed`; правило `MultiStation external TCP <порт>` без
   LocalSubnet, профили Private,Domain,Public, только TCP peer-порт) и `firewall_command_remove_external` (всегда на
   Windows). Подробно: `docs/plans/network-helper-plan-2026-12-22.md`, раздел «Брандмауэр Windows». Тесты
   `external_firewall_command_opens_only_peer_tcp_to_any_address`, `remove_external_firewall_command_drops_only_external_rule`,
   расширены `lan_info_reports_platform_dual_stack_and_firewall_command`, `node_advertised_on_public_address_accepts_internet`.
   `dos_guard`/`external_allowed` (посредник, публичный advertise_url, reach_enabled) — принятое решение владельца.
6. Peer-роутер интерфейс не отдаёт (404) — не менялось, текст в вебе поправлен веб-агентом.

Не проверено: Linux/macOS/Android (SO_REUSEADDR, поведение dual-stack, тест с занятым `[::]` там не запускался),
реальные команды брандмауэра в PowerShell (своя сеть и внешняя: проверены текст и разбор кавычек, не запуск от
администратора), реальный глобальный IPv6-клиент (источник подставлялся в `ConnectInfo`).

### Блок 2 — Сеть: движок диагностики (2026-12-23)
- `src/netdiag.rs`, маршрут `GET /api/network/diagnose` в локальном роутере (за `local_auth`, без токена — 401).
  Ответ: `{condition, network_condition, checked_at, checks: [{code, status, reason, title, detail, fix_hint}]}`.
  `status` — `ok|warn|fail|unknown`; `condition` — худший статус (`fail` > `warn` > `ok`; `unknown` итог не портит,
  `unknown` целиком — только если ни одна проверка не ответила); `network_condition` — `offline` (нет сети),
  `restricted` (warn/fail у слушателя, самопроверки, профиля или брандмауэра), `normal` (публичный адрес, порт на роутере,
  IPv6, посредник), иначе `lan_only` — под `NetworkCondition` веба (подключение — блок 3). `reason` — стабильный код
  состояния внутри проверки для переводов. Тексты — короткие русские фразы без адресов, кодов HTTP, «ошибок» и текста ОС.
- Устройство: [`collect`] собирает факты, чистая [`evaluate`] делает из них проверки (тесты на подменных фактах). Всё
  синхронное (замки базы, состояния reach/tunnel/discovery) — до первого `await`; пробы параллельно через `tokio::join!`:
  самопроверка порта (≤2 с HTTP + ≤1 с TCP), устройства семьи (`join_all`, ≤2,5 с каждое, не больше 32), профиль сети и
  брандмауэр (≤3 с каждое).
- Коды (константы `CHECK_*`, порядок `ALL_CHECKS`): `peer_listener` (не запущен / dual-stack / откат на IPv4, причина
  «порт занят» по 10048/98/48 или «IPv6 недоступен»), `port_local` (`/api/peer/health` на 127.0.0.1 своего порта и
  совпадение device_id; при TLS или запрете peer API — TCP-соединение), `local_address` (нет сети, 169.254, своя сеть,
  100.64/10, напрямую), `network_profile`, `firewall_rule`, `discovery`, `advertise_url` (нет, сам компьютер, link-local,
  своя сеть, публичный), `advertise_actual` (совпадает ли с адресом по маршруту в интернет или к роутеру — с VPN они
  разные), `external_access` (выключен; публичный адрес; UPnP mapped/not_public→CGNAT/no_gateway/failed, IPv6; посредник;
  везде «подключение снаружи пока никто не проверял»), `hub`, `family_devices` (все/часть отвечают, недавняя синхронизация
  до 24 ч, давно, никогда; адреса и id в ответ не попадают), `contacts` (нет, последний обмен, свои сообщения в очереди).
- Windows, только чтение, без окон консоли. Профиль сети — `Get-NetConnectionProfile` (`powershell.exe -NoProfile
  -NonInteractive`, `CREATE_NO_WINDOW`, `kill_on_drop`) в фоне с кэшем 60 с и одним чтением за раз: на этом ПК под
  нагрузкой PowerShell запускался 6 с, сам запрос — 4 с, поэтому первого ответа диагностика ждёт ≤3 с (иначе
  `unknown/pending`), дальше сразу отдаёт последний ответ и обновляет устаревший в фоне. Профиль — самый строгий среди подключений с выходом в интернет. Брандмауэр — WinAPI-чтение реестра
  `HKLM\SYSTEM\…\FirewallPolicy\FirewallRules` и `EnableFirewall` трёх профилей (`Get-NetFirewallRule` здесь шёл 56 с):
  учитываются включённые входящие правила без программы или для своего exe (переменные `%…%` раскрываются), без `Svc`/`PFN`;
  порты, диапазоны, протокол, профили; запрет сильнее разрешения; разрешение только для другого профиля —
  `other_profile`. Команды брандмауэра не выполняются — подсказка ведёт к «Помощь по локальной сети».
  Не-Windows: `network_profile` и `firewall_rule` — `unknown/not_windows`.
- `src/db.rs::Node`: `peer_listening`, `peer_bind_fallback` (заполняет `server::record_peer_bind`), `discovery_state`
  (`discovery::spawn`: `STATE_NOT_STARTED|LISTENING|BIND_FAILED`). `Cargo.toml`: `windows-sys 0.61` только для Windows
  (`Win32_Foundation`, `Win32_System_Registry`; уже был в `vendor/` транзитивно, `Cargo.lock` +1 строка).
- Тесты `netdiag::tests::*` (16): стабильные коды и порядок; здоровый домашний узел `ok`/`lan_only`; нет слушателя и откат
  dual-stack → `warn` (тексты ОС не попадают в ответ); исходы самопроверки; публичный/частный/loopback/доменный
  `advertise_url` и `advertise_actual` (в т.ч. VPN); виды адресов; без семьи `unknown`, без контактов `ok`, очередь → `warn`;
  `condition` из худшей проверки; не-Windows → `unknown`; разбор профилей и правил реестра (диапазоны, `RPC`, чужая
  программа, `%VAR%`, запрет сильнее разрешения, другой профиль, выключенный брандмауэр); внешний доступ и посредник;
  «спокойные» тексты без кодов/адресов/токенов; **настоящие сокеты**: слушатель узла A на порту от ОС
  (`bind_peer_listener(0)`), узел B отвечает, у C порт закрыт, у D нет адреса → `some_reachable` «1 из 3», `port_local`
  `answers`, в ответе нет токена, ключа, id и адресов; маршрут без токена и с чужим токеном — 401, с токеном — 200 и 12 проверок.
- Прогоны: `cargo test --offline --lib netdiag` — 16 passed. Полный `cargo test --offline` (параллельно): lib 139 passed,
  `tests/chat.rs` 4 из 18 упали по таймауту reqwest 20 с (ПК под нагрузкой); повтор `--no-fail-fast -- --test-threads=1`:
  lib 139, chat 18, organizer 80, syshelp_status 1 — все прошли; mvp1 69/70 — упал `dos_rate_limit_and_ip_block_after_auth_failures`
  (140 запросов не успели упереться в предел за окно: прогон mvp1 шёл 1051 с), отдельно он проходит (1 passed, 0,99 с).
  Код ограничителя и `/api/peer/health` в этом блоке не менялись.
- Проверено на этом ПК (временный тест, удалён): первый вызов 3,05 с (ждал профиль), повторный 0,13 с; Windows
  определила сеть как **общедоступную** → `network_profile: warn/public`; правил MultiStation в брандмауэре нет → `no_rule`.

Не проверено: Linux/macOS/Android (сборка и тесты только на Windows; Windows-проверки там `unknown` по коду), групповые
политики брандмауэра (`HKLM\SOFTWARE\Policies\…\FirewallRules` не читаются) и сторонние брандмауэры (FortiClient и т. п.),
правила с ограничением удалённых адресов (`RA4/RA6` не учитываются), правило, созданное настоящей командой из
«Помощь по локальной сети» (проверен разбор строк реестра того же формата), Windows без PowerShell или с запретом на
него (будет `unavailable`), реальный UPnP-роутер и CGNAT (состояния берутся из `reach::status`), реальное
обнаружение соседей (в тестах `discovery::spawn` не запускается — UDP 43100 не занимается), веб-интерфейс (блок 3).

#### Блок 2 — исправления по независимому ревью (2026-12-23)
Правки: `src/netdiag.rs`; минимально `src/reach.rs` (п. 10) и `src/discovery.rs` (п. 9). Тест на каждый пункт.
1. **RA4/RA6.** `FwRule.remote: RemoteScope {lan, internet}`: без `RA4/RA6` или `*`/`0.0.0.0-255.255.255.255` — всё;
   `LocalSubnet`/`IntrAnet` и частный диапазон (больше одного адреса), **в котором есть адрес устройства**, — своя сеть;
   `Internet` — интернет; один адрес, `DNS`/`DHCP`/…, публичные адреса, чужая частная подсеть — отдельные адреса.
   `fw_verdict(…, Source::Lan|Internet, …)`: запрет действует, только если покрывает источник целиком (запрет для
   конкретного адреса — не полный запрет). При «Доступе снаружи», посреднике или публичном `advertise_url` своя сеть
   проходит, а интернет нет → `warn/local_only_rule`, подсказка — команда из блока «Доступ из интернета» в «Помощь по
   локальной сети»; `network_condition` тогда `restricted` (не `normal`). Разрешение нашей программе/порту только для
   отдельных адресов — `warn/limited_rule`. Найдено на этом ПК: групповая политика разрешает всё с офисных подсетей
   администраторов (частный диапазон без адреса устройства) — первая версия правки сочла бы это «своей сетью» и сказала
   «разрешено»; теперь такие правила (без программы и портов, `targeted=false`) не дают ни `allowed`, ни `limited_rule`.
2. **Политики и профиль.** `FwProfile {enabled, block_all, block_all_by_policy, default_allow, local_rules_ignored}` из
   локальных ключей и `HKLM\SOFTWARE\Policies\Microsoft\WindowsFirewall\{Domain,Private,Public}Profile` (политика
   сильнее): `DoNotAllowExceptions=1` → `warn/block_all` (подсказка — снять флажок или к администратору, если политикой),
   `DefaultInboundAction=0` → `ok/default_allow` (запрет всё равно сильнее), `AllowLocalPolicyMerge=0` → локальные правила
   не учитываются, `warn/local_rules_ignored`, если разрешение было только локальным. Правила политики
   (`…\WindowsFirewall\FirewallRules`) и MDM (`…\FirewallPolicy\Mdm\FirewallRules`, если есть) читаются тем же разбором
   (`policy=true`). Любая неудача чтения (кроме «нет ключа/значения») — `unknown/unavailable`.
3. `peer_listener/ipv4_only` — `ok`, сеть не `restricted` (тест: `lan_only`, с портом на роутере — `normal`);
   `ipv4_only_port_taken` остаётся `warn` (на IPv6-порту отвечает чужая программа).
4. `other_profile`: общедоступная — «отметьте частной»; уже частная — «сеть уже частная, правило для других типов» +
   команда; доменная — команда (она добавляет и доменную) или администратор, без «смените тип». Профиль не определён —
   отдельный `profile_unknown` (`unknown`) либо `allowed_any_profile`, если пропускает во всех профилях.
5. Общедоступная сеть с выключенным для неё брандмауэром — `network_profile: ok/public_firewall_off`.
6. Скрипт профиля отдаёт `InterfaceIndex` профилей и адреса интерфейсов (.NET `NetworkInterface`, без CIM; на этом ПК
   1,0–2,3 с, повтор из кэша 0,04–0,08 с). `current_category(info, [lan_ip, local_ip])` берёт профиль интерфейса с этим
   адресом; Hyper-V/WSL/VPN с общедоступным профилем на итог не влияют; не сопоставилось — `unknown/not_matched`.
7. `family_rows` → `Result`, `contact_facts` → `Option`; ошибка базы (в т.ч. ошибка строки) — `unknown/unavailable`.
8. `RegQueryInfoKeyW` с ошибкой — `Err` → `unavailable`; `ERROR_MORE_DATA` — буферы растут (до 4 раз), значение
   перечитывается, иначе `unavailable`; `dword`/`string_values` различают «нет» и «не прочиталось».
9. `family_neighbors`: без своей семьи — 0, текст без «из вашей семьи»; `discovery::list` — `same_network` только при
   непустом совпадающем `network_id` (раньше пустой == пустой давал `true`).
10. `reach::advertised_publicly`: имя без точки и суффиксы `local`, `lan`, `home.arpa`, `home`, `internal`,
    `localdomain`, `localhost` (без учёта регистра и точки в конце) — не публичный адрес. Это меняет и
    `external_allowed`/`dos_guard`, как решил владелец: публичный домен/IP пускает интернет, локальные имена — нет;
    «Доступ снаружи» и посредник работают как прежде (тест `reach::tests::dos_guard_keeps_internet_out_for_local_host_names`).
11. Нет IPv4-маршрута в интернет, есть адрес к роутеру — `warn/no_internet`, `lan_only`; есть только глобальный IPv6
    (`reach::global_ipv6`) — `ok/ipv6_only`; без того и другого — `fail/no_network`, `offline`.
12. Пробы — свой клиент `redirect::Policy::none()` (3xx — «не ответил»), адрес проверки только `http`/`https`
    (`health_url`); самопроверка 127.0.0.1 — клиентом `no_proxy()`.
13. `contacts`: очередь — `ok/queued` без подсказки; счётчик — `friend`, `neighbor`, `trial` до `trial_until`.
14. Не-Windows: `reason` `not_supported`, заголовки «Профиль сети»/«Брандмауэр», текст «на этой системе не проверяется».

Новые коды `reason`: `firewall_rule` — `block_all`, `default_allow`, `local_rules_ignored`, `limited_rule`,
`local_only_rule`, `profile_unknown`, `allowed_any_profile`, `not_supported`; `network_profile` — `not_matched`,
`public_firewall_off`, `not_supported`; `local_address` — `no_internet`, `ipv6_only`; `family_devices`/`contacts` —
`unavailable`. Переименован `not_windows` → `not_supported` (веб его ещё не использует).

Тесты `netdiag::tests::*` — 26 (было 16; новые: нет маршрута по умолчанию, ошибки базы, активные контакты, соседи без
семьи, профиль по интерфейсу, общедоступная с выключенным брандмауэром, тексты `other_profile`, удалённые адреса правил,
`local_only_rule` при трёх способах внешнего доступа, «блокировать все»/по умолчанию/групповая политика, адреса проб;
в тесте на настоящих сокетах добавлены устройство с редиректом и с `ftp://` → «1 из 5»); `reach::tests` — 8.
Проверено на этом ПК (временный тест, удалён): реестр, политика (3 правила GPO), профиль по интерфейсу → `public`,
брандмауэр → `no_rule` (как и в блоке 2).
Прогоны: `cargo check --offline --all-targets` — без новых предупреждений; `cargo test --offline --lib netdiag` — 26 passed;
`--lib reach` — 8 passed; `--lib dos` — 5 passed (4 `dos::tests` + новый тест `dos_guard` в `reach`); `--lib external_access` — 4 passed.
Полный `cargo test --offline --no-fail-fast` (параллельно, без повторов): lib 149, chat 18, mvp1 70 (в т.ч.
`dos_rate_limit_and_ip_block_after_auth_failures`, на этот раз без флейка), organizer 80, syshelp_status 1 — все прошли.

Не исправлено / не проверено: подстановка своей сети по `lan_ip` работает только когда маршрут к 192.168.0.1 есть
(сеть 10.x без маршрута по умолчанию останется `no_network`); `RmtIntrAnet`, `Ply2Renders`, интерфейсные ограничения
правил (`IF`, `IFType`), `Edge`, IPsec-правила и сторонние брандмауэры не учитываются; запись `RA4` без `RA6` (и
наоборот) считается для обоих семейств адресов; MDM-путь реестра проверен только на отсутствие ключа; самопроверка без
прокси тестом не покрыта (смена `HTTP_PROXY` мешала бы параллельным тестам); Linux/macOS/Android — только по коду.

### Блок 3 — Сеть: автопомощь и карта сети, ядро (2026-12-23)
Веб-часть (карта по данным, Playwright) — следующий заход; UAC-правило брандмауэра отложено до блока 5.

**1. `GET /api/network/topology`** (`src/topology.rs`, локальный роутер рядом с `/api/network/diagnose`, за `local_auth`).
Маршрут синхронный (ни одного `await`), сетевых проб нет: данные из `devices`+`peer_sync` (адрес, которым идёт
синхронизация, и её исход), `family_contacts`+`family_contact_messages` (действующие контакты, обмен, очередь),
`discovery::list`, `reach::status`, `tunnel::links` (новая типизированная выборка живых подключений к посреднику с
давностью в секундах; адреса наружу не выходят). Контракт:
- `checked_at` — unix-секунды.
- `this` — `{advertise, advertise_auto, advertise_current, local_address, listening, dual_stack, in_family,
  external_allowed, reach_enabled, upnp, ipv6, public_address, hub, contacts_hub, hub_client}`: `advertise` — вид
  объявленного адреса (коды `via`), `advertise_current` — `true|false|null` (совпадает с адресом в сети; `null` — имя или
  сети нет), `local_address` — `lan|cgnat|public|link_local|none`, `upnp` — `unknown|no_gateway|failed|not_public|mapped`.
- `nodes[]` — `{id, kind, name, short_id, roles, online, address_kind, relation}`: `id` — `this`, `family-N`,
  `contact-N`, `nearby-N` (индексы стабильны внутри ответа: устройства по дате присоединения, контакты и соседи по имени);
  `kind` — `this|family|contact|nearby`; `short_id` — первые 6 символов device_id (этот ПК и семья), иначе `null`;
  `roles` — `hub` (посредник семьи: этот узел или устройство, к которому он подключён), `contacts_hub` (этот узел —
  посредник для друзей и соседей), `relay` (контакт, через которого принимает этот узел); `online` — `true` (живой
  признак: UDP-сосед сейчас, подключение к посреднику, свежая успешная связь), `false` (последняя попытка не удалась и
  живых признаков нет), `null` (неизвестно); `relation` — контакт `friend|neighbor|trial`, сосед `family|other`, иначе `null`.
  Устройства семьи — только `active`, без себя; контакты — друзья, соседи, неистёкший пробный период (как в диагностике);
  соседи — UDP-обнаружение, кроме устройств семьи и контактов, найденных по адресу.
- `edges[]` — `{from, to, kind, via, status, last_contact_ago, last_sync_ago, seen_nearby, routes, queued}`: `kind` —
  `family` (синхронизация), `contact`, `hub_link` (`from` подключается к посреднику `to`), `nearby`; `via` —
  `same_computer` (loopback), `lan` (частный IPv4, link-local, ULA, 100.64/10, имя своей сети), `ipv6` (2000::/3),
  `internet` (публичный IPv4 или домен: проброс порта, VPS), `ygg` (0200::/7), `onion`, `relay` (адрес `…/t/…` или
  подключение к посреднику), `none` (адреса нет/не http(s)); у контакта `via` — «вероятный путь»: слышен рядом → `lan`,
  иначе первый из `internet, ipv6, ygg, relay, lan, same_computer, onion`, все виды — в `routes`; `status` — `ok`
  (семья: успех ≤ max(900 с, 2 интервала фоновой синхронизации); контакт: обмен ≤ 24 ч; `hub_link`/`nearby` — всегда),
  `stale` (успех давнее), `failing` (последняя синхронизация с ошибкой; у контакта — сообщения с повторами в очереди или
  последняя доставка не удалась), `never`; `last_contact_ago` — секунды с любого признака связи (синхронизация, обмен,
  UDP, посредник), `last_sync_ago` — только `family`; `queued` — свои сообщения контакту в очереди.
- `truncated` — `{family, contacts, nearby}`: сколько не вошло (пределы 64/64/32).
Без адресов, портов, ключей, токенов, network_id, contact_id и полных device_id (проверено тестами).

**2. Транспорты.** В ядре `proxy_tunnel` нет и не было: `transport_api::TRANSPORTS` — `lan|ygg|onion|https|bundle`,
`READY_TRANSPORTS` есть только в вебе (`NetworkSection.tsx`, без `proxy_tunnel` с блока 1). Добавлено:
`/api/transport/settings` отдаёт у каждого транспорта `ready` (`transport_api::is_ready`: `lan`, `https`, `bundle` — да;
`ygg`, `onion` — нет, своего подключения пока нет). Веб может брать готовность отсюда вместо своей таблицы. В вебе
`NetworkTopologyMap.tsx` ещё рисует `effectiveTransport: 'proxy_tunnel'` — для веб-агента.

**3. Смена сети.** `Node::advertise_url` теперь метод (`RwLock<String>` внутри), `Node::set_advertise_url`, флаг
`Node::advertise_auto` (`server::start` ставит его, если `--advertise-url` не задан или пуст — `server::initial_advertise`;
`Node::open` — всегда `false`). `reach::refresh_advertise_to(node, lan_ip)`: только при `advertise_auto`; новый адрес
`<схема>://<ip>:<peer_port>` (IPv6 в скобках, `https` сохраняется); без сети (`None`) прежний адрес остаётся; своя строка
`devices` обновляется, если там был прежний адрес (иначе — заданный вручную — не трогается); запись в журнал без адресов.
`reach::spawn_advertise_refresh` — раз в `ADVERTISE_REFRESH_SECS = 30` с (`MissedTickBehavior::Delay`, первая проверка
через 30 с), слабая ссылка на узел (закрытый узел завершает задачу), лежит в `RunningNode::tasks` (снимается `abort`);
замок базы только внутри синхронной функции. Семья узнаёт адрес при ближайшей синхронизации (`listen_url` запроса,
`peers` ответа — механизм уже был); UDP-анонс теперь собирается заново на каждой рассылке (раньше — один раз при запуске).
Рассылка отдельного подписанного события `device/address` (предложение 2.2) не делалась: хватает синхронизации.

Тесты: `topology::tests::*` (6): виды адресов; одинокий узел; семья (своя сеть/IPv6/VPS с ошибкой/без адреса/клиент
посредника, отозванное не видно), посредник в обе стороны, контакты (друг, сосед-посредник с очередью, пробный, истёкший и
запрос не видны), чужой сосед, отсутствие адресов/ключей/id/текста ошибки; контакт рядом по UDP и неудачная доставка;
усечение; маршрут без токена и с чужим — 401, с токеном — 200 и все поля. `reach::tests` +4: `initial_advertise` и
`ADVERTISE_REFRESH_SECS ≥ 30`; ручной адрес не перезаписывается; авто-адрес следует за сетью (та же сеть, без сети, IPv6,
https, ручная своя строка, журнал без адресов); фоновая задача с подменным определением адреса — новый адрес без
перезапуска, ручной не меняется, после `abort` не меняется, закрытый узел завершает задачу.
`transport_api::tests::settings_mark_only_working_transports_ready_and_list_no_proxy`. Настоящие узлы и сокеты
(`tests/mvp1.rs`): `network_topology_reflects_real_family_sync_without_secrets` (A и B, без токена 401, до синхронизации
`never`, после — `ok` и `same_computer`, B выключен → `failing`/`online: false`, без адресов, портов, id, ключей и
токена); `auto_advertise_change_reaches_family_on_next_sync` (ручной адрес B не меняется; авто — меняется,
`/api/status` отдаёт новый, после синхронизации A хранит новый адрес B).
Прогоны: `cargo check --offline --all-targets` — без новых предупреждений; `--lib topology reach transport_api` — 19 passed;
`--test mvp1` новые 2 + `lan_discovery…` — 3 passed; полный `cargo test --offline --no-fail-fast` (параллельно): lib 160,
chat 18, mvp1 72, organizer 80, syshelp_status 1 — все прошли; `dos_rate_limit_and_ip_block_after_auth_failures` отдельно —
1 passed (0,98 с), в полном прогоне тоже прошёл.

Не проверено: настоящая смена Wi-Fi/кабеля/VPN на работающем узле (определение адреса подменялось; `current_lan_ip` —
тот же `detect_lan_ip`, что и при запуске), Android (тот же код `server::start`), карта с реальным посредником по долгому
опросу (связи подставлялись `tunnel::test_mark_links`), контакты на настоящих узлах (строки базы в тесте), веб-интерфейс.
Известное ограничение: при двух адаптерах (VPN) выбирается маршрут к 192.168.0.1, как и при запуске (снято
исправлением 2 ниже: прежний адрес, пока он на машине, не меняется).

#### Блок 3 (ядро) — исправления по независимому ревью (2026-12-23)
1. **Безопасность: автоадрес не открывает интернет.** `reach::external_allowed` учитывает публичный `advertise_url`
   только если он задан владельцем (`reach::owner_advertised_publicly(url, advertise_auto)`); при `advertise_auto`
   интернет открывают только `reach_enabled`, `tunnel_hub`, `tunnel_hub_contacts`. То же в диагностике
   (`Facts::advertise_auto`: `external_wanted`, `external_access` — `public_address` только для ручного адреса;
   `advertise_url` для публичного автоадреса — прежний код `public`, текст «не принимает, пока…»). Смена сети не
   переходит с частного/локального/loopback автоадреса на публичный (`AdvertiseStep::HoldPublic`: адрес прежний, запись
   `important/warn` в журнал «network» без адреса — один раз на адрес, `ReachState::advertise_held`). `is_public_v4`
   дополнен: `0.0.0.0/8`, `192.0.0.0/24` (CLAT `192.0.0.4`), `198.18.0.0/15`, `224.0.0.0/4`, `240.0.0.0/4` — не
   публичные (и для UPnP-внешнего адреса). Документационные сети (`192.0.2/24`, `198.51.100/24`, `203.0.113/24`)
   оставлены публичными: в настоящей сети их нет, а тесты изображают ими интернет. `is_local_source` теперь — явный
   список своей сети (`is_local_v4`), зарезервированные источники считаются внешними (не расширяют «свою сеть»).
   `advertised_publicly` для IPv4 — `is_public_v4`, групповые IPv6 — не публичные.
2. **VPN/второй адаптер.** Решение — чистая `reach::next_advertise(current, detected, port, still_assigned)` →
   `Same|KeepAssigned|HoldPublic|Change(url)`. Прежний адрес ещё назначен интерфейсу (`reach::ip_assigned_locally`:
   `UdpSocket::bind(ip:0)` — к чужому адресу ОС не привяжет, `EADDRNOTAVAIL`; без новых зависимостей) — адрес не
   меняется; loopback (запуск без сети) считается ушедшим всегда. `refresh_advertise_to` — с настоящей проверкой,
   `refresh_advertise_with` — с подменной (тесты).
3. **Карта: входящая синхронизация — связь.** В памяти узла (`BgSyncState::seen`, `sync::PeerSeen {inbound_at,
   address_at}`, без схемы БД): `peer_pull`/`peer_push` после проверки подписи вызывают `sync::note_inbound`. На карте у
   ребра `family` новое поле `last_inbound_ago` (входит и в `last_contact_ago`); статус `ok`, если входящий запрос
   свежий (≤ max(900 с, 2 интервала)) и либо пришёл после нашей последней попытки, либо свежей исходящей связи нет
   вовсе (CGNAT: не «мигает» ok/failing между попытками). Если наша неудача новее входящего, а исходящая связь недавно
   была — `failing` (устройство пропало). После перезапуска узла — пусто до первого входящего запроса.
4. **`remember_peers`.** Не трогает свою строку и устройства с недавним прямым подтверждением адреса (`address_at`:
   устройство само прислало `listen_url` или исходящая синхронизация по адресу из `devices` получила ответ;
   свежесть — `sync::direct_address_fresh_secs`, как на карте). При смене автоадреса своя строка `devices` приводится к
   новому адресу всегда (`UPDATE … WHERE COALESCE(address,'')<>new`), даже если там был устаревший чужой.
5. **UPnP после смены адреса.** `spawn_advertise_refresh`: если адрес сменился и `reach_enabled`, вызывается
   `reach::refresh` (проброс для нового адреса). Замки базы и состояния — только внутри синхронных функций до `await`.
   В тесте вместо UPnP — подменное действие (`spawn_advertise_refresh_with`), чтобы не трогать роутер разработчика.
6. **Отношение соседа.** `relation: family` — только если device_id из анонса есть в `devices` своей семьи и не
   отозван (активные показаны как устройства семьи, значит на деле — ждущие одобрения); совпадение network_id в UDP и
   отозванное — `other`.
7. **`last_failed` контакта** — только свои сообщения (`origin_device`), как очередь и повторы.
8. **`ready.ygg`.** Выбрана настоящая проверка (проще и честнее, чем менять `classify`/`advertised_publicly`):
   `transport_api::ygg_ready` — есть свой адрес 0200::/7 (`reach::yggdrasil_address`: UDP `connect` к `[200::1]`, ОС
   выбирает источник по маршруту демона Yggdrasil; пакеты не уходят) и peer-порт слушает IPv6. Узел ходит в Yggdrasil
   обычными HTTP-запросами через интерфейс демона, поэтому при запущенном демоне транспорт действительно работает.
   `is_ready(t, ygg_ready)`; Tor — всегда `false`. `classify` по-прежнему называет адрес 0200::/7 `ygg` (это вид адреса,
   а не обещание), ручной Ygg-адрес владельца по-прежнему открывает интернет (его решение).
9. **Мелочи.** `localhost`/`*.localhost` → `same_computer`; IPv6 с зоной (`%25eth0`, `%eth0`) разбирается
   (`reach::without_ipv6_zone`, `reach::url_host_ip` — общие для `classify`, `host_ip`, `advertised_publicly`); зарезервированные
   IPv4 на карте — `lan`; лишний `clone` в `netdiag::collect` убран; `reach::refresh_advertise` без вызовов удалён.
   Вне списка ревью: `api.rs` (две строки `note_inbound` в `peer_pull`/`peer_push`) и `netdiag.rs` (поле `advertise_auto`).

Тесты: `reach::tests` — `next_advertise_decisions` (та же сеть, нет сети, VPN с прежним адресом на машине, адрес ушёл,
частный→публичный, публичный→публичный/частный, CLAT, loopback, IPv6/https, зона, настоящая `ip_assigned_locally`),
`auto_detected_public_address_does_not_open_internet` (`dos_guard` 200/403 и `external_allowed`: ручной публичный
IPv4/IPv6 — интернет да; автоадрес — нет; посредник семьи/друзей и «Доступ снаружи» — да),
`auto_advertise_follows_network_change` (+VPN, своя строка с устаревшим адресом, удержание публичного с одной записью
в журнале без адресов), `background_refresh_…` (+UPnP-действие только при `reach_enabled` и только при смене),
`public_address_checks`/`local_sources_…`/`advertised_public_address_detection` (зарезервированные, зона).
`topology::tests` +2: `inbound_pull_counts_as_link_for_device_behind_nat`, `nearby_relation_by_known_device_and_failures_only_own`;
классификация (+localhost, зона, CLAT). `sync::tests::remember_peers_keeps_rows_known_first_hand`.
`netdiag::tests::advertise_url_public_private_loopback` (+автоадрес). `transport_api` — `ready.ygg` по проверке.
`tests/mvp1.rs`: новый `network_topology_counts_inbound_sync_from_unreachable_device` (B объявляет недоступный адрес,
сам тянет с A, A к B не пробивается — на карте A `ok`, `online: true`, `last_inbound_ago`); в
`network_topology_reflects_…` до своей синхронизации A теперь `ok` (B тянул данные при присоединении), после выключения B —
по-прежнему `failing`.

Не исправлено / не проверено: настоящий VPN и настоящий демон Yggdrasil (проверки адресов — через ОС, в тестах
подменялись или проверялись только loopback/документационный адрес); `ip_assigned_locally` на Linux с
`ip_nonlocal_bind=1` всегда истинна (адрес тогда не сменится, пока маршрут не вернётся — безопасная сторона); UPnP после
смены адреса — подменным действием, не на роутере; Android — только по коду. Входящие признаки в памяти: после
перезапуска узла карта до первого входящего запроса показывает только свои попытки.

_(заполняется по мере выполнения блоков)_
