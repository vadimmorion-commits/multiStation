# Отчёт А5 — скрипт проверки APK

Дата: 2026-12-23. План: `docs/plans/mlai-work-pool-plan-2026-12-23.md` (Блок 5), источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А5).

## Что сделано

- `scripts/verify_android_apk.sh` — проверка APK перед выпуском:
  - SHA-256 сертификата подписи (`apksigner verify --print-certs`) равен официальному
    `0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250`;
  - `OFFICIAL_CERT_SHA256` в `android/app/src/main/kotlin/com/dpp/multistation/Signing.kt` совпадает с этим
    отпечатком (иначе баннер «официальная сборка» в приложении разойдётся с проверкой);
  - `versionName` из манифеста APK (`aapt2 dump badging`) равен версии из `Cargo.toml`;
  - `minSdk` = 26.
  - Флаг `--allow-unofficial`: отладочная/неофициальная подпись — предупреждение (`warn`), а не ошибка; без
    флага любая подпись, кроме официальной, — ошибка (exit 1). Без аргумента проверяется
    `dist/MultiStation-<версия>-android.apk`. Инструменты берутся из новейшего `build-tools` в `ANDROID_HOME`
    (по умолчанию `%LOCALAPPDATA%/Android/Sdk`).
- `android/app/build.gradle.kts` — `dppVersion` больше не захардкожена (`"0.2.4"`): читается регуляркой из
  `Cargo.toml` (`rootProject.file("../Cargo.toml")`), как в `scripts/build_android_apk.sh:48`. Находка блока 4
  (`versionName` APK 0.2.9 был `0.2.4`) устранена.

## Проверка

- Старый APK (до правки, 13:29, 60 287 631 байт):
  - `bash scripts/verify_android_apk.sh dist/MultiStation-0.2.9-android.apk` → exit 1: подпись
    `3212328d…` (Android Debug) ≠ официальной, `versionName '0.2.4'` ≠ `0.2.9`, `minSdk: 26` ок,
    `Signing.kt` ок.
  - `--allow-unofficial` → exit 1 только на `versionName '0.2.4'`.
- Пересборка: `bash scripts/build_android_apk.sh --debug` (как запускалось ранее) — `build_android_lib.sh all`
  (полная сборка `libdpp.so`: aarch64 13 666 536 байт, x86_64 14 690 552 байт) + `assembleDebug` — BUILD SUCCESSFUL
  (52s). Новый `dist/MultiStation-0.2.9-android.apk` — 35 486 085 байт, 17:35 (уменьшился после
  `stripDebugDebugSymbols`: нативные библиотеки без отладочных символов).
- Новый APK:
  - `bash scripts/verify_android_apk.sh --allow-unofficial dist/MultiStation-0.2.9-android.apk` → exit 0:
    `warn` по подписи (Android Debug `3212328d…`), Signing.kt ок, `versionName: 0.2.9 (= версия Cargo.toml)`,
    `minSdk: 26`, «ИТОГ: проверки пройдены».
  - `bash scripts/verify_android_apk.sh dist/MultiStation-0.2.9-android.apk` (строго) → exit 1 только по подписи:
    debug-ключ, а не официальный. Это ожидаемо: релизный APK собирается с ключом владельца
    (`DPP_ANDROID_KEYSTORE` и пароли); официальная подпись на этой машине не проверялась — ключа владельца нет.

## Наблюдения

- Найти `apksigner`/`aapt2` в `ANDROID_HOME/build-tools` (взят 36.0.0); если их нет — скрипт выходит с кодом 2 и
  пишет, чего не хватает.
- Лог сборки: `target/tmp/android_build_a5.log`.

- Эмулятор `dpp_test` (Android 16, API 36, x86_64): `adb install -r dist/MultiStation-0.2.9-android.apk` —
  Success; `dumpsys package` → `versionName=0.2.9`, `versionCode=2`, `minSdk=26`, `targetSdk=36`; `MainActivity`
  запущена, процесс жив; через `adb forward tcp:3900` с токеном из `ui-session.json`:
  `GET /api/platform` → `os=android, version=0.2.9`, `GET /` → 200; `FATAL EXCEPTION` в logcat нет. Эмулятор
  остановлен (`adb emu kill`), forward снят.

## Осталось

- Официальная подпись (`0ce4fd…`) скриптом не подтверждена — нужен выпуск с `DPP_ANDROID_KEYSTORE`
  (строгий режим `verify_android_apk.sh` на debug-APK специально возвращает exit 1 по подписи).
