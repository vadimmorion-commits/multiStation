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
  onNotify: (msg: string) => void;
}

export const PhotoLightbox: React.FC<PhotoLightboxProps> = ({
  photos,
  index,
  lang,
  onClose,
  onChangeIndex,
  onToggleShare,
  onNotify,
}) => {
  const [zoom, setZoom] = useState(1);
  const [rotation, setRotation] = useState(0);
  const stripRef = useRef<HTMLDivElement | null>(null);

  // текущая миниатюра всегда видна в ленте (листать можно и стрелками)
  useEffect(() => {
    stripRef.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [index]);

  useEffect(() => {
    setZoom(1);
    setRotation(0);
  }, [index]);

  useEffect(() => {
    if (index === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
      if (e.key === 'ArrowRight') onChangeIndex((index + 1) % photos.length);
      if (e.key === 'ArrowLeft') onChangeIndex((index - 1 + photos.length) % photos.length);
      if (e.key === '+' || e.key === '=') setZoom((z) => Math.min(3, Number((z + 0.25).toFixed(2))));
      if (e.key === '-') setZoom((z) => Math.max(1, Number((z - 0.25).toFixed(2))));
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [index, photos.length, onClose, onChangeIndex]);

  if (index === null || !photos[index]) return null;
  const photo = photos[index];

  return (
    <div
      role="dialog"
      aria-label={photo.title}
      className="fixed inset-0 z-50 bg-black/92 backdrop-blur-sm flex flex-col"
    >
      {/* Top Bar */}
      <div className="px-3.5 sm:px-5 py-3 border-b border-white/10 flex flex-wrap items-center justify-between gap-2.5 text-white">
        <div className="min-w-0 flex-1 basis-48">
          <div className="text-sm font-semibold truncate">{photo.title}</div>
          <div className="text-xs text-slate-300 tabular-nums truncate">
            {[`${index + 1} / ${photos.length}`, photo.album, photo.date, photo.dimensions, photo.size]
              .filter(Boolean)
              .join(' · ')}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setZoom((z) => Math.max(1, Number((z - 0.5).toFixed(2))))}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title={`${tr(lang, 'photoZoomOut')} (-)`}
            aria-label={tr(lang, 'photoZoomOut')}
          >
            <Icon name="zoom-out" size={16} />
          </button>
          <span className="px-1.5 min-w-[42px] text-center text-xs tabular-nums text-slate-200">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => setZoom((z) => Math.min(3, Number((z + 0.5).toFixed(2))))}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title={`${tr(lang, 'photoZoomIn')} (+)`}
            aria-label={tr(lang, 'photoZoomIn')}
          >
            <Icon name="zoom-in" size={16} />
          </button>
          <button
            type="button"
            onClick={() => setRotation((r) => (r + 90) % 360)}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title={tr(lang, 'photoRotate')}
            aria-label={tr(lang, 'photoRotate')}
          >
            <Icon name="rotate" size={16} />
          </button>
          {SHOW_PHOTO_FAMILY_ACCESS && (
          <button
            type="button"
            onClick={() => onToggleShare(photo.id)}
            className="px-2.5 sm:px-3 py-2 rounded-lg bg-white/10 hover:bg-white/20 text-xs inline-flex items-center gap-1.5 cursor-pointer"
            title={tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare')}
            aria-label={tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare')}
          >
            <Icon name="share" size={15} />
            <span className="hidden sm:inline">
              {tr(lang, photo.sharedWithFamily ? 'photoShared' : 'photoShare')}
            </span>
          </button>
          )}
          <button
            type="button"
            onClick={() => {
              // Оригинал отдаёт существующий маршрут узла GET /api/photos/raw?path=...
              const link = document.createElement('a');
              link.href = photo.src;
              link.download = photo.title || 'photo';
              document.body.appendChild(link);
              link.click();
              link.remove();
            }}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title={tr(lang, 'download')}
            aria-label={tr(lang, 'download')}
          >
            <Icon name="download" size={16} />
          </button>
          <button
            type="button"
            onClick={onClose}
            className="p-2 rounded-lg bg-white/15 hover:bg-white/25 cursor-pointer ml-1"
            aria-label={tr(lang, 'close')}
            title={`${tr(lang, 'close')} (Esc)`}
          >
            <Icon name="x" size={16} />
          </button>
        </div>
      </div>

      {/* Center Image Stage */}
      <div className="flex-1 relative flex items-center justify-center overflow-hidden p-3 sm:p-8">
        <button
          type="button"
          onClick={() => onChangeIndex((index - 1 + photos.length) % photos.length)}
          className="absolute left-2 sm:left-6 z-10 w-10 h-10 sm:w-11 sm:h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label={tr(lang, 'photoPrev')}
        >
          <Icon name="chevron-left" size={20} />
        </button>

        <img
          src={photo.src}
          alt={photo.title}
          referrerPolicy="no-referrer"
          className="max-h-full max-w-full object-contain rounded-lg transition-transform duration-200 select-none"
          style={{ transform: `scale(${zoom}) rotate(${rotation}deg)` }}
        />

        <button
          type="button"
          onClick={() => onChangeIndex((index + 1) % photos.length)}
          className="absolute right-2 sm:right-6 z-10 w-10 h-10 sm:w-11 sm:h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label={tr(lang, 'photoNext')}
        >
          <Icon name="chevron-right" size={20} />
        </button>
      </div>

      {/* Bottom Thumbnail Filmstrip */}
      <div className="px-3.5 sm:px-5 pt-3 pb-[calc(0.75rem+var(--safe-bottom))] border-t border-white/10 flex items-center justify-between gap-3 text-xs text-slate-300">
        <span className="hidden sm:inline truncate">{photo.camera}</span>
        <div ref={stripRef} data-testid="photo-strip" className="flex items-center gap-2 min-w-0 overflow-x-auto no-scrollbar ml-auto">
          {photos.map((p, i) => (
            <button
              key={p.id}
              type="button"
              onClick={() => onChangeIndex(i)}
              aria-label={p.title}
              aria-current={i === index ? 'true' : undefined}
              className={`w-12 h-9 shrink-0 rounded-md overflow-hidden border-2 cursor-pointer transition-opacity ${
                i === index
                  ? 'border-[var(--accent)] opacity-100'
                  : 'border-transparent opacity-50 hover:opacity-85'
              }`}
            >
              <img
                src={p.src}
                alt={p.title}
                referrerPolicy="no-referrer"
                className="w-full h-full object-cover"
              />
            </button>
          ))}
        </div>
      </div>
    </div>
  );
};
