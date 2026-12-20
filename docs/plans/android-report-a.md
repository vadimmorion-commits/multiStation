# Отчёт этапа A — сборка ядра под Android

Дата: 2026-12-20. ТЗ: `docs/plans/android-tz.md`, план: `docs/plans/android-plan.md`.

## Что сделано

- Инструменты (вне репозитория): `%LOCALAPPDATA%\Android\Sdk` — cmdline-tools 19.0,
  platform-tools, `platforms;android-36`, `build-tools;36.0.0`, `ndk;28.2.13676358`
  (LTS r28c), emulator 37.3.10, образ `system-images;android-36;default;x86_64`;
  JDK 17 (Temurin 17.0.21.1) — `%LOCALAPPDATA%\Android\jdk17`; Gradle 9.6.0 —
  `%LOCALAPPDATA%\Android\tools\gradle-9.6.0`.
- Rust-цели: `aarch64-linux-android`, `x86_64-linux-android` (`rustup target add`).
- `Cargo.toml`: `[lib] crate-type = ["rlib", "cdylib"]` — ядро теперь собирается
  как разделяемая библиотека (на Windows побочно появляется `dpp.dll`).
- `src/server.rs` — запуск узла (`ServeOptions`, `start`, `run_serve`) вынесен из
  `src/main.rs` в библиотеку; `main.rs` вызывает `dpp::server::run_serve`.
- `src/android.rs` (`#[cfg(target_os = "android")]`) — JNI-точка входа
  `Java_com_dpp_multistation_DppCore_{start,stop,token}` без JNI-крейта;
  индексы таблицы `JNIEnv` сверены с `jni.h` NDK (167/169/170).
- `scripts/build_android_lib.sh` — кросс-сборка `libdpp.so` обеих архитектур через
  NDK clang, API 26, `--offline`, `-Wl,-z,max-page-size=16384` (16 КБ страницы).

## Сборка

| Цель | Артефакт | Размер | Время |
|---|---|---|---|
| aarch64-linux-android | `target/aarch64-linux-android/release/libdpp.so` | 11 856 624 Б | 5 мин 30 с |
| x86_64-linux-android | `target/x86_64-linux-android/release/libdpp.so` | 12 603 552 Б | 6 мин 15 с |

Экспорты (`llvm-nm -D`): `Java_com_dpp_multistation_DppCore_start` и др. на месте.

## Проверка на эмуляторе

Для проверки пришлось сразу начать каркас этапа B (`android/`, см. отчёт B):
APK `android/app/build/outputs/apk/debug/app-debug.apk` собран, установлен на
эмулятор Android 16 (API 36, x86_64).

- `adb forward tcp:4000 tcp:4000` → `GET /api/peer/health`:
  `{"device_id":"d637b6b0-09b7-4f27-b209-d4456bc5d942","name":"Android SDK built for x86_64-android","network_id":null,"ok":true,"service":"dpp-peer"}`.
- `adb forward tcp:3900 tcp:3900` → `GET /` на локальном порту: HTTP 200.

## Расхождения и замечания

- В ТЗ приёмка этапа A ссылается на `GET /api/health`, но в ядре такого
  маршрута нет: есть `GET /api/peer/health` (peer-порт) и `GET /api/status`
  (локальный порт). Проверено по ним; алиас `/api/health` не добавлял.
- На Windows `cargo test` проверялся после выноса `server.rs`: `cargo test --offline --lib`
  — 37 прошли; `cargo build --offline` — успешно.
- `python3` в Git Bash не запускается (ссылка на Microsoft Store) — для разбора
  `jni.h` использован Node.

## Статус

Этап A закрыт. Проверка на реальном устройстве (arm64) не выполнялась —
устройства нет; идёт этап B.
