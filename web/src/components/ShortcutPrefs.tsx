import React, { useEffect, useMemo, useState } from 'react';
import { emptyPhoneTrash, setTrashDays, trashInfo } from '../lib/phoneTrash';
import { buildFolderTreeKey } from './FolderTreePanel';
import {
  iconBridge,
  loadShortcutFolders,
  readShortcutIcons,
  saveShortcutFolder,
  ShortcutSection,
} from '../lib/shortcutFolders';

type Item = { folder: string; fullPath?: string };

/** Настройки ярлыков «Фото» и «Видео»: папка открытия и отдельный значок на телефоне. Только для взрослого. */
export function ShortcutPrefs({ ru, photos, videos }: { ru: boolean; photos: Item[]; videos: Item[] }) {
  const [folders, setFolders] = useState(loadShortcutFolders);
  const [icons, setIcons] = useState(readShortcutIcons);
  const [bin, setBin] = useState(trashInfo);
  useEffect(() => {
    // Перечитать после ответа системного окна.
    const refresh = () => setBin(trashInfo());
    window.addEventListener('dpp:trash', refresh);
    return () => window.removeEventListener('dpp:trash', refresh);
  }, []);
  const list = (items: Item[]) =>
    Array.from(new Set(items.map((i) => buildFolderTreeKey(i.folder, i.fullPath)).filter(Boolean))).sort((a, b) =>
      a.localeCompare(b),
    );
  // Проход по спискам — только пока открыты настройки и только когда списки меняются.
  const photoFolders = useMemo(() => list(photos), [photos]);
  const videoFolders = useMemo(() => list(videos), [videos]);

  const rows: { id: ShortcutSection; name: string; options: string[] }[] = [
    { id: 'photos', name: ru ? 'Фото' : 'Photos', options: photoFolders },
    { id: 'videos', name: ru ? 'Видео' : 'Videos', options: videoFolders },
  ];

  return (
    <div className="md:col-span-2 space-y-2 pt-3 border-t border-[var(--border-hairline)]" data-testid="shortcut-prefs">
      <div className="text-xs font-medium text-[var(--text-secondary)]">
        {ru ? 'Ярлыки «Фото» и «Видео»' : '“Photos” and “Videos” shortcuts'}
      </div>
      {rows.map((r) => {
        const chosen = folders[r.id] || '';
        return (
          <div key={r.id} className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-secondary)]">
            <label className="flex items-center gap-2 min-w-0 grow">
              <span className="shrink-0">{ru ? `${r.name}: открывать папку` : `${r.name}: open folder`}</span>
              <select
                data-testid={`shortcut-folder-${r.id}`}
                value={chosen}
                onChange={(e) => setFolders(saveShortcutFolder(r.id, e.target.value))}
                className="ms-select text-xs min-w-0 grow"
              >
                <option value="">{ru ? 'Все' : 'All'}</option>
                {chosen && !r.options.includes(chosen) && <option value={chosen}>{chosen}</option>}
                {r.options.map((o) => (
                  <option key={o} value={o}>
                    {o.length > 48 ? `…${o.slice(-47)}` : o}
                  </option>
                ))}
              </select>
            </label>
            {icons && (
              <label className="flex items-center gap-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  data-testid={`shortcut-icon-${r.id}`}
                  checked={icons[r.id]}
                  onChange={(e) => {
                    iconBridge()?.setShortcutIcon?.(r.id, e.target.checked);
                    setIcons({ ...icons, [r.id]: e.target.checked });
                  }}
                  className="accent-[var(--accent)]"
                />
                <span>{ru ? 'отдельный значок на телефоне' : 'separate icon on the phone'}</span>
              </label>
            )}
          </div>
        );
      })}
      {bin?.supported && (
        <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-secondary)]" data-testid="phone-trash">
          <label className="flex items-center gap-2">
            <span>{ru ? 'Корзина телефона: хранить' : 'Phone trash: keep for'}</span>
            <select
              data-testid="trash-days"
              value={bin.days}
              onChange={(e) => {
                const days = Number(e.target.value);
                setTrashDays(days);
                setBin({ ...bin, days });
              }}
              className="ms-select text-xs"
            >
              {[1, 7, 30].map((d) => (
                <option key={d} value={d}>
                  {ru ? (d === 1 ? '1 день' : `${d} дней`) : `${d} day(s)`}
                </option>
              ))}
            </select>
          </label>
          <button type="button" className="ms-btn-secondary text-xs" disabled={!bin.count} onClick={emptyPhoneTrash}>
            {ru ? `Очистить сейчас (${bin.count})` : `Empty now (${bin.count})`}
          </button>
          <span className="basis-full text-[var(--text-muted)]">
            {ru
              ? 'Касается только того, что убрано здесь. Удаление насовсем телефон каждый раз спрашивает при открытии программы.'
              : 'Only items trashed here. The phone asks before every permanent removal, when the app is opened.'}
          </span>
        </div>
      )}
    </div>
  );
}
