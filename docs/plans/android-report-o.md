# Отчёт по Android, волна O (2026-12-24)

Продолжение отчётов `android-report-a.md` … `android-report-n.md`. Только `android/` и этот файл с `android-handover.md`; `web/` и `src/` не менялись, cargo и сборка нативной библиотеки не запускались, коммита и пуша не было.

## 1. Значок приложения — сделано, проверено на эмуляторе

Было: в `android/app/src/main/res/` только `xml/file_paths.xml`, у `<application>` в манифесте не было `android:icon`.

Сделано (за основу взят знак приложения `web/public/favicon.svg`, `web/` не менялся — тёмный квадрат `#0F172A`, пунктирный круг, треугольник, бирюзовый центр `#38BDF8`, три светлых узла `#F8FAFC`):
- `android/app/src/main/res/drawable/ic_launcher_foreground.xml` — вектор 108×108 для adaptive icon (рисунок вплоть до безопасной зоны 66 dp);
- `android/app/src/main/res/drawable/ic_launcher_monochrome.xml` — одноцветный слой для тематических значков Android 13+;
- `android/app/src/main/res/values/colors.xml` — цвет фона `ic_launcher_background`;
- `android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml` и `ic_launcher_round.xml` — adaptive icon (фон, передний план, monochrome);
- `android/app/src/main/res/mipmap-{mdpi,hdpi,xhdpi,xxhdpi,xxxhdpi}/ic_launcher.png` (48/72/96/144/192 px) и `ic_launcher_round.png` — растровые запасные значки для старых лаунчеров и инструментов; нарисованы тем же знаком (форма с закруглёнными углами и круглая версия);
- `android/app/src/main/AndroidManifest.xml` — у `<application>` добавлены `android:icon="@mipmap/ic_launcher"` и `android:roundIcon="@mipmap/ic_launcher_round"`.

Чужих логотипов и картинок нет, всё нарисовано по геометрии знака из `favicon.svg`.

Проверка:
- `./gradlew --no-daemon --offline :app:assembleDebug` — `BUILD SUCCESSFUL` (ресурсы и манифест компилируются);
- `adb install -r` — `Success`; в меню приложений эмулятора `dpp_test` (Android 16, 320×640) появился значок MultiStation с новым рисунком; снимок с эмулятора — `target/tmp/android-o/icon-launcher.png` (временная папка, в репозиторий не входит); растровые xxxhdpi-иконки проверены визуально.

Не проверено: значок на реальных лаунчерах разных прошивок (обрезка adaptive-маски, monochrome в тематических значках Android 13+), значок в списке «Недавние приложения» и на Android 8–10 (проверка API 29 — пункт 5).

## 2. Сканер: введённый текст и принятый код при повороте — сделано, проверено на эмуляторе

Было: `QrScannerActivity` не сохранял состояние; у `EditText` поля ввода нет `id`, поэтому при повороте экрана (Activity пересоздаётся) введённый вручную текст, сообщение статуса и строка распознанного кода пропадали.

Сделано (`android/app/src/main/kotlin/com/dpp/multistation/QrScannerActivity.kt`):
- добавлен `onSaveInstanceState` — сохраняет текст поля ввода, принятый код (`accepted`), его вид (`acceptedKind`), текст статуса и текст подсказки под превью;
- в `onCreate` после `setContentView` состояние восстанавливается (текст, курсор в конце, статус, подсказка, принятый код);
- при создании анализатора `a.paused = accepted != null`, чтобы после поворота принятый код не пересканировался камерой;
- константы ключей состояния — в `companion object`.

