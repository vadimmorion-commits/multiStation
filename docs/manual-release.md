# Ручная сборка и выпуск релиза

Инструкция для владельца: как собрать Android-APK и Windows-версию, подписать и опубликовать. Пароли и ключи в репозиторий не кладутся: они хранятся у вас вне проекта.

## Что нужно один раз

| Что | Где лежит |
|---|---|
| Ключ подписи релизов (манифест обновлений) | `%USERPROFILE%\.dpp-release\release.key` |
| Настройки зеркал и токены | `%USERPROFILE%\.dpp-release\mirrors.json` (пример: `scripts/mirrors.example.json`) |
| Ключ подписи Android (`my-release-key.jks`) | где вы его храните, путь знаете только вы |
| Git Bash | `C:\Program Files\Git\bin\bash.exe` |
| Android SDK, NDK, JDK 17 | `%LOCALAPPDATA%\Android\Sdk`, `...\Android\jdk17` (скрипты находят сами) |
| `gh` (GitHub CLI), вход через `gh auth login` | один раз |

Важно: в PowerShell команда `bash` запускает заглушку WSL, а не Git Bash. Скрипты `.sh` запускайте только из Git Bash (меню «Пуск» → Git Bash) или так:

```
& "C:\Program Files\Git\bin\bash.exe" scripts/build_android_apk.sh
```

## Порядок для нового релиза

Номер версии берётся из `Cargo.toml` и попадает в имя файлов. Сначала поднимите версию (`Cargo.toml` и `Cargo.lock`) и закоммитьте.

Android собирается раньше Windows: сборка Windows сохраняет готовый APK и вносит его в подписанный манифест.

### Шаг 1. Android-APK с вашим ключом

Откройте Git Bash и перейдите в корень проекта:

```
cd /c/Work/Install/mlai_project1/multiStation
export DPP_ANDROID_KEYSTORE="C:/путь/до/my-release-key.jks"
export DPP_ANDROID_STORE_PASSWORD="пароль хранилища"
export DPP_ANDROID_KEY_PASSWORD="пароль ключа"
export DPP_ANDROID_KEY_ALIAS="my-key-alias"
scripts/build_android_apk.sh
```

Не вводите пароли в чат и не записывайте их в файлы проекта. Окно терминала после работы закройте: переменные живут только в нём.

Что делает скрипт: собирает `libdpp.so` под телефон (`scripts/build_android_lib.sh`), затем APK через Gradle и кладёт его в `dist\MultiStation-<версия>-android.apk`.

Проверьте подпись. В конце скрипт печатает отпечаток SHA-256. Он должен быть таким:

```
0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250
```

Если отпечаток другой (например, в выводе есть `CN=Android Debug`), это отладочная сборка или не тот ключ. Такой APK в релиз класть нельзя: приложение пометит его как неофициальный.

Флаги скрипта: `--debug` собирает отладочный APK (без вашего ключа, для проверки сборки), `--skip-native` пропускает пересборку `libdpp.so`.

Установите APK на телефон и проверьте запуск, прежде чем публиковать.

### Шаг 2. Windows-версия и подпись манифеста

В PowerShell, из корня проекта (лучше из чистой копии репозитория на нужном коммите, а не из рабочей папки):

```
powershell -ExecutionPolicy Bypass -File scripts/build_installer.ps1
```

Скрипт запускает проверку типов, собирает веб-часть и `dpp.exe`, делает zip и установщик в `dist\`, подписывает `release-manifest.json` и `release-status.json` вашим ключом `release.key`. Адреса зеркал для манифеста берутся из `scripts/mirrors.txt`. APK из шага 1 входит в манифест автоматически, если лежит в `dist\` с тем же номером версии.

Без файла `release.key` релиз остаётся неподписанным, и автообновление его отклонит.

### Шаг 3. Публикация

1. GitHub (создаёт релиз и загружает файлы; добавьте `.apk`, если он есть):

```
gh release create vX.Y.Z --repo vadimmorion-commits/multiStation --latest --target master --title "MultiStation X.Y.Z" --notes "Описание" ^
  dist\MultiStation-X.Y.Z-windows-x64.zip dist\MultiStation-X.Y.Z-setup-x64.exe dist\dpp-windows-x64.exe ^
  dist\release-manifest.json dist\release-manifest.sig.json dist\release-status.json dist\release-status.sig.json ^
  dist\MultiStation-X.Y.Z-android.apk
```

(в PowerShell перенос строки делается символом обратной кавычки, в Git Bash обратной косой чертой; можно написать одной строкой.)

2. Зеркала и страница скачивания (Codeberg, Cloudflare, страница в ветке `pages`):

```
powershell -ExecutionPolicy Bypass -File scripts/publish_mirrors.ps1
```

Скрипт загружает файлы, проверяет, что каждый адрес отдаёт то же, что загружено, и обновляет `version.json` на странице скачивания.

3. Проверьте: `https://multistation.codeberg.page/multistation/` показывает новую версию, а в программе «Настройки → О программе → Проверить обновления» находит её.

### Шаг 4. Уборка

После выпуска удалите временную копию репозитория, ссылку на `node_modules` и `target\debug` (`cargo clean --profile dev --offline`).

## Если нужно только пересобрать APK для уже выпущенной версии

Манифест подписан вместе со списком файлов, поэтому новый APK нужно внести в манифест заново. Это делает команда `release-sign` программы `dpp` с вашим ключом (скрипт `build_installer.ps1` вызывает её сам). Проще всего попросить об этом ассистента: он перевыпустит манифест, не пересобирая Windows-версию.

## Частые ошибки

| Симптом | Причина |
|---|---|
| `Windows Subsystem for Linux has no installed distributions` | `bash` в PowerShell запустил WSL; используйте Git Bash |
| В выводе `CN=Android Debug` | собрана отладочная версия; задайте переменные `DPP_ANDROID_*` и запустите без `--debug` |
| Отпечаток не совпал с `0ce4fd24…` | другой ключ; приложение покажет «Неофициальная сборка» |
| `release signing failed` | нет `release.key` или он по другому пути (`DPP_RELEASE_KEY`) |
| Ошибка линковки 1104 в `cargo` | запущенный тестовый процесс держит файл; закройте только тот, что запускали вы |
| `Не удалось создать релиз latest` на Codeberg | в репозитории нет ни одного коммита; добавьте README |
