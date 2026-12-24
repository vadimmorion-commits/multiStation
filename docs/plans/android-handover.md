# Передаточная записка по Android

Для того, кто продолжит работу с Android-частью MultiStation без предыдущего контекста. Дата: 2026-12-24. Все пути — от корня репозитория, если не указано иное. Команды — для Git Bash на Windows.

## 1. Окружение

| Что | Версия | Где |
|---|---|---|
| ОС и оболочка | Windows, Git Bash | — |
| Node.js / npm | v24.16.0 | PATH (нужен для вспомогательных скриптов и разбора `uiautomator dump`) |
| Rust / Cargo | rustup с target `aarch64-linux-android` и `x86_64-linux-android` | `~/.cargo` (проверить: `rustup target list --installed`) |
| JDK | OpenJDK 17.0.21.1 | `%LOCALAPPDATA%\Android\jdk17\jdk-17.0.21.1+2` |
| Android SDK | platform android-36, build-tools 36.0.0, platform-tools (adb 1.0.41), emulator 37.3.10.0, cmdline-tools/latest | `%LOCALAPPDATA%\Android\Sdk` (`ANDROID_HOME`; `android/local.properties` нет) |
| Android NDK | 28.2.13676358 | `%LOCALAPPDATA%\Android\Sdk\ndk\28.2.13676358` |
| Системный образ эмулятора | android-36, тег `default`, x86_64 (сейчас единственный; образ API 29 для разовой проверки 2026-12-24 скачивался и удалён — см. §6) | `%LOCALAPPDATA%\Android\Sdk\system-images\android-36` |
| AVD | `dpp_test`: Android 16 (API 36), x86_64, 4 ядра, 2 ГБ RAM, 6 ГБ данных, экран 320×640 (density 160), `hw.keyboard=no`, Play Store нет, `adb root` доступен | `%USERPROFILE%\.android\avd\dpp_test.avd` (+ `dpp_test.ini`) |
| Gradle / AGP | wrapper 9.6.0, AGP 9.5.3; кэш `%USERPROFILE%\.gradle` заполнен | `android/gradle/wrapper/`, `android/build.gradle.kts` |
| Параметры сборки | `applicationId=com.dpp.multistation`, `minSdk=26`, `targetSdk=36`, `compileSdk=36`, `versionName` берётся из `Cargo.toml` (сейчас 0.2.9), `versionCode=2` | `android/app/build.gradle.kts` |

Зависимости приложения: `com.google.zxing:core:3.6.0`, CameraX 1.7.0 (`android/app/build.gradle.kts:79-84`).

Важно: `java` в PATH — 11.0.12, Gradle с ним не соберётся. Всегда задавать `JAVA_HOME` на JDK 17 (см. раздел 2).

`cmdline-tools`: `sdkmanager.bat` и `avdmanager.bat` лежат в `%LOCALAPPDATA%\Android\Sdk\cmdline-tools\latest\bin` и требуют тех же `JAVA_HOME` и `ANDROID_HOME`. Проверено 2026-12-24: `sdkmanager.bat --list`, `sdkmanager.bat "system-images;…"`, `sdkmanager.bat --uninstall`, `avdmanager.bat create avd … --force`, `avdmanager.bat delete avd -n …`.

## 2. Сборка и проверка

### Настройка оболочки

```bash
export MSYS_NO_PATHCONV=1
export SDK_DIR="$(cygpath -u "$LOCALAPPDATA")/Android/Sdk"
export PATH="$PATH:$SDK_DIR/platform-tools:$SDK_DIR/emulator"   # adb и emulator в PATH по умолчанию НЕ входят
export ANDROID_HOME="$(cygpath -w "$LOCALAPPDATA/Android/Sdk")"
export JAVA_HOME="$(cygpath -w "$LOCALAPPDATA/Android/jdk17/jdk-17.0.21.1+2")"
```

`MSYS_NO_PATHCONV=1` — чтобы `adb shell` не превращал пути вида `/sdcard/...` в локальные. Без добавления в `PATH` команда `adb` даёт `command not found` — тогда звать полным путём `"$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe"` (так проверялся запуск эмулятора 2026-12-24).

### Отладочный APK без Cargo

Проверено 2026-12-24: успешно (~31 с при up-to-date состоянии).

```bash
cd android
./gradlew --no-daemon --offline :app:assembleDebug
cd ..
ls -la android/app/build/outputs/apk/debug/app-debug.apk
```

`assembleRelease` даёт `android/app/build/outputs/apk/release/app-release.apk`; без заданного ключа (см. ниже) APK неподписанный.

### Скрипты сборки

```bash
bash scripts/build_android_apk.sh [--debug] [--skip-native]
```

- Без `--skip-native` сначала вызывает `scripts/build_android_lib.sh all` (то есть cargo), затем `./gradlew --no-daemon assembleDebug` (`--debug`) или `assembleRelease`.
- Копирует APK в `dist/MultiStation-<версия>-android.apk` и печатает отпечатки сертификата через `apksigner`.
- JDK 17 подставляет сам из `%LOCALAPPDATA%/Android/jdk17/*`.
- Подпись release — из переменных окружения: `DPP_ANDROID_KEYSTORE` (путь к `.jks`), `DPP_ANDROID_STORE_PASSWORD` (или `DPP_ANDROID_KEYSTORE_PASSWORD`), `DPP_ANDROID_KEY_ALIAS` (по умолчанию `my-key-alias`), `DPP_ANDROID_KEY_PASSWORD`. Без `DPP_ANDROID_KEYSTORE` скрипт печатает предупреждение и release не подписан.

