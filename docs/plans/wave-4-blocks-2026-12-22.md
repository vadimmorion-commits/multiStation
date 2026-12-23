# Волна 4: план блоками (2026-12-22)

Источники: `docs/plans/roadmap-2026-12-22.md`, `organizer-plan-2026-12-22.md`, `network-helper-plan-2026-12-22.md`,
`family-library-plan-2026-12-22.md`, `chat-plan-2026-12-22.md`, `session-status.md` («Точка продолжения»).
Android-задачи (WebChromeClient, сканер QR `dpp://invite/`) — в `docs/plans/mlai-tasks-2026-12-22.md`, отдельная сессия,
в эту волну не входят.

Правило: один блок — один заход. В конце блока: тесты, `npm run build` (если менялся `web/`), отметка `[x]` и строка
«Сделано» здесь же. Коммит и пуш делает агент Sonnet, не этот.

## Волна 4 — в порядке выполнения

### Блок 1. Упорядочивание: применение пакета (шаг 6 + `keep_newer`) — сделано 2026-12-22
- [x] `src/organizer/apply.rs`: исполнитель операций `copy`, `move`, `quarantine` по `org_ops` пакета; запись в БД до и после
  действия (`pending → in_progress → done|busy|failed|skipped`), докатка после сбоя (`in_progress` → разбор по факту на диске);
- [x] `keep_newer` (`replace`): старый файл назначения сначала в карантин, затем перенос нового (прямой замены нет);
- [x] `keep_newer` с `file` на месте назначения; `skip`/`rename`/`keep_both` уже выбраны при построении плана — исполнитель
  не перезаписывает существующее (`IoError::Exists` = `failed`, пакет останавливается, `resume` после устранения);
- [x] пауза/отмена/продолжение (`POST /api/organizer/batches/{id}/apply|pause|cancel|resume`), только взрослый;
- [x] проверка свободного места на томе приёмника до старта (запас `DEFAULT_SPACE_RESERVE`), путь каждой операции через
  `PathGuard`, никаких удалений (карантин вместо удаления);
- [x] `apply` отвечает итогом: `state`, `total`, `done`, `skipped`, `busy`, `failed`, `pending`, `bytes_done`, `error`;
- [x] тесты в `tests/organizer.rs`: копирование (источник на месте), перенос с `replace` (старый в карантине, новый на
  месте), дубликаты в карантин, занятый файл откладывается и не роняет пакет (пауза, `resume`), чужой файл на месте
  назначения не перезаписывается и `resume` доканчивает пакет, детская роль 403 на всех маршрутах, повторный `apply`
  уже применённого пакета отклоняется (409), отмена неподтверждённого плана.

### Блок 2. Упорядочивание: откат, карантин, `remap_path`/`scan_paths` (шаги 7–8) — сделано 2026-12-22
- [x] откат пакета по журналу `org_ops`: вернуть из карантина оригиналы, убрать созданные пакетом копии, не затирать
  файлы, изменённые после пакета (`rollback_skipped`), откат изменённых мест;
- [x] `remap_path` (избранное, плейлисты, позиции, `photo_documents`) и `scan_paths` после пакета и отката в одной транзакции;
- [x] API: `rollback`, `journal`, `quarantine` (список, вернуть, очистить истёкшее); только взрослый;
- [x] тесты: откат побайтно (путь + SHA-256 + mtime до и после совпадает), файл изменён после пакета не затирается,
  частичный откат, `remap_path` после переноса и отката.

### Блок 3. Упорядочивание: мастер в интерфейсе (шаг 10) — сделано 2026-12-22
- [x] `SmartOrganizerModal.tsx` на реальном API: 4 шага (принцип, правила, предпросмотр «до/после», выполнение), вкладка
  «История» с откатом и карантином; убрать демо-данные и `computeTargetPath` на клиенте;
- [x] API-клиент и типы в `web/src/api.ts`, `web/src/types.ts`; тексты RU/EN в `web/src/i18n.ts`;
- [x] Playwright: предпросмотр → применение → история → откат на временной папке; 420 px и 1280 px, RU и EN.

