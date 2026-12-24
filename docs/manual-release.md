# Ручная сборка и выпуск релиза

Инструкция для владельца: как собрать Android-APK и Windows-версию, подписать и опубликовать. Пароли и ключи в репозиторий не кладутся: они хранятся у вас вне проекта.

## Автоматический порядок: scripts/release.ps1

Скрипт проводит выпуск по стадиям и останавливается перед необратимыми шагами. Ручной порядок ниже остаётся запасным.

Перед запуском: версия поднята в `Cargo.toml` и `Cargo.lock`, в `CHANGELOG.md` есть раздел `## [X.Y.Z]`, всё закоммичено в `master`, подписанный APK лежит в `dist\MultiStation-X.Y.Z-android.apk` (шаг 1 ниже; пароли ключа Android скрипт не спрашивает и не читает). Нужен PowerShell 7 (`pwsh`): `build_installer.ps1` в Windows PowerShell 5.1 не разбирается.

```
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -DryRun     # пробный прогон: собирает и проверяет, ничего не публикует
powershell -ExecutionPolicy Bypass -File scripts\release.ps1             # боевой выпуск версии из Cargo.toml
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Resume     # продолжить после ошибки
```

Стадии:

1. Проверки: чистое дерево (разрешены только неотслеживаемые `.mlai/`, `wrangler.jsonc`, изменения в `site/` не учитываются), ветка `master`, версия в `Cargo.toml`/`Cargo.lock`, версия выше последнего тега (локально и на `morion`), раздел в `CHANGELOG.md`, есть `release.key` и `mirrors.json`, `gh auth status`, нет `DPP_ALLOW_UNOFFICIAL`, есть `pwsh`.
2. Чистая копия: `git worktree` рядом с проектом (`..\multiStation-release-X.Y.Z`) и ссылка на `web\node_modules`.
3. APK: проверка подписи (`apksigner`, отпечаток `0ce4fd24…`) и копирование в `dist` копии до сборки, чтобы он попал в манифест. Если APK нет, скрипт спросит, выпускать ли без него.
4. Сборка: `scripts\build_installer.ps1` в копии.
5. Проверка: SHA-256 файлов совпадают с `release-manifest.json`, есть обе подписи, версия в манифесте и статусе, нет строки `Vadym`.
6. **Остановка 1**: таблица файлов с размерами и SHA-256; чтобы продолжить, введите номер версии.
7. Тег `vX.Y.Z` и `git push morion master --tags`.
8. Релиз на GitHub: заметки из раздела `CHANGELOG.md`, `--latest`, все файлы `dist` (и APK, если есть).
9. **Остановка 2**: введите «да», затем `scripts\publish_mirrors.ps1` из копии (Codeberg, Cloudflare, страница скачивания).
10. Проверка: `release-manifest.json` с GitHub (по тегу и по `latest`) совпадает с локальным.
11. Уборка: удаляются ссылка и копия (`git worktree remove --force`).

Состояние пишется в `%USERPROFILE%\.dpp-release\release-state.json` после каждой стадии. `-Resume` пропускает выполненные; стадии 7–9 не повторяются никогда, даже если запустить снова. Подтверждения при `-Resume` спрашиваются заново. Если выпуск брошен намеренно, удалите этот файл и папку копии вручную.

Пробный прогон (`-DryRun`) не создаёт тег и релиз, не пушит, не вызывает `publish_mirrors.ps1` и не пишет файл состояния, а печатает, что сделал бы. `-DryRun -SkipBuild` пропускает копию и сборку и проверяет `dist\` основной папки. `-DryRun -ChecksAsWarnings` не останавливается на непройденных проверках, а в конце перечисляет их и выходит с кодом 2. В боевом режиме этих ключей нет.

## Что нужно один раз

| Что | Где лежит |
|---|---|
| Ключ подписи релизов (манифест обновлений) | `%USERPROFILE%\.dpp-release\release.key` |
| Настройки зеркал и токены | `%USERPROFILE%\.dpp-release\mirrors.json` (пример: `scripts/mirrors.example.json`) |
| Ключ подписи Android (`my-release-key.jks`) | где вы его храните, путь знаете только вы |
| Git Bash | `C:\Program Files\Git\bin\bash.exe` |
| Android SDK, NDK, JDK 17 | `%LOCALAPPDATA%\Android\Sdk`, `...\Android\jdk17` (скрипты находят сами) |
| `gh` (GitHub CLI), вход через `gh auth login` | один раз |
| Inno Setup 6.5 или новее (`winget install JRSoftware.InnoSetup`) | находится сам; иначе путь к `ISCC.exe` в переменной `ISCC` |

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

Скрипт запускает проверку типов, собирает веб-часть и `dpp.exe`, кладёт в `dist\` установщик `MultiStation-Setup-<версия>.exe` (собирает Inno Setup) и переносимый `dpp-windows-x64.exe`, подписывает `release-manifest.json` и `release-status.json` вашим ключом `release.key`. Адреса зеркал для манифеста берутся из `scripts/mirrors.txt`. APK из шага 1 входит в манифест автоматически, если лежит в `dist\` с тем же номером версии.

Без файла `release.key` релиз остаётся неподписанным, и автообновление его отклонит.

### Шаг 2а. Вторая подпись (когда включён порог «2 из 3»)

Пока в `OFFICIAL_PUBLIC_KEYS` один ключ, этот шаг не нужен. После перехода на порог 2 из 3 манифест и статус нужно подписать двумя разными ключами. Вторую подпись добавляет команда (ключ лежит у вас на другом носителе):

```
dpp.exe release-cosign --key D:\keys\release2.key --file dist\release-manifest.json --sig dist\release-manifest.sig.json
dpp.exe release-cosign --key D:\keys\release2.key --file dist\release-status.json --sig dist\release-status.sig.json
```

Повторная подпись тем же ключом отклоняется. Новые ключи создаются командой `dpp.exe release-keygen --out <файл>`; открытые ключи вносятся в `OFFICIAL_PUBLIC_KEYS` в `src/release.rs`.

### Сборка для разработки и e2e

Релизная сборка не содержит переменной `DPP_ALLOW_UNOFFICIAL`. Для Playwright (`npx playwright test` в `web/`) нужен отдельный exe:

```
cargo build --release --offline --features dev-unofficial
```

`scripts/build_installer.ps1` останавливается, если находит эту строку в exe. Перед выпуском пересоберите без `--features`.

### Шаг 3. Публикация

1. GitHub (создаёт релиз и загружает файлы; добавьте `.apk`, если он есть):

```
gh release create vX.Y.Z --repo vadimmorion-commits/multiStation --latest --target master --title "MultiStation X.Y.Z" --notes "Описание" ^
  dist\MultiStation-Setup-X.Y.Z.exe dist\dpp-windows-x64.exe ^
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
