/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import React, { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  AccessRequest,
  ActiveCallState,
  AppSettings,
  AudioDeviceOption,
  BackupSnapshot,
  CalendarEvent,
  ChatThread,
  CodecPlugin,
  ExternalStream,
  IncomingCallEvent,
  MediaResumePrompt,
  MusicRepeatMode,
  IncomingMessageAlert,
  LibraryEntry,
  MediaTab,
  MusicTrack,
  NetworkCondition,
  NetworkDevice,
  NoteItem,
  PhotoItem,
  PresenceMode,
  SectionId,
  SharedFileItem,
  TaskItem,
  UiShell,
  VideoItem,
} from './types';
import { THEMES, tr } from './i18n';
import {
  APP_VERSION,
  BUILD_TIME,
  DEFAULT_SETTINGS,
} from './data/seedData';
import { BrandMark, Icon, IconName } from './components/Icons';
import { OverviewSection } from './components/OverviewSection';
import { FirstRunScalePrompt } from './components/FontAndScaleControls';
import { hasChosenScaleOnFirstRun, markScaleChosenOnFirstRun, normalizeFontFamily, resolveUiScalePercent } from './data/fontCatalog';
import { LauncherHome, LauncherTile } from './components/LauncherHome';
import { SHELL_OPTIONS, ShellSwitcher } from './components/ShellSwitcher';
import { AirDock } from './components/AirDock';
import { ChatsSection } from './components/ChatsSection';
import { CallOverlay } from './components/CallOverlay';
import { MediaSection } from './components/MediaSection';
import { PhotoLightbox } from './components/PhotoLightbox';
import { PhotoFrame } from './components/PhotoFrame';
import { isPhone, prepareScan } from './lib/nativeAccess';
import { FilesSection } from './components/FilesSection';
import { ExplorerSection } from './components/ExplorerSection';
import { WorkspaceSection } from './components/WorkspaceSection';
import { NetworkSection } from './components/NetworkSection';
import { BackupsSection } from './components/BackupsSection';
import { CinemaSection } from './components/CinemaSection';
import { TvDock, TvProvider } from './components/cinema/tvPlayer';
import { TipsList } from './components/Tips';
import { SettingsSection } from './components/SettingsSection';
import { DevicesSection } from './components/DevicesSection';
import { AnalyticsNotice } from './components/AnalyticsPanel';
import { InstallNotice } from './components/InstallNotice';
import { useDeviceRole } from './lib/deviceRole';
import { SHOW_ACCESS_REQUESTS, SHOW_CALLS, SHOW_PHOTO_FAMILY_ACCESS, SHOW_PLUGINS } from './lib/hiddenFeatures';
import { BuildWarning } from './components/AppLogPanel';
import { DesktopHeaderActions } from './components/DesktopHeaderActions';
import { HelpSection } from './components/HelpSection';
import { CommandPalette, PaletteItem } from './components/CommandPalette';
import { SmartOrganizerModal } from './components/SmartOrganizerModal';
import { PresenceMenu } from './components/PresenceMenu';
import { IncomingEventOverlay } from './components/IncomingEventOverlay';
import { ScreenShareCenter } from './components/ScreenShare';
import { GlobalMiniPlayer } from './components/GlobalMiniPlayer';
import { VideoPipWindow } from './components/VideoPipWindow';
import { VideoModalPlayer } from './components/VideoModalPlayer';
import { TrashConfirmDialog } from './components/TrashConfirmDialog';
import { downloadFiles } from './lib/download';
import { MediaShareDialog } from './components/MediaShareDialog';
import { AMBIENT_THEMES, ambientConfig } from './components/ambient/meta';
import { HolidayHint } from './components/ambient/HolidayHint';
import { DecorLoadHint } from './components/ambient/DecorLoadHint';
import { mapLocalTrack, mapLocalVideo, mapFramePhotoItem } from './mediaMap';
import { ONLINE_WINDOW_MS, displayName, useFamily } from './lib/family';
import { notifyError, onToast, markNoticesSeen, clearNotices, refreshServerNotices, useNotices, ToastKind } from './lib/notify';
import { useDevicePresence } from './lib/presence';
import { useChatActions } from './lib/useChatActions';
import {
  DETECTED_TTL_MS,
  DetectedCondition,
  ManualCondition,
  detectedCondition,
  resolveCondition,
  subscribeDetectedCondition,
} from './lib/netcond';
import { isChatMuted, localizeChats } from './lib/chatLabels';
import {
  hydrate,
  saveNote as apiSaveNote,
  deleteNote as apiDeleteNote,
  takeOpenSection,
  saveTask as apiSaveTask,
  toggleTask as apiToggleTask,
  saveLibraryEntry as apiSaveLibrary,
  runSync as apiRunSync,
  createBackup as apiCreateBackup,
  exportBundle as apiExportBundle,
  fetchBackupSchedule as apiFetchBackupSchedule,
  saveBackupSchedule as apiSaveBackupSchedule,
  deleteFile as apiDeleteFile,
  setFileShare as apiSetFileShare,
  setFilePolicy as apiSetFilePolicy,
  boostFileSwarm as apiBoostFileSwarm,
  uploadFile as apiUploadFile,
  createEvent as apiCreateEvent,
  toggleEvent as apiToggleEvent,
  sendCallSignal as apiSendCallSignal,
  fetchSecurityStatus as apiSecurityStatus,
  fetchTransportSettings as apiTransportSettings,
  saveTransportSettings as apiSaveTransportSettings,
  fetchFramePhotos,
  markPhotoDocuments,
  fetchLocalMediaFull,
  scanLocalMedia,
  fetchAudioStatus,
  playNativeAudio,
  stopNativeAudio,
  setNativeAudioVolume,
  fetchLocalMediaScanStatus,
  trashLocalMedia,
  trashPhotos,
  saveMediaPosition,
  LocalMediaItem,
  LocalMediaScanStatus,
  photoRawUrl,
  fetchMediaSources,
  addMediaSource,
  deleteMediaSource,
  fetchPlugins,
  installPlugin,
  removePlugin,
  PluginCatalogItem,
  cleanupLocalMedia,
  nodeApi,
} from './api';
import { loadShortcutFolders } from './lib/shortcutFolders';
import { phoneTrashable, trashInfo, trashOnPhone } from './lib/phoneTrash';

// Декор и его панель загружаются, только когда включены. Не загрузились — приложение работает без них.
const AmbientDecorLayer = lazy(() =>
  import('./components/ambient/AmbientDecorLayer').catch(() => ({ default: (() => null) as never })),
);
const AmbientPanel = lazy(() =>
  import('./components/ambient/AmbientPanel').catch(() => ({ default: (() => null) as never })),
);

const SETTINGS_STORAGE_KEY = 'multistation_dpp_settings_v1';

function mapFramePhoto(p: any): PhotoItem {
  return mapFramePhotoItem(p, photoRawUrl);
}

const SHOW_SOUNDS_KEY = 'multistation_show_sounds_v1';
/** Звуковой файл меньше полумегабайта — это звук программы или игры, а не песня. */
const isSound = (i: LocalMediaItem) => i.kind === 'audio' && i.size < 500_000;

function mapStream(s: any): ExternalStream {
  return {
    id: s.source_id,
    title: s.title || s.url,
    url: s.url,
    format: (s.kind || 'stream').toString().toUpperCase(),
  };
}

function mapPlugin(p: PluginCatalogItem): CodecPlugin {
  const installed = p.status === 'installed';
  return {
    id: p.id,
    title: p.title,
    descriptionRu: p.description || '',
    descriptionEn: p.description || '',
    version: p.version || '—',
    formats: [...(p.exts || []), ...(p.codecs || [])].join(', ') || '—',
    size: p.size || '—',
    status: installed ? 'installed' : 'available',
    sha256: (p.installed && p.installed.sha256) || '',
  };
}

const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  Bass: [6, 5, 3, 1, 0, 0, 1, 2, 2, 1],
  Vocal: [-2, -1, 0, 2, 4, 4, 3, 1, 0, -1],
  Cinema: [4, 3, 1, 0, -1, 1, 2, 3, 4, 3],
};

function loadInitialSettings(): AppSettings {
  try {
    const raw = localStorage.getItem(SETTINGS_STORAGE_KEY);
    if (!raw) return DEFAULT_SETTINGS;
    return { ...DEFAULT_SETTINGS, ...JSON.parse(raw) };
  } catch {
    return DEFAULT_SETTINGS;
  }
}

/** Уже этой ширины (брейкпоинт lg) действует настройка оболочки «на телефоне». */
const PHONE_QUERY = '(max-width: 1023px)';

function useMediaQuery(query: string): boolean {
  const [matches, setMatches] = useState(() => window.matchMedia(query).matches);
  useEffect(() => {
    const q = window.matchMedia(query);
    const onChange = () => setMatches(q.matches);
    onChange();
    q.addEventListener('change', onChange);
    return () => q.removeEventListener('change', onChange);
  }, [query]);
  return matches;
}

/** Шаг истории браузера: по нему работают «Назад» в шапке, Alt+←, кнопка мыши и системная «Назад» Android. */
interface NavEntry {
  section: SectionId;
  mediaTab: MediaTab;
  depth: number;
}

/** Раздел, с которым запущена страница (значок или ярлык на телефоне): сразу нужный экран, без домашнего. */
function launchSection(): 'photos' | 'videos' | null {
  const open = new URLSearchParams(window.location.search).get('open');
  return open === 'photos' || open === 'videos' ? open : null;
}