### Блок 4. Помощник сети: убрать ложь и dual-stack (шаги 1–2)
- [x] кнопка «Связать» ведёт к вводу кода приглашения; убрать фиктивное устройство в `App.tsx`;
- [x] команда брандмауэра — PowerShell-совместимая (`New-NetFirewallRule`, профили `Private,Domain`, привязка к `dpp.exe`),
  только текст для копирования, порт из настроек (не 4000);
- [x] честные подписи: «Автоматически настроить» (только перечитать `lan-info`), mDNS, «изоляция клиентов» (по косвенному
  признаку — «не знаем»);
- [x] peer-listener слушает `[::]:peer_port` (dual-stack, fallback на `0.0.0.0`); IPv6-адрес не объявляется, пока listener
  не слушает IPv6; `thread::sleep` из async убрать;
- [x] тесты: разбор адресов/команды, fallback listener; Playwright 420 px.
- Выполнено 2026-12-23 как Блок 1 волны 5 (отчёт — `docs/plans/wave-5-blocks-2026-12-23.md`).

### Блок 5. Помощник сети: диагностика (шаги 3–5)
- [ ] `GET /api/network/diagnose`: проверки со стабильными кодами (`ok/warn/fail/unknown`, причина, действие): время и
  часовой пояс, адрес и актуальность, профиль сети и правила брандмауэра (чтение), самопроверка порта, соседи (UDP + TCP),
  IPv6, UPnP и CGNAT;
- [ ] проверка «достучались снаружи» через другое устройство семьи/хаб, иначе «не проверено»;
- [ ] подменяемые источники для тестов; таблица сценариев (CGNAT, нет шлюза, правило блокирует, UDP виден а TCP закрыт,
  расхождение времени);
- [ ] отчёт «Скопировать код и отправить сыну» без ключей, приглашений и адресов.

### Блок 6. Помощник сети: автодействия с откатом (шаги 6–8)
- [ ] правило брандмауэра с откатом, проверкой дубля, «Убрать правила», записью в `applog`; помощник через UAC с
  фиксированными параметрами; запасной вариант — копируемая PowerShell-команда;
- [ ] учёт UPnP-записей в БД, удаление при выходе и осиротевших при старте;
- [ ] обновление объявляемого адреса при смене сети; одно определение локального IP;
- [ ] тесты: откат правила, подмена адаптеров/брандмауэра/IGD.

### Блок 7. Помощник сети: мастер, тексты, документы (шаги 9–11)
- [ ] мастер «Подключить устройство / настроить связь»: простой и подробный режимы, источник правды `/api/network/diagnose`;
- [ ] инструкции под типичные роутеры (тексты и картинки), честные статусы;
- [ ] `docs/testing-over-internet.md`, `docs/faq.md`, справка; Playwright 420 px и EN.

### Блок 8. Чаты: участники и роли групп (`chat-plan`, п. 4)
- [ ] `conversation_members` (owner/admin/member), события журнала `member_add/remove/leave/rename/role`, проекция и
  проверки прав (менять состав и имя — owner/admin; выйти — любой);
- [ ] API и шапка группы в UI (состав, добавить/убрать, выйти, переименовать); тесты в `tests/chat.rs`.

### Блок 9. Чаты: «Другие семьи» и подписанный запрос удаления (`chat-plan`, п. 4)
- [ ] контакты-семьи отдельной группой в «Чатах» с пометкой «Удаление только у вас»;
- [ ] подписанный запрос удаления собеседнику-контакту (событие, подтверждение, тест);
- [ ] UI-проверка RU/EN 420 и 1280 px.

### Блок 10. Календарь на журнал (`roadmap`, Поток 0 п. 7)
- [ ] события календаря как события журнала (`calendar_event`), напоминания в фоновом цикле, создание в любом месяце;
- [ ] API + UI месяца, тесты в `tests/mvp1.rs`.

### Блок 11. Переписка с контактами: файлы в обе стороны и фото (`roadmap`, Поток 0 п. 4)
- [ ] обмен файлами в обе стороны (`can_share` для исходящих), «Отправить фото» со сжатием до 1600 px на клиенте;
- [ ] тесты обмена и отказа прав.

### Блок 12. Восстановление: второй администратор и передача владения (`roadmap`, Поток 0 п. 6, часть 1)
- [ ] второй администратор сети, передача владения с подтверждением обоих, лист восстановления;
- [ ] API, UI, тесты (владелец, второй админ, ребёнок 403).

