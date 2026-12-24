# Отчёт А7 — рекомендации по месту (Android)

Дата: 2026-12-23. Источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А7), план: `docs/plans/wave-5-blocks-2026-12-23.md`
(блок 22, волна 5).

## Что сделано

- `android/app/src/main/kotlin/com/dpp/multistation/StorageAdvisor.kt` (новый) — расчёты без сети и без изменений на диске:
  - отчёт о занятом месте: `StatFs` (занято/всего/свободно), MediaStore Images/Video/Downloads (размер и число файлов),
    папки WhatsApp/Telegram по bucket (только фото и видео из медиатеки), число установленных приложений и их размер
    через `StorageStatsManager.queryStatsForUid` (только при выданном доступе «Статистика использования», иначе —
    строка «размер требует доступ…» и оговорка). На Android 10+ сторонние загрузки через MediaStore не видны — в
    отчёте прямо написано, что учитываются только файлы самого MultiStation. Строки с `size IS NULL` (папки в
    Download) пропускаются;
  - давно не открытые приложения: `UsageStatsManager.queryUsageStats(INTERVAL_DAILY, за 400 дней)`, порог 90 дней,
    до 10 приложений, сортировка по размеру, только запускаемые пользователем и непустые по размеру, своё приложение
    исключено; без доступа — пусто и кнопка системного экрана «Статистика использования»;
  - дубликаты фото/видео/загрузок: группировка по размеру, затем SHA-256 (потоково, с отменой); группы от 2 файлов,
    сортировка по возможной экономии, внутри группы — по дате/имени.
- `android/app/src/main/kotlin/com/dpp/multistation/StorageAdvisorActivity.kt` (новый) — экран из трёх карточек:
  - заголовок «Рекомендации по месту» и дисклеймер: всё считается на телефоне, MultiStation ничего не удаляет сам;
    кэш чужих приложений, «ускорители» и «очистить всё» здесь не делаются. В футере: разрешения запрашиваются только
    по нажатию кнопок на экране; перенос медиа на домашний узел и упорядочивание папок — в следующих версиях;
  - раздел 1 «Отчёт о занятом месте»: «Построить отчёт»; без медиа-разрешения сначала системный запрос
    (READ_MEDIA_IMAGES/VIDEO), расчёт продолжается после ответа; при отказе — честные нули по медиа и оговорка; при
    частичном доступе — отдельная оговорка; расчёт в фоновом потоке;
  - раздел 2 «Давно не открытые приложения»: без доступа — «Открыть «Статистика использования»» (`ACTION_USAGE_ACCESS_SETTINGS`,
    на API 29+ с пакетом), «Обновить список»; в строках — «не открывали … · занимает …» и кнопка «Открыть сведения о
    приложении» (`ACTION_APPLICATION_DETAILS_SETTINGS`); удаления/отключения приложений в приложении нет; `onResume`
    обновляет раздел при смене доступа и после возврата из сведений;
  - раздел 3 «Дубликаты фото, видео и загрузок»: «Найти дубликаты» (фоновый поток, «Отменить» останавливает SHA-256),
    группы с чекбоксами; по умолчанию один файл остаётся (`kept`, чекбокс отключён), остальные отмечены; «Оставить
    этот» меняет пометки местами; удаление — только на Android 11+ кнопкой «Удалить отмеченные через системное
    подтверждение (N)» → `MediaStore.createDeleteRequest` → системный диалог; на Android ≤10 кнопки нет, в тексте
    сказано про ручное удаление; после подтверждения — «Система удалила выбранные файлы: N. MultiStation сам ничего не
    удалял.», после отмены — «Удаление отменено в системном окне — ничего не удалено.»;
  - свой обработчик window insets (сверху и снизу; API 30+ `WindowInsets.Type.systemBars()`, ниже — deprecated inset):
    заголовок не заходит под статус-бар, низ не прячется под навигацию; `onDestroy` отменяет скан и закрывает executor.
- `android/app/src/main/kotlin/com/dpp/multistation/SettingsActivity.kt` — после блока QR-сканера добавлены пояснение и
  кнопка «Открыть «Рекомендации по месту»».
- `android/app/src/main/AndroidManifest.xml` — `<uses-permission android:name="android.permission.PACKAGE_USAGE_STATS"
  tools:ignore="ProtectedPermissions" />` (доступ включается пользователем в настройках, не запрашивается диалогом) и
  активность `.StorageAdvisorActivity` (`exported="false"`).
