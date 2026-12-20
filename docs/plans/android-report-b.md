# Отчёт этапа B — каркас приложения

Дата: 2026-12-20. ТЗ: `docs/plans/android-tz.md`, план: `docs/plans/android-plan.md`.

## Что сделано

- `android/` — проект Gradle 9.6 + AGP 9.5.3, Kotlin, `applicationId = "com.dpp.multistation"`,
  `minSdk = 26`, `targetSdk = 36`, `versionName = 0.2.4`, `versionCode = 2`.
- `DppCore.kt` — загрузка `libdpp.so` и JNI-вызовы `start` / `stop` / `token`.
- `DppService.kt` — foreground-сервис (`foregroundServiceType="specialUse"`), постоянное
  уведомление в канале `dpp_node`, запускает узел, держит токен, опрашивает уведомления,
  геопозицию и MediaStore; при уничтожении сервиса вызывает `stop()` (ядро закрывает БД).
- `BootReceiver.kt` — автозапуск после `BOOT_COMPLETED`, только если включено в настройках
  (по умолчанию выключено).
- `MainActivity.kt` — WebView только для `http://127.0.0.1:<порт>`, JavaScript включён,
  доступ к файлам и `content://` выключен, внешние ссылки — во внешний браузер, кнопка
  «назад» — по истории WebView; нативная кнопка «НАСТРОЙКИ» открывает `SettingsActivity`.
  Добавлена функция `applySystemBarInsets` — нижний отступ под системную полосу навигации
  (targetSdk 36 включает edge-to-edge принудительно).
- `SettingsActivity.kt` — настройки: автозапуск, сетевые режимы, энергосбережение,
  SAF-папка, разрешения на медиа, сканер QR-кода; корень обёрнут в `ScrollView`
  с отступом по системным inset'ам.
- `scripts/build_android_apk.sh` — выбор JDK 17, если `JAVA_HOME` ниже 17.

## Проверка на эмуляторе

Эмулятор: AVD `dpp_test`, Android 16 (API 36, x86_64), headless.

- Сборка: `bash scripts/build_android_apk.sh --debug --skip-native` →
  `dist/MultiStation-0.2.4-android.apk` (31 950 930 Б). Подпись — отладочный ключ,
  `apksigner verify --print-certs`: SHA-256 `3212328dee1269fff271cdab91e2e9863295fd99e1b6361293a44bb7f1d6a036`.
- Установка: `adb install -r dist/MultiStation-0.2.4-android.apk` → `Success`.
- Запуск: WebView загружает интерфейс («Обзор», станция «Android SDK built for
  x86_64-android», плашка «Неофициальная сборка: подлинность не подтверждена подписью»).
- `dumpsys` показывает foreground-сервис с уведомлением `channel=dpp_node id=1001`.
- Через отладку WebView (CDP) запрошены `GET /api/platform` (`os: "android"`,
  `version: "0.2.4"`, `os_version: "16"`, `sdk_int: 36`) и `GET /api/status`
  (`local_url: http://127.0.0.1:3900`, `peer_url: http://10.0.2.16:4000`).

## Найденные и исправленные проблемы

- Компиляция Kotlin падала с 13 ошибками (неверные имена API): `PowerManager.ACTION_POWER_SAVE_MODE_CHANGED`,
  `ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED`, `unregisterNetworkCallback`,
  `Manifest.permission.READ_MEDIA_*`, `setMargins`, `LifecycleRegistry.handleLifecycleEvent`.
- Кнопка «Готово» в `QrScannerActivity` уходила за край экрана 320×640 — экран обёрнут в `ScrollView`.
- Из-за edge-to-edge нижние кнопки («НАСТРОЙКИ», «Готово») и нижняя панель WebView
  заходили под системную полосу навигации — добавлен `applySystemBarInsets`
  в `MainActivity`, `SettingsActivity`, `QrScannerActivity`. После пересборки
  (BUILD SUCCESSFUL) и установки на эмулятор проверено: нижняя панель WebView и кнопка
  «НАСТРОЙКИ» (bounds `[200,520][296,568]` вместо `[200,568][296,616]`) поднялись над
  системной полосой навигации.

## Что не проверено

- Все 9 экранов на узком экране (`web/e2e/screens.spec.ts` против узла на эмуляторе не запускался).
- Поворот экрана, 30 минут в свёрнутом приложении, перезагрузка устройства, отзыв разрешений.
- Release-сборка и реальное устройство (arm64).

## Статус

Этап B закрыт с оговорками: отладочный APK собирается, ставится и работает на эмуляторе;
полный ручной чек-лист (9 экранов, поворот, фон, перезагрузка, реальное устройство) остаётся на следующий заход.