### Блок 13. Восстановление: зашифрованная копия (`roadmap`, Поток 0 п. 6, часть 2)
- [ ] зашифрованная копия ключей у родственника и на флешке, восстановление из неё; тесты.

### Блок 14. Семейная библиотека: ядро (`family-library-plan`, шаги 1–3)
- [ ] схема: `media_publish`, поля `local_media` (`pub_id`, `rev`, `fp`, `album_key`, `show_key`, `season`, `episode`),
  `media_changes`, `media_rev` в `peer_pull`; разбор сериалов, `album_key`, `fp`;
- [ ] peer-эндпоинты: `state`, `catalog` (страницы до 2000, дельта), `cover`/`stream`; подпись, активное устройство,
  `require_grant(media, read)`, `adult_only` → 404 для ребёнка; пути и mtime наружу не уходят;
- [ ] тесты на двух узлах: каталог без путей, пусто без публикации, ребёнок не видит `adult_only`, дельта, `revoked` 403.

### Блок 15. Семейная библиотека: кэш, статус, агрегирующий API (шаги 4–6, 8)
- [ ] кэш смотрящего `family_catalog`/`family_catalog_state`, кэш обложек до 200 МБ, пагинация и дельта;
- [ ] статус онлайн (90 с / две неудачи подряд), одно уведомление, без красных ошибок; `available:false` = 200;
- [ ] агрегирующий API и прокси `/api/media/family/{device}/{id}/stream` с Range 206; тесты: Range 206, остановка узла.

### Блок 16. Семейная библиотека: интерфейс (`family-library-plan`, шаги 7–8)
- [ ] сегмент «Эта машина | Семья», состояния пусто/частично/офлайн, бейдж устройства, диалог публикации папок,
  «показать серыми»; Playwright 420/1280, RU/EN.

### Блок 17. Журнал: автовосстановление (`roadmap`, Поток 2 п. 1)
- [ ] режим восстановления после отката из копии: без повторного занятия `seq`, проверка целостности, отчёт о расхождениях.

### Блок 18. Роль «подросток» и таблица прав (`roadmap`, Поток 3 п. 3)
- [ ] единая таблица прав (взрослый/подросток/ребёнок) + единая проверка в маршрутах, тест «каждый маршрут классифицирован».

### Блок 19. Вход родителя по QR: серверная часть (`roadmap`, Поток 3 п. 2)
- [ ] одноразовый вызов 120 с, отдельная сессия, код сверки; тесты.

### Блок 20. Сборка Linux `dpp` для стенда на VPS (`session-status`)
- [ ] скрипт/инструкция кросс-сборки или сборки на Linux, проверка запуска и `/api/status`.

## Дальше (следующие волны, не в этой очереди)
- Серверные сообщения об ошибках на понятный язык (~97 + ~380 мест, `roadmap` Поток 0 п. 2);
- компакция журнала чатов; смена сетевого ключа (`Поток 2 п. 2`); ключ контактов 7 дней/смена (`Поток 1`);
- `quinn`-спайк с `rustls` (без упаковки в APK), `punch.rs`/`ladder.rs`, диагностика по лесенке (`Поток 1`);
- `catalog.rs`, миниатюры/EXIF/поиск, потоковая отдача файлов, дубли, обязательное сохранение, приём фото с телефона (`Поток 4`);
- общие компоненты UI и экраны, журнал с кодами событий, автоскриншоты, страница скачивания, `release.ps1`, подпись 2 из 3
  (проверить, что из этого уже сделано), SignPath/Scoop (`Поток 5`);
- Android: `docs/plans/mlai-tasks-2026-12-22.md` (другая сессия).

## Исправления по ревью (2026-12-23)

Независимый ревьюер (Opus) нашёл в блоках 1–2 и 4 проблемы; каждая проверена по коду, реальные исправлены с тестами
в `tests/organizer.rs` (новые тесты перечислены в скобках).

