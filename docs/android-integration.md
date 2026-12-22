# Android-интеграция: сводка сделанного

По состоянию на 2026-12-21. Полные источники: ТЗ `docs/plans/android-tz.md`,
план `docs/plans/android-plan.md`, отчёты этапов `docs/plans/android-report-a.md` …
`android-report-f.md`. Коммиты: `c199ab5` (каркас, JNI-ядро, мост MediaStore),
`b7ed592` (0.2.4: QR-сканер, SAF, разрешения, отчёты B–F), `8c7bf98` (этап F:
доставка APK и установка по согласию), `fc91092` (ключ подписи владельца, видео
из MediaStore в медиатеке).

## Принятые решения владельца (2026-12-20)

- minSdk 26 (Android 8.0), targetSdk 36; applicationId `com.dpp.multistation`.
- Автозапуск после перезагрузки выключен по умолчанию, включается в настройках.
- Публикация APK — GitHub Releases; Google Play не планируется в первой версии.
- Уведомления в фоне — foreground-сервис без FCM и сервисов Google.
- Проверка узла — `GET /api/status` (не `/api/health`).
- Keystore создаёт и хранит владелец вне репозитория; в коде только отпечаток
  SHA-256 сертификата. Переменные окружения для подписи: `DPP_ANDROID_KEYSTORE`,
  `DPP_ANDROID_STORE_PASSWORD` (или `DPP_ANDROID_KEYSTORE_PASSWORD`),
  `DPP_ANDROID_KEY_PASSWORD`, `DPP_ANDROID_KEY_ALIAS` (по умолчанию `my-key-alias`).
- QR: CameraX 1.7.0 + ZXing core 3.6.0 (Apache 2.0, без сервисов Google),
  обязательный запасной путь — ручной ввод и вставка из буфера.
- Хранилище: сначала MediaStore только на чтение (фото и видео), затем SAF
  (`ACTION_OPEN_DOCUMENT_TREE`) для папок копий и обмена.

## Что сделано по этапам

### A. Сборка ядра под Android — закрыт
- `Cargo.toml`: `crate-type = ["cdylib", "rlib"]`; Rust-цели
  `aarch64-linux-android`, `x86_64-linux-android`.
- `src/android.rs` (525 строк) — JNI-точка входа `com.dpp.multistation.DppCore`
  без JNI-крейта: экспорт `Java_…` через `extern "system"`, работа со строками
  напрямую через таблицу JNIEnv. Не добавляет зависимостей.
- `scripts/build_android_lib.sh` — сборка `libdpp.so` под обе цели через NDK
  clang (`CARGO_TARGET_<TRIPLE>_LINKER`, `CC_<triple>`); результат: arm64 ≈ 11,8 МБ,
  x86_64 ≈ 12,6 МБ. На эмуляторе x86_64 узел отвечает на `GET /api/status`
  через `adb forward`.

### B. Каркас приложения — закрыт
- Gradle-проект `android/` (Kotlin, AndroidX). Версия в `build.gradle.kts` — 0.2.4.
- `DppService.kt` — foreground-сервис: грузит `libdpp.so`, запускает узел
  (`start(dataDir, port, peerPort, name)`), постоянное уведомление, каналы.
- `MainActivity.kt` — WebView только на `http://127.0.0.1:<порт>/…t=<токен>`;
  JS включён, файлы и `content://` в WebView выключены, внешние ссылки — во
  внешний браузер, «назад» — по истории WebView; отступ `applySystemBarInsets`
  под системную навигацию.
- `SettingsActivity.kt` — имя узла, порты, автозапуск, служебные действия.
- `BootReceiver.kt` — автозапуск после перезагрузки по настройке.
- Отладочный APK 0.2.4 собирается (`scripts/build_android_apk.sh --debug
  --skip-native`), ставится и работает на эмуляторе: `/api/status`,
  `/api/platform`, foreground-сервис.

### C. Платформа и разрешения — закрыт (частично не проверен на устройстве)
- `GET /api/platform` на Android: `os: "android"`, версия ядра, `os_version`,
  модель, SDK, сеть (лимитная/peer-разрешение), батарея; недоступное на Android
  помечается в UI.
- `src/media_bridge.rs` — мост к MediaStore (только чтение): идентификаторы
  `mediastore:<id>` и `content://` как непрозрачные строки; файл читается через
  `ContentResolver.openFileDescriptor` (`MediaStoreBridge.openFd`). Снимок
  медиатеки передаётся из Kotlin (`setMediaStore`), SAF-папка — `setSafFolder`.
- `MediaStoreBridge.kt` — запрос разрешений на фото/видео, снимок, `openFd`/`exists`.
- На эмуляторе проверены: платформа-эндпоинт, тестовое фото в `scan-suggest`
  и фоторамке, запрос разрешений. SAF-выбор папки, сетевые режимы и батарея —
  только код, на устройстве не проверены.

### D. Сеть и синхронизация — код готов, проверено частично
- `DppService.kt`: `WifiManager.MulticastLock` для обнаружения по UDP 43100;
  `ConnectivityManager` — смена сети, передача `setNetworkState` (лимитная сеть,
  `peer_allowed`); состояние батареи — `setPowerState`.
- `src/android.rs`: `peer_allowed()` — peer API слушает только в разрешённых
  сетях; `heavy_tasks_ok()` — тяжёлые задачи (скан, синхронизация) не запускаются
  на лимитной сети и при низком заряде (<15 % или режиме энергосбережения).
- На эмуляторе проверены получение `MulticastLock` и ответ peer API
  (`http://10.0.2.16:4000`, `GET /api/peer/health`). Реальный Wi-Fi, синхронизация
  с ПК в обе стороны, Doze — не проверены (нужны телефон и ПК в одной сети).

