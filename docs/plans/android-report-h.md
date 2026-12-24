# Отчёт А2 — сканер QR приглашения в семью

Дата: 2026-12-23. План: `docs/plans/mlai-work-pool-plan-2026-12-23.md` (Блок 2), источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А2).

## Что сделано

- `android/app/src/main/kotlin/com/dpp/multistation/QrScannerActivity.kt`
  - Принимает оба вида кодов: приглашение `dpp://invite/<base64url(json)>[.network_key]` и контакт `dppc2.…`
    (`handleText`, :218). Формат приглашения — как в `src/sync.rs` (`encode_invite`/`decode_invite`): base64url без
    паддинга, проверяются непустые `network_id`, `invite_secret`, `url` (`parseInvite`, :297); опциональный суффикс
    `.network_key` (длина ≥ 16 и в левой части нет точки) отрезается перед декодированием.
  - Срок действия: `expires_at <= now` (сек) → «Срок действия приглашения истёк — попросите владельца семьи показать
    новый код», код не принимается, анализатор возобновляет сканирование.
  - Описание распознанного приглашения (`describeInvite`, :337): название семьи, адрес узла, «Действует до …»
    (локальные дата/время). Для контакта — прежний вид (`describeContact`, :368).
  - Ручной ввод и «Вставить из буфера» работают для обоих видов; подсказка поля ввода — `dpp://invite/… или dppc2.…`.
  - Результат: `Intent` с `EXTRA_CODE = "code"` (полный код, включая `.network_key`) и `EXTRA_KIND = "kind"`
    (`"invite"` / `"contact"`). `EXTRA_MODE = "invite"` (`MODE_INVITE`) — сканер принимает только приглашение
    (используется кнопкой веба «Сканировать приглашение»).
  - `reject` (:256) очищает ранее принятый код, чтобы «Готово» не вернуло устаревший результат после неверного ввода.

- `android/app/src/main/kotlin/com/dpp/multistation/MainActivity.kt`
  - JS-мост `window.__dppScanner` (`ScannerBridge`, :286; регистрация :184):
    - `__dppScanner.scan()` — открыть сканер (оба вида кодов);
    - `__dppScanner.scanInvite()` — открыть сканер в режиме приглашения.
  - Результат сканера (`onActivityResult`, `REQ_SCAN = 15`, :273) и deep link `dpp://invite/…`
    (`ACTION_VIEW`, `handleDeepLink`, :307; `onNewIntent`, :216 — `MainActivity` уже `singleTask`) передаются в веб
    через `deliverScan` (:318): `window.__dppLastScan = { kind, code }`, событие
    `window.dispatchEvent(new CustomEvent('dpp:scan', { detail: { kind, code } }))`, и если веб задал
    `window.__dppOnScan = function(detail){}` — вызов его (удобно, если событие подписали после загрузки).
    Если страница ещё не загрузилась (`onPageFinished` не было), результат ждёт в `pendingScan` и доставляется после
    загрузки.
  - Для приглашения (`kind === "invite"`) дополнительно выполняется `inviteFillJs` (:336): открывает раздел
    «Сеть и каналы» / «Network & Channels» (клик по кнопке навигации с таким текстом, либо `[data-nav="network"]`),
    ждёт до 6 с появления `[data-testid="family-join"] input`, подставляет код нативным сеттером
    `HTMLInputElement.prototype.value` + события `input`/`change` (для React-формы `FamilyPanel.tsx`), прокручивает и
    фокусирует поле. Если формы нет (узел уже в семье) — остаётся только событие `dpp:scan`.
  - Исправлено замечание авто-проверки: шаг прогресса копирования/скачивания вынесен в `PROGRESS_STEP = 5`
    (`if (lastPct < 0 || pct - lastPct >= PROGRESS_STEP)`, :624).

- `android/app/src/main/kotlin/com/dpp/multistation/SettingsActivity.kt` — подпись кнопки сканера и результат
  `onActivityResult` учитывают вид кода: для приглашения — «Распознано приглашение в семью (скопировано в буфер): …»,
  в буфер кладётся полный код.

- `android/app/src/main/AndroidManifest.xml` — у `MainActivity` добавлен intent-filter `VIEW` + `DEFAULT` + `BROWSABLE`
  для `dpp://invite/…` (приложение открывается по ссылке-приглашению и подставляет код в форму).

## Контракт с вебом (предложение)

1. Кнопка «Сканировать приглашение» в форме «Войти в существующую семью» (`web/src/components/FamilyPanel.tsx`,
   ветка `!hasNetwork`, секция `data-testid="family-join"`):
   `if (window.__dppScanner) window.__dppScanner.scanInvite()` (на Android WebView мост есть, в браузере — нет).
   Для универсального сканера кода контакта — `window.__dppScanner.scan()`.
