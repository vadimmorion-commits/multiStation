import React, { useCallback, useEffect, useState } from 'react';
import {
  LocalMediaItem,
  LocalMediaScanStatus,
  cancelLocalMediaScan,
  cleanupLocalMedia,
  deleteLocalMedia,
  fetchLocalMedia,
  fetchLocalMediaScanStatus,
  revealLocalMedia,
  scanLocalMedia,
} from '../api';
import { Icon } from './Icons';

interface LocalMediaPanelProps {
  kind: 'video' | 'audio';
  lang: string;
}

function formatSize(bytes: number): string {
  const units = ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'];
  let v = bytes || 0;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u += 1;
  }
  return `${v.toFixed(u === 0 ? 0 : 1)} ${units[u]}`;
}

type ViewMode = 'list' | 'small' | 'medium' | 'large';
const PAGE = 120;
const TILE_MIN: Record<Exclude<ViewMode, 'list'>, number> = { small: 110, medium: 180, large: 280 };

function MediaTile({ item, mode, onPlay, onReveal, onRemove, ru }: {
  item: LocalMediaItem;
  mode: Exclude<ViewMode, 'list'>;
  onPlay: () => void;
  onReveal: () => void;
  onRemove: () => void;
  ru: boolean;
}) {
  const h = mode === 'small' ? 'h-20' : mode === 'medium' ? 'h-32' : 'h-48';
  return (
    <div className="rounded-lg border border-[var(--border)] overflow-hidden bg-[var(--bg-elevated)] flex flex-col" data-testid="media-tile">
      <button type="button" onClick={onPlay} className={`relative w-full ${h} bg-black/40 flex items-center justify-center`} title={item.title}>
        {item.kind === 'video' ? (
          // Первый кадр берётся из самого файла браузером: отдельных обложек на диске нет.
          <video src={`${item.stream_url}#t=1`} preload="metadata" muted className="w-full h-full object-cover" />
        ) : (
          <Icon name="music" size={mode === 'small' ? 28 : mode === 'medium' ? 40 : 56} />
        )}
        <span className="absolute inset-0 flex items-center justify-center opacity-0 hover:opacity-100 bg-black/30 transition-opacity">
          <Icon name="play" size={28} />
        </span>
      </button>
      <div className="p-1.5 space-y-0.5">
        <div className="text-[11px] text-[var(--text-primary)] truncate" title={item.title}>{item.title}</div>
        {mode !== 'small' && (
          <div className="flex items-center gap-2 text-[10px] text-[var(--text-muted)]">
            <span>{formatSize(item.size)}</span>
            {item.folder && <button type="button" onClick={onReveal} className="hover:underline truncate" title={item.folder}>{ru ? 'В папке' : 'Show'}</button>}
            <button type="button" onClick={onRemove} className="hover:underline">{ru ? 'Убрать' : 'Remove'}</button>
          </div>
        )}
      </div>
    </div>
  );
}