### E. Уведомления, геолокация, QR-сканер — код готов, проверено частично
- Каналы: `dpp_events` (важные, с вибрацией), `dpp_node` (постоянное уведомление
  сервиса), `dpp_silent`. Режимы «все / важные / тишина», тихие часы и отключение
  по типам — в ядре (`src/notifications.rs`); обвязка опрашивает
  `GET /api/notifications` каждые 15 с и не показывает события в режиме «тишина».
- Геолокация: опрос раз в 30 с и отправка в `/api/location/*` только при согласии.
- `QrScannerActivity.kt` — CameraX + ZXing, разбор кода контакта `dppc2.…`,
  запасной путь — ручной ввод/буфер; результат возвращается в `SettingsActivity`.
- На эмуляторе проверены: доставка уведомления (канал `dpp_events`), ручной ввод
  кода, возврат кода в настройки. Камера (headless-эмулятор без камеры),
  вибрация, тихие часы, геолокация — не проверены.

### F. Распространение и подпись — частично (остаток за владельцем)
- `scripts/build_android_apk.sh` — debug/release APK; автоматически поднимает
  JDK 17 из `%LOCALAPPDATA%\Android\jdk17`, копирует APK в
  `dist/MultiStation-<версия>-android.apk`, печатает SHA-256 сертификата
  (`apksigner`).
- `Signing.kt` — `OFFICIAL_CERT_SHA256` =
  `0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250`
  (сертификат владельца, алиас `my-key-alias`); несовпадение → плашка
  «Неофициальная сборка», состояние передаётся в ядро (`official_build()`),
  детские роли на неофициальной сборке недоступны (`release::self_check`).
- Доставка обновлений (`src/update.rs`, `src/update_share.rs`, `src/mirrors.rs`):
  ассет релиза на Android выбирается из подписанного манифеста по суффиксу
  `-android.apk` (GitHub, файл, соседний узел, зеркало — те же запасные пути,
  что у Windows); раздача установленного APK через `apk_path()`
  (`applicationInfo.sourceDir`, `DppCore.setApkPath`).
- Установка по согласию: `install_verified`/`install-staged`/`update/apply`
  сохраняют проверенный APK в `filesDir/dpp/update/install/` и зовут
  `InstallBridge.install` (JNI): системный установщик `ACTION_VIEW` через
  FileProvider (`authorities="${applicationId}.files"`, `res/xml/file_paths.xml`),
  разрешение `REQUEST_INSTALL_PACKAGES`; если установка из приложения запрещена —
  открывается системная настройка, API отвечает 403 с пояснением.
- `scripts/build_installer.ps1` сохраняет APK при очистке `dist` и включает его
  в подписанный манифест; `scripts/publish_mirrors.ps1` публикует APK вместе с
  остальными файлами. `web/src/components/OfflineUpdate.tsx` принимает `.exe,.apk,.json`.
- Фикс сборки: задача `copyNativeLibs` не имела входных файлов — Gradle считал её
  актуальной и в APK попадала старая `libdpp.so` (`UnsatisfiedLinkError`); входы
  добавлены.
- Проверено: `cargo test --offline` — 45 модульных (включая
  `android_staged_release_uses_apk_asset_from_manifest`,
  `android_asset_is_picked_by_suffix`) и 47 интеграционных, doc-тесты; `npm run
  build`; полная сборка APK — BUILD SUCCESSFUL; на эмуляторе APK ставится и
  работает, сервис в foreground.

## Архитектура (сводка)

- Ядро одно для всех ОС: `src/server.rs` (`dpp serve`/`dpp ui` и Android-обвязка),
  Android-специфика изолирована в `src/android.rs` (`#[cfg(target_os = "android")]`,
  подключается в `src/lib.rs:41`) и `src/media_bridge.rs`.
- JNI-мост без JNI-крейта; Kotlin вызывает только `DppCore`:
  `start/stop/token`, `setDeviceInfo`, `setNetworkState`, `setPowerState`,
  `setMediaStore`, `setSafFolder`, `setApkPath`, `setMediaBridge` (`openFd`/`exists`),
  `setInstallBridge` (`install`).
- WebView-интерфейс — тот же веб-клиент `web/`, что и на ПК; ядро отдаёт его
  локально, токен — через `DppCore.token()`.

## Проверки, сделанные по Android-части

- `scripts/build_android_lib.sh` → `libdpp.so` (arm64, x86_64).
- `scripts/build_android_apk.sh --debug` → APK 0.2.4, установка и запуск на
  эмуляторе (API 36, x86_64): `/api/status`, `/api/platform`, уведомления,
  ручной ввод QR, отступы системной навигации.
- `cargo test --offline`, `npm run build` — проходят на текущем дереве.

## Что осталось (по плану и отчётам)

- Релизный APK, подписанный ключом владельца, не собран и не публиковался:
  в GitHub Releases v0.2.6 и v0.2.7 есть только Windows-файлы и манифесты, APK
  отсутствует (проверено `gh release view` 2026-12-21). Локально есть только
  `dist/MultiStation-0.2.4-android.apk` (отладочный).
- Проверка установки APK системным установщиком на живом релизе и раздача
  между двумя Android-устройствами.
- Реальное устройство: обнаружение по UDP 43100 на Wi-Fi, синхронизация с ПК
  в обе стороны, Doze, камера QR-сканера, вибрация, тихие часы, геолокация,
  SAF-папки, сетевые режимы и батарея.
- Этап F в `docs/plans/android-plan.md` остаётся открытым (частично).
