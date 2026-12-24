import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useDeviceRole } from '../lib/deviceRole';
import { fetchFramePhotos, fetchPhotoFolders, fetchScanSuggestions, photoRawUrl, savePhotoFolders } from '../api';
import { Icon } from './Icons';
import { errorText } from '../lib/humanError';

type FrameEffect = 'fade' | 'zoom' | 'slide' | 'kenburns';

interface PhotoFrameProps {
  lang: string;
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

export const PhotoFrame: React.FC<PhotoFrameProps> = ({ lang, onClose }) => {
  const ru = lang === 'ru';
  const [settings, setSettings] = useState<FrameSettings>(loadSettings);
  const [foldersText, setFoldersText] = useState('');
  const [photos, setPhotos] = useState<{ path: string; name: string }[]>([]);
  const [order, setOrder] = useState<number[]>([]);
  const [pos, setPos] = useState(0);
  const [showSettings, setShowSettings] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const [scanning, setScanning] = useState(false);
  const [suggestions, setSuggestions] = useState<{ path: string; count: number; videos?: number; audio?: number }[]>([]);
  const idleTimer = useRef<number | null>(null);

  useEffect(() => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  }, [settings]);

  const load = useCallback(() => {
    setLoading(true);
    setError('');
    fetchPhotoFolders()
      .then((f) => {
        setFoldersText(f.join('\n'));
        if (f.length === 0) setShowSettings(true);
        return fetchFramePhotos();
      })
      .then((list) => {
        setPhotos(list);
        setPos(0);
      })
      .catch((err) => setError(errorText(err, 'load')))
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    load();
  }, [load]);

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

  /** Детский профиль: папки меняет и ищет только взрослый, узел ответил бы отказом. */
  const childProfile = useDeviceRole().child;

  const applyFolders = () => {
    const folders = foldersText.split('\n').map((s) => s.trim()).filter(Boolean);
    savePhotoFolders(folders)
      .then(() => load())
      .catch((err) => setError(errorText(err, 'save')));
  };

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
          key={current.path + pos}
          src={photoRawUrl(current.path)}
          alt={current.name}
          className={`pf-img pf-${settings.effect}`}
          draggable={false}
        />
      ) : (
        <div className="absolute inset-0 flex flex-col items-center justify-end sm:justify-center pb-6 sm:pb-0 gap-3 text-center px-6">
          {loading ? (
            <p className="text-white/70 text-sm">{ru ? 'Загружаем фотографии…' : 'Loading photos…'}</p>
          ) : (
            <>
              <Icon name="photo" size={40} />
              <p className="text-white/80 text-base font-medium">
                {childProfile
                  ? ru ? 'Фоторамка: фотографий пока нет' : 'Photo frame: no photos yet'
                  : ru ? 'Фоторамка: добавьте папки с фотографиями' : 'Photo frame: add photo folders'}
              </p>
              <p className="text-white/50 text-xs max-w-md">
                {childProfile
                  ? ru ? 'Это детский профиль. Папки с фотографиями выбирает взрослый.' : 'This is a child profile. Photo folders are chosen by an adult.'
                  : ru
                  ? 'Укажите пути к папкам на этом компьютере — приложение будет показывать снимки по кругу в полноэкранном режиме.'
                  : 'Set folder paths on this computer — the app will cycle through photos full-screen.'}
              </p>
              {error && <p className="text-[var(--status-warn)] text-xs">{error}</p>}
              {!childProfile && <button
                type="button"
                onClick={() => setShowSettings(true)}
                className="ms-btn-primary text-sm mt-2"
              >
                {ru ? 'Настроить папки' : 'Configure folders'}
              </button>}
            </>
          )}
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
          {childProfile ? (
            <p className="text-xs text-[var(--text-secondary)]" data-testid="child-notice-frame">
              {ru ? 'Это детский профиль. Папки с фотографиями выбирает взрослый.' : 'This is a child profile. Photo folders are chosen by an adult.'}
            </p>
          ) : (
          <div className="space-y-1">
            <label className="text-xs font-medium">
              {ru ? 'Папки с фото (по одной в строке)' : 'Photo folders (one per line)'}
            </label>
            <textarea
              value={foldersText}
              onChange={(e) => setFoldersText(e.target.value)}
              rows={3}
              placeholder={ru ? 'C:\\Users\\Имя\\Pictures' : 'C:\\Users\\Name\\Pictures'}
              className="ms-input text-xs w-full"
            />
            <button type="button" onClick={applyFolders} className="ms-btn-secondary text-xs w-full">
              {ru ? 'Сохранить и обновить' : 'Save and refresh'}
            </button>
            <button
              type="button"
              disabled={scanning}
              onClick={async () => {
                setScanning(true);
                try {
                  const cands = await fetchScanSuggestions();
                  setSuggestions(cands);
                } catch {
                  setSuggestions([]);
                } finally {
                  setScanning(false);
                }
              }}
              className="ms-btn-secondary text-xs w-full"
            >
              {scanning
                ? ru ? 'Сканирование…' : 'Scanning…'
                : ru ? 'Найти папки автоматически (весь ПК)' : 'Find folders automatically (whole PC)'}
            </button>
            {suggestions.length > 0 && (
              <div className="space-y-1">
                {suggestions.map((s) => (
                  <button
                    key={s.path}
                    type="button"
                    onClick={() =>
                      setFoldersText((t) => {
                        const lines = t.split('\n').map((x) => x.trim()).filter(Boolean);
                        if (lines.includes(s.path)) return lines.join('\n');
                        return [...lines, s.path].join('\n');
                      })
                    }
                    className="ms-btn-secondary text-[11px] w-full justify-between"
                  >
                    <span className="truncate font-mono">{s.path}</span>
                    <span className="shrink-0 text-[var(--text-muted)]">
                      {ru
                        ? `фото ${s.count} · видео ${s.videos ?? 0} · аудио ${s.audio ?? 0}`
                        : `photo ${s.count} · video ${s.videos ?? 0} · audio ${s.audio ?? 0}`}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
          )}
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
          {error && <div className="text-[var(--status-warn)] text-[11px] break-words">{error}</div>}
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
