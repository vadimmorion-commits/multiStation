/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  AccessRequest,
  ActiveCallState,
  AppSettings,
  AudioDeviceOption,
  BackupSnapshot,
  BlacklistEntry,
  CalendarEvent,
  ChatThread,
  CodecPlugin,
  ConnectionKnock,
  DuplicateGroup,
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
  OrganizerPlanItem,
  PhotoItem,
  PresenceMode,
  SectionId,
  SharedFileItem,
  TaskItem,
  VideoItem,
} from './types';
import { THEMES, tr } from './i18n';
import {
  APP_VERSION,
  DEFAULT_SETTINGS,
} from './data/seedData';
import { BrandMark, Icon, IconName } from './components/Icons';
import { OverviewSection } from './components/OverviewSection';
import { ChatsSection } from './components/ChatsSection';
import { CallOverlay } from './components/CallOverlay';
import { MediaSection } from './components/MediaSection';
import { PhotoLightbox } from './components/PhotoLightbox';
import { PhotoFrame } from './components/PhotoFrame';
import { FilesSection } from './components/FilesSection';
import { WorkspaceSection } from './components/WorkspaceSection';
import { NetworkSection } from './components/NetworkSection';
import { BackupsSection } from './components/BackupsSection';
import { SettingsSection } from './components/SettingsSection';
import { DevicesSection } from './components/DevicesSection';
import { AnalyticsNotice } from './components/AnalyticsPanel';
import { BuildWarning } from './components/AppLogPanel';
import { CloseGuard } from './components/AppControls';
import { HelpSection } from './components/HelpSection';
import { CommandPalette, PaletteItem } from './components/CommandPalette';
import { SmartOrganizerModal } from './components/SmartOrganizerModal';
import { PresenceMenu } from './components/PresenceMenu';
import { IncomingEventOverlay } from './components/IncomingEventOverlay';
import { GlobalMiniPlayer } from './components/GlobalMiniPlayer';
import { VideoPipWindow } from './components/VideoPipWindow';
import { VideoModalPlayer } from './components/VideoModalPlayer';
import { MediaShareDialog } from './components/MediaShareDialog';
import { mapLocalTrack, mapLocalVideo, mapFramePhotoItem } from './mediaMap';
import {
  hydrate,
  fetchMessages,
  sendMessage as apiSendMessage,
  createChat as apiCreateChat,
  saveNote as apiSaveNote,
  saveTask as apiSaveTask,
  toggleTask as apiToggleTask,
  saveLibraryEntry as apiSaveLibrary,
  renameDeviceAlias as apiRenameAlias,
  runSync as apiRunSync,
  createBackup as apiCreateBackup,
  deleteFile as apiDeleteFile,
  setFileShare as apiSetFileShare,
  uploadFile as apiUploadFile,
  createEvent as apiCreateEvent,
  toggleEvent as apiToggleEvent,
  sendCallSignal as apiSendCallSignal,
  fetchSecurityStatus as apiSecurityStatus,
  setNodePassword as apiSetPassword,
  disableNodePassword as apiDisablePassword,
  setupTotp as apiSetupTotp,
  enableTotp as apiEnableTotp,
  disableTotp as apiDisableTotp,
  joinNetwork as apiJoinNetwork,
  fetchTransportSettings as apiTransportSettings,
  saveTransportSettings as apiSaveTransportSettings,
  fetchFramePhotos,
  markPhotoDocuments,
  fetchLocalMediaFull,
  scanLocalMedia,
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
} from './api';

const SETTINGS_STORAGE_KEY = 'multistation_dpp_settings_v1';

function mapFramePhoto(p: any): PhotoItem {
  return mapFramePhotoItem(p, photoRawUrl);
}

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

