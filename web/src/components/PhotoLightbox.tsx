import React, { useEffect, useRef, useState } from 'react';
import { Lang, PhotoItem } from '../types';
import { Icon } from './Icons';
import { tr } from '../i18n';
import { SHOW_PHOTO_FAMILY_ACCESS } from '../lib/hiddenFeatures';

interface PhotoLightboxProps {
  photos: PhotoItem[];
  index: number | null;
  lang: Lang;
  onClose: () => void;
  onChangeIndex: (idx: number) => void;
  onToggleShare: (id: string) => void;
  /** «Поделиться» тем же окном, что и из сетки. */
  onShare: (id: string) => void;
  onNotify: (msg: string) => void;
  /** Действие «в корзину телефона» для этого фото, если оно доступно. */
  onTrash?: (id: string) => (() => void) | undefined;
}

export const PhotoLightbox: React.FC<PhotoLightboxProps> = ({
  photos,
  index,
  lang,
  onClose,
  onChangeIndex,
  onToggleShare,
  onShare,
  onNotify,
  onTrash,
}) => {
  const MIN_ZOOM = 1;
  const MAX_ZOOM = 4;
  const clampZoom = (z: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Number(z.toFixed(2))));
  const touch = useRef<{ x: number; y: number; moved: boolean; panX: number; panY: number } | null>(null);
  const pinch = useRef<{ dist: number; zoom: number } | null>(null);
  const dragMouse = useRef<{ x: number; y: number; panX: number; panY: number } | null>(null);
  const lastTap = useRef(0);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const [pinching, setPinching] = useState(false);
  const [rotation, setRotation] = useState(0);
  const stripRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const zoomRef = useRef(1);
  // Телефон: действия внизу крупными кнопками, касание прячет и возвращает панели (макет 31.12).
  const [narrow, setNarrow] = useState(() => window.matchMedia('(max-width: 639px)').matches);
  const [chrome, setChrome] = useState(true);
  useEffect(() => {
    const query = window.matchMedia('(max-width: 639px)');
    const update = () => setNarrow(query.matches);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  }, []);
  const panRef = useRef({ x: 0, y: 0 });
  zoomRef.current = zoom;
  panRef.current = pan;

  const clampPan = (p: { x: number; y: number }, z: number): { x: number; y: number } => {
    if (z <= 1) return { x: 0, y: 0 };
    const stage = stageRef.current;
    const img = imgRef.current;
    if (!stage || !img) return p;
    const maxX = Math.max(0, (img.offsetWidth * z - stage.clientWidth) / 2);
    const maxY = Math.max(0, (img.offsetHeight * z - stage.clientHeight) / 2);
    return { x: Math.min(maxX, Math.max(-maxX, p.x)), y: Math.min(maxY, Math.max(-maxY, p.y)) };
  };

  const changeZoom = (updater: (z: number) => number) => {
    const next = clampZoom(updater(zoomRef.current));
    zoomRef.current = next;
    setZoom(next);
    if (next <= 1) {
      panRef.current = { x: 0, y: 0 };
      setPan({ x: 0, y: 0 });
    } else {
      const clamped = clampPan(panRef.current, next);
      panRef.current = clamped;
      setPan(clamped);
    }
  };
  const changeZoomRef = useRef(changeZoom);
  changeZoomRef.current = changeZoom;

  // текущая миниатюра всегда видна в ленте (листать можно и стрелками)
  useEffect(() => {
    stripRef.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [index]);

  useEffect(() => {
    zoomRef.current = 1;
    panRef.current = { x: 0, y: 0 };
    touch.current = null;
    pinch.current = null;
    dragMouse.current = null;
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setDragging(false);
    setPinching(false);
    setRotation(0);
  }, [index]);

  // Колесо мыши: масштаб без прокрутки страницы.
  useEffect(() => {
    if (index === null) return;
    const el = stageRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const step = e.deltaY < 0 ? 0.25 : -0.25;
      changeZoomRef.current((z) => z + step);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [index]);

  // Сдвиг увеличенного снимка мышью.
  useEffect(() => {
    if (!dragging) return;
    const onMove = (e: MouseEvent) => {
      const d = dragMouse.current;
      if (!d) return;
      const next = clampPan(
        { x: d.panX + (e.clientX - d.x), y: d.panY + (e.clientY - d.y) },
        zoomRef.current,
      );
      panRef.current = next;
      setPan(next);
    };
    const onUp = () => {
      dragMouse.current = null;
      setDragging(false);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }, [dragging]);

  useEffect(() => {
    if (index === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
      if (e.key === 'ArrowRight') onChangeIndex((index + 1) % photos.length);
      if (e.key === 'ArrowLeft') onChangeIndex((index - 1 + photos.length) % photos.length);
      if (e.key === '+' || e.key === '=') changeZoomRef.current((z) => z + 0.25);
      if (e.key === '-') changeZoomRef.current((z) => z - 0.25);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [index, photos.length, onClose, onChangeIndex]);

  if (index === null || !photos[index]) return null;
  const photo = photos[index];
  const trash = onTrash?.(photo.id);

  const touchDistance = (list: React.TouchList) => {
    const a = list[0];
    const b = list[1];
    return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
  };

  const download = () => {
    // Оригинал отдаёт существующий маршрут узла GET /api/photos/raw?path=...
    const link = document.createElement('a');
    link.href = photo.src;
    link.download = photo.title || 'photo';
    document.body.appendChild(link);
    link.click();
    link.remove();
  };
  const ru = lang === 'ru';
  const button = narrow
    ? 'min-h-[52px] flex-1 rounded-xl flex flex-col items-center justify-center gap-1 text-[11px] text-white/90 active:bg-white/15 cursor-pointer'
    : 'p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer';
  const size = narrow ? 20 : 16;
  const label = (text: string) => narrow && <span>{text}</span>;
  const barsHidden = narrow && !chrome ? 'opacity-0 pointer-events-none' : '';
  const actions = (
    <>
      {narrow ? (
        <button type="button" onClick={() => changeZoom((z) => (z > 1 ? 1 : 2))} className={button} aria-label={tr(lang, zoom > 1 ? 'photoZoomOut' : 'photoZoomIn')}>
          <Icon name={zoom > 1 ? 'zoom-out' : 'zoom-in'} size={size} />
          <span data-testid="photo-zoom" className="tabular-nums">{Math.round(zoom * 100)}%</span>
        </button>
      ) : (
        <>
          <button type="button" onClick={() => changeZoom((z) => z - 0.5)} className={button} title={`${tr(lang, 'photoZoomOut')} (-)`} aria-label={tr(lang, 'photoZoomOut')}>
            <Icon name="zoom-out" size={size} />
          </button>
          <span data-testid="photo-zoom" className="px-1.5 min-w-[42px] text-center text-xs tabular-nums text-slate-200">
            {Math.round(zoom * 100)}%
          </span>
          <button type="button" onClick={() => changeZoom((z) => z + 0.5)} className={button} title={`${tr(lang, 'photoZoomIn')} (+)`} aria-label={tr(lang, 'photoZoomIn')}>
            <Icon name="zoom-in" size={size} />
          </button>
        </>
      )}
      <button type="button" onClick={() => setRotation((r) => (r + 90) % 360)} className={button} title={tr(lang, 'photoRotate')} aria-label={tr(lang, 'photoRotate')}>
        <Icon name="rotate" size={size} />
        {label(ru ? 'Повернуть' : 'Rotate')}
      </button>
      {SHOW_PHOTO_FAMILY_ACCESS && (
        <button type="button" onClick={() => onToggleShare(photo.id)} className={button} title={tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare')} aria-label={tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare')}>
          <Icon name="share" size={size} />
          {label(tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare'))}
        </button>
      )}
      <button type="button" data-testid="lightbox-share" onClick={() => onShare(photo.id)} className={button} title={ru ? 'Поделиться' : 'Share'} aria-label={ru ? 'Поделиться' : 'Share'}>
        <Icon name="share" size={size} />
        {label(ru ? 'Поделиться' : 'Share')}
      </button>
      <button type="button" onClick={download} className={button} title={tr(lang, 'download')} aria-label={tr(lang, 'download')}>
        <Icon name="download" size={size} />
        {label(ru ? 'Сохранить' : 'Save')}
      </button>
      {trash && (
        <button type="button" data-testid="lightbox-trash" onClick={trash} className={button} title={ru ? 'В корзину' : 'Move to trash'} aria-label={ru ? 'В корзину' : 'Move to trash'}>
          <Icon name="trash" size={size} />
          {label(ru ? 'В корзину' : 'Trash')}
        </button>
      )}
    </>
  );

  const onStageTouchStart = (e: React.TouchEvent) => {
    if (e.touches.length === 2) {
      pinch.current = { dist: Math.max(1, touchDistance(e.touches)), zoom: zoomRef.current };
      touch.current = null;
      setPinching(true);
      return;
    }
    if (e.touches.length === 1) {
      const t = e.touches[0];
      touch.current = {
        x: t.clientX,
        y: t.clientY,
        moved: false,
        panX: panRef.current.x,
        panY: panRef.current.y,
      };
      pinch.current = null;
    }
  };

  const onStageTouchMove = (e: React.TouchEvent) => {
    if (e.touches.length === 2 && pinch.current) {
      const z = clampZoom(pinch.current.zoom * (touchDistance(e.touches) / pinch.current.dist));
      zoomRef.current = z;
      setZoom(z);
      if (z <= 1) {
        panRef.current = { x: 0, y: 0 };
        setPan({ x: 0, y: 0 });
      }
      return;
    }
    const from = touch.current;
    if (!from || e.touches.length !== 1) return;
    const t = e.touches[0];
    const dx = t.clientX - from.x;
    const dy = t.clientY - from.y;
    if (Math.abs(dx) > 6 || Math.abs(dy) > 6) from.moved = true;
    if (zoomRef.current > 1) {
      const next = clampPan({ x: from.panX + dx, y: from.panY + dy }, zoomRef.current);
      panRef.current = next;
      setPan(next);
    }
  };

  const onStageTouchEnd = (e: React.TouchEvent) => {
    if (pinch.current) {
      // Палец подняли после щипка: это не свайп и не двойное касание.
      if (e.touches.length < 2) {
        pinch.current = null;
        setPinching(false);
        touch.current = null;
      }
      return;
    }
    const from = touch.current;
    touch.current = null;
    if (!from || (e.target as HTMLElement).closest('button')) return;
    const t = e.changedTouches[0];
    if (!t) return;
    const dx = t.clientX - from.x;
    const dy = t.clientY - from.y;
    if (zoomRef.current > 1) {
      // Увеличенный снимок двигают, а не листают; двойное касание по-прежнему меняет масштаб.
      if (!from.moved && Math.abs(dx) < 10 && Math.abs(dy) < 10) {
        const now = Date.now();
        if (now - lastTap.current < 300) changeZoomRef.current((z) => (z > 1 ? 1 : 2.5));
        lastTap.current = now;
      }
      return;
    }
    if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.5) {
      onChangeIndex((index + (dx < 0 ? 1 : -1) + photos.length) % photos.length);
    } else if (Math.abs(dx) < 10 && Math.abs(dy) < 10) {
      const now = Date.now();
      if (now - lastTap.current < 300) changeZoomRef.current((z) => (z === 1 ? 2.5 : 1));
      lastTap.current = now;
      // Второе касание двойного возвращает панели на место.
      setChrome((v) => !v);
    }
  };

  const onStageTouchCancel = () => {
    touch.current = null;
    pinch.current = null;
    setPinching(false);
  };

  const onStageMouseDown = (e: React.MouseEvent) => {
    if (zoomRef.current <= 1) return;
    if ((e.target as HTMLElement).closest('button')) return;
    e.preventDefault();
    dragMouse.current = { x: e.clientX, y: e.clientY, panX: panRef.current.x, panY: panRef.current.y };
    setDragging(true);
  };

  const onStageDoubleClick = (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest('button')) return;
    changeZoom((z) => (z > 1 ? 1 : 2.5));
  };

  return (
    <div
      role="dialog"
      aria-label={photo.title}
      className="fixed inset-0 z-50 bg-black/92 backdrop-blur-sm flex flex-col"
    >
      {/* Top Bar */}
      <div className={`absolute sm:relative inset-x-0 top-0 z-20 px-3.5 sm:px-5 pt-[calc(0.75rem+env(safe-area-inset-top,0px))] sm:pt-3 pb-3 bg-gradient-to-b from-black/90 to-transparent sm:bg-none sm:border-b sm:border-white/10 flex items-center justify-between gap-2.5 text-white transition-opacity ${barsHidden}`}>
        <div className="min-w-0 flex-1">
          <div className="text-sm font-semibold truncate">{photo.title}</div>
          <div className="text-xs text-slate-300 tabular-nums truncate">
            {[`${index + 1} / ${photos.length}`, photo.album, photo.date, photo.dimensions, photo.size]
              .filter(Boolean)
              .join(' · ')}
          </div>
        </div>

        {!narrow && <div className="flex flex-wrap items-center gap-1.5">{actions}</div>}
        <button
          type="button"
          onClick={onClose}
          className="p-2 rounded-lg bg-white/15 hover:bg-white/25 cursor-pointer"
          aria-label={tr(lang, 'close')}
          title={`${tr(lang, 'close')} (Esc)`}
        >
          <Icon name="x" size={16} />
        </button>
      </div>

      {/* Center Image Stage */}
      <div
        ref={stageRef}
        data-testid="lightbox-stage"
        className={`flex-1 relative flex items-center justify-center overflow-hidden p-3 sm:p-8 touch-none select-none ${
          zoom > 1 ? (dragging ? 'cursor-grabbing' : 'cursor-grab') : ''
        }`}
        onTouchStart={onStageTouchStart}
        onTouchMove={onStageTouchMove}
        onTouchEnd={onStageTouchEnd}
        onTouchCancel={onStageTouchCancel}
        onMouseDown={onStageMouseDown}
        onDoubleClick={onStageDoubleClick}
      >
        <button
          type="button"
          onClick={() => onChangeIndex((index - 1 + photos.length) % photos.length)}
          className="absolute left-2 sm:left-6 z-10 [@media(pointer:coarse)]:!hidden w-10 h-10 sm:w-11 sm:h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label={tr(lang, 'photoPrev')}
        >
          <Icon name="chevron-left" size={20} />
        </button>

        <img
          ref={imgRef}
          src={photo.src}
          alt={photo.title}
          referrerPolicy="no-referrer"
          draggable={false}
          className="max-h-full max-w-full object-contain rounded-lg transition-transform duration-200 select-none"
          style={{
            transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom}) rotate(${rotation}deg)`,
            transition: dragging || pinching ? 'none' : undefined,
          }}
        />

        <button
          type="button"
          onClick={() => onChangeIndex((index + 1) % photos.length)}
          className="absolute right-2 sm:right-6 z-10 [@media(pointer:coarse)]:!hidden w-10 h-10 sm:w-11 sm:h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label={tr(lang, 'photoNext')}
        >
          <Icon name="chevron-right" size={20} />
        </button>
      </div>

      {/* Bottom Thumbnail Filmstrip */}
      <div className={`absolute sm:relative inset-x-0 bottom-0 z-20 px-3.5 sm:px-5 pt-3 pb-[calc(0.75rem+var(--safe-bottom))] bg-gradient-to-t from-black/90 to-transparent sm:bg-none sm:border-t sm:border-white/10 transition-opacity ${barsHidden}`}>
      <div className="flex items-center justify-between gap-3 text-xs text-slate-300">
        <span className="hidden sm:inline truncate">{photo.camera}</span>
        <div ref={stripRef} data-testid="photo-strip" className="flex items-center gap-2 min-w-0 overflow-x-auto no-scrollbar ml-auto">
          {/* Только соседние кадры и миниатюры: тысячи оригиналов разом телефон не выдержит. */}
          {photos.slice(Math.max(0, index - 12), index + 13).map((p, n) => {
            const i = Math.max(0, index - 12) + n;
            return (
            <button
              key={p.id}
              type="button"
              onClick={() => onChangeIndex(i)}
              aria-label={p.title}
              aria-current={i === index ? 'true' : undefined}
              className={`w-11 h-11 sm:w-12 sm:h-9 shrink-0 rounded-md overflow-hidden border-2 cursor-pointer transition-opacity ${
                i === index
                  ? 'border-[var(--accent)] opacity-100'
                  : 'border-transparent opacity-50 hover:opacity-85'
              }`}
            >
              <img
                src={p.thumb || p.src}
                alt={p.title}
                referrerPolicy="no-referrer"
                className="w-full h-full object-cover"
              />
            </button>
            );
          })}
        </div>
      </div>
        {narrow && <div className="flex gap-1 pt-2">{actions}</div>}
      </div>
    </div>
  );
};