Проверка на эмуляторе `dpp_test` (Android 16, `./gradlew :app:assembleDebug`, `adb install -r`):
- открыт `QrScannerActivity` (`adb root`, `am start -n com.dpp.multistation/.QrScannerActivity`), в поле ручного ввода набрано `dppc2.ManualTest42`;
- поворот в альбомную (`settings put system user_rotation 1`), прокрутка вниз — текст `dppc2.ManualTest42` на месте; поворот обратно — текст на месте;
- вставлен синтетический тестовый код приглашения (JSON в base64url, только для проверки, не в коде приложения), нажато «Принять введённый код» — статус «Приглашение в семью распознано», подсказка «Приглашение в семью «Test»… Адрес узла… Действует до…»;
- поворот в альбомную — подсказка с параметрами приглашения сохранилась; после возврата в портретную автоповорот эмулятора возвращён (`accelerometer_rotation 1`, `user_rotation 0`).

Ограничение: на headless-эмуляторе камера даёт чёрный кадр, поэтому проверено сохранение текста/статуса/принятого кода, а не повторного распознавания камерой; пауза анализатора после поворота задаётся кодом (`a.paused = accepted != null`), визуально не проверялась.

## 3. SAF-папка — сделано, проверено на эмуляторе

Что нашлось при разборе и проверке:
- Выбор папки работал (системный диалог `ACTION_OPEN_DOCUMENT_TREE`, `takePersistableUriPermission`, сохранение в `Prefs.safFolder`, передача в ядро `DppCore.setSafFolder`), но **записи в папку из приложения не было вообще** — URI только передавался ядру и показывался в `/api/platform` (`device.saf_folder`). Проверить, что запись действительно разрешена, было нельзя.
- При выборе папки игнорировались фактически выданные флаги (`data.flags`): всегда запрашивался `READ|WRITE` с откатом на `READ` при `SecurityException`; если система выдала только чтение, пользователь видел «Папка SAF: content://…» без предупреждения.
- «Очистить выбранную папку» только сбрасывала `Prefs` и значение в ядре, но не вызывала `releasePersistableUriPermission` — постоянное разрешение оставалось у приложения.
- После перезапуска приложения статус не показывал, сохранился ли постоянный доступ.

Сделано:
- новый файл `android/app/src/main/kotlin/com/dpp/multistation/SafFolder.kt` — `writeProbe(context, treeUri)`: проверяет наличие постоянного доступа и права записи в `persistedUriPermissions`, создаёт через `DocumentsContract.createDocument` небольшой файл `MultiStation-probe.txt`, пишет в него метку времени, читает обратно и сверяет, затем удаляет файл в `finally`; возвращает `null` при успехе или текст ошибки (нет прав, только чтение, файл не создан, прочитано не то и т. п.);
- `SettingsActivity.kt`:
  - после выбора папки учитываются реальные флаги из `data.flags` (при нуле — `READ|WRITE`), откат на чтение — только при `SecurityException`; если постоянный доступ не выдан совсем — понятное сообщение;
  - сразу после выбора запускается проверка записи, результат показывается в строке статуса: «Папка SAF: <uri> (запись проверена)» или «… (запись не работает: <причина>)»;
  - в обычном статусе показывается состояние постоянного доступа: «запись разрешена», «только чтение — выберите папку заново…», «доступ не сохранился — выберите папку заново»;
  - новая кнопка «Проверить запись в папку» для повторной проверки (в т. ч. после перезапуска);
  - «Очистить выбранную папку» теперь освобождает сохраняющееся разрешение (`releasePersistableUriPermission` с `READ|WRITE`, откат на `READ`).

Проверка на эмуляторе `dpp_test` (Android 16, debug-APK собран `:app:assembleDebug`, `adb install -r`):
1. Настройки → «Выбрать папку» → системный выбор → создана папка `MultiStationBackup` → «USE THIS FOLDER» → диалог «Allow MultiStation to access files in MultiStationBackup?» → «ALLOW». Статус: «Папка SAF: content://com.android.externalstorage.documents/tree/primary%3AMultiStationBackup (запись проверена)». Список `/sdcard/MultiStationBackup` пуст — файл-проба удалён.
2. `am force-stop com.dpp.multistation`, снова открыты настройки: статус «… (запись разрешена)» — постоянный доступ сохранился. Нажата «Проверить запись в папку» → «… (запись проверена)», папка снова пуста.
3. «Очистить выбранную папку» → «Папка SAF: не выбрана», записей `multistation` в `dumpsys uri_grants` нет.
4. Повторный выбор папки, затем запуск `MainActivity` (узел стартует), `adb forward tcp:3900 tcp:3900`, запрос `GET /api/platform` с заголовком `x-dpp-token` (токен из `files/dpp/ui-session.json`): в ответе `"saf_folder":"content://com.android.externalstorage.documents/tree/primary%3AMultiStationBackup"` — ядро получило папку.

