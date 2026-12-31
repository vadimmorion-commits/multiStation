import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  AppSettings,
  AudioDeviceOption,
  CodecPlugin,
  ExternalStream,
  Lang,
  MediaGroupMode,
  MediaSectionPrefs,
  MediaSortBy,
  MediaTab,
  MediaTileSize,
  MediaViewMode,
  MusicRepeatMode,
  MusicTrack,
  PhotoItem,
  VideoItem,
} from '../types';
import { tr } from '../i18n';
import { excludeMediaFolder, fetchExcludedFolders, nodeApi, restoreMediaFolder, revealLocalMedia } from '../api';
import { SHOW_PHOTO_FAMILY_ACCESS, SHOW_PHOTO_REVEAL } from '../lib/hiddenFeatures';
import { notifyError } from '../lib/notify';
import { Icon } from './Icons';
import { PhoneAccessNotice } from './PhoneAccessNotice';
import { isPhone } from '../lib/nativeAccess';
import { ScrollTabs } from './ScrollTabs';
import { VideoThumb } from './VideoThumb';
import { NativeAudioSettings } from './NativeAudioSettings';
import { Chunked } from './Chunked';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { TrashConfirmDialog } from './TrashConfirmDialog';
import { ShortcutPrefs } from './ShortcutPrefs';
import { phoneTrashable, trashInfo, trashOnPhone } from '../lib/phoneTrash';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';
import { dayHeading } from '../lib/dates';
import { downloadFiles } from '../lib/download';
import {
  FolderTreePanel,
  buildFolderTreeKey,
  matchesFolderPrefix,
} from './FolderTreePanel';

const MEDIA_PREFS_KEY = 'multistation_media_prefs_v1';
const FAVORITES_LEGACY_KEY = 'multistation_media_favorites_v1';
const FAVORITES_MIGRATED_KEY = 'multistation_media_favorites_migrated';

function favoritesMigrated(): boolean {
  try {
    return localStorage.getItem(FAVORITES_MIGRATED_KEY) === '1';
  } catch {
    return false;
  }
}

/** Список избранного, сохранённый браузером до переноса на узел (пустой, если перенос уже сделан). */
function readLegacyFavorites(): string[] {
  if (favoritesMigrated()) return [];
  try {
    const raw = localStorage.getItem(FAVORITES_LEGACY_KEY);
    const list = raw ? JSON.parse(raw) : [];
    return Array.isArray(list) ? list.filter((x): x is string => typeof x === 'string' && x.length > 0) : [];
  } catch {
    return [];
  }
}

const DEFAULT_MEDIA_PREFS: MediaSectionPrefs = {
  viewMode: {
    photos: 'grid',
    video: 'grid',
    music: 'list',
  },
  tileSize: {
    photos: 'md',
    video: 'md',
    music: 'md',
  },
  groupMode: {
    photos: 'folder',
    video: 'folder',
    music: 'folder',
  },
  sortBy: {
    photos: 'date',
    video: 'date',
    music: 'name',
  },
  sortDir: 'desc',
  density: 'comfortable',
  showColumns: {
    folder: true,
    date: true,
    size: true,
    duration: true,
  },
  blockOrder: ['continue', 'favorites', 'library'],
  hiddenBlocks: [],
  showDocScans: true,
};

function loadMediaPrefs(): MediaSectionPrefs {
  try {
    const raw = localStorage.getItem(MEDIA_PREFS_KEY);
    if (!raw) return DEFAULT_MEDIA_PREFS;
    const parsed = JSON.parse(raw) as Partial<MediaSectionPrefs>;
    return {
      ...DEFAULT_MEDIA_PREFS,
      ...parsed,
      viewMode: { ...DEFAULT_MEDIA_PREFS.viewMode, ...(parsed.viewMode ?? {}) },
      tileSize: { ...DEFAULT_MEDIA_PREFS.tileSize, ...(parsed.tileSize ?? {}) },
      groupMode: { ...DEFAULT_MEDIA_PREFS.groupMode, ...(parsed.groupMode ?? {}) },
      sortBy: { ...DEFAULT_MEDIA_PREFS.sortBy, ...(parsed.sortBy ?? {}) },
      showColumns: {
        ...DEFAULT_MEDIA_PREFS.showColumns,
        ...(parsed.showColumns ?? {}),
      },
      blockOrder: parsed.blockOrder?.length
        ? parsed.blockOrder
        : DEFAULT_MEDIA_PREFS.blockOrder,
      hiddenBlocks: parsed.hiddenBlocks ?? [],
    };
  } catch {
    return DEFAULT_MEDIA_PREFS;
  }
}

