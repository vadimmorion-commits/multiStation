import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi } from '../api';
import { Icon } from './Icons';
import { OpenButton } from './PcCare';

// «Мой ПК»: целый диск и драйверы. Только показывает; удалять и ставить здесь нечего.

const size = (b: number, ru: boolean) => {
  const units = ru ? ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (b >= 1024 && i < units.length - 1) {
    b /= 1024;
    i++;
  }
  return `${b.toFixed(i > 2 ? 1 : 0)} ${units[i]}`;
};
const day = (s: number) => (s ? new Date(s * 1000).toLocaleDateString() : '—');

type Pair = [string, string];
interface Category {
  name: Pair;
  /** Что это и что удаляется, что не трогать, чем грозит. */
  what?: Pair;
  keep?: Pair;
  risk?: Pair;
  /** Окно Windows, где это убирается (цель /api/syshelp/open). */
  open?: [string, string, string];
}

const CATEGORY: Record<string, Category> = {
  cache: {
    name: ['Кэш и временные файлы', 'Cache and temporary files'],
    what: ['Временные файлы и папки с названием cache. Убирать: «Безопасная очистка» выше или «Временные файлы» в параметрах Windows.', 'Temporary files and folders named cache. To remove: Safe cleanup above or Temporary files in Windows settings.'],
    keep: ['В параметрах Windows не отмечайте «Загрузки» и «Корзину», пока не проверили их: это ваши файлы.', 'In Windows settings leave Downloads and Recycle Bin unticked until you have checked them: these are your files.'],
    risk: ['Обычно безопасно, но сюда попадает любая папка cache: некоторые программы держат там нужное, поэтому вручную такие папки не удаляйте.', 'Usually safe, but any folder named cache counts here and some programs keep needed data in it, so do not delete such folders by hand.'],
    open: ['storage', 'Открыть параметры памяти', 'Open storage settings'],
  },
  build: {
    name: ['Остатки сборок', 'Build leftovers'],
    what: ['node_modules, target, build и подобное в проектах программиста.', 'node_modules, target, build and the like in programming projects.'],
    keep: ['Исходный код. Удаляйте только сами папки сборок и только в проектах, над которыми не работаете.', 'Source code. Remove only the build folders themselves, and only in projects you are not working on.'],
    risk: ['Восстанавливаются повторной сборкой (долго, нужен интернет). В target может лежать запущенная сейчас программа.', 'Rebuilt on the next build (slow, needs internet). target may hold a program that is running now.'],
  },
  trash: {
    name: ['Корзина', 'Recycle bin'],
    what: ['Уже удалённые вами файлы. Очистка корзины стирает всё её содержимое.', 'Files you already deleted. Emptying the bin erases everything in it.'],
    keep: ['Остальные файлы на диске.', 'All other files on the drive.'],
    risk: ['Вернуть очищенное нельзя: сначала загляните внутрь.', 'Emptied files cannot be restored: look inside first.'],
    open: ['recycle_bin', 'Открыть корзину', 'Open the recycle bin'],
  },
  personal: {
    name: ['Личные файлы', 'Personal files'],
    what: ['Документы, фото, видео, рабочий стол, загрузки, OneDrive. Решать только вам: посмотрите крупные файлы и дубли ниже.', 'Documents, photos, videos, desktop, downloads, OneDrive. Your call: see the largest files and duplicates below.'],
    risk: ['Удалённое может быть единственной копией; удаление из OneDrive уходит и в облако.', 'What you delete may be the only copy; deleting from OneDrive also removes it from the cloud.'],
  },
  system: {
    name: ['Windows и программы', 'Windows and programs'],
    what: ['Ненужные программы убирают через «Параметры → Приложения».', 'Uninstall what you do not use through Settings → Apps.'],
    keep: ['Папки Windows, Program Files и ProgramData вручную не трогайте.', 'Do not touch the Windows, Program Files and ProgramData folders by hand.'],
    risk: ['Удаление вручную может сломать Windows или программы.', 'Deleting by hand can break Windows or programs.'],
    open: ['apps', 'Открыть «Приложения»', 'Open Apps'],
  },
  other: {
    name: ['Прочее', 'Other'],
    what: ['Всё остальное: настройки и данные программ, игры, проекты. Не удаляйте, не зная, что это.', 'Everything else: program data and settings, games, projects. Do not delete what you do not recognise.'],
  },
};

interface Props {
  ru: boolean;
  onError: (e: unknown) => void;
}