- Версия не менялась (`0.2.9`); `dist/` не перезаписывался.

## Проверка

- Базовый прогон до правок: `./gradlew --no-daemon --offline :app:testDebugUnitTest` — `NO-SOURCE` (юнит-тестов в
  `android/` нет).
- Сборка: `./gradlew --no-daemon --offline -x copyNativeLibs assembleDebug` — `BUILD SUCCESSFUL`. Флаг `-x` потому, что
  `target/` занят оркестратором: `libdpp.so` для x86_64 собран в отдельный `CARGO_TARGET_DIR` вне репозитория (env из
  `scripts/build_android_lib.sh`, `cargo build --release --offline --lib --target x86_64-linux-android`) и положен в
  `android/app/build/jniLibs/x86_64/`; временный `CARGO_TARGET_DIR` удалён. arm64-v8a в этой сборке нет.
- Эмулятор `dpp_test` (Android 16, API 36, x86_64, 320×640 mdpi), установлен debug-APK (`adb install -r`):
  - вход: MainActivity → «НАСТРОЙКИ» → «ОТКРЫТЬ «РЕКОМЕНДАЦИИ ПО МЕСТУ»» → `StorageAdvisorActivity`; заголовок ниже
    статус-бара, низ не перекрыт навигационной панелью.
  - отчёт (медиа-права и доступ к статистике выданы): «Память: занято 529 МБ из 5,8 ГБ · свободно 5,3 ГБ; Приложения:
    66,2 МБ · установлено 80 шт.; Фото: 404 КБ · 4 файла; Видео: 38,3 КБ · 1 файл; Загрузки: 0 Б · 0 файлов; В Android
    10+ чужие загрузки не видны приложению через MediaStore…; Telegram (фото и видео): 7,5 КБ · 1 файл». Подложенные
    в `/sdcard/Download` чужие `dl1.txt` и `sub/dl2.txt` в загрузки не попали — оговорка это объясняет; WhatsApp
    учитывался после подкладки `wa1.png` в его папку и исчез после удаления этого файла.
  - без доступа к статистике: «Приложения: установлено 80 шт.; размер требует доступ «Статистика использования»»;
    кнопка открыла `com.android.settings/.Settings$AppUsageAccessSettingsActivity`; после
    `adb shell appops set com.dpp.multistation GET_USAGE_STATS allow` и возврата отчёт показал «Приложения: 66,2 МБ ·
    установлено 80 шт.».
  - раздел 2: «Не открывали больше 3 месяцев: 3 (показаны самые крупные)»: SIM Toolkit 1,3 МБ, Messaging 256 КБ,
    System Tracing 116 КБ («не открывали больше года (или ни разу)»); «Открыть сведения о приложении» →
    `com.android.settings/.spa.SpaActivity`, после возврата список на месте; «Обновить список» перезагружает.
  - дубликаты: тестовые файлы (2 пары одинаковых фото, дубль видео, дубль в папке WhatsApp) → «Найдено групп
    дубликатов: 3; проверено 6 файлов-кандидатов»; в группе kept отключён («остаётся, не удаляется»), остальные
    отмечены; «Оставить этот» у второго файла меняет пометки местами (старый kept становится отмеченным, новый —
    «остаётся»), счётчик остаётся 3 → «Удалить отмеченные через системное подтверждение (3)».
  - системный диалог: `MediaStore.createDeleteRequest` открыл
    `com.android.providers.media.module/com.android.providers.media.PermissionActivity` с «Allow MultiStation to delete
    3 items?» (DENY/ALLOW). ALLOW → «Система удалила выбранные файлы: 3. MultiStation сам ничего не удалял.»; `ls`:
    удалены ровно отмеченные `dup-a.png`, `vid2.mp4`, `wa1.png`, остальные (`dup-b.png`, `vid1.mp4`, `tg1.png`,
    `uniq-c.png`) на месте. DENY (на следующем дубле) → «Удаление отменено в системном окне — ничего не удалено.»,
    файлы на месте.
  - медиа-разрешения: после `pm revoke` READ_MEDIA_IMAGES/VIDEO/VISUAL_USER_SELECTED экран открылся без запроса;
    «Построить отчёт» → системный диалог «Allow MultiStation to access photos and videos on this device?» (ALLOW LIMITED
    ACCESS / ALLOW ALL / DON’T ALLOW); DON’T ALLOW → «Фото: 0 Б · 0 файлов …» и оговорка «Фото, видео, загрузки и
    папки мессенджеров не посчитаны: нет доступа к фото и видео.»; ALLOW ALL → права granted, отчёт снова с файлами.
  - `adb logcat -b crash`: новых `FATAL EXCEPTION` нет.