Высокие:
1. Пакет после убитого процесса «выполнялся» навсегда. Теперь `organizer::startup_recover` (вызывается в `Node::open`
   вместо одного `quarantine_recover`, а также после восстановления базы) переводит `applying` → `paused`
   (`error='interrupted'`), `rolling_back` → новое состояние `rollback_interrupted` (входит в `ROLLBACK_FROM`). `apply`/`resume`
   и откат начинают с `reconcile` операций `in_progress`. Перевод в `applying`/`rolling_back` — условный `UPDATE ... WHERE
   state IN (...)`, 0 строк — 409. `StateGuard` возвращает пакет в `paused`/`rollback_interrupted` при любой ошибке (`?`) или
   панике до итоговой записи. В API проверка, перевод и выполнение — одна блокирующая задача (обрыв запроса не оставит
   пакет без исполнителя) (`crash_mid_batch_resume_finishes_and_rollback_works`).
2. Откат копии удалял приёмник без проверки оригинала. Теперь копия убирается только если оригинал на месте и его SHA-256
   совпадает с записанным, иначе `rollback_skipped` (`source_missing`/`source_changed`); убираемое откатом кладётся в
   карантин (`quarantine_put`), `remove_file` в откате нет (`rollback_of_copy_checks_original_and_retries_skipped`,
   `rollback_copy_restores_tree_exactly_and_journal_shows_it` сравнивает дерево вне `.dpp-quarantine`).
3. Откат переноса между томами: сначала оригинал из карантина (точно на прежнее место, `RestoreOpts { exact: true }`,
   с проверкой пути и доступности родителя), только после успеха копия уходит в карантин; при неудаче копия остаётся,
   операция `rollback_skipped` (`rollback_move_between_volumes_returns_original_first`,
   `rollback_keeps_copy_when_original_and_quarantine_are_gone`).
4. Замена (`keep_newer`): запись карантина создаётся с `op_id` до переноса, `org_ops.quarantine_id` пишется до копирования;
   при `busy`/`failed`, если новый файл не лёг, заменённый сразу возвращается (`undo_replace`); откат и откат после сбоя
   возвращают заменённый файл и для невыполненных операций (`replaced_restored`). `discard`/`cancel` возможны только для
   `planned` — там замен не было (`replaced_file_comes_back_when_copy_fails`, `replaced_file_comes_back_when_source_is_busy`
   — только Windows, `rollback_after_crash_returns_replaced_file_of_unfinished_operation`).

Средние:
5. Предпросмотр записывает в `meta.replaced` размер, mtime и (если считался) SHA-256 заменяемого файла; исполнитель сверяет
   и при расхождении пропускает операцию (`skipped`, `changed_since_preview`). Планы, построенные до исправления, этих
   сведений не имеют и сверяются как раньше (`replace_is_skipped_when_target_changed_after_preview`).
6. Дубликат перед карантином: SHA-256 самого файла с предпросмотром, оригинал `dup_of` (или его новое место, если пакет уже
   перенёс его) существует, внутри корней и совпадает по SHA-256; иначе `skipped` (`changed_since_preview`,
   `duplicate_original_changed`, `duplicate_original_missing`) (`duplicate_is_not_quarantined_when_it_or_its_original_changed`).
7. `plan::discard` удаляет операции только вместе с пакетом в состоянии `planned` (одна транзакция), возвращает `bool`;
   `prune_planned` так же. `batch_discard`/`batch_cancel` — условные переходы, гонка даёт 409. `begin_run` для них не
   добавлен сознательно: переходы атомарны под одним замком БД, а `begin_run` давал бы ложные 409 во время построения
   другого плана (`discard_and_cancel_do_not_touch_started_batches`).
8. Повторный откат выбирает `done` и `rollback_skipped`; итог считается по всему пакету: пока есть `rollback_skipped`,
   состояние `rollback_partial` и `error` — первая причина (`rollback_of_copy_checks_original_and_retries_skipped`).
9. `reconcile` считает SHA-256 и делает `stat` без блокировки, блокировка только на запись строки. `remap::after_batch`:
   обход папок и `is_file` без блокировки, кандидаты читаются коротким запросом по префиксу `LIKE` (вместо всей
   `local_media`), запись — одна транзакция; `apply_scan` принимает уже проверенный список исчезнувших `(id, path)`.
