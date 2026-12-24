# Блок 6 (А6) — клиент посредника из друзей и соседей: отчёт (проверено на эмуляторе)

Дата: 2026-12-23. Эмулятор `dpp_test` (Android 16, API 36), debug-APK 0.2.9
(`android/app/build/outputs/apk/debug/app-debug.apk`). Код в этом заходе не менялся: клиент посредника
и контракт уже реализованы в `src/tunnel.rs` (`contact_poll`, `contact_reply`, `forward`, `poll_contact_hub`,
подпись ключом семьи контакта через `contacts::post_to`/`authenticate_relay_user`), сервис — существующий
foreground `DppService`. Проверено, что в `libdpp.so` (x86_64) есть `contact/poll` и `contact/reply`.

## Стенд

- Эмулятор: приложение установлено, `DppService` в foreground (`specialUse`), локальный API — `adb forward tcp:13900 tcp:3900`,
  заголовок `x-dpp-token` из `files/dpp/ui-session.json` (токен меняется после перезапуска приложения).
- ПК-узлы (`target/tmp/android-e2e/a6/`): `Hub-LAN` (локальный 3911 / peer 4011, `--advertise-url http://<LAN-IP хоста>:4011`),
  `Stranger` (3920/4020). Первый хаб `Hub-sosed` (3910/4010) объявлял `--advertise-url http://10.0.2.2:4010` —
  шлюз эмулятора: эмулятор его видит, но узел на хосте — нет, и `contacts::deliver` отбрасывает недоступный адрес
  (`reachable_quickly`) → HTTP 502 `contact is unreachable`. Для стенда адрес хаба должен быть LAN IP хоста
  (`<LAN-IP хоста>`), доступный обеим сторонам.

## Проверено на эмуляторе

1. Android: `POST /api/network/create` («A6 net»); запрос контакта по коду `Hub-LAN` → на хабе `accept` + `promote friend`
   → на Android `refresh` → `status: friend`.
2. Android: `POST /api/tunnel {"client": true}`; `Hub-LAN`: `{"hub_contacts": true}`. После перезапуска приложения
   `GET /api/tunnel` → `connected_contact_hubs: ["<id хаба>"]` (подключение за ~10 с).
3. Контактный код Android: `["http://10.0.2.16:4000", "http://<LAN-IP хоста>:4011/t/c-<id>"]`
   — relay-адрес посредника.
4. Прямой адрес Android `http://10.0.2.16:4000` с хоста недоступен (curl → `000`), т.е. доставка шла через посредника.
5. `Stranger`: `POST /api/contacts/request` с кодом Android и `intro` → HTTP 200 (~3–4 с); на Android `GET /api/contacts` —
   входящий контакт `Stranger net`, `status: guest`, `intro` совпадает. Повторено 5 раз (до фона, в фоне, в Doze, в экономии).

## Фон, Doze, батарея

- HOME + `KEYCODE_SLEEP` (экран `Asleep`): `DppService` `isForeground=true`, процесс жив, запрос через посредника → HTTP 200
  (3.7 с), `intro` на Android обновился.
- Doze: в образе был выключен (`mDeepEnabled=false`); включено `cmd deviceidle enable deep`/`light`,
  `dumpsys battery unplug`, `cmd deviceidle force-idle deep` → `deep=IDLE`, `screen=false`, `charging=false`;
  запрос через посредника → HTTP 200 (3.4 с), `intro` обновился.
- Экономия батареи: `settings put global low_power 1` → `/api/platform`: `battery {"low_power": true, "percent": -1}`;
  запрос через посредника → HTTP 200 (3.4 с), `intro` обновился.
- `dumpsys power`: `Wake Locks: size=0`, partial wakelock за замер 673 мс; будильников у приложения нет.
  `batterystats` (1 м 28 с на батарее): Power save mode 28 с, Device full idling 52.8 с, WiFi Multicast wakelock 1 м 28 с
  (MulticastLock держит `DppService`), Discharge 0 мАч. `logcat`: `FATAL EXCEPTION` нет.
- Настройки возвращены: `low_power 0`, `dumpsys battery reset`, экран разбужен, `cmd deviceidle unforce`.

## Замечания (не исправлялось, вне зоны пула или отдельное решение)

1. `tunnel::maintenance`/`poll_contact_hub` не проверяют `android::peer_allowed()`/`heavy_tasks_ok()` и не учитывают
   `low_power`: долгий опрос идёт и в экономии батареи, и в Doze, и (по коду) на лимитной сети без разрешения.
   Подтверждено: запросы через посредника в Doze и в `low_power` доходили. Правка — в `src/tunnel.rs` + хелпер
   в `src/android.rs`.
2. `contacts::refresh` обновляет только статус, адреса контакта не перечитываются: после смены адреса/объявления хаба
   Android продолжает опрашивать старый адрес. В стенде контакт пришлось пересоздать по новому коду хаба
   (запись `family_contacts` в БД Android, созданной до смены адреса, удалена; БД приложения при этом пересоздана с нуля,
   затем контакт создан обычным `POST /api/contacts/request`).
3. `DppService` постоянно держит `MulticastLock` (WiFi Multicast wakelock = 100% времени замера) — на реальном Wi-Fi
   может влиять на расход. Не менял.

## Не проверено

- Реальное устройство (только эмулятор x86_64), arm64-сборка.
- Лимитная сеть (metered) и выключенный peer API в настройках Android.
- Длительный расход батареи на реальном Wi-Fi/GSM.

## Файлы

- Изменены только `docs/plans/android-report-l.md` и `docs/plans/mlai-work-pool-plan-2026-12-23.md`; код не менялся.
- Не закоммичено (коммит и пуш — агент Sonnet / владелец).
