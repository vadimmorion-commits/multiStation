import React from 'react';
import {
  BackupSnapshot,
  CalendarEvent,
  ChatThread,
  Lang,
  MusicTrack,
  NetworkDevice,
  PhotoItem,
  SectionId,
  SharedFileItem,
  TaskItem,
  VideoItem,
} from '../types';
import { tr } from '../i18n';
import { Icon, IconName } from './Icons';
import { VideoThumb } from './VideoThumb';
import { agoFromSeconds } from '../lib/dates';
import { ONLINE_WINDOW_MS } from '../lib/family';

/** Свой цвет у каждого раздела: подсветка плитки и значок. Подписи остаются цветом темы. */
const TILE_COLOR: Partial<Record<SectionId, string>> = {
  overview: '#64748b',
  chats: '#38bdf8',
  media: '#fb7185',
  cinema: '#a78bfa',
  files: '#f59e0b',
  explorer: '#eab308',
  workspace: '#10b981',
  network: '#818cf8',
  backups: '#14b8a6',
  devices: '#0ea5e9',
  settings: '#ec4899',
  help: '#f97316',
};

/** Название на плитке: коротко (полное остаётся названием раздела в меню и шапке). */
const SHORT: Partial<Record<SectionId, [string, string]>> = {
  chats: ['Чаты', 'Chats'],
  files: ['Файлы', 'Files'],
  workspace: ['Заметки', 'Notes'],
  network: ['Сеть', 'Network'],
  backups: ['Копии', 'Backups'],
  devices: ['Мой ПК', 'My PC'],
};

const initials = (title: string) =>
  title
    .split(/\s+/)
    .map((w) => w.match(/[\p{L}\p{N}]/u)?.[0] ?? '')
    .join('')
    .slice(0, 2)
    .toUpperCase();

/** Плитка строится из того же списка, что и боковое меню (скрытые разделы уже отброшены). */
export interface LauncherTile {
  id: SectionId;
  icon: IconName;
  badge?: number;
}

interface LauncherHomeProps {
  lang: Lang;
  tiles: LauncherTile[];
  /** Узел ответил: до этого счётчики не показываем, чтобы не выдавать нули за данные. */
  loaded: boolean;
  nodeName: string | null;
  networkName: string | null;
  /** Другие устройства семьи. */
  peers: NetworkDevice[];
  chats: ChatThread[];
  unreadChats: number;
  pendingApprovals: number;
  photos: PhotoItem[];
  videos: VideoItem[];
  tracks: MusicTrack[];
  currentTrack?: MusicTrack;
  isMusicPlaying: boolean;
  files: SharedFileItem[];
  tasks: TaskItem[];
  notesCount: number;
  backups: BackupSnapshot[];
  themeName: string;
  /** Образцы цветов нынешней темы. */
  themeColors: string[];
  /** Название включённого декора или пусто. */
  decorName: string;
  events: CalendarEvent[];
  onNavigate: (sec: SectionId) => void;
  onOpenChat: (chatId: string) => void;
  onOpenSearch: () => void;
  onToggleTrack: (trackId: string) => void;
  onOpenVideo: (videoId: string) => void;
  onSwitchToClassic: () => void;
  /** Простой вид: на плитках только значок, название и счётчик. */
  simpleView: boolean;
}

function clock(sec: number): string {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const mm = String(Math.floor((s % 3600) / 60)).padStart(h ? 2 : 1, '0');
  return `${h ? `${h}:` : ''}${mm}:${String(s % 60).padStart(2, '0')}`;
}

