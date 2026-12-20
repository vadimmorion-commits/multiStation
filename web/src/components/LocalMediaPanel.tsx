import React, { useCallback, useEffect, useMemo, useState } from 'react';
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
  trashLocalMedia,
} from '../api';
import { Icon } from './Icons';
import { VideoThumb } from './VideoThumb';
import { FolderNode, buildFlat, buildTree, collectIds } from './MediaFolders';
import { MediaShareDialog } from './MediaShareDialog';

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
type GroupMode = 'none' | 'flat' | 'tree';
const PAGE = 120;
const GROUP_PAGE = 100;
const TILE_MIN: Record<Exclude<ViewMode, 'list'>, number> = { small: 110, medium: 180, large: 280 };

function MediaTile({ item, mode, selected, onToggle, onPlay, onReveal, onRemove, ru }: {
  item: LocalMediaItem;
  mode: Exclude<ViewMode, 'list'>;
  selected: boolean;
  onToggle: () => void;
  onPlay: () => void;
  onReveal: () => void;
  onRemove: () => void;
  ru: boolean;
}) {
  const h = mode === 'small' ? 'h-20' : mode === 'medium' ? 'h-32' : 'h-48';
  return (
    <div className={`relative rounded-lg border overflow-hidden bg-[var(--bg-elevated)] flex flex-col ${selected ? 'border-[var(--accent)]' : 'border-[var(--border)]'}`} data-testid="media-tile">
      <input type="checkbox" checked={selected} onChange={onToggle} aria-label={`select ${item.title}`} className="absolute top-1 left-1 z-10 w-4 h-4" />
      <button type="button" onClick={onPlay} className={`relative w-full ${h} bg-black/40 flex items-center justify-center`} title={item.title}>
        {item.kind === 'video' ? (
          // Кадр берётся из самого файла лениво и по очереди: отдельных обложек на диске нет.
          <VideoThumb id={item.id} src={item.stream_url} />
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
  const [group, setGroup] = useState<GroupMode>(() => (localStorage.getItem('dpp_media_group') as GroupMode) || 'none');
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(PAGE);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [groupLimit, setGroupLimit] = useState<Record<string, number>>({});
  const [confirmTrash, setConfirmTrash] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  const changeMode = (m: ViewMode) => {
    setMode(m);
    localStorage.setItem('dpp_media_view', m);
  };
  const changeGroup = (g: GroupMode) => {
    setGroup(g);
    localStorage.setItem('dpp_media_group', g);
    setOpen(new Set());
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
    setSelected((s) => {
      const n = new Set(s);
      n.delete(id);
      return n;
    });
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
  const all = useMemo(() => items.filter((i) => i.kind === kind), [items, kind]);
  const matched = useMemo(
    () => (q ? all.filter((i) => i.title.toLowerCase().includes(q) || (i.folder || '').toLowerCase().includes(q)) : all),
    [all, q],
  );
  const byId = useMemo(() => new Map(all.map((i) => [i.id, i])), [all]);
  const selectedItems = useMemo(
    () => [...selected].map((id) => byId.get(id)).filter(Boolean) as LocalMediaItem[],
    [selected, byId],
  );
  // Плитки с кадрами видео тяжелее списка: порция меньше.
  const pageSize = mode === 'list' ? PAGE : 48;
  const shown = matched.slice(0, Math.max(limit, pageSize));
  const reveal = (id: string) => revealLocalMedia(id).catch((err: any) => setMessage(String(err?.message || err)));
  const nodes = useMemo(
    () => (group === 'flat' ? buildFlat(matched) : group === 'tree' ? buildTree(matched) : []),
    [group, matched],
  );

  const toggle = (id: string) =>
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const setMany = (ids: string[], on: boolean) =>
    setSelected((s) => {
      const n = new Set(s);
      ids.forEach((id) => (on ? n.add(id) : n.delete(id)));
      return n;
    });
  const toggleOpen = (key: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });
  // При поиске и при единственной папке группы раскрыты сами.
  const isOpen = (key: string) => open.has(key) || !!q || (group === 'flat' && nodes.length === 1);

  const doTrash = async () => {
    setBusy(true);
    setMessage('');
    try {
      const r = await trashLocalMedia([...selected]);
      const failed = r.results.filter((x) => x.status !== 'trashed').length;
      if (playing && r.results.some((x) => x.id === playing.id && x.status === 'trashed')) setPlaying(null);
      setSelected(new Set());
      setConfirmTrash(false);
      load();
      setMessage(
        ru
          ? `В корзину перемещено: ${r.trashed}${failed ? `, не удалось: ${failed}` : ''}`
          : `Moved to the Recycle Bin: ${r.trashed}${failed ? `, failed: ${failed}` : ''}`,
      );
    } catch (err: any) {
      setMessage(String(err?.message || err));
      setConfirmTrash(false);
    } finally {
      setBusy(false);
    }
  };

  const renderItem = (item: LocalMediaItem) => (
    <li key={item.id} className="flex items-center gap-2 py-1.5" data-testid="media-row">
      <input type="checkbox" checked={selected.has(item.id)} onChange={() => toggle(item.id)} aria-label={`select ${item.title}`} className="shrink-0 w-4 h-4" />
      <div className="flex-1 min-w-0">
        <button
          type="button"
          onClick={() => setPlaying(item)}
          className="block w-full text-left text-sm text-[var(--text-primary)] hover:underline truncate"
          title={item.title}
        >
          {item.title}
        </button>
        {group === 'none' && item.folder && (
          <div className="text-[11px] text-[var(--text-muted)] truncate" title={item.folder} data-testid="media-folder">{item.folder}</div>
        )}
      </div>
      <span className="shrink-0 text-[11px] text-[var(--text-muted)]">{formatSize(item.size)}</span>
      {item.folder && (
        <button type="button" onClick={() => reveal(item.id)} className="shrink-0 text-[11px] text-[var(--text-secondary)] hover:underline">
          {ru ? 'Показать в папке' : 'Show in folder'}
        </button>
      )}
      <button type="button" onClick={() => handleRemove(item.id)} className="shrink-0 text-[11px] text-[var(--text-muted)] hover:underline">
        {ru ? 'Убрать' : 'Remove'}
      </button>
    </li>
  );

  const renderTiles = (list: LocalMediaItem[]) =>
    list.map((item) => (
      <MediaTile
        key={item.id}
        item={item}
        mode={mode as Exclude<ViewMode, 'list'>}
        ru={ru}
        selected={selected.has(item.id)}
        onToggle={() => toggle(item.id)}
        onPlay={() => setPlaying(item)}
        onReveal={() => reveal(item.id)}
        onRemove={() => handleRemove(item.id)}
      />
    ));

  const renderItems = (list: LocalMediaItem[], key: string) => {
    const lim = groupLimit[key] || GROUP_PAGE;
    const part = list.slice(0, lim);
    return (
      <div>
        {mode === 'list' ? (
          <ul className="divide-y divide-[var(--border)]">{part.map(renderItem)}</ul>
        ) : (
          <div className="grid gap-2" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${TILE_MIN[mode]}px, 1fr))` }}>
            {renderTiles(part)}
          </div>
        )}
        {list.length > lim && (
          <button type="button" className="ms-btn-secondary text-xs mt-2" onClick={() => setGroupLimit((g) => ({ ...g, [key]: lim + GROUP_PAGE }))}>
            {ru ? `Показать ещё (${list.length - lim})` : `Show more (${list.length - lim})`}
          </button>
        )}
      </div>
    );
  };

  const renderNode = (n: FolderNode, depth: number): React.ReactNode => {
    const ids = collectIds(n);
    const allSel = ids.length > 0 && ids.every((id) => selected.has(id));
    const someSel = !allSel && ids.some((id) => selected.has(id));
    const expanded = isOpen(n.key);
    const title = n.label || (ru ? '(без папки)' : '(no folder)');
    return (
      <div key={`${group}:${n.key}`} data-testid="media-group" style={{ marginLeft: group === 'tree' ? depth * 14 : 0 }}>
        <div className="flex items-center gap-2 py-1 border-b border-[var(--border)]">
          <input
            type="checkbox"
            checked={allSel}
            ref={(el) => {
              if (el) el.indeterminate = someSel;
            }}
            onChange={() => setMany(ids, !allSel)}
            aria-label={`select folder ${title}`}
            className="shrink-0 w-4 h-4"
          />
          <button
            type="button"
            onClick={() => toggleOpen(n.key)}
            className="flex-1 min-w-0 flex items-center gap-1 text-left text-xs font-medium text-[var(--text-primary)]"
            aria-expanded={expanded}
          >
            <Icon name={expanded ? 'chevron-down' : 'chevron-right'} size={14} />
            <Icon name="folder" size={14} />
            <span className="truncate" title={n.key}>{title}</span>
            <span className="text-[var(--text-muted)] font-normal">({n.total})</span>
          </button>
        </div>
        {expanded && (
          <div className="pl-2 pt-1">
            {n.items.length > 0 && renderItems(n.items, n.key)}
            {n.children.map((c) => renderNode(c, depth + 1))}
          </div>
        )}
      </div>
    );
  };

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
      {message && <div className="text-xs text-[var(--text-muted)]" data-testid="media-message">{message}</div>}

      {playing && (
        <div className="space-y-2" data-testid="media-player">
          <div className="flex items-center justify-between gap-2">
            <div className="text-xs truncate text-[var(--text-secondary)]" title={playing.title}>{playing.title}</div>
            {/* Закрытие убирает элемент из страницы: воспроизведение останавливается и поток закрывается. */}
            <button type="button" onClick={() => setPlaying(null)} className="ms-btn-secondary text-xs shrink-0" aria-label="close-player">
              <Icon name="x" size={14} />
              <span>{ru ? 'Закрыть' : 'Close'}</span>
            </button>
          </div>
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
        <div className="flex items-center gap-1" role="group" aria-label="group-mode">
          {([['none', ru ? 'Без групп' : 'No groups'], ['flat', ru ? 'По папкам' : 'By folder'], ['tree', ru ? 'Дерево папок' : 'Folder tree']] as [GroupMode, string][]).map(([g, label]) => (
            <button key={g} type="button" onClick={() => changeGroup(g)} aria-pressed={group === g} className={`${group === g ? 'ms-btn-primary' : 'ms-btn-secondary'} text-[11px]`}>
              {label}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-1" role="group" aria-label="view-mode">
          {([['list', ru ? 'Список' : 'List'], ['small', ru ? 'Мелкие' : 'Small'], ['medium', ru ? 'Средние' : 'Medium'], ['large', ru ? 'Крупные' : 'Large']] as [ViewMode, string][]).map(([m, label]) => (
            <button key={m} type="button" onClick={() => changeMode(m)} aria-pressed={mode === m} className={`${mode === m ? 'ms-btn-primary' : 'ms-btn-secondary'} text-[11px]`}>
              {label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2 text-xs" data-testid="media-selection">
        <button type="button" className="ms-btn-secondary text-[11px]" onClick={() => setMany(matched.map((i) => i.id), true)} disabled={matched.length === 0}>
          {ru ? `Выбрать все (${matched.length})` : `Select all (${matched.length})`}
        </button>
        {selected.size > 0 && (
          <>
            <span className="text-[var(--text-primary)]" data-testid="media-selected-count">{ru ? `Выбрано: ${selected.size}` : `Selected: ${selected.size}`}</span>
            <button type="button" className="ms-btn-secondary text-[11px]" onClick={() => setSelected(new Set())}>{ru ? 'Снять выбор' : 'Clear'}</button>
            <button type="button" className="ms-btn-secondary text-[11px]" onClick={() => setShareOpen(true)}>{ru ? 'Поделиться' : 'Share'}</button>
            <button type="button" className="ms-btn-primary text-[11px]" onClick={() => setConfirmTrash(true)}>{ru ? 'В корзину' : 'Move to Recycle Bin'}</button>
          </>
        )}
      </div>

      {confirmTrash && (
        <div className="p-3 rounded-lg border border-[var(--accent)] bg-[var(--bg-elevated)] space-y-2" role="alertdialog" data-testid="trash-confirm">
          <div className="text-xs text-[var(--text-primary)]">
            {ru
              ? `Переместить в корзину файлов: ${selected.size}? Они исчезнут с диска (их можно вернуть из корзины Windows).`
              : `Move ${selected.size} file(s) to the Recycle Bin? They disappear from the disk (restorable from the Recycle Bin).`}
          </div>
          <ul className="text-[11px] text-[var(--text-secondary)] max-h-24 overflow-y-auto">
            {selectedItems.slice(0, 8).map((i) => (
              <li key={i.id} className="truncate">{i.folder ? `${i.folder}\\` : ''}{i.title}</li>
            ))}
            {selectedItems.length > 8 && <li>{ru ? `… и ещё ${selectedItems.length - 8}` : `… and ${selectedItems.length - 8} more`}</li>}
          </ul>
          <div className="flex gap-2">
            <button type="button" className="ms-btn-primary text-xs" onClick={doTrash} disabled={busy}>{ru ? 'Да, в корзину' : 'Yes, move'}</button>
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => setConfirmTrash(false)} disabled={busy}>{ru ? 'Отмена' : 'Cancel'}</button>
          </div>
        </div>
      )}

      {shareOpen && (
        <MediaShareDialog
          ru={ru}
          files={selectedItems}
          onClose={() => setShareOpen(false)}
          onDone={(text) => {
            setShareOpen(false);
            setMessage(text);
          }}
        />
      )}

      {group === 'none' && shown.length > 0 && mode === 'list' && (
        <ul className="divide-y divide-[var(--border)] max-h-[32rem] overflow-y-auto">{shown.map(renderItem)}</ul>
      )}

      {group === 'none' && shown.length > 0 && mode !== 'list' && (
        <div className="grid gap-2 max-h-[40rem] overflow-y-auto" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${TILE_MIN[mode]}px, 1fr))` }}>
          {renderTiles(shown)}
        </div>
      )}

      {group !== 'none' && (
        <div className="max-h-[40rem] overflow-y-auto space-y-1" data-testid="media-groups">
          {nodes.map((n) => renderNode(n, 0))}
        </div>
      )}

      {group === 'none' && matched.length > shown.length && (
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
