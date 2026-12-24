# Отчёт А1 — WebView: файлы, диалоги, разрешения, загрузки

Дата: 2026-12-23. План: `docs/plans/mlai-work-pool-plan-2026-12-23.md` (Блок 1), источник: `docs/plans/mlai-work-pool-2026-12-23.md` (А1).

## Что сделано

- `android/app/src/main/kotlin/com/dpp/multistation/MainActivity.kt`
  - `WebChromeClient.onShowFileChooser` (:124) — `ACTION_GET_CONTENT`, `EXTRA_ALLOW_MULTIPLE` при `MODE_OPEN_MULTIPLE`,
    accept через `MimeTypeMap` с откатом на `*/*`; `onActivityResult` (`REQ_FILE_CHOOSER = 12`) отдаёт `ClipData`
    (несколько) или один `Uri` в `ValueCallback<Array<Uri>>`.
  - `onJsAlert` / `onJsConfirm` / `onJsPrompt` (:130–:170) — `AlertDialog` приложения (для prompt — `EditText`),
    результат через `JsResult.confirm()/cancel()`.
  - `onPermissionRequest` (:173) — `RESOURCE_AUDIO_CAPTURE` → `RECORD_AUDIO`, `RESOURCE_VIDEO_CAPTURE` → `CAMERA`;
    недостающие разрешения запрашиваются системным диалогом (`REQ_WEB_PERMISSION = 13`), после ответа `grant()`
    получает только выданные ресурсы, при отказе — `deny()`.
  - `setDownloadListener` + `handleDownload` (:178, :336): `data:` (base64 → байты), `blob:` (хук клика по
    `a[download]` запоминает Blob из `URL.createObjectURL` и читает через `FileReader` — `fetch(blob:)` запрещён CSP
    страницы), `http(s)` (`HttpURLConnection`; для 127.0.0.1/localhost — `x-dpp-token` из `NodeState`, `CookieManager`).
    Сохранение: `MediaStore.Downloads` (API ≥ 29, `IS_PENDING`), API 26–28 — `Download/` + `WRITE_EXTERNAL_STORAGE` +
    `MediaScannerConnection.scanFile`. Имя: из `download`-атрибута ссылки (JS-хук `DOWNLOAD_NAME_HOOK`, :626), иначе
    `Content-Disposition`/URL, для `data:`/`blob:` без атрибута — `download.<ext>` по MIME. Канал уведомлений
    `dpp-downloads` — прогресс/готово.
  - В отладочной сборке включена отладка WebView (CDP) (:93) — для проверок.
- `android/app/src/main/AndroidManifest.xml` — `RECORD_AUDIO` (:16), `MODIFY_AUDIO_SETTINGS` (:17; требует WebView
  для захвата звука — без него `cr_media: Requires MODIFY_AUDIO_SETTINGS and RECORD_AUDIO`), `WRITE_EXTERNAL_STORAGE`
  maxSdkVersion 28 (:19), `uses-feature microphone required=false`.

## Проверка на эмуляторе (AVD `dpp_test`, x86_64; debug APK 0.2.9)

Сборка: `bash scripts/build_android_apk.sh --debug --skip-native` → `dist/MultiStation-0.2.9-android.apk`
(45 415 711 байт, отладочный ключ). Установка `adb install -r`, запуск `MainActivity`, WebView открыл
`http://127.0.0.1:3900/`; CDP — `adb forward tcp:9222 localabstract:webview_devtools_remote_<pid>`.

1. Выбор файла на вкладке «Файлы и документы»: «Выбрать файл» → DocumentsUI → `probe-upload.txt` → имя появилось
   в списке вкладки. **ОК.**
2. «Обновление из файла» (Настройки → О программе и что нового): поле `update-files` (`accept=".exe,.apk,.json"`,
   `multiple`) → DocumentsUI → `probe-update.json` → имя появилось в блоке обновления. **ОК.**
3. JS-диалоги: `alert` → `AlertDialog` приложения (текст + OK, пакет `com.dpp.multistation`); `confirm` → OK → `true`;
   `prompt` → поле ввода «по умолчанию», ввод `XYZ` + OK → `"по умолчаниюXYZ"`. **ОК.**
4. Разрешения: `getUserMedia({audio:true})` → системный диалог «Allow MultiStation to record audio?» (запрошен
   `RECORD_AUDIO`) → «WHILE USING THE APP» → `granted=true`. На странице узла после этого
   `NotAllowedError: Permission denied` — из-за заголовка `permissions-policy` сервера (находка 1).
   На тестовой странице localhost без этого заголовка (`adb reverse tcp:9999`):
   `getUserMedia({audio:true})` → `ok` (трек получен), `getUserMedia({video:true})` → `ok:camera2 0, facing back`. **ОК.**
5. Загрузки: `data:` → `/sdcard/Download/probe-data.txt` (24 байта, содержимое `data-link-download-probe`);
   `blob:` → `probe-blob.txt` (27 байт, `blob-download-probe-content`); `http` `/api/status` с
   `download="probe-http-status.json"` → `probe-http-status.json` (481 байт, JSON `/api/status`). Имена — из
   `download`-атрибута. **ОК.**

Тестовые файлы в `/sdcard/Download` и `ui.xml` удалены после проверки.

## Не проверено / ограничения

- Уведомление и прогресс скачивания (канал `dpp-downloads`) визуально не проверялись — тестовые файлы маленькие и
  завершались сразу.
- Сценарий «запрос при первом использовании» для микрофона зафиксирован до выдачи `RECORD_AUDIO` (диалог появился);
  с `MODIFY_AUDIO_SETTINGS` чистый первый запуск не повторялся (разрешение уже было выдано).
- HTTP-загрузка больших файлов и докачка не проверялись.
- Release-сборка (без `--debug`, с native) в этом заходе не собиралась.

## Находки (вне зоны Android — не править)

1. **`src/api.rs:385`** — заголовок `permissions-policy: camera=(), microphone=(), geolocation=()` запрещает
   микрофон и камеру во всех документах узла: `getUserMedia` в вебе и WebView отклоняется `NotAllowedError` до
   Android-разрешения. В logcat: `Permissions policy violation: microphone is not allowed in this document`.
   Воспроизведение: `getUserMedia({audio:true})` в консоли WebView на `http://127.0.0.1:3900/`.
   Серьёзность: средняя (не работают звонки/запись звука/камера в вебе). Предложение зоне ядра/веба:
   `camera=(self), microphone=(self)` или убрать заголовок — Android-часть разрешений уже готова.
2. **`scripts/build_android_apk.sh --debug --skip-native`** — без `libdpp.so` в `target/*-linux-android/release/`
   APK падает при запуске: `UnsatisfiedLinkError: dlopen failed: library "libdpp.so" not found`. Для проверки
   библиотеки взяты из `android/app/build/intermediates/merged_jni_libs/release/mergeReleaseJniLibFolders/out/`
   (arm64-v8a и x86_64) и скопированы в `target/x86_64-linux-android/release/` и
   `target/aarch64-linux-android/release/` (в git не входит). Предложение: скрипту проверять наличие `libdpp.so`
   до сборки.