export function PcDisk({ ru, onError }: Props) {
  const [drives, setDrives] = useState<any[]>([]);
  const [root, setRoot] = useState('');
  const [dir, setDir] = useState('');
  const [st, setSt] = useState<any>(null);
  const [days, setDays] = useState(14);

  const load = useCallback(
    () =>
      nodeApi(`/api/pc/scan${dir ? `?dir=${encodeURIComponent(dir)}` : ''}`)
        .then(setSt)
        .catch(onError),
    [dir],
  );
  useEffect(() => {
    nodeApi('/api/pc/drives')
      .then((d: any) => {
        setDrives(Array.isArray(d) ? d : []);
        setRoot((r) => r || d?.[0]?.root || '');
      })
      .catch(onError);
  }, []);
  useEffect(() => {
    load();
  }, [load]);
  useEffect(() => {
    if (!st?.running) return;
    const t = setInterval(load, 2000);
    return () => clearInterval(t);
  }, [st?.running, load]);

  const r = st?.report;
  const row = (key: string, left: React.ReactNode, right: string) => (
    <div key={key} className="flex justify-between gap-3 text-[var(--text-secondary)]">
      <span className="min-w-0 break-all">{left}</span>
      <span className="shrink-0 tabular-nums">{right}</span>
    </div>
  );
  const kind = (id: string) => CATEGORY[id]?.name[ru ? 0 : 1] ?? id;
  const pair = (p?: Pair) => p?.[ru ? 0 : 1];
  const show = (path: string) => (
    <OpenButton target="scan_item" id={path}>
      {ru ? 'Показать в папке' : 'Show in folder'}
    </OpenButton>
  );
  const fileRow = (key: string, path: string, right: string) => (
    <div key={key} className="space-y-0.5">
      {row(key, path, right)}
      {show(path)}
    </div>
  );
  const recent = r?.recent?.find((x: any) => x.days === days);
  const growth = recent && (
    <div className="space-y-2" data-testid="pc-disk-growth">
      <div className="text-[var(--text-primary)] font-medium">{ru ? 'Что появилось и выросло' : 'What appeared and grew'}</div>
      <div className="flex flex-wrap gap-2">
        {r.recent.map((x: any) => (
          <button
            key={x.days}
            type="button"
            aria-pressed={x.days === days}
            className={x.days === days ? 'ms-btn-primary text-xs' : 'ms-btn-secondary text-xs'}
            onClick={() => setDays(x.days)}
          >
            {x.days} {ru ? 'дней' : 'days'}
          </button>
        ))}
      </div>
      <div className="text-[var(--text-primary)]">
        {ru ? 'Новые файлы' : 'New files'}: {size(recent.new_bytes, ru)} ({recent.new_files}), {ru ? 'в среднем в сутки' : 'per day on average'} {size(recent.per_day, ru)}
      </div>
      <p className="text-[var(--text-muted)]">
        {ru
          ? 'Считается по датам файлов на этом диске. Удалённое по датам не видно, поэтому это не изменение свободного места. У старых изменённых файлов неизвестно, насколько они выросли, — показан их полный размер.'
          : 'Counted from file dates on this drive. Deleted files leave no date, so this is not the change in free space. For old files that were modified the growth is unknown, so their full size is shown.'}
      </p>
      {recent.folders.length > 0 && (
        <div className="space-y-1">
          <div className="text-[var(--text-primary)] font-medium">{ru ? 'Где появилось новое' : 'Where the new files are'}</div>
          {recent.folders.map((f: any) => fileRow(f.path, f.path, `+${size(f.new, ru)}`))}
        </div>
      )}
      {recent.new_largest.length > 0 && (
        <details open>
          <summary className="cursor-pointer text-[var(--text-primary)] font-medium">{ru ? 'Крупные новые файлы' : 'Largest new files'}</summary>
          {recent.new_largest.map((f: any) => fileRow(f.path, f.path, `${day(f.time)} · ${size(f.size, ru)}`))}
        </details>
      )}
      {recent.changed_files > 0 && (
        <details>
          <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
            {ru ? 'Старые файлы, которые менялись' : 'Old files that changed'}: {recent.changed_files}, {size(recent.changed_bytes, ru)}
          </summary>
          {recent.changed_largest.map((f: any) => fileRow(f.path, f.path, `${day(f.time)} · ${size(f.size, ru)}`))}
        </details>
      )}
    </div>
  );
  const changes = (c: any, label: string) =>
    c &&
    c.snapshots > 1 && (
      <div className="space-y-1">
        <div className="text-[var(--text-primary)] font-medium">
          {label} ({ru ? 'по снимкам с' : 'by snapshots since'} {day(c.since)})
        </div>
        {!c.items.length && <div className="text-[var(--text-muted)]">{ru ? 'Заметных изменений нет.' : 'No notable changes.'}</div>}
        {c.items.slice(0, 10).map((i: any) => row(i.path, i.path, `${i.delta > 0 ? '+' : '−'}${size(Math.abs(i.delta), ru)}`))}
      </div>
    );
  const snapshotNote = st?.week?.full_from && (
    <p className="text-[var(--text-muted)]">
      {ru
        ? `Точное сравнение по снимкам (видит и удалённое) появится после анализа не раньше ${day(st.week.full_from)}.`
        : `An exact comparison by snapshots (which also sees deletions) appears after an analysis on ${day(st.week.full_from)} or later.`}
    </p>
  );

  return (
    <section className="ms-card p-5 space-y-3 text-xs" data-testid="pc-disk">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Что занимает диск' : 'What takes up the disk'}</h2>
      <p className="text-[var(--text-secondary)]">{ru ? 'Анализ диска сам ничего не удаляет и не переносит: он только показывает. Кнопки ниже открывают папку или окно Windows, а удаляете там вы сами.' : 'Disk analysis deletes and moves nothing by itself: it only shows. The buttons below open a folder or a Windows window, and you delete there yourself.'}</p>
      {drives.map((d) => (
        <label key={d.root} className="flex items-center gap-2 cursor-pointer text-[var(--text-secondary)]">
          <input type="radio" name="pc-drive" checked={root === d.root} onChange={() => setRoot(d.root)} className="accent-[var(--accent)]" />
          <b className="text-[var(--text-primary)]">{d.root}</b>
          <span>
            {d.name} {ru ? 'занято' : 'used'} {size(d.total - d.free, ru)} {ru ? 'из' : 'of'} {size(d.total, ru)}, {ru ? 'свободно' : 'free'} {size(d.free, ru)}
          </span>
        </label>
      ))}
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className="ms-btn-primary"
          disabled={!root || st?.running}
          onClick={() => {
            setDir('');
            nodeApi('/api/pc/scan', 'POST', { root }).then(load).catch(onError);
          }}
        >
          <Icon name="search" size={13} /> {ru ? 'Анализ диска' : 'Disk analysis'}
        </button>
        {st?.running && (
          <>
            <button type="button" className="ms-btn-secondary" onClick={() => nodeApi('/api/pc/scan/cancel', 'POST', {}).then(load).catch(onError)}>
              {ru ? 'Остановить' : 'Cancel'}
            </button>
            <span role="status" className="text-[var(--text-secondary)]">
              {ru ? 'Просмотрено файлов' : 'Files seen'}: {st.files}, {size(st.bytes, ru)}
            </span>
          </>
        )}
      </div>
      {r && (
        <div className="space-y-3">
          <div className="text-[var(--text-secondary)]">
            {r.root} · {day(r.finished_at)} · {r.files} {ru ? 'файлов' : 'files'}, {size(r.bytes, ru)}
            {r.cancelled && ` · ${ru ? 'остановлено, данные неполные' : 'cancelled, incomplete'}`}
            {r.unreadable > 0 && ` · ${ru ? 'нет доступа к папкам' : 'folders without access'}: ${r.unreadable}`}
          </div>
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium">{ru ? 'Что это и что с этим делать' : 'What it is and what to do'}</div>
            {[...r.categories].sort((a: any, b: any) => b.size - a.size).map((c: any) => {
              const info = CATEGORY[c.id];
              return (
                <div key={c.id} data-testid={`pc-disk-category-${c.id}`} className="rounded-lg bg-[var(--bg-subtle)] p-2 space-y-0.5 break-words">
                  {row(c.id, <b className="text-[var(--text-primary)]">{kind(c.id)}</b>, size(c.size, ru))}
                  {info?.what && <div className="text-[var(--text-secondary)]">{pair(info.what)}</div>}
                  {info?.keep && (
                    <div className="text-[var(--text-secondary)]">
                      <b>{ru ? 'Не трогать' : 'Leave alone'}:</b> {pair(info.keep)}
                    </div>
                  )}
                  {info?.risk && (
                    <div className="text-[var(--text-secondary)]">
                      <b>{ru ? 'Чем грозит' : 'Risk'}:</b> {pair(info.risk)}
                    </div>
                  )}
                  {info?.open && <OpenButton target={info.open[0]}>{info.open[ru ? 1 : 2]}</OpenButton>}
                </div>
              );
            })}
          </div>
          {growth}
          {changes(st.week, ru ? 'Что изменилось за неделю' : 'Changes over a week')}
          {changes(st.month, ru ? 'Что изменилось за месяц' : 'Changes over a month')}
          {snapshotNote}
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium break-all">{ru ? 'Папки' : 'Folders'}: {r.dir}</div>
            {r.parent && (
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => setDir(r.parent)}>
                ← {ru ? 'Выше' : 'Up'}
              </button>
            )}
            {r.folders.map((f: any) =>
              row(
                f.path,
                <button type="button" className="text-left underline cursor-pointer break-all" onClick={() => setDir(f.path)}>
                  {f.path.split(/[\\/]/).pop()}
                </button>,
                `${kind(f.category)} · ${day(f.mtime)} · ${size(f.size, ru)}`,
              ),
            )}
          </div>
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">{ru ? 'Крупнейшие файлы' : 'Largest files'}</summary>
            {r.largest.map((f: any) => fileRow(f.path, f.path, `${day(f.mtime)} · ${size(f.size, ru)}`))}
          </details>
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">{ru ? 'По типам' : 'By type'}</summary>
            {r.types.map((t: any) => row(t.ext || '-', t.ext ? `.${t.ext}` : ru ? 'без расширения' : 'no extension', `${t.count} · ${size(t.size, ru)}`))}
          </details>
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
              {ru ? 'Вероятные дубли (от 5 МБ)' : 'Likely duplicates (5 MB and up)'}: {r.duplicates.length}
            </summary>
            <p className="text-[var(--text-muted)]">{ru ? 'Совпали размер, начало и конец файла. Перед удалением проверьте.' : 'Same size, start and end. Check before deleting.'}</p>
            {r.duplicates.map((g: any) => (
              <div key={g.paths[0]} className="space-y-0.5">
                {row(g.paths[0], g.paths.join(' · '), `${g.paths.length} × ${size(g.size, ru)}`)}
                {show(g.paths[0])}
              </div>
            ))}
          </details>
        </div>
      )}
      {!r && !st?.running && (
        <p className="text-[var(--text-muted)]">
          {ru
            ? 'После анализа покажет, что появилось и выросло за 7, 14 и 30 дней. Повторяется он сам, когда вы открываете этот экран спустя сутки.'
            : 'After the analysis you see what appeared and grew over 7, 14 and 30 days. It repeats when you open this screen a day later.'}
        </p>
      )}
    </section>
  );
}