10. `apply`/`resume`/`rollback` принимают `{background: true}` → 202 сразу; эти маршруты исключены из таймаута 300 с
   (`api::is_long_local_route`). `GET /api/organizer/batches/{id}` отдаёт живой прогресс из журнала (после каждой операции)
   и `running`/`job`/`pause_requested`/`current_path`. Учёт задач `RUNNING` знает вид (`preview`/`apply`/`rollback`) и пакет:
   `pause` останавливает только применение этого пакета, `preview/cancel` — только построение плана
   (`background_apply_reports_live_progress_and_pause_is_per_batch` — реальная пауза посреди фонового применения,
   `pause_between_operations_then_resume_finishes` — пауза через хук `ApplyOptions::after_op`).
11. Dual-stack: адрес клиента приводится `to_canonical()` в `dos_guard_impl`, `knocks::is_exempt`, `knocks::canonical_source`
   (чёрный список, учёт «стуков», снятие блокировки) (`ipv4_mapped_sources_match_blacklist_and_long_routes_have_no_timeout`,
   юнит-тесты в `src/knocks.rs`).
12. Миграции вынесены в `db::migrate_schema` и запускаются и при открытии узла, и после `restore_backup`; затем
   `startup_recover` и `io::quarantine_sync_after_restore` (запись `held` без файла в карантине: оригинал на месте —
   `restored`, нет нигде — `purged` с пометкой; проверяется только при доступном корне). Восстановление во время
   упорядочивания — 409. Честно: `org_ops` из копии могут не совпадать с диском (пакеты после копии в журнале не
   появятся, их файлы в `.dpp-quarantine` без записей остаются на диске и не удаляются)
   (`backup_restore_runs_migrations_and_resyncs_organizer`).

Низкие:
13. `reconcile` признаёт готовую копию только при совпадении SHA-256 с журналом, а если хэша нет — с источником (если он на
   месте) (`reconcile_does_not_take_foreign_file_of_the_right_size_as_done`).
14. Пустой ожидаемый хэш: откат не трогает файл (`no_hash`) (`rollback_without_recorded_hash_leaves_file`).
15. Обратное переименование при откате — `rename_noreplace`.
16. Пути отката проверяются `PathGuard` по доступным корням пакета; `quarantine_restore` проверяет прежнее место `PathGuard`
   от корня записи (`quarantine_restore_is_checked_by_path_guard`).
18. `quarantine_purge_expired`: `UPDATE ... AND state='held'`, запись, которую вернули во время очистки, не считается.
20. Перенос ссылок находит записи медиатеки с другим регистром и видом разделителей (Windows)
   (`remap_follows_path_spelled_with_other_case`). Ссылки через junction/symlink не сопоставляются (нужен полный обход).
21. `confirm_ops` в теле `apply`: принимается всего операций или число действий, иначе 409. Состояние `confirmed` сервер
   не выставляет (оставлено в `BATCH_STATES` как резерв, интерфейс его показывает), подтверждение пишется в `confirmed_at`.

Не делалось: п. 17 и 19 в задании не были перечислены. Проверка: см. строку «Исправления по ревью» в «Сделано».

## Исправления по повторному ревью (2026-12-23)

Повторное ревью исправлений упорядочивателя нашло остаток; каждый пункт проверен по коду, исправлен и покрыт тестом
в `tests/organizer.rs` (в скобках).

1. `io::quarantine_recover`, запись `moving`, файл и на месте, и в карантине: копия в карантине удаляется только при
   совпадении размера и SHA-256 с оригиналом; иначе (на прежнем месте уже другой файл) запись `held`, копия остаётся;
   не удалось прочитать — запись ждёт следующего раза (`quarantine_recover_resolves_moving_entries_after_crash`, случай 5).
2. Там же: при недоступном корне (флешка, NAS) запись не трогается — ни «нет нигде → cancelled», ни другие решения;
   разбирается, когда том вернётся (случай 6, затем `quarantine_recover_db` после появления корня).
3. Очистка по сроку: условный захват `held → purging`, удаление файла, затем `purged`; ошибка удаления — обратно `held`
   с `error`. Возврат так же захватывает `held → restoring` (путь возврата пишется сразу), затем переносит файл и ставит
   `restored`; ошибка переноса — обратно `held`. Параллельный возврат получает честный отказ «запись очищается» /
   «запись очищена», очистка пропускает запись, которую возвращают. Карантин на отключённом томе по сроку не помечается
   очищенным. Обрыв процесса посреди этих шагов доводит `quarantine_recover` по факту на диске. Новые состояния
   `restoring`, `purging` в `QUARANTINE_STATES` (`purge_and_restore_claim_the_entry_and_refuse_each_other_honestly`,
   `quarantine_recover_finishes_interrupted_restore_and_purge`).