export default function App() {
  const [settings, setSettings] = useState<AppSettings>(loadInitialSettings);
  // Выбранный раздел. 'home' (плитки) есть только у оболочки launcher, в классической это «Обзор».
  const [chosenSection, setSection] = useState<SectionId>(() => launchSection() ? 'media' : 'home');
  const phone = useMediaQuery(PHONE_QUERY);
  const shell: UiShell = phone && settings.mobileUiShell !== 'same' ? settings.mobileUiShell : settings.uiShell;
  const launcher = shell === 'launcher';
  const airy = shell === 'dock';
  // Без бокового меню («Воздушная» и плитки): меню выдвигается кнопкой и на широком экране.
  const sidebar = shell === 'classic';
  const [shellPickerOpen, setShellPickerOpen] = useState(false);
  const [dockMoreOpen, setDockMoreOpen] = useState(false);
  // «Ещё» есть только у видимого дока: после смены оболочки или сужения окна оно не должно ждать «Назад».
  useEffect(() => {
    if (!airy || phone) setDockMoreOpen(false);
  }, [airy, phone]);
  const section: SectionId = chosenSection === 'home' && !launcher ? 'overview' : chosenSection;
  const uiScale = resolveUiScalePercent(settings.uiScale, settings.scale);
  const narrowPhone = useMediaQuery('(max-width: 399px)');
  // Только значки: по выбору, на узком экране в «авто», и всегда при 150 % и крупнее (подписи не помещаются).
  const navIconsOnly = uiScale >= 150 || settings.mobileNavLabels === 'icons' || (settings.mobileNavLabels !== 'show' && narrowPhone);
  const simpleView =
    settings.simpleViewOverride === 'on' ? true : settings.simpleViewOverride === 'off' ? false : phone && uiScale >= 150;
  // Простой вид на телефоне: кнопки шапки собраны в «Ещё».
  const headerCompact = simpleView && phone;
  const [headerMoreOpen, setHeaderMoreOpen] = useState(false);
  useEffect(() => {
    if (!headerCompact) setHeaderMoreOpen(false);
  }, [headerCompact]);
  const [firstRunScaleOpen, setFirstRunScaleOpen] = useState(() => !hasChosenScaleOnFirstRun());
  const [depth, setDepth] = useState(0);
  const [hydrated, setHydrated] = useState(false);
  const [mediaTab, setMediaTab] = useState<MediaTab>(() => (launchSection() === 'photos' ? 'photos' : 'video'));
  // «Как галерея»: открыто ярлыком или значком «Фото»/«Видео» — только сетка, «Назад» закрывает программу.
  const [gallery, setGallery] = useState<'photos' | 'video' | null>(() => {
    const s = launchSection();
    return s === 'photos' ? 'photos' : s === 'videos' ? 'video' : null;
  });
  const [openFolder, setOpenFolder] = useState<{ tab: MediaTab; folder: string; nonce: number } | null>(() => {
    const s = launchSection();
    return s ? { tab: s === 'photos' ? 'photos' : 'video', folder: loadShortcutFolders()[s] || '', nonce: 1 } : null;
  });
  const openNonceRef = useRef(1);
  const galleryActive = !!gallery && chosenSection === 'media' && mediaTab === gallery;
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [notifOpen, setNotifOpen] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [toast, setToast] = useState<{ msg: string; kind: ToastKind } | null>(null);
  const { notices, unread: unreadNotices } = useNotices();

  // Domain state (rich working states out-of-the-box)
  // Состояние сети. Ручной выбор (симулятор в «Обзоре») и определённое узлом состояние (проверка сети) хранятся
  // раздельно. Свежее (не старше 5 минут) определённое узлом побеждает более ранний ручной выбор; более поздний
  // ручной выбор побеждает проверку; устаревшее определённое состояние не учитывается, остаётся ручной выбор.
  const [manualCondition, setManualCondition] = useState<ManualCondition>({ condition: 'normal', at: 0 });
  const [detected, setDetected] = useState<DetectedCondition | null>(() => detectedCondition());
  const [, bumpCondition] = useState(0);
  useEffect(() => subscribeDetectedCondition(setDetected), []);
  useEffect(() => {
    // Перерисовка в момент, когда определённое состояние устареет.
    if (!detected) return;
    const left = detected.at + DETECTED_TTL_MS - Date.now();
    if (left <= 0) return;
    const t = window.setTimeout(() => bumpCondition((n) => n + 1), left + 50);
    return () => window.clearTimeout(t);
  }, [detected]);
  const { condition: networkCondition, source: conditionSource } = resolveCondition(manualCondition, detected, Date.now());
  const chooseCondition = (condition: NetworkCondition) => setManualCondition({ condition, at: Date.now() });
  const [chats, setChats] = useState<ChatThread[]>([]);
  const [photos, setPhotos] = useState<PhotoItem[]>([]);
  const [videos, setVideos] = useState<VideoItem[]>([]);
  const [activeVideoId, setActiveVideoId] = useState<string>('');
  const [tracks, setTracks] = useState<MusicTrack[]>([]);
  const [queueOrder, setQueueOrder] = useState<string[]>([]);
  // Поиск по номеру — через таблицу: перебором на десятках тысяч песен интерфейс зависал на секунды.
  const trackById = useMemo(() => new Map(tracks.map((t) => [t.id, t])), [tracks]);
  const queueTracks = useMemo(
    () => queueOrder.map((id) => trackById.get(id)).filter(Boolean) as MusicTrack[],
    [queueOrder, trackById],
  );
  const [localMedia, setLocalMedia] = useState<LocalMediaItem[]>([]);
  const [scanStatus, setScanStatus] = useState<LocalMediaScanStatus | null>(null);
  const [shareFiles, setShareFiles] = useState<LocalMediaItem[] | null>(null);
  const [streams, setStreams] = useState<ExternalStream[]>([]);
  const [plugins, setPlugins] = useState<CodecPlugin[]>([]);
  const [files, setFiles] = useState<SharedFileItem[]>([]);
  const [accessRequests, setAccessRequests] = useState<AccessRequest[]>([]);
  const [notes, setNotes] = useState<NoteItem[]>([]);
  const [tasks, setTasks] = useState<TaskItem[]>([]);
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  const [library, setLibrary] = useState<LibraryEntry[]>([]);
  const [devices, setDevices] = useState<NetworkDevice[]>([]);
  const [enabledTransports, setEnabledTransports] = useState<string[]>([
    'lan',
    'ygg',
    'onion',
    'https',
    'bundle',
  ]);
  const [audioDevices, setAudioDevices] = useState<AudioDeviceOption[]>([]);

  // Реальные аудио/видео устройства из браузера; подписи появляются после первого доступа.
  useEffect(() => {
    const refresh = async () => {
      try {
        if (!navigator.mediaDevices?.enumerateDevices) return;
        const found = await navigator.mediaDevices.enumerateDevices();
        setAudioDevices(
          found
            .filter(
              (d) =>
                (d.kind === 'audiooutput' || d.kind === 'audioinput' || d.kind === 'videoinput') &&
                Boolean(d.label),
            )
            .map((d) => ({
              id: `os-${d.kind}-${d.deviceId}`,
              kind: d.kind as AudioDeviceOption['kind'],
              label: d.label,
              category:
                d.kind === 'videoinput'
                  ? 'camera'
                  : d.kind === 'audioinput'
                    ? 'mic'
                    : d.label.toLowerCase().includes('head')
                      ? 'headphones'
                      : 'speakers',
              connection: 'OS Hardware',
              isSystemDetected: true,
            })),
        );
      } catch {
        // список устройств недоступен до первого воспроизведения
      }
    };
    refresh();
    navigator.mediaDevices?.addEventListener?.('devicechange', refresh);
    return () => navigator.mediaDevices?.removeEventListener?.('devicechange', refresh);
  }, []);
  const [backups, setBackups] = useState<BackupSnapshot[]>([]);

  // Local Smart Organizer & Unified LAN Catalog / Duplicates
  const [organizerOpen, setOrganizerOpen] = useState(false);
  /** Вкладка, с которой открыть Настройки; после ухода из них сбрасывается. */
  const [settingsStartTab, setSettingsStartTab] = useState<'video' | 'about' | undefined>(undefined);
  const [settingsTabRequest, setSettingsTabRequest] = useState(0);
  useEffect(() => {
    if (section !== 'settings') setSettingsStartTab(undefined);
  }, [section]);
  const [organizerDomain, setOrganizerDomain] = useState<'media' | 'documents'>('media');

  // Presence / Activity Mode, Auto-Away, Media Interrupt & Incoming Alerts
  const [activeChatId, setActiveChatId] = useState<string>('');
  // Чат открыт из уведомления: на телефоне сразу показать переписку, а не список.
  const [openChatThread, setOpenChatThread] = useState(false);
  // Чат, переписка которого видна на экране (сообщает ChatsSection): только он отмечается прочитанным сам.
  const [threadOnScreenId, setThreadOnScreenId] = useState('');
  const [isAutoAway, setIsAutoAway] = useState<boolean>(false);
  const [incomingCall, setIncomingCall] = useState<IncomingCallEvent | null>(null);
  const [incomingAlert, setIncomingAlert] = useState<IncomingMessageAlert | null>(null);

  // Lightbox
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);
  // Порядок, в котором фото показаны в сетке (папка, поиск, сортировка): просмотр листает так же.
  const [lightboxIds, setLightboxIds] = useState<string[] | null>(null);

  // Persistent Music Player & Equalizer State
  const [currentTrackId, setCurrentTrackId] = useState<string>('');
  const [isMusicPlaying, setIsMusicPlaying] = useState<boolean>(false);
  const [musicProgressSec, setMusicProgressSec] = useState<number>(0);
  const [musicBarOpen, setMusicBarOpen] = useState<boolean>(false);
  const [musicShuffle, setMusicShuffle] = useState<boolean>(false);
  const [musicRepeat, setMusicRepeat] = useState<MusicRepeatMode>('all');
  const [musicMuted, setMusicMuted] = useState<boolean>(false);

  // Видео: окно поверх страницы, плавающее мини-окно и позиции просмотра.
  const [videoModalOpen, setVideoModalOpen] = useState<boolean>(false);
  const [videoPipOpen, setVideoPipOpen] = useState<boolean>(false);
  const [videoPlaying, setVideoPlaying] = useState<boolean>(false);
  const [videoMuted, setVideoMuted] = useState<boolean>(false);
  const [videoPositions, setVideoPositions] = useState<Record<string, number>>({});
  const [videoTrashAsk, setVideoTrashAsk] = useState<boolean>(false);
  // Мост корзины телефона не меняется во время работы программы: спрашиваем один раз.
  const videoPhoneBin = useMemo(() => trashInfo(), []);

  // Прерывание звонком или сообщением и предложение продолжить после него.
  const [interruptedReason, setInterruptedReason] = useState<'call' | 'message' | null>(null);
  const [resumePrompt, setResumePrompt] = useState<MediaResumePrompt | null>(null);
  const [eqBands, setEqBands] = useState<number[]>(EQ_PRESETS.Cinema);
  const [eqPreset, setEqPreset] = useState<string>('Cinema');
  const [bassBoost, setBassBoost] = useState<boolean>(true);
  const [normalizeAudio, setNormalizeAudio] = useState<boolean>(true);

  // WebRTC Call State
  const callPeerIdRef = useRef<string>('');
  const activeCallIdRef = useRef<string>('');
  const [callState, setCallState] = useState<ActiveCallState>({
    active: false,
    peerName: '',
    peerDevice: '',
    mode: 'video',
    status: 'connected',
    muted: false,
    camOff: false,
    screenSharing: false,
    durationSec: 0,
    transport: 'LAN WebRTC',
  });

  // Gentle Web Audio ambient feedback when music plays
  const audioElRef = useRef<HTMLAudioElement | null>(null);
  const loadedAudioSrcRef = useRef<string>('');
  const pendingSeekRef = useRef<number>(0);
  const lastInterruptedMediaRef = useRef<MediaResumePrompt | null>(null);
  const prevCallActiveRef = useRef<boolean>(false);

  const [myDeviceId, setMyDeviceId] = useState<string | null>(null);
  const [nodeName, setNodeName] = useState<string | null>(null);
  const [networkName, setNetworkName] = useState<string | null>(null);
  const [photoFrameOpen, setPhotoFrameOpen] = useState(false);
  const [photoFrameIds, setPhotoFrameIds] = useState<string[]>([]);

  // Гидрация реальных данных узла (при пустой базе остаются демо-данные).
  useEffect(() => {
    let cancelled = false;
    hydrate()
      .then((d) => {
        if (cancelled) return;
        setHydrated(true);
        setMyDeviceId(d.myDeviceId);
        setNodeName(d.nodeName);
        setNetworkName(d.networkName);
        if (d.demo) {
          // Демо-режим: пустые разделы остаются на встроенных примерах.
          if (d.devices.length) setDevices(d.devices);
          if (d.chats.length) {
            setChats(d.chats as ChatThread[]);
            setActiveChatId(d.chats[0].id);
          }
          if (d.notes.length) setNotes(d.notes);
          if (d.tasks.length) setTasks(d.tasks);
          if (d.library.length) setLibrary(d.library);
          if (d.files.length) setFiles(d.files);
          if (d.backups.length) setBackups(d.backups);
          if (d.events.length) setEvents(d.events);
        } else {
          // Рабочая версия: только реальные данные узла, без заглушек.
          setDevices(d.devices);
          setChats(d.chats as ChatThread[]);
          setActiveChatId(d.chats.length ? d.chats[0].id : '');
          setNotes(d.notes);
          setTasks(d.tasks);
          setLibrary(d.library);
          setFiles(d.files);
          setBackups(d.backups);
          setEvents(d.events);
          setPhotos([]);
          setStreams([]);
          setPlugins([]);
          setAccessRequests([]);
          // Первая страница появляется сразу, остальное дочитывается (только пока список пуст).
          fetchFramePhotos((part) => {
            if (!cancelled) setPhotos((prev) => (prev.length ? prev : part.map(mapFramePhoto)));
          })
            .then((items) => {
              if (cancelled) return;
              setPhotos((items && items.length ? items.map(mapFramePhoto) : []));
            })
            .catch(() => {});
          Promise.all([fetchMediaSources(), fetchPlugins()])
            .then(([sources, catalog]) => {
              if (cancelled) return;
              setStreams((sources || []).map(mapStream));
              setPlugins(
                (catalog || []).filter((p) => p.status !== 'planned').map(mapPlugin)
              );
            })
            .catch(() => {});
        }
        return apiTransportSettings().then((list) => {
          const on = list.filter((t: any) => t.enabled).map((t: any) => t.transport);
          if (on.length) setEnabledTransports(on);
          return apiSecurityStatus();
        });
      })
      .then((sec) => {
        if (cancelled || !sec) return;
        updateSettings({
          passwordEnabled: !!sec.password_enabled,
          twoFactorEnabled: !!sec.totp_enabled,
        });
      })
      .catch(() => {
        // API недоступен — работаем на демо-данных
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Чаты: загрузка, опрос и действия над сообщениями живут в useChatActions (запросы к узлу с откатом при ошибке).
  const chat = useChatActions({
    chats,
    setChats,
    activeChatId,
    setActiveChatId,
    myDeviceId,
    selfName: devices.find((d) => d.isCurrent)?.alias || nodeName || (settings.lang === 'ru' ? 'Я' : 'Me'),
    devices,
    section,
    threadOnScreenId,
    lang: settings.lang,
    notify: (msg, kind) => showToast(msg, kind),
    onNoteSaved: () => {
      hydrate()
        .then((d) => {
          if (d.notes.length) setNotes(d.notes);
        })
        .catch(() => {});
    },
  });

  // Подписи «Я» и «Чат» подставляются при показе, поэтому меняются сразу вместе с языком интерфейса.
  const viewChats = useMemo(() => localizeChats(chats, settings.lang), [chats, settings.lang]);

  // Другие устройства семьи и сколько из них недавно на связи (то же окно, что в карточках семьи).
  // Список опрашивается: загруженный один раз при запуске устаревал и показывал «нет связи».
  const family = useFamily(10000).state;
  const familyPeers = family.devices.filter((d) => !d.isMe && d.status === 'active');
  const peerStats = {
    recent: familyPeers.filter((d) => d.lastSyncAt && Date.now() - Date.parse(d.lastSyncAt) < ONLINE_WINDOW_MS).length,
    total: familyPeers.length,
  };
  const peerLink: 'ok' | 'stale' | 'no_peers' = peerStats.total === 0 ? 'no_peers' : peerStats.recent > 0 ? 'ok' : 'stale';

  const showToast = (msg: string, kind: ToastKind = 'success') => {
    setToast({ msg, kind });
  };

  // Тосты из компонентов и фоновых проверок (notifyError, «устройство вышло из сети») приходят через общий канал.
  const dndRef = useRef(false);
  useEffect(
    () =>
      onToast((msg, kind, opts) => {
        // В режиме «Не беспокоить» фоновые уведомления не всплывают: они ждут в колокольчике.
        if (opts?.quiet && dndRef.current) return;
        setToast({ msg, kind });
      }),
    [],
  );

  // Список уведомлений узла: раз в минуту и при возвращении на вкладку; при недоступном узле интервал растёт.
  useEffect(() => {
    let stop = false;
    let timer = 0;
    let delay = 60000;
    const tick = async () => {
      if (stop) return;
      if (document.visibilityState !== 'hidden') {
        const ok = await refreshServerNotices();
        delay = ok ? 60000 : Math.min(delay * 2, 10 * 60000);
      }
      if (!stop) timer = window.setTimeout(tick, delay);
    };
    void tick();
    return () => {
      stop = true;
      window.clearTimeout(timer);
    };
  }, []);

  // Спокойное уведомление, когда устройство семьи перестало отвечать или вернулось.
  useDevicePresence(settings.lang);

  // Мягкие тосты исчезают сами: чем важнее сообщение, тем дольше оно на экране.
  useEffect(() => {
    if (!toast) return;
    const ms = toast.kind === 'success' ? 3200 : toast.kind === 'info' ? 4500 : 6500;
    const t = window.setTimeout(() => setToast(null), ms);
    return () => window.clearTimeout(t);
  }, [toast]);

  // Apply theme, mode, font, size, line-height, and scale tokens to <html>
  useEffect(() => {
    const html = document.documentElement;
    const themeMeta = THEMES.find((t) => t.id === settings.theme) ?? THEMES[0];
    html.setAttribute('data-theme', settings.theme);
    html.setAttribute('data-mode', themeMeta.mode);
    // Полоса заголовка окна на компьютере повторяет тему (применится при следующем открытии окна).
    nodeApi('/api/app/window-theme', 'PUT', { dark: themeMeta.mode !== 'light' }).catch(() => {});
    html.setAttribute('data-font', normalizeFontFamily(settings.fontFamily));
    html.setAttribute('data-scale', settings.scale);
    html.setAttribute('data-ui-scale', String(uiScale));
    html.setAttribute('data-simple-view', String(simpleView));
    html.setAttribute('data-density', settings.uiDensity ?? 'normal');
    html.setAttribute('data-depth', settings.uiDepth ?? 'elevated');
    html.setAttribute('data-tone', settings.themeTone ?? 'balanced');
    // Прежний переключатель «Матовое стекло карточек» считается выбором «Матовое».
    const glassMode = settings.glassMode ?? (settings.cardBlur ? 'frosted' : 'solid');
    // С 150% стекло выключается само: важнее чёткий текст.
    html.setAttribute('data-glass', uiScale < 150 ? glassMode : 'solid');
    html.style.setProperty('--glass-strength', String(Math.min(100, Math.max(20, settings.glassIntensity ?? 65)) / 100));
    const decor = ambientConfig(settings);
    html.setAttribute('data-ambient-active', String(decor.style !== 'off'));
    if (decor.style !== 'off' && settings.accentFromDecor) html.setAttribute('data-decor-accent', decor.theme);
    else html.removeAttribute('data-decor-accent');
    html.style.setProperty('--app-font-size', `${settings.fontSize}px`);
    html.style.setProperty('--app-line-height', String(settings.lineHeight));
    html.lang = settings.lang;
    document.title = settings.lang === 'ru' ? 'MultiStation — Распределённая персональная платформа' : 'MultiStation — Distributed Personal Platform';
    try {
      localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore storage quota errors
    }
  }, [settings, uiScale, simpleView]);

  // Тень под шапкой появляется, когда страница прокручена.
  const [headerScrolled, setHeaderScrolled] = useState(false);
  useEffect(() => {
    const onScroll = () => setHeaderScrolled(window.scrollY > 10);
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  // Global Ctrl+K shortcut
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Очередь и выбор следующего/предыдущего трека.
  const currentTrack = tracks.find((t) => t.id === currentTrackId) ?? tracks[0];
  const activeVideo = videos.find((v) => v.id === activeVideoId) ?? videos[0];
  const activeVideoPosSec = videoPositions[activeVideo?.id ?? ''] ?? activeVideo?.progressSec ?? 0;

  const orderedIds = (): string[] => {
    const ordered = queueOrder.filter((id) => trackById.has(id));
    return ordered.length > 0 ? ordered : tracks.map((t) => t.id);
  };

  const getNextTrackId = (fromId: string): string => {
    const list = orderedIds();
    if (list.length <= 1) return fromId;
    if (musicShuffle) {
      const candidates = list.filter((id) => id !== fromId);
      return candidates[Math.floor(Math.random() * candidates.length)] ?? fromId;
    }
    const idx = list.indexOf(fromId);
    return idx < 0 ? list[0] : list[(idx + 1) % list.length];
  };

  const getPrevTrackId = (fromId: string): string => {
    const list = orderedIds();
    if (list.length <= 1) return fromId;
    const idx = list.indexOf(fromId);
    return idx < 0 ? list[0] : list[(idx - 1 + list.length) % list.length];
  };

  const handleReorderQueue = (fromIdx: number, toIdx: number) => {
    setQueueOrder((prev) => {
      const copy = [...prev];
      const [moved] = copy.splice(fromIdx, 1);
      if (moved === undefined) return prev;
      copy.splice(toIdx, 0, moved);
      return copy;
    });
  };

  // Выбрано устройство «напрямую»: файл из своей медиатеки играет узел, а не страница.
  const nativeTrackId = settings.nativeAudioDevice
    ? (/\/api\/media\/local\/([^/?]+)\/stream/.exec(currentTrack?.audioUrl ?? '')?.[1] ?? '')
    : '';
  const [nativeRestart, setNativeRestart] = useState(0);
  const nativeActiveRef = useRef(false);
  const nativeSeekRef = useRef(false);
  const nativeEndedRef = useRef<() => void>(() => {});
  const nativeVolume = musicMuted ? 0 : Math.round(Math.max(0, Math.min(100, settings.outputVolume)));

  // После перезагрузки страницы прежний звук узла никто не ведёт: останавливаем.
  useEffect(() => {
    if (settings.nativeAudioDevice) stopNativeAudio().catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!nativeTrackId || !isMusicPlaying) {
      if (nativeActiveRef.current) {
        nativeActiveRef.current = false;
        stopNativeAudio().catch(() => {});
      }
      return;
    }
    audioElRef.current?.pause();
    loadedAudioSrcRef.current = '';
    nativeActiveRef.current = true;
    let cancelled = false;
    const trackId = currentTrack?.id;
    const position = musicProgressSec;
    const run = async () => {
      try {
        const started = await playNativeAudio({
          media_id: nativeTrackId,
          device_id: settings.nativeAudioDevice === 'default' ? '' : settings.nativeAudioDevice!,
          exclusive: !!settings.nativeAudioExclusive,
          position,
          volume: nativeVolume,
        });
        while (!cancelled) {
          const st = await fetchAudioStatus(true);
          if (cancelled || st.session !== started.session) return;
          if (st.state === 'error') throw new Error(st.error);
          if (st.state === 'idle') return;
          setMusicProgressSec(st.position);
          const d = Math.round(st.source?.duration ?? 0);
          if (d > 0) setTracks((prev) => (prev.some((t) => t.id === trackId && t.durationSec !== d) ? prev.map((t) => (t.id === trackId ? { ...t, durationSec: d } : t)) : prev));
          if (st.state === 'ended') {
            nativeEndedRef.current();
            return;
          }
        }
      } catch (e) {
        if (cancelled) return;
        const code = e instanceof Error ? e.message : '';
        const ru = settings.lang === 'ru';
        showToast(
          code === 'need_ffmpeg'
            ? ru ? 'Для этого формата нужен установленный ffmpeg' : 'This format needs ffmpeg installed'
            : code === 'device_lost'
              ? ru ? 'Звуковое устройство отключено' : 'The audio device was disconnected'
              : ru ? 'Не удалось воспроизвести напрямую на этом устройстве' : 'Direct playback failed on this device',
          'warn',
        );
        setIsMusicPlaying(false);
      }
    };
    // Во время перемотки ползунком устройство не открывается на каждый шаг.
    const delay = nativeSeekRef.current ? 150 : 0;
    nativeSeekRef.current = false;
    const timer = window.setTimeout(() => void run(), delay);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isMusicPlaying, nativeTrackId, settings.nativeAudioDevice, settings.nativeAudioExclusive, nativeRestart]);

  useEffect(() => {
    if (nativeActiveRef.current) setNativeAudioVolume(nativeVolume).catch(() => {});
  }, [nativeVolume]);

  // Звук играет настоящим <audio> в корне приложения, поэтому не прерывается при смене страницы.
  useEffect(() => {
    const el = audioElRef.current;
    if (!el) return;
    const url = currentTrack?.audioUrl;
    if (nativeTrackId || !url || !isMusicPlaying) {
      el.pause();
      return;
    }
    if (loadedAudioSrcRef.current !== url) {
      loadedAudioSrcRef.current = url;
      pendingSeekRef.current = musicProgressSec;
      el.src = url;
    }
    el.play().catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isMusicPlaying, currentTrack?.audioUrl, nativeTrackId]);

  useEffect(() => {
    const el = audioElRef.current;
    if (el) el.volume = musicMuted ? 0 : Math.max(0, Math.min(1, settings.outputVolume / 100));
  }, [settings.outputVolume, musicMuted]);

  const seekMusic = (sec: number) => {
    setMusicProgressSec(sec);
    if (nativeTrackId) {
      nativeSeekRef.current = true;
      setNativeRestart((n) => n + 1);
      return;
    }
    if (audioElRef.current && currentTrack?.audioUrl) audioElRef.current.currentTime = sec;
  };

  const handleTrackEnded = () => {
    if (musicRepeat === 'one') {
      if (!nativeTrackId && audioElRef.current) {
        audioElRef.current.currentTime = 0;
        audioElRef.current.play().catch(() => {});
      }
      if (nativeTrackId) {
        setNativeRestart((n) => n + 1);
      }
      setMusicProgressSec(0);
      return;
    }
    const nextId = getNextTrackId(currentTrackId || currentTrack?.id || '');
    if (musicRepeat === 'off' && nextId === (currentTrackId || currentTrack?.id)) {
      setIsMusicPlaying(false);
      setMusicProgressSec(0);
      return;
    }
    if (nativeTrackId && nextId === (currentTrackId || currentTrack?.id)) setNativeRestart((n) => n + 1);
    setCurrentTrackId(nextId);
    setMusicProgressSec(0);
  };
  nativeEndedRef.current = handleTrackEnded;

  // ---- Видео
  const handleSeekVideo = (sec: number) => {
    if (!activeVideo) return;
    setVideoPositions((prev) => ({ ...prev, [activeVideo.id]: Math.max(0, sec) }));
  };

  const rememberVideoPosition = (id: string, pos: number) => {
    setVideos((prev) => prev.map((v) => (v.id === id ? { ...v, progressSec: pos } : v)));
    if (id && pos >= 0) saveMediaPosition(id, pos).catch(() => {});
  };

  const handleOpenVideoModal = (videoId: string) => {
    const v = videos.find((x) => x.id === videoId);
    setActiveVideoId(videoId);
    if (v && videoPositions[videoId] === undefined) {
      setVideoPositions((prev) => ({ ...prev, [videoId]: v.progressSec }));
    }
    setVideoModalOpen(true);
    setVideoPipOpen(false);
    setVideoPlaying(true);
    setInterruptedReason(null);
    setResumePrompt(null);
  };

  const closeVideo = () => {
    if (activeVideo) rememberVideoPosition(activeVideo.id, videoPositions[activeVideo.id] ?? activeVideo.progressSec);
    setVideoPlaying(false);
    setVideoModalOpen(false);
    setVideoPipOpen(false);
    setVideoTrashAsk(false);
  };

  const playFromCinema = (id: string, fromStart?: boolean) => {
    handleOpenVideoModal(id);
    if (fromStart) setVideoPositions((prev) => ({ ...prev, [id]: 0 }));
  };

  // Телеканал заиграл: музыка и видео приложения уступают ему.
  const onTvStart = () => {
    setIsMusicPlaying(false);
    if (videoModalOpen || videoPipOpen || videoPlaying) closeVideo();
  };
  const [tvPlaying, setTvPlaying] = useState(false);

  const setVideoDuration = (id: string, sec: number) => {
    if (!Number.isFinite(sec) || sec <= 0) return;
    setVideos((prev) => prev.map((v) => (v.id === id && Math.round(sec) !== v.durationSec ? { ...v, durationSec: Math.round(sec) } : v)));
  };

  // ---- Локальная медиатека узла
  // Мелкие звуковые файлы (звуки игр и программ) — не музыка: пока не включили, их нет ни в списке, ни в очереди.
  const [showSounds, setShowSounds] = useState(() => localStorage.getItem(SHOW_SOUNDS_KEY) === '1');
  const showSoundsRef = useRef(showSounds);
  const soundsCount = useMemo(() => localMedia.filter(isSound).length, [localMedia]);
  const applyTracks = (items: LocalMediaItem[]) => {
    const newTracks = items
      .filter((i) => i.kind === 'audio' && (showSoundsRef.current || !isSound(i)))
      .map(mapLocalTrack);
    setTracks(newTracks);
    setQueueOrder((prev) => {
      const ids = new Set(newTracks.map((t) => t.id));
      const kept = prev.filter((id) => ids.has(id));
      const keptSet = new Set(kept);
      return [...kept, ...newTracks.filter((t) => !keptSet.has(t.id)).map((t) => t.id)];
    });
  };
  const toggleSounds = (on: boolean) => {
    showSoundsRef.current = on;
    setShowSounds(on);
    localStorage.setItem(SHOW_SOUNDS_KEY, on ? '1' : '0');
    applyTracks(localMedia);
  };
  const mediaLoaded = useRef(false);
  const reloadLocalMedia = async (): Promise<number> => {
    const ru = settings.lang === 'ru';
    const apply = (items: Awaited<ReturnType<typeof fetchLocalMediaFull>>['items']) => {
      setLocalMedia(items);
      setVideos(
        items.filter((i) => i.kind === 'video').map((i) => {
          const v = mapLocalVideo(i, ru);
          const pos = (i as unknown as { position?: number }).position;
          return pos && pos > 0 ? { ...v, progressSec: pos } : v;
        }),
      );
      applyTracks(items);
    };
    try {
      // Первую страницу показываем только при первой загрузке: при обновлении список не должен укорачиваться.
      const { items, tags_pending } = await fetchLocalMediaFull(mediaLoaded.current ? undefined : apply);
      mediaLoaded.current = true;
      apply(items);
      return tags_pending;
    } catch {
      return 0;
    }
  };

  const reloadPhotos = () => {
    fetchFramePhotos((part) => setPhotos((prev) => (prev.length ? prev : part.map(mapFramePhoto))))
      .then((items) => setPhotos(items && items.length ? items.map(mapFramePhoto) : []))
      .catch(() => {});
  };

  const lightboxPhotos = useMemo(() => {
    if (!lightboxIds) return photos;
    const byId = new Map(photos.map((p) => [p.id, p]));
    return lightboxIds.flatMap((id) => byId.get(id) ?? []);
  }, [photos, lightboxIds]);

  // Система убрала файлы в корзину: убрать их из списков и из указателя узла.
  const afterTrashRef = useRef<(ids: string[]) => void>(() => {});
  afterTrashRef.current = (ids: string[]) => {
    if (!ids.length) return;
    const gone = new Set(ids);
    setPhotos((prev) => prev.filter((p) => !gone.has(p.id)));
    setLocalMedia((prev) => prev.filter((m) => !gone.has(m.id)));
    if (activeVideo && gone.has(activeVideo.id)) {
      setVideoPlaying(false);
      setVideoModalOpen(false);
      setVideoPipOpen(false);
      setVideoTrashAsk(false);
    }
    if (lightboxIdx !== null) {
      const left = lightboxPhotos.filter((p) => !gone.has(p.id)).length;
      setLightboxIdx(left ? Math.min(lightboxIdx, left - 1) : null);
    }
    reloadPhotos();
    cleanupLocalMedia()
      .then(() => reloadLocalMedia())
      .catch(() => {});
    showToast(settings.lang === 'ru' ? `Перемещено в корзину: ${ids.length}` : `Moved ${ids.length} item(s) to trash`);
  };
  useEffect(() => {
    const onTrash = (e: Event) => afterTrashRef.current((e as CustomEvent<{ ids?: string[] }>).detail?.ids ?? []);
    window.addEventListener('dpp:trash', onTrash);
    return () => window.removeEventListener('dpp:trash', onTrash);
  }, []);

  // Первая загрузка и догрузка тегов: пока узел разбирает файлы, список обновляется.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      for (let i = 0; i < 40 && !cancelled; i++) {
        const pending = await reloadLocalMedia();
        if (pending <= 0) break;
        await new Promise((r) => window.setTimeout(r, 1500));
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Сменили роль или закрытые папки: узел отдаёт другие списки, перечитываем их без перезапуска.
  const deviceRole = useDeviceRole();
  const roleKey = deviceRole.loaded ? JSON.stringify([deviceRole.child, deviceRole.restrictions.blockedPaths]) : '';
  const seenRoleKey = useRef('');
  useEffect(() => {
    const before = seenRoleKey.current;
    seenRoleKey.current = roleKey;
    if (!before || before === roleKey) return;
    void reloadLocalMedia();
    reloadPhotos();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [roleKey]);

  const startScan = async () => {
    const ru = settings.lang === 'ru';
    try {
      // На телефоне сначала разрешение и свежий список от Android; без доступа объяснение показывает «Медиа».
      if (isPhone()) {
        const access = await prepareScan('media');
        if (access && !access.media) return;
        reloadPhotos();
      }
      const r = await scanLocalMedia();
      if (!r.started && !r.running) return;
    } catch (e: any) {
      notifyError(e, 'scan');
      return;
    }
    for (let i = 0; i < 3000; i++) {
      let st: LocalMediaScanStatus;
      try {
        st = await fetchLocalMediaScanStatus();
      } catch {
        break;
      }
      setScanStatus(st);
      if (!st.running) {
        if (st.error) {
          // Текст ошибки поиска приходит с узла и может быть техническим: показываем спокойную фразу.
          showToast(tr(settings.lang, 'msg_ctx_scan'), 'warn');
          return;
        }
        let pending = await reloadLocalMedia();
        reloadPhotos();
        showToast(ru ? `Медиатека обновлена: файлов ${st.in_library}` : `Library updated: ${st.in_library} files`);
        for (let k = 0; k < 40 && pending > 0; k++) {
          await new Promise((r) => window.setTimeout(r, 1500));
          pending = await reloadLocalMedia();
        }
        window.setTimeout(() => setScanStatus(null), 4000);
        return;
      }
      await new Promise((r) => window.setTimeout(r, 700));
    }
  };

  const handleDeleteMediaItems = async (kind: 'photos' | 'video' | 'music', ids: string[]) => {
    const ru = settings.lang === 'ru';
    try {
      const res = kind === 'photos' ? await trashPhotos(ids) : await trashLocalMedia(ids);
      const failed = res.results.filter((r) => r.status !== 'trashed').length;
      if (kind === 'video' && activeVideo && ids.includes(activeVideo.id)) {
        setVideoPlaying(false);
        setVideoModalOpen(false);
        setVideoPipOpen(false);
      }
      if (kind === 'music' && currentTrack && ids.includes(currentTrack.id)) {
        setIsMusicPlaying(false);
        setMusicBarOpen(false);
      }
      if (kind === 'photos') reloadPhotos();
      else await reloadLocalMedia();
      showToast(
        failed
          ? ru
            ? `В корзину перемещено: ${res.trashed}, не перенесено: ${failed}`
            : `Moved ${res.trashed} to trash, ${failed} left in place`
          : ru
            ? `Перемещено в корзину: ${res.trashed}`
            : `Moved ${res.trashed} item(s) to trash`,
      );
    } catch (e: any) {
      notifyError(e, 'delete');
    }
  };

  // «Удалить» в проигрывателе видео: тот же путь, что в сетке — корзина телефона (подтверждает система)
  // или окно подтверждения и корзина узла. Насовсем ничего не удаляется.
  const mayTrashVideo = videoPhoneBin
    ? videoPhoneBin.supported && deviceRole.restrictions.allowFileDelete
    : !deviceRole.child;
  const askVideoTrash = () => {
    if (!activeVideo) return;
    const ids = [activeVideo.id];
    const onPhone = videoPhoneBin ? phoneTrashable(ids) : [];
    if (onPhone.length) {
      trashOnPhone(onPhone);
      return;
    }
    if (!deviceRole.child) setVideoTrashAsk(true);
  };

  const handleMarkDocuments = async (ids: string[], on: boolean) => {
    const ru = settings.lang === 'ru';
    try {
      const res = await markPhotoDocuments(ids, on);
      reloadPhotos();
      hydrate()
        .then((d) => {
          if (d.files.length) setFiles(d.files);
        })
        .catch(() => {});
      const failed = res.failed.length;
      showToast(
        failed
          ? ru
            ? `Готово: ${res.done}, пропущено: ${failed}`
            : `Done: ${res.done}, skipped: ${failed}`
          : on
            ? ru
              ? `Отправлено в «Документы»: ${res.done}`
              : `Sent to Documents: ${res.done}`
            : ru
              ? `Возвращено в фото: ${res.done}`
              : `Removed from Documents: ${res.done}`,
      );
    } catch (e: any) {
      notifyError(e, 'generic');
    }
  };

  const handleShareMedia = (kind: 'photos' | 'video' | 'music', ids: string[]) => {
    const ru = settings.lang === 'ru';
    let files: LocalMediaItem[];
    if (kind === 'photos') {
      files = photos
        .filter((p) => ids.includes(p.id))
        .map((p) => ({
          id: `photo:${p.id}`,
          title: p.title,
          kind: 'image',
          size: p.sizeBytes,
          created_at: '',
          stream_url: p.src,
          download_url: p.src,
        }));
    } else {
      files = localMedia.filter((m) => ids.includes(m.id));
    }
    if (!files.length) {
      showToast(ru ? 'Эти файлы нельзя отправить с этого устройства' : 'These files cannot be shared from this device', 'info');
      return;
    }
    setShareFiles(files);
  };

  const handleScanAudioDevices = async () => {
    try {
      if (navigator.mediaDevices?.enumerateDevices) {
        const found = await navigator.mediaDevices.enumerateDevices();
        const detected: AudioDeviceOption[] = found
          .filter(
            (d) =>
              (d.kind === 'audiooutput' ||
                d.kind === 'audioinput' ||
                d.kind === 'videoinput') &&
              Boolean(d.label)
          )
          .map((d) => ({
            id: `os-${d.kind}-${d.deviceId}`,
            kind: d.kind as AudioDeviceOption['kind'],
            label: d.label,
            category:
              d.kind === 'videoinput'
                ? 'camera'
                : d.kind === 'audioinput'
                  ? 'mic'
                  : d.label.toLowerCase().includes('head')
                    ? 'headphones'
                    : 'speakers',
            connection: 'OS Hardware',
            isSystemDetected: true,
          }));

        if (detected.length > 0) {
          setAudioDevices((prev) => {
            const existingIds = new Set(prev.map((x) => x.id));
            const uniqueNew = detected.filter((x) => !existingIds.has(x.id));
            return [...uniqueNew, ...prev];
          });
          showToast(
            settings.lang === 'ru'
              ? `Найдено устройств ОС: ${detected.length}`
              : `Detected ${detected.length} OS audio/video devices`
          );
          return;
        }
      }
    } catch {
      // ignore permission constraints
    }
    showToast(
      settings.lang === 'ru'
        ? 'Список аудиоустройств и камер обновлён'
        : 'Audio & video device list refreshed'
    );
  };

  const handleTestSpeaker = (deviceId: string) => {
    const target = audioDevices.find((d) => d.id === deviceId);
    try {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      if (AudioCtx) {
        const ctx = new AudioCtx();
        const now = ctx.currentTime;
        const gain = ctx.createGain();
        const vol = Math.max(0.04, (settings.outputVolume / 100) * 0.16);
        gain.gain.setValueAtTime(0.001, now);
        gain.gain.exponentialRampToValueAtTime(vol, now + 0.04);
        gain.gain.exponentialRampToValueAtTime(0.001, now + 0.52);
        gain.connect(ctx.destination);

        const osc1 = ctx.createOscillator();
        osc1.type = 'sine';
        osc1.frequency.setValueAtTime(523.25, now); // C5
        osc1.frequency.setValueAtTime(659.25, now + 0.18); // E5
        osc1.connect(gain);
        osc1.start(now);
        osc1.stop(now + 0.55);
      }
    } catch {
      // ignore if autoplay blocked
    }
    showToast(
      settings.lang === 'ru'
        ? `Тестовый сигнал отправлен на: ${target?.label ?? 'Устройство вывода'}`
        : `Test chime sent to: ${target?.label ?? 'Output Device'}`
    );
  };

  // Call duration timer
  useEffect(() => {
    if (!callState.active) return;
    const id = window.setInterval(() => {
      setCallState((prev) => ({
        ...prev,
        status: prev.durationSec >= 1 ? 'connected' : prev.status,
        durationSec: prev.durationSec + 1,
      }));
    }, 1000);
    return () => window.clearInterval(id);
  }, [callState.active]);

  const updateSettings = (patch: Partial<AppSettings>) => {
    setSettings((prev) => ({ ...prev, ...patch }));
  };

  // Расписание авто-копий хранится на узле; подтягиваем реальное значение, чтобы выбор в интерфейсе ему соответствовал.
  useEffect(() => {
    apiFetchBackupSchedule()
      .then((hours) => {
        if (hours > 0) updateSettings({ backupIntervalHours: hours });
      })
      .catch(() => {});
  }, []);

  const ambient = ambientConfig(settings);
  const changeGarlandMode = useCallback(
    (christmasGarlandMode: AppSettings['christmasGarlandMode']) => setSettings((prev) => ({ ...prev, christmasGarlandMode })),
    [],
  );

  // Effective presence: live call overrides to 'in_call'; idle overrides to 'away' unless in DND/in_call
  const effectivePresence: PresenceMode = callState.active
    ? 'in_call'
    : isAutoAway &&
        settings.presenceMode !== 'dnd' &&
        settings.presenceMode !== 'in_call'
      ? 'away'
      : settings.presenceMode;
  dndRef.current = effectivePresence === 'dnd';

  // Automatic idle detection -> transitions to 'away' when device is unoccupied
  useEffect(() => {
    if (
      settings.autoAwayMinutes <= 0 ||
      settings.presenceMode === 'dnd' ||
      settings.presenceMode === 'in_call' ||
      callState.active
    ) {
      setIsAutoAway(false);
      return;
    }

    let idleTimer: number;
    const scheduleIdle = () => {
      window.clearTimeout(idleTimer);
      setIsAutoAway(false);
      idleTimer = window.setTimeout(() => {
        setIsAutoAway(true);
      }, settings.autoAwayMinutes * 60_000);
    };

    const events = ['mousemove', 'keydown', 'pointerdown', 'scroll'] as const;
    events.forEach((ev) => window.addEventListener(ev, scheduleIdle, { passive: true }));
    scheduleIdle();

    return () => {
      window.clearTimeout(idleTimer);
      events.forEach((ev) => window.removeEventListener(ev, scheduleIdle));
    };
  }, [settings.autoAwayMinutes, settings.presenceMode, callState.active]);

  const pauseAllMedia = (reason: 'call' | 'message' = 'call') => {
    // Запоминаем, что играло, чтобы после звонка или сообщения предложить «Продолжить».
    if (isMusicPlaying && currentTrack) {
      lastInterruptedMediaRef.current = {
        kind: 'music',
        itemId: currentTrack.id,
        title: currentTrack.title,
        reason,
        positionSec: musicProgressSec,
      };
      setInterruptedReason(reason);
      setIsMusicPlaying(false);
    } else if (videoPlaying && activeVideo) {
      lastInterruptedMediaRef.current = {
        kind: 'video',
        itemId: activeVideo.id,
        title: activeVideo.title,
        reason,
        positionSec: activeVideoPosSec,
      };
      setInterruptedReason(reason);
      setVideoPlaying(false);
    }
    // Во время звонка полноэкранное видео сворачивается в окошко в углу.
    if (reason === 'call' && videoModalOpen) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
  };

  const handleResumeAfterInterrupt = () => {
    const saved = resumePrompt ?? lastInterruptedMediaRef.current;
    setInterruptedReason(null);
    setResumePrompt(null);
    lastInterruptedMediaRef.current = null;
    if (!saved) return;
    if (saved.kind === 'music') {
      setCurrentTrackId(saved.itemId);
      setMusicProgressSec(saved.positionSec);
      pendingSeekRef.current = saved.positionSec;
      setMusicBarOpen(true);
      setIsMusicPlaying(true);
    } else {
      setActiveVideoId(saved.itemId);
      setVideoPositions((p) => ({ ...p, [saved.itemId]: saved.positionSec }));
      setVideoPlaying(true);
      if (section === 'media' && mediaTab === 'video') setVideoModalOpen(true);
      else setVideoPipOpen(true);
    }
  };

  // Звонок начался — медиа на паузу; закончился — предложить продолжить.
  useEffect(() => {
    if (callState.active && !prevCallActiveRef.current) {
      pauseAllMedia('call');
    } else if (!callState.active && prevCallActiveRef.current) {
      const interrupted = lastInterruptedMediaRef.current;
      if (interrupted && interrupted.reason === 'call') setResumePrompt(interrupted);
    }
    prevCallActiveRef.current = callState.active;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [callState.active]);

  // Имена в демо-симуляторе (виден только при «Технических подробностях») зависят от языка интерфейса.
  const demoNames = {
    system: settings.lang === 'ru' ? 'Система' : 'System',
    elena: settings.lang === 'ru' ? 'Елена' : 'Elena',
    elenaLaptop: settings.lang === 'ru' ? 'Елена (Ноутбук)' : 'Elena (Laptop)',
  };

  const getNowTime = () => {
    const now = new Date();
    return `${String(now.getHours()).padStart(2, '0')}:${String(
      now.getMinutes()
    ).padStart(2, '0')}`;
  };

  const handleSimulateIncomingCall = () => {
    if (!SHOW_CALLS) return;
    const time = getNowTime();
    const targetChatId = 'chat-elena';
    const peerName = demoNames.elenaLaptop;
    const peerDevice = '192.168.0.108 · LAN WebRTC';

    // Mode 1: Do Not Disturb -> completely silent, zero rings/alerts, media keeps playing, logged in chat
    if (effectivePresence === 'dnd') {
      setChats((prev) =>
        prev.map((c) =>
          c.id !== targetChatId
            ? c
            : {
                ...c,
                lastTime: time,
                unread: c.unread + 1,
                missedCalls: (c.missedCalls ?? 0) + 1,
                messages: [
                  ...c.messages,
                  {
                    id: `sys-${Date.now()}`,
                    senderId: 'system',
                    senderName: demoNames.system,
                    isMe: false,
                    isSystem: true,
                    text:
                      settings.lang === 'ru'
                        ? 'Пропущенный видеозвонок от Елены (режим «Не беспокоить»)'
                        : 'Missed video call from Elena (Do Not Disturb)',
                    time,
                    dateGroup: settings.lang === 'ru' ? 'Сегодня' : 'Today',
                    status: 'delivered',
                    reactions: [],
                  },
                ],
              }
        )
      );
      return;
    }

    // Mode: In a Call (Busy) -> peers see busy, auto-decline second call without interrupting current call
    if (effectivePresence === 'in_call') {
      setChats((prev) =>
        prev.map((c) =>
          c.id !== targetChatId
            ? c
            : {
                ...c,
                lastTime: time,
                missedCalls: (c.missedCalls ?? 0) + 1,
                messages: [
                  ...c.messages,
                  {
                    id: `sys-${Date.now()}`,
                    senderId: 'system',
                    senderName: demoNames.system,
                    isMe: false,
                    isSystem: true,
                    text:
                      settings.lang === 'ru'
                        ? 'Елена звонила вам — узел автоматически сообщил: «Собеседник в звонке»'
                        : 'Elena called — peer was automatically notified you are in a call',
                    time,
                    dateGroup: settings.lang === 'ru' ? 'Сегодня' : 'Today',
                    status: 'delivered',
                    reactions: [],
                  },
                ],
              }
        )
      );
      return;
    }

    // Mode 2: Active Interrupt -> pause ALL music & video immediately + full-focus ringing dialog
    const shouldInterrupt = effectivePresence === 'active_interrupt';
    if (shouldInterrupt) {
      pauseAllMedia();
    }
    setIncomingCall({
      id: `ic-${Date.now()}`,
      chatId: targetChatId,
      peerName,
      peerDevice,
      mode: 'video',
      interruptMedia: shouldInterrupt,
    });
  };

  const handleSimulateIncomingMessage = () => {
    const time = getNowTime();
    const targetChatId = 'chat-elena';
    const sampleText =
      settings.lang === 'ru'
        ? 'Привет! Отправила в семейный альбом новые фото — глянешь, когда будет удобно?'
        : 'Hi! Uploaded new family photos to the server — take a look when free.';

    // Always store message in chat history
    setChats((prev) =>
      prev.map((c) =>
        c.id !== targetChatId
          ? c
          : {
              ...c,
              lastTime: time,
              unread: c.unread + 1,
              messages: [
                ...c.messages,
                {
                  id: `inc-${Date.now()}`,
                  senderId: 'elena',
                  senderName: demoNames.elena,
                  isMe: false,
                  text: sampleText,
                  time,
                  dateGroup: settings.lang === 'ru' ? 'Сегодня' : 'Today',
                  status: 'delivered',
                  reactions: [],
                  transportUsed: 'LAN Direct',
                },
              ],
            }
      )
    );

    // DND: zero notifications, zero media interruption — silently accumulates in Chats!
    // Заглушённый чат так же не показывает всплывающих уведомлений (счётчик непрочитанных остаётся).
    const targetChat = chats.find((c) => c.id === targetChatId);
    if (effectivePresence === 'dnd' || (targetChat && isChatMuted(targetChat))) {
      return;
    }

    // Active Interrupt: pause music & video and show alert
    if (effectivePresence === 'active_interrupt') {
      pauseAllMedia('message');
      setIncomingAlert({
        id: `al-${Date.now()}`,
        chatId: targetChatId,
        senderName: demoNames.elenaLaptop,
        preview: sampleText,
        interruptMedia: true,
      });
      return;
    }

    // Notify Only / Away / In Call: 5-second non-blocking banner, music & video keep playing!
    setIncomingAlert({
      id: `al-${Date.now()}`,
      chatId: targetChatId,
      senderName: demoNames.elenaLaptop,
      preview: sampleText,
      interruptMedia: false,
      autoCloseMs: 5000,
    });
  };

  // Текущее место читается из ref: navigate вызывают и из запомненных замыканий (пункты поиска).
  const placeRef = useRef({ section, mediaTab, depth });
  placeRef.current = { section, mediaTab, depth };
  const writeHistory = (mode: 'push' | 'replace', entry: NavEntry) => {
    window.history[mode === 'push' ? 'pushState' : 'replaceState']({ ms: entry }, '');
    placeRef.current = entry;
    setDepth(entry.depth);
  };

  const navigate = (sec: SectionId, nextMediaTab?: MediaTab) => {
    setGallery(null);
    const leavingVideoView =
      (sec !== 'media' || (nextMediaTab && nextMediaTab !== 'video')) &&
      (videoModalOpen || (videoPlaying && !videoPipOpen));
    // Музыка играет на всех страницах; видео сворачивается в окошко в углу.
    if (leavingVideoView && activeVideo) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
    const at = placeRef.current;
    if (sec !== at.section || (nextMediaTab && nextMediaTab !== at.mediaTab)) {
      writeHistory('push', { section: sec, mediaTab: nextMediaTab ?? at.mediaTab, depth: at.depth + 1 });
    }
    setSection(sec);
    if (nextMediaTab) setMediaTab(nextMediaTab);
    setMobileMenuOpen(false);
    setNotifOpen(false);
    setShellPickerOpen(false);
    setDockMoreOpen(false);
    setHeaderMoreOpen(false);
  };

  // Раздел, который просит открыть ярлык (ПК `dpp ui --open ...` или значок Android): только после входа.
  const openNamedSection = (name: string | null | undefined) => {
    const value = typeof name === 'string' ? name.trim() : '';
    if (value === 'photos' || value === 'videos') {
      const tab = value === 'photos' ? 'photos' : 'video';
      // Без шага в истории: «Назад» из галереи должен закрывать программу, а не вести на домашний экран.
      writeHistory('replace', { section: 'media', mediaTab: tab, depth: 0 });
      setSection('media');
      setMediaTab(tab);
      setGallery(tab);
      setLightboxIdx(null);
      setMobileMenuOpen(false);
      setNotifOpen(false);
      setShellPickerOpen(false);
      setDockMoreOpen(false);
      setHeaderMoreOpen(false);
      setOpenFolder({ tab, folder: loadShortcutFolders()[value] || '', nonce: ++openNonceRef.current });
    } else if (value === 'chats') navigate('chats');
  };
  // Обработчик меняется при каждой отрисовке, а подписка одна: держим свежий в ссылке.
  const openNamedSectionRef = useRef(openNamedSection);
  openNamedSectionRef.current = openNamedSection;
  useEffect(() => {
    let stopped = false;
    const ask = () => {
      if (document.visibilityState === 'hidden') return;
      takeOpenSection().then((name) => {
        if (!stopped && name) openNamedSectionRef.current(name);
      });
    };
    ask();
    const timer = window.setInterval(ask, 1500);
    const onOpen = (e: Event) => {
      const detail = (e as CustomEvent).detail as { section?: string } | undefined;
      (window as unknown as { __dppLastOpen?: unknown }).__dppLastOpen = null;
      openNamedSectionRef.current(detail?.section);
    };
    window.addEventListener('dpp:open', onOpen);
    const pending = (window as unknown as { __dppLastOpen?: { section?: string } }).__dppLastOpen;
    if (pending?.section) {
      (window as unknown as { __dppLastOpen?: unknown }).__dppLastOpen = null;
      openNamedSectionRef.current(pending.section);
    }
    return () => {
      stopped = true;
      window.clearInterval(timer);
      window.removeEventListener('dpp:open', onOpen);
    };
  }, []);

  const handleChangeMediaTab = (nextTab: MediaTab) => {
    if (nextTab === 'plugins' && !SHOW_PLUGINS) return;
    if (mediaTab === 'video' && nextTab !== 'video' && (videoModalOpen || videoPlaying)) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
    // Вкладка внутри раздела не становится отдельным шагом «Назад».
    writeHistory('replace', { ...placeRef.current, mediaTab: nextTab });
    setMediaTab(nextTab);
  };

  /** «Назад» при открытом окне закрывает окно и оставляет на месте. */
  const closeTopOverlay = (): boolean => {
    // Сеанс управления чужим экраном «Назад» не бросает: он переспрашивает сам.
    if (document.querySelector('[data-testid="remote-session"]')) window.dispatchEvent(new Event('dpp:remote-back'));
    else if (lightboxIdx !== null) setLightboxIdx(null);
    else if (photoFrameOpen) setPhotoFrameOpen(false);
    else if (shareFiles) setShareFiles(null);
    else if (organizerOpen) setOrganizerOpen(false);
    else if (paletteOpen) setPaletteOpen(false);
    else if (videoModalOpen) closeVideo();
    else if (shellPickerOpen) setShellPickerOpen(false);
    else if (dockMoreOpen) setDockMoreOpen(false);
    else if (notifOpen) setNotifOpen(false);
    else if (headerMoreOpen) setHeaderMoreOpen(false);
    else if (mobileMenuOpen) setMobileMenuOpen(false);
    else return false;
    return true;
  };

  const returningRef = useRef(false);
  const onPopRef = useRef<(entry: NavEntry) => void>(() => {});
  onPopRef.current = (entry) => {
    if (returningRef.current) {
      returningRef.current = false;
      return;
    }
    const at = placeRef.current;
    if (entry.depth !== at.depth && closeTopOverlay()) {
      returningRef.current = true;
      window.history.go(at.depth - entry.depth);
      return;
    }
    if ((entry.section !== 'media' || entry.mediaTab !== 'video') && (videoModalOpen || (videoPlaying && !videoPipOpen)) && activeVideo) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
    placeRef.current = entry;
    setDepth(entry.depth);
    setSection(entry.section);
    setMediaTab(entry.mediaTab);
    setMobileMenuOpen(false);
    setNotifOpen(false);
    setShellPickerOpen(false);
    setDockMoreOpen(false);
    setHeaderMoreOpen(false);
  };

  useEffect(() => {
    // После перезагрузки приложение открывается с начала; глубину сохраняем, более ранние шаги остаются в истории.
    const kept = (window.history.state?.ms as NavEntry | undefined)?.depth ?? 0;
    writeHistory('replace', { section: placeRef.current.section, mediaTab: placeRef.current.mediaTab, depth: kept });
    const onPop = (e: PopStateEvent) => {
      const entry = (e.state as { ms?: NavEntry } | null)?.ms;
      if (entry) onPopRef.current(entry);
    };
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const goBack = () => window.history.back();
  const homeSection: SectionId = launcher ? 'home' : 'overview';
  const goHome = () => navigate(homeSection);

  // Alt+←, Alt+H, Esc (меню и уведомления).
  const keysRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keysRef.current = (e) => {
    if (e.key === 'Escape') {
      setMobileMenuOpen(false);
      setNotifOpen(false);
      setDockMoreOpen(false);
      setHeaderMoreOpen(false);
      return;
    }
    if (!e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === 'ArrowLeft') {
      // Лайтбокс и фоторамка сами заняты стрелками.
      if (lightboxIdx !== null || photoFrameOpen) return;
      e.preventDefault();
      if (placeRef.current.depth > 0) goBack();
      return;
    }
    const el = e.target as HTMLElement | null;
    if (el?.closest?.('input, textarea, select, [contenteditable="true"]')) return;
    if (e.code === 'KeyH') {
      e.preventDefault();
      goHome();
    }
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keysRef.current(e);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  /** Выбор оболочки: на телефоне меняется вид телефона, на широком экране — вид широкого.
   *  «Воздушная» на телефоне своего вида не имеет: как в макете, она ставится общей, а отдельный вид телефона снимается. */
  const selectShell = (next: UiShell, fromHeader = false) => {
    updateSettings(
      !phone ? { uiShell: next } : next === 'dock' ? { uiShell: next, mobileUiShell: 'same' } : { mobileUiShell: next },
    );
    setShellPickerOpen(false);
    // Из шапки плитки открываются сразу; в Настройках человек остаётся на месте.
    if (fromHeader && next === 'launcher' && shell !== 'launcher') navigate('home');
    const option = SHELL_OPTIONS.find((o) => o.id === next)!;
    showToast(settings.lang === 'ru' ? `Оболочка: ${option.labelRu}` : `Shell: ${option.labelEn}`);
  };

  const handleSyncNow = () => {
    setSyncing(true);
    apiRunSync()
      .then(() => hydrate())
      .then((d) => {
        if (!d.demo) {
          // Список чатов обновляем, сообщения уже загруженных чатов сохраняем.
          setChats((prev) =>
            (d.chats as ChatThread[]).map((c) => {
              const old = prev.find((p) => p.id === c.id);
              return old ? { ...c, messages: old.messages, loaded: old.loaded } : c;
            })
          );
          if (d.devices.length) setDevices(d.devices);
        }
        if (d.notes.length) setNotes(d.notes);
        if (d.tasks.length) setTasks(d.tasks);
        if (d.files.length) setFiles(d.files);
        return chat.refreshMessages(activeChatId);
      })
      .then(() => showToast(tr(settings.lang, 'syncedOk')))
      .catch((e: any) => notifyError(e, 'sync'))
      .finally(() => setSyncing(false));
  };

  const handleStartCall = (
    peerName: string,
    peerDevice: string,
    mode: 'video' | 'audio'
  ) => {
    if (!SHOW_CALLS) return;
    // Состояние берём на момент нажатия: устаревшее определённое узлом «нет сети» звонок не блокирует.
    const { condition: nowCondition, source: nowSource } = resolveCondition(manualCondition, detected, Date.now());
    const ruLang = settings.lang === 'ru';
    // Названия каналов — только для ручного симулятора. Состояние, определённое узлом, не соответствует
    // конкретному каналу (Yggdrasil / LAN Direct), поэтому для него подпись нейтральная.
    const transportLabel =
      nowSource.kind === 'detected'
        ? nowCondition === 'lan_only'
          ? ruLang ? 'В своей сети' : 'On your network'
          : ruLang ? 'Автовыбор канала' : 'Automatic channel'
        : nowCondition === 'normal'
          ? 'LAN WebRTC'
          : nowCondition === 'restricted'
            ? 'Yggdrasil WebRTC'
            : nowCondition === 'lan_only'
              ? 'LAN Direct'
              : 'Offline Queue';
    if (nowCondition === 'offline') {
      showToast(
        settings.lang === 'ru'
          ? 'Нет сети для звонка — запишите голосовое сообщение в чате'
          : 'Offline — record a voice message in chat instead',
        'info'
      );
      return;
    }
    const peer = devices.find(
      (d) => d.name === peerDevice || d.alias === peerDevice || d.id === peerDevice
    );
    if (peer) {
      const callId = `call-${Date.now()}`;
      callPeerIdRef.current = peer.id;
      activeCallIdRef.current = callId;
      apiSendCallSignal(peer.id, 'ring', callId, { mode }).catch(() => {});
    }
    setCallState({
      active: true,
      peerName,
      peerDevice,
      mode,
      status: 'ringing',
      muted: false,
      camOff: mode === 'audio',
      screenSharing: false,
      durationSec: 0,
      transport: transportLabel,
    });
  };

  const handleResolveRequest = (id: string, decision: 'approved' | 'denied') => {
    setAccessRequests((prev) =>
      prev.map((r) => (r.id === id ? { ...r, status: decision } : r))
    );
    showToast(
      decision === 'approved'
        ? settings.lang === 'ru'
          ? 'Доступ подтверждён — узел открыл прямой канал'
          : 'Access approved — direct stream/download enabled'
        : settings.lang === 'ru'
          ? 'Запрос на доступ отклонён'
          : 'Access request denied'
    );
  };

  // Sidebar navigation structure (clean 4 clusters, respecting hiddenSections)
  // Заглушённые чаты не добавляют число в значок раздела «Чаты» (этим они отличаются от обычных).
  const unreadChatsCount = chats.reduce((acc, c) => (isChatMuted(c) ? acc : acc + c.unread), 0);
  // Мини-плеер прижат к низу экрана: под него нужен отступ.
  const bottomPlayerOpen = musicBarOpen || Boolean(resumePrompt && resumePrompt.kind === 'music');
  const pendingApprovalsCount = SHOW_ACCESS_REQUESTS
    ? accessRequests.filter((r) => r.status === 'pending').length
    : 0;

  const navGroups: {
    label: string;
    items: { id: SectionId; icon: IconName; badge?: number }[];
  }[] = [
    {
      label: tr(settings.lang, 'navGroupMain'),
      items: [
        ...(launcher ? [{ id: 'home' as const, icon: 'grid' as const }] : []),
        { id: 'overview', icon: 'home' },
        { id: 'chats', icon: 'chat', badge: unreadChatsCount },
      ],
    },
    {
      label: tr(settings.lang, 'navGroupMedia'),
      items: [
        { id: 'media', icon: 'media' },
        { id: 'cinema', icon: 'tv' },
        { id: 'files', icon: 'files', badge: pendingApprovalsCount },
        { id: 'explorer', icon: 'folder-tree' },
      ],
    },
    {
      label: tr(settings.lang, 'navGroupPersonal'),
      items: [{ id: 'workspace', icon: 'workspace' }],
    },
    {
      label: tr(settings.lang, 'navGroupSystem'),
      items: [
        { id: 'network', icon: 'network' },
        { id: 'backups', icon: 'backup' },
        { id: 'devices', icon: 'device' },
        { id: 'settings', icon: 'settings' },
        { id: 'help', icon: 'help' },
      ],
    },
  ];

  // Плитки домашнего экрана: тот же список и те же скрытые разделы, что и в меню.
  const launcherTiles: LauncherTile[] = navGroups
    .flatMap((g) => g.items)
    .filter((it) => it.id !== 'home' && !settings.hiddenSections.includes(it.id));

  const dockItems = navGroups
    .flatMap((g) => g.items)
    .filter((it) => it.id !== 'home' && !settings.hiddenSections.includes(it.id));

  // Command Palette Items
  const paletteItems: PaletteItem[] = useMemo(() => {
    const items: PaletteItem[] = [
      ...(launcher
        ? [{ id: 'nav-home', label: tr(settings.lang, 'nav_home'), sub: tr(settings.lang, 'navGroupMain'), icon: 'grid' as const, action: () => navigate('home') }]
        : []),
      { id: 'nav-overview', label: tr(settings.lang, 'nav_overview'), sub: tr(settings.lang, 'navGroupMain'), icon: 'home', action: () => navigate('overview') },
      { id: 'nav-chats', label: tr(settings.lang, 'nav_chats'), sub: tr(settings.lang, 'navGroupMain'), icon: 'chat', action: () => navigate('chats') },
      { id: 'nav-media-photo', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabPhotos')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'photo', action: () => navigate('media', 'photos') },
      { id: 'nav-media-video', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabVideo')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'film', action: () => navigate('media', 'video') },
      { id: 'nav-media-music', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabMusic')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'music', action: () => navigate('media', 'music') },
      { id: 'nav-cinema', label: tr(settings.lang, 'nav_cinema'), sub: tr(settings.lang, 'navGroupMedia'), icon: 'tv', action: () => navigate('cinema') },
      { id: 'nav-files', label: tr(settings.lang, 'nav_files'), sub: tr(settings.lang, 'navGroupMedia'), icon: 'files', action: () => navigate('files') },
      { id: 'nav-explorer', label: tr(settings.lang, 'nav_explorer'), sub: tr(settings.lang, 'navGroupMedia'), icon: 'folder-tree', action: () => navigate('explorer') },
      { id: 'nav-workspace', label: tr(settings.lang, 'nav_workspace'), sub: tr(settings.lang, 'navGroupPersonal'), icon: 'workspace', action: () => navigate('workspace') },
      { id: 'nav-network', label: tr(settings.lang, 'nav_network'), sub: tr(settings.lang, 'navGroupSystem'), icon: 'network', action: () => navigate('network') },
      { id: 'nav-backups', label: tr(settings.lang, 'nav_backups'), sub: tr(settings.lang, 'navGroupSystem'), icon: 'backup', action: () => navigate('backups') },
      { id: 'nav-devices', label: tr(settings.lang, 'nav_devices'), sub: tr(settings.lang, 'navGroupSystem'), icon: 'device', action: () => navigate('devices') },
      { id: 'nav-settings', label: tr(settings.lang, 'nav_settings'), sub: tr(settings.lang, 'navGroupSystem'), icon: 'settings', action: () => navigate('settings') },
      { id: 'nav-help', label: tr(settings.lang, 'nav_help'), sub: tr(settings.lang, 'navGroupSystem'), icon: 'help', action: () => navigate('help') },
    ];
    files.forEach((f) =>
      items.push({
        id: `file-${f.id}`,
        label: f.name,
        sub: `${f.projectFolder ?? 'Files'} · ${f.sizeLabel}`,
        icon: 'files',
        action: () => navigate('files'),
      })
    );
    notes.forEach((n) =>
      items.push({
        id: `note-${n.id}`,
        label: n.title,
        sub: tr(settings.lang, 'tabNotes'),
        icon: 'note',
        action: () => navigate('workspace'),
      })
    );
    return items;
  }, [settings.lang, files, notes, launcher]);

  const currentTheme = THEMES.find((t) => t.id === settings.theme) ?? THEMES[0];
  const toggleQuickLightDark = () => {
    const next = currentTheme.mode === 'dark' ? 'light-sky' : 'dark-obsidian';
    updateSettings({ theme: next });
  };

  // Живут в шапке или, в простом виде на телефоне, в её меню «Ещё».
  const shellSwitcher = (
    <ShellSwitcher
      lang={settings.lang}
      activeShell={shell}
      isPhone={phone}
      hasPhoneOverride={settings.mobileUiShell !== 'same'}
      open={shellPickerOpen}
      onOpen={() => {
        setNotifOpen(false);
        setDockMoreOpen(false);
        setShellPickerOpen(true);
      }}
      onClose={() => setShellPickerOpen(false)}
      onSelectShell={(next) => {
        setHeaderMoreOpen(false);
        selectShell(next, true);
      }}
      onResetPhoneOverride={() => {
        updateSettings({ mobileUiShell: 'same' });
        setShellPickerOpen(false);
        showToast(settings.lang === 'ru' ? 'На телефоне теперь тот же вид, что на ПК' : 'Phone shell now mirrors desktop');
      }}
    />
  );
  const presenceMenu = (
    <PresenceMenu
      compact={uiScale >= 150}
      lang={settings.lang}
      effectiveMode={effectivePresence}
      configuredMode={settings.presenceMode}
      autoAwayMinutes={settings.autoAwayMinutes}
      isAutoAwayActive={isAutoAway}
      isInLiveCall={callState.active}
      onSelectMode={(mode) => {
        setIsAutoAway(false);
        updateSettings({ presenceMode: mode });
        if (mode === 'dnd') {
          setIncomingCall(null);
          setIncomingAlert(null);
        }
      }}
      onChangeAutoAway={(mins) => {
        updateSettings({ autoAwayMinutes: mins });
        showToast(
          mins === 0
            ? settings.lang === 'ru'
              ? 'Автопереход в «Отошёл» отключён'
              : 'Auto-away disabled'
            : settings.lang === 'ru'
              ? `Автопереход в «Отошёл»: через ${mins} мин простоя`
              : `Auto-away after ${mins} min idle`
        );
      }}
      onSimulateIncomingCall={SHOW_CALLS ? handleSimulateIncomingCall : () => {}}
      onSimulateIncomingMessage={handleSimulateIncomingMessage}
      showDemo={settings.showTechDetails}
    />
  );

  // compact: боковое меню свёрнуто в полосу значков; canCollapse: это само боковое меню, а не выдвижное
  const renderSidebarContent = (closable = false, compact = false, canCollapse = false) => (
    <div className="flex flex-col h-full">
      {/* Brand Lockup */}
      <div className={`${compact ? 'px-1 flex-col gap-2' : 'px-4 gap-3'} py-4 border-b border-[var(--border-hairline)] flex items-center`}>
        <BrandMark size={34} />
        {!compact && (
          <div className="min-w-0 flex-1">
            <div className="text-sm font-bold tracking-tight text-[var(--text-primary)] truncate">
              MultiStation
            </div>
            <div className="text-[11px] text-[var(--text-muted)] truncate">
              {tr(settings.lang, 'brandSub')}
            </div>
          </div>
        )}
        {canCollapse && (
          <button
            type="button"
            data-testid="sidebar-collapse"
            onClick={() => updateSettings({ sidebarCollapsed: !compact })}
            aria-expanded={!compact}
            className="ms-btn-ghost p-1.5 shrink-0"
            aria-label={
              compact
                ? settings.lang === 'ru' ? 'Развернуть меню' : 'Expand sidebar'
                : settings.lang === 'ru' ? 'Свернуть в полосу значков' : 'Collapse sidebar'
            }
            title={
              compact
                ? settings.lang === 'ru' ? 'Развернуть меню' : 'Expand sidebar'
                : settings.lang === 'ru' ? 'Свернуть в полосу значков' : 'Collapse sidebar'
            }
          >
            <Icon name={compact ? 'chevron-right' : 'chevron-left'} size={15} />
          </button>
        )}
        {closable && (
          <button
            type="button"
            onClick={() => setMobileMenuOpen(false)}
            data-testid="drawer-close"
            className="ms-btn-ghost p-2 shrink-0"
            aria-label={settings.lang === 'ru' ? 'Закрыть меню' : 'Close menu'}
          >
            <Icon name="x" size={16} />
          </button>
        )}
      </div>

      {/* Navigation Groups */}
      <nav className={`flex-1 overflow-y-auto ${compact ? 'px-1.5' : 'px-3'} py-4 space-y-5`} aria-label="Primary">
        {navGroups.map((group) => {
          const visibleItems = group.items.filter(
            (it) => !settings.hiddenSections.includes(it.id)
          );
          if (visibleItems.length === 0) return null;
          return (
            <div key={group.label} className="space-y-1">
              {!compact && (
                <div className="px-2.5 pb-1 text-[11px] font-semibold text-[var(--text-muted)]">
                  {group.label}
                </div>
              )}
              {visibleItems.map((item) => {
                const active = section === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => navigate(item.id)}
                    aria-current={active ? 'page' : undefined}
                    title={compact ? tr(settings.lang, `nav_${item.id}`) : undefined}
                    className={`relative w-full ${compact ? 'px-0 justify-center' : 'px-2.5 justify-between'} py-2 rounded-lg text-sm flex items-center gap-2 transition-colors cursor-pointer ${
                      active
                        ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
                        : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    <span className="flex items-center gap-2.5 min-w-0">
                      <Icon name={item.icon} size={17} />
                      <span className={compact ? 'sr-only' : 'truncate'}>{tr(settings.lang, `nav_${item.id}`)}</span>
                    </span>
                    {item.badge && item.badge > 0 && compact ? (
                      <span aria-hidden="true" className="absolute top-1.5 right-2 w-2 h-2 rounded-full bg-[var(--accent)]" />
                    ) : item.badge && item.badge > 0 ? (
                      <span className="min-w-[20px] h-5 px-1.5 rounded-md bg-[var(--accent)] text-[var(--accent-ink)] text-[11px] font-semibold flex items-center justify-center tabular-nums">
                        {item.badge}
                      </span>
                    ) : null}
                  </button>
                );
              })}
            </div>
          );
        })}
      </nav>

      {/* Bottom Node Sync & Quick Language / Version */}
      <div className={`${compact ? 'p-1.5' : 'p-3'} border-t border-[var(--border-hairline)] space-y-2.5`}>
        <button
          type="button"
          onClick={handleSyncNow}
          disabled={syncing}
          className="ms-btn-primary w-full text-xs py-2"
        >
          <Icon name="sync" size={14} className={syncing ? 'animate-spin' : ''} />
          <span className={compact ? 'sr-only' : ''}>{syncing ? tr(settings.lang, 'syncing') : tr(settings.lang, 'syncNow')}</span>
        </button>

        <div className={`${compact ? 'hidden' : 'flex'} items-center justify-between px-1 text-[11px] text-[var(--text-muted)]`}>
          <button
            type="button"
            onClick={() => navigate('settings')}
            className="hover:text-[var(--text-primary)] cursor-pointer tabular-nums"
          >
            DPP v{APP_VERSION}
          </button>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() =>
                updateSettings({ lang: settings.lang === 'ru' ? 'en' : 'ru' })
              }
              className="font-semibold hover:text-[var(--accent)] cursor-pointer uppercase"
            >
              {settings.lang}
            </button>
            <span aria-hidden="true">·</span>
            <button
              type="button"
              onClick={toggleQuickLightDark}
              className="hover:text-[var(--accent)] cursor-pointer"
              title={
                currentTheme.mode === 'dark'
                  ? 'Switch to light theme'
                  : 'Switch to dark theme'
              }
            >
              <Icon name={currentTheme.mode === 'dark' ? 'sun' : 'moon'} size={13} />
            </button>
          </div>
        </div>
      </div>
    </div>
  );

  return (
    <TvProvider
      lang={settings.lang}
      child={deviceRole.child}
      onNotify={showToast}
      onOpenCinema={() => navigate('cinema')}
      onStart={onTvStart}
      onPlayingChange={setTvPlaying}
      otherPlaying={isMusicPlaying || callState.active || Boolean(incomingCall)}
      videoOpen={videoModalOpen || videoPipOpen}
    >
    <div data-shell={shell} data-rail={sidebar && settings.sidebarCollapsed ? 'true' : undefined} className="ms-app-root min-h-screen flex bg-[var(--bg-canvas)] text-[var(--text-primary)]">
      {ambient.style !== 'off' && !galleryActive && (
        <Suspense fallback={null}>
          <AmbientDecorLayer
            theme={ambient.theme}
            styleMode={ambient.style}
            motion={ambient.motion}
            opacity={ambient.opacity}
            speed={ambient.speed}
            density={ambient.density}
            fps={ambient.fps}
            garlandMode={ambient.garland}
            themeMode={currentTheme.mode}
            lang={settings.lang}
            paused={callState.active || Boolean(incomingCall) || videoModalOpen || (videoPipOpen && videoPlaying) || tvPlaying || photoFrameOpen || lightboxIdx !== null}
            raised={section === 'chats' ? 'chat' : bottomPlayerOpen ? 'player' : null}
            edgeClicks={settings.garlandEdgeClicks}
            onChangeGarlandMode={changeGarlandMode}
            hasSidebar={sidebar}
            sidebarCollapsed={Boolean(settings.sidebarCollapsed)}
          />
        </Suspense>
      )}
      {settings.ambientPanelEnabled && (
        <Suspense fallback={null}>
          <AmbientPanel
            settings={settings}
            hasBottomBar={bottomPlayerOpen}
            hideOnPhone={section === 'chats'}
            onUpdate={updateSettings}
          />
        </Suspense>
      )}

      {/* Desktop Sidebar. z-20: снег и листья декора (z-18) летят над страницей, но не над меню */}
      {sidebar && (
        <aside
          className={`ms-app-sidebar hidden lg:block ${settings.sidebarCollapsed ? 'w-[68px]' : 'w-64'} shrink-0 bg-[var(--bg-sidebar)] border-r border-[var(--border-hairline)] sticky top-0 h-screen z-20`}
        >
          {renderSidebarContent(false, Boolean(settings.sidebarCollapsed), true)}
        </aside>
      )}

      {/* Android после сканирования кода открывает «Сеть» из скрипта (MainActivity.inviteFillJs: [data-nav]).
          Без бокового меню держим для него невидимую кнопку. */}
      {!sidebar && <button type="button" hidden data-nav="network" onClick={() => navigate('network')} />}

      {/* Mobile Slide-Over Drawer */}
      {mobileMenuOpen && (
        <div
          onClick={() => setMobileMenuOpen(false)}
          className={`fixed inset-0 z-40 bg-black/60${sidebar ? ' lg:hidden' : ''}`}
        >
          <aside
            onClick={(e) => e.stopPropagation()}
            className="w-72 max-w-[85vw] h-full pb-[var(--safe-bottom)] bg-[var(--bg-sidebar)] border-r border-[var(--border-hairline)]"
          >
            {renderSidebarContent(airy)}
          </aside>
        </div>
      )}

      {/* Main Content Area */}
      <div
        className={`flex-1 min-w-0 flex flex-col${mobileMenuOpen ? ' invisible' : ''}`}
        inert={mobileMenuOpen}
        aria-hidden={mobileMenuOpen || undefined}
      >
        {/* Clean Top Header Bar */}
        <header hidden={galleryActive} style={galleryActive ? { display: 'none' } : undefined} data-scrolled={headerScrolled ? 'true' : undefined} className="ms-app-header sticky top-0 z-30 h-14 px-3 sm:px-6 bg-[var(--bg-canvas)]/92 backdrop-blur-md border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 sm:gap-4">
          {/* Zone 1: Mobile menu button + Section breadcrumb */}
          <div className="flex items-center gap-1 sm:gap-3 min-w-0 lg:shrink-0">
            <button
              type="button"
              onClick={() => setMobileMenuOpen(true)}
              className={`${sidebar ? 'lg:hidden ' : ''}ms-btn-ghost ms-header-btn ms-header-icon-btn -ml-1`}
              aria-label="Menu"
            >
              <Icon name="menu" size={18} />
            </button>
            {airy && (
              <button
                type="button"
                onClick={goHome}
                data-testid="header-brand"
                className="hidden lg:inline-flex items-center gap-2 pr-2.5 border-r border-[var(--border-hairline)] cursor-pointer hover:opacity-90 shrink-0"
                title={settings.lang === 'ru' ? 'На главную' : 'Go home'}
              >
                <BrandMark size={26} />
                <span className="text-xs font-semibold tracking-tight text-[var(--text-primary)]">MultiStation</span>
              </button>
            )}
            {depth > 0 && (
              <button
                type="button"
                onClick={goBack}
                data-testid="nav-back"
                className="ms-btn-ghost ms-header-btn ms-header-icon-btn"
                aria-label={settings.lang === 'ru' ? 'Назад' : 'Back'}
                title={settings.lang === 'ru' ? 'Назад (Alt+←)' : 'Back (Alt+Left)'}
              >
                <Icon name="chevron-left" size={18} />
              </button>
            )}
            {/* На телефоне «Домой» есть в нижнем меню. */}
            {!sidebar && section !== homeSection && (
              <button
                type="button"
                onClick={goHome}
                data-testid="nav-home"
                className="hidden lg:inline-flex ms-btn-ghost ms-header-btn ms-header-icon-btn"
                aria-label={tr(settings.lang, 'nav_home')}
                title={`${tr(settings.lang, 'nav_home')} (Alt+H)`}
              >
                <Icon name={launcher ? 'grid' : 'home'} size={17} />
              </button>
            )}
            <div className="flex flex-col justify-center min-w-0 leading-tight">
              <span
                data-testid="header-title"
                className={`ms-header-title text-sm font-semibold text-[var(--text-primary)] truncate${
                  // на телефоне при крупном размере названию нет места: у разделов свои заголовки
                  phone && (simpleView ? section !== 'overview' && section !== 'home' : uiScale >= 125 || depth > 0 || (section !== 'overview' && section !== 'home')) ? ' hidden' : ''
                }`}
              >
                {/* На телефоне название программы не помещается вместе с разделом: показываем только раздел. */}
                <span className="hidden sm:inline lg:hidden">MultiStation · </span>
                <span aria-current={launcher ? 'page' : undefined}>
                  {section === 'home' && phone && uiScale >= 125 ? (settings.lang === 'ru' ? 'Домой' : 'Home') : tr(settings.lang, `nav_${section}`)}
                </span>
              </span>
              <button
                type="button"
                data-testid="header-version"
                onClick={() => {
                  setSettingsStartTab('about');
                  setSettingsTabRequest((n) => n + 1);
                  navigate('settings');
                }}
                className="self-start max-w-full truncate text-[10px] leading-tight tabular-nums text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                title={settings.lang === 'ru' ? `Версия ${APP_VERSION}, сборка ${BUILD_TIME}. Что нового` : `Version ${APP_VERSION}, build ${BUILD_TIME}. What's new`}
              >
                v{APP_VERSION}
                {!phone && BUILD_TIME && ` · ${BUILD_TIME}`}
              </button>
            </div>
          </div>

          {/* Zone 2: Command Search Trigger */}
          <button
            type="button"
            onClick={() => setPaletteOpen(true)}
            className={`hidden sm:flex items-center justify-between gap-4 ${uiScale >= 150 ? '' : 'w-56 xl:w-72 '}shrink min-w-0 ms-header-search h-9 px-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-hairline)] hover:border-[var(--border-strong)] text-xs text-[var(--text-muted)] cursor-pointer transition-colors`}
            aria-label={tr(settings.lang, 'searchPlaceholder')}
          >
            <span className="inline-flex items-center gap-2 truncate">
              <Icon name="search" size={14} />
              {uiScale < 150 && <span className="truncate">{tr(settings.lang, 'searchPlaceholder')}</span>}
            </span>
            {uiScale < 150 && <kbd className="font-mono text-[10px] opacity-75 shrink-0 whitespace-nowrap">Ctrl K</kbd>}
          </button>

          {/* Zone 3: Presence Mode Switcher + Notifications */}
          <div className="flex items-center gap-1 sm:gap-2 shrink-0 relative">
            <button
              type="button"
              onClick={() => setPaletteOpen(true)}
              data-testid="header-search"
              className={`sm:hidden ms-btn-secondary ms-header-btn ms-header-icon-btn${launcher || headerCompact ? ' !hidden' : ''}`}
              aria-label={tr(settings.lang, 'searchPlaceholder')}
            >
              <Icon name="search" size={16} />
            </button>

            {!headerCompact && (
              <>
                <DesktopHeaderActions lang={settings.lang} />
                {shellSwitcher}
                {presenceMenu}
              </>
            )}

            <button
              type="button"
              onClick={() => {
                if (!notifOpen) markNoticesSeen();
                setNotifOpen((v) => !v);
              }}
              className={`ms-btn-secondary ms-header-btn ms-header-icon-btn relative${headerCompact ? ' !hidden' : ''}`}
              aria-label={tr(settings.lang, 'notifications')}
            >
              <Icon name="bell" size={16} />
              {pendingApprovalsCount + unreadNotices > 0 && effectivePresence !== 'dnd' && (
                <span className="absolute -top-1 -right-1 min-w-[17px] h-[17px] px-1 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
                  {pendingApprovalsCount + unreadNotices}
                </span>
              )}
            </button>

            {headerCompact && (
              <button
                type="button"
                data-testid="header-more-btn"
                onClick={() => setHeaderMoreOpen((v) => !v)}
                className="ms-btn-secondary ms-header-btn text-xs gap-1.5 relative"
                aria-expanded={headerMoreOpen}
                aria-label={settings.lang === 'ru' ? 'Ещё действия' : 'More actions'}
              >
                <Icon name="more" size={18} />
                <span>{settings.lang === 'ru' ? 'Ещё' : 'More'}</span>
                {pendingApprovalsCount + unreadNotices > 0 && effectivePresence !== 'dnd' && (
                  <span className="absolute -top-1 -right-1 w-3 h-3 rounded-full bg-[var(--accent)]" />
                )}
              </button>
            )}
            {headerCompact &&
              headerMoreOpen &&
              createPortal(
                <>
                  <div data-testid="header-more-scrim" className="fixed inset-0 z-[41] bg-black/40" onClick={() => setHeaderMoreOpen(false)} />
                  <div data-testid="header-more-menu" className="fixed inset-x-3 top-16 z-[42] ms-card p-3 shadow-2xl space-y-2 max-h-[75dvh] overflow-y-auto">
                    <button
                      type="button"
                      onClick={() => {
                        setHeaderMoreOpen(false);
                        setPaletteOpen(true);
                      }}
                      className="ms-btn-secondary w-full text-sm"
                    >
                      <Icon name="search" size={16} />
                      <span>{settings.lang === 'ru' ? 'Быстрый поиск' : 'Quick search'}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setHeaderMoreOpen(false);
                        markNoticesSeen();
                        setNotifOpen(true);
                      }}
                      className="ms-btn-secondary w-full text-sm"
                    >
                      <Icon name="bell" size={16} />
                      <span>
                        {tr(settings.lang, 'notifications')}
                        {pendingApprovalsCount + unreadNotices > 0 && effectivePresence !== 'dnd'
                          ? ` (${pendingApprovalsCount + unreadNotices})`
                          : ''}
                      </span>
                    </button>
                    <button type="button" onClick={() => navigate('settings')} className="ms-btn-secondary w-full text-sm">
                      <Icon name="settings" size={16} />
                      <span>{tr(settings.lang, 'nav_settings')}</span>
                    </button>
                    <div className="flex flex-wrap items-center gap-2 pt-1 border-t border-[var(--border-hairline)]">
                      <DesktopHeaderActions lang={settings.lang} />
                      {shellSwitcher}
                      {presenceMenu}
                    </div>
                  </div>
                </>,
                document.body,
              )}

            {/* Notifications Popover: в document.body, иначе backdrop-blur шапки запирает в ней и затемнение */}
            {notifOpen &&
              createPortal(
                <>
                  <div
                    data-testid="notif-scrim"
                    className="fixed inset-0 z-[45] bg-black/35 sm:bg-transparent"
                    onClick={() => setNotifOpen(false)}
                  />
                  <div className="fixed inset-x-3 top-16 sm:inset-x-auto sm:right-4 sm:top-14 sm:w-80 max-h-[72dvh] overflow-y-auto ms-card p-4 shadow-2xl z-[46] space-y-3">
                    <div className="flex items-center justify-between">
                      <span className="text-xs font-semibold text-[var(--text-primary)]">
                        {tr(settings.lang, 'notifications')}
                      </span>
                      <button
                        type="button"
                        onClick={() => setNotifOpen(false)}
                        className="text-xs text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                      >
                        {tr(settings.lang, 'close')}
                      </button>
                    </div>

                    <TipsList lang={settings.lang} />

                    {pendingApprovalsCount === 0 && notices.length === 0 ? (
                      <div className="py-4 text-center text-xs text-[var(--text-muted)]">
                        {tr(settings.lang, 'noNotifications')}
                      </div>
                    ) : (
                      <div className="divide-y divide-[var(--border-hairline)]">
                        {accessRequests
                          .filter((r) => r.status === 'pending')
                          .map((r) => (
                            <div key={r.id} className="py-2.5 space-y-1.5">
                              <div className="text-xs font-semibold text-[var(--text-primary)]">
                                {r.requesterName}
                              </div>
                              <div className="text-[11px] text-[var(--text-secondary)]">
                                {r.resourceName}
                              </div>
                              <div className="flex flex-wrap gap-2 pt-1">
                                <button
                                  type="button"
                                  onClick={() => handleResolveRequest(r.id, 'approved')}
                                  className="ms-btn-primary text-[11px] py-1 px-2.5"
                                >
                                  {tr(settings.lang, 'approve')}
                                </button>
                                <button
                                  type="button"
                                  onClick={() => handleResolveRequest(r.id, 'denied')}
                                  className="ms-btn-secondary text-[11px] py-1 px-2.5"
                                >
                                  {tr(settings.lang, 'deny')}
                                </button>
                              </div>
                            </div>
                          ))}
                      </div>
                    )}

                    {notices.length > 0 && (
                      <div className="space-y-2" data-testid="notice-list">
                        <div className="flex items-center justify-between">
                          <span className="text-[11px] font-semibold text-[var(--text-secondary)]">
                            {tr(settings.lang, 'msg_notices_title')}
                          </span>
                          <button
                            type="button"
                            onClick={() => clearNotices()}
                            className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                          >
                            {tr(settings.lang, 'msg_notices_clear')}
                          </button>
                        </div>
                        <ul className="divide-y divide-[var(--border-hairline)]">
                          {notices.map((n) => (
                            <li key={n.id} className="py-2 flex items-start gap-2">
                              <Icon
                                name={n.kind === 'warn' ? 'alert' : 'info'}
                                size={13}
                                className={`mt-0.5 shrink-0 ${n.kind === 'warn' ? 'text-[var(--status-warn)]' : 'text-[var(--text-secondary)]'}`}
                              />
                              <div className="min-w-0 text-xs">
                                <div className="text-[var(--text-primary)] break-words">{n.text}</div>
                                {n.hint && <div className="text-[11px] text-[var(--text-muted)] break-words">{n.hint}</div>}
                                <div className="text-[10px] text-[var(--text-muted)] tabular-nums">
                                  {new Date(n.at).toLocaleTimeString(settings.lang === 'ru' ? 'ru-RU' : 'en-GB', { hour: '2-digit', minute: '2-digit' })}
                                </div>
                              </div>
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                </>,
                document.body,
              )}
          </div>
        </header>

        {/* Main Viewport Container */}
        <main
          className={`w-full ${
            uiScale >= 125 ? 'ms-scale-wide max-w-full' : settings.workspaceWidth === 'wide' ? 'max-w-[1720px]' : 'max-w-[1280px]'
          } mx-auto ${
            section === 'chats'
              ? // Чаты занимают ровно экран под шапкой: плашки сверху сжимают окно чата, а не прокручивают страницу.
                `flex-none h-[calc(100dvh-3.5rem)] flex flex-col px-0 pt-0 lg:px-8 lg:pt-6 ${
                  bottomPlayerOpen
                    ? 'pb-[calc(7.75rem+var(--safe-bottom))] lg:pb-[calc(6rem+var(--dock-space))]'
                    : 'pb-[calc(3.5rem+var(--safe-bottom))] lg:pb-[calc(1.5rem+var(--dock-space))]'
                }`
              : 'flex-1 px-4 sm:px-6 lg:px-8 py-6 pb-[calc(7rem+var(--safe-bottom))] lg:pb-[calc(6rem+var(--dock-space))]'
          }`}
        >
          <div
            data-testid="main-notices"
            style={galleryActive ? { display: 'none' } : undefined}
            className={
              section === 'chats'
                ? 'shrink-0 empty:hidden max-h-[35dvh] overflow-y-auto px-3 pt-3 lg:px-0 lg:pt-0 lg:max-h-[35dvh]'
                : 'empty:hidden'
            }
          >
            <BuildWarning lang={settings.lang} />
            <AnalyticsNotice lang={settings.lang} />
            <InstallNotice lang={settings.lang} />
            {firstRunScaleOpen && (
              <div className="mb-3">
                <FirstRunScalePrompt
                  lang={settings.lang}
                  currentScale={uiScale}
                  onSelectScale={(pct) =>
                    updateSettings({ uiScale: pct, scale: pct >= 125 ? 'large' : 'normal', simpleViewOverride: 'auto' })
                  }
                  onDone={() => {
                    markScaleChosenOnFirstRun();
                    setFirstRunScaleOpen(false);
                  }}
                />
              </div>
            )}
          </div>
          <div key={section} className={`ms-page-enter${section === 'chats' ? ' flex-1 min-h-0 flex flex-col' : ''}`}>
            {(section === 'overview' || section === 'home') && (
              <>
                <HolidayHint settings={settings} onUpdate={updateSettings} onNotify={showToast} />
                <DecorLoadHint settings={settings} onUpdate={updateSettings} />
              </>
            )}
            {section === 'home' && (
              <LauncherHome
                simpleView={simpleView}
                lang={settings.lang}
                tiles={launcherTiles}
                loaded={hydrated}
                nodeName={nodeName}
                networkName={networkName}
                peers={devices.filter((d) => !d.isCurrent && d.id !== myDeviceId)}
                chats={viewChats}
                unreadChats={unreadChatsCount}
                pendingApprovals={pendingApprovalsCount}
                photos={photos}
                videos={videos}
                tracks={tracks}
                currentTrack={currentTrack}
                isMusicPlaying={isMusicPlaying}
                files={files}
                tasks={tasks}
                notesCount={notes.length}
                backups={backups}
                themeName={settings.lang === 'ru' ? currentTheme.nameRu : currentTheme.nameEn}
                themeColors={[currentTheme.canvas, currentTheme.surface, currentTheme.accent]}
                decorName={
                  ambient.style === 'off' ? '' : AMBIENT_THEMES.find((a) => a.id === ambient.theme)?.[settings.lang === 'ru' ? 'labelRu' : 'labelEn'] ?? ''
                }
                events={events}
                onNavigate={navigate}
                onOpenChat={(chatId) => {
                  setActiveChatId(chatId);
                  setOpenChatThread(true);
                  navigate('chats');
                }}
                onOpenSearch={() => setPaletteOpen(true)}
                onToggleTrack={(id) => {
                  setInterruptedReason(null);
                  setResumePrompt(null);
                  setMusicBarOpen(true);
                  if (id !== currentTrackId) {
                    setCurrentTrackId(id);
                    setMusicProgressSec(0);
                    setIsMusicPlaying(true);
                  } else {
                    setIsMusicPlaying((v) => !v);
                  }
                }}
                onOpenVideo={handleOpenVideoModal}
                onSwitchToClassic={() => {
                  updateSettings(phone && settings.mobileUiShell !== 'same' ? { mobileUiShell: 'classic' } : { uiShell: 'classic' });
                  window.scrollTo(0, 0);
                }}
              />
            )}
            {section === 'overview' && (
              <OverviewSection
                settings={settings}
                devices={devices}
                chats={viewChats}
                accessRequests={SHOW_ACCESS_REQUESTS ? accessRequests : []}
                videos={videos}
                tracks={tracks}
                nodeInfo={{ name: nodeName, deviceId: myDeviceId, host: networkName }}
                photosCount={photos.length}
                filesCount={files.length}
                networkCondition={networkCondition}
                conditionSource={conditionSource}
                onChangeCondition={chooseCondition}
                onNavigate={navigate}
                onStartCall={handleStartCall}
                onResolveRequest={handleResolveRequest}
                onPlayTrack={(trackId) => {
                  setCurrentTrackId(trackId);
                  setIsMusicPlaying(true);
                  navigate('media', 'music');
                }}
                onOpenVideo={(videoId) => {
                  setActiveVideoId(videoId);
                  navigate('media', 'video');
                }}
              />
            )}

            {section === 'chats' && (
              <ChatsSection
                simpleView={simpleView}
                settings={settings}
                chats={viewChats}
                activeChatId={activeChatId}
                effectivePresence={effectivePresence}
                networkCondition={networkCondition}
                openThread={openChatThread}
                onOpenThreadDone={() => setOpenChatThread(false)}
                onThreadOnScreenChange={setThreadOnScreenId}
                onSelectChatId={setActiveChatId}
                peerLink={peerLink}
                peerStats={peerStats}
                familyPeers={familyPeers.map((d) => ({ id: d.id, name: displayName(d) }))}
                onRetryMessage={chat.retryMessage}
                onSendMessage={chat.sendMessage}
                onCreateChat={chat.createChat}
                onToggleReaction={chat.toggleReaction}
                onTogglePinMessage={chat.togglePin}
                onEditMessage={chat.editMessage}
                onDeleteMessage={chat.deleteMessage}
                onToggleStar={chat.toggleStar}
                onForwardMessage={(msg, targetChatId) => chat.forwardMessage(msg, targetChatId)}
                onSaveToNotes={chat.saveToNotes}
                onClearChat={chat.clearChat}
                onDeleteChat={chat.deleteChat}
                onMuteChat={chat.muteChat}
                onMarkChatRead={chat.markRead}
                onMarkAllRead={() => {
                  chat.markAllRead();
                  showToast(
                    settings.lang === 'ru'
                      ? 'Все чаты отмечены прочитанными'
                      : 'All chats marked as read'
                  );
                }}
                onStartCall={handleStartCall}
                onOpenPhotoLightbox={(src) => {
                  setLightboxIds(null);
                  const idx = photos.findIndex((p) => p.src === src);
                  setLightboxIdx(idx >= 0 ? idx : 0);
                }}
                onNotify={showToast}
              />
            )}

            {section === 'cinema' && (
              <CinemaSection
                lang={settings.lang}
                onNotify={showToast}
                videos={videos}
                videoPosition={(v) => videoPositions[v.id] ?? v.progressSec}
                onPlayVideo={playFromCinema}
                onOpenSources={() => {
                  setSettingsStartTab('video');
                  navigate('settings');
                }}
              />
            )}

            {section === 'media' && (
              <MediaSection
                settings={settings}
                audioDevices={audioDevices}
                activeTab={mediaTab}
                onChangeTab={handleChangeMediaTab}
                photos={photos}
                videos={videos}
                tracks={tracks}
                soundsCount={soundsCount}
                showSounds={showSounds}
                onToggleSounds={toggleSounds}
                queueOrder={queueOrder}
                streams={streams}
                plugins={plugins}
                currentTrackId={currentTrackId}
                isMusicPlaying={isMusicPlaying}
                musicProgressSec={musicProgressSec}
                musicShuffle={musicShuffle}
                musicRepeat={musicRepeat}
                activeVideoId={activeVideoId}
                videoPlaying={videoPlaying}
                videoPosSec={activeVideoPosSec}
                videoPositions={videoPositions}
                eqPreset={eqPreset}
                bassBoost={bassBoost}
                hasBottomMiniPlayer={musicBarOpen || Boolean(resumePrompt && resumePrompt.kind === 'music')}
                scan={
                  scanStatus
                    ? {
                        running: scanStatus.running,
                        found: scanStatus.found,
                        indexed: scanStatus.indexed,
                        total: scanStatus.total,
                        error: scanStatus.error || '',
                      }
                    : null
                }
                onScan={startScan}
                onShare={handleShareMedia}
                openFolder={openFolder}
                gallery={galleryActive}
                onExitGallery={() => setGallery(null)}
                onEnterGallery={(tab) => setGallery(tab)}
                onRefreshLibrary={() => {
                  void reloadLocalMedia();
                  reloadPhotos();
                }}
                onMarkDocuments={handleMarkDocuments}
                onOpenPhotoFrame={(ids) => {
                  setPhotoFrameIds(ids);
                  setPhotoFrameOpen(true);
                }}
                onOpenVideo={handleOpenVideoModal}
                onOpenPhoto={(id, order) => {
                  setLightboxIds(order);
                  setLightboxIdx(Math.max(0, order.indexOf(id)));
                }}
                onTogglePhotoShare={(id) => {
                  if (!SHOW_PHOTO_FAMILY_ACCESS) return;
                  setPhotos((prev) =>
                    prev.map((p) => (p.id === id ? { ...p, sharedWithFamily: !p.sharedWithFamily } : p)),
                  );
                  showToast(
                    settings.lang === 'ru' ? 'Права семейного доступа к фото обновлены' : 'Photo family sharing updated',
                  );
                }}
                onDeleteItems={handleDeleteMediaItems}
                onToggleMusicPlay={(trackId) => {
                  setInterruptedReason(null);
                  setResumePrompt(null);
                  setMusicBarOpen(true);
                  if (trackId && trackId !== currentTrackId) {
                    setCurrentTrackId(trackId);
                    setMusicProgressSec(0);
                    setIsMusicPlaying(true);
                  } else {
                    setIsMusicPlaying((p) => !p);
                  }
                }}
                onSeekMusic={seekMusic}
                onNextTrack={() => {
                  setCurrentTrackId(getNextTrackId(currentTrackId));
                  setMusicProgressSec(0);
                  setMusicBarOpen(true);
                }}
                onPrevTrack={() => {
                  setCurrentTrackId(getPrevTrackId(currentTrackId));
                  setMusicProgressSec(0);
                  setMusicBarOpen(true);
                }}
                onToggleShuffle={() => setMusicShuffle((v) => !v)}
                onCycleRepeat={() => setMusicRepeat((r) => (r === 'off' ? 'all' : r === 'all' ? 'one' : 'off'))}
                onReorderQueue={handleReorderQueue}
                onOpenAudioSettings={() => navigate('settings')}
                onOpenOrganizer={(dom) => {
                  setOrganizerDomain(dom);
                  setOrganizerOpen(true);
                }}
                onAddStream={(title, url) => {
                  addMediaSource(title, url)
                    .then((src) => {
                      setStreams((prev) => [mapStream(src), ...prev]);
                      showToast(
                        settings.lang === 'ru'
                          ? `Поток «${title}» добавлен`
                          : `Stream "${title}" added`
                      );
                    })
                    .catch((err) => notifyError(err, 'add'));
                }}
                onDeleteStream={(id) => {
                  deleteMediaSource(id)
                    .then(() => setStreams((prev) => prev.filter((s) => s.id !== id)))
                    .catch((err) => notifyError(err, 'delete'));
                }}
                onTogglePlugin={(id) => {
                  const target = plugins.find((pl) => pl.id === id);
                  if (!target) return;
                  const installing = target.status !== 'installed';
                  (installing ? installPlugin(id) : removePlugin(id))
                    .then(() => fetchPlugins())
                    .then((catalog) => {
                      setPlugins(
                        (catalog || []).filter((p) => p.status !== 'planned').map(mapPlugin)
                      );
                      showToast(
                        settings.lang === 'ru'
                          ? installing
                            ? 'Компонент кодека установлен'
                            : 'Компонент кодека удалён'
                          : installing
                            ? 'Codec plugin installed'
                            : 'Codec plugin removed'
                      );
                    })
                    .catch((err) => notifyError(err, installing ? 'install' : 'delete'));
                }}
                onUpdateMediaSettings={updateSettings}
                onNotify={showToast}
              />
            )}

            {section === 'explorer' && <ExplorerSection lang={settings.lang} onNotify={showToast} />}

            {section === 'files' && (
              <FilesSection
                myDeviceId={myDeviceId}
                settings={settings}
                files={files}
                accessRequests={SHOW_ACCESS_REQUESTS ? accessRequests : []}
                onAddFile={(name, sizeLabel, folder, shared) => {
                  setFiles((prev) => [
                    {
                      id: `f-${Date.now()}`,
                      name,
                      category: 'document',
                      projectFolder: folder,
                      sizeBytes: 2516582,
                      sizeLabel,
                      updatedAt: 'Только что',
                      ownerDevice: 'Мой ПК',
                      storagePolicy: 'keep',
                      sharedScope: shared ? 'family' : 'private',
                      chunksTotal: 10,
                      chunksSynced: 10,
                      sha256: 'e91a40b7d3c812f6a094c2e17b85d304',
                    },
                    ...prev,
                  ]);
                  showToast(
                    settings.lang === 'ru'
                      ? `Файл «${name}» сохранён на устройстве (частями по 256 КБ)`
                      : `File "${name}" chunked (256 KB) and stored on node`
                  );
                }}
                onUploadFile={(file, shared) => {
                  apiUploadFile(file, shared)
                    .then(() => hydrate())
                    .then((d) => {
                      if (d.files.length) setFiles(d.files);
                    })
                    .catch((e) => notifyError(e, 'upload'));
                  showToast(
                    settings.lang === 'ru'
                      ? `Файл «${file.name}» загружается на устройство…`
                      : `Uploading "${file.name}" to node…`
                  );
                }}
                onDeleteFile={(id) => {
                  // Файл убираем сразу, но «удалён» говорим только после ответа узла; при ошибке возвращаем файл на место.
                  const removed = files.find((f) => f.id === id);
                  const idx = files.findIndex((f) => f.id === id);
                  setFiles((prev) => prev.filter((f) => f.id !== id));
                  apiDeleteFile(id)
                    .then(() => showToast(settings.lang === 'ru' ? 'Файл удалён с устройства' : 'File deleted'))
                    .catch((e) => {
                      if (removed) {
                        setFiles((prev) =>
                          prev.some((f) => f.id === id) ? prev : [...prev.slice(0, Math.max(idx, 0)), removed, ...prev.slice(Math.max(idx, 0))]
                        );
                      }
                      notifyError(e, 'delete');
                    });
                }}
                onTogglePolicy={(id) => {
                  const cur = files.find((f) => f.id === id);
                  if (!cur) return;
                  if (id.startsWith('f-')) {
                    showToast(
                      settings.lang === 'ru'
                        ? 'Демо-файл: действие недоступно без узла'
                        : 'Demo file: unavailable without node'
                    );
                    return;
                  }
                  const next = cur.storagePolicy === 'keep' ? 'on_demand' : 'keep';
                  apiSetFilePolicy(id, next)
                    .then((res) =>
                      hydrate().then((d) => {
                        setFiles(d.files);
                        if (next === 'on_demand') {
                          const dropped = Number(res?.dropped_chunks) || 0;
                          showToast(
                            settings.lang === 'ru'
                              ? `Файл переведён в «по требованию»: локальных частей удалено с устройства — ${dropped}`
                              : `File set to on-demand: ${dropped} local chunks removed from node`
                          );
                        } else {
                          showToast(
                            settings.lang === 'ru'
                              ? 'Файл снова хранится локально на узле'
                              : 'File is stored locally on the node again'
                          );
                        }
                      })
                    )
                    .catch((e) => notifyError(e, 'save'));
                }}
                onCycleScope={(id) => {
                  const cur = files.find((f) => f.id === id);
                  if (!cur) return;
                  if (id.startsWith('f-')) {
                    showToast(
                      settings.lang === 'ru'
                        ? 'Демо-файл: действие недоступно без узла'
                        : 'Demo file: unavailable without node'
                    );
                    return;
                  }
                  const nextMode = cur.sharedScope === 'private' ? 'network_read' : 'private';
                  apiSetFileShare(id, nextMode)
                    .then(() =>
                      hydrate().then((d) => {
                        setFiles(d.files);
                        showToast(
                          nextMode === 'network_read'
                            ? settings.lang === 'ru'
                              ? 'Файл открыт для чтения другим устройствам семьи'
                              : 'File shared for reading by network devices (network_read)'
                            : settings.lang === 'ru'
                              ? 'Файл закрыт для других устройств'
                              : 'File is private again (private)'
                        );
                      })
                    )
                    .catch((e) => notifyError(e, 'share'));
                }}
                onBoostSwarm={(id) => {
                  if (id.startsWith('f-')) {
                    showToast(
                      settings.lang === 'ru'
                        ? 'Демо-файл: действие недоступно без узла'
                        : 'Demo file: unavailable without node'
                    );
                    return;
                  }
                  apiBoostFileSwarm(id)
                    .then((res) =>
                      hydrate().then((d) => {
                        setFiles(d.files);
                        const total = Number(res?.total_chunks) || 0;
                        const have = Number(res?.have_chunks) || 0;
                        const fetched = Number(res?.fetched) || 0;
                        showToast(
                          res?.complete
                            ? settings.lang === 'ru'
                              ? `Рой-загрузка завершена: все ${total} блоков проверены по SHA-256`
                              : `Swarm complete: all ${total} chunks SHA-256 verified`
                            : settings.lang === 'ru'
                              ? `Рой-докачка: получено блоков ${fetched}, есть ${have} из ${total}`
                              : `Swarm: fetched ${fetched} chunks, have ${have} of ${total}`
                        );
                      })
                    )
                    .catch((e) => notifyError(e, 'sync'));
                }}
                onResolveRequest={handleResolveRequest}
                onOpenOrganizer={(dom) => {
                  setOrganizerDomain(dom);
                  setOrganizerOpen(true);
                }}
                onNotify={showToast}
              />
            )}

            {section === 'workspace' && (
              <WorkspaceSection
                settings={settings}
                notes={notes}
                tasks={tasks}
                events={events}
                library={library}
                onSaveNote={(id, title, body) => {
                  const isLocal = id.startsWith('n-');
                  setNotes((prev) =>
                    prev.map((n) =>
                      n.id === id ? { ...n, title, body, updatedAt: 'Только что' } : n
                    )
                  );
                  return apiSaveNote(isLocal ? null : id, title, body)
                    .then((savedId) => {
                      const nextId = savedId || id;
                      if (isLocal && savedId) {
                        setNotes((prev) =>
                          prev.map((n) => (n.id === id ? { ...n, id: savedId } : n))
                        );
                      }
                      return hydrate().then((d) => {
                        if (d.notes.length) setNotes(d.notes);
                        return nextId;
                      });
                    })
                    .catch((e) => {
                      notifyError(e, 'save');
                      return id;
                    });
                }}
                onDeleteNote={(id) => {
                  setNotes((prev) => prev.filter((n) => n.id !== id));
                  apiDeleteNote(id)
                    .then(() => hydrate())
                    .then((d) => setNotes(d.notes))
                    .catch((e) => {
                      notifyError(e, 'delete');
                      hydrate().then((d) => setNotes(d.notes)).catch(() => {});
                    });
                }}
                onCreateNote={() =>
                  setNotes((prev) => [
                    {
                      id: `n-${Date.now()}`,
                      title: settings.lang === 'ru' ? 'Новая заметка' : 'Untitled Note',
                      body: '',
                      updatedAt: 'Только что',
                      authorDevice: 'Мой ПК',
                    },
                    ...prev,
                  ])
                }
                onResolveConflict={(id, strategy) => {
                  setNotes((prev) =>
                    prev.map((n) => {
                      if (n.id !== id || !n.conflictVersion) return n;
                      const nextBody =
                        strategy === 'local'
                          ? n.body
                          : strategy === 'remote'
                            ? n.conflictVersion.body
                            : `${n.body}\n\n--- ${n.conflictVersion.authorDevice} ---\n${n.conflictVersion.body}`;
                      return { ...n, body: nextBody, conflictVersion: undefined };
                    })
                  );
                  showToast(
                    settings.lang === 'ru'
                      ? 'Конфликт версий заметки разрешён'
                      : 'Note conflict resolved'
                  );
                }}
                onAddTask={(title, dueDate, priority) => {
                  apiSaveTask(null, { title, done: false, dueDate, note: '', priority })
                    .then(() => hydrate())
                    .then((d) => {
                      if (d.tasks.length) setTasks(d.tasks);
                    })
                    .catch((e) => notifyError(e, 'save'));
                  setTasks((prev) => [
                    { id: `t-${Date.now()}`, title, dueDate, priority, done: false, note: '' },
                    ...prev,
                  ]);
                }}
                onToggleTask={(id) => {
                  const found = tasks.find((t) => t.id === id);
                  if (found) {
                    apiToggleTask(id, {
                      title: found.title,
                      done: found.done,
                      dueDate: found.dueDate || '',
                      note: found.note || '',
                      priority: found.priority,
                    }).catch((e) => notifyError(e, 'save'));
                  }
                  setTasks((prev) =>
                    prev.map((t) => (t.id === id ? { ...t, done: !t.done } : t))
                  );
                }}
                onAddEvent={(title, day, time, note, year, month) => {
                  apiCreateEvent(title, day, time, note, year, month)
                    .then(() => hydrate())
                    .then((d) => {
                      if (d.events.length) setEvents(d.events);
                    })
                    .catch((e) => notifyError(e, 'save'));
                  setEvents((prev) => [
                    { id: `ev-${Date.now()}`, title, day, month, year, time, reminderMin: 15, note, done: false },
                    ...prev,
                  ]);
                }}
                onToggleEvent={(id) => {
                  const found = events.find((e) => e.id === id);
                  if (found) apiToggleEvent(id, !found.done).catch((e) => notifyError(e, 'save'));
                  setEvents((prev) =>
                    prev.map((e) => (e.id === id ? { ...e, done: !e.done } : e))
                  );
                }}
                onAddLibrary={(title, kind, status, rating) => {
                  apiSaveLibrary(null, { title, kind, status, rating, note: '' })
                    .then(() => hydrate())
                    .then((d) => {
                      if (d.library.length) setLibrary(d.library);
                    })
                    .catch((e) => notifyError(e, 'save'));
                  setLibrary((prev) => [
                    { id: `lib-${Date.now()}`, title, kind, status, rating, note: '' },
                    ...prev,
                  ]);
                }}
              />
            )}

            {section === 'network' && (
              <NetworkSection
                settings={settings}
                onFamilyChanged={() => {
                  hydrate()
                    .then((d) => {
                      setNetworkName(d.networkName);
                      if (d.devices.length) setDevices(d.devices);
                    })
                    .catch(() => {});
                }}
                onStartCall={handleStartCall}
                enabledTransports={enabledTransports}
                onToggleTransport={(name, enabled) => {
                  const next = enabled
                    ? [...new Set([...enabledTransports, name])]
                    : enabledTransports.filter((t) => t !== name);
                  if (next.length === 0) return;
                  setEnabledTransports(next);
                  apiSaveTransportSettings(next)
                    .then(() => {
                      showToast(
                        settings.lang === 'ru'
                          ? 'Разрешённые сети сохранены'
                          : 'Allowed networks saved'
                      );
                    })
                    .catch((err) => notifyError(err, 'save'));
                }}
                onNotify={showToast}
              />
            )}

            {section === 'backups' && (
              <BackupsSection
                settings={settings}
                backups={backups}
                onCreateBackup={(pass, kind) => {
                  if (kind === 'snapshot') {
                    apiCreateBackup(pass || undefined)
                      .then((created) => {
                        const encrypted = Boolean(created?.encrypted);
                        showToast(
                          settings.lang === 'ru'
                            ? encrypted
                              ? 'Зашифрованный снимок создан'
                              : 'Снимок создан'
                            : encrypted
                              ? 'Encrypted snapshot created'
                              : 'Snapshot created'
                        );
                        return hydrate()
                          .then((d) => setBackups(d.backups))
                          .catch(() => {});
                      })
                      .catch((e) => notifyError(e, 'save'));
                    return;
                  }
                  apiExportBundle()
                    .then((bundle) => {
                      const events = Array.isArray(bundle?.events) ? bundle.events : [];
                      const blob = new Blob([JSON.stringify(bundle, null, 2)], {
                        type: 'application/json',
                      });
                      const url = URL.createObjectURL(blob);
                      const a = document.createElement('a');
                      const stamp = new Date().toLocaleString('sv-SE').replace(/[: ]/g, '-');
                      a.href = url;
                      a.download = `dpp-bundle-${stamp}.json`;
                      document.body.appendChild(a);
                      a.click();
                      a.remove();
                      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
                      showToast(
                        settings.lang === 'ru'
                          ? `Офлайн-пакет .dpp-bundle сохранён: событий ${events.length}`
                          : `Offline .dpp-bundle saved: ${events.length} events`
                      );
                    })
                    .catch((e) => notifyError(e, 'save'));
                }}
                onUpdateInterval={(hours) => {
                  apiSaveBackupSchedule(hours)
                    .then((saved) => {
                      updateSettings({ backupIntervalHours: saved || hours });
                      showToast(
                        settings.lang === 'ru'
                          ? `Расписание резервных копий сохранено на устройстве: каждые ${saved || hours} ч.`
                          : `Auto-backup schedule saved on node: every ${saved || hours}h`
                      );
                    })
                    .catch((e) => notifyError(e, 'save'));
                }}
                onNotify={showToast}
              />
            )}

            {section === 'devices' && <DevicesSection settings={settings} onNotify={showToast} />}

            {section === 'settings' && (
              <SettingsSection
                effectiveSimpleView={simpleView}
                initialTab={settingsStartTab}
                tabRequest={settingsTabRequest}
                activeShell={shell}
                isPhone={phone}
                onSelectShell={(next) => selectShell(next)}
                onOpenHome={() => navigate('home')}
                settings={settings}
                audioDevices={audioDevices}
                eqBands={eqBands}
                eqPreset={eqPreset}
                bassBoost={bassBoost}
                normalizeAudio={normalizeAudio}
                onChangeEqBand={(idx, value) => {
                  setEqPreset('Custom');
                  setEqBands((prev) => prev.map((v, i) => (i === idx ? value : v)));
                }}
                onSelectEqPreset={(preset) => {
                  setEqPreset(preset);
                  if (EQ_PRESETS[preset]) setEqBands(EQ_PRESETS[preset]);
                }}
                onToggleBassBoost={() => setBassBoost((b) => !b)}
                onToggleNormalize={() => setNormalizeAudio((n) => !n)}
                onUpdate={updateSettings}
                onScanDevices={handleScanAudioDevices}
                onTestSpeaker={handleTestSpeaker}
                onNotify={showToast}
              />
            )}

            {section === 'help' && <HelpSection settings={settings} />}
          </div>
        </main>

        {/* Настоящий <audio> в корне приложения: не размонтируется при смене страницы */}
        <audio
          ref={audioElRef}
          onLoadedMetadata={(e) => {
            const el = e.currentTarget;
            if (pendingSeekRef.current > 1 && Number.isFinite(el.duration)) {
              el.currentTime = Math.min(pendingSeekRef.current, el.duration);
            }
            pendingSeekRef.current = 0;
            if (currentTrack && Number.isFinite(el.duration) && el.duration > 0) {
              const d = Math.round(el.duration);
              setTracks((prev) => prev.map((t) => (t.id === currentTrack.id && t.durationSec !== d ? { ...t, durationSec: d } : t)));
            }
          }}
          onTimeUpdate={(e) => {
            if (currentTrack?.audioUrl) setMusicProgressSec(e.currentTarget.currentTime);
          }}
          onEnded={handleTrackEnded}
          className="hidden"
        />

        {/* Мини-плеер на всех страницах: обычное состояние и «идёт звонок / баннер» */}
        {currentTrack && (
          <GlobalMiniPlayer
            lang={settings.lang}
            track={currentTrack}
            visible={musicBarOpen}
            isPlaying={isMusicPlaying}
            progressSec={musicProgressSec}
            shuffle={musicShuffle}
            repeat={musicRepeat}
            volume={settings.outputVolume}
            muted={musicMuted}
            eqPreset={eqPreset}
            queue={queueTracks}
            callState={callState}
            incomingCall={incomingCall}
            incomingAlert={incomingAlert}
            interruptedReason={interruptedReason}
            resumePrompt={resumePrompt}
            onOpenMusic={() => navigate('media', 'music')}
            onTogglePlay={() => {
              setInterruptedReason(null);
              setResumePrompt(null);
              setIsMusicPlaying((p) => !p);
            }}
            onPrev={() => {
              setCurrentTrackId(getPrevTrackId(currentTrack.id));
              setMusicProgressSec(0);
            }}
            onNext={() => {
              setCurrentTrackId(getNextTrackId(currentTrack.id));
              setMusicProgressSec(0);
            }}
            onSeek={seekMusic}
            onToggleShuffle={() => setMusicShuffle((v) => !v)}
            onCycleRepeat={() => setMusicRepeat((r) => (r === 'off' ? 'all' : r === 'all' ? 'one' : 'off'))}
            onToggleMute={() => setMusicMuted((m) => !m)}
            onChangeVolume={(vol) => {
              updateSettings({ outputVolume: vol });
              if (vol > 0 && musicMuted) setMusicMuted(false);
            }}
            onSelectTrack={(id) => {
              setCurrentTrackId(id);
              setMusicProgressSec(0);
              setIsMusicPlaying(true);
              setMusicBarOpen(true);
              setInterruptedReason(null);
              setResumePrompt(null);
            }}
            onClose={() => {
              setIsMusicPlaying(false);
              setMusicBarOpen(false);
              setInterruptedReason(null);
              setResumePrompt(null);
            }}
            onResumeAfterInterrupt={handleResumeAfterInterrupt}
            onDismissResumePrompt={() => {
              setResumePrompt(null);
              setInterruptedReason(null);
              lastInterruptedMediaRef.current = null;
            }}
          />
        )}

        {/* Телеканал в углу, пока открыт не «Кинотеатр» */}
        <TvDock raised={musicBarOpen || Boolean(resumePrompt && resumePrompt.kind === 'music')} />

        {/* Видео в углу: появляется при уходе со страницы видео или во время звонка */}
        {videoPipOpen && activeVideo && !videoModalOpen && (
          <VideoPipWindow
            lang={settings.lang}
            video={activeVideo}
            isPlaying={videoPlaying}
            positionSec={activeVideoPosSec}
            muted={videoMuted}
            volume={settings.outputVolume}
            outputDeviceId={settings.outputDeviceId}
            onVolume={(v) => updateSettings({ outputVolume: v })}
            hasBottomMiniPlayer={musicBarOpen || Boolean(resumePrompt && resumePrompt.kind === 'music')}
            isDuringCall={callState.active || Boolean(incomingCall)}
            interruptedByCall={Boolean(interruptedReason === 'call' && !videoPlaying)}
            onTogglePlay={() => {
              setInterruptedReason(null);
              setResumePrompt(null);
              setVideoPlaying((p) => !p);
            }}
            onToggleMute={() => setVideoMuted((m) => !m)}
            onSeek={handleSeekVideo}
            onDuration={(sec) => setVideoDuration(activeVideo.id, sec)}
            onExpand={() => {
              setVideoPipOpen(false);
              navigate('media', 'video');
              setVideoModalOpen(true);
            }}
            onClose={() => {
              closeVideo();
              showToast(settings.lang === 'ru' ? 'Видео остановлено, позиция сохранена' : 'Video stopped, position saved');
            }}
          />
        )}

        {/* Compact Mobile Bottom Navigation Bar */}
        <nav
          aria-label="Mobile Navigation"
          style={galleryActive ? { display: 'none' } : undefined}
          className={`lg:hidden fixed bottom-0 inset-x-0 z-30 h-[calc(3.5rem+var(--safe-bottom))] pb-[var(--safe-bottom)] bg-[var(--bg-sidebar)]/95 backdrop-blur-md border-t border-[var(--border-hairline)] grid ${
            launcher ? 'grid-cols-3' : 'grid-cols-5'
          }`}
        >
          {(launcher
            ? ([
                { id: 'home', icon: 'grid' },
                { id: 'search', icon: 'search' },
                { id: 'settings', icon: 'settings' },
              ] as const)
            : ([
                { id: 'overview', icon: 'home' },
                { id: 'chats', icon: 'chat' },
                { id: 'media', icon: 'media' },
                { id: 'files', icon: 'files' },
                { id: 'network', icon: 'network' },
              ] as const)
          ).map((item) => {
            const active = section === item.id;
            const label =
              item.id === 'search'
                ? settings.lang === 'ru' ? 'Поиск' : 'Search'
                : item.id === 'home'
                  ? settings.lang === 'ru' ? 'Домой' : 'Home'
                  : tr(settings.lang, `nav_${item.id}`);
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => (item.id === 'search' ? setPaletteOpen(true) : navigate(item.id))}
                aria-current={active ? 'page' : undefined}
                title={navIconsOnly ? label : undefined}
                className={`relative flex flex-col items-center justify-center gap-0.5 text-[10px] cursor-pointer min-w-0 ${
                  active ? 'text-[var(--accent)] font-semibold' : 'text-[var(--text-muted)]'
                }`}
              >
                {active && navIconsOnly && <span aria-hidden="true" className="absolute top-0 inset-x-3 h-[2px] rounded-full bg-[var(--accent)]" />}
                <Icon name={item.icon} size={navIconsOnly ? 20 : 18} />
                <span className={navIconsOnly ? 'sr-only' : 'ms-mobile-nav-label truncate max-w-[68px]'}>{label}</span>
              </button>
            );
          })}
        </nav>

        {airy && (
          <AirDock
            iconOnly={uiScale >= 150}
            lang={settings.lang}
            items={dockItems}
            section={section}
            moreOpen={dockMoreOpen}
            onToggleMore={(open) => {
              setNotifOpen(false);
              setDockMoreOpen(open);
            }}
            onNavigate={(id) => navigate(id)}
            syncing={syncing}
            onSync={() => {
              setDockMoreOpen(false);
              handleSyncNow();
            }}
            onToggleLang={() => updateSettings({ lang: settings.lang === 'ru' ? 'en' : 'ru' })}
            dark={currentTheme.mode === 'dark'}
            onToggleTheme={toggleQuickLightDark}
          />
        )}
      </div>

      {/* Overlays: Lightbox, WebRTC Call, Command Palette, Toast */}
      {photoFrameOpen && (
        <PhotoFrame lang={settings.lang} photos={photos} initialIds={photoFrameIds} onClose={() => setPhotoFrameOpen(false)} />
      )}

      <PhotoLightbox
        photos={lightboxPhotos}
        index={lightboxIdx}
        lang={settings.lang}
        onClose={() => setLightboxIdx(null)}
        onChangeIndex={setLightboxIdx}
        onShare={(id) => handleShareMedia('photos', [id])}
        onTrash={(id) => (deviceRole.restrictions.allowFileDelete && phoneTrashable([id]).length ? () => trashOnPhone([id]) : undefined)}
        onToggleShare={(id) => {
          if (!SHOW_PHOTO_FAMILY_ACCESS) return;
          setPhotos((prev) =>
            prev.map((p) =>
              p.id === id ? { ...p, sharedWithFamily: !p.sharedWithFamily } : p
            )
          );
        }}
        onNotify={showToast}
      />

      {SHOW_CALLS && (
      <CallOverlay
        call={callState}
        settings={settings}
        audioDevices={audioDevices}
        onUpdateSettings={updateSettings}
        onToggleMute={() => setCallState((c) => ({ ...c, muted: !c.muted }))}
        onToggleCam={() => setCallState((c) => ({ ...c, camOff: !c.camOff }))}
        onToggleScreen={() =>
          setCallState((c) => ({ ...c, screenSharing: !c.screenSharing }))
        }
        onHangup={() => {
          if (callPeerIdRef.current) {
            apiSendCallSignal(callPeerIdRef.current, 'hangup', activeCallIdRef.current).catch(() => {});
            callPeerIdRef.current = '';
          }
          setCallState((c) => ({ ...c, active: false }));
          showToast(
            settings.lang === 'ru' ? 'Звонок завершён' : 'Call ended'
          );
        }}
      />
      )}

      {/* Видео в окне поверх страницы: список под ним не сдвигается */}
      {activeVideo && (
        <VideoModalPlayer
          open={videoModalOpen}
          video={activeVideo}
          settings={settings}
          audioDevices={audioDevices}
          isPlaying={videoPlaying}
          positionSec={activeVideoPosSec}
          muted={videoMuted}
          onTogglePlay={() => {
            setInterruptedReason(null);
            setResumePrompt(null);
            setVideoPlaying((p) => !p);
          }}
          onToggleMute={() => setVideoMuted((m) => !m)}
          onSeek={handleSeekVideo}
          onDuration={(sec) => setVideoDuration(activeVideo.id, sec)}
          onMinimizeToPip={() => {
            setVideoModalOpen(false);
            setVideoPipOpen(true);
          }}
          onClose={closeVideo}
          onTrash={mayTrashVideo ? askVideoTrash : undefined}
          onShare={() => handleShareMedia('video', [activeVideo.id])}
          onDownload={() => downloadFiles([{ url: activeVideo.videoUrl, name: activeVideo.title }])}
          onUpdateSettings={updateSettings}
          onNotify={showToast}
        />
      )}

      {videoTrashAsk && activeVideo && (
        <TrashConfirmDialog
          lang={settings.lang}
          count={1}
          days={settings.quarantineDays}
          testId="video-trash-dialog"
          onCancel={() => setVideoTrashAsk(false)}
          onConfirm={() => {
            const id = activeVideo.id;
            setVideoTrashAsk(false);
            void handleDeleteMediaItems('video', [id]);
          }}
        />
      )}

      {shareFiles && (
        <MediaShareDialog
          ru={settings.lang === 'ru'}
          child={deviceRole.child}
          files={shareFiles}
          onClose={() => setShareFiles(null)}
          onDone={(text) => {
            setShareFiles(null);
            showToast(text);
          }}
        />
      )}

      <CommandPalette
        open={paletteOpen}
        lang={settings.lang}
        items={paletteItems}
        onClose={() => setPaletteOpen(false)}
        onNavigate={navigate}
      />

      <SmartOrganizerModal
        open={organizerOpen}
        initialDomain={organizerDomain}
        lang={settings.lang}
        onClose={() => setOrganizerOpen(false)}
      />

      <ScreenShareCenter lang={settings.lang} />

      <IncomingEventOverlay
        lang={settings.lang}
        incomingCall={SHOW_CALLS ? incomingCall : null}
        incomingAlert={incomingAlert}
        onAcceptCall={(mode) => {
          if (!incomingCall) return;
          pauseAllMedia();
          const { peerName, peerDevice } = incomingCall;
          setIncomingCall(null);
          handleStartCall(peerName, peerDevice, mode);
        }}
        onDeclineCall={() => {
          if (incomingCall) {
            const time = getNowTime();
            const targetChatId = incomingCall.chatId;
            setChats((prev) =>
              prev.map((c) =>
                c.id !== targetChatId
                  ? c
                  : {
                      ...c,
                      lastTime: time,
                      missedCalls: (c.missedCalls ?? 0) + 1,
                      messages: [
                        ...c.messages,
                        {
                          id: `sys-${Date.now()}`,
                          senderId: 'system',
                          senderName: demoNames.system,
                          isMe: false,
                          isSystem: true,
                          text:
                            settings.lang === 'ru'
                              ? 'Входящий звонок отклонён'
                              : 'Incoming call declined',
                          time,
                          dateGroup: settings.lang === 'ru' ? 'Сегодня' : 'Today',
                          status: 'delivered',
                          reactions: [],
                        },
                      ],
                    }
              )
            );
          }
          setIncomingCall(null);
        }}
        onOpenChatFromAlert={(chatId) => {
          setIncomingAlert(null);
          setActiveChatId(chatId);
          setOpenChatThread(true);
          chat.markRead(chatId);
          navigate('chats');
        }}
        onDismissAlert={() => setIncomingAlert(null)}
      />

      {toast && (
        <div
          id="toast"
          role="status"
          data-kind={toast.kind}
          className={`fixed bottom-[calc(4rem+var(--safe-bottom))] lg:bottom-[calc(3.75rem+var(--safe-bottom)+var(--dock-space))] left-3 right-3 sm:left-auto sm:right-5 sm:max-w-md z-50 ms-card px-4 py-2.5 text-xs font-medium text-[var(--text-primary)] shadow-2xl flex items-center gap-2 ${
            toast.kind === 'success'
              ? 'border-[var(--accent)]/40'
              : toast.kind === 'info'
                ? 'border-[var(--border-strong)]'
                : 'border-[var(--status-warn)]/45'
          }`}
        >
          <Icon
            name={toast.kind === 'success' ? 'check' : toast.kind === 'info' ? 'info' : 'alert'}
            size={14}
            className={`shrink-0 ${
              toast.kind === 'success'
                ? 'text-[var(--accent)]'
                : toast.kind === 'info'
                  ? 'text-[var(--text-secondary)]'
                  : 'text-[var(--status-warn)]'
            }`}
          />
          <span className="min-w-0 break-words flex-1">{toast.msg}</span>
          <button
            type="button"
            onClick={() => setToast(null)}
            className="shrink-0 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            aria-label={tr(settings.lang, 'msg_toast_close')}
          >
            <Icon name="x" size={12} />
          </button>
        </div>
      )}
    </div>
    </TvProvider>
  );
}