2. Результат сканирования веб получает так:
   - событие `dpp:scan` на `window` с `detail = { kind: 'invite' | 'contact', code: string }`;
   - или, если удобнее, заранее задать `window.__dppOnScan = (detail) => { … }` — мост вызовет его, если функция есть;
   - `window.__dppLastScan` хранит последний результат (до перезагрузки страницы).
   Пример подписки:
   ```js
   useEffect(() => {
     window.__dppOnScan = (d) => { if (d.kind === 'invite') setJoinCode(d.code); };
     return () => { delete window.__dppOnScan; };
   }, []);
   ```
3. Для `kind === 'invite'` Android сам открывает «Сеть и каналы» → «Семья» и подставляет `code` в
   `[data-testid="family-join"] input`. Важно сохранить в разметке `data-testid="family-join"` на секции с формой и
   `<input>` внутри неё, а также текст кнопки навигации «Сеть и каналы» / «Network & Channels» (или добавить
   `data-nav="network"` на кнопку — тогда поиск по тексту не нужен).
4. Deep link `dpp://invite/<код>` ведёт себя так же, как `kind === 'invite'` (открывает форму с подставленным кодом).

## Проверки

- Веб и полная пересборка (2026-12-23, второй заход Блока 2):
  - `web`: `npm run lint` (`tsc --noEmit` + `qr.selfcheck.mjs` — 679 проверок) — ок; `npm run build` — ок
    (`dist/assets/index-P8jna9x6.js`, 901.23 kB).
  - `bash scripts/build_android_lib.sh all` — ок (4m14s): `libdpp.so` для arm64 и x86_64 пересобраны со встроенной
    новой `web/dist`.
  - `bash scripts/build_android_apk.sh --debug --skip-native` — **BUILD SUCCESSFUL** (1m17s);
    `dist/MultiStation-0.2.9-android.apk` — 60 287 631 байт, 13:29; размер установленного на эмуляторе пакета —
    60 287 631 (`adb shell stat`).
- Сборка (первый заход): `bash scripts/build_android_apk.sh --debug --skip-native` — **BUILD SUCCESSFUL**;
  `dist/MultiStation-0.2.9-android.apk` (45 415 711 байт, 12:40) с `lib/x86_64/libdpp.so` (13 253 816) и
  `lib/arm64-v8a/libdpp.so` (12 434 576). Замечание: после очистки `target/` APK, собранный с `--skip-native` без
  `libdpp.so`, падал при старте (`UnsatisfiedLinkError`); библиотеки восстановлены из
  `android/app/build/intermediates/merged_jni_libs/release/mergeReleaseJniFolders/out/` в
  `target/{x86_64,aarch64}-linux-android/release/`.