В этом заходе скрипт не запускался (вызывает cargo) — прочитан целиком; в прошлых заходах `--debug` работал.

### Нативная библиотека (libdpp.so)

```bash
bash scripts/build_android_lib.sh [aarch64|x86_64|all]
```

- Компилирует Rust-ядро: `cargo build --release --offline --lib --target <triple>` компилятором NDK clang, API 26, с `-Wl,-z,max-page-size=16384` (страницы 16 КБ).
- Результат: `target/aarch64-linux-android/release/libdpp.so`, `target/x86_64-linux-android/release/libdpp.so`.
- Gradle-задача `copyNativeLibs` (`android/app/build.gradle.kts:54`, висит на `preBuild`) копирует существующие библиотеки в `android/app/build/jniLibs/<abi>/libdpp.so`; отсутствующий ABI пропускает с предупреждением.
- Когда пересобирать: после изменений в Rust-ядре (`src/`, включая всё, что встраивается в ядро при сборке Rust — см. `build.rs`), а также перед сборкой для телефона (нужен `aarch64`, то есть `all`). Изменения только в `android/` (Kotlin, манифест, ресурсы) пересборки библиотеки не требуют.
- Состояние на 2026-12-24: есть только `target/x86_64-linux-android/release/libdpp.so` (15 063 816 байт). `aarch64` нет — APK сейчас соберётся только с x86_64, для эмулятора. Для arm64-телефона нужно `build_android_lib.sh all` (нужен свободный cargo).

### Эмулятор

```bash
"$LOCALAPPDATA/Android/Sdk/emulator/emulator.exe" -avd dpp_test \
  -no-window -no-audio -no-snapshot -no-boot-anim -gpu swiftshader_indirect &
adb wait-for-device
until [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" = "1" ]; do sleep 2; done
```

Проверено 2026-12-24: загрузка ~30 с, устройство `emulator-5554`. Запускать в фоне через `run_in_background` или `mcp__mlai__job`: обычная фоновая команда Bash завершается с концом хода. Остановить: `adb emu kill`.

Фоновая задача Bash (`run_in_background`) может завершиться по таймауту (~10 мин) и погасить эмулятор: `adb emu kill` тогда отвечает `could not connect to TCP port 5556`. Для долгих проверок — `mcp__mlai__job` или перезапуск эмулятора.

Второй эмулятор одновременно (например, образ API 29 на порту 5556):

```bash
"$LOCALAPPDATA/Android/Sdk/emulator/emulator.exe" -avd dpp_api29 -port 5556 \
  -no-window -no-audio -no-snapshot -no-boot-anim -gpu swiftshader_indirect &
# в adb виден как emulator-5556; ко всем командам добавлять -s emulator-5556
adb -s emulator-5556 forward tcp:3901 tcp:3900   # отдельный локальный порт, чтобы не конфликтовать с tcp:3900 у emulator-5554
```

### Установка и запуск

```bash
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n com.dpp.multistation/.MainActivity
adb shell dumpsys activity activities | grep -m1 topResumedActivity
```

Проверено 2026-12-24: `install -r` → `Success`; сначала экран статуса с кнопкой «Настройки», через ~13 с WebView показывает веб-интерфейс («MultiStation — Распределённая персональная платформа»). Исключение — WebView старее Chromium 111: тогда вместо веб-интерфейса показывается сообщение «Веб-интерфейсу MultiStation нужен современный Android System WebView…» (см. §3, §6). На API 29 `SettingsActivity` не экспортирована (`am start -n …/.SettingsActivity` из adb shell даёт `Security exception … not exported`) — открывать кнопкой «Настройки» на главном экране.

### Проверка APK

```bash
bash scripts/verify_android_apk.sh --allow-unofficial android/app/build/outputs/apk/debug/app-debug.apk
```

Проверено 2026-12-24: проходит с предупреждением об отладочной подписи. Проверяет: SHA-256 сертификата подписи, `versionName` = версия из `Cargo.toml`, `minSdk = 26`, совпадение отпечатка с `OFFICIAL_CERT_SHA256` в `Signing.kt`. Флаг `--allow-unofficial` превращает неофициальную подпись в предупреждение; без него отладочный APK даёт exit 1. Без аргумента-пути берёт `dist/MultiStation-<версия>-android.apk`.

### Как смотреть, что на экране

```bash
adb exec-out screencap -p > shot.png                       # скриншот
adb shell uiautomator dump /sdcard/window.xml && adb pull /sdcard/window.xml   # дерево элементов с текстом и границами
```

Отладка WebView (только debug-сборка включает `WebView.setWebContentsDebuggingEnabled(true)`, `MainActivity.kt:114`):

```bash
adb forward tcp:9222 localabstract:webview_devtools_remote_$(adb shell pidof com.dpp.multistation | tr -d '\r')
```

После перезапуска процесса имя абстрактного сокета меняется (в нём pid). CDP доступен на `http://127.0.0.1:9222` (`GET /json` — цели, затем `Runtime.evaluate` по WebSocket, годится Node 24 с глобальным `WebSocket`). Через `Runtime.evaluate` можно звать JS-мосты (`window.__dppDownload.onBlobData(...)`), даже если сам бандл не загрузился на старом WebView.

`uiautomator dump`: атрибуты `text` и `bounds` лежат в одном `<node>`; разбирать построчно: `tr '<' '\n' | grep '^node' | grep 'text=' | grep -oE 'text="[^"]+"|bounds="\[[0-9]+,[0-9]+\]\[[0-9]+,[0-9]+\]"' | paste - -`. Если фильтровать весь XML по словам, пары `text`/`bounds` сдвигаются на узлах без текста.