export function LocalMediaPanel({ kind, lang }: LocalMediaPanelProps) {
  const ru = lang === 'ru';
  const [items, setItems] = useState<LocalMediaItem[]>([]);
  const [scan, setScan] = useState<LocalMediaScanStatus | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const [message, setMessage] = useState('');
  const [playing, setPlaying] = useState<LocalMediaItem | null>(null);
  const [mode, setMode] = useState<ViewMode>(() => (localStorage.getItem('dpp_media_view') as ViewMode) || 'list');
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(PAGE);

  const changeMode = (m: ViewMode) => {
    setMode(m);
    localStorage.setItem('dpp_media_view', m);
  };

  const load = useCallback(() => {
    fetchLocalMedia()
      .then(setItems)
      .catch(() => {});
  }, []);

  useEffect(() => {
    load();
    fetchLocalMediaScanStatus()
      .then(setScan)
      .catch(() => {});
  }, [load]);

  const scanning = !!scan?.running;

  useEffect(() => {
    if (!scanning) return;
    const timer = setInterval(async () => {
      try {
        const s = await fetchLocalMediaScanStatus();
        setScan(s);
        if (!s.running) load();
      } catch {
        // следующий опрос повторит запрос
      }
    }, 1000);
    return () => clearInterval(timer);
  }, [scanning, load]);

  const handleScan = async () => {
    setMessage('');
    try {
      await scanLocalMedia();
      setScan(await fetchLocalMediaScanStatus());
    } catch (err: any) {
      setMessage(String(err?.message || err));
    }
  };

  const handleCancel = async () => {
    try {
      setScan(await cancelLocalMediaScan());
    } catch (err: any) {
      setMessage(String(err?.message || err));
    }
  };

  const handleCleanup = async () => {
    setCleaning(true);
    setMessage('');
    try {
      const r = await cleanupLocalMedia();
      load();
      setMessage(
        ru
          ? `Проверено ${r.checked}, удалено недоступных записей: ${r.removed}`
          : `Checked ${r.checked}, removed missing entries: ${r.removed}`,
      );
    } catch (err: any) {
      setMessage(String(err?.message || err));
    } finally {
      setCleaning(false);
    }
  };

  const handleRemove = async (id: string) => {
    try {
      await deleteLocalMedia(id);
    } catch {
      // запись уже удалена
    }
    if (playing?.id === id) setPlaying(null);
    load();
  };

  let scanNote = '';
  if (scan && scan.phase === 'scanning') {
    scanNote = ru ? `Поиск файлов: найдено ${scan.found}…` : `Searching files: found ${scan.found}…`;
  } else if (scan && scan.phase === 'indexing') {
    scanNote = ru
      ? `Индексация ${scan.indexed} из ${scan.total}…`
      : `Indexing ${scan.indexed} of ${scan.total}…`;
  } else if (scan && (scan.phase === 'done' || scan.phase === 'cancelled')) {
    const base = ru
      ? `${scan.cancelled ? 'Скан отменён' : 'Скан завершён'}: найдено ${scan.found}, обработано ${scan.indexed}, всего в библиотеке ${scan.in_library}`
      : `${scan.cancelled ? 'Scan cancelled' : 'Scan finished'}: found ${scan.found}, processed ${scan.indexed}, total in library ${scan.in_library}`;
    const truncated = scan.truncated
      ? ru
        ? ' — скан остановлен по лимиту, найдены не все файлы'
        : ' — scan stopped at the limit, not all files were found'
      : '';
    scanNote = base + truncated;
  } else if (scan && scan.phase === 'error' && scan.error) {
    scanNote = scan.error;
  }

  const q = query.trim().toLowerCase();
  const all = items.filter((i) => i.kind === kind);
  const matched = q ? all.filter((i) => i.title.toLowerCase().includes(q) || (i.folder || '').toLowerCase().includes(q)) : all;
  // Плитки с кадрами видео тяжелее списка: порция меньше.
  const pageSize = mode === 'list' ? PAGE : 48;
  const shown = matched.slice(0, Math.max(limit, pageSize));
  const reveal = (id: string) => revealLocalMedia(id).catch((err: any) => setMessage(String(err?.message || err)));

  return (
    <div className="ms-card p-4 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-sm font-medium text-[var(--text-primary)]">
          {kind === 'video'
            ? ru ? 'Видео с этого компьютера' : 'Video on this computer'
            : ru ? 'Музыка с этого компьютера' : 'Music on this computer'}
          <span className="ml-2 text-xs text-[var(--text-muted)]">{all.length}</span>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button type="button" onClick={handleScan} disabled={scanning} className="ms-btn-secondary text-xs">
            <Icon name="folder" size={15} />
            <span>
              {scanning
                ? ru ? 'Сканирование…' : 'Scanning…'
                : ru ? 'Сканировать весь ПК' : 'Scan whole PC'}
            </span>
          </button>
          {scanning && (
            <button type="button" onClick={handleCancel} disabled={scan?.cancelling} className="ms-btn-secondary text-xs">
              {ru ? 'Отменить' : 'Cancel'}
            </button>
          )}
          <button type="button" onClick={handleCleanup} disabled={cleaning || scanning} className="ms-btn-secondary text-xs">
            {ru ? 'Очистить недоступные' : 'Clean up missing'}
          </button>
        </div>
      </div>
      {scanNote && <div className="text-xs text-[var(--text-muted)]">{scanNote}</div>}
      {message && <div className="text-xs text-[var(--text-muted)]">{message}</div>}

      {playing && (
        <div className="space-y-2">
          <div className="text-xs truncate text-[var(--text-secondary)]" title={playing.title}>{playing.title}</div>
          {playing.kind === 'video' ? (
            <video key={playing.id} src={playing.stream_url} controls autoPlay className="w-full rounded-lg max-h-80 bg-black" />
          ) : (
            <audio key={playing.id} src={playing.stream_url} controls autoPlay className="w-full" />
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <input
          value={query}
          onChange={(e) => { setQuery(e.target.value); setLimit(PAGE); }}
          placeholder={ru ? 'Поиск по названию и папке' : 'Search by name or folder'}
          aria-label="media-search"
          className="ms-input text-xs flex-1 min-w-[10rem]"
        />
        <div className="flex items-center gap-1" role="group" aria-label="view-mode">
          {([['list', ru ? 'Список' : 'List'], ['small', ru ? 'Мелкие' : 'Small'], ['medium', ru ? 'Средние' : 'Medium'], ['large', ru ? 'Крупные' : 'Large']] as [ViewMode, string][]).map(([m, label]) => (
            <button
              key={m}
              type="button"
              onClick={() => changeMode(m)}
              aria-pressed={mode === m}
              className={`${mode === m ? 'ms-btn-primary' : 'ms-btn-secondary'} text-[11px]`}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {shown.length > 0 && mode === 'list' && (
        <ul className="divide-y divide-[var(--border)] max-h-[32rem] overflow-y-auto">
          {shown.map((item) => (
            <li key={item.id} className="flex items-center gap-2 py-1.5" data-testid="media-row">
              <div className="flex-1 min-w-0">
                <button
                  type="button"
                  onClick={() => setPlaying(item)}
                  className="block w-full text-left text-sm text-[var(--text-primary)] hover:underline truncate"
                  title={item.title}
                >
                  {item.title}
                </button>
                {item.folder && (
                  <div className="text-[11px] text-[var(--text-muted)] truncate" title={item.folder} data-testid="media-folder">{item.folder}</div>
                )}
              </div>
              <span className="shrink-0 text-[11px] text-[var(--text-muted)]">{formatSize(item.size)}</span>
              {item.folder && (
                <button type="button" onClick={() => reveal(item.id)} className="shrink-0 text-[11px] text-[var(--text-secondary)] hover:underline">
                  {ru ? 'Показать в папке' : 'Show in folder'}
                </button>
              )}
              <button
                type="button"
                onClick={() => handleRemove(item.id)}
                className="shrink-0 text-[11px] text-[var(--text-muted)] hover:underline"
              >
                {ru ? 'Убрать' : 'Remove'}
              </button>
            </li>
          ))}
        </ul>
      )}

      {shown.length > 0 && mode !== 'list' && (
        <div
          className="grid gap-2 max-h-[40rem] overflow-y-auto"
          style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${TILE_MIN[mode]}px, 1fr))` }}
        >
          {shown.map((item) => (
            <MediaTile
              key={item.id}
              item={item}
              mode={mode}
              ru={ru}
              onPlay={() => setPlaying(item)}
              onReveal={() => reveal(item.id)}
              onRemove={() => handleRemove(item.id)}
            />
          ))}
        </div>
      )}

      {matched.length > shown.length && (
        <button type="button" className="ms-btn-secondary text-xs" onClick={() => setLimit(shown.length + pageSize)}>
          {ru ? `Показать ещё (${matched.length - shown.length})` : `Show more (${matched.length - shown.length})`}
        </button>
      )}
      {q && matched.length === 0 && (
        <div className="text-xs text-[var(--text-muted)]">{ru ? 'Ничего не найдено' : 'Nothing found'}</div>
      )}
    </div>
  );
}
