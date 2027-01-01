// Виды списка в проводнике: список, таблица, мелкие и средние значки с предпросмотром картинок.
import React, { useEffect, useRef, useState } from 'react';
import * as ex from '../lib/explorer';
import { Icon } from './Icons';

export type View = 'list' | 'table' | 'small' | 'medium';
const VIEWS: [View, string, string][] = [
  ['list', 'Список', 'List'],
  ['table', 'Таблица', 'Table'],
  ['small', 'Мелкие значки', 'Small icons'],
  ['medium', 'Средние значки', 'Medium icons'],
];

export function useExplorerView(side: string): [View, (v: View) => void] {
  const key = `dpp_explorer_view_${side}`;
  const [view, setView] = useState<View>(() => {
    const saved = localStorage.getItem(key);
    return VIEWS.find(([id]) => id === saved)?.[0] ?? 'table';
  });
  return [
    view,
    (next) => {
      localStorage.setItem(key, next);
      setView(next);
    },
  ];
}

/** Четыре значка вместо выпадающего списка (макет 31.12). */
export const ViewSwitch: React.FC<{ ru: boolean; side: string; view: View; onChange: (v: View) => void }> = ({ ru, side, view, onChange }) => (
  <div role="group" aria-label={ru ? 'Вид списка' : 'View'} className="inline-flex items-center p-0.5 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-canvas)]/45 shrink-0">
    {VIEWS.map(([id, r, e]) => (
      <button
        key={id}
        type="button"
        data-testid={`explorer-view-${side}-${id}`}
        title={ru ? r : e}
        aria-label={ru ? r : e}
        aria-pressed={view === id}
        onClick={() => onChange(id)}
        className={`w-8 h-8 md:w-[26px] md:h-[26px] rounded-md flex items-center justify-center cursor-pointer ${view === id ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'}`}
      >
        <ViewGlyph view={id} />
      </button>
    ))}
  </div>
);

const ViewGlyph: React.FC<{ view: View }> = ({ view }) => {
  if (view === 'list') return <Icon name="list" size={15} />;
  if (view === 'table') return <Icon name="table" size={15} />;
  if (view === 'medium') return <Icon name="grid" size={15} />;
  return (
    <svg width={15} height={15} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" aria-hidden="true">
      {[3, 9.75, 16.5].flatMap((x) => [3, 9.75, 16.5].map((y) => <rect key={`${x}-${y}`} x={x} y={y} width="4.5" height="4.5" rx="1" />))}
    </svg>
  );
};

export type SortKey = 'name' | 'size' | 'mtime';
export interface Sort {
  key: SortKey;
  dir: 1 | -1;
}

/** Папки всегда первыми; внутри — по выбранному столбцу. */
export function sortEntries(entries: ex.Entry[], sort: Sort): ex.Entry[] {
  const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  return [...entries].sort(
    (a, b) =>
      Number(b.dir) - Number(a.dir) ||
      sort.dir * ((sort.key === 'name' ? 0 : a[sort.key] - b[sort.key]) || names.compare(a.name, b.name)),
  );
}

interface Props {
  ru: boolean;
  view: View;
  place: ex.Place;
  entries: ex.Entry[];
  selected: string[];
  all: boolean;
  onAll: () => void;
  onUp?: () => void;
  onToggle: (name: string) => void;
  onPick: (name: string, dir: boolean, event: React.MouseEvent) => void;
  onDoubleClick: (entry: ex.Entry) => void;
  sort: Sort;
  onSort: (key: SortKey) => void;
  /** Перетаскивание мышью в другую панель. */
  onDrag: (name: string | null) => void;
}