function formatDuration(sec: number): string {
  const safe = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

/** Папка без пути: отдельный ключ, потому что пустая строка значит «все папки». */
const NO_FOLDER_KEY = '__nofolder__';

type GalleryEntry<T> = { kind: 'day'; key: string; label: string } | { kind: 'item'; item: T };
type GalleryFolderTile = {
  key: string;
  label: string;
  count: number;
  cover: string;
  videoId?: string;
  videoUrl?: string;
  /** Полный путь самой папки («C:/Фото/Отпуск», на Android «DCIM/Camera»). */
  path: string;
};

/** Сетка галереи: один проход по уже отсортированному списку, дни — в том же порядке, что и снимки. */
function buildGalleryEntries<T extends { dateIso: string }>(items: T[], lang: Lang): GalleryEntry<T>[] {
  const byDay = new Map<string, { label: string; items: T[] }>();
  for (const it of items) {
    const key = (it.dateIso || '').slice(0, 10);
    let day = byDay.get(key);
    if (!day) {
      day = {
        label: key ? dayHeading(key, lang) : lang === 'ru' ? 'Без даты' : 'No date',
        items: [],
      };
      byDay.set(key, day);
    }
    day.items.push(it);
  }
  const out: GalleryEntry<T>[] = [];
  byDay.forEach((day, key) => {
    out.push({ kind: 'day', key, label: day.label });
    for (const it of day.items) out.push({ kind: 'item', item: it });
  });
  return out;
}

// Helper: group items into clean labeled buckets
function groupItems<
  T extends { folder: string; dateIso: string; artist?: string; album?: string },
>(items: T[], mode: MediaGroupMode, lang: Lang): { key: string; label: string; items: T[] }[] {
  if (mode === 'flat' || mode === 'tree') {
    return [{ key: '__flat__', label: '', items }];
  }
  const map = new Map<string, T[]>();
  items.forEach((it) => {
    let label = it.folder || (lang === 'ru' ? 'Без папки' : 'Unfiled');
    if (mode === 'date') {
      label = it.dateIso.slice(0, 7); // YYYY-MM
    } else if (mode === 'artist') {
      label =
        it.artist?.trim() ||
        (it.folder
          ? `${lang === 'ru' ? 'Без тега' : 'Untagged'} · ${it.folder}`
          : lang === 'ru'
            ? 'Без исполнителя'
            : 'Unknown artist');
    } else if (mode === 'album') {
      label =
        it.album?.trim() ||
        it.folder ||
        (lang === 'ru' ? 'Без альбома' : 'Unknown album');
    }
    if (!map.has(label)) map.set(label, []);
    map.get(label)!.push(it);
  });
  return Array.from(map.entries()).map(([label, list]) => ({
    key: label,
    label,
    items: list,
  }));
}

interface MediaSectionProps {
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  activeTab: MediaTab;
  onChangeTab: (tab: MediaTab) => void;
  photos: PhotoItem[];
  videos: VideoItem[];
  tracks: MusicTrack[];
  soundsCount: number;
  showSounds: boolean;
  onToggleSounds: (on: boolean) => void;
  queueOrder: string[];
  streams: ExternalStream[];
  plugins: CodecPlugin[];
  currentTrackId: string;
  isMusicPlaying: boolean;
  musicProgressSec: number;
  musicShuffle: boolean;
  musicRepeat: MusicRepeatMode;
  activeVideoId: string;
  videoPlaying: boolean;
  videoPosSec: number;
  videoPositions: Record<string, number>;
  eqPreset: string;
  bassBoost: boolean;
  hasBottomMiniPlayer: boolean;
  onOpenVideo: (id: string) => void;
  onOpenPhoto: (id: string, order: string[]) => void;
  onTogglePhotoShare: (id: string) => void;
  onDeleteItems: (kind: 'photos' | 'video' | 'music', ids: string[]) => void;
  scan: { running: boolean; found: number; indexed: number; total: number; error: string } | null;
  onScan: () => void;
  onShare: (kind: 'photos' | 'video' | 'music', ids: string[]) => void;
  onRefreshLibrary: () => void;
  /** Ярлык «Фото»/«Видео» просит открыть выбранную папку; `nonce` меняется при каждом нажатии. */
  openFolder?: { tab: MediaTab; folder: string; nonce: number } | null;
  /** Открыто как галерея (значок «Фото»/«Видео»): одна сетка, новые сверху. */
  gallery?: boolean;
  onExitGallery?: () => void;
  /** Открыть вид «как галерея» из обычного раздела (и вернуться в него). */
  onEnterGallery?: (tab: 'photos' | 'video') => void;
  onMarkDocuments: (ids: string[], on: boolean) => void;
  onOpenPhotoFrame: (ids: string[]) => void;
  onDeleteStream: (id: string) => void;
  onToggleMusicPlay: (trackId?: string) => void;
  onSeekMusic: (sec: number) => void;
  onNextTrack: () => void;
  onPrevTrack: () => void;
  onToggleShuffle: () => void;
  onCycleRepeat: () => void;
  onReorderQueue: (fromIdx: number, toIdx: number) => void;
  onOpenAudioSettings: () => void;
  onOpenOrganizer: (domain: 'media' | 'documents') => void;
  onAddStream: (title: string, url: string) => void;
  onTogglePlugin: (id: string) => void;
  onUpdateMediaSettings: (patch: Partial<AppSettings>) => void;
  onNotify: (msg: string) => void;
}

export const MediaSection: React.FC<MediaSectionProps> = ({
  settings,
  audioDevices,
  activeTab,
  onChangeTab,
  photos,
  videos,
  tracks,
  soundsCount,
  showSounds,
  onToggleSounds,
  queueOrder,
  streams,
  plugins,
  currentTrackId,
  isMusicPlaying,
  musicProgressSec,
  musicShuffle,
  musicRepeat,
  activeVideoId,
  videoPlaying,
  videoPosSec,
  videoPositions,
  eqPreset,
  bassBoost,
  hasBottomMiniPlayer,
  onOpenVideo,
  onOpenPhoto,
  onTogglePhotoShare,
  onDeleteItems,
  scan,
  onScan,
  onShare,
  onRefreshLibrary,
  openFolder,
  gallery = false,
  onExitGallery,
  onEnterGallery,
  onMarkDocuments,
  onOpenPhotoFrame,
  onDeleteStream,
  onToggleMusicPlay,
  onSeekMusic,
  onNextTrack,
  onPrevTrack,
  onToggleShuffle,
  onCycleRepeat,
  onReorderQueue,
  onOpenAudioSettings,
  onOpenOrganizer,
  onAddStream,
  onTogglePlugin,
  onUpdateMediaSettings,
  onNotify,
}) => {
  const { lang, showTechDetails } = settings;
  // В детском профиле папки для поиска выбирает взрослый: кнопки поиска нет, вместо неё подсказка.
  const role = useDeviceRole();
  const childProfile = role.child;

  const [prefs, setPrefs] = useState<MediaSectionPrefs>(loadMediaPrefs);
  const [askSounds, setAskSounds] = useState(false);
  const [mediaQuery, setMediaQuery] = useState('');
  const [showLocalSettings, setShowLocalSettings] = useState(false);
  const [viewMenuOpen, setViewMenuOpen] = useState(false);
  const [selectedFolderTree, setSelectedFolderTree] = useState<string>('__all__');
  // Галерея (значок «Фото»/«Видео»): «Все фото» или плитки папок.
  const [galleryView, setGalleryView] = useState<'all' | 'folders'>('all');
  // Подписи с названиями файлов в галерее: по умолчанию показаны (настройка этого устройства).
  const [fileNames, setFileNames] = useState(() => localStorage.getItem('ms_gallery_names') !== '0');
  const toggleFileNames = (on: boolean) => {
    setFileNames(on);
    localStorage.setItem('ms_gallery_names', on ? '1' : '0');
  };
  const [fullPaths, setFullPaths] = useState(() => localStorage.getItem('ms_gallery_full_path') === '1');
  const toggleFullPaths = (on: boolean) => {
    setFullPaths(on);
    localStorage.setItem('ms_gallery_full_path', on ? '1' : '0');
  };
  // Вложенные папки отдельными плитками (настройка этого устройства).
  const [nestedTiles, setNestedTiles] = useState(() => localStorage.getItem('ms_gallery_nested') !== '0');
  const toggleNestedTiles = (on: boolean) => {
    setNestedTiles(on);
    localStorage.setItem('ms_gallery_nested', on ? '1' : '0');
  };
  const [collapsedFolders, setCollapsedFolders] = useState<Record<string, boolean>>({});
  // Избранное хранится на узле (/api/media/favorites). Старый список из браузера переносится один раз при первой загрузке.
  const [favoriteIds, setFavoriteIds] = useState<string[]>(readLegacyFavorites);
  // Отметки, сделанные пользователем до ответа узла: true — поставил, false — снял. Они важнее и серверного списка, и старого списка браузера.
  const favoriteChoices = useRef<Map<string, boolean>>(new Map());
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const selectedIdSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const favoriteIdSet = useMemo(() => new Set(favoriteIds), [favoriteIds]);
  const [confirmTrashOpen, setConfirmTrashOpen] = useState(false);
  const [sleepTimerMin, setSleepTimerMin] = useState<number>(0);
  // Состояние сканирования приходит от узла: процент считается по уже разобранным файлам.
  const scanningProgress: number | null = scan?.running
    ? scan.total > 0
      ? Math.min(99, Math.round((scan.indexed / scan.total) * 100))
      : 0
    : null;
  const demoError: string | null = scan && !scan.running && scan.error ? scan.error : null;
  const [dragQueueIdx, setDragQueueIdx] = useState<number | null>(null);
  const [dragBlockId, setDragBlockId] = useState<'continue' | 'favorites' | 'library' | null>(null);

  // External stream form
  const [streamTitle, setStreamTitle] = useState('');
  const [streamUrl, setStreamUrl] = useState('');

  // Context menu
  const [contextMenuItem, setContextMenuItem] = useState<{
    x: number;
    y: number;
    title: string;
    fullPath?: string;
    kind: 'photos' | 'video' | 'music';
    id: string;
  } | null>(null);

  // Папка, исключённая из медиатеки: меню по правой кнопке/долгому нажатию, окно подтверждения и список в настройках.
  const [folderMenu, setFolderMenu] = useState<{
    x: number;
    y: number;
    path: string;
    label: string;
  } | null>(null);
  const [excludeAsk, setExcludeAsk] = useState<string | null>(null);
  const [restoreAsk, setRestoreAsk] = useState<string | null>(null);
  const [excludedFolders, setExcludedFolders] = useState<string[]>([]);

  // Persist user layout preferences
  useEffect(() => {
    try {
      localStorage.setItem(MEDIA_PREFS_KEY, JSON.stringify(prefs));
    } catch {
      // ignore quota errors
    }
  }, [prefs]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const r = await nodeApi('/api/media/favorites');
        const server: string[] = Array.isArray(r?.ids) ? r.ids.map(String) : [];
        // Серверный список всегда подмешивается, даже если пользователь уже нажимал на звёздочки;
        // его собственные отметки поверх него сохраняются, а снятые не воскресают из старого списка браузера.
        const applyChoices = (list: string[]): string[] => {
          const out = list.filter((id) => favoriteChoices.current.get(id) !== false);
          favoriteChoices.current.forEach((on, id) => {
            if (on && !out.includes(id)) out.push(id);
          });
          return out;
        };
        let merged = applyChoices(server);
        if (!favoritesMigrated()) {
          const legacy = readLegacyFavorites();
          const extra = legacy.filter((id) => !merged.includes(id) && favoriteChoices.current.get(id) !== false);
          if (extra.length > 0) {
            merged = [...merged, ...extra];
            await nodeApi('/api/media/favorites', 'PUT', { ids: merged });
          }
          try {
            localStorage.setItem(FAVORITES_MIGRATED_KEY, '1');
            localStorage.removeItem(FAVORITES_LEGACY_KEY);
          } catch {
            // хранилище недоступно: перенос повторится при следующей загрузке (повторы сервер убирает сам)
          }
        }
        if (!cancelled) setFavoriteIds(applyChoices(merged));
      } catch (err) {
        // Узел не ответил: остаётся то, что уже показано; говорим об этом один раз спокойной фразой.
        if (!cancelled) notifyError(err, 'load');
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  // Исключённые папки — локальный список узла (только для настроек медиа).
  useEffect(() => {
    if (!showLocalSettings || childProfile) return;
    let cancelled = false;
    fetchExcludedFolders()
      .then((list) => {
        if (!cancelled) setExcludedFolders(list);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [showLocalSettings, childProfile]);

  // Reset multi-select and tree folder filter when switching tabs
  useEffect(() => {
    setSelectedIds([]);
    setSelectedFolderTree('__all__');
    setViewMenuOpen(false);
    setConfirmTrashOpen(false);
  }, [activeTab]);

  // Ярлык с выбранной папкой. Стоит после сброса фильтра при смене вкладки: тот не должен стереть выбор.
  // Списки могут ещё грузиться — ждём; папки больше нет — показываем всё.
  const appliedOpenRef = useRef(0);
  useEffect(() => {
    if (!openFolder || openFolder.nonce === appliedOpenRef.current || openFolder.tab !== activeTab) return;
    const items = activeTab === 'photos' ? photos : videos;
    if (openFolder.folder && !items.length) return;
    appliedOpenRef.current = openFolder.nonce;
    const found =
      !!openFolder.folder &&
      items.some((i) => matchesFolderPrefix(buildFolderTreeKey(i.folder, i.fullPath), openFolder.folder));
    setSelectedFolderTree(found ? openFolder.folder : '__all__');
    setGalleryView(found ? 'folders' : 'all');
    setCollapsedFolders({});
    setMediaQuery('');
  }, [openFolder, activeTab, photos, videos]);

  useEffect(() => {
    if (!gallery) setGalleryView('all');
  }, [gallery]);

  // Close popovers on Escape
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setViewMenuOpen(false);
        setContextMenuItem(null);
        setFolderMenu(null);
        setConfirmTrashOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const isLibraryTab = activeTab === 'photos' || activeTab === 'video' || activeTab === 'music';
  const libTab: 'photos' | 'video' | 'music' = isLibraryTab ? activeTab : 'video';
  const currentView: MediaViewMode = gallery ? 'grid' : prefs.viewMode[libTab];
  const currentSize: MediaTileSize = gallery ? 'sm' : prefs.tileSize[libTab];
  // В галерее свои порядок и вид: сплошная сетка по дате, новые сверху; настройки списка не меняются.
  const currentGroup: MediaGroupMode = gallery ? 'flat' : prefs.groupMode[libTab];
  const currentSort: MediaSortBy = gallery ? 'date' : prefs.sortBy[libTab];
  const sortDir = gallery ? 'desc' : prefs.sortDir;

  const updateLibPref = <K extends 'viewMode' | 'tileSize' | 'groupMode' | 'sortBy'>(
    key: K,
    value: MediaSectionPrefs[K]['photos']
  ) => {
    setPrefs((prev) => ({
      ...prev,
      [key]: { ...prev[key], [libTab]: value },
    }));
  };

  const handleHeaderSort = (col: MediaSortBy) => {
    if (currentSort === col) {
      setPrefs((prev) => ({
        ...prev,
        sortDir: prev.sortDir === 'asc' ? 'desc' : 'asc',
      }));
    } else {
      setPrefs((prev) => ({
        ...prev,
        sortBy: { ...prev.sortBy, [libTab]: col },
        sortDir: col === 'name' ? 'asc' : 'desc',
      }));
    }
  };

  const renderSortTh = (
    col: MediaSortBy,
    label: string,
    align: 'left' | 'right' = 'left',
    className = ''
  ) => {
    const active = currentSort === col;
    return (
      <th
        className={`py-2 px-3 font-medium whitespace-nowrap select-none ${
          align === 'right' ? 'text-right' : 'text-left'
        } ${className}`}
      >
        <button
          type="button"
          onClick={() => handleHeaderSort(col)}
          className={`inline-flex items-center gap-1 cursor-pointer transition-colors hover:text-[var(--text-primary)] ${
            active ? 'text-[var(--accent)] font-semibold' : 'text-[var(--text-muted)]'
          }`}
        >
          <span>{label}</span>
          {active && (
            <span className="text-[10px] leading-none" aria-hidden="true">
              {prefs.sortDir === 'asc' ? '↑' : '↓'}
            </span>
          )}
        </button>
      </th>
    );
  };

  const toggleFavorite = (id: string) => {
    const adding = !favoriteIds.includes(id);
    favoriteChoices.current.set(id, adding);
    setFavoriteIds((prev) => (adding ? (prev.includes(id) ? prev : [...prev, id]) : prev.filter((x) => x !== id)));
    const path = `/api/media/favorites/${encodeURIComponent(id)}`;
    nodeApi(path, adding ? 'POST' : 'DELETE', adding ? {} : undefined).catch((err) => {
      // Откатываем только эту отметку, чтобы не затронуть другие, сделанные за это время.
      favoriteChoices.current.delete(id);
      setFavoriteIds((prev) => (adding ? prev.filter((x) => x !== id) : prev.includes(id) ? prev : [...prev, id]));
      notifyError(err, 'save');
    });
  };

  const toggleSelected = (id: string) => {
    setSelectedIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const toggleFolderCollapsed = (key: string, collapsed: boolean) => {
    setCollapsedFolders((prev) => ({ ...prev, [key]: !collapsed }));
  };

  const triggerScan = () => {
    if (scan?.running) return;
    onScan();
  };

  // Готовой миниатюры нет (система не умеет такой формат): кадр берётся из самого видео.
  const [badPosters, setBadPosters] = useState<Record<string, boolean>>({});
  const markBadPoster = (id: string) => setBadPosters((prev) => ({ ...prev, [id]: true }));
  const photoIndex = useMemo(() => new Map(photos.map((p, i) => [p.id, i])), [photos]);

  // Ordered queue tracks for Music
  const orderedTracks = useMemo(() => {
    const map = new Map(tracks.map((t) => [t.id, t]));
    const inOrder = queueOrder.map((id) => map.get(id)).filter(Boolean) as MusicTrack[];
    const queued = new Set(queueOrder);
    const missing = tracks.filter((t) => !queued.has(t.id));
    return [...inOrder, ...missing];
  }, [tracks, queueOrder]);

  const activeTrack =
    tracks.find((t) => t.id === currentTrackId) ?? orderedTracks[0] ?? tracks[0];

  const q = mediaQuery.trim().toLowerCase();

  // Полный путь папки по элементу: из fullPath (полный путь или «папка/имя» на Android) убирается имя файла.
  const folderOfItem = (it: { fullPath?: string; folder?: string }): string => {
    const fp = it.fullPath || '';
    if (!fp) return '';
    const norm = fp.replace(/\\/g, '/');
    const slash = norm.lastIndexOf('/');
    return slash > 0 ? norm.slice(0, slash) : '';
  };
  /** Путь папки для группы — только если все её файлы лежат в одной папке. */
  const groupFolderPath = (items: { fullPath?: string; folder?: string }[]): string => {
    if (!items.length) return '';
    const first = folderOfItem(items[0]);
    if (!first) return '';
    return items.every((it) => folderOfItem(it) === first) ? first : '';
  };
  const openFolderMenu = (x: number, y: number, path: string, label: string) => {
    if (childProfile || !path) return;
    setContextMenuItem(null);
    setFolderMenu({ x, y, path, label });
  };
  // Долгое нажатие на телефоне (как правая кнопка на ПК).
  const folderTouch = (handler: (x: number, y: number) => void) => {
    let timer: number | undefined;
    return {
      onTouchStart: (e: React.TouchEvent) => {
        const t = e.touches[0];
        if (!t) return;
        const sx = t.clientX;
        const sy = t.clientY;
        if (timer) window.clearTimeout(timer);
        timer = window.setTimeout(() => handler(sx, sy), 500);
      },
      onTouchEnd: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
      onTouchMove: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
      onTouchCancel: () => {
        if (timer) window.clearTimeout(timer);
        timer = undefined;
      },
    };
  };
  const doExcludeFolder = (folder: string) => {
    setExcludeAsk(null);
    excludeMediaFolder(folder)
      .then((res) => {
        setExcludedFolders(res.folders);
        setSelectedFolderTree('__all__');
        setSelectedIds([]);
        onRefreshLibrary();
        onNotify(
          lang === 'ru'
            ? `Папка убрана из медиатеки. Файлов убрано: ${res.removed}`
            : `Folder removed from the library. Files removed: ${res.removed}`,
        );
      })
      .catch((err) => notifyError(err, 'delete'));
  };
  const doRestoreFolder = (folder: string) => {
    restoreMediaFolder(folder)
      .then((list) => {
        setExcludedFolders(list);
        setRestoreAsk(folder);
      })
      .catch((err) => notifyError(err, 'generic'));
  };

  // Filtered & sorted arrays
  const filteredPhotos = useMemo(() => {
    const list = photos.filter((p) => {
      if (!prefs.showDocScans && p.isDocument) return false;
      if (selectedFolderTree === NO_FOLDER_KEY) {
        if (buildFolderTreeKey(p.folder, p.fullPath) !== '') return false;
      } else if (
        selectedFolderTree !== '__all__' &&
        !matchesFolderPrefix(buildFolderTreeKey(p.folder, p.fullPath), selectedFolderTree)
      ) {
        return false;
      }
      if (!q) return true;
      return (
        p.title.toLowerCase().includes(q) ||
        p.folder.toLowerCase().includes(q) ||
        p.album.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const dir = sortDir === 'asc' ? 1 : -1;
      if (currentSort === 'name') return a.title.localeCompare(b.title) * dir;
      if (currentSort === 'size') return (a.sizeBytes - b.sizeBytes) * dir;
      return a.dateIso.localeCompare(b.dateIso) * dir;
    });
  }, [photos, q, selectedFolderTree, currentSort, sortDir, prefs.showDocScans]);

  const filteredVideos = useMemo(() => {
    const list = videos.filter((v) => {
      if (selectedFolderTree === NO_FOLDER_KEY) {
        if (buildFolderTreeKey(v.folder, v.fullPath) !== '') return false;
      } else if (
        selectedFolderTree !== '__all__' &&
        !matchesFolderPrefix(buildFolderTreeKey(v.folder, v.fullPath), selectedFolderTree)
      ) {
        return false;
      }
      if (!q) return true;
      return (
        v.title.toLowerCase().includes(q) ||
        v.folder.toLowerCase().includes(q) ||
        v.subtitle.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const dir = sortDir === 'asc' ? 1 : -1;
      if (currentSort === 'name') return a.title.localeCompare(b.title) * dir;
      if (currentSort === 'size') return (a.sizeBytes - b.sizeBytes) * dir;
      if (currentSort === 'duration') return (a.durationSec - b.durationSec) * dir;
      return a.dateIso.localeCompare(b.dateIso) * dir;
    });
  }, [videos, q, selectedFolderTree, currentSort, sortDir]);

  const filteredTracks = useMemo(() => {
    const list = tracks.filter((t) => {
      if (
        selectedFolderTree !== '__all__' &&
        !matchesFolderPrefix(buildFolderTreeKey(t.folder, t.fullPath), selectedFolderTree)
      ) {
        return false;
      }
      if (!q) return true;
      return (
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q) ||
        t.album.toLowerCase().includes(q) ||
        t.folder.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const dir = sortDir === 'asc' ? 1 : -1;
      if (currentSort === 'name') return a.title.localeCompare(b.title) * dir;
      if (currentSort === 'size') return (a.sizeBytes - b.sizeBytes) * dir;
      if (currentSort === 'duration') return (a.durationSec - b.durationSec) * dir;
      return a.dateIso.localeCompare(b.dateIso) * dir;
    });
  }, [tracks, q, selectedFolderTree, currentSort, sortDir]);

  // Hierarchical paths for FolderTreePanel (preserves nested structure + recursive counts)
  const treePaths = useMemo(() => {
    if (currentGroup !== 'tree') return [];
    const source =
      libTab === 'photos' ? photos : libTab === 'video' ? videos : tracks;
    return source.map((it) => buildFolderTreeKey(it.folder, it.fullPath));
  }, [libTab, photos, videos, tracks, currentGroup]);

  const groupedPhotos = useMemo(
    () => groupItems(filteredPhotos, currentGroup, lang),
    [filteredPhotos, currentGroup, lang],
  );
  const groupedVideos = useMemo(
    () => groupItems(filteredVideos, currentGroup, lang),
    [filteredVideos, currentGroup, lang],
  );
  const groupedTracks = useMemo(
    () => groupItems(filteredTracks, currentGroup, lang),
    [filteredTracks, currentGroup, lang],
  );

  // Галерея: заголовки по дням строятся один раз на список, плитки папок — один проход.
  const galleryPhotoEntries = useMemo(
    () => (gallery && libTab === 'photos' ? buildGalleryEntries(filteredPhotos, lang) : null),
    [gallery, libTab, filteredPhotos, lang],
  );
  const galleryVideoEntries = useMemo(
    () => (gallery && libTab === 'video' ? buildGalleryEntries(filteredVideos, lang) : null),
    [gallery, libTab, filteredVideos, lang],
  );
  const galleryFolders = useMemo(() => {
    if (!gallery || libTab === 'music') return [] as GalleryFolderTile[];
    const items: (PhotoItem | VideoItem)[] = libTab === 'photos' ? filteredPhotos : filteredVideos;
    const map = new Map<string, GalleryFolderTile>();
    for (const it of items) {
      const key = buildFolderTreeKey(it.folder, it.fullPath);
      let tile = map.get(key);
      if (!tile) {
        const seg = key.split('/').filter(Boolean).pop() || '';
        tile = {
          key,
          label: seg || (lang === 'ru' ? 'Без папки' : 'Unfiled'),
          count: 0,
          cover: '',
          path: folderOfItem(it) || key,
        };
        if (libTab === 'photos') {
          const p = it as PhotoItem;
          tile.cover = p.thumb || p.src;
        } else {
          const v = it as VideoItem;
          tile.cover = v.poster;
          tile.videoId = v.id;
          tile.videoUrl = v.videoUrl;
        }
        map.set(key, tile);
      }
      tile.count += 1;
    }
    // Открытая плитка показывает и вложенные папки, поэтому и число на ней считается вместе с ними.
    const own = Array.from(map.values(), (tile) => [tile, tile.count] as const);
    const inner = new Set<string>();
    for (const [tile, count] of own) {
      const segs = tile.key.split('/');
      for (let n = segs.length - 1; n > 0; n -= 1) {
        const parent = map.get(segs.slice(0, n).join('/'));
        if (!parent) continue;
        parent.count += count;
        inner.add(tile.key);
      }
    }
    return Array.from(map.values())
      .filter((tile) => nestedTiles || !inner.has(tile.key))
      .sort((a, b) => a.label.localeCompare(b.label, lang === 'ru' ? 'ru' : 'en'));
  }, [gallery, libTab, filteredPhotos, filteredVideos, lang, nestedTiles]);

  const tabs: {
    id: MediaTab;
    icon: 'photo' | 'film' | 'music' | 'radio' | 'plug';
    label: string;
  }[] = [
    { id: 'photos', icon: 'photo', label: tr(lang, 'tabPhotos') },
    { id: 'video', icon: 'film', label: tr(lang, 'tabVideo') },
    { id: 'music', icon: 'music', label: tr(lang, 'tabMusic') },
    { id: 'streams', icon: 'radio', label: tr(lang, 'tabStreams') },
    { id: 'plugins', icon: 'plug', label: tr(lang, 'tabPlugins') },
  ];

  // Просмотр листает то же и в том же порядке, что видно в сетке.
  const openPhoto = (id: string) => onOpenPhoto(id, groupItems(filteredPhotos, currentGroup, lang).flatMap((g) => g.items.map((p) => p.id)));

  // Фото и видео телефона уходят в системную корзину (подтверждает система); на Android ниже 11 кнопки нет.
  const phoneBin = libTab === 'music' ? null : trashInfo();
  const mayTrash = phoneBin
    ? phoneBin.supported && role.restrictions.allowFileDelete
    : !childProfile;
  const askTrash = (ids: string[]) => {
    const onPhone = phoneBin ? phoneTrashable(ids) : [];
    if (onPhone.length) {
      trashOnPhone(onPhone);
      setSelectedIds([]);
    } else if (!childProfile) {
      setSelectedIds(ids);
      setConfirmTrashOpen(true);
    }
  };

  // Grid column sizing driven strictly by tileSize S/M/L
  const photoGridClass =
    currentSize === 'sm'
      ? 'grid-cols-4 sm:grid-cols-4 md:grid-cols-5 lg:grid-cols-6 gap-0.5 sm:gap-2.5'
      : currentSize === 'lg'
        ? 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4'
        : 'grid-cols-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-0.5 sm:gap-3';

  const videoGridClass =
    currentSize === 'sm'
      ? 'grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 gap-3'
      : currentSize === 'lg'
        ? 'grid-cols-1 sm:grid-cols-2 gap-5'
        : 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4';

  const musicGridClass =
    currentSize === 'sm'
      ? 'grid-cols-3 sm:grid-cols-4 md:grid-cols-5 gap-3'
      : currentSize === 'lg'
        ? 'grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 gap-4'
        : 'grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-3.5';

  const rowPadClass = prefs.density === 'compact' ? 'py-2' : 'py-2.5 sm:py-3';

  const currentTotalVisibleIds =
    libTab === 'photos'
      ? filteredPhotos.map((p) => p.id)
      : libTab === 'video'
        ? filteredVideos.map((v) => v.id)
        : filteredTracks.map((t) => t.id);

  const allSelected =
    currentTotalVisibleIds.length > 0 &&
    currentTotalVisibleIds.every((id) => selectedIds.includes(id));

  const moveBlock = (id: 'continue' | 'favorites' | 'library', dir: -1 | 1) => {
    setPrefs((prev) => {
      const idx = prev.blockOrder.indexOf(id);
      const nextIdx = idx + dir;
      if (idx < 0 || nextIdx < 0 || nextIdx >= prev.blockOrder.length) return prev;
      const copy = [...prev.blockOrder];
      const [moved] = copy.splice(idx, 1);
      copy.splice(nextIdx, 0, moved);
      return { ...prev, blockOrder: copy };
    });
  };

  const toggleBlockHidden = (id: 'continue' | 'favorites' | 'library') => {
    setPrefs((prev) => ({
      ...prev,
      hiddenBlocks: prev.hiddenBlocks.includes(id)
        ? prev.hiddenBlocks.filter((b) => b !== id)
        : [...prev.hiddenBlocks, id],
    }));
  };

  const handleAddStreamSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!streamUrl.trim()) return;
    onAddStream(streamTitle.trim() || streamUrl.trim(), streamUrl.trim());
    setStreamTitle('');
    setStreamUrl('');
  };

  const handleConfirmTrash = () => {
    if (isLibraryTab && selectedIds.length > 0) {
      onDeleteItems(libTab, selectedIds);
      setSelectedIds([]);
    }
    setConfirmTrashOpen(false);
  };

  // Helper: subtle remote-node badge (inverted logic — local files stay completely silent!)
  const renderRemoteBadge = (sourceKind?: string, sourceDevice?: string, compact = false) => {
    if (sourceKind !== 'remote') return null;
    return (
      <span
        className="inline-flex items-center gap-1 text-[10px] text-[var(--text-muted)] shrink-0"
        title={`${lang === 'ru' ? 'На устройстве семьи' : 'On family peer'}: ${sourceDevice ?? ''}`}
      >
        <Icon name="cloud" size={12} />
        {!compact && sourceDevice && (
          <span className="truncate max-w-[110px]">{sourceDevice}</span>
        )}
      </span>
    );
  };

  // Reusable Empty / Scanning / Error view
  const renderEmptyState = (title: string, desc: string) => (
    <div className="ms-card p-8 sm:p-10 text-center space-y-3">
      <div className="w-12 h-12 mx-auto rounded-2xl bg-[var(--bg-subtle)] text-[var(--text-muted)] flex items-center justify-center">
        <Icon name={libTab === 'photos' ? 'photo' : libTab === 'video' ? 'film' : 'music'} size={22} />
      </div>
      <div className="space-y-1">
        <h3 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h3>
        <p className="text-xs text-[var(--text-secondary)] max-w-sm mx-auto">
          {isPhone()
            ? lang === 'ru'
              ? 'Всё, что есть на телефоне, появляется здесь после сканирования. Выбирать файлы не нужно.'
              : 'Everything on the phone appears here after a scan. No need to pick files.'
            : desc}
        </p>
      </div>
      {childProfile && <ChildModeNotice lang={lang} place="media" />}
      <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
        {!childProfile && (
          <button type="button" onClick={triggerScan} disabled={scanningProgress !== null} className="ms-btn-primary text-xs">
            <Icon name="sync" size={14} className={scanningProgress !== null ? 'animate-spin' : ''} />
            <span>
              {isPhone()
                ? lang === 'ru' ? 'Найти файлы на этом телефоне' : 'Scan this phone'
                : lang === 'ru' ? 'Найти файлы на этом компьютере' : 'Scan this computer'}
            </span>
          </button>
        )}
        {(mediaQuery || selectedFolderTree !== '__all__') && (
          <button
            type="button"
            onClick={() => {
              setMediaQuery('');
              setSelectedFolderTree('__all__');
            }}
            className="ms-btn-secondary text-xs"
          >
            {lang === 'ru' ? 'Сбросить фильтр' : 'Clear filter'}
          </button>
        )}
      </div>
    </div>
  );

  // Grouping button options for active tab
  const groupOptions: { id: MediaGroupMode; icon: 'list' | 'grid' | 'folder' | 'folder-tree' | 'calendar' | 'layers' | 'headphones'; label: string }[] =
    libTab === 'music'
      ? [
          { id: 'flat', icon: 'list', label: lang === 'ru' ? 'Все' : 'All' },
          { id: 'folder', icon: 'folder', label: lang === 'ru' ? 'Папки' : 'Folders' },
          { id: 'album', icon: 'layers', label: lang === 'ru' ? 'Альбомы' : 'Albums' },
          { id: 'artist', icon: 'headphones', label: lang === 'ru' ? 'Исполнители' : 'Artists' },
          { id: 'tree', icon: 'folder-tree', label: lang === 'ru' ? 'Дерево' : 'Tree' },
        ]
      : libTab === 'photos'
        ? [
            { id: 'flat', icon: 'grid', label: lang === 'ru' ? 'Все' : 'All' },
            { id: 'folder', icon: 'folder', label: lang === 'ru' ? 'Папки' : 'Folders' },
            { id: 'date', icon: 'calendar', label: lang === 'ru' ? 'По датам' : 'Dates' },
            { id: 'tree', icon: 'folder-tree', label: lang === 'ru' ? 'Дерево' : 'Tree' },
          ]
        : [
            { id: 'flat', icon: 'grid', label: lang === 'ru' ? 'Все' : 'All' },
            { id: 'folder', icon: 'folder', label: lang === 'ru' ? 'Папки' : 'Folders' },
            { id: 'tree', icon: 'folder-tree', label: lang === 'ru' ? 'Дерево' : 'Tree' },
          ];

  // Сетка галереи с заголовками дней: куски режутся перед заголовком, поэтому ленивая подгрузка работает как раньше.
  const renderGalleryGrid = <T,>(
    entries: GalleryEntry<T>[],
    gridClass: string,
    renderTile: (item: T) => React.ReactNode,
  ) => (
    <div className="space-y-2.5">
      <Chunked
        items={entries}
        className={`grid ${gridClass}`}
        breakBefore={(entry, i) => i > 0 && entry.kind === 'day'}
      >
        {(entry) =>
          entry.kind === 'day' ? (
            <div
              key={`day-${entry.key}`}
              data-testid="gallery-date-header"
              className="col-span-full pt-2 pb-0.5 first:pt-0"
            >
              <span className="text-xs font-semibold text-[var(--text-secondary)]">{entry.label}</span>
            </div>
          ) : (
            renderTile(entry.item)
          )
        }
      </Chunked>
    </div>
  );

  // Video card/row renderer
  const renderVideoGridTile = (v: VideoItem) => {
    const pos = v.id === activeVideoId ? videoPosSec : videoPositions[v.id] ?? v.progressSec;
    const pct = Math.min(100, (pos / Math.max(1, v.durationSec)) * 100);
    const isSelected = selectedIds.includes(v.id);
    const isActive = v.id === activeVideoId;
    return (
      <article
        key={v.id}
        onContextMenu={(e) => {
          e.preventDefault();
          setContextMenuItem({
            x: e.clientX,
            y: e.clientY,
            title: v.title,
            fullPath: v.fullPath,
            kind: 'video',
            id: v.id,
          });
        }}
        className={`ms-card ms-interactive-card overflow-hidden flex flex-col group transition-colors ${
          isSelected ? 'border-[var(--accent)]' : ''
        }`}
      >
        <div className="relative aspect-[16/9] bg-black overflow-hidden ms-poster-sheen">
          <button
            type="button"
            onClick={() => onOpenVideo(v.id)}
            className="w-full h-full cursor-pointer block"
            aria-label={v.title}
          >
            {(v.poster && !badPosters[v.id]) || !v.videoUrl ? (
              <img
                src={v.poster}
                alt={v.title}
                loading="lazy"
                decoding="async"
                referrerPolicy="no-referrer"
                onError={() => markBadPoster(v.id)}
                className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
              />
            ) : (
              <VideoThumb id={v.id} src={v.videoUrl} />
            )}
            <div className="absolute inset-0 bg-black/0 group-hover:bg-black/35 transition-colors flex items-center justify-center">
              <span className="w-11 h-11 rounded-full bg-black/65 text-white border border-white/25 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                <Icon name={isActive && videoPlaying ? 'pause' : 'play'} size={18} />
              </span>
            </div>
          </button>

          {/* Checkbox */}
          <input
            type="checkbox"
            checked={isSelected}
            onChange={() => toggleSelected(v.id)}
            aria-label={`${lang === 'ru' ? 'Выбрать' : 'Select'} ${v.title}`}
            className={`accent-[var(--accent)] w-4 h-4 absolute top-2 left-2 cursor-pointer transition-opacity ${
              isSelected ? 'opacity-100' : 'opacity-70 sm:opacity-0 sm:group-hover:opacity-100'
            }`}
          />

          {/* Duration badge */}
          <span className="absolute bottom-2 right-2 px-1.5 py-0.5 rounded-md bg-black/75 text-white text-[10px] font-mono tabular-nums">
            {formatDuration(v.durationSec)}
          </span>

          {/* Watch progress bar */}
          {pct > 1 && (
            <div className="absolute bottom-0 inset-x-0 h-[3px] bg-white/25">
              <div
                className="h-full bg-[var(--accent)]"
                style={{ width: `${pct}%` }}
              />
            </div>
          )}
        </div>

        <div className="p-3 flex items-start justify-between gap-2">
          <button
            type="button"
            onClick={() => onOpenVideo(v.id)}
            className="min-w-0 flex-1 text-left cursor-pointer"
          >
            {(!gallery || fileNames) && (
              <div className="text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-snug">
              {v.title}
            </div>
            )}
            <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-[var(--text-muted)] tabular-nums">
              <span>{v.size}</span>
              {pos > 15 && (
                <span className="text-[var(--accent)]">
                  {lang === 'ru' ? 'с ' : 'at '}
                  {formatDuration(pos)}
                </span>
              )}
              {renderRemoteBadge(v.sourceKind, v.sourceDevice, true)}
            </div>
            {showTechDetails && v.fullPath && (
              <div className="mt-1 text-[10px] font-mono text-[var(--text-muted)] truncate">
                {v.fullPath}
              </div>
            )}
          </button>

          <button
            type="button"
            onClick={() => toggleFavorite(v.id)}
            className={`p-1 rounded-md cursor-pointer shrink-0 ${
              favoriteIds.includes(v.id)
                ? 'text-[var(--accent)]'
                : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
            }`}
            aria-label={lang === 'ru' ? 'В избранное' : 'Favorite'}
          >
            <Icon name="star" size={14} />
          </button>
        </div>
      </article>
    );
  };

  const renderVideoCollection = (items: VideoItem[]) => {
    if (gallery) {
      return renderGalleryGrid(
        galleryVideoEntries ?? buildGalleryEntries(items, lang),
        videoGridClass,
        renderVideoGridTile,
      );
    }
    const groups = groupItems(items, currentGroup, lang);
    return (
      <div className="space-y-4">
        {groups.map((grp) => {
          // В большой библиотеке сначала виден список папок (как альбомы в галерее), а не одна бесконечная лента.
          const isCollapsed = collapsedFolders[grp.key] ?? (groups.length > 1 && items.length > 120);
          return (
            <div key={grp.key} className="space-y-2.5">
              {grp.label && (
                <button
                  type="button"
                  onClick={() => toggleFolderCollapsed(grp.key, isCollapsed)}
                  data-testid="folder-group"
                  {...(currentGroup === 'folder'
                    ? folderTouch((x, y) => openFolderMenu(x, y, groupFolderPath(grp.items), grp.label))
                    : {})}
                  onContextMenu={(e) => {
                    if (currentGroup !== 'folder') return;
                    const fp = groupFolderPath(grp.items);
                    if (!fp) return;
                    e.preventDefault();
                    openFolderMenu(e.clientX, e.clientY, fp, grp.label);
                  }}
                  className="w-full flex items-center justify-between gap-2 px-1 py-1 text-left group cursor-pointer"
                  title={
                    showTechDetails
                      ? grp.items[0]?.fullPath
                      : grp.label
                  }
                >
                  <span className="inline-flex items-center gap-2 text-xs font-semibold text-[var(--text-primary)] min-w-0">
                    <Icon
                      name={isCollapsed ? 'chevron-right' : 'chevron-down'}
                      size={14}
                      className="text-[var(--text-muted)]"
                    />
                    <Icon name="folder" size={14} className="text-[var(--accent)]" />
                    <span className="truncate">{grp.label}</span>
                    <span className="text-[11px] font-normal text-[var(--text-muted)] tabular-nums">
                      {grp.items.length}
                    </span>
                  </span>
                </button>
              )}

              {!isCollapsed &&
                (currentView === 'grid' ? (
                  <div className="flex flex-col gap-2.5">
                    <Chunked items={grp.items} className={`grid ${videoGridClass}`}>
                      {(v) => renderVideoGridTile(v)}
                    </Chunked>
                  </div>
                ) : currentView === 'table' ? (
                  <div className="ms-card overflow-x-auto">
                    <table className="w-full text-left border-collapse text-xs">
                      <thead>
                        <tr className="border-b border-[var(--border-hairline)] text-[11px] text-[var(--text-muted)] bg-[var(--bg-subtle)]/40">
                          <th className="py-2 pl-3 pr-2 w-8">
                            <input
                              type="checkbox"
                              checked={
                                grp.items.length > 0 &&
                                grp.items.every((v) => selectedIds.includes(v.id))
                              }
                              onChange={() => {
                                const allSel = grp.items.every((v) => selectedIds.includes(v.id));
                                setSelectedIds((prev) =>
                                  allSel
                                    ? prev.filter((id) => !grp.items.some((v) => v.id === id))
                                    : Array.from(new Set([...prev, ...grp.items.map((v) => v.id)]))
                                );
                              }}
                              aria-label={lang === 'ru' ? 'Выбрать все' : 'Select all'}
                              className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                            />
                          </th>
                          {renderSortTh('name', lang === 'ru' ? 'Название' : 'Name')}
                          {prefs.showColumns.folder && (
                            <th className="py-2 px-3 font-medium whitespace-nowrap">
                              {lang === 'ru' ? 'Папка' : 'Folder'}
                            </th>
                          )}
                          {prefs.showColumns.date &&
                            renderSortTh('date', lang === 'ru' ? 'Дата' : 'Date')}
                          {prefs.showColumns.duration &&
                            renderSortTh('duration', lang === 'ru' ? 'Длительность' : 'Duration', 'right')}
                          <th className="py-2 px-3 font-medium whitespace-nowrap hidden md:table-cell">
                            {lang === 'ru' ? 'Качество' : 'Quality'}
                          </th>
                          {prefs.showColumns.size &&
                            renderSortTh('size', lang === 'ru' ? 'Размер' : 'Size', 'right')}
                          <th className="py-2 px-3 font-medium text-right whitespace-nowrap">
                            {lang === 'ru' ? 'Действия' : 'Actions'}
                          </th>
                        </tr>
                      </thead>
                      <Chunked items={grp.items} tag="tbody" className="divide-y divide-[var(--border-hairline)]">
                        {(v) => {
                          const pos =
                            v.id === activeVideoId
                              ? videoPosSec
                              : videoPositions[v.id] ?? v.progressSec;
                          const isSelected = selectedIds.includes(v.id);
                          const isFav = favoriteIds.includes(v.id);
                          return (
                            <tr
                              key={v.id}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                setContextMenuItem({
                                  x: e.clientX,
                                  y: e.clientY,
                                  title: v.title,
                                  fullPath: v.fullPath,
                                  kind: 'video',
                                  id: v.id,
                                });
                              }}
                              className={`hover:bg-[var(--bg-hover)] transition-colors ${
                                isSelected ? 'bg-[var(--bg-active)]' : ''
                              }`}
                            >
                              <td className={`pl-3 pr-2 ${rowPadClass}`}>
                                <input
                                  type="checkbox"
                                  checked={isSelected}
                                  onChange={() => toggleSelected(v.id)}
                                  aria-label={v.title}
                                  className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                                />
                              </td>
                              <td className={`px-3 ${rowPadClass} max-w-[300px]`}>
                                <button
                                  type="button"
                                  onClick={() => onOpenVideo(v.id)}
                                  className="text-left font-medium text-[var(--text-primary)] hover:text-[var(--accent)] cursor-pointer truncate block max-w-full"
                                  title={showTechDetails && v.fullPath ? v.fullPath : v.title}
                                >
                                  {v.title}
                                </button>
                                {(pos > 5 || v.sourceKind === 'remote') && (
                                  <div className="text-[10px] text-[var(--text-muted)] tabular-nums mt-0.5 flex items-center gap-2">
                                    {pos > 5 && (
                                      <span>
                                        {lang === 'ru' ? 'с' : 'at'} {formatDuration(pos)}
                                      </span>
                                    )}
                                    {v.sourceKind === 'remote' && v.sourceDevice && (
                                      <span>{v.sourceDevice}</span>
                                    )}
                                  </div>
                                )}
                              </td>
                              {prefs.showColumns.folder && (
                                <td className={`px-3 ${rowPadClass} text-[var(--text-secondary)] whitespace-nowrap`}>
                                  {v.folder}
                                </td>
                              )}
                              {prefs.showColumns.date && (
                                <td className={`px-3 ${rowPadClass} text-[var(--text-muted)] tabular-nums whitespace-nowrap`}>
                                  {v.dateIso}
                                </td>
                              )}
                              {prefs.showColumns.duration && (
                                <td className={`px-3 ${rowPadClass} text-right text-[var(--text-muted)] tabular-nums whitespace-nowrap`}>
                                  {formatDuration(v.durationSec)}
                                </td>
                              )}
                              <td className={`px-3 ${rowPadClass} text-[var(--text-muted)] tabular-nums whitespace-nowrap hidden md:table-cell`}>
                                {v.resolution}
                                {showTechDetails ? ` · ${v.codec}` : ''}
                              </td>
                              {prefs.showColumns.size && (
                                <td className={`px-3 ${rowPadClass} text-right text-[var(--text-secondary)] tabular-nums whitespace-nowrap`}>
                                  {v.size}
                                </td>
                              )}
                              <td className={`px-3 ${rowPadClass} text-right whitespace-nowrap`}>
                                <div className="inline-flex items-center gap-2.5 text-[11px]">
                                  <button
                                    type="button"
                                    onClick={() => toggleFavorite(v.id)}
                                    className={`cursor-pointer ${
                                      isFav
                                        ? 'text-[var(--accent)] font-semibold'
                                        : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                                    }`}
                                  >
                                    {isFav ? '★' : '☆'}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => onOpenVideo(v.id)}
                                    className="text-[var(--accent)] hover:underline cursor-pointer"
                                  >
                                    {lang === 'ru' ? 'Открыть' : 'Open'}
                                  </button>
                                </div>
                              </td>
                            </tr>
                          );
                        }}
                      </Chunked>
                    </table>
                  </div>
                ) : (
                  <div className="ms-card divide-y divide-[var(--border-hairline)] overflow-hidden">
                    <Chunked items={grp.items} className="divide-y divide-[var(--border-hairline)]">
                      {(v) => {
                      const pos = v.id === activeVideoId ? videoPosSec : videoPositions[v.id] ?? v.progressSec;
                      const isSelected = selectedIds.includes(v.id);
                      const isFav = favoriteIds.includes(v.id);
                      return (
                        <div
                          key={v.id}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setContextMenuItem({
                              x: e.clientX,
                              y: e.clientY,
                              title: v.title,
                              fullPath: v.fullPath,
                              kind: 'video',
                              id: v.id,
                            });
                          }}
                          className={`px-3 ${rowPadClass} flex items-center gap-3 hover:bg-[var(--bg-hover)] transition-colors ${
                            isSelected ? 'bg-[var(--bg-active)]' : ''
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={isSelected}
                            onChange={() => toggleSelected(v.id)}
                            aria-label={v.title}
                            className="accent-[var(--accent)] w-3.5 h-3.5 shrink-0 cursor-pointer"
                          />

                          <button
                            type="button"
                            onClick={() => onOpenVideo(v.id)}
                            className="min-w-0 flex-1 text-left cursor-pointer flex flex-col sm:flex-row sm:items-center sm:justify-between gap-0.5 sm:gap-4"
                          >
                            <span className="text-xs sm:text-sm font-medium text-[var(--text-primary)] truncate">
                              {v.title}
                            </span>
                            <span className="flex flex-wrap items-center gap-x-3 text-[11px] text-[var(--text-muted)] tabular-nums shrink-0">
                              {prefs.showColumns.folder && <span>{v.folder}</span>}
                              {prefs.showColumns.date && <span className="hidden sm:inline">{v.dateIso}</span>}
                              {pos > 5 && (
                                <span className="text-[var(--accent)]">
                                  {formatDuration(pos)} / {formatDuration(v.durationSec)}
                                </span>
                              )}
                              {pos <= 5 && prefs.showColumns.duration && (
                                <span>{formatDuration(v.durationSec)}</span>
                              )}
                              {prefs.showColumns.size && (
                                <span className="w-14 text-right hidden md:inline">{v.size}</span>
                              )}
                              {v.sourceKind === 'remote' && v.sourceDevice && (
                                <span>{v.sourceDevice}</span>
                              )}
                            </span>
                          </button>

                          <button
                            type="button"
                            onClick={() => toggleFavorite(v.id)}
                            className={`text-xs px-1 cursor-pointer shrink-0 ${
                              isFav
                                ? 'text-[var(--accent)]'
                                : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                            }`}
                            aria-label={lang === 'ru' ? 'В избранное' : 'Favorite'}
                          >
                            {isFav ? '★' : '☆'}
                          </button>
                        </div>
                      );
                    }}
                    </Chunked>
                  </div>
                ))}
            </div>
          );
        })}
      </div>
    );
  };

  // Photos grid/list renderer
  const renderPhotoGridTile = (photo: PhotoItem) => {
    const isSelected = selectedIds.includes(photo.id);
    return (
      <article
        key={photo.id}
        onContextMenu={(e) => {
          e.preventDefault();
          setContextMenuItem({
            x: e.clientX,
            y: e.clientY,
            title: photo.title,
            fullPath: photo.fullPath,
            kind: 'photos',
            id: photo.id,
          });
        }}
        className={`group relative aspect-square rounded-sm sm:rounded-xl overflow-hidden bg-[var(--bg-elevated)] border ms-interactive-card ms-poster-sheen transition-colors ${
          isSelected
            ? 'border-[var(--accent)] ring-2 ring-[var(--accent-soft)]'
            : 'border-[var(--border-hairline)]'
        }`}
      >
        <button
          type="button"
          onClick={() => openPhoto(photo.id)}
          className="w-full h-full block cursor-pointer"
          aria-label={photo.title}
        >
          <img
            src={photo.thumb || photo.src}
            alt={photo.title}
            loading="lazy"
            decoding="async"
            referrerPolicy="no-referrer"
            className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.04]"
          />
        </button>

        {/* Top selection checkbox + subtle remote badge only when NOT local */}
        <div className="absolute top-2 inset-x-2 flex items-center justify-between pointer-events-none">
          <input
            type="checkbox"
            checked={isSelected}
            onChange={() => toggleSelected(photo.id)}
            aria-label={photo.title}
            className={`pointer-events-auto accent-[var(--accent)] w-4 h-4 cursor-pointer transition-opacity ${
              isSelected
                ? 'opacity-100'
                : 'opacity-70 sm:opacity-0 sm:group-hover:opacity-100'
            }`}
          />
          {photo.sourceKind === 'remote' && (
            <span
              className="p-1 rounded-md bg-black/55 text-white backdrop-blur-sm"
              title={`${lang === 'ru' ? 'На устройстве семьи' : 'On peer'}: ${photo.sourceDevice ?? ''}`}
            >
              <Icon name="cloud" size={11} />
            </span>
          )}
          {photo.isDocument && (
            <span
              className="px-1.5 py-0.5 rounded-md bg-black/60 text-white text-[10px] font-medium backdrop-blur-sm inline-flex items-center gap-1"
              title={lang === 'ru' ? 'Отправлено в «Документы»' : 'Sent to Documents'}
            >
              <Icon name="files" size={10} />
              {lang === 'ru' ? 'Документ' : 'Document'}
            </span>
          )}
        </div>

        {gallery && fileNames && (
          <div
            data-testid="gallery-name"
            className="absolute inset-x-0 bottom-0 px-1.5 pt-4 pb-1 bg-gradient-to-t from-black/80 to-transparent text-white text-[10px] truncate pointer-events-none"
          >
            {photo.title}
          </div>
        )}

        {/* Minimal hover caption — zero ".." or "Только локально" noise */}
        {currentSize !== 'sm' && (
          <div className="absolute inset-x-0 bottom-0 p-2 pt-6 bg-gradient-to-t from-black/80 via-black/35 to-transparent text-white opacity-0 group-hover:opacity-100 transition-opacity pointer-events-none flex items-end justify-between gap-1.5">
            <span className="text-[11px] font-medium truncate">
              {photo.title}
            </span>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                toggleFavorite(photo.id);
              }}
              className={`pointer-events-auto shrink-0 cursor-pointer ${
                favoriteIds.includes(photo.id)
                  ? 'text-[var(--accent)]'
                  : 'text-white/80 hover:text-white'
              }`}
              aria-label={lang === 'ru' ? 'В избранное' : 'Favorite'}
            >
              <Icon name="star" size={13} />
            </button>
          </div>
        )}
      </article>
    );
  };

  const renderPhotoCollection = (items: PhotoItem[]) => {
    if (gallery) {
      return renderGalleryGrid(
        galleryPhotoEntries ?? buildGalleryEntries(items, lang),
        photoGridClass,
        renderPhotoGridTile,
      );
    }
    const groups = groupItems(items, currentGroup, lang);
    return (
      <div className="space-y-4">
        {groups.map((grp) => {
          // В большой библиотеке сначала виден список папок (как альбомы в галерее), а не одна бесконечная лента.
          const isCollapsed = collapsedFolders[grp.key] ?? (groups.length > 1 && items.length > 120);
          return (
            <div key={grp.key} className="space-y-2.5">
              {grp.label && (
                <button
                  type="button"
                  onClick={() => toggleFolderCollapsed(grp.key, isCollapsed)}
                  data-testid="folder-group"
                  {...(currentGroup === 'folder'
                    ? folderTouch((x, y) => openFolderMenu(x, y, groupFolderPath(grp.items), grp.label))
                    : {})}
                  onContextMenu={(e) => {
                    if (currentGroup !== 'folder') return;
                    const fp = groupFolderPath(grp.items);
                    if (!fp) return;
                    e.preventDefault();
                    openFolderMenu(e.clientX, e.clientY, fp, grp.label);
                  }}
                  className="w-full flex items-center gap-2 px-1 py-1 text-left cursor-pointer"
                >
                  <Icon
                    name={isCollapsed ? 'chevron-right' : 'chevron-down'}
                    size={14}
                    className="text-[var(--text-muted)]"
                  />
                  <Icon
                    name={currentGroup === 'date' ? 'calendar' : 'folder'}
                    size={14}
                    className="text-[var(--accent)]"
                  />
                  <span className="text-xs font-semibold text-[var(--text-primary)]">
                    {grp.label}
                  </span>
                  <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
                    {grp.items.length}
                  </span>
                </button>
              )}

              {!isCollapsed &&
                (currentView === 'grid' ? (
                  <div className="flex flex-col gap-2.5">
                    <Chunked items={grp.items} className={`grid ${photoGridClass}`}>
                      {(photo) => renderPhotoGridTile(photo)}
                    </Chunked>
                  </div>
                ) : currentView === 'table' ? (
                  <div className="ms-card overflow-x-auto">
                    <table className="w-full text-left border-collapse text-xs">
                      <thead>
                        <tr className="border-b border-[var(--border-hairline)] text-[11px] text-[var(--text-muted)] bg-[var(--bg-subtle)]/40">
                          <th className="py-2 pl-3 pr-2 w-8">
                            <input
                              type="checkbox"
                              checked={
                                grp.items.length > 0 &&
                                grp.items.every((p) => selectedIds.includes(p.id))
                              }
                              onChange={() => {
                                const allSel = grp.items.every((p) => selectedIds.includes(p.id));
                                setSelectedIds((prev) =>
                                  allSel
                                    ? prev.filter((id) => !grp.items.some((p) => p.id === id))
                                    : Array.from(new Set([...prev, ...grp.items.map((p) => p.id)]))
                                );
                              }}
                              aria-label={lang === 'ru' ? 'Выбрать все' : 'Select all'}
                              className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                            />
                          </th>
                          {renderSortTh('name', lang === 'ru' ? 'Название' : 'Name')}
                          {prefs.showColumns.folder && (
                            <th className="py-2 px-3 font-medium whitespace-nowrap">
                              {lang === 'ru' ? 'Папка' : 'Folder'}
                            </th>
                          )}
                          {prefs.showColumns.date &&
                            renderSortTh('date', lang === 'ru' ? 'Дата' : 'Date')}
                          <th className="py-2 px-3 font-medium whitespace-nowrap hidden md:table-cell">
                            {lang === 'ru' ? 'Разрешение' : 'Dimensions'}
                          </th>
                          {prefs.showColumns.size &&
                            renderSortTh('size', lang === 'ru' ? 'Размер' : 'Size', 'right')}
                          {SHOW_PHOTO_FAMILY_ACCESS && (
                          <th className="py-2 px-3 font-medium text-right whitespace-nowrap">
                            {lang === 'ru' ? 'Доступ' : 'Access'}
                          </th>
                          )}
                        </tr>
                      </thead>
                      <Chunked items={grp.items} tag="tbody" className="divide-y divide-[var(--border-hairline)]">
                        {(photo) => {
                          const globalIdx = photoIndex.get(photo.id) ?? -1;
                          const isSelected = selectedIds.includes(photo.id);
                          return (
                            <tr
                              key={photo.id}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                setContextMenuItem({
                                  x: e.clientX,
                                  y: e.clientY,
                                  title: photo.title,
                                  fullPath: photo.fullPath,
                                  kind: 'photos',
                                  id: photo.id,
                                });
                              }}
                              className={`hover:bg-[var(--bg-hover)] transition-colors ${
                                isSelected ? 'bg-[var(--bg-active)]' : ''
                              }`}
                            >
                              <td className={`pl-3 pr-2 ${rowPadClass}`}>
                                <input
                                  type="checkbox"
                                  checked={isSelected}
                                  onChange={() => toggleSelected(photo.id)}
                                  aria-label={photo.title}
                                  className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                                />
                              </td>
                              <td className={`px-3 ${rowPadClass} max-w-[300px]`}>
                                <button
                                  type="button"
                                  onClick={() => openPhoto(photo.id)}
                                  className="text-left font-medium text-[var(--text-primary)] hover:text-[var(--accent)] cursor-pointer truncate block max-w-full"
                                  title={showTechDetails && photo.fullPath ? photo.fullPath : photo.title}
                                >
                                  {photo.title}
                                </button>
                                {photo.isDocument && (
                                  <span className="inline-flex items-center gap-1 mt-0.5 px-1.5 py-0.5 rounded-md bg-[var(--accent-soft)] text-[var(--accent)] text-[10px] font-medium">
                                    <Icon name="files" size={10} />
                                    {lang === 'ru' ? 'Документ' : 'Document'}
                                  </span>
                                )}
                                {photo.sourceKind === 'remote' && photo.sourceDevice && (
                                  <div className="text-[10px] text-[var(--text-muted)] mt-0.5">
                                    {photo.sourceDevice}
                                  </div>
                                )}
                              </td>
                              {prefs.showColumns.folder && (
                                <td className={`px-3 ${rowPadClass} text-[var(--text-secondary)] whitespace-nowrap`}>
                                  {photo.folder}
                                </td>
                              )}
                              {prefs.showColumns.date && (
                                <td className={`px-3 ${rowPadClass} text-[var(--text-muted)] tabular-nums whitespace-nowrap`}>
                                  {photo.dateIso}
                                </td>
                              )}
                              <td className={`px-3 ${rowPadClass} text-[var(--text-muted)] tabular-nums whitespace-nowrap hidden md:table-cell`}>
                                {photo.dimensions}
                              </td>
                              {prefs.showColumns.size && (
                                <td className={`px-3 ${rowPadClass} text-right text-[var(--text-secondary)] tabular-nums whitespace-nowrap`}>
                                  {photo.size}
                                </td>
                              )}
                              {SHOW_PHOTO_FAMILY_ACCESS && (
                              <td className={`px-3 ${rowPadClass} text-right whitespace-nowrap`}>
                                <button
                                  type="button"
                                  onClick={() => onTogglePhotoShare(photo.id)}
                                  className="text-[11px] font-medium cursor-pointer"
                                  style={{
                                    color: photo.sharedWithFamily
                                      ? 'var(--status-ok)'
                                      : 'var(--text-muted)',
                                  }}
                                >
                                  {photo.sharedWithFamily
                                    ? lang === 'ru'
                                      ? 'Семья'
                                      : 'Family'
                                    : lang === 'ru'
                                      ? 'Личное'
                                      : 'Private'}
                                </button>
                              </td>
                              )}
                            </tr>
                          );
                        }}
                      </Chunked>
                    </table>
                  </div>
                ) : (
                  <div className="ms-card divide-y divide-[var(--border-hairline)] overflow-hidden">
                    <Chunked items={grp.items} className="divide-y divide-[var(--border-hairline)]">
                      {(photo) => {
                      const globalIdx = photoIndex.get(photo.id) ?? -1;
                      const isSelected = selectedIds.includes(photo.id);
                      return (
                        <div
                          key={photo.id}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setContextMenuItem({
                              x: e.clientX,
                              y: e.clientY,
                              title: photo.title,
                              fullPath: photo.fullPath,
                              kind: 'photos',
                              id: photo.id,
                            });
                          }}
                          className={`px-3 ${rowPadClass} flex items-center gap-3 hover:bg-[var(--bg-hover)] ${
                            isSelected ? 'bg-[var(--bg-active)]' : ''
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={isSelected}
                            onChange={() => toggleSelected(photo.id)}
                            aria-label={photo.title}
                            className="accent-[var(--accent)] w-3.5 h-3.5 shrink-0 cursor-pointer"
                          />
                          <button
                            type="button"
                            onClick={() => openPhoto(photo.id)}
                            className="min-w-0 flex-1 text-left cursor-pointer flex flex-col sm:flex-row sm:items-center sm:justify-between gap-0.5 sm:gap-4"
                          >
                            <span className="text-xs sm:text-sm font-medium text-[var(--text-primary)] truncate">
                              {photo.title}
                            </span>
                            <span className="flex flex-wrap items-center gap-x-3 text-[11px] text-[var(--text-muted)] tabular-nums shrink-0">
                              {prefs.showColumns.folder && <span>{photo.folder}</span>}
                              {prefs.showColumns.date && <span className="hidden sm:inline">{photo.dateIso}</span>}
                              {prefs.showColumns.size && (
                                <span className="w-14 text-right">{photo.size}</span>
                              )}
                              {photo.sourceKind === 'remote' && photo.sourceDevice && (
                                <span>{photo.sourceDevice}</span>
                              )}
                            </span>
                          </button>
                          {SHOW_PHOTO_FAMILY_ACCESS && (
                          <button
                            type="button"
                            onClick={() => onTogglePhotoShare(photo.id)}
                            className="text-[11px] font-medium cursor-pointer shrink-0"
                            style={{
                              color: photo.sharedWithFamily
                                ? 'var(--status-ok)'
                                : 'var(--text-muted)',
                            }}
                          >
                            {photo.sharedWithFamily
                              ? lang === 'ru'
                                ? 'Семья'
                                : 'Family'
                              : lang === 'ru'
                                ? 'Личное'
                                : 'Private'}
                          </button>
                          )}
                        </div>
                      );
                    }}
                    </Chunked>
                  </div>
                ))}
            </div>
          );
        })}
      </div>
    );
  };

  // Music tracks renderer (list or clean 1:1 album grid)
  const renderMusicCollection = (items: MusicTrack[]) => {
    const groups = groupItems(items, currentGroup, lang);
    return (
      <div className="space-y-4">
        {groups.map((grp) => {
          // В большой библиотеке сначала виден список папок (как альбомы в галерее), а не одна бесконечная лента.
          const isCollapsed = collapsedFolders[grp.key] ?? (groups.length > 1 && items.length > 120);
          return (
            <div key={grp.key} className="space-y-2">
              {grp.label && (
                <button
                  type="button"
                  onClick={() => toggleFolderCollapsed(grp.key, isCollapsed)}
                  data-testid="folder-group"
                  {...(currentGroup === 'folder'
                    ? folderTouch((x, y) => openFolderMenu(x, y, groupFolderPath(grp.items), grp.label))
                    : {})}
                  onContextMenu={(e) => {
                    if (currentGroup !== 'folder') return;
                    const fp = groupFolderPath(grp.items);
                    if (!fp) return;
                    e.preventDefault();
                    openFolderMenu(e.clientX, e.clientY, fp, grp.label);
                  }}
                  className="w-full flex items-center gap-2 px-1 py-1 text-left cursor-pointer"
                  title={showTechDetails ? grp.items[0]?.fullPath : grp.label}
                >
                  <Icon
                    name={isCollapsed ? 'chevron-right' : 'chevron-down'}
                    size={14}
                    className="text-[var(--text-muted)]"
                  />
                  <Icon
                    name={
                      currentGroup === 'album'
                        ? 'layers'
                        : currentGroup === 'artist'
                          ? 'headphones'
                          : 'folder'
                    }
                    size={14}
                    className="text-[var(--accent)]"
                  />
                  <span className="text-xs font-semibold text-[var(--text-primary)] truncate">
                    {grp.label}
                  </span>
                  <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
                    {grp.items.length}
                  </span>
                </button>
              )}

              {!isCollapsed &&
                (currentView === 'grid' ? (
                  <div className="flex flex-col gap-2.5">
                    <Chunked items={grp.items} className={`grid ${musicGridClass}`}>
                      {(track) => {
                      const isCurrent = track.id === currentTrackId;
                      const isSelected = selectedIds.includes(track.id);
                      const artistLabel =
                        track.artist.trim() ||
                        track.folder ||
                        (lang === 'ru' ? 'Без исполнителя' : 'Unknown artist');
                      return (
                        <article
                          key={track.id}
                          className={`ms-card ms-interactive-card p-2.5 flex flex-col gap-2.5 group ${
                            isCurrent || isSelected ? 'border-[var(--accent)]' : ''
                          }`}
                        >
                          <div className="relative aspect-square rounded-xl overflow-hidden bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
                            <button
                              type="button"
                              onClick={() => onToggleMusicPlay(track.id)}
                              className="w-full h-full flex items-center justify-center cursor-pointer"
                            >
                              {track.cover ? (
                                <img
                                  src={track.cover}
                                  alt={track.title}
                                  referrerPolicy="no-referrer"
                                  className="w-full h-full object-cover"
                                />
                              ) : (
                                <Icon name="music" size={32} className="text-[var(--text-muted)]" />
                              )}
                              <div
                                className={`absolute inset-0 bg-black/35 flex items-center justify-center transition-opacity ${
                                  isCurrent && isMusicPlaying
                                    ? 'opacity-100'
                                    : 'opacity-0 group-hover:opacity-100'
                                }`}
                              >
                                <span className="w-10 h-10 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center shadow-lg">
                                  <Icon
                                    name={isCurrent && isMusicPlaying ? 'pause' : 'play'}
                                    size={16}
                                  />
                                </span>
                              </div>
                            </button>
                            <input
                              type="checkbox"
                              checked={isSelected}
                              onChange={() => toggleSelected(track.id)}
                              aria-label={track.title}
                              className={`accent-[var(--accent)] w-4 h-4 absolute top-2 left-2 cursor-pointer transition-opacity ${
                                isSelected ? 'opacity-100' : 'opacity-70 sm:opacity-0 sm:group-hover:opacity-100'
                              }`}
                            />
                          </div>

                          <div className="min-w-0">
                            <div
                              className={`text-xs font-semibold truncate ${
                                isCurrent
                                  ? 'text-[var(--accent)]'
                                  : 'text-[var(--text-primary)]'
                              }`}
                            >
                              {track.title}
                            </div>
                            <div className="text-[11px] text-[var(--text-muted)] truncate flex items-center gap-1">
                              <span className="truncate">{artistLabel}</span>
                              {renderRemoteBadge(track.sourceKind, track.sourceDevice, true)}
                            </div>
                          </div>
                        </article>
                      );
                    }}
                    </Chunked>
                  </div>
                ) : currentView === 'table' ? (
                  <div className="ms-card overflow-x-auto">
                    <table className="w-full text-left border-collapse text-xs">
                      <thead>
                        <tr className="border-b border-[var(--border-hairline)] text-[11px] text-[var(--text-muted)] bg-[var(--bg-subtle)]/40">
                          <th className="py-2 pl-3 pr-2 w-8">
                            <input
                              type="checkbox"
                              checked={
                                grp.items.length > 0 &&
                                grp.items.every((t) => selectedIds.includes(t.id))
                              }
                              onChange={() => {
                                const allSel = grp.items.every((t) => selectedIds.includes(t.id));
                                setSelectedIds((prev) =>
                                  allSel
                                    ? prev.filter((id) => !grp.items.some((t) => t.id === id))
                                    : Array.from(new Set([...prev, ...grp.items.map((t) => t.id)]))
                                );
                              }}
                              aria-label={lang === 'ru' ? 'Выбрать все' : 'Select all'}
                              className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                            />
                          </th>
                          {renderSortTh('name', lang === 'ru' ? 'Трек' : 'Track')}
                          <th className="py-2 px-3 font-medium whitespace-nowrap">
                            {lang === 'ru' ? 'Исполнитель' : 'Artist'}
                          </th>
                          {prefs.showColumns.folder && (
                            <th className="py-2 px-3 font-medium whitespace-nowrap hidden sm:table-cell">
                              {lang === 'ru' ? 'Папка' : 'Folder'}
                            </th>
                          )}
                          {prefs.showColumns.duration &&
                            renderSortTh('duration', lang === 'ru' ? 'Длительность' : 'Duration', 'right')}
                          {prefs.showColumns.size &&
                            renderSortTh('size', lang === 'ru' ? 'Размер' : 'Size', 'right', 'hidden md:table-cell')}
                          <th className="py-2 px-3 font-medium text-right whitespace-nowrap">
                            {lang === 'ru' ? 'Действия' : 'Actions'}
                          </th>
                        </tr>
                      </thead>
                      <Chunked items={grp.items} tag="tbody" className="divide-y divide-[var(--border-hairline)]">
                        {(track) => {
                          const isCurrent = track.id === currentTrackId;
                          const isSelected = selectedIds.includes(track.id);
                          const isFav = favoriteIds.includes(track.id);
                          const artistLabel =
                            track.artist.trim() ||
                            (lang === 'ru' ? 'Без исполнителя' : 'Unknown artist');
                          return (
                            <tr
                              key={track.id}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                setContextMenuItem({
                                  x: e.clientX,
                                  y: e.clientY,
                                  title: track.title,
                                  fullPath: track.fullPath,
                                  kind: 'music',
                                  id: track.id,
                                });
                              }}
                              className={`hover:bg-[var(--bg-hover)] transition-colors ${
                                isCurrent
                                  ? 'bg-[var(--bg-active)]'
                                  : isSelected
                                    ? 'bg-[var(--accent-soft)]'
                                    : ''
                              }`}
                            >
                              <td className={`pl-3 pr-2 ${rowPadClass}`}>
                                <input
                                  type="checkbox"
                                  checked={isSelected}
                                  onChange={() => toggleSelected(track.id)}
                                  aria-label={track.title}
                                  className="accent-[var(--accent)] w-3.5 h-3.5 cursor-pointer"
                                />
                              </td>
                              <td className={`px-3 ${rowPadClass} max-w-[280px]`}>
                                <button
                                  type="button"
                                  onClick={() => onToggleMusicPlay(track.id)}
                                  className={`text-left font-medium cursor-pointer truncate block max-w-full ${
                                    isCurrent
                                      ? 'text-[var(--accent)]'
                                      : 'text-[var(--text-primary)] hover:text-[var(--accent)]'
                                  }`}
                                  title={showTechDetails && track.fullPath ? track.fullPath : track.title}
                                >
                                  {track.title}
                                </button>
                                {(showTechDetails || (track.sourceKind === 'remote' && track.sourceDevice)) && (
                                  <div className="text-[10px] text-[var(--text-muted)] mt-0.5 tabular-nums">
                                    {track.sourceKind === 'remote' && track.sourceDevice
                                      ? track.sourceDevice
                                      : ''}
                                    {showTechDetails
                                      ? `${track.sourceKind === 'remote' && track.sourceDevice ? ' · ' : ''}${track.format} ${track.bitrate}`
                                      : ''}
                                  </div>
                                )}
                              </td>
                              <td className={`px-3 ${rowPadClass} text-[var(--text-secondary)] whitespace-nowrap max-w-[180px] truncate`}>
                                {artistLabel}
                              </td>
                              {prefs.showColumns.folder && (
                                <td className={`px-3 ${rowPadClass} text-[var(--text-muted)] whitespace-nowrap hidden sm:table-cell`}>
                                  {track.folder}
                                </td>
                              )}
                              {prefs.showColumns.duration && (
                                <td className={`px-3 ${rowPadClass} text-right text-[var(--text-muted)] tabular-nums whitespace-nowrap`}>
                                  {formatDuration(track.durationSec)}
                                </td>
                              )}
                              {prefs.showColumns.size && (
                                <td className={`px-3 ${rowPadClass} text-right text-[var(--text-secondary)] tabular-nums whitespace-nowrap hidden md:table-cell`}>
                                  {track.size}
                                </td>
                              )}
                              <td className={`px-3 ${rowPadClass} text-right whitespace-nowrap`}>
                                <div className="inline-flex items-center gap-2.5 text-[11px]">
                                  <button
                                    type="button"
                                    onClick={() => toggleFavorite(track.id)}
                                    className={`cursor-pointer ${
                                      isFav
                                        ? 'text-[var(--accent)] font-semibold'
                                        : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                                    }`}
                                  >
                                    {isFav ? '★' : '☆'}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => onToggleMusicPlay(track.id)}
                                    className="text-[var(--accent)] hover:underline cursor-pointer"
                                  >
                                    {isCurrent && isMusicPlaying
                                      ? lang === 'ru'
                                        ? 'Пауза'
                                        : 'Pause'
                                      : lang === 'ru'
                                        ? 'Играть'
                                        : 'Play'}
                                  </button>
                                </div>
                              </td>
                            </tr>
                          );
                        }}
                      </Chunked>
                    </table>
                  </div>
                ) : (
                  <div className="ms-card divide-y divide-[var(--border-hairline)] overflow-hidden">
                    <Chunked items={grp.items} className="divide-y divide-[var(--border-hairline)]">
                      {(track) => {
                      const isCurrent = track.id === currentTrackId;
                      const isSelected = selectedIds.includes(track.id);
                      const isFav = favoriteIds.includes(track.id);
                      const artistLabel =
                        track.artist.trim() ||
                        (lang === 'ru' ? 'Без исполнителя' : 'Unknown artist');
                      return (
                        <div
                          key={track.id}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setContextMenuItem({
                              x: e.clientX,
                              y: e.clientY,
                              title: track.title,
                              fullPath: track.fullPath,
                              kind: 'music',
                              id: track.id,
                            });
                          }}
                          className={`px-3 ${rowPadClass} flex items-center gap-3 hover:bg-[var(--bg-hover)] transition-colors ${
                            isCurrent
                              ? 'bg-[var(--bg-active)]'
                              : isSelected
                                ? 'bg-[var(--accent-soft)]'
                                : ''
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={isSelected}
                            onChange={() => toggleSelected(track.id)}
                            aria-label={track.title}
                            className="accent-[var(--accent)] w-3.5 h-3.5 shrink-0 cursor-pointer"
                          />

                          <button
                            type="button"
                            onClick={() => onToggleMusicPlay(track.id)}
                            className="min-w-0 flex-1 text-left cursor-pointer flex flex-col sm:flex-row sm:items-center sm:justify-between gap-0.5 sm:gap-4"
                          >
                            <span
                              className={`text-xs sm:text-sm font-medium truncate ${
                                isCurrent
                                  ? 'text-[var(--accent)]'
                                  : 'text-[var(--text-primary)]'
                              }`}
                            >
                              {track.title}
                            </span>
                            <span className="flex flex-wrap items-center gap-x-3 text-[11px] text-[var(--text-muted)] tabular-nums shrink-0">
                              <span className="truncate max-w-[140px]">{artistLabel}</span>
                              {prefs.showColumns.folder && (
                                <span className="hidden sm:inline">{track.folder}</span>
                              )}
                              {prefs.showColumns.duration && (
                                <span>{formatDuration(track.durationSec)}</span>
                              )}
                              {prefs.showColumns.size && (
                                <span className="w-14 text-right hidden md:inline">{track.size}</span>
                              )}
                            </span>
                          </button>

                          <button
                            type="button"
                            onClick={() => toggleFavorite(track.id)}
                            className={`text-xs px-1 cursor-pointer shrink-0 ${
                              isFav
                                ? 'text-[var(--accent)]'
                                : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                            }`}
                            aria-label={lang === 'ru' ? 'В избранное' : 'Favorite'}
                          >
                            {isFav ? '★' : '☆'}
                          </button>
                        </div>
                      );
                    }}
                    </Chunked>
                  </div>
                ))}
            </div>
          );
        })}
      </div>
    );
  };

  // Optional "Continue watching / listening" strip
  const continueVideos = videos.filter((v) => {
    const pos = v.id === activeVideoId ? videoPosSec : videoPositions[v.id] ?? v.progressSec;
    return pos > 15 && pos < v.durationSec - 10;
  });

  // Галерея: папки плитками с обложкой и числом снимков.
  const renderGalleryFolders = () => {
    const countLabel = (n: number) =>
      libTab === 'photos'
        ? lang === 'ru'
          ? `${n} фото`
          : `${n} ${n === 1 ? 'photo' : 'photos'}`
        : lang === 'ru'
          ? `${n} видео`
          : `${n} ${n === 1 ? 'video' : 'videos'}`;
    return (
      <div data-testid="gallery-folders" className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-3">
        {galleryFolders.map((tile) => (
          <button
            key={tile.key || NO_FOLDER_KEY}
            type="button"
            data-testid="gallery-folder-tile"
            onClick={() => {
              setGalleryView('folders');
              setSelectedFolderTree(tile.key || NO_FOLDER_KEY);
            }}
            title={tile.key || tile.label}
            className="group relative aspect-square rounded-xl overflow-hidden bg-[var(--bg-elevated)] border border-[var(--border-hairline)] hover:border-[var(--border-strong)] text-left cursor-pointer"
          >
            {tile.cover ? (
              <img
                src={tile.cover}
                alt=""
                loading="lazy"
                decoding="async"
                referrerPolicy="no-referrer"
                className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
              />
            ) : tile.videoUrl ? (
              <VideoThumb id={tile.videoId || ''} src={tile.videoUrl} />
            ) : (
              <div className="w-full h-full flex items-center justify-center text-[var(--text-muted)]">
                <Icon name="folder" size={28} />
              </div>
            )}
            <div className="absolute inset-x-0 bottom-0 p-2.5 pt-8 bg-gradient-to-t from-black/85 via-black/45 to-transparent text-white pointer-events-none">
              {fileNames && <div className="text-xs font-semibold truncate">{tile.label}</div>}
              {fullPaths && tile.path && (
                <div data-testid="gallery-tile-path" className="text-[10px] leading-tight text-white/90 break-all line-clamp-4">
                  {tile.path}
                </div>
              )}
              <div className="text-[11px] text-white/80 tabular-nums">{countLabel(tile.count)}</div>
            </div>
          </button>
        ))}
      </div>
    );
  };

  const renderBlock = (blockId: 'continue' | 'favorites' | 'library') => {
    if (prefs.hiddenBlocks.includes(blockId)) return null;

    if (blockId === 'continue') {
      if (libTab !== 'video' || continueVideos.length === 0) return null;
      return (
        <section key="continue" className="space-y-2">
          <div className="flex items-center justify-between px-1">
            <h2 className="text-xs font-semibold text-[var(--text-secondary)]">
              {lang === 'ru' ? 'Продолжить просмотр' : 'Continue watching'}
            </h2>
          </div>
          <div className="flex gap-3 overflow-x-auto no-scrollbar pb-1">
            {continueVideos.map((v) => {
              const pos = v.id === activeVideoId ? videoPosSec : videoPositions[v.id] ?? v.progressSec;
              const pct = Math.min(100, (pos / Math.max(1, v.durationSec)) * 100);
              return (
                <button
                  key={v.id}
                  type="button"
                  onClick={() => onOpenVideo(v.id)}
                  className="ms-card ms-interactive-card p-2 flex items-center gap-3 w-[280px] sm:w-[320px] shrink-0 text-left hover:border-[var(--border-strong)] transition-colors cursor-pointer"
                >
                  <div className="relative w-24 aspect-[16/9] rounded-lg overflow-hidden bg-black shrink-0">
                    {(v.poster && !badPosters[v.id]) || !v.videoUrl ? (
                      <img src={v.poster} alt={v.title} loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => markBadPoster(v.id)} className="w-full h-full object-cover" />
                    ) : (
                      <VideoThumb id={v.id} src={v.videoUrl} />
                    )}
                    <div className="absolute bottom-0 inset-x-0 h-[3px] bg-white/25">
                      <div className="h-full bg-[var(--accent)]" style={{ width: `${pct}%` }} />
                    </div>
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-snug">
                      {v.title}
                    </div>
                    <div className="mt-1 text-[11px] text-[var(--text-muted)] tabular-nums">
                      {formatDuration(pos)} / {formatDuration(v.durationSec)}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        </section>
      );
    }

    if (blockId === 'favorites') {
      const favCount =
        libTab === 'photos'
          ? photos.filter((p) => favoriteIds.includes(p.id)).length
          : libTab === 'video'
            ? videos.filter((v) => favoriteIds.includes(v.id)).length
            : tracks.filter((t) => favoriteIds.includes(t.id)).length;
      if (favCount === 0) return null;
      return (
        <section key="favorites" className="ms-card px-4 py-2.5 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
            <Icon name="star" size={14} className="text-[var(--accent)]" />
            <span>
              {lang === 'ru'
                ? `Избранное в этом разделе: ${favCount}`
                : `Favorites in this tab: ${favCount}`}
            </span>
          </div>
          <button
            type="button"
            onClick={() => toggleBlockHidden('favorites')}
            className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            {lang === 'ru' ? 'Скрыть' : 'Hide'}
          </button>
        </section>
      );
    }

    // Main library block (with optional folder tree sidebar on desktop)
    const galleryFoldersOpen =
      gallery && libTab !== 'music' && galleryView === 'folders' && selectedFolderTree === '__all__';
    const content = demoError ? (
      <div className="ms-card p-8 text-center space-y-3">
        <div className="w-11 h-11 mx-auto rounded-xl bg-[var(--status-warn-soft)] text-[var(--status-warn)] flex items-center justify-center">
          <Icon name="alert" size={20} />
        </div>
        <div className="space-y-1">
          <h3 className="text-sm font-semibold text-[var(--text-primary)]">
            {lang === 'ru' ? 'Не получилось прочитать папку' : 'Could not read the folder'}
          </h3>
          <p className="text-xs text-[var(--text-secondary)]">
            {lang === 'ru'
              ? 'Проверьте, что папка доступна, и попробуйте ещё раз.'
              : 'Check that the folder is available and try again.'}
            {showTechDetails ? ` (${demoError})` : ''}
          </p>
        </div>
        <button
          type="button"
          onClick={triggerScan}
          className="ms-btn-primary text-xs"
        >
          {lang === 'ru' ? 'Повторить' : 'Retry'}
        </button>
      </div>
    ) : libTab === 'photos' ? (
      filteredPhotos.length === 0
        ? renderEmptyState(
            lang === 'ru' ? 'Фото не найдены' : 'No photos found',
            lang === 'ru'
              ? 'Добавьте снимки с этого компьютера или сбросьте фильтр поиска.'
              : 'Add photos from your PC or clear the search filter.'
          )
        : galleryFoldersOpen
          ? renderGalleryFolders()
          : renderPhotoCollection(filteredPhotos)
    ) : libTab === 'video' ? (
      filteredVideos.length === 0
        ? renderEmptyState(
            lang === 'ru' ? 'Видео не найдены' : 'No videos found',
            lang === 'ru'
              ? 'Добавьте видеофайлы с компьютера — они откроются в едином плеере с поддержкой PiP.'
              : 'Add local video files — they play in the unified root player with PiP support.'
          )
        : galleryFoldersOpen
          ? renderGalleryFolders()
          : renderVideoCollection(filteredVideos)
    ) : filteredTracks.length === 0 ? (
      renderEmptyState(
        lang === 'ru' ? 'Треки не найдены' : 'No tracks found',
        lang === 'ru'
          ? 'Добавьте аудиофайлы (MP3, FLAC, WAV, Opus) с компьютера — музыка продолжит играть на всех страницах.'
          : 'Add audio files (MP3, FLAC, WAV, Opus) — music keeps playing across all pages.'
      )
    ) : (
      renderMusicCollection(filteredTracks)
    );

    if (currentGroup === 'tree') {
      const totalCount =
        libTab === 'photos'
          ? photos.length
          : libTab === 'video'
            ? videos.length
            : tracks.length;
      return (
        <div key="library" className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
          <div className="lg:col-span-3">
            <FolderTreePanel
              lang={lang}
              paths={treePaths}
              selectedPath={selectedFolderTree}
              onSelectPath={setSelectedFolderTree}
              totalCount={totalCount}
              title={lang === 'ru' ? 'Дерево папок' : 'Folder tree'}
              onFolderContext={
                childProfile
                  ? undefined
                  : (info) => openFolderMenu(info.x, info.y, info.path, info.name)
              }
            />
          </div>
          <div className="lg:col-span-9 min-w-0">{content}</div>
        </div>
      );
    }

    return (
      <div key="library" className="min-w-0">
        {content}
      </div>
    );
  };

  return (
    <div
      className={`space-y-4 ${hasBottomMiniPlayer ? 'pb-24' : ''}`}
      onClick={() => {
        if (contextMenuItem) setContextMenuItem(null);
        if (folderMenu) setFolderMenu(null);
      }}
    >
      {askSounds && (
        <ChatConfirmDialog
          title={lang === 'ru' ? 'Показать звуки?' : 'Show sounds?'}
          text={
            lang === 'ru'
              ? `Мелких звуковых файлов: ${soundsCount}. Если их тысячи, программа может работать с задержками.`
              : `Small sound files: ${soundsCount}. With thousands of them the app may lag.`
          }
          choices={[
            {
              id: 'show-sounds',
              label: lang === 'ru' ? 'Показать' : 'Show',
              onSelect: () => {
                setAskSounds(false);
                onToggleSounds(true);
              },
            },
          ]}
          cancelLabel={lang === 'ru' ? 'Отмена' : 'Cancel'}
          onCancel={() => setAskSounds(false)}
          testId="show-sounds-dialog"
        />
      )}
      {!childProfile && <PhoneAccessNotice lang={lang} onScan={triggerScan} />}

      {gallery && (
        <div className="flex flex-wrap items-center gap-2" data-testid="gallery-bar">
          <div
            role="group"
            aria-label={lang === 'ru' ? 'Вид галереи' : 'Gallery view'}
            className="inline-flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)] shrink-0"
          >
            <button
              type="button"
              data-testid="gallery-mode-all"
              aria-pressed={galleryView === 'all'}
              onClick={() => {
                setGalleryView('all');
                setSelectedFolderTree('__all__');
              }}
              className={`px-2.5 py-1.5 rounded-md text-xs cursor-pointer transition-colors ${
                galleryView === 'all'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm font-medium'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
              }`}
            >
              {libTab === 'photos'
                ? lang === 'ru' ? 'Все фото' : 'All photos'
                : lang === 'ru' ? 'Все видео' : 'All videos'}
            </button>
            <button
              type="button"
              data-testid="gallery-mode-folders"
              aria-pressed={galleryView === 'folders'}
              onClick={() => {
                setGalleryView('folders');
                setSelectedFolderTree('__all__');
              }}
              className={`px-2.5 py-1.5 rounded-md text-xs cursor-pointer transition-colors ${
                galleryView === 'folders'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm font-medium'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
              }`}
            >
              {lang === 'ru' ? 'Папки' : 'Folders'}
            </button>
          </div>
          {galleryView === 'folders' && selectedFolderTree === '__all__' && (
            <label className="inline-flex items-center gap-1.5 text-xs text-[var(--text-secondary)] cursor-pointer shrink-0">
              <input
                type="checkbox"
                data-testid="gallery-nested"
                className="accent-[var(--accent)]"
                checked={nestedTiles}
                onChange={(e) => toggleNestedTiles(e.target.checked)}
              />
              {lang === 'ru' ? 'Вложенные папки отдельно' : 'Subfolders as own tiles'}
            </label>
          )}
          {selectedFolderTree !== '__all__' ? (
            <>
              <button
                type="button"
                data-testid="gallery-back"
                onClick={() => setSelectedFolderTree('__all__')}
                className="ms-btn-secondary text-xs shrink-0 inline-flex items-center gap-1"
              >
                <Icon name="chevron-left" size={14} />
                <span>{lang === 'ru' ? 'Назад' : 'Back'}</span>
              </button>
              <h1 className="text-sm font-semibold text-[var(--text-primary)] truncate grow min-w-0">
                {selectedFolderTree === NO_FOLDER_KEY
                  ? lang === 'ru' ? 'Без папки' : 'Unfiled'
                  : selectedFolderTree.split('/').filter(Boolean).pop()}
                <span className="ml-2 font-normal text-[var(--text-muted)] tabular-nums">
                  {libTab === 'photos' ? filteredPhotos.length : filteredVideos.length}
                </span>
              </h1>
              {fullPaths && selectedFolderTree !== NO_FOLDER_KEY && (
                <div data-testid="gallery-folder-path" className="order-last basis-full text-[11px] text-[var(--text-muted)] break-all">
                  {galleryFolders.find((t) => t.key === selectedFolderTree)?.path || selectedFolderTree}
                </div>
              )}
            </>
          ) : (
            <span
              data-testid="gallery-count"
              className="text-sm font-semibold text-[var(--text-muted)] tabular-nums grow"
            >
              {libTab === 'photos' ? filteredPhotos.length : filteredVideos.length}
            </span>
          )}
          {!(galleryView === 'folders' && selectedFolderTree === '__all__') && currentTotalVisibleIds.length > 0 && (
            <button
              type="button"
              data-testid="gallery-select-all"
              onClick={() => setSelectedIds(allSelected ? [] : currentTotalVisibleIds)}
              className="ms-btn-secondary text-xs shrink-0"
            >
              <Icon name="check-square" size={14} />
              <span>
                {allSelected ? (lang === 'ru' ? 'Снять' : 'Clear') : lang === 'ru' ? 'Выбрать все' : 'Select all'}
              </span>
            </button>
          )}
          {galleryView === 'folders' && (
            <label className="inline-flex items-center gap-1.5 text-xs text-[var(--text-secondary)] cursor-pointer shrink-0">
              <input
                type="checkbox"
                data-testid="gallery-full-path"
                className="accent-[var(--accent)]"
                checked={fullPaths}
                onChange={(e) => toggleFullPaths(e.target.checked)}
              />
              {lang === 'ru' ? 'Полный путь папки' : 'Full folder path'}
            </label>
          )}
          {libTab !== 'music' && (
            <label className="inline-flex items-center gap-1.5 text-xs text-[var(--text-secondary)] cursor-pointer shrink-0">
              <input
                type="checkbox"
                data-testid="gallery-names"
                className="accent-[var(--accent)]"
                checked={fileNames}
                onChange={(e) => toggleFileNames(e.target.checked)}
              />
              {lang === 'ru' ? 'Названия' : 'Names'}
            </label>
          )}
          <button type="button" data-testid="gallery-exit" onClick={onExitGallery} className="ms-btn-ghost text-xs shrink-0">
            {lang === 'ru' ? 'Вся программа' : 'Whole app'}
          </button>
        </div>
      )}

      {/* 1. Compact Unified Header */}
      <div style={gallery ? { display: 'none' } : undefined} className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {tr(lang, 'mediaTitle')}
          </h1>
          <p className="text-xs sm:text-sm text-[var(--text-secondary)] truncate">
            {tr(lang, 'mediaDesc')}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2 self-start shrink-0">
          {(activeTab === 'photos' || activeTab === 'video') && onEnterGallery && (
            <button
              type="button"
              data-testid="gallery-enter"
              onClick={() => onEnterGallery(activeTab)}
              className="ms-btn-secondary text-xs"
            >
              <Icon name={activeTab === 'photos' ? 'photo' : 'film'} size={14} />
              <span>{lang === 'ru' ? 'Галерея' : 'Gallery'}</span>
            </button>
          )}
          {activeTab === 'photos' && (
            <button
              type="button"
              onClick={() =>
                // Отмеченные фото, иначе то, что сейчас отобрано папкой или поиском.
                onOpenPhotoFrame(
                  selectedIds.length > 0
                    ? selectedIds
                    : filteredPhotos.length < photos.length
                      ? filteredPhotos.map((p) => p.id)
                      : [],
                )
              }
              className="ms-btn-secondary text-xs"
            >
              <Icon name="photo" size={14} />
              <span>{lang === 'ru' ? 'Фоторамка' : 'Photo frame'}</span>
            </button>
          )}
          {!childProfile && (
            <button
              type="button"
              onClick={triggerScan}
              disabled={scanningProgress !== null}
              className="ms-btn-secondary text-xs"
            >
              <Icon
                name="sync"
                size={14}
                className={scanningProgress !== null ? 'animate-spin' : ''}
              />
              <span className="hidden sm:inline">
                {scanningProgress !== null
                  ? `${scanningProgress}%`
                  : lang === 'ru'
                    ? 'Сканировать'
                    : 'Scan'}
              </span>
            </button>
          )}
          <button
            type="button"
            onClick={() => setShowLocalSettings((v) => !v)}
            className={`ms-btn-secondary p-2 ${
              showLocalSettings ? 'border-[var(--accent)] text-[var(--accent)]' : ''
            }`}
            title={tr(lang, 'mediaSettings')}
            aria-label={tr(lang, 'mediaSettings')}
          >
            <Icon name="sliders" size={15} />
          </button>
        </div>
      </div>

      {/* Inline Scanning Progress Strip (non-blocking) */}
      {scanningProgress !== null && (
        <div className="ms-card px-4 py-2.5 flex items-center gap-3">
          <Icon name="sync" size={14} className="animate-spin text-[var(--accent)] shrink-0" />
          <div className="flex-1 min-w-0 space-y-1">
            <div className="flex justify-between text-[11px] text-[var(--text-secondary)]">
              <span>
                {lang === 'ru'
                  ? 'Сканирование локальной медиатеки…'
                  : 'Scanning local media library…'}
              </span>
              <span className="tabular-nums font-medium">{scanningProgress}%</span>
            </div>
            <div className="h-1 w-full rounded-full bg-[var(--bg-subtle)] overflow-hidden">
              <div
                className="h-full bg-[var(--accent)] transition-[width] duration-200"
                style={{ width: `${scanningProgress}%` }}
              />
            </div>
          </div>
        </div>
      )}

      {/* Optional compact Media Settings drawer (EQ & device selection live in main Settings) */}
      {showLocalSettings && (
        <div className="ms-card p-4 grid grid-cols-1 md:grid-cols-2 gap-x-6 gap-y-4 items-start">
          <div className="space-y-3">
            <div className="space-y-1">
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
              className="ms-select text-xs w-full"
            >
              <option value="internal">{tr(lang, 'openInternal')}</option>
              <option value="external">{tr(lang, 'openExternal')}</option>
              <option value="ask">{tr(lang, 'openAsk')}</option>
            </select>
            </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={onOpenAudioSettings}
              className="ms-btn-secondary text-xs flex-1"
            >
              <Icon name="sliders" size={14} />
              <span>
                {lang === 'ru' ? `Эквалайзер · ${eqPreset}` : `EQ · ${eqPreset}`}
                {bassBoost ? ' + Bass' : ''}
              </span>
            </button>
            <button
              type="button"
              data-testid="organizer-open"
              onClick={() => onOpenOrganizer('media')}
              className="ms-btn-secondary text-xs"
            >
              <Icon name="folder" size={14} />
              <span>{tr(lang, 'organizeBtn')}</span>
            </button>
            </div>
          </div>
          <NativeAudioSettings lang={lang} settings={settings} onUpdate={onUpdateMediaSettings} />
          {!childProfile && <ShortcutPrefs ru={lang === 'ru'} photos={photos} videos={videos} />}
          {!childProfile && (
            <div
              className="md:col-span-2 space-y-2 pt-3 border-t border-[var(--border-hairline)]"
              data-testid="excluded-folders"
            >
              <div className="text-xs font-medium text-[var(--text-secondary)]">
                {lang === 'ru' ? 'Исключённые папки' : 'Excluded folders'}
              </div>
              {excludedFolders.length === 0 ? (
                <p className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Пока нет. Папку можно убрать из медиатеки правой кнопкой (на телефоне — долгим нажатием) на папке.'
                    : 'None yet. Right-click a folder (long-press on a phone) to remove it from the library.'}
                </p>
              ) : (
                <ul className="space-y-1">
                  {excludedFolders.map((dir) => (
                    <li key={dir} className="flex items-center justify-between gap-2 text-[11px]">
                      <span className="font-mono truncate text-[var(--text-secondary)]" title={dir}>
                        {dir}
                      </span>
                      <button
                        type="button"
                        data-testid="restore-excluded-folder"
                        onClick={() => doRestoreFolder(dir)}
                        className="ms-btn-secondary text-[11px] py-1 px-2 shrink-0"
                      >
                        {lang === 'ru' ? 'Вернуть' : 'Restore'}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>
      )}

      {/* 2. Always-Pinned Top Tabs (never jump to bottom!) */}
      {!gallery && (
      <ScrollTabs lang={lang}>
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            data-active={activeTab === tab.id}
            onClick={() => onChangeTab(tab.id)}
            className={`px-3 sm:px-3.5 py-2 rounded-lg text-xs font-medium inline-flex items-center gap-1.5 sm:gap-2 transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              activeTab === tab.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            <Icon name={tab.icon} size={15} />
            <span>{tab.label}</span>
          </button>
        ))}
      </ScrollTabs>
      )}

      {!gallery && isLibraryTab && selectedFolderTree !== '__all__' && (
        <div className="flex">
          <button
            type="button"
            data-testid="folder-chip"
            onClick={() => setSelectedFolderTree('__all__')}
            title={selectedFolderTree}
            className="ms-btn-secondary text-xs max-w-full flex items-center gap-2"
          >
            <Icon name="folder" size={14} />
            <span className="truncate">{selectedFolderTree.split('/').pop()}</span>
            <span aria-hidden="true">✕</span>
            <span className="text-[var(--text-muted)]">{lang === 'ru' ? 'показать все' : 'show all'}</span>
          </button>
        </div>
      )}

      {/* 3. Single Unified Toolbar for Photos / Video / Music */}
      {isLibraryTab && (
        <div style={gallery ? { display: 'none' } : undefined} className="flex flex-wrap items-center gap-2 relative">
          {/* Single local search */}
          <div className="relative flex-1 min-w-[160px] max-w-xs">
            <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
              <Icon name="search" size={14} />
            </span>
            <input
              type="search"
              value={mediaQuery}
              onChange={(e) => setMediaQuery(e.target.value)}
              placeholder={
                libTab === 'photos'
                  ? lang === 'ru'
                    ? 'Поиск фото…'
                    : 'Search photos…'
                  : libTab === 'video'
                    ? lang === 'ru'
                      ? 'Поиск видео…'
                      : 'Search videos…'
                    : lang === 'ru'
                      ? 'Поиск треков…'
                      : 'Search tracks…'
              }
              className="ms-input pl-9 py-1.5 text-xs"
            />
          </div>

          {/* Grouping segmented icons (desktop) */}
          <div className="hidden md:flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]">
            {groupOptions.map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => updateLibPref('groupMode', opt.id)}
                title={opt.label}
                aria-label={opt.label}
                className={`px-2 py-1.5 rounded-md text-xs inline-flex items-center gap-1.5 cursor-pointer transition-colors ${
                  currentGroup === opt.id
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm font-medium'
                    : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                }`}
              >
                <Icon name={opt.icon} size={14} />
                <span className="hidden xl:inline">{opt.label}</span>
              </button>
            ))}
          </div>

          {/* View mode + S/M/L size (desktop) */}
          <div className="hidden sm:flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]">
            <button
              type="button"
              onClick={() => updateLibPref('viewMode', 'list')}
              title={lang === 'ru' ? 'Простой список' : 'Simple list'}
              aria-label={lang === 'ru' ? 'Простой список' : 'Simple list'}
              className={`p-1.5 rounded-md cursor-pointer ${
                currentView === 'list'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
              }`}
            >
              <Icon name="list" size={14} />
            </button>
            <button
              type="button"
              onClick={() => updateLibPref('viewMode', 'table')}
              title={lang === 'ru' ? 'Таблица' : 'Table'}
              aria-label={lang === 'ru' ? 'Таблица' : 'Table'}
              className={`p-1.5 rounded-md cursor-pointer ${
                currentView === 'table'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
              }`}
            >
              <Icon name="table" size={14} />
            </button>
            <button
              type="button"
              onClick={() => updateLibPref('viewMode', 'grid')}
              title={lang === 'ru' ? 'Сетка' : 'Grid'}
              aria-label={lang === 'ru' ? 'Сетка' : 'Grid'}
              className={`p-1.5 rounded-md cursor-pointer ${
                currentView === 'grid'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
              }`}
            >
              <Icon name="grid" size={14} />
            </button>
            {currentView === 'grid' && (
              <div className="flex items-center pl-1 border-l border-[var(--border-hairline)] ml-0.5">
                {(['sm', 'md', 'lg'] as const).map((sz) => (
                  <button
                    key={sz}
                    type="button"
                    onClick={() => updateLibPref('tileSize', sz)}
                    className={`px-1.5 py-1 rounded text-[10px] font-semibold uppercase cursor-pointer ${
                      currentSize === sz
                        ? 'text-[var(--accent)]'
                        : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    {sz === 'sm' ? 'S' : sz === 'md' ? 'M' : 'L'}
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Sort dropdown */}
          <div className="hidden sm:flex items-center gap-1">
            <select
              value={currentSort}
              onChange={(e) => updateLibPref('sortBy', e.target.value as MediaSortBy)}
              aria-label={lang === 'ru' ? 'Сортировка' : 'Sort by'}
              className="ms-select py-1.5 text-xs w-auto pr-7"
            >
              <option value="name">{lang === 'ru' ? 'По имени' : 'Name'}</option>
              <option value="date">{lang === 'ru' ? 'По дате' : 'Date'}</option>
              <option value="size">{lang === 'ru' ? 'По размеру' : 'Size'}</option>
              {libTab !== 'photos' && (
                <option value="duration">
                  {lang === 'ru' ? 'По длительности' : 'Duration'}
                </option>
              )}
            </select>
            <button
              type="button"
              onClick={() =>
                setPrefs((p) => ({ ...p, sortDir: p.sortDir === 'asc' ? 'desc' : 'asc' }))
              }
              className="ms-btn-secondary p-1.5"
              title={
                prefs.sortDir === 'asc'
                  ? lang === 'ru'
                    ? 'По возрастанию'
                    : 'Ascending'
                  : lang === 'ru'
                    ? 'По убыванию'
                    : 'Descending'
              }
              aria-label={lang === 'ru' ? 'Направление сортировки' : 'Sort direction'}
            >
              <Icon name={prefs.sortDir === 'asc' ? 'arrow-up' : 'arrow-down'} size={14} />
            </button>
          </div>

          {/* Select all toggle + ⋯ View Options / Customize Layout menu */}
          <div className="flex items-center gap-1.5 ml-auto">
            {currentTotalVisibleIds.length > 0 && (
              <button
                type="button"
                onClick={() =>
                  setSelectedIds(allSelected ? [] : currentTotalVisibleIds)
                }
                className="ms-btn-ghost text-xs py-1.5 px-2 hidden lg:inline-flex"
              >
                <Icon name="check-square" size={14} />
                <span>
                  {allSelected
                    ? lang === 'ru'
                      ? 'Снять'
                      : 'Clear'
                    : lang === 'ru'
                      ? 'Выбрать все'
                      : 'Select all'}
                </span>
              </button>
            )}

            <button
              type="button"
              onClick={() => setViewMenuOpen((v) => !v)}
              className={`ms-btn-secondary p-1.5 ${
                viewMenuOpen ? 'border-[var(--accent)] text-[var(--accent)]' : ''
              }`}
              aria-label={lang === 'ru' ? 'Настройки вида' : 'View options'}
              title={lang === 'ru' ? 'Вид, колонки и блоки' : 'View, columns & layout'}
            >
              <Icon name="more" size={16} />
            </button>
          </div>

          {/* View Options Popover (desktop) / Bottom Sheet (mobile) */}
          {viewMenuOpen && (
            <>
              <div
                className="fixed inset-0 z-40 bg-black/40 sm:bg-transparent"
                onClick={() => setViewMenuOpen(false)}
              />
              <div className="fixed inset-x-3 bottom-[calc(4rem+var(--safe-bottom))] sm:inset-x-auto sm:bottom-auto sm:absolute sm:right-0 sm:top-11 sm:w-72 max-h-[75dvh] overflow-y-auto ms-card p-4 shadow-2xl z-50 space-y-4">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-semibold text-[var(--text-primary)]">
                    {lang === 'ru' ? 'Вид и настройка экрана' : 'View & Layout'}
                  </span>
                  <button
                    type="button"
                    onClick={() => setViewMenuOpen(false)}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    <Icon name="x" size={14} />
                  </button>
                </div>

                {/* Mobile quick grouping + view mode */}
                <div className="sm:hidden space-y-2 pb-3 border-b border-[var(--border-hairline)]">
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Группировка' : 'Grouping'}
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {groupOptions.map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => updateLibPref('groupMode', opt.id)}
                        className={`px-2.5 py-1.5 rounded-lg text-xs inline-flex items-center gap-1 cursor-pointer ${
                          currentGroup === opt.id
                            ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                            : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                        }`}
                      >
                        <Icon name={opt.icon} size={13} />
                        <span>{opt.label}</span>
                      </button>
                    ))}
                  </div>
                  <div className="grid grid-cols-3 gap-1.5 pt-1">
                    <button
                      type="button"
                      onClick={() => updateLibPref('viewMode', 'list')}
                      className={`py-1.5 rounded-lg text-xs cursor-pointer ${
                        currentView === 'list'
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? 'Список' : 'List'}
                    </button>
                    <button
                      type="button"
                      onClick={() => updateLibPref('viewMode', 'table')}
                      className={`py-1.5 rounded-lg text-xs cursor-pointer ${
                        currentView === 'table'
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? 'Таблица' : 'Table'}
                    </button>
                    <button
                      type="button"
                      onClick={() => updateLibPref('viewMode', 'grid')}
                      className={`py-1.5 rounded-lg text-xs cursor-pointer ${
                        currentView === 'grid'
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-medium'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? 'Сетка' : 'Grid'}
                    </button>
                  </div>
                  {currentView === 'grid' && (
                    <div className="grid grid-cols-3 gap-1.5">
                      {(['sm', 'md', 'lg'] as const).map((sz) => (
                        <button
                          key={sz}
                          type="button"
                          onClick={() => updateLibPref('tileSize', sz)}
                          className={`py-1 rounded-lg text-xs font-medium cursor-pointer ${
                            currentSize === sz
                              ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                              : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                          }`}
                        >
                          {sz === 'sm' ? 'S' : sz === 'md' ? 'M' : 'L'}
                        </button>
                      ))}
                    </div>
                  )}
                  <select
                    value={currentSort}
                    onChange={(e) => updateLibPref('sortBy', e.target.value as MediaSortBy)}
                    className="ms-select text-xs"
                  >
                    <option value="name">{lang === 'ru' ? 'По имени' : 'Name'}</option>
                    <option value="date">{lang === 'ru' ? 'По дате' : 'Date'}</option>
                    <option value="size">{lang === 'ru' ? 'По размеру' : 'Size'}</option>
                    {libTab !== 'photos' && (
                      <option value="duration">
                        {lang === 'ru' ? 'По длительности' : 'Duration'}
                      </option>
                    )}
                  </select>
                </div>

                {libTab === 'music' && soundsCount > 0 && (
                  <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
                    <input
                      type="checkbox"
                      data-testid="show-sounds"
                      checked={showSounds}
                      onChange={(e) => (e.target.checked ? setAskSounds(true) : onToggleSounds(false))}
                      className="accent-[var(--accent)]"
                    />
                    <span>
                      {lang === 'ru'
                        ? `Показывать звуки (мелкие файлы): ${soundsCount}`
                        : `Show sounds (small files): ${soundsCount}`}
                    </span>
                  </label>
                )}

                {libTab === 'photos' && (
                  <label className="flex items-center gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
                    <input
                      type="checkbox"
                      checked={prefs.showDocScans}
                      onChange={(e) => setPrefs((p) => ({ ...p, showDocScans: e.target.checked }))}
                      className="accent-[var(--accent)]"
                    />
                    <span>{lang === 'ru' ? 'Показывать сканы документов среди фото' : 'Show document scans among photos'}</span>
                  </label>
                )}

                {/* Density */}
                <div className="space-y-1.5">
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Плотность списка' : 'List density'}
                  </div>
                  <div className="grid grid-cols-2 gap-1.5">
                    {(['comfortable', 'compact'] as const).map((d) => (
                      <button
                        key={d}
                        type="button"
                        onClick={() => setPrefs((p) => ({ ...p, density: d }))}
                        className={`py-1.5 rounded-lg text-xs cursor-pointer ${
                          prefs.density === d
                            ? 'bg-[var(--accent-soft)] text-[var(--accent)] font-medium'
                            : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                        }`}
                      >
                        {d === 'comfortable'
                          ? lang === 'ru'
                            ? 'Обычная'
                            : 'Normal'
                          : lang === 'ru'
                            ? 'Плотная'
                            : 'Compact'}
                      </button>
                    ))}
                  </div>
                </div>

                {/* Columns */}
                <div className="space-y-1.5">
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Колонки в списке' : 'Visible columns'}
                  </div>
                  <div className="grid grid-cols-2 gap-1.5 text-xs">
                    {(['folder', 'date', 'size', 'duration'] as const).map((col) => (
                      <label
                        key={col}
                        className="flex items-center gap-2 text-[var(--text-secondary)] cursor-pointer"
                      >
                        <input
                          type="checkbox"
                          checked={prefs.showColumns[col]}
                          onChange={(e) =>
                            setPrefs((p) => ({
                              ...p,
                              showColumns: { ...p.showColumns, [col]: e.target.checked },
                            }))
                          }
                          className="accent-[var(--accent)]"
                        />
                        <span>
                          {col === 'folder'
                            ? lang === 'ru'
                              ? 'Папка'
                              : 'Folder'
                            : col === 'date'
                              ? lang === 'ru'
                                ? 'Дата'
                                : 'Date'
                              : col === 'size'
                                ? lang === 'ru'
                                  ? 'Размер'
                                  : 'Size'
                                : lang === 'ru'
                                  ? 'Длит.'
                                  : 'Length'}
                        </span>
                      </label>
                    ))}
                  </div>
                </div>

                {/* Customize block order (drag on desktop, arrows/toggles on mobile) */}
                <div className="space-y-1.5 pt-2 border-t border-[var(--border-hairline)]">
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru'
                      ? 'Блоки страницы (можно скрыть и переставлять)'
                      : 'Page blocks (reorder or hide)'}
                  </div>
                  <div className="space-y-1">
                    {prefs.blockOrder.map((bId, idx) => {
                      const label =
                        bId === 'continue'
                          ? lang === 'ru'
                            ? 'Продолжить просмотр'
                            : 'Continue watching'
                          : bId === 'favorites'
                            ? lang === 'ru'
                              ? 'Избранное'
                              : 'Favorites'
                            : lang === 'ru'
                              ? 'Основной список'
                              : 'Library list';
                      const hidden = prefs.hiddenBlocks.includes(bId);
                      const pinned = bId === 'library';
                      return (
                        <div
                          key={bId}
                          draggable
                          onDragStart={() => setDragBlockId(bId)}
                          onDragOver={(e) => e.preventDefault()}
                          onDrop={() => {
                            if (!dragBlockId || dragBlockId === bId) return;
                            setPrefs((p) => {
                              const arr = [...p.blockOrder];
                              const from = arr.indexOf(dragBlockId);
                              const to = arr.indexOf(bId);
                              if (from < 0 || to < 0) return p;
                              arr.splice(from, 1);
                              arr.splice(to, 0, dragBlockId);
                              return { ...p, blockOrder: arr };
                            });
                            setDragBlockId(null);
                          }}
                          className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)] text-xs"
                        >
                          <span className="inline-flex items-center gap-1.5 min-w-0">
                            <Icon name="grip" size={13} className="text-[var(--text-muted)] hidden sm:inline cursor-grab" />
                            <span className={hidden ? 'line-through text-[var(--text-muted)]' : 'text-[var(--text-primary)]'}>
                              {label}
                            </span>
                          </span>
                          <span className="inline-flex items-center gap-1 shrink-0">
                            <button
                              type="button"
                              disabled={idx === 0}
                              onClick={() => moveBlock(bId, -1)}
                              className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-30 cursor-pointer"
                              aria-label="Move up"
                            >
                              <Icon name="arrow-up" size={12} />
                            </button>
                            <button
                              type="button"
                              disabled={idx === prefs.blockOrder.length - 1}
                              onClick={() => moveBlock(bId, 1)}
                              className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-30 cursor-pointer"
                              aria-label="Move down"
                            >
                              <Icon name="arrow-down" size={12} />
                            </button>
                            {!pinned && (
                              <button
                                type="button"
                                onClick={() => toggleBlockHidden(bId)}
                                className="text-[10px] text-[var(--accent)] px-1 cursor-pointer"
                              >
                                {hidden
                                  ? lang === 'ru'
                                    ? 'Показать'
                                    : 'Show'
                                  : lang === 'ru'
                                    ? 'Скрыть'
                                    : 'Hide'}
                              </button>
                            )}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                </div>

                <div className="flex items-center justify-between pt-2 border-t border-[var(--border-hairline)] text-[11px]">
                  <button
                    type="button"
                    onClick={() => {
                      setPrefs(DEFAULT_MEDIA_PREFS);
                      onNotify(lang === 'ru' ? 'Настройки вида сброшены' : 'Layout reset');
                    }}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                  >
                    {lang === 'ru' ? 'Сбросить вид' : 'Reset layout'}
                  </button>
                </div>
              </div>
            </>
          )}
        </div>
      )}

      {/* 4. Active Tab Content */}
      {activeTab === 'photos' && (
        <div className="space-y-4">
          {prefs.blockOrder.map((b) => renderBlock(b))}
        </div>
      )}

      {activeTab === 'video' && (
        <div className="space-y-4">
          {prefs.blockOrder.map((b) => renderBlock(b))}
        </div>
      )}

      {activeTab === 'music' && !activeTrack && (
        <div className={`space-y-4 ${hasBottomMiniPlayer ? 'pb-24' : ''}`}>{renderEmptyState(
          lang === 'ru' ? 'Треки не найдены' : 'No tracks found',
          lang === 'ru'
            ? 'Найдите аудиофайлы (MP3, FLAC, M4A, Ogg) на этом компьютере — музыка продолжит играть на всех страницах.'
            : 'Scan this computer for audio files (MP3, FLAC, M4A, Ogg) — music keeps playing across all pages.'
        )}</div>
      )}

      {activeTab === 'music' && activeTrack && (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
          {/* Left: Now Playing + Track Library */}
          <div className="xl:col-span-8 space-y-4 min-w-0">
            {/* Compact Now Playing card (never jumps above unrelated tabs!) */}
            <div className="ms-card p-4 sm:p-5 flex flex-col sm:flex-row items-center sm:items-center gap-4">
              {activeTrack.cover ? (
                <img
                  src={activeTrack.cover}
                  alt={activeTrack.title}
                  referrerPolicy="no-referrer"
                  className="w-24 h-24 sm:w-28 sm:h-28 rounded-2xl object-cover border border-[var(--border-hairline)] shrink-0"
                />
              ) : (
                <div className="w-24 h-24 sm:w-28 sm:h-28 rounded-2xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex items-center justify-center text-[var(--text-muted)] shrink-0">
                  <Icon name="music" size={32} />
                </div>
              )}

              <div className="flex-1 min-w-0 w-full space-y-2.5 text-center sm:text-left">
                <div className="min-w-0">
                  <div className="text-[11px] font-medium text-[var(--accent)] flex items-center justify-center sm:justify-start gap-1.5">
                    <span>
                      {isMusicPlaying
                        ? lang === 'ru'
                          ? 'Сейчас играет'
                          : 'Now playing'
                        : lang === 'ru'
                          ? 'На паузе'
                          : 'Paused'}
                    </span>
                    {showTechDetails && (
                      <span className="text-[var(--text-muted)] font-mono">
                        · {activeTrack.format}
                      </span>
                    )}
                    {activeTrack.isLocalFile && (
                      <span className="text-[var(--text-muted)]">
                        · {isPhone() ? (lang === 'ru' ? 'На телефоне' : 'On the phone') : lang === 'ru' ? 'Файл с ПК' : 'Local PC'}
                      </span>
                    )}
                  </div>
                  <h2 className="text-base sm:text-lg font-semibold text-[var(--text-primary)] truncate">
                    {activeTrack.title}
                  </h2>
                  <p className="text-xs text-[var(--text-secondary)] truncate">
                    {activeTrack.artist.trim() ||
                      (lang === 'ru' ? 'Без исполнителя' : 'Unknown artist')}{' '}
                    · {activeTrack.album.trim() || activeTrack.folder}
                  </p>
                </div>

                {/* Seek bar */}
                <div className="flex items-center gap-2.5 text-[11px] text-[var(--text-muted)] tabular-nums">
                  <span className="w-9 text-right">{formatDuration(musicProgressSec)}</span>
                  <input
                    type="range"
                    min={0}
                    max={Math.max(1, activeTrack.durationSec || 1)}
                    value={Math.min(
                      Math.max(1, activeTrack.durationSec || 1),
                      Math.floor(musicProgressSec)
                    )}
                    onChange={(e) => onSeekMusic(Number(e.target.value))}
                    className="ms-range flex-1"
                    aria-label={lang === 'ru' ? 'Перемотка трека' : 'Seek track'}
                  />
                  <span className="w-9">{formatDuration(activeTrack.durationSec)}</span>
                </div>

                {/* Controls */}
                <div className="flex flex-wrap items-center justify-center sm:justify-start gap-2">
                  <button
                    type="button"
                    onClick={onToggleShuffle}
                    className={`ms-btn-secondary p-2 ${
                      musicShuffle ? 'border-[var(--accent)] text-[var(--accent)]' : ''
                    }`}
                    aria-label={lang === 'ru' ? 'Случайный порядок' : 'Shuffle'}
                  >
                    <Icon name="shuffle" size={14} />
                  </button>
                  <button
                    type="button"
                    onClick={onPrevTrack}
                    className="ms-btn-secondary p-2"
                    aria-label={lang === 'ru' ? 'Предыдущий трек' : 'Previous'}
                  >
                    <Icon name="skip-prev" size={15} />
                  </button>
                  <button
                    type="button"
                    onClick={() => onToggleMusicPlay()}
                    className="ms-btn-primary px-4 py-2 text-xs"
                  >
                    <Icon name={isMusicPlaying ? 'pause' : 'play'} size={15} />
                    <span>
                      {isMusicPlaying
                        ? lang === 'ru'
                          ? 'Пауза'
                          : 'Pause'
                        : lang === 'ru'
                          ? 'Играть'
                          : 'Play'}
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={onNextTrack}
                    className="ms-btn-secondary p-2"
                    aria-label={lang === 'ru' ? 'Следующий трек' : 'Next'}
                  >
                    <Icon name="skip-next" size={15} />
                  </button>
                  <button
                    type="button"
                    onClick={onCycleRepeat}
                    className={`ms-btn-secondary p-2 ${
                      musicRepeat !== 'off' ? 'border-[var(--accent)] text-[var(--accent)]' : ''
                    }`}
                    aria-label={lang === 'ru' ? 'Повтор' : 'Repeat'}
                  >
                    <Icon name={musicRepeat === 'one' ? 'repeat-one' : 'repeat'} size={14} />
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
                            ? 'Таймер сна выключен'
                            : 'Sleep timer off'
                          : lang === 'ru'
                            ? `Музыка остановится через ${next} мин`
                            : `Sleep timer: ${next} min`
                      );
                    }}
                    className={`ms-btn-ghost text-xs py-1.5 px-2 ${
                      sleepTimerMin > 0 ? 'text-[var(--accent)]' : ''
                    }`}
                    title={lang === 'ru' ? 'Таймер сна' : 'Sleep timer'}
                  >
                    <Icon name="moon" size={14} />
                    {sleepTimerMin > 0 && <span className="tabular-nums">{sleepTimerMin}м</span>}
                  </button>

                  <button
                    type="button"
                    onClick={onOpenAudioSettings}
                    className="ms-btn-ghost text-xs py-1.5 px-2 sm:ml-auto"
                    title={tr(lang, 'eqSettingsBtn')}
                  >
                    <Icon name="sliders" size={14} />
                    <span className="hidden sm:inline">
                      {lang === 'ru' ? 'Эквалайзер' : 'EQ'}
                    </span>
                  </button>
                </div>
              </div>
            </div>

            {prefs.blockOrder.map((b) => renderBlock(b))}
          </div>

          {/* Right: Drag-and-Drop Queue */}
          <aside className="xl:col-span-4 ms-card p-4 space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Icon name="queue" size={15} className="text-[var(--accent)]" />
                <h3 className="text-sm font-semibold text-[var(--text-primary)]">
                  {tr(lang, 'queueTitle')}
                </h3>
              </div>
              <span className="text-xs text-[var(--text-muted)] tabular-nums">
                {orderedTracks.length}
              </span>
            </div>

            <div className="divide-y divide-[var(--border-hairline)]">
              <Chunked items={orderedTracks} className="divide-y divide-[var(--border-hairline)]">
                {(track, idx) => {
                const isCurrent = track.id === activeTrack.id;
                return (
                  <div
                    key={track.id}
                    draggable
                    onDragStart={() => setDragQueueIdx(idx)}
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={() => {
                      if (dragQueueIdx !== null && dragQueueIdx !== idx) {
                        onReorderQueue(dragQueueIdx, idx);
                      }
                      setDragQueueIdx(null);
                    }}
                    className={`py-2 px-1.5 rounded-lg flex items-center gap-2 transition-colors ${
                      isCurrent ? 'bg-[var(--bg-active)]' : 'hover:bg-[var(--bg-hover)]'
                    }`}
                  >
                    <span
                      className="text-[var(--text-muted)] cursor-grab hidden sm:inline shrink-0"
                      title={lang === 'ru' ? 'Перетащите для изменения порядка' : 'Drag to reorder'}
                    >
                      <Icon name="grip" size={14} />
                    </span>

                    <button
                      type="button"
                      onClick={() => onToggleMusicPlay(track.id)}
                      className="flex items-center gap-2.5 min-w-0 flex-1 text-left cursor-pointer"
                    >
                      {track.cover ? (
                        <img
                          src={track.cover}
                          alt={track.title}
                          referrerPolicy="no-referrer"
                          className="w-8 h-8 rounded-md object-cover shrink-0"
                        />
                      ) : (
                        <div className="w-8 h-8 rounded-md bg-[var(--bg-elevated)] flex items-center justify-center text-[var(--text-muted)] shrink-0">
                          <Icon name="music" size={14} />
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <div
                          className={`text-xs font-medium truncate ${
                            isCurrent ? 'text-[var(--accent)]' : 'text-[var(--text-primary)]'
                          }`}
                        >
                          {track.title}
                        </div>
                        <div className="text-[10px] text-[var(--text-muted)] truncate">
                          {track.artist.trim() || track.folder}
                        </div>
                      </div>
                    </button>

                    <div className="flex items-center gap-0.5 shrink-0">
                      <button
                        type="button"
                        disabled={idx === 0}
                        onClick={() => onReorderQueue(idx, idx - 1)}
                        className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-25 cursor-pointer"
                        aria-label="Move up"
                      >
                        <Icon name="arrow-up" size={12} />
                      </button>
                      <button
                        type="button"
                        disabled={idx === orderedTracks.length - 1}
                        onClick={() => onReorderQueue(idx, idx + 1)}
                        className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] disabled:opacity-25 cursor-pointer"
                        aria-label="Move down"
                      >
                        <Icon name="arrow-down" size={12} />
                      </button>
                      <span className="text-[10px] text-[var(--text-muted)] tabular-nums ml-1 w-8 text-right">
                        {formatDuration(track.durationSec)}
                      </span>
                    </div>
                  </div>
                );
              }}
              </Chunked>
            </div>
          </aside>
        </div>
      )}

      {/* TAB 4: EXTERNAL STREAMS */}
      {activeTab === 'streams' && (
        <div className="space-y-4">
          <form onSubmit={handleAddStreamSubmit} className="ms-card p-4 sm:p-5 space-y-3">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'addStream')}
            </div>
            <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
              <input
                type="text"
                value={streamTitle}
                onChange={(e) => setStreamTitle(e.target.value)}
                placeholder={lang === 'ru' ? 'Название потока' : 'Stream title'}
                className="ms-input md:col-span-4 text-xs"
              />
              <input
                type="url"
                value={streamUrl}
                onChange={(e) => setStreamUrl(e.target.value)}
                placeholder="https://example.local/stream/video.m3u8"
                className="ms-input md:col-span-6 text-xs"
              />
              <button type="submit" className="ms-btn-primary md:col-span-2 text-xs">
                <Icon name="plus" size={15} />
                <span>{lang === 'ru' ? 'Добавить' : 'Add'}</span>
              </button>
            </div>
          </form>

          <div className="ms-card divide-y divide-[var(--border-hairline)]">
            {streams.map((st) => (
              <div
                key={st.id}
                className="p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
              >
                <div className="min-w-0">
                  <div className="text-sm font-semibold text-[var(--text-primary)] truncate">
                    {st.title}
                  </div>
                  <div className="text-xs text-[var(--text-muted)] font-mono truncate">
                    {st.url} · {st.format}
                  </div>
                </div>
                <div className="flex items-center gap-2 self-start sm:self-auto">
                  <button
                    type="button"
                    onClick={() => window.open(st.url, '_blank', 'noopener,noreferrer')}
                    className="ms-btn-secondary text-xs"
                  >
                    <Icon name="play" size={14} />
                    <span>{tr(lang, 'stream')}</span>
                  </button>
                  {role.restrictions.allowFileDelete && <button
                    type="button"
                    onClick={() => onDeleteStream(st.id)}
                    className="ms-btn-ghost p-2"
                    aria-label={lang === 'ru' ? 'Удалить поток' : 'Delete stream'}
                  >
                    <Icon name="trash" size={14} />
                  </button>}
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* TAB 5: CODEC PLUGINS */}
      {activeTab === 'plugins' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
          {plugins.map((pl) => (
            <div
              key={pl.id}
              className="p-4 sm:p-5 flex flex-col md:flex-row md:items-center justify-between gap-4"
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

              {!childProfile && <button
                type="button"
                onClick={() => onTogglePlugin(pl.id)}
                className={
                  pl.status === 'installed'
                    ? 'ms-btn-secondary text-xs self-start md:self-auto'
                    : 'ms-btn-primary text-xs self-start md:self-auto'
                }
              >
                <Icon name={pl.status === 'installed' ? 'trash' : 'download'} size={14} />
                <span>
                  {pl.status === 'installed' ? tr(lang, 'remove') : tr(lang, 'install')}
                </span>
              </button>}
            </div>
          ))}
        </div>
      )}

      {/* Floating Bulk Action Bar (NEVER shifts the list!) */}
      {isLibraryTab && selectedIds.length > 0 && (
        <div
          role="region"
          aria-label={lang === 'ru' ? 'Массовые действия' : 'Bulk actions'}
          className={`fixed inset-x-3 lg:left-[17rem] lg:right-5 z-30 ms-card px-4 py-2.5 shadow-2xl border-[var(--accent)]/50 flex flex-wrap items-center justify-between gap-2.5 ${
            hasBottomMiniPlayer
              ? 'bottom-[calc(9.5rem+var(--safe-bottom))] lg:bottom-[calc(5.75rem+var(--safe-bottom)+var(--dock-space))]'
              : 'bottom-[calc(4.25rem+var(--safe-bottom))] lg:bottom-[calc(1rem+var(--safe-bottom)+var(--dock-space))]'
          }`}
        >
          <span className="text-xs font-semibold text-[var(--text-primary)] tabular-nums">
            {lang === 'ru'
              ? `Выбрано: ${selectedIds.length}`
              : `Selected: ${selectedIds.length}`}
          </span>

          <div className="flex flex-wrap items-center gap-1.5">
            {libTab === 'photos' &&
              (() => {
                const chosen = photos.filter((p) => selectedIds.includes(p.id));
                const allDocs = chosen.length > 0 && chosen.every((p) => p.isDocument);
                return (
                  <button
                    type="button"
                    onClick={() => {
                      onMarkDocuments(selectedIds, !allDocs);
                      setSelectedIds([]);
                    }}
                    className="ms-btn-secondary text-xs py-1.5 px-2.5"
                    data-testid="photos-to-documents"
                  >
                    <Icon name="files" size={13} />
                    <span>
                      {allDocs
                        ? lang === 'ru'
                          ? 'Не документ'
                          : 'Not a document'
                        : lang === 'ru'
                          ? 'В документы'
                          : 'To documents'}
                    </span>
                  </button>
                );
              })()}
            <button
              type="button"
              onClick={() => onShare(libTab, selectedIds)}
              className="ms-btn-secondary text-xs py-1.5 px-2.5"
            >
              <Icon name="share" size={13} />
              <span>{lang === 'ru' ? 'Поделиться' : 'Share'}</span>
            </button>
            <button
              type="button"
              data-testid="bulk-download"
              onClick={() => {
                const chosen = new Set(selectedIds);
                downloadFiles(
                  libTab === 'photos'
                    ? photos.filter((p) => chosen.has(p.id)).map((p) => ({ url: p.src, name: p.title }))
                    : libTab === 'video'
                      ? videos.filter((v) => chosen.has(v.id)).map((v) => ({ url: v.videoUrl, name: v.title }))
                      : tracks.filter((t) => chosen.has(t.id)).map((t) => ({ url: t.audioUrl || '', name: t.title })),
                );
              }}
              className="ms-btn-secondary text-xs py-1.5 px-2.5"
            >
              <Icon name="download" size={13} />
              <span>{lang === 'ru' ? 'Скачать' : 'Download'}</span>
            </button>
            {/* В корзину узел перемещает файлы только для взрослого. */}
            {mayTrash && <button
              type="button"
              data-testid="bulk-trash"
              onClick={() => askTrash(selectedIds)}
              className="px-2.5 py-1.5 rounded-lg bg-[var(--status-danger-soft)] text-[var(--status-danger)] text-xs font-semibold inline-flex items-center gap-1.5 cursor-pointer"
            >
              <Icon name="trash" size={13} />
              <span>{lang === 'ru' ? 'Удалить' : 'Delete'}</span>
            </button>}
            <button
              type="button"
              onClick={() => setSelectedIds([])}
              className="ms-btn-ghost p-1.5"
              aria-label={lang === 'ru' ? 'Снять выбор' : 'Clear selection'}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        </div>
      )}

      {/* Trash Confirmation Dialog (preserves safety-first rule!) */}
      {confirmTrashOpen && (
        <TrashConfirmDialog
          lang={lang}
          count={selectedIds.length}
          days={settings.quarantineDays}
          onCancel={() => setConfirmTrashOpen(false)}
          onConfirm={handleConfirmTrash}
        />
      )}

      {/* Папка в медиатеке: правая кнопка (на телефоне — долгое нажатие) */}
      {folderMenu && !childProfile && (
        <div
          style={{
            top: Math.max(12, Math.min(folderMenu.y, window.innerHeight - 190)),
            left: Math.max(12, Math.min(folderMenu.x, window.innerWidth - 260)),
          }}
          className="fixed z-50 w-64 ms-card p-1.5 shadow-2xl space-y-0.5"
          data-testid="folder-context-menu"
        >
          <div className="px-2.5 py-1.5 text-[11px] text-[var(--text-muted)] truncate border-b border-[var(--border-hairline)]">
            {folderMenu.label}
          </div>
          <div className="px-2.5 py-1 text-[10px] font-mono text-[var(--text-muted)] truncate">
            {folderMenu.path}
          </div>
          <button
            type="button"
            data-testid="folder-exclude"
            onClick={() => {
              const folder = folderMenu.path;
              setFolderMenu(null);
              setExcludeAsk(folder);
            }}
            className="w-full text-left px-2.5 py-2 rounded-md text-xs text-[var(--text-primary)] hover:bg-[var(--bg-hover)] flex items-center gap-2 cursor-pointer"
          >
            <Icon name="trash" size={14} />
            <span>{lang === 'ru' ? 'Убрать из медиатеки' : 'Remove from library'}</span>
          </button>
        </div>
      )}

      {excludeAsk && (
        <ChatConfirmDialog
          title={lang === 'ru' ? 'Убрать папку из медиатеки?' : 'Remove this folder from the library?'}
          text={
            (lang === 'ru' ? 'Папка: ' : 'Folder: ') +
            excludeAsk +
            '. ' +
            (lang === 'ru'
              ? 'Файлы на диске останутся. Программа перестанет их показывать.'
              : 'Files stay on disk. The app will stop showing them.')
          }
          choices={[
            {
              id: 'exclude-folder',
              label: lang === 'ru' ? 'Убрать из медиатеки' : 'Remove from library',
              danger: true,
              onSelect: () => doExcludeFolder(excludeAsk),
            },
          ]}
          cancelLabel={lang === 'ru' ? 'Отмена' : 'Cancel'}
          onCancel={() => setExcludeAsk(null)}
          testId="folder-exclude-dialog"
        />
      )}

      {restoreAsk && (
        <ChatConfirmDialog
          title={lang === 'ru' ? 'Папка возвращена' : 'Folder restored'}
          text={
            lang === 'ru'
              ? 'Найти файлы этой папки сейчас?'
              : 'Search for the files of this folder now?'
          }
          choices={[
            {
              id: 'rescan-now',
              label: lang === 'ru' ? 'Найти' : 'Scan now',
              onSelect: () => {
                setRestoreAsk(null);
                triggerScan();
              },
            },
          ]}
          cancelLabel={lang === 'ru' ? 'Позже' : 'Later'}
          onCancel={() => setRestoreAsk(null)}
          testId="folder-restored-dialog"
        />
      )}

      {/* Custom Right-Click Context Menu */}
      {contextMenuItem && (
        <div
          style={{
            top: Math.max(12, Math.min(contextMenuItem.y, window.innerHeight - 230)),
            left: Math.max(12, Math.min(contextMenuItem.x, window.innerWidth - 240)),
          }}
          className="fixed z-50 w-56 ms-card p-1.5 shadow-2xl space-y-0.5"
        >
          <div className="px-2.5 py-1.5 text-[11px] text-[var(--text-muted)] truncate border-b border-[var(--border-hairline)]">
            {contextMenuItem.title}
          </div>
          {contextMenuItem.fullPath && (
            <div className="px-2.5 py-1 text-[10px] font-mono text-[var(--text-muted)] truncate">
              {contextMenuItem.fullPath}
            </div>
          )}
          {[
            {
              icon: 'play' as const,
              label: lang === 'ru' ? 'Открыть / играть' : 'Open / play',
              action: () => {
                if (contextMenuItem.kind === 'video') onOpenVideo(contextMenuItem.id);
                else if (contextMenuItem.kind === 'music')
                  onToggleMusicPlay(contextMenuItem.id);
                else {
                  const idx = photos.findIndex((p) => p.id === contextMenuItem.id);
                  if (idx >= 0) openPhoto(contextMenuItem.id);
                }
              },
            },
            {
              icon: 'folder' as const,
              label: lang === 'ru' ? 'Показать в папке' : 'Reveal in folder',
              action: () =>
                revealLocalMedia(contextMenuItem.id).catch((err) =>
                  notifyError(err, 'generic')
                ),
            },
            {
              icon: 'share' as const,
              label: lang === 'ru' ? 'Поделиться' : 'Share',
              action: () => onShare(contextMenuItem.kind, [contextMenuItem.id]),
            },
            {
              icon: 'trash' as const,
              label: lang === 'ru' ? 'Убрать в корзину' : 'Move to trash',
              action: () => {
                askTrash([contextMenuItem.id]);
              },
            },
          ]
            .filter((item) => !(childProfile && item.icon === 'trash'))
            .filter((item) => !(item.icon === 'folder' && contextMenuItem.kind === 'photos' && !SHOW_PHOTO_REVEAL))
            .map((item) => (
            <button
              key={item.label}
              type="button"
              onClick={() => {
                item.action();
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
