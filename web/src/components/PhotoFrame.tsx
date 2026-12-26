import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PhotoItem } from '../types';
import { Icon } from './Icons';

type FrameEffect = 'fade' | 'zoom' | 'slide' | 'kenburns';

interface PhotoFrameProps {
  lang: string;
  /** Вся фотобиблиотека: фоторамка своих папок и поиска не имеет. */
  photos: PhotoItem[];
  /** Отмеченные в «Медиа» фото (или показанные сейчас); пусто — все. */
  initialIds: string[];
  onClose: () => void;
}

const STORAGE_KEY = 'multistation_photoframe_v1';

interface FrameSettings {
  intervalSec: number;
  effect: FrameEffect;
  shuffle: boolean;
}

function loadSettings(): FrameSettings {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}');
    return {
      intervalSec: Math.max(2, Number(raw.intervalSec) || 8),
      effect: ['fade', 'zoom', 'slide', 'kenburns'].includes(raw.effect) ? raw.effect : 'kenburns',
      shuffle: raw.shuffle !== false,
    };
  } catch {
    return { intervalSec: 8, effect: 'kenburns', shuffle: true };
  }
}

export const PhotoFrame: React.FC<PhotoFrameProps> = ({ lang, photos: library, initialIds, onClose }) => {
  const ru = lang === 'ru';
  const [settings, setSettings] = useState<FrameSettings>(loadSettings);
  const [source, setSource] = useState(initialIds.length ? 'chosen' : 'all');
  const [order, setOrder] = useState<number[]>([]);
  const [pos, setPos] = useState(0);
  const [showSettings, setShowSettings] = useState(false);
  const idleTimer = useRef<number | null>(null);

  const folders = useMemo(
    () => Array.from(new Set(library.map((p) => p.folder).filter(Boolean))).sort((a, b) => a.localeCompare(b)),
    [library],
  );
  const photos = useMemo(() => {
    if (source === 'chosen') {
      const ids = new Set(initialIds);
      return library.filter((p) => ids.has(p.id));
    }
    if (source === 'all') return library.filter((p) => !p.isDocument);
    return library.filter((p) => p.folder === source.slice(2));
  }, [library, initialIds, source]);

  useEffect(() => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  }, [settings]);

  useEffect(() => {
    const total = photos.length;
    if (total === 0) return;
    const idx = Array.from({ length: total }, (_, i) => i);
    if (settings.shuffle) {
      for (let i = idx.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [idx[i], idx[j]] = [idx[j], idx[i]];
      }
    }
    setOrder(idx);
    setPos(0);
  }, [photos, settings.shuffle]);

  const next = useCallback(() => {
    setPos((p) => (order.length ? (p + 1) % order.length : 0));
  }, [order.length]);

  const prev = useCallback(() => {
    setPos((p) => (order.length ? (p - 1 + order.length) % order.length : 0));
  }, [order.length]);

  useEffect(() => {
    if (photos.length < 2) return;
    const t = window.setInterval(next, settings.intervalSec * 1000);
    return () => window.clearInterval(t);
  }, [photos.length, settings.intervalSec, next]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (showSettings) setShowSettings(false);
        else onClose();
      } else if (e.key === 'ArrowRight' || e.key === ' ') next();
      else if (e.key === 'ArrowLeft') prev();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [next, prev, onClose, showSettings]);

  const showControls = useCallback(() => {
    setShowSettings((s) => s || false);
    document.body.classList.add('pf-active');
    if (idleTimer.current) window.clearTimeout(idleTimer.current);
    idleTimer.current = window.setTimeout(() => {
      document.body.classList.remove('pf-active');
    }, 3000);
  }, []);

  useEffect(() => {
    document.body.classList.add('pf-active');
    showControls();
    return () => {
      document.body.classList.remove('pf-active');
      if (idleTimer.current) window.clearTimeout(idleTimer.current);
    };
  }, [showControls]);

  const current = useMemo(() => {
    if (!order.length) return null;
    return photos[order[pos % order.length]] || null;
  }, [order, pos, photos]);

  return (
    <div
      className="pf-root fixed inset-0 z-[100] bg-black select-none"
      onMouseMove={showControls}
      onTouchStart={showControls}
      onClick={showControls}
    >
      <style>{`
        .pf-img { position:absolute; inset:0; width:100%; height:100%; object-fit:contain; background:#000; }
        .pf-fade { animation: pfFade 1.2s ease both; }
        @keyframes pfFade { from { opacity:0 } to { opacity:1 } }
        .pf-zoom { animation: pfZoom 1.4s ease both; }
        @keyframes pfZoom { from { opacity:0; transform:scale(0.88) } to { opacity:1; transform:scale(1) } }
        .pf-slide { animation: pfSlide 1.1s cubic-bezier(.22,.8,.3,1) both; }
        @keyframes pfSlide { from { opacity:0; transform:translateX(6%) } to { opacity:1; transform:translateX(0) } }
        .pf-kenburns { animation: pfKen 18s ease-in-out both; }
        @keyframes pfKen { from { transform:scale(1) translate(0,0) } to { transform:scale(1.12) translate(-1.5%,1.5%) } }
        .pf-controls { transition: opacity .35s ease; }
        body:not(.pf-active) .pf-controls { opacity:0; pointer-events:none; cursor:none; }
      `}</style>

      {current ? (
        <img
          key={current.id + pos}
          src={current.src}
          alt={current.title}
          className={`pf-img pf-${settings.effect}`}
          draggable={false}
        />
      ) : (
        <div className="absolute inset-0 flex flex-col items-center justify-end sm:justify-center pb-6 sm:pb-0 gap-3 text-center px-6">
          <Icon name="photo" size={40} />
          <p className="text-white/80 text-base font-medium">
            {ru ? 'Фоторамка: фотографий пока нет' : 'Photo frame: no photos yet'}
          </p>
          <p className="text-white/50 text-xs max-w-md">
            {ru
              ? 'Фоторамка показывает фото из «Медиа». Найдите их там кнопкой «Сканировать».'
              : 'The frame shows photos from Media. Use Scan there to find them.'}
          </p>
        </div>
      )}

      <div className="pf-controls absolute inset-x-0 top-0 p-4 flex items-center justify-between gap-3 bg-gradient-to-b from-black/60 to-transparent">
        <div className="text-white/80 text-xs font-medium">
          {ru ? 'Фоторамка' : 'Photo frame'}
          {photos.length > 0 && (
            <span className="ml-2 text-white/50">
              {(pos % Math.max(1, order.length)) + 1} / {order.length}
            </span>
          )}
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowSettings((s) => !s)}
            className="px-3 py-1.5 rounded-lg bg-white/10 text-white text-xs hover:bg-white/20 cursor-pointer"
          >
            {ru ? 'Настройки' : 'Settings'}
          </button>
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded-lg bg-white/10 text-white text-xs hover:bg-white/20 cursor-pointer"
          >
            {ru ? 'Выйти (Esc)' : 'Exit (Esc)'}
          </button>
        </div>
      </div>

      {showSettings && (
        <div className="pf-controls absolute top-16 right-4 w-80 max-h-[calc(100vh-5rem)] overflow-y-auto max-w-[calc(100vw-2rem)] rounded-2xl bg-[var(--bg-surface)] border border-[var(--border-hairline)] p-4 space-y-3 shadow-xl text-[var(--text-primary)]">
          <div className="space-y-1">
            <label className="text-xs font-medium" htmlFor="pf-source">{ru ? 'Что показывать' : 'What to show'}</label>
            <select id="pf-source" value={source} onChange={(e) => setSource(e.target.value)} className="ms-select text-xs w-full">
              {initialIds.length > 0 && (
                <option value="chosen">{ru ? `Выбранное в «Медиа» (${initialIds.length})` : `Chosen in Media (${initialIds.length})`}</option>
              )}
              <option value="all">{ru ? 'Все фото' : 'All photos'}</option>
              {folders.map((f) => (
                <option key={f} value={`f:${f}`}>{f}</option>
              ))}
            </select>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <label className="text-xs font-medium">{ru ? 'Смена, сек' : 'Interval, sec'}</label>
              <select
                value={settings.intervalSec}
                onChange={(e) => setSettings((s) => ({ ...s, intervalSec: Number(e.target.value) }))}
                className="ms-select text-xs w-full"
              >
                {[3, 5, 8, 15, 30, 60].map((v) => (
                  <option key={v} value={v}>{v}</option>
                ))}
              </select>
            </div>
            <div className="space-y-1">
              <label className="text-xs font-medium">{ru ? 'Эффект' : 'Effect'}</label>
              <select
                value={settings.effect}
                onChange={(e) => setSettings((s) => ({ ...s, effect: e.target.value as FrameEffect }))}
                className="ms-select text-xs w-full"
              >
                <option value="kenburns">{ru ? 'Плавное приближение' : 'Ken Burns'}</option>
                <option value="fade">{ru ? 'Затухание' : 'Fade'}</option>
                <option value="zoom">{ru ? 'Наплыв' : 'Zoom'}</option>
                <option value="slide">{ru ? 'Сдвиг' : 'Slide'}</option>
              </select>
            </div>
          </div>
          <label className="flex items-center gap-2 text-xs cursor-pointer">
            <input
              type="checkbox"
              checked={settings.shuffle}
              onChange={(e) => setSettings((s) => ({ ...s, shuffle: e.target.checked }))}
            />
            {ru ? 'Перемешивать фото' : 'Shuffle photos'}
          </label>
          <div className="text-[11px] text-[var(--text-muted)]">
            {ru
              ? `Найдено фото: ${photos.length}. Стрелки ← → переключают, Esc закрывает.`
              : `Photos found: ${photos.length}. ← → switch, Esc closes.`}
          </div>
        </div>
      )}

      {photos.length > 1 && (
        <>
          <button
            type="button"
            aria-label={ru ? 'Предыдущее' : 'Previous'}
            onClick={prev}
            className="pf-controls absolute left-3 top-1/2 -translate-y-1/2 w-11 h-11 rounded-full bg-white/10 text-white text-xl hover:bg-white/20 cursor-pointer"
          >
            ‹
          </button>
          <button
            type="button"
            aria-label={ru ? 'Следующее' : 'Next'}
            onClick={next}
            className="pf-controls absolute right-3 top-1/2 -translate-y-1/2 w-11 h-11 rounded-full bg-white/10 text-white text-xl hover:bg-white/20 cursor-pointer"
          >
            ›
          </button>
        </>
      )}
    </div>
  );
};