export const EntriesView: React.FC<Props> = ({ ru, view, place, entries, selected, all, onAll, onUp, onToggle, onPick, onDoubleClick, sort, onSort, onDrag }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const nameProps = (e: ex.Entry) => ({
    type: 'button' as const,
    'data-testid': 'explorer-name',
    title: e.name,
    onClick: (event: React.MouseEvent) => onPick(e.name, e.dir, event),
    onDoubleClick: () => onDoubleClick(e),
    onKeyDown: (event: React.KeyboardEvent) => {
      if (event.key === ' ') {
        event.preventDefault();
        onToggle(e.name);
      }
    },
  });
  const check = (e: ex.Entry) => (
    <input type="checkbox" aria-label={t(`Выбрать ${e.name}`, `Select ${e.name}`)} checked={selected.includes(e.name)} onChange={() => onToggle(e.name)} />
  );
  const drag = (e: ex.Entry) => ({
    draggable: true,
    onDragStart: () => onDrag(e.name),
    onDragEnd: () => onDrag(null),
  });
  const kind = (e: ex.Entry) =>
    e.dir ? 'folder' : IMAGE.test(e.name) ? 'photo' : VIDEO.test(e.name) ? 'film' : AUDIO.test(e.name) ? 'music' : 'files';
  const icon = (e: ex.Entry, size: number) => (
    <Icon name={kind(e)} size={size} className={`shrink-0 ${e.dir ? 'text-[var(--status-warn)]' : 'text-[var(--text-muted)]'}`} />
  );
  const link = (e: ex.Entry) => e.link && <span className="shrink-0 text-[10px] text-[var(--text-muted)]">{t('ссылка', 'link')}</span>;
  const marked = (e: ex.Entry) => (selected.includes(e.name) ? 'bg-[var(--accent-soft)]' : '');
  const up = onUp && (
    <button type="button" data-testid="explorer-up" className="w-full text-left py-1.5 px-2 text-xs" onClick={onUp}>
      .. {t('(наверх)', '(up)')}
    </button>
  );

  const head = (key: SortKey, label: string) => (
    <button type="button" data-testid={`explorer-sort-${key}`} onClick={() => onSort(key)} className="inline-flex items-center gap-1 uppercase tracking-wider font-semibold cursor-pointer hover:text-[var(--text-primary)]">
      {label}
      {sort.key === key && <Icon name={sort.dir === 1 ? 'arrow-up' : 'arrow-down'} size={11} />}
    </button>
  );

  if (view === 'table') {
    return (
      <table className="w-full text-xs table-fixed">
        <thead className="sticky top-0 bg-[var(--bg-surface)] text-[10px] text-[var(--text-muted)]">
          <tr>
            <th className="w-8 py-1">
              <input type="checkbox" aria-label={t('Выбрать всё', 'Select all')} checked={all} onChange={onAll} />
            </th>
            <th className="text-left">{head('name', t('Имя', 'Name'))}</th>
            <th className="text-right w-20">{head('size', t('Размер', 'Size'))}</th>
            <th className="text-right w-24 pr-2 hidden sm:table-cell">{head('mtime', t('Изменён', 'Changed'))}</th>
          </tr>
        </thead>
        <tbody>
          {up && (
            <tr className="border-t border-[var(--border-hairline)]">
              <td />
              <td colSpan={3}>{up}</td>
            </tr>
          )}
          {entries.map((e) => (
            <tr key={e.name} {...drag(e)} data-testid="explorer-row" data-name={e.name} className={`cursor-pointer hover:bg-[var(--bg-hover)] border-t border-[var(--border-hairline)] ${marked(e)}`}>
              <td className="text-center">{check(e)}</td>
              <td className="min-w-0">
                <button {...nameProps(e)} className="flex w-full items-center gap-1.5 py-1.5 text-left min-w-0">
                  {icon(e, 14)}
                  <span className={`truncate ${e.dir ? 'font-semibold' : ''}`}>{e.name}</span>
                  {link(e)}
                </button>
              </td>
              <td className="text-right tabular-nums text-[var(--text-muted)]">{e.dir ? '' : ex.sizeText(e.size, ru)}</td>
              <td className="text-right tabular-nums text-[var(--text-muted)] pr-2 hidden sm:table-cell">{e.mtime ? new Date(e.mtime * 1000).toLocaleDateString(ru ? 'ru-RU' : 'en-GB') : ''}</td>
            </tr>
          ))}
        </tbody>
      </table>
    );
  }

  const small = view === 'small';
  const layout =
    view === 'list'
      ? 'grid-cols-[repeat(auto-fill,minmax(11rem,1fr))]'
      : small
        ? 'grid-cols-[repeat(auto-fill,minmax(5.5rem,1fr))] gap-1'
        : 'grid-cols-[repeat(auto-fill,minmax(8.5rem,1fr))] gap-1.5';
  return (
    <div className="text-xs">
      <label className="flex items-center gap-1.5 px-2 py-1 text-[10px] text-[var(--text-muted)] border-t border-[var(--border-hairline)]">
        <input type="checkbox" checked={all} onChange={onAll} />
        {t('Выбрать всё', 'Select all')}
      </label>
      {up}
      <ul className={`grid px-1 pb-1 ${layout}`}>
        {entries.map((e) =>
          view === 'list' ? (
            <li key={e.name} {...drag(e)} data-testid="explorer-row" data-name={e.name} className={`flex items-center gap-1.5 px-1 min-w-0 rounded-[var(--radius-sm)] ${marked(e)}`}>
              {check(e)}
              <button {...nameProps(e)} className="flex flex-1 items-center gap-1.5 py-1.5 text-left min-w-0">
                {icon(e, 14)}
                <span className={`truncate ${e.dir ? 'font-semibold' : ''}`}>{e.name}</span>
                {link(e)}
              </button>
              {e.dir && <Icon name="chevron-right" size={14} className="shrink-0 text-[var(--text-muted)]" />}
            </li>
          ) : (
            <li key={e.name} {...drag(e)} data-testid="explorer-row" data-name={e.name} className={`relative min-w-0 rounded-[var(--radius-sm)] ${marked(e)}`}>
              {/* Область галочки крупнее самой галочки: иначе пальцем открывается файл. */}
              <label className="absolute left-0 top-0 z-[1] p-1.5">{check(e)}</label>
              <button {...nameProps(e)} className="flex w-full flex-col items-center gap-1 p-1.5 pt-2 min-w-0">
                <span className={`flex items-center justify-center overflow-hidden rounded-[var(--radius-sm)] ${small ? 'h-14 w-14' : 'h-28 w-28'}`}>
                  {!e.dir && IMAGE.test(e.name) ? (
                    <Thumb place={{ ...place, parts: [...place.parts, e.name] }} version={`${e.size}-${e.mtime}`} side={small ? 112 : 224} fallback={icon(e, small ? 30 : 48)} />
                  ) : (
                    icon(e, small ? 30 : 48)
                  )}
                </span>
                <span className={`w-full text-center break-all line-clamp-2 ${small ? 'text-[10px]' : 'text-[11px]'} ${e.dir ? 'font-semibold' : ''}`}>{e.name}</span>
                {link(e)}
              </button>
            </li>
          ),
        )}
      </ul>
    </div>
  );
};