Не проверено: выдача только чтения (системный DocumentsUI всегда даёт запись, сценарий «только чтение» не воспроизведён — обрабатывается кодом), работа с другими провайдерами документов (облако, SD-карта), реальное использование пути ядром для резервных копий/обмена (в текущем ядре `saf_folder` только отдаётся в `/api/platform`).

## 4. Лимитная сеть и экономия трафика — сделано, проверено на эмуляторе

Что нашлось при разборе:
- В `DppService.pushNetworkState()` экономия трафика считалась только по системному Data Saver (`restrictBackgroundStatus == ENABLED`) и не учитывала галку «Синхронизировать при экономии трафика/энергии» (`Prefs.allowDataSaver`) — снять блокировку было нельзя.
- Не было приёмника `ConnectivityManager.ACTION_RESTRICT_BACKGROUND_CHANGED`: включение/выключение Data Saver не доходило до `pushNetworkState()`.
- Приёмник батареи на `ACTION_POWER_SAVE_MODE_CHANGED` вызывал только `pushPowerState()`; состояние сети (экономия энергии тоже блокирует обмен) не пересчитывалось, хотя `pushNetworkState()` его учитывает.
- Переключение галок в настройках не сообщало сервису о смене настроек — новое значение применялось только при следующем событии сети/батареи.

Сделано:
- `android/app/src/main/kotlin/com/dpp/multistation/DppService.kt`:
  - новый `saverReceiver` на `ACTION_RESTRICT_BACKGROUND_CHANGED` (на API 33+ регистрируется с `Context.RECEIVER_NOT_EXPORTED`), снимается в `onDestroy`;
  - `batteryReceiver` при `ACTION_POWER_SAVE_MODE_CHANGED` дополнительно вызывает `pushNetworkState()`;
  - `pushNetworkState()`: `saving` = Data Saver ИЛИ экономия энергии (`PowerManager.isPowerSaveMode`), `allowed = (!metered || allowMetered) && (!saving || allowDataSaver)`;
  - `ACTION_REFRESH` и `refreshState(context)` — служебный старт сервиса, чтобы пересчитать состояние сразу после смены галки (в `onStartCommand` после `startForeground`); сервис при этом стартует как обычно, если ещё не запущен.
- `android/app/src/main/kotlin/com/dpp/multistation/SettingsActivity.kt`: переключатели «Разрешить обмен с устройствами по мобильной сети» и «Синхронизировать при экономии трафика/энергии» после сохранения вызывают `DppService.refreshState(...)`.