4. Откат идемпотентен после обрыва между действием на диске и записью в журнал: копия — на приёмнике нет, оригинал есть →
   шаг сделан; оригинал переноса между томами или дубликат уже на месте, а запись ещё `held` (`settle_back`: файла
   в карантине нет, на прежнем месте файл с записанным SHA-256) → запись доводится до `restored`, дальше ветка «оригинал на
   месте — убрать копию»; дубликат уже возвращён (`restored` на прежнее место) → шаг сделан; заменённый файл уже вернулся
   на приёмник → все шаги операции сделаны (`rollback_after_crash_between_disk_step_and_journal_finishes`).
5. У записей карантина новый столбец `reason` (`replaced`, `move_source`, `duplicate`, `rollback`; миграция `ALTER TABLE`).
   `held_entry`/`restore_replaced`/`undo_replace`/`reconcile` ищут только записи нужной причины (пустая — запись старой
   версии, принимается); копия пакета, убранная откатом, за заменённый файл не принимается, даже если ссылка
   `org_ops.quarantine_id` потеряна (`rollback_after_crash_does_not_take_its_own_quarantined_copy_for_the_replaced_file`).
6. Ошибка `restore_replaced` у невыполненных операций попадает в `skipped` ответа (с `op_id` и кодом, например
   `replaced_target_busy`), пакет — `rollback_partial` с этим `error`; повторный откат пробует снова. Состояние самой операции
   не меняется (оно про применение) (`rollback_is_partial_when_replaced_file_of_unfinished_operation_cannot_return`).
7. `remap::after_batch`: один `SELECT` кандидатов под замком с грубым отбором `LIKE` по ASCII-префиксу папки (до первой
   не-ASCII буквы, любой разделитель; при > 64 папках — все записи), точный отбор по `path_key` (полный Unicode в нижнем
   регистре на Windows) в памяти без замка, запись — одна короткая транзакция (`remap_follows_cyrillic_folder_spelled_in_other_case`
   — только Windows; юнит-тесты `like_pattern`/`under_dirs` в `src/organizer/remap.rs`). Индекс по `path` при этом не
   используется: для регистронезависимого сравнения кириллицы в SQLite его нет; выигрыш — в том, что тяжёлое сравнение
   и отбор вынесены из-под замка, а под замком читается только узкий набор строк.
8. `quarantine_sync_after_restore`, `quarantine_recover` и очистка по сроку проверяют доступность корня один раз на корень
   (`RootCache`) (`sync_after_restore_skips_unplugged_roots_and_fixes_available_ones`).
9. Восстановление базы из копии занимает тот же замок задач упорядочивания (`organizer::api::try_begin(.., Job::DbRestore)`)
   и держит его до конца; возврат и очистка карантина через API тоже занимают его (`Job::Quarantine`). Во время применения,
   отката или работы с карантином восстановление — 409, во время восстановления — 409 у них
   (`backup_restore_runs_migrations_and_resyncs_organizer`, `quarantine_routes_answer_409_while_database_is_being_restored`).
10. `Node::open_with(config, recover)`: разбор после сбоя (`startup_recover`) выполняет только владелец каталога данных —
   узел, занявший исключительный замок `.node-owner.lock` (`File::try_lock`, ОС снимает его и при падении процесса).
   Второй процесс на том же каталоге и подкоманда `info` (`open_with(.., false)`) разбор не запускают
   (`second_process_and_info_do_not_run_startup_recovery`). `Node::open` = `open_with(.., true)`.
11. `started_at`/`finished_at`/`progress_at`/`rolled_back_at` операций и пакета берутся в момент записи (`apply::ts()`),
   параметр `now` задаёт только сроки карантина (`journal_times_are_taken_when_written_not_from_request_start`).