## 3. Устройство кода

Весь код — в `android/app/src/main/kotlin/com/dpp/multistation/` (12 файлов, ~3550 строк). Плюс:
- `android/app/src/main/AndroidManifest.xml` — активности, сервис, провайдер, разрешения, `<queries>`, `android:icon` / `android:roundIcon`;
- `android/app/src/main/res/xml/file_paths.xml` — пути FileProvider;
- `android/app/src/main/res/` — значок приложения: `drawable/ic_launcher_foreground.xml`, `drawable/ic_launcher_monochrome.xml`, `values/colors.xml` (`ic_launcher_background` #0F172A), `mipmap-anydpi-v26/ic_launcher.xml` и `ic_launcher_round.xml` (adaptive + monochrome), PNG `mipmap-{mdpi,hdpi,xhdpi,xxhdpi,xxxhdpi}/ic_launcher(.round).png` (48/72/96/144/192 px) (при `minSdk=26` устройства берут adaptive-вариант, PNG — запас); знак повторяет `web/public/favicon.svg` (тёмный фон, пунктирный круг, треугольник, бирюзовый центр, три белых узла);
- `android/app/build.gradle.kts` — версия из `Cargo.toml`, подпись, `copyNativeLibs`, зависимости;
- `android/build.gradle.kts`, `android/settings.gradle.kts`, `android/gradle.properties`, `android/gradlew(.bat)`, `android/gradle/wrapper/`.

Файлы:

- `DppCore.kt` — `System.loadLibrary("dpp")` и JNI-обёртки к `libdpp.so` (модуль `src/android.rs`): `start(dataDir, port, peerPort, name)`, `stop`, `token`, `setDeviceInfo`, `setNetworkState`, `setPowerState`, `setMediaBridge`, `setMediaStore`, `setSafFolder`, `setInstallBridge`, `setApkPath`. Здесь же `object NodeState`: `url`, `token`, `error`, `official`, `LOCAL_PORT = 3900`, `PEER_PORT = 4000`.
- `DppService.kt` — foreground-сервис (тип `specialUse`), хозяин узла. В рабочем потоке вызывает `DppCore.start(..., filesDir, LOCAL_PORT, PEER_PORT, name)` и кладёт результат в `NodeState`; при занятых портах ставит `NodeState.error`. Держит `MulticastLock("dpp-discovery")` для обнаружения в локальной сети; слушает `ConnectivityManager.NetworkCallback` (`:35`) и передаёт ядру состояние сети и питания (`setNetworkState`, `setPowerState`). `pushNetworkState()` (`:109`): `metered` — у сети нет `NET_CAPABILITY_NOT_METERED`; `saving` — системный Data Saver ИЛИ экономия энергии (`PowerManager.isPowerSaveMode`); в ядро уходит `allowed = (!metered || Prefs.allowMetered) && (!saving || Prefs.allowDataSaver)`. Приёмники: `saverReceiver` на `ConnectivityManager.ACTION_RESTRICT_BACKGROUND_CHANGED` (`:41`, регистрация `:86`, `RECEIVER_NOT_EXPORTED` на API 33+), `batteryReceiver` на `ACTION_POWER_SAVE_MODE_CHANGED` дополнительно зовёт `pushNetworkState()` (`:48`). Служебное действие `ACTION_REFRESH` (`:350`) и `refreshState(context)` (`:352`) — старт сервиса только для немедленного пересчёта сети после смены галок в настройках (`onStartCommand`, `:132`). Опрашивает собственный API узла (`http://127.0.0.1:3900/api/...` с токеном) для уведомлений, геопозиции и событий; создаёт каналы уведомлений «Узел MultiStation», «События и уведомления», «Тихие уведомления».
- `MainActivity.kt` — главный экран: один WebView на весь экран. В `onCreate` вызывает `DppService.start(this)` (`:245`) и запускает `waitForNode` (`:75`): пока `NodeState.url` пуст — экран статуса и кнопка «Настройки», при ошибке — текст ошибки, при появлении URL — если мажорная версия встроенного WebView (`webViewChromiumMajor`, `:799`: `Chrome/(\d+)` из `WebSettings.getDefaultUserAgent`) не меньше `MIN_CHROMIUM_MAJOR = 111` (`:764`) или определить её не удалось (0) — `webView.loadUrl(url)` один раз, иначе `showOldWebView()` (`:103`): текст «Веб-интерфейсу MultiStation нужен современный Android System WebView (Chromium 111 или новее)…» и кнопки «Проверить снова» (`recreate()`) и «Настройки». `shouldOverrideUrlLoading` (`:130`) оставляет внутри только адреса своего узла (`isNodeUrl`, `:257`: `http`, host `127.0.0.1` или `localhost`, порт = порт узла), остальные ссылки открывает во внешнем браузере. JS-мосты: `__dppDownload` (скачивание blob:/data:/http в «Загрузки» через MediaStore на API 29+, на API 26–28 — в общую папку с `WRITE_EXTERNAL_STORAGE`; `handleDownload` `:475`), `__dppScanner`, `onShowFileChooser` (`:149`, системный выбор файлов), `handlePermissionRequest` (`:198`, `:399`; микрофон/камера для WebView, только для origin своего узла). Диплинк `dpp://invite/…` (intent-filter VIEW/BROWSABLE на `MainActivity`, `launchMode=singleTask`): `handleDeepLink` (`:347`) → `pendingScan` → после `onPageFinished` (`:140`) `deliverScan` (`:358`) вызывает JS (`window.__dppLastScan`, событие `dpp:scan`, `window.__dppOnScan`) и `inviteFillJs` (`:376`) подставляет код в форму «Войти в семью» раздела «Сеть и каналы». При пересоздании Activity (поворот) диплинк повторно не обрабатывается (`savedInstanceState == null`, `:247`). `askNotificationPermission()` — в `onCreate` (`:116`, функция `:735`). Отступы под системные панели — `applySystemBarInsets` (`:785`).
- `QrScannerActivity.kt` — сканер QR (CameraX + ZXing core), ручной ввод кода, подтверждение; возвращает результат в `MainActivity` (`REQ_SCAN = 15`) или в `SettingsActivity`. Понимает два вида кода: приглашение в семью (`dpp://invite/…`) и код контакта (`dppc2.…`). `onSaveInstanceState` (`:170`) сохраняет только введённый вручную текст (не длиннее 8192 знаков), принятый код и статус; вид кода и сводка после поворота выводятся из кода заново (заодно перепроверяется срок приглашения), камера ставится на паузу, если код уже принят.
- `BootReceiver.kt` — по `BOOT_COMPLETED` запускает `DppService`, если в `Prefs.autostart` включён автозапуск. Здесь же `object Prefs` (SharedPreferences `dpp_prefs`): `autostart`, `allow_metered`, `allow_data_saver`, `location_share`, `saf_folder`.
- `SettingsActivity.kt` — настройки: автозапуск, метровая сеть, экономия трафика, отправка геопозиции, выбор SAF-папки, отключение оптимизации батареи, сканер QR, переход в «Рекомендации по месту». Переключатели «Разрешить обмен с устройствами по мобильной сети» и «Синхронизировать при экономии трафика/энергии» после сохранения зовут `DppService.refreshState(this)` — новое значение применяется сразу. SAF: при выборе папки учитываются реальные флаги из `data.flags` (при нуле — `READ|WRITE`, откат на `READ` только при `SecurityException`); `verifySaf()` (`:223`) и кнопка «Проверить запись в папку» запускают `SafFolder.writeProbe` в фоновом потоке (пока идёт проверка — «(проверяется запись…)»); строка статуса «Папка SAF: <uri> (запись проверена)» / «(запись не работает: …)», после перезапуска — «(запись разрешена)» / «(только чтение…)» / «(доступ не сохранился)»; `clearSafFolder()` (`:206`) снимает постоянный доступ (`releaseSafPermission`, `:212`); при выборе другой папки доступ к прежней тоже снимается. Медиа: строка «Доступ к фото и видео: …», кнопка запроса (`askMediaPermission`, `:249`, разрешения — `MediaStoreBridge.mediaPermissions()`, `MediaStoreBridge.kt:30`).
- `SafFolder.kt` — `writeProbe(context, treeUri)` (`:16`): проверяет, что постоянный доступ есть и с правом записи (`persistedUriPermissions`), создаёт через `DocumentsContract.createDocument` файл с уникальным именем `MultiStation-probe-<8 знаков>.txt` (чужой файл не затрагивается), пишет метку, читает обратно и сверяет, удаляет в `finally`; возвращает `null` или текст ошибки; вызывать только вне UI-потока.
- `StorageAdvisor.kt` — логика «Рекомендаций по месту»: отчёт о занятом месте; давно не открывавшиеся приложения (порог 90 дней, `UsageStatsManager`, свежеустановленные исключены); дубликаты медиа (сначала по размеру и имени, затем SHA-256). Удаление — только через системное окно `MediaStore.createDeleteRequest` (API 30+); в группе одна копия остаётся с выключенным чекбоксом; немедийные файлы из «Загрузок» помечаются «удалите вручную»; перед системным окном проверяется, что оставляемая копия на месте.
- `StorageAdvisorActivity.kt` — экран «Рекомендации по месту» (три раздела), запрос разрешений на медиа (`requestMediaPermission`, `:618`), переход к особому доступу «Статистика использования» (`openUsageAccessSettings`, `:366`), поддержка частичного доступа `READ_MEDIA_VISUAL_USER_SELECTED`.
- `MediaStoreBridge.kt` — чтение фото/видео из MediaStore, снимок для ядра (`setMediaStore`), `openFd` по JNI, `mediaPermissions()` / `hasMediaPermission()` (API 34+: IMAGES + VIDEO + VISUAL_USER_SELECTED; 33: IMAGES + VIDEO; ниже: READ_EXTERNAL_STORAGE).
- `InstallBridge.kt` — установка APK системным установщиком через FileProvider (`install(path)`: 0 — установщик открыт, 1 — нужно разрешить установку неизвестных приложений, -1 — ошибка).
- `Signing.kt` — `OFFICIAL_CERT_SHA256` (отпечаток официального ключа владельца) и `isOfficial(context)`; при неофициальной подписи в интерфейсе показывается баннер.

Как запускается узел и открывается веб-интерфейс:
1. `MainActivity.onCreate` → `DppService.start(this)` (foreground service, API 26+).
2. `DppService` → `startForeground` → рабочий поток: загрузка `libdpp.so` (`DppCore`), `DppCore.start(filesDir, 3900, 4000, name)`.
3. Rust-ядро (`src/android.rs`, `src/server.rs`) поднимает локальный HTTP на `127.0.0.1:3900` и peer-порт 4000, возвращает URL с токеном (`http://127.0.0.1:3900/?t=…`).
4. `NodeState.url` → `MainActivity.waitForNode` делает `loadUrl(url)` → в WebView открывается интерфейс из `web/`.

Как именно собранный `web/` попадает в нативное ядро, в этой задаче не проверялось — смотреть `build.rs` и `src/server.rs`.

## 4. Разрешения

Сверено с `android/app/src/main/AndroidManifest.xml`.

| Разрешение | Зачем | Когда спрашивается |
|---|---|---|
| `INTERNET` | локальный сервер и связь между узлами | не спрашивается |
| `ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE` | `ConnectivityManager`, Wi-Fi, режимы сети | не спрашивается |
| `CHANGE_WIFI_MULTICAST_STATE` | `MulticastLock("dpp-discovery")` для обнаружения узлов в локальной сети (`DppService.kt:69`) | не спрашивается |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_SPECIAL_USE` | постоянный сервис узла (подтип `specialUse` описан в манифесте) | не спрашивается |
| `POST_NOTIFICATIONS` | уведомления сервиса, событий, тихие (Android 13+) | системный диалог в `MainActivity.onCreate` (`askNotificationPermission`, `MainActivity.kt:116`, `:735`) |
| `RECEIVE_BOOT_COMPLETED` | автозапуск после перезагрузки (`BootReceiver`), только если включён «Автозапуск» (по умолчанию выключен) | не спрашивается |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | кнопка отключения оптимизации батареи в настройках | системный диалог по нажатию кнопки |
| `ACCESS_COARSE_LOCATION`, `ACCESS_FINE_LOCATION` | отправка геопозиции, когда включено «Отправка геопозиции»; `DppService` проверяет `ACCESS_FINE_LOCATION` | системный диалог при включении геопозиции (по коду; на устройстве не проверялось) |
| `CAMERA` | сканер QR (`QrScannerActivity`) и камера для WebView | при открытии сканера; при запросе камеры страницей своего узла (`handlePermissionRequest`) |
| `RECORD_AUDIO` | микрофон для WebView (голосовые сообщения, видеосвязь) | при первом запросе микрофона страницей своего узла (`handlePermissionRequest`) |
| `MODIFY_AUDIO_SETTINGS` | объявлено для аудио WebView/WebRTC; в Kotlin напрямую не используется | не спрашивается |
| `WRITE_EXTERNAL_STORAGE` (`maxSdkVersion=28`) | скачивание в «Загрузки» на Android 8–9 (API 26–28) мимо MediaStore | при первом таком скачивании (`REQ_WRITE_DOWNLOAD`) |
| `REQUEST_INSTALL_PACKAGES` | установка APK из приложения (`InstallBridge`) | открывается системный экран «Установка неизвестных приложений» (`ACTION_MANAGE_UNKNOWN_APP_SOURCES`) |
| `READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`, `READ_MEDIA_VISUAL_USER_SELECTED` (33/34+), `READ_EXTERNAL_STORAGE` (`maxSdkVersion=32`) | медиатека для «Рекомендаций по месту» и снимка медиа для ядра; на Android 14+ возможен частичный доступ (выбранные фото) | системный диалог из `StorageAdvisorActivity` (`requestMediaPermission`) по кнопке и из `MediaStoreBridge` |
| `PACKAGE_USAGE_STATS` | особый доступ «Статистика использования» для списка давно не открывавшихся приложений | не runtime-разрешение: пользователь включает вручную на системном экране (`openUsageAccessSettings`) |
| `<queries>` MAIN/LAUNCHER | без него Android 11+ не показывает установленные пользователем приложения | не спрашивается |
| `<uses-feature>` camera / microphone / location, `required="false"` | приложение ставится и на устройства без этих датчиков | — |

Прочее из манифеста: `allowBackup="false"`, `usesCleartextTraffic="true"` (локальный HTTP узла на loopback).

## 5. Состояние

Источники: `docs/plans/android-report-a.md` … `android-report-n.md`, `docs/plans/android-report-o.md`, `docs/plans/android-plan.md`, `docs/plans/android-tz.md`, `docs/android-integration.md`, `docs/plans/TODO.md`.

### Сделано и проверено

- Этапы A–E: нативная библиотека на NDK, APK, WebView с локальным интерфейсом, foreground-сервис, настройки, разрешения, MediaStore, сканер QR, геолокация (код), уведомления.
- Отчёты `-g` … `-n` — проверки на эмуляторе `dpp_test` (API 36, x86_64, headless):
  - `-g` (А1): WebView — выбор файлов, диалоги, разрешения, загрузки в «Загрузки» через MediaStore.
  - `-h` (А2): сканер QR (ручной ввод), приглашение `dpp://invite/…`, поворот экрана.
  - `-i` (А3): обновление поверх 0.2.9, `media_bridge`, фон/Doze, батарея.
  - `-j` (А4): 16 скриншотов экранов, вёрстка на 320×640.
  - `-k` (А5): `scripts/verify_android_apk.sh`.
  - `-l` (А6): клиент посредника — подключение, доставка запроса через соседа-посредника, фон/Doze/энергосбережение.
  - `-m` (А7): «Рекомендации по месту» — отчёт о месте, давние приложения, дубликаты, частичный доступ; перепроверка сборки arm64.
  - `-n` (проверка ревью, коммит `d1f1bc2`): картинка и видео в «Загрузках», сохранённые самим MultiStation, не считаются двумя копиями; удаление не стирает единственный экземпляр; снятые отметки не возвращаются; перед системным окном проверяется, что оставляемая копия на месте; немедийные файлы из «Загрузок» помечены «удалите вручную»; список давних приложений показывает установленные пользователем (Android 11+) и не показывает недавно установленные; WebView открывает только порт своего узла; сканер QR и `dpp://invite` работают, в том числе после поворота экрана.
- 2026-12-24 (этот заход, без cargo): `./gradlew --no-daemon --offline :app:assembleDebug` из `android/` — успешно; headless-эмулятор `dpp_test` поднят; `adb install -r` отладочного APK — `Success`; запуск `MainActivity` — экран с кнопкой «Настройки», затем (~13 с) веб-интерфейс; `verify_android_apk.sh --allow-unofficial` — прошёл с предупреждением об отладочной подписи.
- Волна O (`docs/plans/android-report-o.md`, 2026-12-24, без cargo; сборка `:app:assembleDebug`, установка `adb install -r` на эмуляторы):
  - Значок приложения (adaptive + monochrome + legacy PNG в `res/`) — виден в меню приложений на `dpp_test`.
  - Сканер QR: ручной текст `dppc2.ManualTest42` и принятый синтетический код `dpp://invite/…` сохраняются после поворота в ландшафт и обратно.
  - SAF-папка: выбор папки через DocumentsUI → «(запись проверена)», файл-проба создаётся, читается и удаляется; после `am force-stop` статус «(запись разрешена)», кнопка проверки снова даёт «(запись проверена)»; очистка снимает постоянный доступ (`dumpsys uri_grants` без записей); `/api/platform` отдаёт `device.saf_folder` с URI папки.
  - Сеть (Android 16, `dpp_test`): `cmd netpolicy set restrict-background true` → `device.network.peer_allowed:false` без перезапуска; включение галки экономии трафика → `true`; экономия энергии (`dumpsys battery unplug`, `dumpsys battery set level 50`, `cmd power set-mode 1`) → `low_power:true`, с галкой `peer_allowed:true`, без неё `false`; `svc wifi disable` (мобильная сеть `MOBILE[NR]`, `metered:true`) → без галки мобильной сети `peer_allowed:false`, с галкой `true`; после `svc wifi enable` — `metered:false`, `peer_allowed:true`. Настройки эмулятора возвращены (галки выключены, Data Saver и экономия энергии выключены, `dumpsys battery reset`).
  - Android 10 (API 29, стоковый образ `system-images;android-29;default;x86_64`, временный AVD `dpp_api29`, порт 5556): установка `Success`, узел стартовал (`/api/platform`: `version:0.2.9`, `os_version:10`, `sdk_int:29`, `capabilities.saf_folder/media_index/media_store/tls: true`); загрузка в «Загрузки» через MediaStore проверена вызовом JS-моста `__dppDownload.onBlobData` по CDP (файл 33 байта в `/sdcard/Download`, содержимое совпало, строка в MediaStore `downloads`); медиа-разрешение: диалог «Allow MultiStation to access photos and media…» → «Доступ к фото и видео: разрешён», `READ_EXTERNAL_STORAGE: granted=true`. Веб-интерфейс на стоковом образе не открывается: WebView — Chromium 74, бандл (`??`, `??=`, `?.`) даёт `SyntaxError`; в `MainActivity.kt` добавлена проверка версии — при Chromium < 111 показывается сообщение с версией и кнопками «Проверить снова» / «Настройки» (проверено на API 29; на Android 16 веб-интерфейс открывается как прежде). После проверки AVD и образ удалены, `dpp_test` погашен.
- Независимое ревью волны O (2026-12-24, эмулятор `dpp_test`): проверка SAF-папки вынесена из UI-потока; пробный файл получает уникальное имя; при смене папки доступ к прежней снимается (после выбора второй папки остаётся одно разрешение, после очистки — ни одного, пробных файлов не остаётся); сканер после поворота восстанавливает поле ввода и сводку принятого приглашения; если версию WebView определить не удалось, интерфейс всё равно загружается (эта ветка на устройстве не воспроизводилась).

### Сделано, но не проверено

- Реальное сканирование QR камерой: headless-эмулятор даёт чёрный кадр — проверен только ручной ввод и подстановка кода.
- Геолокация реальным фиксом (только код и проверка разрешения).
- Вибрация, тихие часы; визуально — уведомление прогресса скачивания.
- Обнаружение в локальной сети (UDP 43100, `MulticastLock`) на реальном Wi-Fi; синхронизация телефон↔ПК и работа под Doze с реальным пиром.
- SAF-папка: выдача только чтения не воспроизводилась; использование папки ядром (перенос/резервные копии) не проверялось — в `src/` `saf_folder` только отдаётся в `/api/platform`; реальные прошивки — на телефоне.
- Сетевые режимы: проверены на эмуляторе (Android 16) по `device.network` в `/api/platform`; реальная сеть оператора, переключение Wi‑Fi ↔ мобильная, поведение под Doze — на телефоне.
- Android 10 (API 29): установка, узел, загрузка через MediaStore (вызовом моста по CDP) и медиа-разрешение проверены; обычное скачивание через UI и `DownloadListener` не проверялись (веб-интерфейс на стоковом WebView 74 не открывается); веб-интерфейс на реальном Android 10 с обновлённым WebView не проверялся.
- Android 8–9 (API 26–28): не проверялись — образы не скачивались (там WebView ещё старее; загрузка на API 26–28 идёт мимо MediaStore через `WRITE_EXTERNAL_STORAGE`).
- arm64 (aarch64): сборка проверялась в прошлых заходах, запуска на arm64-устройстве не было; сейчас `target/aarch64-linux-android/release/libdpp.so` отсутствует.
- Применение плана упорядочивания (apply) и запись в `/sdcard/A3Organized`.
- Реальная установка APK системным установщиком (неизвестные источники) и раздача между устройствами.

### Не сделано

- Официально подписанный релизный APK ключом владельца: `OFFICIAL_CERT_SHA256` в `Signing.kt` заполнен, но пересборка и проверка с этим ключом не делались. В `dist/` лежит `MultiStation-0.2.9-android.apk` с отладочной подписью (`CN=Android Debug`, проверено 2026-12-24) — это не выпуск; `MultiStation-0.2.4-android.apk` — старый.
- Публикация в GitHub Releases (APK + манифест и подпись).
- Перенос медиа на домашний узел и упорядочивание добавленных папок (в интерфейсе — «в следующих версиях»).
- Серверная часть QR-входа и родительского режима в ядре.
- Пункты `docs/plans/TODO.md`, помеченные как не начатые (в т. ч. Android-часть детского режима, строки 35, 329 и далее).

## 6. Известные проблемы и ловушки

- `java` в PATH — 11.0.12; Gradle 9.6 / AGP 9.5 требуют JDK 17. Либо `JAVA_HOME` вручную, либо `scripts/build_android_apk.sh` (подставит сам), либо как в разделе 2.
- В Git Bash без `MSYS_NO_PATHCONV=1` `adb shell` портит пути `/sdcard/...`. `$LOCALAPPDATA` в bash имеет вид `C:\Users\...` — в кавычках bash работает, для Gradle/Java нужен `cygpath -w`.
- `adb` и `emulator` в PATH по умолчанию не входят (`adb: command not found`) — добавить в PATH как в разделе 2 или звать полным путём `"$LOCALAPPDATA/Android/Sdk/platform-tools/adb.exe"`, `"$LOCALAPPDATA/Android/Sdk/emulator/emulator.exe"`.
- Без `ANDROID_HOME` (и без `android/local.properties`) Gradle не найдёт SDK. Скрипты подставляют `$LOCALAPPDATA/Android/Sdk` сами.
- `--offline` работает благодаря заполненному кэшу `%USERPROFILE%\.gradle`; сеть для сборки не нужна. Привычный запуск gradle — с `--no-daemon`.
- `copyNativeLibs` копирует только существующие `target/<triple>/release/libdpp.so`. Нет aarch64 — APK соберётся только x86_64 с предупреждением Gradle. Для эмулятора это нормально, для телефона — нет. `-x copyNativeLibs` пропускает копирование (тогда `android/app/build/jniLibs/` должен быть уже заполнен).
- `versionName` берётся из `Cargo.toml` корня, а не из `android/`. Сменили версию — пересоберите APK; `verify_android_apk.sh` сверяет версию с `Cargo.toml`.
- Headless-эмулятор: камера даёт чёрный кадр (сканер — только ручной ввод); экран 320×640, нижняя системная панель перекрывает самую нижнюю кнопку экрана — прокручивать; `hw.keyboard=no` — текст вводить через `adb shell input text` или через uiautomator.
- Фоновые команды Bash умирают с концом хода; эмулятор и долгие проверки — через `run_in_background` или `mcp__mlai__job`. После `adb emu kill` эмулятор грузится ~30 с.
- Отладочный APK: `Signing.isOfficial` = false → баннер «неофициальная сборка»; `verify_android_apk.sh` без `--allow-unofficial` даёт exit 1. APK с другой подписью поверх не встанет (сначала удаление, данные пропадут).
- Список давних приложений: свежеустановленные не попадают (порог 90 дней). Для проверки: поставить тестовое приложение с targetSdk ≥ 30, сдвинуть дату эмулятора (`adb shell settings put global auto_time 0`, затем задать дату), после проверки вернуть `auto_time 1`; выдать доступ «Статистика использования» (`adb shell appops set com.dpp.multistation GET_USAGE_STATS allow`).
- Удаление дубликатов: системное окно `MediaStore.createDeleteRequest` только на API 30+. Если «оставляемую» копию удалить снаружи, приложение откажет («Файл, который должен остаться… ничего не удалено»). Частичный доступ к медиа и прочие разрешения в проверках раздавались через `adb shell pm grant com.dpp.multistation <разрешение>` — на эмуляторе без экрана это быстрее штатных диалогов.
- CDP-сокет WebView содержит pid: `adb shell pidof com.dpp.multistation` → `webview_devtools_remote_<pid>`.
- Старый WebView на стоковых образах Android 8–10: у API 29 default — Chromium 74.0.3729.185. Бандл веб-интерфейса (Vite 8, target по умолчанию baseline-widely-available) использует `??`, `??=`, `?.` → `Uncaught SyntaxError: Unexpected token ?` и пустой экран при загруженной странице. `MainActivity.kt` проверяет мажорную версию Chromium из UA и при < 111 показывает сообщение с кнопками «Проверить снова» / «Настройки». На стоковом образе API 29 веб-интерфейс не открыть (обновить WebView в AOSP-образе без Play нельзя); на реальном телефоне WebView обновляется из Google Play.
- Экономия энергии на эмуляторе: `settings put global low_power 1` при зарядке сбрасывается. Рабочая последовательность: `adb shell dumpsys battery unplug; adb shell dumpsys battery set level 50; adb shell cmd power set-mode 1` (обратно: `cmd power set-mode 0`, `dumpsys battery reset`).
- Образ API 29: `system-images;android-29;default;x86_64` — скачивание ≈690 МБ (689 676 765 байт), после распаковки 3,2 ГБ; перед скачиванием согласовать место с владельцем. Удаление: `avdmanager.bat delete avd -n <avd>`, `sdkmanager.bat --uninstall "system-images;android-29;default;x86_64"`; пустой каталог `$LOCALAPPDATA/Android/Sdk/system-images/android-29` может остаться — убрать `rmdir`.
- `SettingsActivity` не экспортирована: `adb shell am start -n com.dpp.multistation/.SettingsActivity` на API 29 даёт `Security exception … not exported`. Открывать кнопкой «Настройки» на главном экране.
- Токен сессии узла лежит в `files/dpp/ui-session.json`; на debug-сборке читается `adb shell run-as com.dpp.multistation cat files/dpp/ui-session.json`. Не печатать токен в чат и отчёт (брать в переменную), временные файлы с ним удалять.
- В `android/app/src/main/res/` были только `xml/file_paths.xml`; в волне O добавлен значок (adaptive + legacy PNG, см. §3), знак взят из `web/public/favicon.svg`, `web/` не менялся.
- В рабочей копии могут быть незакоммиченные правки другого агента (например, в `web/`). Коммит и пуш делает другой агент; не смешивать с ними свои изменения. `cargo` запускать только с подтверждения владельца, что он свободен.
- После проверок Doze/батареи вернуть настройки эмулятора (`auto_time 1`, выданные разрешения, `adb shell am force-stop com.dpp.multistation`).

## 7. Следующие шаги по порядку

1. Официальная подпись релизного APK: `scripts/build_android_lib.sh all` (нужен свободный cargo), затем `scripts/build_android_apk.sh` с `DPP_ANDROID_KEYSTORE`, `DPP_ANDROID_STORE_PASSWORD` (или `DPP_ANDROID_KEYSTORE_PASSWORD`), `DPP_ANDROID_KEY_ALIAS`, `DPP_ANDROID_KEY_PASSWORD`; проверить `verify_android_apk.sh` без `--allow-unofficial`. — малый (нужны ключ владельца и свободный cargo).
2. Публикация релиза в GitHub Releases (APK + манифест и подпись). — малый.
3. Проверка на реальном телефоне по разделу 8. — средний.
4. Android 8–9 (API 26–28) на стоковых образах: проверить установку, узел, загрузки (там путь API 26–28 через `WRITE_EXTERNAL_STORAGE`, а не MediaStore), медиа-разрешения; веб-интерфейс без обновлённого WebView не откроется — убедиться, что показывается сообщение о версии WebView. — средний (образы ≈0,7–1 ГБ, скачивать с согласования владельца).
5. Довести SAF-папку до использования ядром: сейчас `/api/platform` только отдаёт `device.saf_folder`, запись в папку ядром (резервные копии/перенос) не подключена; выдача только чтения не проверялась. — средний.
6. Перенос медиа на домашний узел и упорядочивание добавленных папок (apply). — большой.
7. Серверная часть QR-входа и родительского режима в ядре. — большой.
8. Мелочи: обновить `dist/` (APK + манифест/подпись) после правок волны O; проверить веб-интерфейс на Android 10–11 с обновлённым WebView (реальный телефон). — малый.

## 8. Что проверить на настоящем телефоне

Эмулятор этого не показывает или показывает иначе:

- Камера: реальное сканирование QR (приглашение `dpp://invite/…` и контакт `dppc2.…`), диалог `CAMERA`, качество превью, поворот, ручной ввод.
- Геолокация: реальный фикс, диалог разрешения, передача с согласием, поведение при отказе.
- Уведомления: `POST_NOTIFICATIONS` (Android 13+), каналы, тихие часы, вибрация, уведомление foreground-сервиса.
- Реальный Wi-Fi: обнаружение узлов (UDP 43100, `MulticastLock`), обмен с ПК и вторым телефоном, метровая сеть и экономия трафика, режим самолёта и возврат в сеть.
- Doze и энергосбережение: работа узла в фоне, автозапуск после перезагрузки (`BootReceiver`), особенно на прошивках с агрессивной экономией (Xiaomi, Huawei, Samsung и подобные).
- arm64-устройство: APK с arm64-v8a (нужна `build_android_lib.sh all`), запуск, страницы 16 КБ на Android 15+.
- Установка APK из приложения: системный установщик, «неизвестные источники» (`REQUEST_INSTALL_PACKAGES`), обновление поверх старой версии.
- Медиа: разрешения на разных версиях (12 и ниже, 13, 14 с частичным доступом), удаление дубликатов через системное окно, «Загрузки» с файлами разных типов, большие файлы и медленное скачивание.
- SAF-папка: выбор папки на разных прошивках и запись в неё; выдача только чтения (приложение должно показать «(только чтение…)» / «(запись не работает: …)»).
- WebView на Android 10–11 (и 8–9): с обновлённым «Android System WebView» из Google Play веб-интерфейс должен открываться; при старом — сообщение о версии и кнопка «Проверить снова» после обновления. На стоковом образе API 29 (Chromium 74) бандл не разбирается.
- Скачивание из веб-интерфейса на Android 10: кнопка в UI → файл в «Загрузки»; отдельно — загрузки по http(s) через `DownloadListener` (на API 29 проверен только вызов моста `__dppDownload.onBlobData` по CDP).
- Лимитная сеть и экономия трафика в реальных условиях: мобильная сеть оператора, переключение Wi‑Fi ↔ мобильная, Data Saver и экономия энергии, включённые в настройках системы.
- Реальные размеры экрана и поворот: разные плотности, вырезы, системные панели, клавиатура в сканере.
- Переход по `dpp://invite/...` из браузера или мессенджера (внешний интент).
