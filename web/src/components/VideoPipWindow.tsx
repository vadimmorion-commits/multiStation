import React, { useEffect, useRef, useState } from 'react';
import { Lang, VideoItem } from '../types';
import { Icon } from './Icons';
import { useFloatingBox } from '../lib/floatingBox';
import { ResizeHandles, useVideoSound, VolumeControl } from './PlayerBits';

interface VideoPipWindowProps {
  lang: Lang;
  video: VideoItem;
  isPlaying: boolean;
  positionSec: number;
  muted: boolean;
  volume: number;
  outputDeviceId: string;
  onVolume: (v: number) => void;
  hasBottomMiniPlayer: boolean;
  isDuringCall: boolean;
  interruptedByCall: boolean;
  onTogglePlay: () => void;
  onToggleMute: () => void;
  onSeek: (sec: number) => void;
  onDuration?: (sec: number) => void;
  onExpand: () => void;
  onClose: () => void;
}

function formatDuration(sec: number): string {
  const safe = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export const VideoPipWindow: React.FC<VideoPipWindowProps> = ({
  lang,
  video,
  isPlaying,
  positionSec,
  muted,
  volume,
  outputDeviceId,
  onVolume,
  hasBottomMiniPlayer,
  isDuringCall,
  interruptedByCall,
  onTogglePlay,
  onToggleMute,
  onSeek,
  onDuration,
  onExpand,
  onClose,
}) => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);

  // Свободное окно не должно закрывать шапку, нижнее меню и полосу музыки.
  const win = useFloatingBox('multistation_player_corner_v1', () => ({
    top: 56,
    bottom: (window.innerWidth < 1024 ? 56 : 0) + (hasBottomMiniPlayer ? 80 : 0),
  }));
  useVideoSound(videoRef, volume, outputDeviceId, video.videoUrl);

  useEffect(() => {
    const onChange = () => setIsFullscreen(document.fullscreenElement === stageRef.current);
    document.addEventListener('fullscreenchange', onChange);
    return () => document.removeEventListener('fullscreenchange', onChange);
  }, []);

  const toggleFullscreen = () => {
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(() => {});
    } else {
      stageRef.current?.requestFullscreen().catch(() => {});
    }
  };

  // Sync real HTML5 <video> element for local PC files
  useEffect(() => {
    const el = videoRef.current;
    if (!el || !video.videoUrl) return;
    if (Math.abs(el.currentTime - positionSec) > 1.8) {
      try {
        el.currentTime = positionSec;
      } catch {
        // ignore seek before metadata ready
      }
    }
  }, [positionSec, video.videoUrl]);

  useEffect(() => {
    const el = videoRef.current;
    if (!el || !video.videoUrl) return;
    el.muted = muted;
    if (isPlaying) {
      el.play().catch(() => {});
    } else {
      el.pause();
    }
  }, [isPlaying, muted, video.videoUrl]);

  const safeDur = Math.max(1, video.durationSec || 1);
  const pct = Math.min(100, (positionSec / safeDur) * 100);
  const ru = lang === 'ru';
  const btn = 'rounded-lg bg-black/60 hover:bg-black/85 text-white cursor-pointer backdrop-blur-sm inline-flex items-center justify-center gap-1';
  // На телефоне кнопки видны всегда, на компьютере появляются при наведении; на паузе не прячутся.
  const reveal = isPlaying ? 'opacity-100 sm:opacity-0 sm:group-hover:opacity-100 focus-within:opacity-100' : 'opacity-100';

  return (
    <div
      data-player
      ref={win.ref}
      style={win.style}
      {...win.pinchHandlers}
      onPointerDown={win.startDrag}
      data-testid="player-corner"
      role="region"
      aria-label={ru ? 'Видео в мини-окне (картинка в картинке)' : 'Video Picture-in-Picture'}
      className={`fixed right-3 sm:right-4 z-40 w-[290px] sm:w-[380px] flex flex-col rounded-2xl overflow-hidden bg-[var(--bg-surface)] border shadow-2xl cursor-move ${
        isDuringCall || interruptedByCall ? 'border-[var(--accent)]/70' : 'border-[var(--border-strong)]'
      } ${hasBottomMiniPlayer
        ? 'bottom-[calc(9.25rem+var(--safe-bottom))] lg:bottom-[calc(5.75rem+var(--safe-bottom)+var(--dock-space))]'
        : 'bottom-[calc(4.25rem+var(--safe-bottom))] lg:bottom-[calc(1rem+var(--safe-bottom)+var(--dock-space))]'}`}
    >
      <ResizeHandles start={win.startResize} ru={ru} />
      <div ref={stageRef} className={`relative touch-none ${win.sized ? 'flex-1 min-h-0' : 'aspect-[16/9]'} bg-black overflow-hidden group select-none`}>
        {video.videoUrl ? (
          <video
            ref={videoRef}
            src={video.videoUrl}
            poster={video.poster || undefined}
            onLoadedMetadata={(e) => onDuration?.(e.currentTarget.duration)}
            playsInline
            muted={muted}
            onTimeUpdate={(e) => onSeek(e.currentTarget.currentTime)}
            onClick={onTogglePlay}
            onDoubleClick={toggleFullscreen}
            className={`w-full h-full cursor-pointer ${isFullscreen || win.sized ? 'object-contain' : 'object-cover'}`}
          />
        ) : (
          <img
            src={video.poster}
            alt={video.title}
            referrerPolicy="no-referrer"
            onClick={onTogglePlay}
            className="w-full h-full object-cover cursor-pointer"
            style={{ filter: isPlaying ? 'brightness(0.95)' : 'brightness(0.68)' }}
          />
        )}

        <div className={`absolute inset-0 bg-gradient-to-t from-black/85 via-transparent to-black/60 pointer-events-none transition-opacity ${reveal}`} />

        {/* Сверху: состояние и три действия, как в мини-плеере YouTube */}
        <div className={`absolute top-2 inset-x-2 flex items-center justify-between gap-2 transition-opacity ${reveal}`}>
          <span className="px-2 py-1 rounded-md bg-black/60 text-[11px] font-medium text-white truncate max-w-[45%]">
            {interruptedByCall
              ? ru ? 'Пауза · звонок' : 'Paused · call'
              : isDuringCall
                ? ru ? 'Свёрнуто · звонок' : 'Minimized · call'
                : video.title}
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onExpand}
              className={`${btn} px-2 py-1.5 text-[11px] font-medium`}
              title={ru ? 'Вернуть в окно' : 'Back to window'}
              aria-label={ru ? 'Вернуть в окно' : 'Back to window'}
            >
              <Icon name="expand-window" size={14} />
              <span className="hidden sm:inline">{ru ? 'В окно' : 'Window'}</span>
            </button>
            <button
              type="button"
              onClick={toggleFullscreen}
              className={`${btn} p-1.5`}
              title={isFullscreen ? (ru ? 'Выйти из полноэкранного режима' : 'Exit full screen') : ru ? 'На весь экран' : 'Full screen'}
              aria-label={isFullscreen ? (ru ? 'Выйти из полноэкранного режима' : 'Exit full screen') : ru ? 'На весь экран' : 'Full screen'}
            >
              <Icon name={isFullscreen ? 'minimize' : 'maximize'} size={14} />
            </button>
            <button
              type="button"
              onClick={onClose}
              className={`${btn} p-1.5`}
              title={ru ? 'Закрыть и остановить' : 'Close & stop'}
              aria-label={ru ? 'Закрыть мини-окно' : 'Close PiP'}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        </div>

        {/* По центру: назад, пауза, вперёд */}
        <div className={`absolute inset-0 flex items-center justify-center gap-3 pointer-events-none transition-opacity ${reveal}`}>
          <button
            type="button"
            onClick={() => onSeek(Math.max(0, positionSec - 10))}
            className={`${btn} pointer-events-auto w-9 h-9 text-[11px] tabular-nums`}
            aria-label={ru ? 'Назад на 10 секунд' : 'Back 10 seconds'}
          >
            −10
          </button>
          <button
            type="button"
            onClick={onTogglePlay}
            className="pointer-events-auto w-12 h-12 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center cursor-pointer shadow-lg"
            aria-label={isPlaying ? 'Pause' : 'Play'}
          >
            <Icon name={isPlaying ? 'pause' : 'play'} size={20} />
          </button>
          <button
            type="button"
            onClick={() => onSeek(Math.min(safeDur, positionSec + 10))}
            className={`${btn} pointer-events-auto w-9 h-9 text-[11px] tabular-nums`}
            aria-label={ru ? 'Вперёд на 10 секунд' : 'Forward 10 seconds'}
          >
            +10
          </button>
        </div>

        {/* Снизу: перемотка, время, звук */}
        <div className={`absolute bottom-0 inset-x-0 px-2.5 pb-2 pt-4 transition-opacity ${reveal}`}>
          <input
            type="range"
            min={0}
            max={safeDur}
            value={Math.min(safeDur, Math.floor(positionSec))}
            onChange={(e) => onSeek(Number(e.target.value))}
            className="ms-range w-full"
            aria-label={ru ? 'Перемотка видео' : 'Seek video'}
          />
          <div className="mt-1 flex items-center justify-between text-white">
            <span className="text-[11px] font-mono tabular-nums">
              {formatDuration(positionSec)} / {formatDuration(safeDur)}
            </span>
            <VolumeControl lang={lang} volume={volume} muted={muted} onToggleMute={onToggleMute} onVolume={onVolume} />
          </div>
        </div>

        {/* Тонкая полоса прогресса видна, когда кнопки спрятаны */}
        <div className="absolute bottom-0 inset-x-0 h-[3px] bg-white/20 pointer-events-none">
          <div className="h-full bg-[var(--accent)] transition-[width] duration-200" style={{ width: `${pct}%` }} />
        </div>
      </div>

      <div
        data-testid="player-title-bar"
        onDoubleClick={win.reset}
        className="shrink-0 w-full px-3 py-2 flex items-center justify-between gap-2 touch-none select-none"
      >
        <span className="text-xs font-medium text-[var(--text-primary)] truncate">{video.title}</span>
        <button type="button" onClick={onExpand} className="text-[11px] text-[var(--accent)] shrink-0 inline-flex items-center gap-1 cursor-pointer">
          <Icon name="expand-window" size={13} />
          {ru ? 'Вернуть в окно' : 'Back to window'}
        </button>
      </div>
    </div>
  );
};
