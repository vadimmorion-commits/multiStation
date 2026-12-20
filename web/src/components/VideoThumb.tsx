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

function makeThumb(id: string, src: string): Promise<string | null> {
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
        if (value) cache.set(id, value);
        else failed.add(id);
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
          const w = 320;
          const h = Math.max(1, Math.round((video.videoHeight / (video.videoWidth || 1)) * w));
          const canvas = document.createElement('canvas');
          canvas.width = w;
          canvas.height = h;
          canvas.getContext('2d')!.drawImage(video, 0, 0, w, h);
          finish(canvas.toDataURL('image/jpeg', 0.7));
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
  const [thumb, setThumb] = useState<string | null>(cache.get(id) ?? null);
  const [bad, setBad] = useState(failed.has(id));

  useEffect(() => {
    if (thumb || bad || !ref.current) return;
    let cancelled = false;
    const obs = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        obs.disconnect();
        makeThumb(id, src).then((value) => {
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
  }, [id, src, thumb, bad]);

  return (
    <div ref={ref} className={`w-full h-full flex items-center justify-center bg-black/40 ${className}`}>
      {thumb ? <img src={thumb} alt="" className="w-full h-full object-cover" /> : <Icon name={bad ? 'film' : 'video'} size={24} />}
    </div>
  );
}
