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
- [ ] **Блок 2. Сеть: движок диагностики** (`src/netdiag.rs`, `GET /api/network/diagnose`, коды
  `ok|warn|fail|unknown`, `condition` из проверок; S–M).
- [ ] **Блок 3. Сеть: автопомощь и карта сети** (`GET /api/network/topology`, `READY_TRANSPORTS` без
  `proxy_tunnel`, правило брандмауэра через UAC-помощник блока 5, `refresh_advertise` при смене сети; M).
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

_(заполняется по мере выполнения блоков)_
