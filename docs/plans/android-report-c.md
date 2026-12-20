# Отчёт этапа C — платформа и разрешения

Дата: 2026-12-20. ТЗ: `docs/plans/android-tz.md`, план: `docs/plans/android-plan.md`.

## Что сделано

- `GET /api/platform` на Android возвращает `os: "android"`, версию, `os_version`,
  `sdk_int` и возможности (`media_store`, `saf_folder`, `tls` и др.); недоступное на
  Android помечается как недоступное.
- Мост MediaStore (`src/media_bridge.rs`, `MediaStoreBridge.kt`, `src/android.rs`):
  ядро получает список фото/видео как `mediastore:<папка>` и `content://`-строки,
  файлы читаются через `ContentResolver.openFileDescriptor`; пути файловой системы
  не обходятся.
- `AndroidManifest.xml`: `READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`,
  `READ_MEDIA_VISUAL_USER_SELECTED`, `READ_EXTERNAL_STORAGE` (maxSdkVersion 32);
  запрос разрешений — только по нажатию кнопки в `SettingsActivity`.
- SAF-папка (`SettingsActivity.kt`): `ACTION_OPEN_DOCUMENT_TREE` +
  `takePersistableUriPermission`, передача в ядро `DppCore.setSafFolder`.
- Сетевые режимы и батарея (`DppService.kt`, `src/android.rs`): `setNetworkState`
  (лимитная сеть, `peer_allowed`), `setPowerState` (режим энергосбережения, низкий заряд),
  кнопка исключения из оптимизации батареи.

## Проверка на эмуляторе (Android 16, API 36, x86_64)

- `GET /api/platform` → `{"os":"android","version":"0.2.4","os_version":"16","sdk_int":36,...}`.
- Разрешения: `POST_NOTIFICATIONS` и `CAMERA` выданы, медиа-разрешения выданы через
  системный диалог («ALLOW ALL»).
- Медиатека: тестовое фото `adb push ... /sdcard/Pictures/dpp-test.png` + broadcast
  `MEDIA_SCANNER_SCAN_FILE`; `GET /api/photos/scan-suggest` →
  `{"candidates":[{"path":"mediastore:Pictures","count":1,"total":1,...}]}`;
  `POST /api/photos/folders {"folders":["mediastore:Pictures"]}` → `GET /api/photos/frame`
  → `{"photos":[{"name":"dpp-test.png","path":"content://media/external/images/media/19"}]}`.

## Что не проверено

- Выбор SAF-папки через системный диалог до конца не проходил (кнопка и диалог
  видны, сохранение выбранной папки не подтверждено).
- Сетевые режимы (Wi-Fi / мобильная / лимитная) и поведение при энергосбережении
  и низком заряде на устройстве отдельно не проверялись.
- Отзыв разрешений, реальное устройство (arm64).

## Статус

Этап C закрыт частично: `/api/platform`, MediaStore и запрос разрешений проверены на
эмуляторе; SAF-папка, сетевые режимы и батарея — код есть, поведение на устройстве не проверено.
