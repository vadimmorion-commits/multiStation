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

export function PcDisk({
  ru,
  onError,
  onDrivesLoaded,
}: Props & { onDrivesLoaded?: (drives: any[]) => void }) {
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
        const list = Array.isArray(d) ? d : [];
        setDrives(list);
        onDrivesLoaded?.(list);
        setRoot((r) => r || list?.[0]?.root || '');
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
  const maxCatSize = Math.max(1, ...(r?.categories || []).map((c: any) => Number(c.size) || 0));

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
    <div key={key} className="flex flex-wrap items-center justify-between gap-2 py-1 border-t border-[var(--border-hairline)] first:border-t-0">
      <span className="min-w-0 flex-1 break-all text-[var(--text-secondary)]">{path}</span>
      <div className="flex items-center gap-2 shrink-0">
        <span className="tabular-nums text-[var(--text-primary)]">{right}</span>
        {show(path)}
      </div>
    </div>
  );
  const recent = r?.recent?.find((x: any) => x.days === days);
  const growth = recent && (
    <details className="ms-details rounded-lg border border-[var(--border-hairline)]" data-testid="pc-disk-growth">
      <summary className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium hover:bg-[var(--bg-hover)]">
        <span className="flex items-center gap-1.5">
          <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
          <span>{ru ? 'Что появилось и выросло' : 'What appeared and grew'}</span>
        </span>
        <span className="text-[11px] text-[var(--text-secondary)] tabular-nums">
          +{size(recent.new_bytes, ru)} · {days} {ru ? 'дн' : 'd'}
        </span>
      </summary>
      <div className="p-3 border-t border-[var(--border-hairline)] space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap gap-1.5">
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
          <div className="text-[var(--text-primary)] tabular-nums">
            {ru ? 'Новых файлов' : 'New files'}: <b>{size(recent.new_bytes, ru)}</b> ({recent.new_files}), ~{size(recent.per_day, ru)}/{ru ? 'сут' : 'day'}
          </div>
        </div>
        <p className="text-[11px] text-[var(--text-muted)]">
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
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
              {ru ? 'Крупные новые файлы' : 'Largest new files'} ({recent.new_largest.length})
            </summary>
            <div className="pt-1">{recent.new_largest.map((f: any) => fileRow(f.path, f.path, `${day(f.time)} · ${size(f.size, ru)}`))}</div>
          </details>
        )}
        {recent.changed_files > 0 && (
          <details>
            <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
              {ru ? 'Старые файлы, которые менялись' : 'Old files that changed'}: {recent.changed_files}, {size(recent.changed_bytes, ru)}
            </summary>
            <div className="pt-1">{recent.changed_largest.map((f: any) => fileRow(f.path, f.path, `${day(f.time)} · ${size(f.size, ru)}`))}</div>
          </details>
        )}
      </div>
    </details>
  );

  const changes = (c: any, label: string) =>
    c &&
    c.snapshots > 1 && (
      <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
        <summary className="flex items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
          <span className="flex items-center gap-1.5">
            <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
            <span>{label}</span>
          </span>
          <span className="text-[11px] text-[var(--text-muted)]">
            {ru ? 'с' : 'since'} {day(c.since)}
          </span>
        </summary>
        <div className="p-3 border-t border-[var(--border-hairline)] space-y-1">
          {!c.items.length && <div className="text-[var(--text-muted)]">{ru ? 'Заметных изменений нет.' : 'No notable changes.'}</div>}
          {c.items.slice(0, 10).map((i: any) => row(i.path, i.path, `${i.delta > 0 ? '+' : '−'}${size(Math.abs(i.delta), ru)}`))}
        </div>
      </details>
    );

  const snapshotNote = st?.week?.full_from && (
    <p className="text-[11px] text-[var(--text-muted)]">
      {ru
        ? `Точное сравнение по снимкам (видит и удалённое) появится после анализа не раньше ${day(st.week.full_from)}.`
        : `An exact comparison by snapshots (which also sees deletions) appears after an analysis on ${day(st.week.full_from)} or later.`}
    </p>
  );

  return (
    <section className="ms-card p-4 sm:p-5 space-y-3 text-xs" data-testid="pc-disk">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-0.5">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Анализ диска' : 'Disk analysis'}</h2>
          <p className="text-[var(--text-secondary)]">
            {ru
              ? 'Только показывает: ничего не удаляет и не переносит. Кнопки открывают папку или окно Windows.'
              : 'Read-only: deletes and moves nothing. Buttons open a folder or Windows window.'}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            className="ms-btn-primary text-xs inline-flex items-center gap-1.5"
            disabled={!root || st?.running}
            onClick={() => {
              setDir('');
              nodeApi('/api/pc/scan', 'POST', { root }).then(load).catch(onError);
            }}
          >
            <Icon name="search" size={13} /> {ru ? 'Анализ диска' : 'Disk analysis'}
          </button>
          {st?.running && (
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => nodeApi('/api/pc/scan/cancel', 'POST', {}).then(load).catch(onError)}>
              {ru ? 'Остановить' : 'Cancel'}
            </button>
          )}
        </div>
      </div>

      {drives.length > 0 && (
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
          {drives.map((d) => {
            const used = Math.max(0, d.total - d.free);
            const pct = d.total > 0 ? Math.min(100, Math.round((used / d.total) * 100)) : 0;
            const selected = root === d.root;
            const barColor = pct >= 90 ? 'bg-[var(--status-warn)]' : 'bg-[var(--accent)]';
            return (
              <label
                key={d.root}
                className={`block rounded-lg border p-3 cursor-pointer transition-colors space-y-1.5 ${
                  selected
                    ? 'border-[var(--accent)] bg-[var(--accent)]/10'
                    : 'border-[var(--border-hairline)] bg-[var(--bg-subtle)]/50 hover:border-[var(--border-strong)]'
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-2 min-w-0">
                    <input
                      type="radio"
                      name="pc-drive"
                      checked={selected}
                      onChange={() => setRoot(d.root)}
                      className="accent-[var(--accent)] shrink-0"
                    />
                    <b className="text-[var(--text-primary)] truncate">
                      {d.root} {d.name && <span className="font-normal text-[var(--text-secondary)]">({d.name})</span>}
                    </b>
                  </span>
                  <span className="text-[11px] font-semibold tabular-nums text-[var(--text-primary)]">{pct}%</span>
                </div>
                <div className="h-1.5 rounded-full bg-[var(--bg-surface)] overflow-hidden">
                  <div className={`h-full rounded-full ${barColor}`} style={{ width: `${pct}%` }} />
                </div>
                <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-secondary)] tabular-nums">
                  <span>{ru ? 'Свободно' : 'Free'}: <b className="text-[var(--text-primary)]">{size(d.free, ru)}</b></span>
                  <span>{ru ? 'из' : 'of'} {size(d.total, ru)}</span>
                </div>
              </label>
            );
          })}
        </div>
      )}

      {st?.running && (
        <div role="status" className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2.5 flex items-center gap-2 text-[var(--text-primary)]">
          <span className="inline-block w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" aria-hidden="true" />
          <span className="tabular-nums">
            {ru ? 'Просмотрено файлов' : 'Files seen'}: <b>{st.files}</b> · {size(st.bytes, ru)}
          </span>
        </div>
      )}

      {r && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-secondary)] tabular-nums">
            <span className="rounded-md bg-[var(--bg-subtle)] px-2 py-1 text-[var(--text-primary)] font-medium">{r.root}</span>
            <span>{day(r.finished_at)}</span>
            <span>· {r.files} {ru ? 'файлов' : 'files'}, {size(r.bytes, ru)}</span>
            {r.cancelled && <span className="text-[var(--status-warn)]">· {ru ? 'остановлено, данные неполные' : 'cancelled, incomplete'}</span>}
            {r.unreadable > 0 && <span>· {ru ? 'нет доступа к папкам' : 'folders without access'}: {r.unreadable}</span>}
          </div>

          <div className="space-y-1.5">
            <div className="text-[var(--text-primary)] font-medium">{ru ? 'Категории на диске' : 'Disk categories'}</div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-1.5">
              {[...r.categories].sort((a: any, b: any) => b.size - a.size).map((c: any) => {
                const info = CATEGORY[c.id];
                const barPct = Math.max(2, Math.round((Number(c.size) / maxCatSize) * 100));
                return (
                  <details
                    key={c.id}
                    data-testid={`pc-disk-category-${c.id}`}
                    className="ms-details rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/50 overflow-hidden"
                  >
                    <summary className="px-3 py-2 space-y-1.5 hover:bg-[var(--bg-hover)] transition-colors">
                      <div className="flex items-center justify-between gap-2">
                        <span className="flex items-center gap-1.5 min-w-0 font-medium text-[var(--text-primary)]">
                          <Icon name="chevron-right" className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                          <span className="truncate">{kind(c.id)}</span>
                        </span>
                        <span className="shrink-0 font-semibold tabular-nums text-[var(--text-primary)]">{size(c.size, ru)}</span>
                      </div>
                      <div className="h-1.5 rounded-full bg-[var(--bg-surface)] overflow-hidden">
                        <div className="h-full rounded-full bg-[var(--accent)]/80" style={{ width: `${barPct}%` }} />
                      </div>
                    </summary>
                    <div className="px-3 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1 text-[var(--text-secondary)]">
                      {info?.what && <div>{pair(info.what)}</div>}
                      {info?.keep && (
                        <div>
                          <b className="text-[var(--text-primary)]">{ru ? 'Не трогать' : 'Leave alone'}:</b> {pair(info.keep)}
                        </div>
                      )}
                      {info?.risk && (
                        <div>
                          <b className="text-[var(--text-primary)]">{ru ? 'Чем грозит' : 'Risk'}:</b> {pair(info.risk)}
                        </div>
                      )}
                      {info?.open && (
                        <div className="pt-1">
                          <OpenButton target={info.open[0]}>{info.open[ru ? 1 : 2]}</OpenButton>
                        </div>
                      )}
                    </div>
                  </details>
                );
              })}
            </div>
          </div>

          {growth}
          {changes(st.week, ru ? 'Что изменилось за неделю' : 'Changes over a week')}
          {changes(st.month, ru ? 'Что изменилось за месяц' : 'Changes over a month')}
          {snapshotNote}

          <details open className="ms-details rounded-lg border border-[var(--border-hairline)]">
            <summary className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <span className="flex items-center gap-1.5 min-w-0">
                <Icon name="chevron-right" className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                <span className="truncate">{ru ? 'Папки' : 'Folders'}: {r.dir}</span>
              </span>
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{r.folders.length}</span>
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)] space-y-1.5">
              {r.parent && (
                <button type="button" className="ms-btn-secondary text-xs" onClick={() => setDir(r.parent)}>
                  ← {ru ? 'Выше' : 'Up'}
                </button>
              )}
              {r.folders.map((f: any) => (
                <div key={f.path} className="flex flex-wrap items-center justify-between gap-2 py-1 border-t border-[var(--border-hairline)] first:border-t-0">
                  <button type="button" className="text-left text-[var(--text-primary)] hover:text-[var(--accent)] underline underline-offset-2 cursor-pointer break-all min-w-0 flex-1" onClick={() => setDir(f.path)}>
                    {f.path.split(/[\\/]/).pop()}
                  </button>
                  <span className="shrink-0 tabular-nums text-[var(--text-secondary)]">
                    <span className="text-[var(--text-muted)]">{kind(f.category)} · {day(f.mtime)} · </span>
                    <b className="text-[var(--text-primary)]">{size(f.size, ru)}</b>
                  </span>
                </div>
              ))}
            </div>
          </details>

          <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
            <summary className="flex items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <span className="flex items-center gap-1.5">
                <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                {ru ? 'Крупнейшие файлы' : 'Largest files'}
              </span>
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{r.largest.length}</span>
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)]">
              {r.largest.map((f: any) => fileRow(f.path, f.path, `${day(f.mtime)} · ${size(f.size, ru)}`))}
            </div>
          </details>

          <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
            <summary className="flex items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <span className="flex items-center gap-1.5">
                <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                {ru ? 'По типам' : 'By type'}
              </span>
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{r.types.length}</span>
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)] space-y-1">
              {r.types.map((t: any) => row(t.ext || '-', t.ext ? `.${t.ext}` : ru ? 'без расширения' : 'no extension', `${t.count} · ${size(t.size, ru)}`))}
            </div>
          </details>

          <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
            <summary className="flex items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <span className="flex items-center gap-1.5">
                <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                {ru ? 'Вероятные дубли (от 5 МБ)' : 'Likely duplicates (5 MB and up)'}
              </span>
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{r.duplicates.length}</span>
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)] space-y-2">
              <p className="text-[11px] text-[var(--text-muted)]">
                {ru ? 'Совпали размер, начало и конец файла. Перед удалением проверьте.' : 'Same size, start and end. Check before deleting.'}
              </p>
              {r.duplicates.map((g: any) => (
                <div key={g.paths[0]} className="space-y-1 border-t border-[var(--border-hairline)] pt-2 first:border-t-0 first:pt-0">
                  {row(g.paths[0], g.paths.join(' · '), `${g.paths.length} × ${size(g.size, ru)}`)}
                  {show(g.paths[0])}
                </div>
              ))}
            </div>
          </details>
        </div>
      )}

      {!r && !st?.running && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)]">
          {ru
            ? 'Ещё не анализировали. Выберите диск и нажмите «Анализ диска» — покажет, что появилось и выросло за 7, 14 и 30 дней.'
            : 'Not analysed yet. Pick a drive and press “Disk analysis” to see what appeared and grew over 7, 14 and 30 days.'}
        </div>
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

export function PcDrivers({
  ru,
  onError,
  onSummary,
}: Props & { onSummary?: (s: { updates: number; problems: number }) => void }) {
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

  useEffect(() => {
    if (!r || !onSummary) return;
    onSummary({ updates: r.updates?.length || 0, problems: r.problems?.length || 0 });
  }, [r, onSummary]);

  return (
    <section className="ms-card p-4 sm:p-5 space-y-3 text-xs" data-testid="pc-drivers">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-0.5">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Драйверы' : 'Drivers'}</h2>
          <p className="text-[var(--text-secondary)]">
            {ru
              ? 'Только проверка: MultiStation ничего не устанавливает. Спрашивает Windows Update и ищет устройства с ошибкой.'
              : 'Check only: MultiStation installs nothing. Asks Windows Update and lists devices with problems.'}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            className="ms-btn-primary text-xs"
            disabled={st?.checking}
            onClick={() => nodeApi('/api/pc/drivers', 'POST', {}).then(setSt).catch(onError)}
          >
            {st?.checking ? (ru ? 'Проверяю…' : 'Checking…') : ru ? 'Проверить обновления' : 'Check for updates'}
          </button>
          <button type="button" className="ms-btn-secondary text-xs" onClick={() => nodeApi('/api/pc/windows-update', 'POST', {}).catch(onError)}>
            {ru ? 'Центр обновления' : 'Windows Update'}
          </button>
        </div>
      </div>

      {st?.checking && (
        <div role="status" className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2.5 flex items-center gap-2 text-[var(--text-primary)]">
          <span className="inline-block w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" aria-hidden="true" />
          {ru ? 'Спрашиваю Windows Update, это может занять несколько минут…' : 'Asking Windows Update, this may take minutes…'}
        </div>
      )}

      {!r && !st?.checking && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)]">
          {ru ? 'Ещё не проверяли. Нажмите «Проверить обновления».' : 'Not checked yet. Press “Check for updates”.'}
        </div>
      )}

      {r && (
        <div className="space-y-3 text-[var(--text-secondary)]">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <div
              className={`rounded-lg p-3 space-y-1 border ${
                failed('update') || r.updates.length
                  ? 'border-[var(--status-warn)]/40 bg-[var(--status-warn-soft)]'
                  : 'border-[var(--border-hairline)] bg-[var(--status-ok-soft)]'
              }`}
            >
              <div className="font-semibold text-[var(--text-primary)]">
                {failed('update')
                  ? ru ? 'Не удалось спросить Windows Update' : 'Could not ask Windows Update'
                  : r.updates.length
                    ? `${ru ? 'Обновлений драйверов' : 'Driver updates'}: ${r.updates.length}`
                    : ru ? 'Новых драйверов нет' : 'No new driver updates'}
              </div>
              {!failed('update') && !r.updates.length && (
                <div>{ru ? 'Windows Update новых драйверов не предлагает.' : 'Windows Update offers no new drivers.'}</div>
              )}
              {r.updates.map((u: any) => (
                <div key={u.title} className="text-[var(--text-primary)]">
                  {u.title} {u.date && <span className="text-[var(--text-secondary)]">({u.date})</span>}
                </div>
              ))}
            </div>

            <div
              className={`rounded-lg p-3 space-y-1 border ${
                failed('devices') || r.problems.length
                  ? 'border-[var(--status-warn)]/40 bg-[var(--status-warn-soft)]'
                  : 'border-[var(--border-hairline)] bg-[var(--status-ok-soft)]'
              }`}
            >
              <div className="font-semibold text-[var(--text-primary)]">
                {failed('devices')
                  ? ru ? 'Список устройств не прочитан' : 'Could not read device list'
                  : r.problems.length
                    ? `${ru ? 'Устройств с ошибкой' : 'Devices with a problem'}: ${r.problems.length}`
                    : ru ? 'Все устройства работают' : 'All connected devices work'}
              </div>
              {r.problems.map((p: any) => (
                <div key={p.id}>
                  <b className="text-[var(--text-primary)]">{p.name || p.id}</b> — {PROBLEM[p.code]?.[ru ? 0 : 1] ?? (ru ? 'ошибка' : 'error')} ({ru ? 'код' : 'code'} {p.code})
                </div>
              ))}
            </div>
          </div>

          <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
            {ru ? 'Проверено' : 'Checked'}: {new Date(r.checked_at * 1000).toLocaleString()}
          </div>

          <details className="ms-details rounded-lg border border-[var(--border-hairline)]" data-testid="pc-drivers-howto">
            <summary className="flex items-center gap-1.5 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
              {ru ? 'Как обновить' : 'How to update'}
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)] space-y-2">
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
                <OpenButton target="devices">{ru ? 'Открыть Диспетчер устройств' : 'Open Device Manager'}</OpenButton>
              </div>
              <div>
                {ru
                  ? '2. Устройство с ошибкой: в Диспетчере устройств найдите его (обычно с жёлтым треугольником) → правая кнопка → «Обновить драйвер». Windows может попросить права администратора.'
                  : '2. A device with a problem: find it in Device Manager (usually marked with a yellow triangle) → right-click → Update driver. Windows may ask for administrator rights.'}
              </div>
              <div>
                {ru
                  ? '3. Если Windows ничего не находит: скачайте драйвер с официального сайта производителя компьютера или устройства (название есть в списке установленных ниже) под свою модель. Программы-«обновляторы драйверов» не ставьте.'
                  : '3. If Windows finds nothing: download the driver for your model from the official site of the PC or device maker (the name is in the installed list below). Do not install “driver updater” programs.'}
              </div>
            </div>
          </details>

          <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
            <summary className="flex items-center justify-between gap-2 px-3 py-2 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium">
              <span className="flex items-center gap-1.5">
                <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                {ru ? 'Установленные драйверы производителей' : 'Installed vendor drivers'}
              </span>
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{r.drivers.length}</span>
            </summary>
            <div className="p-3 border-t border-[var(--border-hairline)] space-y-1 max-h-72 overflow-y-auto">
              {r.drivers.map((d: any, i: number) => (
                <div key={i} className="flex flex-wrap justify-between gap-2 border-t border-[var(--border-hairline)] pt-1 first:border-t-0 first:pt-0">
                  <span className="text-[var(--text-primary)] min-w-0 break-words">{d.name}</span>
                  <span className="text-[var(--text-muted)] tabular-nums shrink-0">
                    {d.vendor} · {d.version}{d.date && `, ${d.date}`}
                  </span>
                </div>
              ))}
            </div>
          </details>
        </div>
      )}
    </section>
  );
}
