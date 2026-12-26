import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  deviceDocUrl,
  fetchDeviceDocs,
  fetchDeviceDocsScanStatus,
  openDeviceDoc,
  revealDeviceDoc,
  setDeviceDocKind,
  startDeviceDocsScan,
  type DeviceDoc,
} from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { errorText } from '../lib/humanError';
import { ACCESS_EVENT, accessState, isPhone, openNativeFile, prepareScan, type AccessState } from '../lib/nativeAccess';
import { Icon } from './Icons';

const PAGE = 50;
let scannedThisSession = false;

function size(n: number): string {
  if (n >= 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

/** Книги или документы, найденные на этом устройстве: ищутся сами, выбирать файлы не нужно. */
export const DeviceDocsPanel: React.FC<{ lang: string; kind: 'book' | 'document' }> = ({ lang, kind }) => {
  const ru = lang === 'ru';
  const child = useDeviceRole().child;
  const [items, setItems] = useState<DeviceDoc[] | null>(null);
  const [scanning, setScanning] = useState(false);
  const [found, setFound] = useState(0);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [limits, setLimits] = useState<Record<string, number>>({});
  const [open_, setOpen] = useState<Record<string, boolean>>({});
  const [access, setAccess] = useState<AccessState | null>(accessState);
  const alive = useRef(true);
  const busy = useRef(false);
  const noAccess = isPhone() && !!access && !access.files;

  const load = useCallback(async () => {
    try {
      const data = await fetchDeviceDocs();
      if (alive.current) setItems(data.items);
      return data;
    } catch (e) {
      if (alive.current) setError(errorText(e, 'load'));
      return null;
    }
  }, []);

  const scan = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    scannedThisSession = true;
    setScanning(true);
    setError('');
    try {
      await startDeviceDocsScan();
      while (alive.current) {
        const st = await fetchDeviceDocsScanStatus();
        setFound(st.found);
        if (!st.running) {
          if (st.error) setError(ru ? 'Поиск не удался, попробуйте ещё раз.' : 'Search failed, try again.');
          break;
        }
        await new Promise((r) => window.setTimeout(r, 700));
      }
      await load();
    } catch (e) {
      if (alive.current) setError(errorText(e, 'scan'));
    } finally {
      busy.current = false;
      if (alive.current) setScanning(false);
    }
  }, [load, ru]);

  useEffect(() => {
    alive.current = true;
    const update = (e: Event) => {
      const next = (e as CustomEvent).detail as AccessState;
      setAccess(next);
      if (next?.files) void scan();
    };
    window.addEventListener(ACCESS_EVENT, update);
    return () => {
      alive.current = false;
      window.removeEventListener(ACCESS_EVENT, update);
    };
  }, [scan]);

  useEffect(() => {
    void load().then(() => {
      // Раз за запуск обновляем список сами; на телефоне — только когда доступ уже дан.
      const state = accessState();
      if (!scannedThisSession && !child && (!isPhone() || state?.files)) void scan();
    });
  }, [load, scan, child]);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (items || []).filter((i) => i.kind === kind && (!q || `${i.name} ${i.folder}`.toLowerCase().includes(q)));
  }, [items, query, kind]);

  // По папкам; когда файлов много, папки сначала свёрнуты.
  const folders = useMemo(() => {
    const map = new Map<string, DeviceDoc[]>();
    for (const d of shown) map.set(d.folder, [...(map.get(d.folder) || []), d]);
    return Array.from(map).sort(([a], [b]) => a.localeCompare(b));
  }, [shown]);
  const expandedByDefault = shown.length <= 60 || folders.length === 1 || !!query.trim();

  const open = (d: DeviceDoc) => {
    if (isPhone()) return openNativeFile(d.id);
    openDeviceDoc(d.id).catch((e) => setError(errorText(e, 'load')));
  };

  const title = kind === 'book'
    ? ru ? 'Книги на этом устройстве' : 'Books on this device'
    : ru ? 'Документы на этом устройстве' : 'Documents on this device';

  return (
    <div className="ms-card p-3 sm:p-4 space-y-3" data-testid={`device-docs-${kind}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold text-[var(--text-primary)]">
          {title} {items && <span className="text-[var(--text-muted)] font-normal">({shown.length})</span>}
        </h3>
        {!child && !noAccess && (
          <button type="button" className="ms-btn-secondary text-xs" disabled={scanning} onClick={() => void scan()}>
            <Icon name="sync" size={14} className={scanning ? 'animate-spin' : ''} />
            <span>
              {scanning
                ? `${ru ? 'Ищем' : 'Searching'}${found ? `: ${found}` : '…'}`
                : ru ? 'Искать снова' : 'Search again'}
            </span>
          </button>
        )}
      </div>

      {noAccess && (
        <div className="space-y-2" data-testid="files-access">
          <p className="text-xs text-[var(--text-secondary)]">
            {ru
              ? 'Чтобы документы и книги находились сами, Android требует «Доступ ко всем файлам». MultiStation только читает список и открывает файлы, никуда их не отправляет. Откроется системный экран — включите переключатель и вернитесь.'
              : 'To find documents and books automatically, Android requires "All files access". MultiStation only lists and opens files and sends them nowhere. Turn the switch on in the system screen and come back.'}
          </p>
          <button type="button" className="ms-btn-primary text-xs" onClick={() => void prepareScan('files')}>
            {ru ? 'Дать доступ и найти' : 'Allow and search'}
          </button>
        </div>
      )}

      {error && <p className="text-xs text-[var(--status-warn)]">{error}</p>}

      {items && items.some((i) => i.kind === kind) && (
        <input
          type="search"
          className="ms-input text-xs w-full"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
          }}
          placeholder={ru ? 'Поиск по названию и папке' : 'Search by name or folder'}
        />
      )}

      {items && shown.length === 0 && !scanning && !noAccess && (
        <p className="text-xs text-[var(--text-muted)]">
          {kind === 'book'
            ? ru ? 'Книги не найдены (epub, fb2, mobi, azw3, djvu, pdf).' : 'No books found (epub, fb2, mobi, azw3, djvu, pdf).'
            : ru ? 'Документы не найдены (pdf, Word, Excel, презентации, тексты).' : 'No documents found (pdf, Word, Excel, slides, text).'}
        </p>
      )}

      {folders.map(([folder, list]) => {
        const expanded = open_[folder] ?? expandedByDefault;
        const limit = limits[folder] ?? PAGE;
        return (
          <div key={folder} data-testid="docs-folder">
            <button
              type="button"
              aria-expanded={expanded}
              className="w-full flex items-center gap-2 py-1.5 text-left cursor-pointer"
              onClick={() => setOpen((prev) => ({ ...prev, [folder]: !expanded }))}
            >
              <Icon name={expanded ? 'chevron-down' : 'chevron-right'} size={14} />
              <Icon name="folder" size={14} className="text-[var(--accent)]" />
              <span className="text-xs font-semibold text-[var(--text-primary)] break-all">{folder || (ru ? 'Без папки' : 'No folder')}</span>
              <span className="text-[11px] text-[var(--text-muted)]">{list.length}</span>
            </button>
            {expanded && (
              <ul className="divide-y divide-[var(--border-hairline)] pl-5">
                {list.slice(0, limit).map((d) => (
                <li key={d.id} className="py-2 flex flex-wrap items-center gap-2">
                  <button type="button" className="flex-1 min-w-[12rem] text-left cursor-pointer" onClick={() => open(d)}>
                    <span className="block text-sm text-[var(--text-primary)] break-all">{d.name}</span>
                    <span className="block text-[11px] text-[var(--text-muted)]">
                      {d.ext.toUpperCase()} · {size(d.size)}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="ms-btn-secondary text-[11px]"
                    onClick={() =>
                      setDeviceDocKind(d.id, kind === 'book' ? 'document' : 'book')
                        .then(load)
                        .catch((e) => setError(errorText(e, 'save')))
                    }
                  >
                    {kind === 'book' ? (ru ? 'В документы' : 'To documents') : ru ? 'В книги' : 'To books'}
                  </button>
                  {!isPhone() && (
                    <>
                      <button type="button" className="ms-btn-secondary text-[11px]" onClick={() => revealDeviceDoc(d.id).catch((e) => setError(errorText(e, 'load')))}>
                        {ru ? 'Папка' : 'Folder'}
                      </button>
                      <a className="ms-btn-secondary text-[11px]" href={deviceDocUrl(d.id)} download={d.name} aria-label={ru ? 'Скачать' : 'Download'}>
                        <Icon name="download" size={13} />
                      </a>
                    </>
                  )}
                </li>
                ))}
              </ul>
            )}
            {expanded && list.length > limit && (
              <button type="button" className="ms-btn-secondary text-xs w-full" onClick={() => setLimits((prev) => ({ ...prev, [folder]: limit + PAGE }))}>
                {ru ? `Показать ещё (${list.length - limit})` : `Show more (${list.length - limit})`}
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
};