12. `reconcile` признаёт готовое переименование на том же томе, даже если файл изменился после предпросмотра: источника нет,
   файл на приёмнике, корень источника доступен, записей карантина для источника нет, временного `.dpp-part` нет → `done`,
   хэш приёмника пересчитывается, при расхождении с хэшем предпросмотра — предупреждение `changed_since_preview`.
   При обычном переносе переименованием хэш предпросмотра берётся, только если размер и время изменения не менялись,
   иначе хэш приёмника считается заново (с повтором при занятом файле) — откат остаётся возможным
   (`reconcile_accepts_finished_rename_even_if_file_changed_and_rehashes_target`).

Тесты, которые не проверяли заявленное, переписаны:
- `background_apply_reports_live_progress_and_pause_is_per_batch`: детерминированная пауза через тестовый хук
  `organizer::api::set_apply_hook` (действует только в отладочной сборке или с `--features test-hooks`, иначе тест
  пропускается с сообщением): исполнитель стоит после 3-й операции из 12, тест видит `ops_done=3`, `running`, `job`,
  `current_path`, просит паузу; итог `paused` с `ops_done=3`, `ops_pending=9`, `resume` доканчивает, затем фоновый откат.
- `replaced_file_comes_back_when_source_is_busy`: проверяет запись карантина `restored` с `op_id` операции, причиной
  `replaced` и путём возврата ровно на прежнее место.
- `ipv4_mapped_sources_match_blacklist_and_long_routes_have_no_timeout`: таймаут узла уменьшен до 1 мс
  (`DosGuard::set_request_timeout`, новый); построение плана получает 504 от `dos_guard_impl`, применение и откат пакета —
  200 с итогом.
- `backup_restore_runs_migrations_and_resyncs_organizer`: 409 при восстановлении во время каждой задачи упорядочивания,
  база не тронута; во время восстановления задачи не начинаются.

Изменения API: новые состояния записей карантина `restoring`, `purging` (в `GET /api/organizer/quarantine` видны только
пока идёт возврат или очистка); столбец `reason` в `org_quarantine` (в ответ списка не добавлен); возврат и очистка карантина
отвечают 409, пока идёт применение, откат или восстановление базы; ответ отката может содержать в `skipped` невыполненные
операции с ошибкой возврата заменённого файла. Для Rust: `QuarantineCtx` получил поле `reason` (и `Clone`/`Copy`),
`io::quarantine_recover_db`, `Node::open_with`/`Node::is_owner`, `organizer::api::{try_begin, RunGuard, Job::Quarantine,
Job::DbRestore, set_apply_hook, ApplyHook, TEST_HOOKS}`, `DosGuard::{request_timeout, set_request_timeout}`,
`remap::path_key` стал публичным.

Не проверено: работа с настоящими отключаемыми томами (флешка, NAS) — проверено только отсутствующей папкой; второй
процесс — проверен вторым открытием в том же процессе (замок на дескриптор файла, на Windows и Unix ведёт себя так же);
интерфейс (`web/`) не трогался и не проверялся: новые состояния карантина и тексты 409 в нём не показаны специально.

## Сделано
- Блок 1 (2026-12-22): `src/organizer/apply.rs` (новый), маршруты `apply|resume|pause|cancel` в `src/organizer/api.rs` и
  `src/api.rs`, `src/organizer/mod.rs`. Проверка: `cargo test --offline --test organizer` — 43 прошли, 0 ошибок;
  `cargo test --offline --lib organizer` — 29 прошли, 0 ошибок.
- Блок 2 (2026-12-22): `src/organizer/apply.rs` — `rollback`: копии удаляются, `move` возвращается на место (в пределах тома
  `rename`, между томами — из карантина), заменённые файлы и `quarantine`-опы возвращаются из `org_quarantine`, пустые
  созданные пакетом папки убираются; SHA-256 файла на приёмнике сверяется с `op.dst_sha256`, изменённый после пакета не
  трогается (`rollback_skipped`, пакет `rollback_partial`); `apply` и `rollback` добавляют в ответ блок `media`.
  `src/organizer/remap.rs` (новый): `remap_path` (local_media, media_favorites, media_positions, playlist_items,
  photo_documents), `collect_dirs` + `apply_scan` (local_media по папкам пакета, только видео/аудио от `photos::media_kind`),
  `after_batch` — перенос и скан в одной транзакции. API (`src/organizer/api.rs`, маршруты в `src/api.rs`):
  `POST /api/organizer/batches/{id}/rollback`, `GET /api/organizer/journal`, `GET /api/organizer/quarantine`,
  `POST /api/organizer/quarantine/purge`, `POST /api/organizer/quarantine/{id}/restore`; `photos::media_kind` стал
  `pub(crate)`. Тесты в `tests/organizer.rs`: откат копии побайтно (дерево до и после), откат переноса с возвратом ссылок
  на старый путь и старый id, откат переноса с заменой (старый файл из карантина), частичный откат (`changed_after_batch`),
  список/возврат/очистка карантина и 404/409, скан `local_media` после применения и отката, 403 ребёнку на новые маршруты.
  Проверка: `cargo test --offline --test organizer` — 49 прошли, 0 ошибок; `cargo test --offline --lib` — 96 прошли, 0 ошибок.
