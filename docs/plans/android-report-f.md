# Отчёт этапа F — распространение и подпись

Дата: 2026-12-20. ТЗ: `docs/plans/android-tz.md`, план: `docs/plans/android-plan.md`.

## Что сделано

- `scripts/build_android_apk.sh` — сборка debug/release APK; автоматически берёт JDK 17
  из `%LOCALAPPDATA%\Android\jdk17`, если `JAVA_HOME` ниже 17; копирует APK в
  `dist/MultiStation-<версия>-android.apk` и печатает SHA-256 сертификата подписи через
  `apksigner`. Ключ владельца берётся из окружения: `DPP_ANDROID_KEYSTORE`,
  `DPP_ANDROID_STORE_PASSWORD` (или `DPP_ANDROID_KEYSTORE_PASSWORD`),
  `DPP_ANDROID_KEY_ALIAS` (по умолчанию `my-key-alias`), `DPP_ANDROID_KEY_PASSWORD`.
- `Signing.kt` — сравнение отпечатка сертификата APK с `OFFICIAL_CERT_SHA256`
  (вписан SHA-256 сертификата ключа владельца `my-key-alias`:
  `0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250`; сборка
  другим ключом считается неофициальной); в интерфейсе плашка
  «Неофициальная сборка: подлинность не подтверждена подписью».
- `src/android.rs` (`official_build()`) — состояние сборки передаётся в ядро для
  `release::self_check`; детские роли на неофициальной сборке недоступны.

## Проверка

- `bash scripts/build_android_apk.sh --debug --skip-native` → APK собран,
  `apksigner verify --print-certs`: SHA-256 `3212328dee1269fff271cdab91e2e9863295fd99e1b6361293a44bb7f1d6a036`
  (отладочный ключ).
- На эмуляторе приложение показывает состояние «неофициальная сборка»; в настройках —
  «Сборка: неофициальная (ограниченные роли недоступны)».

## Доставка APK (файл, соседний узел, зеркало, GitHub)

- Ядро (`src/update.rs`, `src/update_share.rs`, `src/mirrors.rs`): на Android ассет релиза
  выбирается из подписанного манифеста по суффиксу `-android.apk` (GitHub, файл, соседний
  узел, зеркало); проверка staged-файлов, раздача установленного APK (`applicationInfo.sourceDir`,
  переданный через `DppCore.setApkPath`) и ответ `offer` используют имя APK из манифеста.
- Установка на Android: `install_verified`/`install-staged`/`update/apply` сохраняют
  проверенный APK в `filesDir/dpp/update/install/` и вызывают `InstallBridge.install`
  (JNI `DppCore.setInstallBridge`): системный установщик `ACTION_VIEW` через FileProvider
  (`authorities="${applicationId}.files"`, `res/xml/file_paths.xml`), разрешение
  `REQUEST_INSTALL_PACKAGES`; если установка из приложения запрещена, открывается
  системная настройка, API отвечает 403 с пояснением. Пользователь подтверждает установку сам.
- Скрипты: `scripts/build_installer.ps1` сохраняет `dist/MultiStation-<версия>-android.apk`
  при очистке `dist` и включает его в `release-sign` (ассет в подписанном манифесте);
  `scripts/publish_mirrors.ps1` публикует APK из манифеста вместе с остальными файлами.
- UI (`web/src/components/OfflineUpdate.tsx`): выбор файла принимает `.exe,.apk,.json`,
  APK распознаётся как программа, текст ошибки упоминает оба варианта.
- Сборка: `android/app/build.gradle.kts` — задача `copyNativeLibs` объявляла только
  выходной каталог, поэтому Gradle считал её актуальной и в APK попадала старая `libdpp.so`
  (падение `UnsatisfiedLinkError: setInstallBridge`); добавлены входные файлы `.so`.
- Проверено: `cargo test --offline` — 45 модульных (включая
  `android_staged_release_uses_apk_asset_from_manifest` — APK из манифеста, подмена
  отклоняется, и `android_asset_is_picked_by_suffix`) и 47 интеграционных, doc-тесты
  прошли; `npm run build` (web) — ок; полная сборка Android (`build_android_apk.sh --debug`)
  — BUILD SUCCESSFUL, в APK новая `libdpp.so` (с `setInstallBridge`/`setApkPath`);
  на эмуляторе APK ставится и запускается без падений, `DppService` в foreground,
  `MainActivity` на переднем плане.

## Что не сделано / не проверено

- Подписанный релизный APK ключом владельца не собирался: keystore и пароли владелец
  хранит вне репозитория и агенту не передаёт. `OFFICIAL_CERT_SHA256` заполнен
  отпечатком сертификата ключа `my-key-alias`; пересборка и проверка после заполнения
  отпечатка не выполнялись.
- Публикация в GitHub Releases не выполнялась.
- Реальная установка APK системным установщиком на эмуляторе не проверялась (нужен
  подписанный релиз новее установленного и подтверждение пользователя) и раздача между
  двумя устройствами Android не проверялась.
- Обновление релиза 0.2.3 → 0.2.4 подписанным ключом владельца — за владельцем.

## Статус

Этап F закрыт частично: сборка и подпись (отладочным ключом), проверка отпечатка,
состояние сборки в ядре, доставка APK (файл, соседний узел, зеркало, GitHub) и установка
по согласию реализованы; релизная подпись ключом владельца, публикация в GitHub Releases
и проверка установки на живом релизе — за владельцем и на следующий заход.
