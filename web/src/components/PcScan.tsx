import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi } from '../api';
import { Icon } from './Icons';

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

const CATEGORY: Record<string, [string, string, string, string]> = {
  cache: ['Кэш и временные файлы', 'Cache and temporary files', 'Обычно безопасно: «Параметры → Система → Память → Временные файлы».', 'Usually safe: Settings → System → Storage → Temporary files.'],
  build: ['Остатки сборок', 'Build leftovers', 'Восстанавливаются повторной сборкой; удаляйте в проектах, над которыми не работаете.', 'Rebuilt on the next build; remove in projects you are not working on.'],
  trash: ['Корзина', 'Recycle bin', 'Очистите корзину Windows, если ничего оттуда не нужно.', 'Empty the Windows recycle bin if you need nothing from it.'],
  personal: ['Личные файлы', 'Personal files', 'Решать только вам: посмотрите крупное и дубли.', 'Your call: look at the largest files and duplicates.'],
  system: ['Windows и программы', 'Windows and programs', 'Вручную не удалять: ненужные программы — через «Параметры → Приложения».', 'Do not delete by hand: uninstall through Settings → Apps.'],
  other: ['Прочее', 'Other', '', ''],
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
  const kind = (id: string) => CATEGORY[id]?.[ru ? 0 : 1] ?? id;
  const changes = (c: any, label: string) =>
    c && (
      <div className="space-y-1">
        <div className="text-[var(--text-primary)] font-medium">{label}</div>
        {c.full_from && (
          <div className="text-[var(--text-muted)]">
            {ru
              ? `Истории пока мало: полное сравнение появится ${day(c.full_from)}.${c.snapshots > 1 ? ` Пока — с ${day(c.since)}.` : ''}`
              : `Not enough history yet: the full comparison appears on ${day(c.full_from)}.${c.snapshots > 1 ? ` For now: since ${day(c.since)}.` : ''}`}
          </div>
        )}
        {c.snapshots > 1 && !c.items.length && <div className="text-[var(--text-muted)]">{ru ? 'Заметных изменений нет.' : 'No notable changes.'}</div>}
        {c.items.slice(0, 10).map((i: any) => row(i.path, i.path, `${i.delta > 0 ? '+' : '−'}${size(Math.abs(i.delta), ru)}`))}
      </div>
    );

  return (
    <section className="ms-card p-5 space-y-3 text-xs" data-testid="pc-disk">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Что занимает диск' : 'What takes up the disk'}</h2>
      <p className="text-[var(--text-secondary)]">{ru ? 'Только анализ: ничего не удаляется и не переносится.' : 'Analysis only: nothing is deleted or moved.'}</p>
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
          <Icon name="search" size={13} /> {ru ? 'Разобрать диск' : 'Scan drive'}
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
            {[...r.categories].sort((a: any, b: any) => b.size - a.size).map((c: any) =>
              row(c.id, <><b>{kind(c.id)}</b> {CATEGORY[c.id]?.[ru ? 2 : 3]}</>, size(c.size, ru)),
            )}
          </div>
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium break-all">{ru ? 'Папки' : 'Folders'}: {r.dir}</div>
            {r.parent && (
              <button type="button" className="ms-btn-ghost text-xs" onClick={() => setDir(r.parent)}>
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
            {r.largest.map((f: any) => row(f.path, f.path, `${day(f.mtime)} · ${size(f.size, ru)}`))}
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
            {r.duplicates.map((g: any) => row(g.paths[0], g.paths.join(' · '), `${g.paths.length} × ${size(g.size, ru)}`))}
          </details>
          {changes(st.week, ru ? 'Что изменилось за неделю' : 'Changes over a week')}
          {changes(st.month, ru ? 'Что изменилось за месяц' : 'Changes over a month')}
        </div>
      )}
      {!r && !st?.running && (
        <p className="text-[var(--text-muted)]">
          {ru
            ? 'Изменения за неделю и месяц считаются по снимкам после каждого разбора; повторяется он сам, когда вы открываете этот экран спустя сутки.'
            : 'Weekly and monthly changes come from a snapshot after each scan; it repeats when you open this screen a day later.'}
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
      <p className="text-[var(--text-secondary)]">{ru ? 'Только проверка: ничего не устанавливается.' : 'Check only: nothing is installed.'}</p>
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
