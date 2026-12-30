import React, { useEffect, useRef, useState } from 'react';
import { AppSettings, AudioDeviceOption, VideoItem } from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { useFloatingBox } from '../lib/floatingBox';
import { canPickOutput, ResizeHandles, useVideoSound, VolumeControl } from './PlayerBits';

interface VideoModalPlayerProps {
  open: boolean;
  video: VideoItem;
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  isPlaying: boolean;
  positionSec: number;
  muted: boolean;
  onTogglePlay: () => void;
  onToggleMute: () => void;
  onSeek: (sec: number) => void;
  onDuration?: (sec: number) => void;
  onMinimizeToPip: () => void;
  onClose: () => void;
  /** «Удалить»: тот же путь, что в сетке (корзина телефона или подтверждение и корзина узла). */
  onTrash?: () => void;
  onShare?: () => void;
  onDownload?: () => void;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onNotify: (msg: string) => void;
}

function formatDuration(sec: number): string {
  const safe = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export const VideoModalPlayer: React.FC<VideoModalPlayerProps> = ({
  open,
  video,
  settings,
  audioDevices,
  isPlaying,
  positionSec,
  muted,
  onTogglePlay,
  onToggleMute,
  onSeek,
  onDuration,
  onMinimizeToPip,
  onClose,
  onTrash,
  onShare,
  onDownload,
  onUpdateSettings,
  onNotify,
}) => {
  const { lang } = settings;
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);

  useEffect(() => {
    const onChange = () => setIsFullscreen(document.fullscreenElement === stageRef.current);
    document.addEventListener('fullscreenchange', onChange);
    return () => document.removeEventListener('fullscreenchange', onChange);
  }, []);

  const toggleFullscreen = () => {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else stageRef.current?.requestFullscreen().catch(() => {});
  };
  const [showControlsPanel, setShowControlsPanel] = useState(false);
  const win = useFloatingBox('multistation_player_window_v1', () => ({ top: 0, bottom: 0 }));
  useVideoSound(videoRef, settings.outputVolume, settings.outputDeviceId, `${open}:${video.videoUrl}`);
  const [videoSpeed, setVideoSpeed] = useState('1×');
  const [videoQuality, setVideoQuality] = useState(video.resolution || 'Auto');
  const [videoAudioTrack, setVideoAudioTrack] = useState(0);
  const [videoSubId, setVideoSubId] = useState(video.subtitleTracks[0]?.id ?? 'off');
  const [subSize, setSubSize] = useState<'sm' | 'md' | 'lg'>('md');

  useEffect(() => {
    setVideoQuality(video.resolution || 'Auto');
    setVideoAudioTrack(0);
    setVideoSubId(video.subtitleTracks[0]?.id ?? 'off');
  }, [video.id, video.resolution, video.subtitleTracks]);

  // Sync HTML5 video element for real local PC files
  useEffect(() => {
    const el = videoRef.current;
    if (!el || !open || !video.videoUrl) return;
    if (Math.abs(el.currentTime - positionSec) > 1.8) {
      try {
        el.currentTime = positionSec;
      } catch {
        // ignore seek before ready
      }
    }
  }, [positionSec, open, video.videoUrl]);

  useEffect(() => {
    const el = videoRef.current;
    if (!el || !open || !video.videoUrl) return;
    el.muted = muted;
    el.playbackRate = parseFloat(videoSpeed) || 1;
    if (isPlaying) {
      el.play().catch(() => {});
    } else {
      el.pause();
    }
  }, [isPlaying, muted, videoSpeed, open, video.videoUrl]);

  // Esc closes modal and stops playback; Space toggles play/pause; ArrowLeft/Right seek ±5s
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inInput =
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT');
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
        return;
      }
      if (inInput) return;
      if (e.key === ' ') {
        e.preventDefault();
        onTogglePlay();
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        onSeek(Math.max(0, positionSec - 5));
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        onSeek(Math.min(video.durationSec || 60, positionSec + 5));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose, onTogglePlay, onSeek, positionSec, video.durationSec]);

  if (!open) return null;

  const safeDur = Math.max(1, video.durationSec || 1);
  const currentSub = video.subtitleTracks.find((s) => s.id === videoSubId);
  const outputs = audioDevices.filter((d) => d.kind === 'audiooutput' && d.id !== 'os-audiooutput-default' && d.id.startsWith('os-'));

  return (
    <div
      data-player
      role="dialog"
      aria-modal="true"
      aria-label={video.title}
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/82 backdrop-blur-sm flex items-center justify-center p-2 sm:p-5"
    >
      <div
        ref={win.ref}
        style={win.style}
        {...win.pinchHandlers}
        data-testid="player-window"
        onClick={(e) => e.stopPropagation()}
        className="relative w-full max-w-5xl max-h-[94dvh] rounded-2xl overflow-hidden bg-[var(--bg-surface)] border border-[var(--border-strong)] shadow-2xl flex flex-col"
      >
        {/* Top bar */}
        <ResizeHandles start={win.startResize} ru={lang === 'ru'} />
        <div
          data-testid="player-title-bar"
          onPointerDown={win.startDrag}
          onDoubleClick={win.reset}
          className="px-4 py-3 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-x-3 gap-y-2 cursor-move touch-none select-none"
        >
          <div className="min-w-0 grow basis-40">
            <h2 className="text-sm font-semibold text-[var(--text-primary)] truncate">
              {video.title}
            </h2>
            <div className="text-[11px] text-[var(--text-muted)] truncate tabular-nums">
              {video.folder} · {videoQuality}
              {settings.showTechDetails ? ` · ${video.codec}` : ''}
              {video.sourceKind === 'remote' ? ` · ${video.sourceDevice}` : ''}
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-end ml-auto gap-1.5 shrink-0">
            <button
              type="button"
              onClick={onMinimizeToPip}
              className="ms-btn-secondary text-xs py-1.5 px-2.5"
              title={
                lang === 'ru'
                  ? 'Свернуть в мини-окно (картинка в картинке)'
                  : 'Minimize to Picture-in-Picture'
              }
            >
              <Icon name="pip" size={14} />
              <span className="hidden sm:inline">PiP</span>
            </button>
            <button
              type="button"
              onClick={() => setShowControlsPanel((v) => !v)}
              className={`ms-btn-secondary text-xs py-1.5 px-2.5 ${
                showControlsPanel ? 'border-[var(--accent)] text-[var(--accent)]' : ''
              }`}
              aria-label={lang === 'ru' ? 'Параметры' : 'Settings'}
            >
              <Icon name="sliders" size={14} />
              <span className="hidden sm:inline">
                {lang === 'ru' ? 'Дорожки' : 'Tracks'}
              </span>
            </button>
            {onShare && (
              <button
                type="button"
                data-testid="video-share"
                onClick={onShare}
                className="ms-btn-secondary text-xs py-1.5 px-2.5"
                title={lang === 'ru' ? 'Поделиться' : 'Share'}
                aria-label={lang === 'ru' ? 'Поделиться' : 'Share'}
              >
                <Icon name="share" size={14} />
                <span className="hidden sm:inline">{lang === 'ru' ? 'Поделиться' : 'Share'}</span>
              </button>
            )}
            {onDownload && (
              <button
                type="button"
                data-testid="video-download"
                onClick={onDownload}
                className="ms-btn-secondary text-xs py-1.5 px-2.5"
                title={lang === 'ru' ? 'Скачать' : 'Download'}
                aria-label={lang === 'ru' ? 'Скачать' : 'Download'}
              >
                <Icon name="download" size={14} />
                <span className="hidden sm:inline">{lang === 'ru' ? 'Скачать' : 'Download'}</span>
              </button>
            )}
            {onTrash && (
              <button
                type="button"
                data-testid="video-trash"
                onClick={onTrash}
                className="ms-btn-secondary text-xs py-1.5 px-2.5 text-[var(--status-danger)]"
                title={lang === 'ru' ? 'Удалить' : 'Delete'}
                aria-label={lang === 'ru' ? 'Удалить' : 'Delete'}
              >
                <Icon name="trash" size={14} />
                <span className="hidden sm:inline">{lang === 'ru' ? 'Удалить' : 'Delete'}</span>
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="ms-btn-secondary p-1.5"
              aria-label={lang === 'ru' ? 'Закрыть и остановить' : 'Close & stop'}
              title={lang === 'ru' ? 'Закрыть (Esc)' : 'Close (Esc)'}
            >
              <Icon name="x" size={16} />
            </button>
          </div>
        </div>

        {/* Body: Video Stage + Optional Track Drawer */}
        <div className="flex-1 min-h-0 flex flex-col lg:flex-row overflow-y-auto">
          <div ref={stageRef} className={`relative flex-1 touch-none ${win.sized ? 'min-h-0' : 'min-h-[240px] sm:min-h-[380px] aspect-[16/9]'} bg-black overflow-hidden select-none flex items-center justify-center`}>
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
                className="w-full h-full object-contain cursor-pointer"
              />
            ) : (
              <img
                src={video.poster}
                alt={video.title}
                referrerPolicy="no-referrer"
                onClick={onTogglePlay}
                className="w-full h-full object-cover cursor-pointer transition-transform duration-700"
                style={{
                  transform: isPlaying ? 'scale(1.02)' : 'scale(1)',
                  filter: isPlaying ? 'brightness(0.95)' : 'brightness(0.72)',
                }}
              />
            )}

            <div className="absolute inset-0 bg-gradient-to-t from-black/90 via-transparent to-black/20 pointer-events-none" />

            {/* Subtitle line */}
            {currentSub && currentSub.id !== 'off' && currentSub.sampleLine && (
              <div className="absolute bottom-20 sm:bottom-24 inset-x-4 flex justify-center pointer-events-none">
                <span
                  className={`px-3 py-1 rounded-md bg-black/75 text-white text-center leading-snug ${
                    subSize === 'sm'
                      ? 'text-xs'
                      : subSize === 'lg'
                        ? 'text-sm sm:text-lg'
                        : 'text-xs sm:text-sm'
                  }`}
                >
                  {currentSub.sampleLine}
                </span>
              </div>
            )}

            {/* Center subtle pause badge */}
            {!isPlaying && (
              <button
                type="button"
                onClick={onTogglePlay}
                className="absolute w-14 h-14 rounded-full bg-black/60 hover:bg-black/80 text-white border border-white/25 flex items-center justify-center cursor-pointer backdrop-blur-sm"
                aria-label="Play"
              >
                <Icon name="play" size={24} />
              </button>
            )}

            {/* Bottom controls */}
            <div className="absolute bottom-0 inset-x-0 p-3 sm:p-4 space-y-2">
              <div className="flex items-center gap-3 text-xs text-slate-200 tabular-nums">
                <span>{formatDuration(positionSec)}</span>
                <input
                  type="range"
                  min={0}
                  max={safeDur}
                  value={Math.min(safeDur, Math.floor(positionSec))}
                  onChange={(e) => onSeek(Number(e.target.value))}
                  className="ms-range flex-1"
                  aria-label={lang === 'ru' ? 'Перемотка видео' : 'Seek video'}
                />
                <span>{formatDuration(safeDur)}</span>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 text-white">
                <div className="flex items-center gap-1.5 sm:gap-2">
                  <button
                    type="button"
                    onClick={onTogglePlay}
                    className="w-9 h-9 rounded-xl bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center cursor-pointer"
                    aria-label={isPlaying ? 'Pause' : 'Play'}
                  >
                    <Icon name={isPlaying ? 'pause' : 'play'} size={16} />
                  </button>
                  <button
                    type="button"
                    onClick={() => onSeek(Math.max(0, positionSec - 15))}
                    className="px-2 py-1.5 rounded-lg bg-white/12 hover:bg-white/22 text-xs cursor-pointer tabular-nums"
                  >
                    −15s
                  </button>
                  <button
                    type="button"
                    onClick={() => onSeek(Math.min(safeDur, positionSec + 15))}
                    className="px-2 py-1.5 rounded-lg bg-white/12 hover:bg-white/22 text-xs cursor-pointer tabular-nums"
                  >
                    +15s
                  </button>
                  <VolumeControl
                    lang={lang}
                    volume={settings.outputVolume}
                    muted={muted}
                    onToggleMute={onToggleMute}
                    onVolume={(v) => onUpdateSettings({ outputVolume: v })}
                  />
                </div>

                <div className="flex items-center gap-2 text-xs">
                  <span className="hidden sm:inline text-slate-300 text-[11px]">
                    {lang === 'ru' ? 'Пробел / ←→ / Esc' : 'Space / ←→ / Esc'}
                  </span>
                  <span className="text-slate-200 tabular-nums">{videoSpeed}</span>
                  <button
                    type="button"
                    onClick={toggleFullscreen}
                    className="p-2 rounded-lg bg-white/12 hover:bg-white/22 cursor-pointer"
                    title={isFullscreen ? (lang === 'ru' ? 'Выйти из полноэкранного режима' : 'Exit full screen') : lang === 'ru' ? 'На весь экран' : 'Full screen'}
                    aria-label={isFullscreen ? (lang === 'ru' ? 'Выйти из полноэкранного режима' : 'Exit full screen') : lang === 'ru' ? 'На весь экран' : 'Full screen'}
                  >
                    <Icon name={isFullscreen ? 'minimize' : 'maximize'} size={14} />
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      setVideoSubId((cur) =>
                        cur === 'off' ? video.subtitleTracks[0]?.id ?? 'off' : 'off'
                      )
                    }
                    className={`px-2 py-1 rounded-md cursor-pointer inline-flex items-center gap-1 ${
                      videoSubId !== 'off'
                        ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                        : 'bg-white/12 text-white'
                    }`}
                  >
                    <Icon name="subtitles" size={14} />
                    <span>CC</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          {/* Optional side drawer for audio tracks, subtitles, quality, speed */}
          {showControlsPanel && (
            <aside className="lg:w-72 shrink-0 border-t lg:border-t-0 lg:border-l border-[var(--border-hairline)] p-4 space-y-4 bg-[var(--bg-elevated)]">
              <div className="space-y-1.5">
                <label className="text-xs text-[var(--text-secondary)] block">
                  {tr(lang, 'audioTrack')}
                </label>
                <select
                  value={videoAudioTrack}
                  onChange={(e) => setVideoAudioTrack(Number(e.target.value))}
                  className="ms-select text-xs"
                >
                  {video.audioTracks.map((track, idx) => (
                    <option key={track} value={idx}>
                      {track}
                    </option>
                  ))}
                </select>
              </div>

              <div className="space-y-1.5">
                <label className="text-xs text-[var(--text-secondary)] block">
                  {tr(lang, 'subtitles')}
                </label>
                <select
                  value={videoSubId}
                  onChange={(e) => setVideoSubId(e.target.value)}
                  className="ms-select text-xs"
                >
                  {video.subtitleTracks.map((sub) => (
                    <option key={sub.id} value={sub.id}>
                      {sub.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Размер субтитров' : 'Subtitle size'}
                </div>
                <div className="grid grid-cols-3 gap-1.5">
                  {(['sm', 'md', 'lg'] as const).map((sz) => (
                    <button
                      key={sz}
                      type="button"
                      onClick={() => setSubSize(sz)}
                      className={`py-1.5 rounded-lg text-xs font-medium cursor-pointer ${
                        subSize === sz
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                          : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {sz.toUpperCase()}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2.5">
                <div className="space-y-1">
                  <label className="text-xs text-[var(--text-secondary)] block">
                    {tr(lang, 'quality')}
                  </label>
                  <select
                    value={videoQuality}
                    onChange={(e) => setVideoQuality(e.target.value)}
                    className="ms-select text-xs"
                  >
                    <option value="Auto">{lang === 'ru' ? 'Авто' : 'Auto'}</option>
                    <option value="4K HDR">4K HDR</option>
                    <option value="1080p">1080p</option>
                    <option value="720p">720p</option>
                    <option value="Original">{lang === 'ru' ? 'Оригинал' : 'Original'}</option>
                  </select>
                </div>
                <div className="space-y-1">
                  <label className="text-xs text-[var(--text-secondary)] block">
                    {tr(lang, 'speed')}
                  </label>
                  <select
                    value={videoSpeed}
                    onChange={(e) => setVideoSpeed(e.target.value)}
                    className="ms-select text-xs"
                  >
                    <option value="0.5×">0.5×</option>
                    <option value="0.75×">0.75×</option>
                    <option value="1×">1×</option>
                    <option value="1.25×">1.25×</option>
                    <option value="1.5×">1.5×</option>
                    <option value="2×">2×</option>
                  </select>
                </div>
              </div>

              {/* Выбор вывода есть, только где платформа умеет его менять (в оболочке Android — нет). */}
              {canPickOutput() && (
                <div className="space-y-1">
                  <label className="text-xs text-[var(--text-secondary)] block">
                    {tr(lang, 'outputDeviceShort')}
                  </label>
                  <select
                    data-testid="video-output"
                    value={outputs.some((d) => d.id === settings.outputDeviceId) ? settings.outputDeviceId : ''}
                    onChange={(e) => {
                      const chosen = outputs.find((d) => d.id === e.target.value);
                      onUpdateSettings({ outputDeviceId: e.target.value });
                      onNotify(
                        lang === 'ru'
                          ? `Вывод звука: ${chosen?.label ?? 'как в системе'}`
                          : `Audio output: ${chosen?.label ?? 'system default'}`
                      );
                    }}
                    className="ms-select text-xs"
                  >
                    <option value="">{lang === 'ru' ? 'Как в системе' : 'System default'}</option>
                    {outputs.map((dev) => (
                      <option key={dev.id} value={dev.id}>
                        {dev.label}
                      </option>
                    ))}
                  </select>
                  {!outputs.length && (
                    <p className="text-[11px] text-[var(--text-muted)]">
                      {lang === 'ru'
                        ? 'Браузер не называет другие устройства без доступа к микрофону. Переключить звук можно в системе.'
                        : 'The browser does not list other devices without microphone access. Switch output in the system.'}
                    </p>
                  )}
                </div>
              )}
            </aside>
          )}
        </div>
      </div>
    </div>
  );
};