export const LauncherHome: React.FC<LauncherHomeProps> = (p) => {
  const ru = p.lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const linked = (d: NetworkDevice) => Boolean(d.lastSyncAt) && Date.now() - Date.parse(d.lastSyncAt!) < ONLINE_WINDOW_MS;
  const openTasks = p.tasks.filter((x) => !x.done);
  const mediaShown = p.tiles.some((x) => x.id === 'media');
  const track = mediaShown ? p.currentTrack : undefined;
  const started = p.videos.find((v) => v.progressSec > 0);
  const video = mediaShown ? started ?? p.videos[0] : undefined;
  const cover = p.currentTrack?.cover || p.photos[0]?.src;
  const lastBackup = p.backups[0];
  const lastBackupAt = lastBackup
    ? Number.isNaN(Date.parse(lastBackup.createdAt))
      ? lastBackup.createdAt
      : new Date(lastBackup.createdAt).toLocaleDateString(ru ? 'ru-RU' : 'en-GB')
    : '';

  /** Строка под названием: только настоящие данные. */
  const meta = (id: SectionId): string => {
    if (id === 'devices') return t('Это устройство и помощник ПК', 'This device and PC helper');
    if (id === 'settings') return p.themeName;
    if (id === 'help') return t('Как всё устроено', 'How it works');
    if (id === 'overview') return t('Сводка по узлу', 'Node summary');
    if (id === 'explorer') return t('Файлы на ваших устройствах', 'Files on your devices');
    if (!p.loaded) return '';
    switch (id) {
      case 'chats':
        if (p.unreadChats > 0) return t(`Непрочитанных: ${p.unreadChats}`, `Unread: ${p.unreadChats}`);
        return p.chats.length ? t(`Чатов: ${p.chats.length}`, `Chats: ${p.chats.length}`) : t('Пока нет чатов', 'No chats yet');
      case 'media':
        return p.videos.length + p.photos.length + p.tracks.length
          ? t(
              `Видео ${p.videos.length} · фото ${p.photos.length} · музыка ${p.tracks.length}`,
              `Video ${p.videos.length} · photos ${p.photos.length} · music ${p.tracks.length}`,
            )
          : t('Пока пусто', 'Nothing yet');
      case 'files':
        if (p.pendingApprovals > 0) return t(`Запросов доступа: ${p.pendingApprovals}`, `Access requests: ${p.pendingApprovals}`);
        return p.files.length ? t(`Файлов: ${p.files.length}`, `Files: ${p.files.length}`) : t('Пока нет файлов', 'No files yet');
      case 'cinema':
        return t('Ваши источники видео', 'Your video sources');
      case 'workspace':
        return openTasks.length || p.notesCount
          ? t(`Дел: ${openTasks.length} · заметок: ${p.notesCount}`, `Tasks: ${openTasks.length} · notes: ${p.notesCount}`)
          : t('Пока пусто', 'Nothing yet');
      case 'network':
        if (!p.networkName) return t('Семья ещё не создана', 'No family yet');
        return p.peers.length
          ? t(`На связи: ${p.peers.filter(linked).length} из ${p.peers.length}`, `In touch: ${p.peers.filter(linked).length} of ${p.peers.length}`)
          : t('Пока только это устройство', 'Only this device so far');
      case 'backups':
        return lastBackup ? t(`Последняя: ${lastBackupAt}`, `Latest: ${lastBackupAt}`) : t('Копий пока нет', 'No backups yet');
      default:
        return '';
    }
  };

  const rows = (items: { key: string; left: string; right?: string }[]) =>
    items.length ? (
      <ul className="space-y-1 text-[11px] w-full">
        {items.map((r) => (
          <li key={r.key} className="flex justify-between gap-2">
            <span className="truncate text-[var(--text-secondary)]">{r.left}</span>
            {r.right && <span className="shrink-0 tabular-nums text-[var(--text-muted)]">{r.right}</span>}
          </li>
        ))}
      </ul>
    ) : null;

  const now = new Date();
  const eventDate = (e: CalendarEvent) => {
    const [h, m] = (e.time || '').split(':').map((v) => Number(v));
    return new Date(
      e.year ?? now.getFullYear(),
      (e.month ?? now.getMonth() + 1) - 1,
      e.day,
      Number.isFinite(h) ? h : 0,
      Number.isFinite(m) ? m : 0
    );
  };
  const nextEvent = p.events
    .filter((e) => !e.done && eventDate(e).getTime() >= now.getTime())
    .sort((a, b) => eventDate(a).getTime() - eventDate(b).getTime())[0];
  const inTouch = p.peers.filter(linked).length;
  const chip = 'px-1.5 py-0.5 rounded-md bg-[var(--bg-subtle)] text-[10px] text-[var(--text-secondary)]';

  /** Мелкий признак в углу плитки на узком экране: только то, что узел действительно знает. */
  const mark = (id: SectionId): React.ReactNode => {
    if (id === 'chats' && p.chats.length) {
      return (
        <span className="flex -space-x-1.5">
          {p.chats.slice(0, 3).map((c) => (
            <span
              key={c.id}
              className="w-5 h-5 rounded-full bg-[var(--bg-elevated)] border border-[var(--border-strong)] text-[10px] font-bold text-[var(--text-primary)] flex items-center justify-center"
            >
              {initials(c.title)}
            </span>
          ))}
        </span>
      );
    }
    if (id === 'network' && p.peers.length) {
      return (
        <span className="flex gap-1">
          {p.peers.slice(0, 5).map((d) => (
            <span key={d.id} className="w-2 h-2 rounded-full" style={{ backgroundColor: linked(d) ? 'var(--status-ok)' : 'var(--text-muted)' }} />
          ))}
        </span>
      );
    }
    if (id === 'settings') {
      return (
        <span className="flex gap-1">
          {p.themeColors.map((c) => (
            <span key={c} className="w-3 h-3 rounded-full border border-[var(--border-strong)]" style={{ backgroundColor: c }} />
          ))}
        </span>
      );
    }
    return null;
  };

  /** Подробности внутри плитки: только на широком экране. */
  const detail = (id: SectionId): React.ReactNode => {
    if (id === 'media' && started && started.durationSec > 0) {
      return (
        <div className="h-1.5 rounded-full bg-[var(--bg-subtle)] overflow-hidden" data-testid="tile-progress">
          <div className="h-full rounded-full bg-[var(--accent)]" style={{ width: `${Math.min(100, (started.progressSec / started.durationSec) * 100)}%` }} />
        </div>
      );
    }
    if (id === 'backups' && lastBackup) {
      return (
        <div className="flex flex-wrap items-center gap-1">
          <span className={`${chip} tabular-nums`}>{lastBackup.size}</span>
          {lastBackup.verified && <span className={chip}>{t('проверена', 'verified')}</span>}
          {lastBackup.encrypted && <span className={chip}>{t('зашифрована', 'encrypted')}</span>}
        </div>
      );
    }
    if (id === 'settings' && p.decorName) return <span className={chip}>{t('Декор', 'Decor')}: {p.decorName}</span>;
    if (id === 'help') {
      return (
        <div className="flex flex-wrap gap-1">
          {[
            ['Ctrl K', t('поиск', 'search')],
            ['Alt ←', t('назад', 'back')],
            ['Alt H', t('домой', 'home')],
          ].map(([key, what]) => (
            <span key={key} className={chip}>
              <kbd className="font-mono font-semibold text-[var(--text-primary)]">{key}</kbd> {what}
            </span>
          ))}
        </div>
      );
    }
    if (id === 'chats') {
      return p.chats.length ? (
        <div className="space-y-1 w-full">
          {p.chats.slice(0, 2).map((c) => (
            <button
              key={c.id}
              type="button"
              data-testid="tile-chat"
              onClick={() => p.onOpenChat(c.id)}
              className="pointer-events-auto w-full flex items-center justify-between gap-2 px-2 py-1 rounded-lg bg-[var(--bg-subtle)] hover:bg-[var(--bg-active)] text-left text-[11px] cursor-pointer"
            >
              <span className="truncate font-medium text-[var(--text-primary)]">{c.title}</span>
              <span className="shrink-0 tabular-nums text-[10px] text-[var(--text-muted)]">
                {c.unread > 0 ? `+${c.unread}` : c.lastTime}
              </span>
            </button>
          ))}
        </div>
      ) : null;
    }
    if (id === 'files') return rows(p.files.slice(0, 2).map((f) => ({ key: f.id, left: f.name, right: f.sizeLabel })));
    if (id === 'workspace') {
      return rows([
        ...openTasks.slice(0, 2).map((x) => ({ key: x.id, left: x.title, right: x.dueDate })),
        ...(nextEvent ? [{ key: nextEvent.id, left: `${t('Событие', 'Event')}: ${nextEvent.title}`, right: nextEvent.time }] : []),
      ]);
    }
    if (id === 'network') {
      return rows(
        p.peers.slice(0, 3).map((d) => ({
          key: d.id,
          left: d.alias || d.name,
          right: linked(d)
            ? t('на связи', 'in touch')
            : agoFromSeconds(d.lastSyncAt ? (Date.now() - Date.parse(d.lastSyncAt)) / 1000 : null, p.lang),
        })),
      );
    }
    return null;
  };

  const strip = 'ms-card p-3 rounded-2xl flex items-center gap-3 text-left cursor-pointer hover:border-[var(--accent)]/55';

  return (
    <div data-testid="launcher-home" className="max-w-6xl mx-auto space-y-4">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="text-xl sm:text-2xl font-semibold tracking-tight text-[var(--text-primary)] truncate">
            {tr(p.lang, 'nav_home')}
          </h1>
          {p.nodeName && (
            <p className="text-xs text-[var(--text-muted)] truncate">
              {p.nodeName}
              {p.loaded && p.peers.length > 0 && (
                <span className="tabular-nums">
                  {' · '}
                  {t(`на связи ${inTouch + 1} из ${p.peers.length + 1} устройств`, `${inTouch + 1} of ${p.peers.length + 1} devices in touch`)}
                </span>
              )}
            </p>
          )}
        </div>
        {/* На телефоне «Поиск» есть в нижнем меню. */}
        <button type="button" onClick={p.onOpenSearch} className="hidden sm:flex ms-btn-secondary text-xs py-2 px-3.5 shrink-0">
          <Icon name="search" size={14} />
          <span>{t('Быстрый поиск', 'Quick search')}</span>
          <kbd className="font-mono text-[10px] opacity-70 ml-1">Ctrl K</kbd>
        </button>
      </div>

      <ul className="ms-tiles grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-3 sm:gap-4">
        {p.tiles.map((tile) => {
          const label = tr(p.lang, `nav_${tile.id}`);
          const line = meta(tile.id);
          const metaId = `launcher-meta-${tile.id}`;
          const image = tile.id === 'media' ? cover : undefined;
          const color = TILE_COLOR[tile.id] ?? '#64748b';
          const short = SHORT[tile.id];
          const corner = p.simpleView ? null : mark(tile.id);
          return (
            <li
              key={tile.id}
              data-testid={`tile-${tile.id}`}
              data-tile-id={tile.id}
              onPointerMove={(e) => {
                if (e.pointerType !== 'mouse') return;
                const rect = e.currentTarget.getBoundingClientRect();
                e.currentTarget.style.setProperty('--mx', `${Math.round(e.clientX - rect.left)}px`);
                e.currentTarget.style.setProperty('--my', `${Math.round(e.clientY - rect.top)}px`);
              }}
              className="ms-card ms-launcher-tile relative overflow-hidden min-h-[132px] md:min-h-[184px] flex hover:border-[var(--accent)]/55 has-[>button:focus-visible]:outline-2 has-[>button:focus-visible]:outline-[var(--accent)]"
              style={{ backgroundImage: `radial-gradient(110% 100% at 100% 0%, color-mix(in srgb, ${color} 20%, transparent) 0%, transparent 68%)` }}
            >
              {/* Вся плитка нажимается этой кнопкой; кнопки внутри подробностей лежат поверх неё. */}
              <button
                type="button"
                aria-label={label}
                aria-describedby={line ? metaId : undefined}
                onClick={() => p.onNavigate(tile.id)}
                className="absolute inset-0 rounded-[inherit] cursor-pointer outline-none"
              />
              {image && !p.simpleView && (
                <div className="absolute inset-0 pointer-events-none" aria-hidden="true">
                  <img src={image} alt="" className="w-full h-full object-cover opacity-30" />
                  <div className="absolute inset-0 bg-gradient-to-t from-[var(--bg-surface)] via-[var(--bg-surface)]/75 to-transparent" />
                </div>
              )}
              <div className="relative pointer-events-none flex-1 min-w-0 flex flex-col justify-between gap-2 p-3.5 sm:p-4">
                <div className="flex items-start justify-between gap-2">
                  <span className="ms-tile-icon w-11 h-11 rounded-2xl flex items-center justify-center shrink-0">
                    <Icon name={tile.icon} size={21} />
                  </span>
                  {tile.badge ? (
                    <span
                      aria-hidden="true"
                      data-testid="tile-badge"
                      className="ms-tile-badge min-w-[22px] h-[22px] px-1.5 rounded-full text-[11px] font-bold flex items-center justify-center tabular-nums"
                    >
                      {tile.badge}
                    </span>
                  ) : corner ? (
                    <span aria-hidden="true" className="md:hidden pt-1 shrink-0">
                      {corner}
                    </span>
                  ) : null}
                </div>
                {!p.simpleView && <div className="hidden md:block min-w-0">{detail(tile.id)}</div>}
                <div className="min-w-0 space-y-0.5">
                  <div className="text-sm font-semibold leading-tight text-[var(--text-primary)] line-clamp-2">
                    {short ? t(...short) : label}
                  </div>
                  <div id={metaId} className={p.simpleView ? 'sr-only' : 'text-[11px] leading-tight text-[var(--text-muted)] line-clamp-2 tabular-nums'}>
                    {line}
                  </div>
                </div>
              </div>
            </li>
          );
        })}
      </ul>

      {(track || video) && (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          {track && (
            <button type="button" data-testid="launcher-track" onClick={() => p.onToggleTrack(track.id)} className={strip}>
              <span className="relative w-11 h-11 rounded-xl overflow-hidden shrink-0 bg-[var(--bg-elevated)] flex items-center justify-center text-[var(--accent)]">
                {track.cover && <img src={track.cover} alt="" className="absolute inset-0 w-full h-full object-cover opacity-60" />}
                <span className="relative">
                  <Icon name={p.isMusicPlaying ? 'pause' : 'play'} size={16} />
                </span>
              </span>
              <span className="min-w-0">
                <span className="block text-[11px] text-[var(--text-muted)]">
                  {p.isMusicPlaying ? t('Играет', 'Playing') : t('Музыка', 'Music')}
                </span>
                <span className="block text-xs font-semibold text-[var(--text-primary)] truncate">{track.title}</span>
              </span>
            </button>
          )}
          {video && (
            <button type="button" data-testid="launcher-video" onClick={() => p.onOpenVideo(video.id)} className={strip}>
              <span className="w-16 h-11 rounded-xl overflow-hidden shrink-0 text-white">
                {video.videoUrl ? <VideoThumb id={video.id} src={video.videoUrl} /> : <span className="flex w-full h-full items-center justify-center bg-black/40"><Icon name="film" size={18} /></span>}
              </span>
              <span className="min-w-0">
                <span className="block text-[11px] text-[var(--text-muted)] tabular-nums">
                  {video.progressSec > 0 ? `${t('Продолжить', 'Continue')} · ${clock(video.progressSec)}` : t('Видео', 'Video')}
                </span>
                <span className="block text-xs font-semibold text-[var(--text-primary)] truncate">{video.title}</span>
              </span>
            </button>
          )}
        </div>
      )}

      <div className="flex justify-center">
        <button type="button" onClick={p.onSwitchToClassic} className="text-xs text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer py-2 px-3">
          {t('Классический вид с боковым меню', 'Classic view with a sidebar')}
        </button>
      </div>
    </div>
  );
};