Проверка на эмуляторе `dpp_test` (Android 16; `:app:assembleDebug`, `adb install -r`, `MainActivity` запущен, `adb forward tcp:3900 tcp:3900`, чтение `device.network`/`device.battery` из `GET /api/platform` с `x-dpp-token`):
1. Исходно (Wi-Fi, оба переключателя выключены): `"network":{"metered":false,"peer_allowed":true}`.
2. `cmd netpolicy set restrict-background true` → `"peer_allowed":false` без перезапуска (работает новый приёмник).
3. Галка «Синхронизировать при экономии трафика/энергии» включена в настройках → `checked="true"`, `"peer_allowed":true` без событий сети (работает `refreshState`).
4. `cmd netpolicy set restrict-background false` → `"peer_allowed":true`.
5. Экономия энергии: `dumpsys battery unplug`, `dumpsys battery set level 50`, `cmd power set-mode 1` → `mSettingBatterySaverEnabled=true`, `mSettingBatterySaverEnabledSticky=true`, `"battery":{"low_power":true,"percent":50}`. При включённой галке `"peer_allowed":true`; после снятия галки — `"peer_allowed":false`; после включения обратно — `"peer_allowed":true`.
6. `cmd power set-mode 0`, `dumpsys battery reset` → `"battery":{"low_power":false,"percent":100}`, `"peer_allowed":true` (галка ещё включена). Галка снята → снова `peer_allowed:true`, Data Saver выключен.
7. Лимитная сеть: `svc wifi disable` → активная сеть по умолчанию `101`, `ni{MOBILE[NR] CONNECTED}` → `"network":{"metered":true,"peer_allowed":false}` (галка «Разрешить обмен… по мобильной сети» выключена по умолчанию). Включение галки → `"peer_allowed":true`; выключение → `false`; `svc wifi enable` → активная сеть `102` (Wi-Fi), `"metered":false,"peer_allowed":true`.
8. После проверок оба переключателя в настройках выключены, Data Saver выключен, режим экономии энергии выключен, батарея эмулятора сброшена (`dumpsys battery reset`).

Замечания:
- `settings put global low_power 1` на эмуляторе с включённой зарядкой не включает экономию энергии (система её сразу сбрасывает). Для проверки использованы `dumpsys battery unplug` + `dumpsys battery set level 50` + `cmd power set-mode 1`; после — `cmd power set-mode 0` + `dumpsys battery reset`.

Не проверено: реальная сеть оператора и переключение Wi-Fi ↔ мобильная на настоящем телефоне; фактическое поведение обмена по сети при `peer_allowed=false` (в этой волне проверено, что состояние доходит до ядра — видно в `/api/platform`; нативный код обмена не менялся); Android 8–10 (пункт 5).

## 5. Android 10 (API 29) — проверено на эмуляторе; веб-интерфейс на стоковом образе не открывается (старый WebView), добавлено понятное сообщение

Перед скачиванием: сообщил размер образа (`system-images;android-29;default;x86_64`, r08: 689 676 765 байт ≈ 690 МБ; на диске после распаковки по оценке ≈ 2 ГБ; свободно 92 ГБ). Получил разрешение пользователя.

Подготовка:
- Скачан образ `system-images;android-29;default;x86_64` (sdkmanager, exit 0); распакован в 3,2 ГБ.
- Создан временный AVD `dpp_api29` (Android 10 / API 29, x86_64, 320×640, плотность 160, 2 ГБ RAM, 4 ядра), запущен headless на порту 5556 (`emulator-5556`).

Установка:
- `adb -s emulator-5556 install -r android/app/build/outputs/apk/debug/app-debug.apk` → `Success`.
- `MainActivity` запустился; через ~20 с узел работает: `GET /api/platform` (через `adb forward tcp:3901 tcp:3900`, токен из `files/dpp/ui-session.json` через `run-as`) вернул `version:"0.2.9"`, `device.os_version:"10"`, `device.sdk_int:29`, `device.network:{"metered":false,"peer_allowed":true}`, `device.battery:{"low_power":false,"percent":100}`, `capabilities`: `saf_folder:true`, `media_index:true`, `media_store:true`, `tls:true`, `local_media_stream:true`.

Веб-интерфейс (найдено):
- На стоковом образе API 29 встроенный WebView — Chromium 74.0.3729.185 (в UA: `Chrome/74.0.3729.185`). Бандл веб-интерфейса, который отдаёт узел (≈968 КБ), содержит современный синтаксис: `??`, `??=`, `?.` — Chromium 74 его не разбирает: в logcat `Uncaught SyntaxError: Unexpected token ?` на `index-DHc785kZ.js`. Экран остаётся пустым (тёмный фон и кнопка «Настройки»).
- Обновить WebView внутри AOSP-образа без Play нельзя; в `web/` и `src/` менять нельзя, поэтому исправлено на стороне `android/`:
  - `android/app/src/main/kotlin/com/dpp/multistation/MainActivity.kt`: перед загрузкой веб-интерфейса определяется мажорная версия Chromium встроенного WebView (`WebSettings.getDefaultUserAgent`, `Chrome/(\d+)`, `webViewChromiumMajor`). Если она меньше `MIN_CHROMIUM_MAJOR = 111` (ориентир — `build.target` Vite 8 «baseline-widely-available»), вместо пустого экрана показывается сообщение «Веб-интерфейсу MultiStation нужен современный Android System WebView (Chromium 111 или новее). Сейчас установлен Chromium N…» с кнопками «Проверить снова» (пересоздаёт экран; после обновления WebView система сама перезапускает приложение) и «Настройки».
