import React, { useEffect, useState } from 'react';
import { Lang, PhotoItem } from '../types';
import { Icon } from './Icons';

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
      <div className="px-5 py-3.5 border-b border-white/10 flex flex-wrap items-center justify-between gap-3 text-white">
        <div className="min-w-0">
          <div className="text-sm font-semibold truncate">{photo.title}</div>
          <div className="text-xs text-slate-400 tabular-nums">
            {index + 1} / {photos.length} · {photo.album} · {photo.date} · {photo.dimensions} · {photo.size}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setZoom((z) => Math.max(1, Number((z - 0.5).toFixed(2))))}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title="Zoom out"
          >
            <Icon name="zoom-out" size={16} />
          </button>
          <span className="px-2 text-xs tabular-nums text-slate-200">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => setZoom((z) => Math.min(3, Number((z + 0.5).toFixed(2))))}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title="Zoom in"
          >
            <Icon name="zoom-in" size={16} />
          </button>
          <button
            type="button"
            onClick={() => setRotation((r) => (r + 90) % 360)}
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title="Rotate"
          >
            <Icon name="rotate" size={16} />
          </button>
          <button
            type="button"
            onClick={() => onToggleShare(photo.id)}
            className="px-3 py-2 rounded-lg bg-white/10 hover:bg-white/20 text-xs inline-flex items-center gap-1.5 cursor-pointer"
          >
            <Icon name="share" size={15} />
            <span>
              {photo.sharedWithFamily
                ? lang === 'ru'
                  ? 'Открыто семье'
                  : 'Shared'
                : lang === 'ru'
                  ? 'Поделиться'
                  : 'Share'}
            </span>
          </button>
          <button
            type="button"
            onClick={() =>
              onNotify(
                lang === 'ru'
                  ? `Скачивание оригинала: ${photo.title} (${photo.size})`
                  : `Downloading original: ${photo.title} (${photo.size})`
              )
            }
            className="p-2 rounded-lg bg-white/10 hover:bg-white/20 cursor-pointer"
            title="Download"
          >
            <Icon name="download" size={16} />
          </button>
          <button
            type="button"
            onClick={onClose}
            className="p-2 rounded-lg bg-white/15 hover:bg-white/25 cursor-pointer ml-1"
            aria-label="Close"
          >
            <Icon name="x" size={16} />
          </button>
        </div>
      </div>

      {/* Center Image Stage */}
      <div className="flex-1 relative flex items-center justify-center overflow-hidden p-4 sm:p-8">
        <button
          type="button"
          onClick={() => onChangeIndex((index - 1 + photos.length) % photos.length)}
          className="absolute left-3 sm:left-6 z-10 w-11 h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label="Previous photo"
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
          className="absolute right-3 sm:right-6 z-10 w-11 h-11 rounded-xl bg-black/60 hover:bg-black/80 text-white flex items-center justify-center border border-white/15 cursor-pointer"
          aria-label="Next photo"
        >
          <Icon name="chevron-right" size={20} />
        </button>
      </div>

      {/* Bottom Thumbnail Filmstrip */}
      <div className="px-5 py-3 border-t border-white/10 flex items-center justify-between gap-4 text-xs text-slate-400">
        <span>{photo.camera}</span>
        <div className="flex items-center gap-2">
          {photos.map((p, i) => (
            <button
              key={p.id}
              type="button"
              onClick={() => onChangeIndex(i)}
              className={`w-12 h-9 rounded-md overflow-hidden border-2 cursor-pointer transition-opacity ${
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