- Блок 3 (2026-12-22): `web/src/components/SmartOrganizerModal.tsx` — переписан на реальный API: шаг 1 — карточки профилей
  из `GET /api/organizer/profiles` (автовыбор по разделу), шаг 2 — правила (источники, приёмник, copy/move, конфликты,
  дубликаты, шаблон) с сохранением `PUT /api/organizer/profiles/{id}`, шаг 3 — предпросмотр: сводка из `preview` + операции
  `GET /api/organizer/batches/{id}/ops` с фильтрами и пагинацией, шаг 4 — применение `POST .../apply` с итогом и откатом
  `POST .../rollback`; вкладка «История и корзина»: журнал `GET /api/organizer/journal` с откатом любого применённого
  пакета, карантин `GET /api/organizer/quarantine` с возвратом и очисткой истёкшего. Демо-данные, `computeTargetPath` и
  `duplicates`-пропсы убраны; в `web/src/App.tsx` модалка теперь `{open, initialDomain, lang, onClose}`, мёртвые
  `organizerPlan`/`duplicates` удалены. `web/src/api.ts` — секция «Упорядочивание» (`organizerApi` + типы `Org*`).
  `web/src/i18n.ts` — ~110 ключей `org*` в RU и EN; `data-testid="organizer-open"` в `FilesSection`/`MediaSection`.
  Проверка: `web/e2e/organizer.spec.ts` — 4 прошли (RU/EN × 1280/420 px, настоящий узел на временной папке:
  предпросмотр → применение → история → откат, файлы вернулись, переполнения и ошибок консоли нет);
  `npm run lint` и `npm run build` — ок.
- Блок 4 (2026-12-23): `lan_firewall_command` (PowerShell, профили, `-Program`, порты узла) в `src/api.rs`;
  dual-stack peer-listener через `socket2` с fallback на `0.0.0.0` в `src/server.rs` + `peer_dual_stack` в `src/db.rs`,
  IPv6 в `src/reach.rs` только при dual-stack; `tokio::time::sleep` в `src/discovery.rs`; удалены фиктивные пропсы
  и `onSimulateKnock` в `web/src/App.tsx`/`NetworkSection.tsx`; честные подписи в `transports.ts` и `LanSetupAssistant.tsx`.
  Проверка: `cargo test --offline --lib` — 99 passed; `npm run lint`, `npm run build` — ок; Playwright — см. волну 5.
- Исправления по ревью (2026-12-23): `src/organizer/{apply,api,io,plan,remap,mod}.rs`, `src/api.rs`, `src/knocks.rs`,
  `src/backup.rs`, `src/db.rs` (`migrate_schema`), 19 новых тестов в `tests/organizer.rs`. Проверка: полный
  `cargo test --offline` — lib 100, chat 18, mvp1 70, organizer 68, syshelp_status 1; 0 ошибок.
- Исправления по повторному ревью (2026-12-23): `src/organizer/{apply,api,io,remap,mod}.rs`, `src/backup.rs`, `src/db.rs`
  (`open_with`, замок владельца), `src/main.rs` (`info` без разбора), `src/dos.rs` и `src/api.rs` (таймаут узла);
  11 новых тестов в `tests/organizer.rs`, 4 переписаны, 2 юнит-теста в `src/organizer/remap.rs`. Проверка: полный
  `cargo test --offline` — lib 102, chat 18, mvp1 70, organizer 79, syshelp_status 1; 0 ошибок.