- Скриншоты финального APK (320×640, светлая тема, ru):
  `docs/ui/screenshots/ru/light-meadow/android/storage-advisor.png`, `storage-advisor-report.png`,
  `storage-advisor-idle.png`, `storage-advisor-duplicates.png`, `storage-advisor-delete-dialog.png`,
  `storage-advisor-delete-denied.png`.

## Не проверено

- Android 10 и ниже (API < 30): скрытие кнопки удаления, текст про ручное удаление и ветка Downloads через
  `Environment.DIRECTORY_DOWNLOADS` — только по коду; на эмуляторе API 36 не гонялись.
- Частичный доступ к медиа (ALLOW LIMITED ACCESS) — не выбирался; оговорка в отчёте для него есть.
- arm64-v8a в проверочной сборке отсутствует (собран только x86_64 под эмулятор); для выпуска нужен штатный
  `scripts/build_android_apk.sh` (обе ABI). `dist/MultiStation-0.2.9-android.apk` не перезаписывался — это старый APK
  без А7.

## Примечания

- Вынесено на потом (не входит в версию 1): перенос медиа на домашний узел, упорядочивание добавленных папок — в
  футере экрана это сказано («в следующих версиях»).
- Изменения в рабочей копии, не закоммичены (коммит и пуш — агент Sonnet / владелец).

## Проверка непроверенного (2026-12-23, вечер)

### Частичный доступ (ALLOW LIMITED ACCESS) — проверено на эмуляторе API 36

- Разрешения сняты (`pm revoke READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`, `READ_MEDIA_VISUAL_USER_SELECTED`), вход
  MainActivity → «НАСТРОЙКИ» → «ОТКРЫТЬ «РЕКОМЕНДАЦИИ ПО МЕСТУ»» → «Построить отчёт» → системный диалог
  «Allow MultiStation to access photos and videos on this device?» → «ALLOW LIMITED ACCESS» → системный выборщик →
  отмечено 1 фото → «Allow (1)».
- Отчёт построен: «Фото: 7,5 КБ · 1 файл» (учтено только отмеченное фото), в отчёте оговорка «Выбран частичный доступ
  к фото и видео — учтены только отмеченные файлы.».
- `dumpsys package`: `READ_MEDIA_VISUAL_USER_SELECTED: granted=true`, `READ_MEDIA_IMAGES` и `READ_MEDIA_VIDEO`:
  `granted=false` (как и положено при частичном доступе).
- `adb logcat -b crash`: новых `FATAL EXCEPTION` нет.
- Скриншот: `docs/ui/screenshots/ru/light-meadow/android/storage-advisor-partial.png`.

### arm64-v8a — проверено

- `bash scripts/build_android_lib.sh all`: цель `aarch64-linux-android` собрана (release, 13 747 696 байт; ELF
  64-bit, `e_machine` 183 = AArch64).
- `./gradlew --no-daemon --offline -x copyNativeLibs assembleDebug` (собранная arm64-библиотека положена в
  `android/app/build/jniLibs/arm64-v8a/`, `x86_64` там уже лежала от проверочной сборки А7): `app-debug.apk` содержит
  `lib/arm64-v8a/libdpp.so` (ELF AArch64) и `lib/x86_64/libdpp.so`.
- `./gradlew --no-daemon --offline -x copyNativeLibs assembleRelease` (без подписи): `app-release-unsigned.apk` тоже
  содержит обе ABI.
- `dist/MultiStation-0.2.9-android.apk` не перезаписывался.
- Оговорка: `x86_64`-цель в этом прогоне не пересобралась — во время сборки в рабочей копии появились чужие правки
  (см. ниже), из-за которых дерево временно не компилируется. Сборка `aarch64` завершилась до них; `x86_64` в APK —
  от проверочной сборки А7 (19:17).