- Эмулятор `dpp_test` (x86_64, API 36), APK установлен (`adb install -r`), данные приложения очищены, WebView
  проверялся по CDP (`webview_devtools_remote_<pid>` → `adb forward tcp:9222`). Проверено:
  1. `window.__dppScanner.scanInvite()` → `QrScannerActivity` в режиме «только приглашение»; ручной ввод кода-приглашения
     (135 симв.) → «Приглашение в семью распознано» + описание «Приглашение в семью «A» / Адрес узла: u / Действует до:
     24.12.2026 12:22» → «Готово» → в вебе `window.__dppLastScan = {kind:'invite', code, 135}`, событие `dpp:scan`
     пришло, активна кнопка «Сеть и каналы», поле формы входа в семью заполнено этим кодом (135 симв.) и в фокусе.
  2. Истёкший код (196 симв., `expires_at` в прошлом) → «Срок действия приглашения истёк — попросите владельца семьи
     показать новый код»; «Готово» → отмена, `__dppLastScan`, счётчик событий и поле формы не изменились.
  3. Битый код `dpp://invite/zzz` → «Это не приглашение в семью (dpp://invite/…): код повреждён или в нём нет
     обязательных полей» (на сборке с тем же кодом разбора).
  4. `__dppScanner.scan()` → ручной ввод `dppc2.…` (114 симв.) → «Код распознан» + описание (адреса семьи, ключ
     контактов) → «Готово» → `__dppLastScan.kind = 'contact'`, событие `contact:114`; поле приглашения не тронуто.
  5. `scanInvite()` + `dppc2.…` → «Это код контакта (dppc2.…), а нужен код приглашения в семью dpp://invite/…» — не
     принимается.
  6. Deep link `adb shell am start -a android.intent.action.VIEW -d 'dpp://invite/<444>' com.dpp.multistation` →
     `onNewIntent` (`singleTask`) → `kind=invite`, длина 444, событие `invite:444`, поле формы заполнено (444).
  7. Код v19 (615 симв.) вручную в `scanInvite()` → распознан («Приглашение в семью «Family», адрес
     http://10.0.2.2:3900, до 24.12.2026 12:55») → «Готово» → событие `invite:615`, поле формы 615.
     Итоговый лог событий: `invite:135`, `contact:114`, `invite:444`, `invite:615`.
  8. Новая встроенная веб-UI (`FamilyPanel.tsx`, APK 13:29, `pm clear` + выдача разрешений): в «Сеть и каналы»
     видна кнопка «Сканировать QR-код» (`data-testid="family-scan"`, только при наличии
     `window.__dppScanner.scanInvite`; в обычном браузере скрыта). Нажатие открывает `QrScannerActivity` в режиме
     приглашения («Наведите камеру на QR-код приглашения в семью…»); ручной ввод приглашения 244 символа →
     «Приглашение в семью распознано» → «Готово» → поле «Присоединиться» заполнено: длина 244, совпадает с
     `__dppLastScan.code` (`eqLast: true`), в фокусе; `__dppOnScan` — `function`, `lastKind: invite`.
  9. Сканер из `SettingsActivity`: нативная кнопка «Настройки» в MainActivity → прокрутка →
     «ОТКРЫТЬ СКАНЕР QR-КОДА» → сканер общего режима → ручной ввод приглашения 244 символа → «Приглашение в семью
     распознано», описание «Приглашение в семью «E2E» / Адрес узла: http://10.0.2.2:3900 / Действует до:
     24.12.2026 13:44» → «Готово» → в настройках подпись «Распознано приглашение в семью (скопировано в буфер):
     dpp://invite/…».
- Особенности, найденные при проверке (учтены в коде):
  - встроенный в `libdpp.so` веб-интерфейс был старше текущего `web/dist` (в нём нет `data-testid="family-join"`),
    поэтому в `inviteFillJs` добавлен запасной поиск поля по placeholder `dpp://invite…`, aria-label «Код
    приглашения» и `Invite code`; в актуальном `web/dist` срабатывает первый селектор. Во втором заходе `web/dist`
    пересобран и вшит в новые `libdpp.so` и APK — встроенная UI соответствует `web/src`;
  - при холодном запуске форма появлялась позже 6 с — окно ожидания увеличено до 15 с (150 × 100 мс);
  - `adb shell input text` на этом Android асинхронно теряет хвост длинной строки — ввод в тесте делался частями по
    45 символов с паузами (к самому приложению отношения не имеет).
- QR версий 16–19: `web/src/lib/qr.ts` (`encodeQr`) сгенерировал приглашения длиной 444 / 497 / 551 / 615 символов —
  версии 16 / 17 / 18 / 19; для каждого построено изображение 1280×720 и 390×844 (масштаб 6 и 3 px/модуль, тихая зона
  4 модуля, фон «экрана» 236). Декодер: ZXing core 3.6.0 — `PlanarYUVLuminanceSource` + `HybridBinarizer` +
  `MultiFormatReader` с hints `POSSIBLE_FORMATS=QR_CODE`, `TRY_HARDER=true` (тот же пайплайн, что в `QrAnalyzer`).
  Результат: 8 из 8 изображений декодированы, текст совпал с исходным кодом побайтно.
  Не проверено: реальное сканирование камерой с экрана монитора — камера headless-эмулятора отдаёт чёрный кадр;
  вместо этого проверено декодирование тех же изображений тем же ZXing-пайплайном.
- Сценарий сканера из `SettingsActivity` после правок подписи/вида кода перепроверен — см. п. 9.

## Что осталось

- Реальное сканирование камерой с экрана (headless-эмулятор отдаёт чёрный кадр) — не проверено; декодирование
  тех же изображений ZXing-пайплайном проверено (8/8).
- Playwright-e2e веба для кнопки «Сканировать QR-код» не запускались (в браузере кнопка скрыта: нет
  `__dppScanner`); проверено `npm run lint` и `npm run build`, поведение — на эмуляторе (п. 8).
- Находка из А1 (вне зоны): `src/api.rs:385` `permissions-policy: camera=(), microphone=(), geolocation=()` мешает
  `getUserMedia` на страницах узла.
- Хостовая сборка Rust: `cargo check --offline --lib` — ок (3 предупреждения, 0.41 с) после того, как другой
  агент закоммитил `src/netdiag.rs` (`7ae1a7f`); ранее в этот день она падала на его незаконченных правках.

Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).