const IMAGE = /\.(jpe?g|png|gif|bmp|webp|heic)$/i;
const VIDEO = /\.(mp4|mkv|avi|mov|webm|ts|m4v)$/i;
const AUDIO = /\.(mp3|flac|wav|ogg|m4a|aac|opus)$/i;

/** Уменьшенные копии: в памяти окна только маленькие, не больше этого числа. */
const CACHE_LIMIT = 400;
const cache = new Map<string, string>();
/** Одновременно загружается и уменьшается не больше трёх картинок: большие фото тяжелы для телефона. */
let running = 0;
const queue: (() => void)[] = [];

async function inTurn<T>(work: () => Promise<T>): Promise<T> {
  if (running >= 3) await new Promise<void>((resolve) => queue.push(resolve));
  else running++;
  try {
    return await work();
  } finally {
    const next = queue.shift();
    if (next) next();
    else running--;
  }
}

async function shrink(blob: Blob, side: number): Promise<string> {
  const bitmap = await createImageBitmap(blob);
  const scale = Math.min(1, side / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  canvas.getContext('2d')!.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  const small = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp', 0.8));
  if (!small) throw new Error('no preview');
  return URL.createObjectURL(small);
}

/** Картинка грузится, только когда значок виден на экране. */
const Thumb: React.FC<{ place: ex.Place; version: string; side: number; fallback: React.ReactNode }> = ({ place, version, side, fallback }) => {
  const key = JSON.stringify([place.device, place.root, place.parts, version, side]);
  const [url, setUrl] = useState(() => cache.get(key) ?? '');
  const holder = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    const ready = cache.get(key);
    setUrl(ready ?? '');
    if (ready || !holder.current) return;
    let live = true;
    const abort = new AbortController();
    const observer = new IntersectionObserver((seen) => {
      if (!seen.some((s) => s.isIntersecting)) return;
      observer.disconnect();
      void inTurn(async () => {
        // Пока ждали очереди, папку могли закрыть.
        if (!live) return;
        const made = await shrink(await ex.fetchThumb(place, abort.signal), side);
        cache.set(key, made);
        if (cache.size > CACHE_LIMIT) {
          const [oldest, stale] = cache.entries().next().value!;
          cache.delete(oldest);
          URL.revokeObjectURL(stale);
        }
        if (live) setUrl(made);
      }).catch(() => {});
    });
    observer.observe(holder.current);
    return () => {
      live = false;
      abort.abort();
      observer.disconnect();
    };
    // `place`, версия и размер целиком описаны ключом.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  return (
    <span ref={holder} className="flex h-full w-full items-center justify-center">
      {url ? <img src={url} alt="" data-testid="explorer-thumb" className="max-h-full max-w-full object-contain" /> : fallback}
    </span>
  );
};