### Android 10 и ниже (API < 30) — по-прежнему только по коду

Эмулятора с API ≤ 29 нет: установлен только образ `android-36`, AVD один — `dpp_test`. По коду все места закрыты
проверками версии:
- `StorageAdvisorActivity.kt:120` — insets: на API < 30 `systemWindowInsetTop/Bottom`, на API 30+
  `WindowInsets.Type.systemBars()`.
- `StorageAdvisorActivity.kt:542` — кнопка удаления дубликатов видна только на API 30+; на API < 30 скрыта и показан
  текст «Удаление дубликатов доступно на Android 11 и новее… удалите вручную»; `:553` — `confirmDeleteSelected`
  выходит сразу на API < 30.
- `StorageAdvisorActivity.kt:592` — частичный доступ (`UPSIDE_DOWN_CAKE`, API 34+) на старых API не определяется
  (`false`).
- `StorageAdvisor.kt:89` — `hasUsageAccess`: `unsafeCheckOpNoThrow` на API 29+, `checkOpNoThrow` ниже.
- `StorageAdvisor.kt:332` — `queryDownloads`: `MediaStore.Downloads` на API 29+, ниже — `legacyDownloads()` через
  `Environment.DIRECTORY_DOWNLOADS`.
- `MediaStoreBridge.kt:32`, `:37` — права: API 34+ (`READ_MEDIA_*` + `VISUAL_USER_SELECTED`), API 33
  (`READ_MEDIA_*`), ниже — `READ_EXTERNAL_STORAGE`.

## Прочие проверки вечера 2026-12-23

- `cargo test --offline -- --test-threads=1`: lib 189, chat 18, mvp1 73, organizer 80, syshelp_status 1 — всего 361
  passed, 0 failed. Doc-тесты `dpp` упали компиляцией на `src/db.rs:740` (`cannot find helper in syshelp`) — это чужая
  незавершённая правка в рабочей копии (см. ниже), не код А7.
- Веб: `npm run lint` (tsc + qr selfcheck) и `npm run build` — ок.
- Браузер (Playwright MCP): 1280×800 — без переполнений/наложений/ошибок консоли; 390×844 — «Семейная станция» →
  «Открыть медиа» → «Локальный медиасервер», без переполнений и ошибок консоли.
- E2E (`web`, `npx playwright test` против release-узла с `dev-unofficial`): 110 из 111 прошли. Упал
  `features.spec.ts:175` («обновление из файла») — ждёт `dist/dpp-windows-x64.exe` из релизных ассетов 0.2.3, а их в
  `dist/` нет (релиз не собирался).
- Чужие правки во время прогона (не мои, не трогал): `src/syshelp/helper.rs` (новый, 20:14), `src/db.rs` (+8 строк,
  поля `syshelp_helper` типа `crate::syshelp::helper::HelperSlot`, 20:15) — волна 5, блок 5. Позже (20:38) автор
  правки объявил `pub mod helper;` в `src/syshelp.rs`, и `cargo check --offline` снова проходит (exit 0).
- `src/syshelp/helper.rs:250`: проверка конверта запроса `if obj.len() != 4 || ...` переписана через список полей
  (`let fields = ["v", "id", "op", "args"];` — все обязательны, лишних нет), поведение то же, магической `4` нет.
- `web/src/App.tsx:1509`: в мобильной шапке (< 1024 px) добавлен бренд «MultiStation · <раздел>»; `:1492` — пока
  открыто мобильное меню, основной контент скрыт (`inert` + `invisible`). После правок: 390×844 — `assert_text
  "MultiStation"` прошёл, меню → «Сеть и каналы» прошёл (0 наложений); 1280×800 — чисто. На 390×844 без меню
  остаётся 1 наложение — сампл «Полный офлайн (связи нет)» у нижней навигации (было и до правок).
- `cargo test --offline --lib --no-run` сейчас не собирается: `E0583 file not found for module tests` в
  `src/syshelp/helper.rs:37` — `src/syshelp/helper/tests.rs` ещё не написан (чужая незавершённая работа,
  `helper.rs` менялся в 20:42 и 20:50). Интеграционные цели при этом проходят (повтор 20:47–20:54): chat 18,
  mvp1 73, organizer 80, syshelp_status 1 — 0 failed; `cargo check --offline` — exit 0; `npm run lint`/`build` — exit 0.
