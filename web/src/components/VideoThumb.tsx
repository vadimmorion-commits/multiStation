import React, { useEffect, useRef, useState } from 'react';
import { Icon } from './Icons';

// Превью видео: кадр берётся браузером из самого файла, но не для всех плиток сразу.
// Плитка ждёт, пока попадёт в область просмотра, затем встаёт в очередь (не более 2 одновременно);
// готовый кадр сохраняется как маленькая картинка, а видео освобождается, поэтому страница не виснет.
const cache = new Map<string, string>();
const failed = new Set<string>();
const MAX_PARALLEL = 2;
let running = 0;
const queue: Array<() => void> = [];

function pump() {
  while (running < MAX_PARALLEL && queue.length > 0) {
    const job = queue.shift()!;
    running += 1;
    job();
  }
}

// Ширина кадра — по ширине плитки на этом экране (ступенями), иначе картинка растягивается и мылит.
const WIDTHS = [320, 480, 720, 960];
function thumbWidth(cssWidth: number): number {
  const need = cssWidth * (window.devicePixelRatio || 1);
  return WIDTHS.find((w) => w >= need) ?? WIDTHS[WIDTHS.length - 1];
}

function makeThumb(key: string, src: string, maxWidth: number): Promise<string | null> {
  return new Promise((resolve) => {
    queue.push(() => {
      const video = document.createElement('video');
      video.muted = true;
      video.preload = 'metadata';
      video.crossOrigin = 'anonymous';
      let settled = false;
      const finish = (value: string | null) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        video.removeAttribute('src');
        video.load();
        running -= 1;
        if (value) cache.set(key, value);
        else failed.add(key);
        resolve(value);
        pump();
      };
      const timer = setTimeout(() => finish(null), 12000);
      video.onerror = () => finish(null);
      video.onloadedmetadata = () => {
        const t = Number.isFinite(video.duration) && video.duration > 2 ? Math.min(video.duration * 0.1, 30) : 0.1;
        video.currentTime = t;
      };
      video.onseeked = () => {
        try {
          const w = Math.min(maxWidth, video.videoWidth || maxWidth);
          const h = Math.max(1, Math.round((video.videoHeight / (video.videoWidth || 1)) * w));
          const canvas = document.createElement('canvas');
          canvas.width = w;
          canvas.height = h;
          const ctx = canvas.getContext('2d')!;
          ctx.imageSmoothingQuality = 'high';
          ctx.drawImage(video, 0, 0, w, h);
          finish(canvas.toDataURL('image/jpeg', 0.85));
        } catch {
          finish(null);
        }
      };
      video.src = src;
    });
    pump();
  });
}

export function VideoThumb({ id, src, className = '' }: { id: string; src: string; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const [width, setWidth] = useState(0);

  // Плитку могли увеличить (размер S/M/L, поворот экрана): тогда кадр берётся заново, крупнее.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setWidth((prev) => (el.clientWidth ? Math.max(prev, thumbWidth(el.clientWidth)) : prev));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (!width || !ref.current) return;
    const key = `${id}@${width}`;
    const ready = cache.get(key);
    if (ready) {
      setThumb(ready);
      return;
    }
    if (failed.has(key)) {
      setBad(true);
      return;
    }
    let cancelled = false;
    const obs = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        obs.disconnect();
        makeThumb(key, src, width).then((value) => {
          if (cancelled) return;
          if (value) setThumb(value);
          else setBad(true);
        });
      },
      { rootMargin: '120px' },
    );
    obs.observe(ref.current);
    return () => {
      cancelled = true;
      obs.disconnect();
    };
  }, [id, src, width]);

  return (
    <div ref={ref} className={`w-full h-full flex items-center justify-center bg-black/40 ${className}`}>
      {thumb ? <img src={thumb} alt="" className="w-full h-full object-cover" /> : <Icon name={bad ? 'film' : 'video'} size={24} />}
    </div>
  );
}
