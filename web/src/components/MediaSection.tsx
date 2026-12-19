import React, { useEffect, useState } from 'react';
import {
  AppSettings,
  AudioDeviceOption,
  CodecPlugin,
  ExternalStream,
  MediaTab,
  MusicTrack,
  PhotoItem,
  VideoItem,
} from '../types';
import { LocalMediaPanel } from './LocalMediaPanel';
import { tr } from '../i18n';
import { Icon } from './Icons';

interface MediaSectionProps {
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  activeTab: MediaTab;
  onChangeTab: (tab: MediaTab) => void;
  photos: PhotoItem[];
  videos: VideoItem[];
  tracks: MusicTrack[];
  streams: ExternalStream[];
  plugins: CodecPlugin[];
  currentTrackId: string;
  isMusicPlaying: boolean;
  musicProgressSec: number;
  eqPreset: string;
  bassBoost: boolean;
  activeVideoId: string;
  onSelectVideo: (id: string) => void;
  onOpenPhoto: (index: number) => void;
  onTogglePhotoShare: (id: string) => void;
  onToggleMusicPlay: (trackId?: string) => void;
  onSeekMusic: (sec: number) => void;
  onNextTrack: () => void;
  onPrevTrack: () => void;
  onOpenAudioSettings: () => void;
  onOpenOrganizer: (domain: 'media' | 'documents') => void;
  onAddStream: (title: string, url: string) => void;
  onDeleteStream: (id: string) => void;
  onTogglePlugin: (id: string) => void;
  onUpdateMediaSettings: (patch: Partial<AppSettings>) => void;
  onNotify: (msg: string) => void;
  onOpenPhotoFrame: () => void;
  mediaPauseSignal?: number;
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, '0')}`;
}

export const MediaSection: React.FC<MediaSectionProps> = ({
  settings,
  audioDevices,
  activeTab,
  onChangeTab,
  photos,
  videos,
  tracks,
  streams,
  plugins,
  currentTrackId,
  isMusicPlaying,
  musicProgressSec,
  eqPreset,
  bassBoost,
  activeVideoId,
  onSelectVideo,
  onOpenPhoto,
  onTogglePhotoShare,
  onToggleMusicPlay,
  onSeekMusic,
  onNextTrack,
  onPrevTrack,
  onOpenAudioSettings,
  onOpenOrganizer,
  onAddStream,
  onDeleteStream,
  onTogglePlugin,
  onUpdateMediaSettings,
  onNotify,
  onOpenPhotoFrame,
  mediaPauseSignal = 0,
}) => {
  const { lang, showTechDetails } = settings;
  const [showLocalSettings, setShowLocalSettings] = useState(false);

  // Photo album filter, search & favorites
  const [albumFilter, setAlbumFilter] = useState<string>('all');
  const [mediaQuery, setMediaQuery] = useState('');
  const [favoriteIds, setFavoriteIds] = useState<string[]>(['ph-1', 'vid-1', 'tr-1']);
  const [sleepTimerMin, setSleepTimerMin] = useState<number>(0);

  const toggleFavorite = (id: string) => {
    setFavoriteIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const albums = Array.from(new Set(photos.map((p) => p.album)));
  const q = mediaQuery.trim().toLowerCase();
  const filteredPhotos = photos.filter((p) => {
    const matchAlbum =
      albumFilter === 'all'
        ? true
        : albumFilter === 'favorites'
          ? favoriteIds.includes(p.id)
          : p.album === albumFilter;
    const matchQuery =
      !q ||
      p.title.toLowerCase().includes(q) ||
      p.album.toLowerCase().includes(q);
    return matchAlbum && matchQuery;
  });

  // Video player interactive state
  const activeVideo = videos.find((v) => v.id === activeVideoId) ?? videos[0];
  const [videoPlaying, setVideoPlaying] = useState(true);
  const [videoPos, setVideoPos] = useState(activeVideo?.progressSec ?? 842);
  const [videoSpeed, setVideoSpeed] = useState('1×');
  const [videoQuality, setVideoQuality] = useState('4K HDR');
  const [videoAudioTrack, setVideoAudioTrack] = useState(0);
  const [videoSubId, setVideoSubId] = useState('ru');
  const [subSize, setSubSize] = useState<'sm' | 'md' | 'lg'>('md');
  const [showVideoSettings, setShowVideoSettings] = useState(true);
  const [contextMenuItem, setContextMenuItem] = useState<{
    x: number;
    y: number;
    title: string;
  } | null>(null);

  // External stream form
  const [streamTitle, setStreamTitle] = useState('');
  const [streamUrl, setStreamUrl] = useState('');

  useEffect(() => {
    if (activeVideo) {
      setVideoPos(activeVideo.progressSec);
      setVideoAudioTrack(0);
    }
  }, [activeVideo?.id]);

  useEffect(() => {
    if (mediaPauseSignal > 0) {
      setVideoPlaying(false);
    }
  }, [mediaPauseSignal]);

  useEffect(() => {
    if (activeTab !== 'video' || !videoPlaying || !activeVideo) return;
    const rate = parseFloat(videoSpeed) || 1;
    const id = window.setInterval(() => {
      setVideoPos((p) => (p + rate >= activeVideo.durationSec ? 0 : p + rate));
    }, 1000);
    return () => window.clearInterval(id);
  }, [activeTab, videoPlaying, videoSpeed, activeVideo]);

  const activeTrack = tracks.find((t) => t.id === currentTrackId) ?? tracks[0];
  const currentSub = activeVideo?.subtitleTracks.find((s) => s.id === videoSubId);

  const tabs: { id: MediaTab; icon: 'photo' | 'film' | 'music' | 'radio' | 'plug'; label: string }[] = [
    { id: 'photos', icon: 'photo', label: tr(lang, 'tabPhotos') },
    { id: 'video', icon: 'film', label: tr(lang, 'tabVideo') },
    { id: 'music', icon: 'music', label: tr(lang, 'tabMusic') },
    { id: 'streams', icon: 'radio', label: tr(lang, 'tabStreams') },
    { id: 'plugins', icon: 'plug', label: tr(lang, 'tabPlugins') },
  ];

  const handleAddStreamSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!streamUrl.trim()) return;
    onAddStream(streamTitle.trim() || streamUrl.trim(), streamUrl.trim());
    setStreamTitle('');
    setStreamUrl('');
  };

  return (
    <div
      className="space-y-5"
      onClick={() => {
        if (contextMenuItem) setContextMenuItem(null);
      }}
    >
      {/* Header + Local Media Settings Button */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {tr(lang, 'mediaTitle')}
          </h1>
          <p className="text-sm text-[var(--text-secondary)]">
            {tr(lang, 'mediaDesc')}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2 self-start">
          <button
            type="button"
            onClick={() => setShowLocalSettings((v) => !v)}
            className="ms-btn-secondary text-xs"
          >
            <Icon name="sliders" size={15} />
            <span>{tr(lang, 'mediaSettings')}</span>
          </button>
        </div>
      </div>

      {(activeTab === 'video' || activeTab === 'music') && (
        <div className="space-y-4">
          <LocalMediaPanel kind={activeTab === 'video' ? 'video' : 'audio'} lang={lang} />
          {((activeTab === 'video' && !activeVideo) ||
            (activeTab === 'music' && !activeTrack)) && (
            <div className="py-8 text-center text-sm text-[var(--text-muted)] border border-dashed border-[var(--border-hairline)] rounded-xl">
              {lang === 'ru'
                ? 'Демо-медиатека отключена. Найденные на этом компьютере файлы доступны в панели локальных медиа выше.'
                : 'Demo library is disabled. Files found on this computer are available in the local media panel above.'}
            </div>
          )}
        </div>
      )}

      {/* Per-section Media Settings Panel (synced with global Audio Output settings) */}
      {showLocalSettings && (
        <div className="ms-card p-5 grid grid-cols-1 md:grid-cols-3 gap-4">
          <div className="space-y-1.5">
            <label className="text-xs font-medium text-[var(--text-secondary)] block">
              {tr(lang, 'openModeLabel')}
            </label>
            <select
              value={settings.mediaOpenMode}
              onChange={(e) =>
                onUpdateMediaSettings({
                  mediaOpenMode: e.target.value as AppSettings['mediaOpenMode'],
                })
              }
              className="ms-select text-sm"
            >
              <option value="internal">{tr(lang, 'openInternal')}</option>
              <option value="external">{tr(lang, 'openExternal')}</option>
              <option value="ask">{tr(lang, 'openAsk')}</option>
            </select>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-medium text-[var(--text-secondary)] block">
              {tr(lang, 'outputDeviceShort')}
            </label>
            <select
              value={settings.outputDeviceId}
              onChange={(e) => {
                const chosen = audioDevices.find((d) => d.id === e.target.value);
                onUpdateMediaSettings({ outputDeviceId: e.target.value });
                if (chosen) {
                  onNotify(
                    lang === 'ru'
                      ? `Вывод звука для медиа: ${chosen.label}`
                      : `Media audio output: ${chosen.label}`
                  );
                }
              }}
              className="ms-select text-sm"
            >
              {audioDevices
                .filter((d) => d.kind === 'audiooutput')
                .map((dev) => (
                  <option key={dev.id} value={dev.id}>
                    {dev.label}
                  </option>
                ))}
            </select>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-medium text-[var(--text-secondary)] block">
              {lang === 'ru'
                ? `Лимит скорости (${settings.speedLimitMbps === 0 ? 'без лимита' : `${settings.speedLimitMbps} Мбит/с`})`
                : `Speed cap (${settings.speedLimitMbps === 0 ? 'Unlimited' : `${settings.speedLimitMbps} Mbps`})`}
            </label>
            <input
              type="range"
              min={0}
              max={100}
              step={5}
              value={settings.speedLimitMbps}
              onChange={(e) =>
                onUpdateMediaSettings({ speedLimitMbps: Number(e.target.value) })
              }
              className="ms-range w-full mt-2"
            />
          </div>

          <div className="md:col-span-3 pt-3 border-t border-[var(--border-hairline)] grid grid-cols-1 md:grid-cols-2 gap-3">
            <label className="flex items-start gap-2.5 text-xs text-[var(--text-secondary)] cursor-pointer p-2.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
              <input
                type="checkbox"
                checked={settings.phoneWifiAutoBackup}
                onChange={(e) => {
                  onUpdateMediaSettings({ phoneWifiAutoBackup: e.target.checked });
                  onNotify(
                    e.target.checked
                      ? lang === 'ru'
                        ? 'Автосбор новых фото/видео с телефонов семьи по Wi-Fi включён'
                        : 'Family phone Wi-Fi photo/video auto-backup enabled'
                      : lang === 'ru'
                        ? 'Автосбор фото с телефонов приостановлен'
                        : 'Phone Wi-Fi auto-backup paused'
                  );
                }}
                className="accent-[var(--accent)] mt-0.5"
              />
              <span>
                <span className="font-semibold text-[var(--text-primary)] block">
                  {lang === 'ru'
                    ? 'Автосбор фото с телефонов по домашнему Wi-Fi'
                    : 'Auto-backup phone photos over home Wi-Fi'}
                </span>
                <span className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Новые кадры копируются на домашний ПК и раскладываются по шаблону без облаков.'
                    : 'New camera shots sync directly to your home PC and follow your organizer template.'}
                </span>
              </span>
            </label>

            <label className="flex items-start gap-2.5 text-xs text-[var(--text-secondary)] cursor-pointer p-2.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
              <input
                type="checkbox"
                checked={settings.thumbnailCacheEnabled}
                onChange={(e) => {
                  onUpdateMediaSettings({ thumbnailCacheEnabled: e.target.checked });
                  onNotify(
                    e.target.checked
                      ? lang === 'ru'
                        ? 'Локальный кэш миниатюр (WebP) включён для быстрой галереи'
                        : 'Local WebP thumbnail cache enabled'
                      : lang === 'ru'
                        ? 'Кэш миниатюр отключён'
                        : 'Thumbnail cache disabled'
                  );
                }}
                className="accent-[var(--accent)] mt-0.5"
              />
              <span>
                <span className="font-semibold text-[var(--text-primary)] block">
                  {lang === 'ru'
                    ? 'Локальные миниатюры для больших галерей'
                    : 'Local thumbnail cache for large galleries'}
                </span>
                <span className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Узел хранит лёгкие превью, чтобы 10 000+ фото мгновенно открывались на смартфоне.'
                    : 'Node pre-generates lightweight previews so 10,000+ photos open smoothly on phones.'}
                </span>
              </span>
            </label>
          </div>
        </div>
      )}

      {/* Segmented Navigation Tabs + Quick Media Search */}
      <div className="flex flex-col md:flex-row md:items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1 p-1 rounded-xl bg-[var(--bg-subtle)] w-fit max-w-full">
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => onChangeTab(tab.id)}
              className={`px-3.5 py-2 rounded-lg text-xs font-medium inline-flex items-center gap-2 transition-colors whitespace-nowrap cursor-pointer ${
                activeTab === tab.id
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              <Icon name={tab.icon} size={15} />
              <span>{tab.label}</span>
            </button>
          ))}
        </div>

        <div className="relative w-full md:w-64">
          <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
            <Icon name="search" size={14} />
          </span>
          <input
            type="search"
            value={mediaQuery}
            onChange={(e) => setMediaQuery(e.target.value)}
            placeholder={
              lang === 'ru'
                ? 'Поиск фото, видео, треков...'
                : 'Search photos, video, tracks...'
            }
            className="ms-input pl-9 py-1.5 text-xs"
          />
        </div>
      </div>

      {/* TAB 1: PHOTOS GALLERY */}
      {activeTab === 'photos' && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                onClick={onOpenPhotoFrame}
                className="px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]"
              >
                {lang === 'ru' ? 'Фоторамка' : 'Photo frame'}
              </button>
              <button
                type="button"
                onClick={() => setAlbumFilter('all')}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
                  albumFilter === 'all'
                    ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                    : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
                }`}
              >
                {lang === 'ru' ? `Все фото (${photos.length})` : `All Photos (${photos.length})`}
              </button>
              <button
                type="button"
                onClick={() => setAlbumFilter('favorites')}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
                  albumFilter === 'favorites'
                    ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                    : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
                }`}
              >
                ★ {lang === 'ru' ? 'Избранное' : 'Favorites'}
              </button>
              {albums.map((alb) => (
                <button
                  key={alb}
                  type="button"
                  onClick={() => setAlbumFilter(alb)}
                  className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
                    albumFilter === alb
                      ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                      : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
                  }`}
                >
                  {alb}
                </button>
              ))}
            </div>
            <span className="text-xs text-[var(--text-muted)]">
              {lang === 'ru'
                ? 'Нажмите на снимок для просмотра с зумом и поворотом'
                : 'Click any photo to open fullscreen zoom & gallery viewer'}
            </span>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-5">
            {filteredPhotos.length === 0 && (
              <div className="sm:col-span-2 lg:col-span-3 py-10 text-center text-sm text-[var(--text-muted)] border border-dashed border-[var(--border-hairline)] rounded-xl">
                {lang === 'ru'
                  ? 'Фотографий пока нет. Настройте папки фоторамки — снимки появятся здесь автоматически.'
                  : 'No photos yet. Configure photo-frame folders and pictures will appear here automatically.'}
              </div>
            )}
            {filteredPhotos.map((photo) => {
              const globalIdx = photos.findIndex((p) => p.id === photo.id);
              return (
                <article
                  key={photo.id}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setContextMenuItem({ x: e.clientX, y: e.clientY, title: photo.title });
                  }}
                  className="ms-card overflow-hidden flex flex-col group"
                >
                  <button
                    type="button"
                    onClick={() => onOpenPhoto(globalIdx)}
                    className="relative aspect-[4/3] w-full overflow-hidden bg-[var(--bg-input)] cursor-pointer text-left"
                  >
                    <img
                      src={photo.src}
                      alt={photo.title}
                      referrerPolicy="no-referrer"
                      className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                    />
                    <div className="absolute inset-0 bg-gradient-to-t from-black/60 via-transparent to-transparent opacity-0 group-hover:opacity-100 transition-opacity flex items-end p-3">
                      <span className="text-xs font-medium text-white inline-flex items-center gap-1.5">
                        <Icon name="zoom-in" size={14} />
                        <span>{lang === 'ru' ? 'Открыть во весь экран' : 'Open Lightbox'}</span>
                      </span>
                    </div>
                  </button>

                  <div className="p-4 flex-1 flex flex-col justify-between gap-3">
                    <div>
                      <h3 className="text-sm font-semibold text-[var(--text-primary)]">
                        {photo.title}
                      </h3>
                      <div className="mt-1 text-xs text-[var(--text-muted)] tabular-nums">
                        {photo.album} · {photo.date} · {photo.size}
                      </div>
                      {showTechDetails && (
                        <div className="mt-1 text-[11px] font-mono text-[var(--text-muted)] truncate">
                          {photo.dimensions} · {photo.camera}
                        </div>
                      )}
                    </div>

                    <div className="pt-2.5 border-t border-[var(--border-hairline)] flex items-center justify-between gap-2 text-xs">
                      <button
                        type="button"
                        onClick={() => onTogglePhotoShare(photo.id)}
                        className="inline-flex items-center gap-1.5 font-medium cursor-pointer transition-colors"
                        style={{
                          color: photo.sharedWithFamily
                            ? 'var(--status-ok)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        <Icon name="share" size={14} />
                        <span>
                          {photo.sharedWithFamily
                            ? lang === 'ru'
                              ? 'Открыто семье'
                              : 'Shared with family'
                            : lang === 'ru'
                              ? 'Только локально'
                              : 'Private on node'}
                        </span>
                      </button>

                      <button
                        type="button"
                        onClick={() => onOpenPhoto(globalIdx)}
                        className="text-[var(--accent)] font-medium hover:underline cursor-pointer"
                      >
                        {lang === 'ru' ? 'Смотреть' : 'View'}
                      </button>
                    </div>
                  </div>
                </article>
              );
            })}
          </div>
        </div>
      )}

      {/* TAB 2: VIDEO PLAYER IN ACTION */}
      {activeTab === 'video' && activeVideo && (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
          {/* Main Cinema Player */}
          <div className="xl:col-span-8 ms-card overflow-hidden">
            <div
              className="relative min-h-[245px] sm:min-h-0 aspect-[16/9] bg-black overflow-hidden select-none"
              onContextMenu={(e) => {
                e.preventDefault();
                setContextMenuItem({ x: e.clientX, y: e.clientY, title: activeVideo.title });
              }}
            >
              <img
                src={activeVideo.poster}
                alt={activeVideo.title}
                referrerPolicy="no-referrer"
                className="w-full h-full object-cover transition-transform duration-700"
                style={{
                  transform: videoPlaying ? 'scale(1.03)' : 'scale(1)',
                  filter: videoPlaying ? 'brightness(0.95)' : 'brightness(0.75)',
                }}
              />
              <div className="absolute inset-0 bg-gradient-to-t from-black/90 via-black/15 to-black/45" />

              {/* Top overlay title & quality */}
              <div className="absolute top-0 inset-x-0 p-2.5 sm:p-4 flex items-start justify-between gap-2 sm:gap-3 text-white">
                <div className="min-w-0">
                  <div className="text-xs sm:text-base font-semibold truncate">
                    {activeVideo.title}
                  </div>
                  <div className="text-[11px] sm:text-xs text-slate-300 truncate">
                    {activeVideo.sourceDevice} · {videoQuality} · {activeVideo.codec}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setShowVideoSettings((v) => !v)}
                  className="px-2 py-1 sm:px-2.5 sm:py-1.5 rounded-lg bg-black/55 hover:bg-black/75 text-xs text-white inline-flex items-center gap-1.5 cursor-pointer border border-white/15 shrink-0"
                >
                  <Icon name="settings" size={14} />
                  <span className="hidden sm:inline">{lang === 'ru' ? 'Настройки' : 'Controls'}</span>
                </button>
              </div>

              {/* Active Subtitle Preview Line */}
              {currentSub && currentSub.id !== 'off' && currentSub.sampleLine && (
                <div className="absolute bottom-20 sm:bottom-24 inset-x-3 sm:inset-x-6 flex justify-center pointer-events-none">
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

              {/* Bottom Player Controls */}
              <div className="absolute bottom-0 inset-x-0 p-2.5 sm:p-4 space-y-2">
                <div className="flex items-center gap-3 text-xs text-slate-200 tabular-nums">
                  <span>{formatDuration(videoPos)}</span>
                  <input
                    type="range"
                    min={0}
                    max={activeVideo.durationSec}
                    value={Math.floor(videoPos)}
                    onChange={(e) => setVideoPos(Number(e.target.value))}
                    className="ms-range flex-1"
                    aria-label="Seek video"
                  />
                  <span>{formatDuration(activeVideo.durationSec)}</span>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-white">
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setVideoPlaying((p) => !p)}
                      className="w-9 h-9 rounded-lg bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center cursor-pointer"
                      aria-label={videoPlaying ? 'Pause' : 'Play'}
                    >
                      <Icon name={videoPlaying ? 'pause' : 'play'} size={16} />
                    </button>
                    <button
                      type="button"
                      onClick={() => setVideoPos((p) => Math.max(0, p - 15))}
                      className="px-2.5 py-1.5 rounded-lg bg-white/10 hover:bg-white/20 text-xs cursor-pointer tabular-nums"
                    >
                      −15s
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        setVideoPos((p) => Math.min(activeVideo.durationSec, p + 15))
                      }
                      className="px-2.5 py-1.5 rounded-lg bg-white/10 hover:bg-white/20 text-xs cursor-pointer tabular-nums"
                    >
                      +15s
                    </button>
                  </div>

                  <div className="flex items-center gap-2 text-xs">
                    <span className="text-slate-300 tabular-nums">{videoSpeed}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setVideoSubId((cur) => (cur === 'off' ? 'ru' : 'off'))
                      }
                      className={`px-2 py-1 rounded-md cursor-pointer inline-flex items-center gap-1 ${
                        videoSubId !== 'off'
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                          : 'bg-white/10 text-white'
                      }`}
                    >
                      <Icon name="subtitles" size={14} />
                      <span>CC</span>
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        onNotify(
                          lang === 'ru'
                            ? 'Включён режим внешнего окна / полноэкранного плеера'
                            : 'Fullscreen / external player mode triggered'
                        )
                      }
                      className="p-1.5 rounded-md bg-white/10 hover:bg-white/20 cursor-pointer"
                      title="Fullscreen"
                    >
                      <Icon name="maximize" size={14} />
                    </button>
                  </div>
                </div>
              </div>
            </div>

            {/* Video List below player */}
            <div className="p-4 border-t border-[var(--border-hairline)] flex flex-col sm:flex-row gap-3">
              {videos.map((v) => (
                <button
                  key={v.id}
                  type="button"
                  onClick={() => onSelectVideo(v.id)}
                  className={`flex-1 p-3 rounded-xl border text-left flex items-center gap-3 transition-colors cursor-pointer ${
                    v.id === activeVideo.id
                      ? 'bg-[var(--bg-active)] border-[var(--accent)]/40'
                      : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                  }`}
                >
                  <img
                    src={v.poster}
                    alt={v.title}
                    referrerPolicy="no-referrer"
                    className="w-16 h-11 rounded-md object-cover shrink-0"
                  />
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                      {v.title}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
                      {v.resolution} · {v.size} · {formatDuration(v.durationSec)}
                    </div>
                  </div>
                </button>
              ))}
            </div>
          </div>

          {/* Right Panel: Playback & Track Settings */}
          {showVideoSettings && (
            <aside className="xl:col-span-4 ms-card p-5 space-y-4">
              <div className="font-semibold text-sm text-[var(--text-primary)]">
                {lang === 'ru' ? 'Параметры воспроизведения' : 'Playback Settings'}
              </div>

              <div className="space-y-1.5">
                <label className="text-xs text-[var(--text-secondary)] block">
                  {tr(lang, 'audioTrack')}
                </label>
                <select
                  value={videoAudioTrack}
                  onChange={(e) => setVideoAudioTrack(Number(e.target.value))}
                  className="ms-select text-xs"
                >
                  {activeVideo.audioTracks.map((track, idx) => (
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
                  {activeVideo.subtitleTracks.map((sub) => (
                    <option key={sub.id} value={sub.id}>
                      {sub.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Размер субтитров' : 'Subtitle Size'}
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
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {sz === 'sm' ? 'S' : sz === 'md' ? 'M' : 'L'}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="space-y-1.5">
                  <label className="text-xs text-[var(--text-secondary)] block">
                    {tr(lang, 'quality')}
                  </label>
                  <select
                    value={videoQuality}
                    onChange={(e) => setVideoQuality(e.target.value)}
                    className="ms-select text-xs"
                  >
                    <option value="Auto">Auto</option>
                    <option value="4K HDR">4K HDR</option>
                    <option value="1080p">1080p</option>
                    <option value="720p">720p</option>
                    <option value="Original">Original</option>
                  </select>
                </div>

                <div className="space-y-1.5">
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

              <div className="space-y-1.5">
                <label className="text-xs text-[var(--text-secondary)] block">
                  {tr(lang, 'outputDeviceShort')}
                </label>
                <select
                  value={settings.outputDeviceId}
                  onChange={(e) => {
                    const chosen = audioDevices.find((d) => d.id === e.target.value);
                    onUpdateMediaSettings({ outputDeviceId: e.target.value });
                    if (chosen) {
                      onNotify(
                        lang === 'ru'
                          ? `Звук видео переключён на: ${chosen.label}`
                          : `Video audio output switched to: ${chosen.label}`
                      );
                    }
                  }}
                  className="ms-select text-xs"
                >
                  {audioDevices
                    .filter((d) => d.kind === 'audiooutput')
                    .map((dev) => (
                      <option key={dev.id} value={dev.id}>
                        {dev.label}
                      </option>
                    ))}
                </select>
              </div>

              <div className="pt-3 border-t border-[var(--border-hairline)] flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() =>
                    onNotify(
                      lang === 'ru'
                        ? `Ссылка HTTP Range скопирована для «${activeVideo.title}»`
                        : `HTTP Range stream link copied for "${activeVideo.title}"`
                    )
                  }
                  className="ms-btn-secondary text-xs flex-1"
                >
                  <Icon name="copy" size={14} />
                  <span>{tr(lang, 'copyLink')}</span>
                </button>
                <button
                  type="button"
                  onClick={() =>
                    onNotify(
                      lang === 'ru'
                        ? 'Открытие во внешнем плеере mpv (временный токен сессии)'
                        : 'Opening in external mpv player (temporary stream token)'
                    )
                  }
                  className="ms-btn-secondary text-xs flex-1"
                >
                  <Icon name="maximize" size={14} />
                  <span>mpv</span>
                </button>
              </div>
            </aside>
          )}
        </div>
      )}

      {/* TAB 3: CLEAN MUSIC PLAYER + QUEUE (EQ & Output open from Settings) */}
      {activeTab === 'music' && activeTrack && (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
          {/* Now Playing */}
          <div className="xl:col-span-7 ms-card p-6 space-y-6">
            <div className="flex flex-col sm:flex-row items-center sm:items-start gap-5">
              <img
                src={activeTrack.cover}
                alt={activeTrack.title}
                referrerPolicy="no-referrer"
                className="w-40 h-40 rounded-2xl object-cover border border-[var(--border-hairline)] shrink-0 shadow-md"
              />
              <div className="flex-1 min-w-0 w-full space-y-3.5 text-center sm:text-left">
                <div>
                  <div className="text-xs text-[var(--accent)] font-medium">
                    {activeTrack.format} · {activeTrack.bitrate}
                  </div>
                  <h2 className="text-xl font-semibold text-[var(--text-primary)] truncate mt-0.5">
                    {activeTrack.title}
                  </h2>
                  <p className="text-sm text-[var(--text-secondary)]">
                    {activeTrack.artist} · {activeTrack.album}
                  </p>
                </div>

                {/* Scrubber */}
                <div className="space-y-1">
                  <input
                    type="range"
                    min={0}
                    max={activeTrack.durationSec}
                    value={Math.floor(musicProgressSec)}
                    onChange={(e) => onSeekMusic(Number(e.target.value))}
                    className="ms-range w-full"
                    aria-label="Seek audio"
                  />
                  <div className="flex justify-between text-xs text-[var(--text-muted)] tabular-nums">
                    <span>{formatDuration(musicProgressSec)}</span>
                    <span>{formatDuration(activeTrack.durationSec)}</span>
                  </div>
                </div>

                {/* Transport controls */}
                <div className="flex items-center justify-center sm:justify-start gap-2.5">
                  <button
                    type="button"
                    onClick={onPrevTrack}
                    className="ms-btn-secondary p-2.5"
                    aria-label="Previous track"
                  >
                    <Icon name="skip-prev" size={16} />
                  </button>
                  <button
                    type="button"
                    onClick={() => onToggleMusicPlay()}
                    className="ms-btn-primary px-5 py-2.5 text-sm"
                  >
                    <Icon name={isMusicPlaying ? 'pause' : 'play'} size={16} />
                    <span>
                      {isMusicPlaying
                        ? lang === 'ru'
                          ? 'Пауза'
                          : 'Pause'
                        : lang === 'ru'
                          ? 'Слушать'
                          : 'Play'}
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={onNextTrack}
                    className="ms-btn-secondary p-2.5"
                    aria-label="Next track"
                  >
                    <Icon name="skip-next" size={16} />
                  </button>

                  <button
                    type="button"
                    onClick={() => toggleFavorite(activeTrack.id)}
                    className={`ms-btn-secondary px-3 py-2 text-xs ${
                      favoriteIds.includes(activeTrack.id)
                        ? 'border-[var(--accent)] text-[var(--accent)]'
                        : ''
                    }`}
                    title={lang === 'ru' ? 'В избранное' : 'Favorite'}
                  >
                    {favoriteIds.includes(activeTrack.id) ? '★' : '☆'}
                  </button>

                  <button
                    type="button"
                    onClick={() => {
                      const cycle = [0, 15, 30, 60];
                      const next =
                        cycle[(cycle.indexOf(sleepTimerMin) + 1) % cycle.length];
                      setSleepTimerMin(next);
                      onNotify(
                        next === 0
                          ? lang === 'ru'
                            ? 'Таймер сна музыки выключен'
                            : 'Music sleep timer off'
                          : lang === 'ru'
                            ? `Таймер сна: музыка остановится через ${next} мин`
                            : `Sleep timer set for ${next} min`
                      );
                    }}
                    className={`ms-btn-secondary px-3 py-2 text-xs ${
                      sleepTimerMin > 0 ? 'border-[var(--accent)] text-[var(--accent)]' : ''
                    }`}
                  >
                    <Icon name="moon" size={13} />
                    <span>
                      {sleepTimerMin > 0
                        ? `${sleepTimerMin} ${lang === 'ru' ? 'мин' : 'm'}`
                        : lang === 'ru'
                          ? 'Таймер сна'
                          : 'Sleep'}
                    </span>
                  </button>

                  <button
                    type="button"
                    onClick={() =>
                      onNotify(
                        lang === 'ru'
                          ? `Трек «${activeTrack.title}» отправлен в семейный чат`
                          : `Track "${activeTrack.title}" shared to family chat`
                      )
                    }
                    className="ms-btn-ghost px-2.5 py-2 text-xs"
                    title={lang === 'ru' ? 'Отправить в семейный чат' : 'Share to family chat'}
                  >
                    <Icon name="share" size={14} />
                  </button>
                </div>
              </div>
            </div>

            {/* Clean Footer Bar: Shared Output Device + Link to Equalizer in Settings */}
            <div className="pt-4 border-t border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-center gap-2 min-w-0 flex-1">
                <Icon name="headphones" size={15} className="text-[var(--accent)]" />
                <select
                  value={settings.outputDeviceId}
                  onChange={(e) => {
                    const chosen = audioDevices.find((d) => d.id === e.target.value);
                    onUpdateMediaSettings({ outputDeviceId: e.target.value });
                    if (chosen) {
                      onNotify(
                        lang === 'ru'
                          ? `Вывод музыки переключён на: ${chosen.label}`
                          : `Music output switched to: ${chosen.label}`
                      );
                    }
                  }}
                  className="ms-select py-1.5 text-xs flex-1 max-w-xs"
                  aria-label={tr(lang, 'outputDeviceShort')}
                >
                  {audioDevices
                    .filter((d) => d.kind === 'audiooutput')
                    .map((dev) => (
                      <option key={dev.id} value={dev.id}>
                        {dev.label}
                      </option>
                    ))}
                </select>
              </div>

              <button
                type="button"
                onClick={onOpenAudioSettings}
                className="ms-btn-secondary text-xs self-start sm:self-auto"
              >
                <Icon name="sliders" size={14} />
                <span>
                  {tr(lang, 'eqSettingsBtn')} · {eqPreset}
                  {bassBoost ? ' + Bass' : ''}
                </span>
              </button>
            </div>
          </div>

          {/* Right: Queue */}
          <aside className="xl:col-span-5 ms-card p-5 space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-[var(--text-primary)]">
                {tr(lang, 'queueTitle')}
              </h3>
              <span className="text-xs text-[var(--text-muted)] tabular-nums">
                {tracks.length} {lang === 'ru' ? 'треков' : 'tracks'}
              </span>
            </div>

            <div className="divide-y divide-[var(--border-hairline)]">
              {tracks.map((track) => {
                const isCurrent = track.id === activeTrack.id;
                return (
                  <button
                    key={track.id}
                    type="button"
                    onClick={() => onToggleMusicPlay(track.id)}
                    className={`w-full py-3 px-2.5 rounded-lg flex items-center justify-between gap-3 text-left transition-colors cursor-pointer ${
                      isCurrent ? 'bg-[var(--bg-active)]' : 'hover:bg-[var(--bg-hover)]'
                    }`}
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <img
                        src={track.cover}
                        alt={track.title}
                        referrerPolicy="no-referrer"
                        className="w-10 h-10 rounded-md object-cover shrink-0"
                      />
                      <div className="min-w-0">
                        <div
                          className={`text-sm font-medium truncate ${
                            isCurrent
                              ? 'text-[var(--accent)]'
                              : 'text-[var(--text-primary)]'
                          }`}
                        >
                          {track.title}
                        </div>
                        <div className="text-xs text-[var(--text-muted)] truncate">
                          {track.artist} · {track.format}
                        </div>
                      </div>
                    </div>
                    <span className="text-xs text-[var(--text-muted)] tabular-nums shrink-0">
                      {formatDuration(track.durationSec)}
                    </span>
                  </button>
                );
              })}
            </div>
          </aside>
        </div>
      )}

      {/* TAB 4: EXTERNAL STREAMS & PLAYLISTS */}
      {activeTab === 'streams' && (
        <div className="space-y-5">
          <form onSubmit={handleAddStreamSubmit} className="ms-card p-5 space-y-3">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'addStream')}
            </div>
            <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
              <input
                type="text"
                value={streamTitle}
                onChange={(e) => setStreamTitle(e.target.value)}
                placeholder={lang === 'ru' ? 'Название потока' : 'Stream title'}
                className="ms-input md:col-span-4"
              />
              <input
                type="url"
                value={streamUrl}
                onChange={(e) => setStreamUrl(e.target.value)}
                placeholder="https://example.local/stream/video.m3u8"
                className="ms-input md:col-span-6"
              />
              <button type="submit" className="ms-btn-primary md:col-span-2 text-sm">
                <Icon name="plus" size={16} />
                <span>{lang === 'ru' ? 'Добавить' : 'Add'}</span>
              </button>
            </div>
          </form>

          <div className="ms-card divide-y divide-[var(--border-hairline)]">
            {streams.length === 0 && (
              <div className="p-6 text-center text-sm text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Внешних потоков пока нет — добавьте ссылку выше.'
                  : 'No external streams yet — add a link above.'}
              </div>
            )}
            {streams.map((st) => (
              <div
                key={st.id}
                className="p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
              >
                <div className="min-w-0">
                  <div className="text-sm font-semibold text-[var(--text-primary)]">
                    {st.title}
                  </div>
                  <div className="text-xs text-[var(--text-muted)] font-mono truncate">
                    {st.url} · {st.format}
                  </div>
                </div>
                <div className="flex items-center gap-2 self-start sm:self-auto">
                  <button
                    type="button"
                    onClick={() =>
                      onNotify(
                        lang === 'ru'
                          ? `Запуск потока: ${st.title}`
                          : `Opening stream: ${st.title}`
                      )
                    }
                    className="ms-btn-secondary text-xs"
                  >
                    <Icon name="play" size={14} />
                    <span>{tr(lang, 'stream')}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => onDeleteStream(st.id)}
                    className="ms-btn-ghost text-xs text-[var(--status-warn)] hover:text-[var(--status-danger)]"
                    aria-label={lang === 'ru' ? 'Удалить поток' : 'Delete stream'}
                  >
                    <Icon name="trash" size={14} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* TAB 5: ON-DEMAND CODEC PLUGINS */}
      {activeTab === 'plugins' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
          {plugins.length === 0 && (
            <div className="p-6 text-center text-sm text-[var(--text-muted)]">
              {lang === 'ru'
                ? 'Каталог кодеков пуст: компоненты ещё не опубликованы для этой сборки.'
                : 'No codec components published for this build yet.'}
            </div>
          )}
          {plugins.map((pl) => (
            <div
              key={pl.id}
              className="p-5 flex flex-col md:flex-row md:items-center justify-between gap-4"
            >
              <div className="space-y-1 max-w-2xl">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold text-[var(--text-primary)]">
                    {pl.title}
                  </span>
                  <span
                    className="text-xs font-medium"
                    style={{
                      color:
                        pl.status === 'installed'
                          ? 'var(--status-ok)'
                          : 'var(--text-muted)',
                    }}
                  >
                    · {pl.status === 'installed' ? tr(lang, 'installed') : pl.size}
                  </span>
                </div>
                <p className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? pl.descriptionRu : pl.descriptionEn}
                </p>
                <div className="text-[11px] font-mono text-[var(--text-muted)]">
                  {pl.id} · v{pl.version} · {pl.formats}
                  {showTechDetails ? ` · SHA-256 ${pl.sha256}` : ''}
                </div>
              </div>

              <button
                type="button"
                onClick={() => onTogglePlugin(pl.id)}
                className={
                  pl.status === 'installed'
                    ? 'ms-btn-secondary text-xs'
                    : 'ms-btn-primary text-xs'
                }
              >
                <Icon name={pl.status === 'installed' ? 'trash' : 'download'} size={14} />
                <span>
                  {pl.status === 'installed' ? tr(lang, 'remove') : tr(lang, 'install')}
                </span>
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Custom Right-Click Media Context Menu */}
      {contextMenuItem && (
        <div
          style={{
            top: Math.max(12, Math.min(contextMenuItem.y, window.innerHeight - 210)),
            left: Math.max(12, Math.min(contextMenuItem.x, window.innerWidth - 236)),
          }}
          className="fixed z-50 w-56 ms-card p-1.5 shadow-2xl space-y-0.5"
        >
          <div className="px-2.5 py-1.5 text-[11px] text-[var(--text-muted)] truncate border-b border-[var(--border-hairline)]">
            {contextMenuItem.title}
          </div>
          {[
            { icon: 'play' as const, label: lang === 'ru' ? 'Смотреть здесь' : 'Play here' },
            { icon: 'maximize' as const, label: lang === 'ru' ? 'Открыть во внешнем плеере' : 'Open externally' },
            { icon: 'download' as const, label: tr(lang, 'download') },
            { icon: 'copy' as const, label: tr(lang, 'copyLink') },
          ].map((item) => (
            <button
              key={item.label}
              type="button"
              onClick={() => {
                onNotify(`${item.label}: ${contextMenuItem.title}`);
                setContextMenuItem(null);
              }}
              className="w-full text-left px-2.5 py-2 rounded-md text-xs text-[var(--text-primary)] hover:bg-[var(--bg-hover)] flex items-center gap-2 cursor-pointer"
            >
              <Icon name={item.icon} size={14} />
              <span>{item.label}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