- Проверено: на API 29 после пересборки и установки показывается это сообщение («Сейчас установлен Chromium 74»), кнопки работают: «Проверить снова» остаётся на сообщении, «Настройки» открывает `SettingsActivity`; снимок `target/tmp/android-o/api29-old-webview.png`. На эмуляторе Android 16 (`dpp_test`) эта же сборка по-прежнему открывает веб-интерфейс (снимок `target/tmp/android-o/android16-after-guard.png`).
- Не проверено: сам веб-интерфейс на Android 10 — на стоковом образе его нечем открыть (WebView 74). На реальном телефоне Android 10 с обновлённым «Android System WebView» из Google Play ожидается нормальная работа; нужна проверка на устройстве.

Загрузки:
- Проверено на API 29 через отладочный мост WebView (CDP `Runtime.evaluate` на `http://127.0.0.1:3900`): вызов `window.__dppDownload.onBlobData("data:text/plain;base64,…","api29-test.txt","text/plain")` создал `/sdcard/Download/api29-test.txt` (33 байта, содержимое совпало), в MediaStore появилась строка `_display_name=api29-test.txt, _size=33, mime_type=text/plain`. WRITE_EXTERNAL_STORAGE для этого не понадобился (в манифесте он ограничен `maxSdkVersion="28"`). Тестовый файл после проверки удалён.
- Не проверено: обычный путь через кнопку скачивания в UI и загрузки по http(s) через DownloadListener на API 29 — UI не открывается (см. «Веб-интерфейс (найдено)»).

Разрешения на медиа:
- `SettingsActivity` открыта кнопкой «Настройки» с главного экрана (`am start` из shell на API 29 запрещён: activity не exported — это ожидаемо). Раздел: «Доступ к фото и видео: не разрешён» → кнопка «РАЗРЕШИТЬ ДОСТУП К ФОТО И ВИДЕО» → системный диалог «Allow MultiStation to access photos and media on your device?» → ALLOW → «Доступ к фото и видео: разрешён», `dumpsys package com.dpp.multistation` → `READ_EXTERNAL_STORAGE: granted=true` (в манифесте `maxSdkVersion="32"`). Снимок диалога: `target/tmp/android-o/api29-permission.png` (снят до нажатия ALLOW).

Удаление после проверки:
- Эмулятор `dpp_api29` остановлен и завершился, AVD удалён (`avdmanager delete avd -n dpp_api29`), образ удалён (`sdkmanager --uninstall "system-images;android-29;default;x86_64"`, пустой каталог `system-images/android-29` убран `rmdir`). В `system-images` остался только `android-36`. Эмулятор `dpp_test` погашен. Временные файлы с токеном сессии удалены.
- Не проверено: поведение на Android 8 и 9 (API 26–28) — образы не скачивались, эмуляторы не поднимались.

## Поправки после независимого ревью (2026-12-24)

Пункты 2, 3 и 5 выше описывают исходный вариант; в коде после ревью:

- SAF: проверка записи идёт в фоновом потоке; имя пробного файла уникальное; при выборе другой папки доступ к прежней снимается, снимаются ровно те права, что были сохранены.
- Сканер: сохраняются только поле ввода (не длиннее 8192 знаков), принятый код и статус; сводка выводится из кода заново.
- WebView: если версию Chromium определить не удалось (0), интерфейс загружается, а не блокируется сообщением.