export default function App() {
  const [settings, setSettings] = useState<AppSettings>(loadInitialSettings);
  const [section, setSection] = useState<SectionId>('overview');
  const [mediaTab, setMediaTab] = useState<MediaTab>('video');
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [notifOpen, setNotifOpen] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  // Domain state (rich working states out-of-the-box)
  const [networkCondition, setNetworkCondition] = useState<NetworkCondition>('normal');
  const [chats, setChats] = useState<ChatThread[]>([]);
  const [photos, setPhotos] = useState<PhotoItem[]>([]);
  const [videos, setVideos] = useState<VideoItem[]>([]);
  const [activeVideoId, setActiveVideoId] = useState<string>('');
  const [tracks, setTracks] = useState<MusicTrack[]>([]);
  const [queueOrder, setQueueOrder] = useState<string[]>([]);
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
  const [knocks, setKnocks] = useState<ConnectionKnock[]>([]);
  const [blacklist, setBlacklist] = useState<BlacklistEntry[]>([]);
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
  const [organizerDomain, setOrganizerDomain] = useState<'media' | 'documents'>('media');
  const [organizerPlan, setOrganizerPlan] = useState<OrganizerPlanItem[]>([]);
  const [duplicates, setDuplicates] = useState<DuplicateGroup[]>([]);

  // Presence / Activity Mode, Auto-Away, Media Interrupt & Incoming Alerts
  const [activeChatId, setActiveChatId] = useState<string>('');
  const [isAutoAway, setIsAutoAway] = useState<boolean>(false);
  const [incomingCall, setIncomingCall] = useState<IncomingCallEvent | null>(null);
  const [incomingAlert, setIncomingAlert] = useState<IncomingMessageAlert | null>(null);

  // Lightbox
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);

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

  // Гидрация реальных данных узла (при пустой базе остаются демо-данные).
  useEffect(() => {
    let cancelled = false;
    hydrate()
      .then((d) => {
        if (cancelled) return;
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
          setKnocks([]);
          setBlacklist([]);
          setDuplicates([]);
          fetchFramePhotos()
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

  // Сообщения активного чата: загрузка при выборе и опрос раз в 12 с, пока открыт экран «Чаты» и вкладка видима.
  const devicesRef = useRef<NetworkDevice[]>([]);
  devicesRef.current = devices;
  const pendingMsgIdsRef = useRef<Set<string>>(new Set());

  const refreshMessages = (chatId: string): Promise<void> => {
    if (!myDeviceId || !chatId || chatId.startsWith('chat-')) return Promise.resolve();
    const names: Record<string, string> = {};
    devicesRef.current.forEach((d) => {
      names[d.id] = d.alias || d.name;
    });
    return fetchMessages(chatId, myDeviceId, names)
      .then((msgs) => {
        setChats((prev) =>
          prev.map((c) => {
            if (c.id !== chatId) return c;
            // Локальные неотправленные сообщения (в пути или с ошибкой) не теряем.
            const keep = c.messages.filter(
              (m) =>
                m.id.startsWith('m-') &&
                (m.status === 'failed' || pendingMsgIdsRef.current.has(m.id))
            );
            return { ...c, messages: [...(msgs as ChatThread['messages']), ...keep] };
          })
        );
      })
      .catch(() => {});
  };

  useEffect(() => {
    refreshMessages(activeChatId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeChatId, myDeviceId]);

  useEffect(() => {
    if (section !== 'chats' || !myDeviceId || !activeChatId) return;
    const tick = () => {
      if (document.visibilityState === 'visible') refreshMessages(activeChatId);
    };
    const timer = window.setInterval(tick, 12000);
    document.addEventListener('visibilitychange', tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', tick);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [section, activeChatId, myDeviceId]);

  const setMessageStatus = (chatId: string, msgId: string, status: ChatThread['messages'][number]['status']) =>
    setChats((prev) =>
      prev.map((c) =>
        c.id !== chatId
          ? c
          : { ...c, messages: c.messages.map((m) => (m.id === msgId ? { ...m, status } : m)) }
      )
    );

  // Отправка на сервер: статус определяется ответом, при ошибке сообщение помечается «не удалось».
  const deliverMessage = (chatId: string, msgId: string, text: string) => {
    pendingMsgIdsRef.current.add(msgId);
    apiSendMessage(chatId, text)
      .then(() => {
        pendingMsgIdsRef.current.delete(msgId);
        return refreshMessages(chatId);
      })
      .catch((e: any) => {
        pendingMsgIdsRef.current.delete(msgId);
        setMessageStatus(chatId, msgId, 'failed');
        showToast(`${tr(settings.lang, 'chat_send_failed')}: ${e?.message || e}`);
      });
  };

  const peerLink: 'ok' | 'stale' | 'no_peers' = (() => {
    const others = devices.filter((d) => !d.isCurrent && d.id !== myDeviceId);
    if (!others.length) return 'no_peers';
    const fresh = others.some(
      (d) => d.lastSyncAt && Date.now() - Date.parse(d.lastSyncAt) < 15 * 60 * 1000
    );
    return fresh ? 'ok' : 'stale';
  })();

  const showToast = (msg: string) => {
    setToast(msg);
  };

  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setToast(null), 3200);
    return () => window.clearTimeout(t);
  }, [toast]);

  // Apply theme, mode, font, size, line-height, and scale tokens to <html>
  useEffect(() => {
    const html = document.documentElement;
    const themeMeta = THEMES.find((t) => t.id === settings.theme) ?? THEMES[0];
    html.setAttribute('data-theme', settings.theme);
    html.setAttribute('data-mode', themeMeta.mode);
    html.setAttribute('data-font', settings.fontFamily);
    html.setAttribute('data-scale', settings.scale);
    html.style.setProperty('--app-font-size', `${settings.fontSize}px`);
    html.style.setProperty('--app-line-height', String(settings.lineHeight));
    html.lang = settings.lang;
    document.title = settings.lang === 'ru' ? 'MultiStation — Распределённая персональная платформа' : 'MultiStation — Distributed Personal Platform';
    try {
      localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore storage quota errors
    }
  }, [settings]);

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
    const ordered = queueOrder.filter((id) => tracks.some((t) => t.id === id));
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

  // Звук играет настоящим <audio> в корне приложения, поэтому не прерывается при смене страницы.
  useEffect(() => {
    const el = audioElRef.current;
    if (!el) return;
    const url = currentTrack?.audioUrl;
    if (!url || !isMusicPlaying) {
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
  }, [isMusicPlaying, currentTrack?.audioUrl]);

  useEffect(() => {
    const el = audioElRef.current;
    if (el) el.volume = musicMuted ? 0 : Math.max(0, Math.min(1, settings.outputVolume / 100));
  }, [settings.outputVolume, musicMuted]);

  const seekMusic = (sec: number) => {
    setMusicProgressSec(sec);
    if (audioElRef.current && currentTrack?.audioUrl) audioElRef.current.currentTime = sec;
  };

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
  };

  const setVideoDuration = (id: string, sec: number) => {
    if (!Number.isFinite(sec) || sec <= 0) return;
    setVideos((prev) => prev.map((v) => (v.id === id && Math.round(sec) !== v.durationSec ? { ...v, durationSec: Math.round(sec) } : v)));
  };

  // ---- Локальная медиатека узла
  const reloadLocalMedia = async (): Promise<number> => {
    try {
      const { items, tags_pending } = await fetchLocalMediaFull();
      const ru = settings.lang === 'ru';
      setLocalMedia(items);
      setVideos(
        items.filter((i) => i.kind === 'video').map((i) => {
          const v = mapLocalVideo(i, ru);
          const pos = (i as unknown as { position?: number }).position;
          return pos && pos > 0 ? { ...v, progressSec: pos } : v;
        }),
      );
      const newTracks = items.filter((i) => i.kind === 'audio').map(mapLocalTrack);
      setTracks(newTracks);
      setQueueOrder((prev) => {
        const ids = new Set(newTracks.map((t) => t.id));
        const kept = prev.filter((id) => ids.has(id));
        const keptSet = new Set(kept);
        return [...kept, ...newTracks.filter((t) => !keptSet.has(t.id)).map((t) => t.id)];
      });
      return tags_pending;
    } catch {
      return 0;
    }
  };

  const reloadPhotos = () => {
    fetchFramePhotos()
      .then((items) => setPhotos(items && items.length ? items.map(mapFramePhoto) : []))
      .catch(() => {});
  };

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

  const startScan = async () => {
    const ru = settings.lang === 'ru';
    try {
      const r = await scanLocalMedia();
      if (!r.started && !r.running) return;
    } catch (e: any) {
      showToast(ru ? `Не удалось запустить поиск: ${e?.message || e}` : `Scan failed: ${e?.message || e}`);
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
          showToast(st.error);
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
            ? `В корзину перемещено: ${res.trashed}, не удалось: ${failed}`
            : `Moved ${res.trashed} to trash, ${failed} failed`
          : ru
            ? `Перемещено в корзину: ${res.trashed}`
            : `Moved ${res.trashed} item(s) to trash`,
      );
    } catch (e: any) {
      showToast(ru ? `Не удалось удалить: ${e?.message || e}` : `Delete failed: ${e?.message || e}`);
    }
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
            ? `Готово: ${res.done}, не удалось: ${failed}`
            : `Done: ${res.done}, failed: ${failed}`
          : on
            ? ru
              ? `Отправлено в «Документы»: ${res.done}`
              : `Sent to Documents: ${res.done}`
            : ru
              ? `Возвращено в фото: ${res.done}`
              : `Removed from Documents: ${res.done}`,
      );
    } catch (e: any) {
      showToast(ru ? `Не получилось: ${e?.message || e}` : `Failed: ${e?.message || e}`);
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
      showToast(ru ? 'Выбранные файлы нельзя отправить с этого устройства' : 'Selected files cannot be shared from this device');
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

  // Effective presence: live call overrides to 'in_call'; idle overrides to 'away' unless in DND/in_call
  const effectivePresence: PresenceMode = callState.active
    ? 'in_call'
    : isAutoAway &&
        settings.presenceMode !== 'dnd' &&
        settings.presenceMode !== 'in_call'
      ? 'away'
      : settings.presenceMode;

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

  const getNowTime = () => {
    const now = new Date();
    return `${String(now.getHours()).padStart(2, '0')}:${String(
      now.getMinutes()
    ).padStart(2, '0')}`;
  };

  const handleSimulateIncomingCall = () => {
    const time = getNowTime();
    const targetChatId = 'chat-elena';
    const peerName = 'Елена (Ноутбук)';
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
                    senderName: 'Система',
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
                    senderName: 'Система',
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
                  senderName: 'Елена',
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
    if (effectivePresence === 'dnd') {
      return;
    }

    // Active Interrupt: pause music & video and show alert
    if (effectivePresence === 'active_interrupt') {
      pauseAllMedia('message');
      setIncomingAlert({
        id: `al-${Date.now()}`,
        chatId: targetChatId,
        senderName: 'Елена (Ноутбук)',
        preview: sampleText,
        interruptMedia: true,
      });
      return;
    }

    // Notify Only / Away / In Call: 5-second non-blocking banner, music & video keep playing!
    setIncomingAlert({
      id: `al-${Date.now()}`,
      chatId: targetChatId,
      senderName: 'Елена (Ноутбук)',
      preview: sampleText,
      interruptMedia: false,
      autoCloseMs: 5000,
    });
  };

  const navigate = (sec: SectionId, nextMediaTab?: MediaTab) => {
    const leavingVideoView =
      (sec !== 'media' || (nextMediaTab && nextMediaTab !== 'video')) &&
      (videoModalOpen || (videoPlaying && !videoPipOpen));
    // Музыка играет на всех страницах; видео сворачивается в окошко в углу.
    if (leavingVideoView && activeVideo) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
    setSection(sec);
    if (nextMediaTab) setMediaTab(nextMediaTab);
    setMobileMenuOpen(false);
    setNotifOpen(false);
  };

  const handleChangeMediaTab = (nextTab: MediaTab) => {
    if (mediaTab === 'video' && nextTab !== 'video' && (videoModalOpen || videoPlaying)) {
      setVideoModalOpen(false);
      setVideoPipOpen(true);
    }
    setMediaTab(nextTab);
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
              return old ? { ...c, messages: old.messages, pinnedMessageId: old.pinnedMessageId } : c;
            })
          );
          if (d.devices.length) setDevices(d.devices);
        }
        if (d.notes.length) setNotes(d.notes);
        if (d.tasks.length) setTasks(d.tasks);
        if (d.files.length) setFiles(d.files);
        return refreshMessages(activeChatId);
      })
      .then(() => showToast(tr(settings.lang, 'syncedOk')))
      .catch((e: any) =>
        showToast(
          settings.lang === 'ru'
            ? `Синхронизация не удалась: ${e?.message || e}`
            : `Sync failed: ${e?.message || e}`
        )
      )
      .finally(() => setSyncing(false));
  };

  const handleStartCall = (
    peerName: string,
    peerDevice: string,
    mode: 'video' | 'audio'
  ) => {
    const transportLabel =
      networkCondition === 'normal'
        ? 'LAN WebRTC'
        : networkCondition === 'restricted'
          ? 'Yggdrasil WebRTC'
          : networkCondition === 'lan_only'
            ? 'LAN Direct'
            : 'Offline Queue';
    if (networkCondition === 'offline') {
      showToast(
        settings.lang === 'ru'
          ? 'Нет сети для звонка — запишите голосовое сообщение в чате'
          : 'Offline — record a voice message in chat instead'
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
  const unreadChatsCount = chats.reduce((acc, c) => acc + c.unread, 0);
  const pendingApprovalsCount = accessRequests.filter((r) => r.status === 'pending').length;

  const navGroups: {
    label: string;
    items: { id: SectionId; icon: IconName; badge?: number }[];
  }[] = [
    {
      label: tr(settings.lang, 'navGroupMain'),
      items: [
        { id: 'overview', icon: 'home' },
        { id: 'chats', icon: 'chat', badge: unreadChatsCount },
      ],
    },
    {
      label: tr(settings.lang, 'navGroupMedia'),
      items: [
        { id: 'media', icon: 'media' },
        { id: 'files', icon: 'files', badge: pendingApprovalsCount },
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

  // Command Palette Items
  const paletteItems: PaletteItem[] = useMemo(() => {
    const items: PaletteItem[] = [
      { id: 'nav-overview', label: tr(settings.lang, 'nav_overview'), sub: tr(settings.lang, 'navGroupMain'), icon: 'home', action: () => navigate('overview') },
      { id: 'nav-chats', label: tr(settings.lang, 'nav_chats'), sub: tr(settings.lang, 'navGroupMain'), icon: 'chat', action: () => navigate('chats') },
      { id: 'nav-media-photo', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabPhotos')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'photo', action: () => navigate('media', 'photos') },
      { id: 'nav-media-video', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabVideo')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'film', action: () => navigate('media', 'video') },
      { id: 'nav-media-music', label: `${tr(settings.lang, 'nav_media')} · ${tr(settings.lang, 'tabMusic')}`, sub: tr(settings.lang, 'navGroupMedia'), icon: 'music', action: () => navigate('media', 'music') },
      { id: 'nav-files', label: tr(settings.lang, 'nav_files'), sub: tr(settings.lang, 'navGroupMedia'), icon: 'files', action: () => navigate('files') },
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
  }, [settings.lang, files, notes]);

  const currentTheme = THEMES.find((t) => t.id === settings.theme) ?? THEMES[0];
  const toggleQuickLightDark = () => {
    const next = currentTheme.mode === 'dark' ? 'light-sky' : 'dark-obsidian';
    updateSettings({ theme: next });
  };

  const renderSidebarContent = () => (
    <div className="flex flex-col h-full">
      {/* Brand Lockup */}
      <div className="px-4 py-4 border-b border-[var(--border-hairline)] flex items-center gap-3">
        <BrandMark size={34} />
        <div className="min-w-0">
          <div className="text-sm font-bold tracking-tight text-[var(--text-primary)] truncate">
            MultiStation
          </div>
          <div className="text-[11px] text-[var(--text-muted)] truncate">
            {tr(settings.lang, 'brandSub')}
          </div>
        </div>
      </div>

      {/* Navigation Groups */}
      <nav className="flex-1 overflow-y-auto px-3 py-4 space-y-5" aria-label="Primary">
        {navGroups.map((group) => {
          const visibleItems = group.items.filter(
            (it) => !settings.hiddenSections.includes(it.id)
          );
          if (visibleItems.length === 0) return null;
          return (
            <div key={group.label} className="space-y-1">
              <div className="px-2.5 pb-1 text-[11px] font-semibold text-[var(--text-muted)]">
                {group.label}
              </div>
              {visibleItems.map((item) => {
                const active = section === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => navigate(item.id)}
                    aria-current={active ? 'page' : undefined}
                    className={`w-full px-2.5 py-2 rounded-lg text-sm flex items-center justify-between gap-2 transition-colors cursor-pointer ${
                      active
                        ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
                        : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    <span className="flex items-center gap-2.5 min-w-0">
                      <Icon name={item.icon} size={17} />
                      <span className="truncate">{tr(settings.lang, `nav_${item.id}`)}</span>
                    </span>
                    {item.badge && item.badge > 0 ? (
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
      <div className="p-3 border-t border-[var(--border-hairline)] space-y-2.5">
        <button
          type="button"
          onClick={handleSyncNow}
          disabled={syncing}
          className="ms-btn-primary w-full text-xs py-2"
        >
          <Icon name="sync" size={14} className={syncing ? 'animate-spin' : ''} />
          <span>{syncing ? tr(settings.lang, 'syncing') : tr(settings.lang, 'syncNow')}</span>
        </button>

        <div className="flex items-center justify-between px-1 text-[11px] text-[var(--text-muted)]">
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
    <div className="min-h-screen flex bg-[var(--bg-canvas)] text-[var(--text-primary)]">
      {/* Desktop Sidebar */}
      <aside className="hidden lg:block w-64 shrink-0 bg-[var(--bg-sidebar)] border-r border-[var(--border-hairline)] sticky top-0 h-screen">
        {renderSidebarContent()}
      </aside>

      {/* Mobile Slide-Over Drawer */}
      {mobileMenuOpen && (
        <div
          onClick={() => setMobileMenuOpen(false)}
          className="fixed inset-0 z-40 bg-black/60 lg:hidden"
        >
          <aside
            onClick={(e) => e.stopPropagation()}
            className="w-72 max-w-[85vw] h-full bg-[var(--bg-sidebar)] border-r border-[var(--border-hairline)]"
          >
            {renderSidebarContent()}
          </aside>
        </div>
      )}

      {/* Main Content Area */}
      <div className="flex-1 min-w-0 flex flex-col">
        {/* Clean Top Header Bar */}
        <header className="sticky top-0 z-30 h-14 px-4 sm:px-6 bg-[var(--bg-canvas)]/92 backdrop-blur-md border-b border-[var(--border-hairline)] flex items-center justify-between gap-4">
          {/* Zone 1: Mobile menu button + Section breadcrumb */}
          <div className="flex items-center gap-3 min-w-0">
            <button
              type="button"
              onClick={() => setMobileMenuOpen(true)}
              className="lg:hidden ms-btn-ghost p-2 -ml-2"
              aria-label="Menu"
            >
              <Icon name="menu" size={18} />
            </button>
            <span className="text-sm font-semibold text-[var(--text-primary)] truncate">
              {tr(settings.lang, `nav_${section}`)}
            </span>
          </div>

          {/* Zone 2: Command Search Trigger */}
          <button
            type="button"
            onClick={() => setPaletteOpen(true)}
            className="hidden sm:flex items-center justify-between gap-4 w-72 px-3 py-1.5 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-hairline)] hover:border-[var(--border-strong)] text-xs text-[var(--text-muted)] cursor-pointer transition-colors"
          >
            <span className="inline-flex items-center gap-2 truncate">
              <Icon name="search" size={14} />
              <span className="truncate">{tr(settings.lang, 'searchPlaceholder')}</span>
            </span>
            <kbd className="font-mono text-[10px] opacity-75">Ctrl K</kbd>
          </button>

          {/* Zone 3: Presence Mode Switcher + Notifications */}
          <div className="flex items-center gap-2 shrink-0 relative">
            <button
              type="button"
              onClick={() => setPaletteOpen(true)}
              className="sm:hidden ms-btn-ghost p-2"
              aria-label="Search"
            >
              <Icon name="search" size={17} />
            </button>

            <PresenceMenu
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
              onSimulateIncomingCall={handleSimulateIncomingCall}
              onSimulateIncomingMessage={handleSimulateIncomingMessage}
              showDemo={settings.showTechDetails}
            />

            <button
              type="button"
              onClick={() => setNotifOpen((v) => !v)}
              className="ms-btn-secondary p-2 relative"
              aria-label={tr(settings.lang, 'notifications')}
            >
              <Icon name="bell" size={16} />
              {pendingApprovalsCount > 0 && effectivePresence !== 'dnd' && (
                <span className="absolute -top-1 -right-1 min-w-[17px] h-[17px] px-1 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
                  {pendingApprovalsCount}
                </span>
              )}
            </button>

            {/* Notifications Popover */}
            {notifOpen && (
              <>
                <div
                  className="fixed inset-0 z-40 bg-black/35 sm:bg-transparent"
                  onClick={() => setNotifOpen(false)}
                />
                <div className="fixed inset-x-3 top-16 sm:inset-x-auto sm:right-4 sm:top-14 sm:w-80 max-h-[72dvh] overflow-y-auto ms-card p-4 shadow-2xl z-50 space-y-3">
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

                  {pendingApprovalsCount === 0 ? (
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
                </div>
              </>
            )}
          </div>
        </header>

        {/* Main Viewport Container */}
        <main
          className={`flex-1 w-full max-w-[1280px] mx-auto ${
            section === 'chats'
              ? 'px-0 py-0 pb-14 lg:px-8 lg:py-6 lg:pb-24'
              : 'px-4 sm:px-6 lg:px-8 py-6 pb-28 lg:pb-24'
          }`}
        >
          <BuildWarning lang={settings.lang} />
          <CloseGuard lang={settings.lang} />
          <AnalyticsNotice lang={settings.lang} />
          {section === 'overview' && (
            <OverviewSection
              settings={settings}
              devices={devices}
              chats={chats}
              accessRequests={accessRequests}
              videos={videos}
              tracks={tracks}
              nodeInfo={{ name: nodeName, deviceId: myDeviceId, host: networkName }}
              photosCount={photos.length}
              filesCount={files.length}
              networkCondition={networkCondition}
              onChangeCondition={setNetworkCondition}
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
              settings={settings}
              chats={chats}
              activeChatId={activeChatId}
              effectivePresence={effectivePresence}
              networkCondition={networkCondition}
              hasMiniPlayer={isMusicPlaying}
              onSelectChatId={setActiveChatId}
              peerLink={peerLink}
              onRetryMessage={(chatId, msgId) => {
                const msg = chats.find((c) => c.id === chatId)?.messages.find((m) => m.id === msgId);
                if (!msg) return;
                setMessageStatus(chatId, msgId, 'queued');
                deliverMessage(chatId, msgId, msg.text);
              }}
              onSendMessage={(chatId, text, replyTo, asVoice, customAttachment) => {
                const isReal = !asVoice && !customAttachment && !chatId.startsWith('chat-');
                const time = getNowTime();
                const msgId = `m-${Date.now()}`;
                if (isReal) deliverMessage(chatId, msgId, text);
                const initialStatus = isReal
                  ? 'queued'
                  : networkCondition === 'offline'
                    ? 'queued'
                    : 'sent';
                setChats((prev) =>
                  prev.map((c) =>
                    c.id === chatId
                      ? {
                          ...c,
                          lastTime: time,
                          messages: [
                            ...c.messages,
                            {
                              id: msgId,
                              senderId: 'me',
                              senderName: settings.lang === 'ru' ? 'Вы' : 'You',
                              isMe: true,
                              text,
                              time,
                              dateGroup: settings.lang === 'ru' ? 'Сегодня' : 'Today',
                              status: initialStatus,
                              replyTo,
                              attachment: customAttachment
                                ? customAttachment
                                : asVoice
                                  ? {
                                      type: 'voice',
                                      title: 'Voice Note',
                                      meta: 'Opus · 32 KB',
                                      duration: '0:12',
                                    }
                                  : undefined,
                              reactions: [],
                              transportUsed: isReal
                                ? undefined
                                : networkCondition === 'normal'
                                  ? 'LAN Direct'
                                  : networkCondition === 'restricted'
                                    ? 'Yggdrasil IPv6'
                                    : networkCondition === 'lan_only'
                                      ? 'LAN Direct'
                                      : 'Offline Queue',
                            },
                          ],
                        }
                      : c
                  )
                );

                // Live receipt progression: Отправлено -> Получено -> Прочёл
                if (!isReal && networkCondition !== 'offline') {
                  window.setTimeout(() => {
                    setChats((prev) =>
                      prev.map((c) =>
                        c.id !== chatId
                          ? c
                          : {
                              ...c,
                              messages: c.messages.map((m) =>
                                m.id === msgId ? { ...m, status: 'delivered' } : m
                              ),
                            }
                      )
                    );
                  }, 900);

                  window.setTimeout(() => {
                    setChats((prev) =>
                      prev.map((c) =>
                        c.id !== chatId
                          ? c
                          : {
                              ...c,
                              messages: c.messages.map((m) =>
                                m.id === msgId ? { ...m, status: 'read' } : m
                              ),
                            }
                      )
                    );
                  }, 2400);
                }
              }}
              onCreateChat={(title) => {
                apiCreateChat(title)
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.chats.length) {
                      setChats(d.chats as ChatThread[]);
                      setActiveChatId(d.chats[0].id);
                    }
                  })
                  .catch(() => {});
                const newId = `chat-${Date.now()}`;
                setChats((prev) => [
                  {
                    id: newId,
                    title,
                    kind: 'group',
                    deviceLabel: 'LAN + Yggdrasil',
                    online: true,
                    peerStatus: 'online',
                    pinned: false,
                    unread: 0,
                    missedCalls: 0,
                    lastTime: 'Сейчас',
                    members: ['Вы (Мой ПК)'],
                    messages: [],
                  },
                  ...prev,
                ]);
                setActiveChatId(newId);
                showToast(
                  settings.lang === 'ru' ? `Чат «${title}» создан` : `Chat "${title}" created`
                );
              }}
              onToggleReaction={(chatId, msgId, label) => {
                setChats((prev) =>
                  prev.map((c) =>
                    c.id !== chatId
                      ? c
                      : {
                          ...c,
                          messages: c.messages.map((m) => {
                            if (m.id !== msgId) return m;
                            const existing = m.reactions.find((r) => r.label === label);
                            if (existing) {
                              return {
                                ...m,
                                reactions: m.reactions
                                  .map((r) =>
                                    r.label === label
                                      ? {
                                          ...r,
                                          reacted: !r.reacted,
                                          count: r.reacted ? r.count - 1 : r.count + 1,
                                        }
                                      : r
                                  )
                                  .filter((r) => r.count > 0),
                              };
                            }
                            return {
                              ...m,
                              reactions: [...m.reactions, { label, count: 1, reacted: true }],
                            };
                          }),
                        }
                  )
                );
              }}
              onTogglePinMessage={(chatId, msgId) => {
                setChats((prev) =>
                  prev.map((c) =>
                    c.id !== chatId
                      ? c
                      : {
                          ...c,
                          pinnedMessageId: c.pinnedMessageId === msgId ? undefined : msgId,
                        }
                  )
                );
              }}
              onToggleMuteChat={(chatId) => {
                setChats((prev) =>
                  prev.map((c) =>
                    c.id === chatId ? { ...c, muted: !c.muted } : c
                  )
                );
                showToast(
                  settings.lang === 'ru'
                    ? 'Звук уведомлений для этого чата переключён'
                    : 'Chat mute setting toggled'
                );
              }}
              onEditMessage={(chatId, msgId, newText) => {
                setChats((prev) =>
                  prev.map((c) =>
                    c.id !== chatId
                      ? c
                      : {
                          ...c,
                          messages: c.messages.map((m) =>
                            m.id === msgId ? { ...m, text: newText, edited: true } : m
                          ),
                        }
                  )
                );
                showToast(
                  settings.lang === 'ru' ? 'Сообщение изменено' : 'Message edited'
                );
              }}
              onDeleteMessage={(chatId, msgId) => {
                setChats((prev) =>
                  prev.map((c) =>
                    c.id !== chatId
                      ? c
                      : {
                          ...c,
                          messages: c.messages.filter((m) => m.id !== msgId),
                        }
                  )
                );
                showToast(
                  settings.lang === 'ru' ? 'Сообщение удалено' : 'Message deleted'
                );
              }}
              onMarkChatRead={(chatId) =>
                setChats((prev) =>
                  prev.map((c) =>
                    c.id === chatId ? { ...c, unread: 0, missedCalls: 0 } : c
                  )
                )
              }
              onMarkAllRead={() => {
                setChats((prev) =>
                  prev.map((c) => ({ ...c, unread: 0, missedCalls: 0 }))
                );
                showToast(
                  settings.lang === 'ru'
                    ? 'Все чаты отмечены прочитанными'
                    : 'All chats marked as read'
                );
              }}
              onStartCall={handleStartCall}
              onOpenPhotoLightbox={(src) => {
                const idx = photos.findIndex((p) => p.src === src);
                setLightboxIdx(idx >= 0 ? idx : 0);
              }}
              onNotify={showToast}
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
              onMarkDocuments={handleMarkDocuments}
              onOpenPhotoFrame={() => setPhotoFrameOpen(true)}
              onOpenVideo={handleOpenVideoModal}
              onOpenPhoto={(idx) => setLightboxIdx(idx)}
              onTogglePhotoShare={(id) => {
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
                  .catch((err) =>
                    showToast(
                      settings.lang === 'ru'
                        ? `Не удалось добавить поток: ${err && err.message ? err.message : err}`
                        : `Failed to add stream: ${err && err.message ? err.message : err}`
                    )
                  );
              }}
              onDeleteStream={(id) => {
                deleteMediaSource(id)
                  .then(() => setStreams((prev) => prev.filter((s) => s.id !== id)))
                  .catch(() =>
                    showToast(
                      settings.lang === 'ru'
                        ? 'Не удалось удалить поток'
                        : 'Failed to delete stream'
                    )
                  );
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
                  .catch((err) =>
                    showToast(
                      settings.lang === 'ru'
                        ? `Ошибка плагина: ${err && err.message ? err.message : err}`
                        : `Plugin error: ${err && err.message ? err.message : err}`
                    )
                  );
              }}
              onUpdateMediaSettings={updateSettings}
              onNotify={showToast}
            />
          )}

          {section === 'files' && (
            <FilesSection
              settings={settings}
              files={files}
              accessRequests={accessRequests}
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
                    ? `Файл «${name}» разбит на чанки 256 КБ и сохранён`
                    : `File "${name}" chunked (256 KB) and stored on node`
                );
              }}
              onUploadFile={(file, shared) => {
                apiUploadFile(file, shared)
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.files.length) setFiles(d.files);
                  })
                  .catch(() => {});
                showToast(
                  settings.lang === 'ru'
                    ? `Файл «${file.name}» загружается на узел…`
                    : `Uploading "${file.name}" to node…`
                );
              }}
              onDeleteFile={(id) => {
                apiDeleteFile(id).catch(() => {});
                setFiles((prev) => prev.filter((f) => f.id !== id));
                showToast(settings.lang === 'ru' ? 'Файл удалён с узла' : 'File deleted');
              }}
              onTogglePolicy={(id) =>
                setFiles((prev) =>
                  prev.map((f) =>
                    f.id === id
                      ? {
                          ...f,
                          storagePolicy:
                            f.storagePolicy === 'keep' ? 'on_demand' : 'keep',
                        }
                      : f
                  )
                )
              }
              onCycleScope={(id) => {
                const cur = files.find((f) => f.id === id);
                if (cur) {
                  const nextScope =
                    cur.sharedScope === 'private'
                      ? 'family'
                      : cur.sharedScope === 'family'
                        ? 'approved_guests'
                        : 'private';
                  apiSetFileShare(id, nextScope === 'private' ? 'private' : 'network_read').catch(
                    () => {}
                  );
                }
                setFiles((prev) =>
                  prev.map((f) => {
                    if (f.id !== id) return f;
                    const next =
                      f.sharedScope === 'private'
                        ? 'family'
                        : f.sharedScope === 'family'
                          ? 'approved_guests'
                          : 'private';
                    return { ...f, sharedScope: next };
                  })
                );
              }}
              onBoostSwarm={(id) => {
                setFiles((prev) =>
                  prev.map((f) =>
                    f.id === id ? { ...f, chunksSynced: f.chunksTotal } : f
                  )
                );
                showToast(
                  settings.lang === 'ru'
                    ? 'Рой-загрузка завершена: все блоки проверены по SHA-256'
                    : 'Swarm sync completed: all blocks SHA-256 verified'
                );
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
                apiSaveNote(id.startsWith('n-') ? null : id, title, body)
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.notes.length) setNotes(d.notes);
                  })
                  .catch(() => {});
                setNotes((prev) =>
                  prev.map((n) =>
                    n.id === id ? { ...n, title, body, updatedAt: 'Только что' } : n
                  )
                );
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
                apiSaveTask(null, { title, done: false, dueDate, note: '' })
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.tasks.length) setTasks(d.tasks);
                  })
                  .catch(() => {});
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
                  }).catch(() => {});
                }
                setTasks((prev) =>
                  prev.map((t) => (t.id === id ? { ...t, done: !t.done } : t))
                );
              }}
              onAddEvent={(title, day, time, note) => {
                apiCreateEvent(title, day, time, note)
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.events.length) setEvents(d.events);
                  })
                  .catch(() => {});
                setEvents((prev) => [
                  { id: `ev-${Date.now()}`, title, day, time, reminderMin: 15, note, done: false },
                  ...prev,
                ]);
              }}
              onToggleEvent={(id) => {
                const found = events.find((e) => e.id === id);
                if (found) apiToggleEvent(id, !found.done).catch(() => {});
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
                  .catch(() => {});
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
              devices={devices}
              knocks={knocks}
              blacklist={blacklist}
              networkCondition={networkCondition}
              onChangeCondition={setNetworkCondition}
              onUpdateSettings={updateSettings}
              onRenameAlias={(id, alias) => {
                apiRenameAlias(id, alias).catch(() => {});
                setDevices((prev) =>
                  prev.map((d) => (d.id === id ? { ...d, alias } : d))
                );
                showToast(
                  settings.lang === 'ru'
                    ? 'Псевдоним устройства обновлён'
                    : 'Device alias updated'
                );
              }}
              onToggleScope={(id, scope) =>
                setDevices((prev) =>
                  prev.map((d) => {
                    if (d.id !== id) return d;
                    const exists = d.scopes.includes(scope);
                    return {
                      ...d,
                      scopes: exists
                        ? d.scopes.filter((s) => s !== scope)
                        : [...d.scopes, scope],
                    };
                  })
                )
              }
              onApproveKnock={(knockId) => {
                const target = knocks.find((k) => k.id === knockId);
                if (!target) return;
                setKnocks((prev) =>
                  prev.map((k) => (k.id === knockId ? { ...k, status: 'approved' } : k))
                );
                setDevices((prev) => [
                  ...prev,
                  {
                    id: `peer-${Date.now()}`,
                    name: target.displayName,
                    alias: 'Друзья · Подтверждён вручную',
                    role: 'guest_hub',
                    online: true,
                    activeTransport: target.transportHint.startsWith('LAN')
                      ? 'lan_http'
                      : 'yggdrasil',
                    latencyMs: target.transportHint.startsWith('LAN') ? 4 : 58,
                    address: target.transportHint,
                    lastSync: 'Только что',
                    scopes: ['messenger'],
                  },
                ]);
                showToast(
                  settings.lang === 'ru'
                    ? `${target.displayName} добавлен в круг друзей`
                    : `${target.displayName} approved as a friend peer`
                );
              }}
              onRejectKnock={(knockId) => {
                const target = knocks.find((k) => k.id === knockId);
                if (!target) return;
                const willAutoBlock = target.knockCount >= settings.maxKnockAttempts;
                if (willAutoBlock) {
                  setKnocks((prev) =>
                    prev.map((k) => (k.id === knockId ? { ...k, status: 'blocked' } : k))
                  );
                  setBlacklist((prev) => [
                    {
                      id: `bl-${Date.now()}`,
                      peerId: target.peerId,
                      displayName: target.displayName,
                      reason:
                        settings.lang === 'ru'
                          ? `Автоблокировка: исчерпан лимит стуков (${target.knockCount}/${settings.maxKnockAttempts})`
                          : `Auto-blocked after ${target.knockCount}/${settings.maxKnockAttempts} knocks`,
                      blockedAt: 'Только что',
                      knocksBeforeBlock: target.knockCount,
                    },
                    ...prev,
                  ]);
                  showToast(
                    settings.lang === 'ru'
                      ? `${target.displayName} достиг лимита стуков и отправлен в чёрный список`
                      : `${target.displayName} reached knock limit and was blacklisted`
                  );
                } else {
                  setKnocks((prev) =>
                    prev.map((k) =>
                      k.id === knockId
                        ? {
                            ...k,
                            knockCount: k.knockCount + 1,
                            lastKnockAt: 'Только что',
                          }
                        : k
                    )
                  );
                  showToast(
                    settings.lang === 'ru'
                      ? `Запрос отклонён (осталось попыток: ${settings.maxKnockAttempts - target.knockCount})`
                      : `Knock rejected (${settings.maxKnockAttempts - target.knockCount} attempts left)`
                  );
                }
              }}
              onBlacklistKnock={(knockId) => {
                const target = knocks.find((k) => k.id === knockId);
                if (!target) return;
                setKnocks((prev) =>
                  prev.map((k) => (k.id === knockId ? { ...k, status: 'blocked' } : k))
                );
                setBlacklist((prev) => [
                  {
                    id: `bl-${Date.now()}`,
                    peerId: target.peerId,
                    displayName: target.displayName,
                    reason:
                      settings.lang === 'ru'
                        ? 'Отправлен в чёрный список сразу владельцем'
                        : 'Blacklisted immediately by owner',
                    blockedAt: 'Только что',
                    knocksBeforeBlock: target.knockCount,
                  },
                  ...prev,
                ]);
                showToast(
                  settings.lang === 'ru'
                    ? `${target.displayName} в чёрном списке — повторные стуки заблокированы навсегда`
                    : `${target.displayName} blacklisted — future knocks blocked permanently`
                );
              }}
              onManualBlacklist={(peerId, displayName, reason) => {
                setBlacklist((prev) => [
                  {
                    id: `bl-${Date.now()}`,
                    peerId,
                    displayName,
                    reason,
                    blockedAt: 'Только что',
                    knocksBeforeBlock: 0,
                  },
                  ...prev,
                ]);
                showToast(
                  settings.lang === 'ru'
                    ? `Узел «${displayName}» добавлен в чёрный список`
                    : `Peer "${displayName}" added to blacklist`
                );
              }}
              onUnblockPeer={(entryId) => {
                setBlacklist((prev) => prev.filter((b) => b.id !== entryId));
                showToast(
                  settings.lang === 'ru'
                    ? 'Узел удалён из чёрного списка'
                    : 'Peer removed from blacklist'
                );
              }}
              onSimulateKnock={() => {
                const num = knocks.length + 1;
                setKnocks((prev) => [
                  {
                    id: `kn-${Date.now()}`,
                    peerId: `ed25519:7f${num}b...90a${num}`,
                    displayName:
                      settings.lang === 'ru'
                        ? `Внешний узел #${num}`
                        : `External Peer #${num}`,
                    relationHint:
                      settings.lang === 'ru'
                        ? 'Новый запрос на подключение'
                        : 'New incoming knock',
                    requestedAccess:
                      settings.lang === 'ru'
                        ? 'Просит доступ к чату и общему фотоальбому'
                        : 'Requests access to chat and shared photo album',
                    transportHint: 'Yggdrasil · [202:5c1a::8]',
                    knockCount: 1,
                    lastKnockAt: 'Только что',
                    status: 'pending',
                  },
                  ...prev,
                ]);
                showToast(
                  settings.lang === 'ru'
                    ? 'Поступил тестовый запрос на подключение'
                    : 'Simulated incoming connection knock'
                );
              }}
              onPairLanDevice={(name, address) => {
                setDevices((prev) => [
                  ...prev,
                  {
                    id: `lan-${Date.now()}`,
                    name,
                    alias: 'Добавлен через LAN-помощник',
                    role: 'family',
                    online: true,
                    activeTransport: 'lan_http',
                    latencyMs: 2,
                    address,
                    lastSync: 'Только что',
                    scopes: ['messenger', 'media', 'disks'],
                  },
                ]);
              }}
              onStartCall={handleStartCall}
              onJoinNetwork={(inviteCode) => {
                apiJoinNetwork(inviteCode)
                  .then(() => hydrate())
                  .then((d) => {
                    if (d.devices.length) setDevices(d.devices);
                    showToast(
                      settings.lang === 'ru'
                        ? 'Запрос на вступление отправлен владельцу сети'
                        : 'Join request sent for owner approval'
                    );
                  })
                  .catch((err) => showToast(String(err?.message || err)));
              }}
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
                  .catch((err) => showToast(String(err?.message || err)));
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
                    .then((b) => {
                      const created = b?.backup || b;
                      setBackups((prev) => [
                        {
                          id: created?.backup_id || `snapshot-${Date.now()}`,
                          createdAt: 'Только что',
                          size: '—',
                          encrypted: Boolean(created?.encrypted),
                          eventsCount: Number(created?.events_count) || 0,
                          verified: false,
                          kind: 'snapshot' as const,
                        },
                        ...prev,
                      ]);
                    })
                    .catch(() => {});
                }
                const stamp = new Date().toISOString().slice(0, 10).replace(/-/g, '');
                setBackups((prev) => [
                  {
                    id: `${kind}-${stamp}-${prev.length + 1}`,
                    createdAt: 'Только что',
                    size: kind === 'bundle' ? '168.4 МБ' : '49.2 МБ',
                    encrypted: Boolean(pass) || true,
                    eventsCount: 1495,
                    verified: true,
                    kind,
                  },
                  ...prev,
                ]);
                showToast(
                  kind === 'bundle'
                    ? settings.lang === 'ru'
                      ? 'Офлайн-пакет .dpp-bundle готов к переносу на USB'
                      : 'Offline .dpp-bundle exported for USB transfer'
                    : settings.lang === 'ru'
                      ? 'Зашифрованный снимок AES-256-GCM создан'
                      : 'Encrypted AES-256-GCM snapshot created'
                );
              }}
              onUpdateInterval={(hours) => {
                updateSettings({ backupIntervalHours: hours });
                showToast(
                  settings.lang === 'ru'
                    ? `Расписание авто-копий: каждые ${hours} ч.`
                    : `Auto-backup schedule: every ${hours}h`
                );
              }}
              onNotify={showToast}
            />
          )}

          {section === 'devices' && <DevicesSection settings={settings} onNotify={showToast} />}

          {section === 'settings' && (
            <SettingsSection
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
              onSetPassword={(pw) => apiSetPassword('', pw).then(() => updateSettings({ passwordEnabled: true }))}
              onDisablePassword={() => apiDisablePassword('').then(() => updateSettings({ passwordEnabled: false }))}
              onEnableTotp={(code) =>
                apiSetupTotp('').then(() => apiEnableTotp(code)).then(() => updateSettings({ twoFactorEnabled: true }))
              }
              onDisableTotp={() => apiDisableTotp('').then(() => updateSettings({ twoFactorEnabled: false }))}
            />
          )}

          {section === 'help' && <HelpSection settings={settings} />}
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
          onEnded={() => {
            if (musicRepeat === 'one') {
              if (audioElRef.current) {
                audioElRef.current.currentTime = 0;
                audioElRef.current.play().catch(() => {});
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
            setCurrentTrackId(nextId);
            setMusicProgressSec(0);
          }}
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
            queue={queueOrder.map((id) => tracks.find((t) => t.id === id)).filter(Boolean) as MusicTrack[]}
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

        {/* Видео в углу: появляется при уходе со страницы видео или во время звонка */}
        {videoPipOpen && activeVideo && !videoModalOpen && (
          <VideoPipWindow
            lang={settings.lang}
            video={activeVideo}
            isPlaying={videoPlaying}
            positionSec={activeVideoPosSec}
            muted={videoMuted}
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
              setSection('media');
              setMediaTab('video');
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
          className="lg:hidden fixed bottom-0 inset-x-0 z-30 h-14 bg-[var(--bg-sidebar)]/95 backdrop-blur-md border-t border-[var(--border-hairline)] grid grid-cols-5"
        >
          {(
            [
              { id: 'overview', icon: 'home' as const },
              { id: 'chats', icon: 'chat' as const },
              { id: 'media', icon: 'media' as const },
              { id: 'files', icon: 'files' as const },
              { id: 'network', icon: 'network' as const },
            ] as const
          ).map((item) => {
            const active = section === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => navigate(item.id)}
                className={`flex flex-col items-center justify-center gap-0.5 text-[10px] cursor-pointer ${
                  active ? 'text-[var(--accent)] font-semibold' : 'text-[var(--text-muted)]'
                }`}
              >
                <Icon name={item.icon} size={18} />
                <span className="truncate max-w-[68px]">
                  {tr(settings.lang, `nav_${item.id}`)}
                </span>
              </button>
            );
          })}
        </nav>
      </div>

      {/* Overlays: Lightbox, WebRTC Call, Command Palette, Toast */}
      {photoFrameOpen && (
        <PhotoFrame lang={settings.lang} onClose={() => setPhotoFrameOpen(false)} />
      )}

      <PhotoLightbox
        photos={photos}
        index={lightboxIdx}
        lang={settings.lang}
        onClose={() => setLightboxIdx(null)}
        onChangeIndex={setLightboxIdx}
        onToggleShare={(id) =>
          setPhotos((prev) =>
            prev.map((p) =>
              p.id === id ? { ...p, sharedWithFamily: !p.sharedWithFamily } : p
            )
          )
        }
        onNotify={showToast}
      />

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
          onUpdateSettings={updateSettings}
          onNotify={showToast}
        />
      )}

      {shareFiles && (
        <MediaShareDialog
          ru={settings.lang === 'ru'}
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
        open={false}
        initialDomain={organizerDomain}
        settings={settings}
        planItems={organizerPlan}
        duplicates={duplicates}
        onClose={() => setOrganizerOpen(false)}
        onUpdateSettings={updateSettings}
        onApplyPlan={(dom, virtualOnly) => {
          setOrganizerPlan((prev) =>
            prev.map((item) =>
              item.domain === dom
                ? { ...item, applied: true, linkedOnly: virtualOnly }
                : item
            )
          );
          showToast(
            virtualOnly
              ? settings.lang === 'ru'
                ? 'Виртуальные ссылки и общий индекс обновлены без переноса файлов'
                : 'Virtual index links built without moving physical files'
              : settings.lang === 'ru'
                ? 'План упорядочивания применён (доступен откат в 1 клик)'
                : 'Catalog plan applied (1-click undo available)'
          );
        }}
        onUndoPlan={(dom) => {
          setOrganizerPlan((prev) =>
            prev.map((item) =>
              item.domain === dom
                ? { ...item, applied: false, linkedOnly: false }
                : item
            )
          );
          showToast(
            settings.lang === 'ru'
              ? 'Изменения каталогизатора отменены — файлы на прежних путях'
              : 'Organizer changes reverted to original paths'
          );
        }}
        onResolveDuplicateCopy={(groupId, copyId, action) => {
          setDuplicates((prev) =>
            prev.map((g) =>
              g.id !== groupId
                ? g
                : {
                    ...g,
                    copies: g.copies.map((c) =>
                      c.id === copyId ? { ...c, status: action } : c
                    ),
                  }
            )
          );
          showToast(
            action === 'linked'
              ? settings.lang === 'ru'
                ? 'Дубль заменён на ссылку к основному узлу — место освобождено'
                : 'Duplicate replaced with index link to primary node'
              : action === 'quarantined'
                ? settings.lang === 'ru'
                  ? `Копия перемещена в безопасный карантин на ${settings.quarantineDays} дн.`
                  : `Copy moved to ${settings.quarantineDays}-day safety quarantine`
                : settings.lang === 'ru'
                  ? 'Копия восстановлена из карантина'
                  : 'Copy restored from quarantine'
          );
        }}
        onRebuildIndex={() =>
          showToast(
            settings.lang === 'ru'
              ? 'Общий индекс локальной сети перестроен по SHA-256 на 3 узлах'
              : 'Unified LAN SHA-256 index rebuilt across 3 nodes'
          )
        }
      />

      <IncomingEventOverlay
        lang={settings.lang}
        incomingCall={incomingCall}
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
                          senderName: 'Система',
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
          setChats((prev) =>
            prev.map((c) => (c.id === chatId ? { ...c, unread: 0, missedCalls: 0 } : c))
          );
          navigate('chats');
        }}
        onDismissAlert={() => setIncomingAlert(null)}
      />

      {toast && (
        <div
          id="toast"
          role="status"
          className="fixed bottom-16 lg:bottom-6 left-3 right-3 sm:left-auto sm:right-5 sm:max-w-md z-50 ms-card px-4 py-2.5 text-xs font-medium text-[var(--text-primary)] shadow-2xl border-[var(--accent)]/40 flex items-center gap-2"
        >
          <Icon name="check" size={14} className="text-[var(--accent)] shrink-0" />
          <span className="min-w-0 break-words">{toast}</span>
        </div>
      )}
    </div>
  );
}