const PROBLEM: Record<number, [string, string]> = {
  1: ['настроено неправильно', 'not configured correctly'],
  10: ['не запускается', 'cannot start'],
  14: ['нужна перезагрузка', 'restart required'],
  18: ['драйвер надо переустановить', 'driver needs reinstalling'],
  22: ['отключено', 'disabled'],
  24: ['не найдено или работает неверно', 'not present or not working'],
  28: ['нет драйвера', 'no driver installed'],
  31: ['Windows не может загрузить драйвер', 'Windows cannot load the driver'],
  39: ['драйвер повреждён или отсутствует', 'driver damaged or missing'],
  43: ['устройство сообщило о сбое', 'the device reported a failure'],
  45: ['сейчас не подключено', 'not connected'],
};

export function PcDrivers({ ru, onError }: Props) {
  const [st, setSt] = useState<any>(null);
  const load = () => nodeApi('/api/pc/drivers').then(setSt).catch(onError);
  useEffect(() => {
    load();
  }, []);
  useEffect(() => {
    if (!st?.checking) return;
    const t = setInterval(load, 3000);
    return () => clearInterval(t);
  }, [st?.checking]);
  const r = st?.result;
  const failed = (id: string) => r?.errors.includes(id) || r?.errors.includes('all');

  return (
    <section className="ms-card p-5 space-y-3 text-xs" data-testid="pc-drivers">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Драйверы' : 'Drivers'}</h2>
      <p className="text-[var(--text-secondary)]">{ru ? 'Только проверка: MultiStation ничего не устанавливает. «Проверить обновления» спрашивает Windows Update и показывает устройства с ошибкой.' : 'Check only: MultiStation installs nothing. “Check for updates” asks Windows Update and lists devices with problems.'}</p>
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className="ms-btn-primary" disabled={st?.checking} onClick={() => nodeApi('/api/pc/drivers', 'POST', {}).then(setSt).catch(onError)}>
          {ru ? 'Проверить обновления' : 'Check for updates'}
        </button>
        <button type="button" className="ms-btn-secondary" onClick={() => nodeApi('/api/pc/windows-update', 'POST', {}).catch(onError)}>
          {ru ? 'Открыть Центр обновления Windows' : 'Open Windows Update'}
        </button>
        {st?.checking && <span role="status" className="text-[var(--text-secondary)]">{ru ? 'Спрашиваю Windows Update, это может занять несколько минут…' : 'Asking Windows Update, this may take minutes…'}</span>}
      </div>
      {r && (
        <div className="space-y-3 text-[var(--text-secondary)]">
          <div>{ru ? 'Проверено' : 'Checked'}: {new Date(r.checked_at * 1000).toLocaleString()}</div>
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium">
              {failed('update')
                ? ru ? 'Не удалось спросить Windows Update: есть ли новые драйверы — неизвестно.' : 'Windows Update could not be asked: new drivers unknown.'
                : r.updates.length
                  ? `${ru ? 'Есть обновления драйверов' : 'Driver updates available'}: ${r.updates.length}`
                  : ru ? 'Windows Update новых драйверов не предлагает.' : 'Windows Update offers no new drivers.'}
            </div>
            {r.updates.map((u: any) => <div key={u.title}>{u.title} {u.date && `(${u.date})`}</div>)}
          </div>
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium">
              {failed('devices')
                ? ru ? 'Список устройств прочитать не удалось.' : 'Could not read the device list.'
                : r.problems.length
                  ? `${ru ? 'Подключённые устройства с ошибкой' : 'Connected devices with a problem'}: ${r.problems.length}`
                  : ru ? 'Все подключённые устройства работают.' : 'All connected devices work.'}
            </div>
            {r.problems.map((p: any) => (
              <div key={p.id}>
                <b className="text-[var(--text-primary)]">{p.name || p.id}</b> — {PROBLEM[p.code]?.[ru ? 0 : 1] ?? (ru ? 'ошибка' : 'error')} ({ru ? 'код' : 'code'} {p.code})
              </div>
            ))}
          </div>
          <div className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-2" data-testid="pc-drivers-howto">
            <div className="text-[var(--text-primary)] font-medium">{ru ? 'Как обновить' : 'How to update'}</div>
            <div>
              {r.updates.length
                ? ru
                  ? '1. Найденное выше ставит сама Windows: «Центр обновления Windows» → «Дополнительные параметры» → «Необязательные обновления» → «Обновления драйверов» → отметьте → «Скачать и установить».'
                  : '1. Windows installs what was found above: Windows Update → Advanced options → Optional updates → Driver updates → tick → Download and install.'
                : ru
                  ? '1. Если всё работает, драйверы обновлять не обязательно. Обычные обновления приходят через Центр обновления Windows.'
                  : '1. If everything works there is no need to update drivers. Regular updates arrive through Windows Update.'}
            </div>
            <div className="flex flex-wrap gap-2">
              <OpenButton target="optional_updates">{ru ? 'Открыть необязательные обновления' : 'Open optional updates'}</OpenButton>
            </div>
            <div>
              {ru
                ? '2. Устройство с ошибкой: в Диспетчере устройств найдите его (обычно с жёлтым треугольником) → правая кнопка → «Обновить драйвер». Windows может попросить права администратора.'
                : '2. A device with a problem: find it in Device Manager (usually marked with a yellow triangle) → right-click → Update driver. Windows may ask for administrator rights.'}
            </div>
            <OpenButton target="devices">{ru ? 'Открыть Диспетчер устройств' : 'Open Device Manager'}</OpenButton>
            <div>
              {ru
                ? '3. Если Windows ничего не находит: скачайте драйвер с официального сайта производителя компьютера или устройства (название есть в списке установленных ниже) под свою модель. Программы-«обновляторы драйверов» не ставьте.'
                : '3. If Windows finds nothing: download the driver for your model from the official site of the PC or device maker (the name is in the installed list below). Do not install “driver updater” programs.'}
            </div>
          </div>
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">{ru ? 'Установленные драйверы производителей' : 'Installed vendor drivers'}: {r.drivers.length}</summary>
            {r.drivers.map((d: any, i: number) => (
              <div key={i}>{d.name} — {d.vendor}, {d.version}{d.date && `, ${d.date}`}</div>
            ))}
          </details>
        </div>
      )}
    </section>
  );
}
