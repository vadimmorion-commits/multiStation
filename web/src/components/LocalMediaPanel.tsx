import React, { useCallback, useEffect, useState } from 'react';
import {
  LocalMediaItem,
  LocalMediaScanStatus,
  cancelLocalMediaScan,
  cleanupLocalMedia,
  deleteLocalMedia,
  fetchLocalMedia,
  fetchLocalMediaScanStatus,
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

export function LocalMediaPanel({ kind, lang }: LocalMediaPanelProps) {
  const ru = lang === 'ru';
  const [items, setItems] = useState<LocalMediaItem[]>([]);
  const [scan, setScan] = useState<LocalMediaScanStatus | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const [message, setMessage] = useState('');
  const [playing, setPlaying] = useState<LocalMediaItem | null>(null);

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

  const shown = items.filter((i) => i.kind === kind);

  return (
    <div className="ms-card p-4 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-sm font-medium text-[var(--text-primary)]">
          {kind === 'video'
            ? ru ? 'Видео с этого компьютера' : 'Video on this computer'
            : ru ? 'Музыка с этого компьютера' : 'Music on this computer'}
          <span className="ml-2 text-xs text-[var(--text-muted)]">{shown.length}</span>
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

      {shown.length > 0 && (
        <ul className="divide-y divide-[var(--border)] max-h-72 overflow-y-auto">
          {shown.map((item) => (
            <li key={item.id} className="flex items-center gap-2 py-1.5">
              <button
                type="button"
                onClick={() => setPlaying(item)}
                className="flex-1 min-w-0 text-left text-sm text-[var(--text-primary)] hover:underline truncate"
                title={item.title}
              >
                {item.title}
              </button>
              <span className="shrink-0 text-[11px] text-[var(--text-muted)]">{formatSize(item.size)}</span>
              <a
                href={item.download_url}
                className="shrink-0 text-[11px] text-[var(--text-secondary)] hover:underline"
                download
              >
                {ru ? 'Скачать' : 'Download'}
              </a>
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
    </div>
  );
}
