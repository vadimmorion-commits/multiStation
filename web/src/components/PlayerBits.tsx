import React, { useEffect } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';
import { Corner } from '../lib/floatingBox';

/** Уголки, за которые окно тянут. */
export function ResizeHandles({ start, ru }: { start: (c: Corner) => (e: React.PointerEvent) => void; ru: boolean }) {
  const place: Record<Corner, string> = {
    nw: 'top-0 left-0 cursor-nwse-resize',
    ne: 'top-0 right-0 cursor-nesw-resize',
    sw: 'bottom-0 left-0 cursor-nesw-resize',
    se: 'bottom-0 right-0 cursor-nwse-resize',
  };
  return (
    <>
      {(Object.keys(place) as Corner[]).map((c) => (
        <span
          key={c}
          data-testid={`resize-${c}`}
          onPointerDown={start(c)}
          title={ru ? 'Потяните, чтобы изменить размер' : 'Drag to resize'}
          className={`absolute z-20 w-4 h-4 touch-none ${place[c]}`}
        />
      ))}
    </>
  );
}

/** Громкость видео и выключатель звука — видны при любой ширине. */
export function VolumeControl({
  lang,
  volume,
  muted,
  onToggleMute,
  onVolume,
}: {
  lang: Lang;
  volume: number;
  muted: boolean;
  onToggleMute: () => void;
  onVolume: (v: number) => void;
}) {
  const ru = lang === 'ru';
  return (
    <div className="flex items-center gap-1.5 min-w-0">
      <button
        type="button"
        onClick={onToggleMute}
        className="p-2 rounded-lg bg-white/12 hover:bg-white/22 text-white cursor-pointer"
        aria-label={muted ? 'Unmute' : 'Mute'}
      >
        <Icon name={muted ? 'volume-mute' : 'volume'} size={14} />
      </button>
      <input
        type="range"
        min={0}
        max={100}
        value={muted ? 0 : volume}
        onChange={(e) => {
          onVolume(Number(e.target.value));
          if (muted && Number(e.target.value) > 0) onToggleMute();
        }}
        className="ms-range w-20 min-w-0"
        aria-label={ru ? 'Громкость видео' : 'Video volume'}
        data-testid="video-volume"
      />
    </div>
  );
}

type SinkVideo = HTMLVideoElement & { setSinkId?: (id: string) => Promise<void> };

export const canPickOutput = () => typeof (HTMLMediaElement.prototype as unknown as SinkVideo).setSinkId === 'function';

/** `os-audiooutput-<deviceId>` из списка устройств → идентификатор для setSinkId; всё прочее — «как в системе». */
export const sinkOf = (id: string) => {
  const raw = id.startsWith('os-audiooutput-') ? id.slice('os-audiooutput-'.length) : '';
  return raw === 'default' ? '' : raw;
};

/** Громкость и выбранный вывод действительно применяются к элементу видео. */
export function useVideoSound(ref: React.RefObject<HTMLVideoElement | null>, volume: number, deviceId: string, key: unknown) {
  useEffect(() => {
    const el = ref.current as SinkVideo | null;
    if (!el) return;
    el.volume = Math.max(0, Math.min(1, volume / 100));
    // Устройство отключили или его не дают выбрать — звук остаётся на системном.
    el.setSinkId?.(sinkOf(deviceId))?.catch(() => {});
  }, [volume, deviceId, key]);
}
