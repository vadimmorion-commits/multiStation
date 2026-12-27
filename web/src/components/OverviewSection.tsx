import React from 'react';
import {
  AccessRequest,
  AppSettings,
  ChatThread,
  MediaTab,
  MusicTrack,
  NetworkCondition,
  NetworkDevice,
  SectionId,
  VideoItem,
} from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { VideoThumb } from './VideoThumb';
import { SHOW_ACCESS_REQUESTS, SHOW_CALLS } from '../lib/hiddenFeatures';
import { planTransportRoute } from '../data/transports';
import { nodeApi } from '../api';
import { ConditionSource, detectedLabel, formatCheckTime } from '../lib/netcond';

interface DashWidget {
  id: string;
  w: number;
}
const FALLBACK_WIDGETS: DashWidget[] = [
  { id: 'network', w: 12 },
  { id: 'media', w: 7 },
  { id: 'access_requests', w: 5 },
  { id: 'devices', w: 5 },
];

/** Плитка «Запросы доступа» пуста, пока заявок нет в API узла: скрываем её тем же признаком. */
const withoutHiddenWidgets = (list: DashWidget[]): DashWidget[] =>
  SHOW_ACCESS_REQUESTS ? list : list.filter((w) => w.id !== 'access_requests');

interface OverviewSectionProps {
  settings: AppSettings;
  devices: NetworkDevice[];
  chats: ChatThread[];
  accessRequests: AccessRequest[];
  videos: VideoItem[];
  tracks: MusicTrack[];
  photosCount: number;
  filesCount: number;
  networkCondition: NetworkCondition;
  /** Откуда взято состояние: ручной выбор или проверка сети на узле (с временем проверки). */
  conditionSource?: ConditionSource;
  onChangeCondition: (cond: NetworkCondition) => void;
  onNavigate: (sec: SectionId, mediaTab?: MediaTab) => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  onResolveRequest: (id: string, decision: 'approved' | 'denied') => void;
  onPlayTrack: (trackId: string) => void;
  onOpenVideo: (videoId: string) => void;
  nodeInfo?: { name?: string | null; deviceId?: string | null; host?: string | null };
}

export const OverviewSection: React.FC<OverviewSectionProps> = ({
  settings,
  devices,
  chats,
  accessRequests,
  videos,
  tracks,
  photosCount,
  filesCount,
  networkCondition,
  conditionSource = { kind: 'manual' },
  onChangeCondition,
  onNavigate,
  onStartCall,
  onResolveRequest,
  onPlayTrack,
  onOpenVideo,
  nodeInfo,
}) => {
  const localNode = nodeInfo || {};
  const nodeName = localNode.name || (settings.lang === 'ru' ? 'Этот компьютер' : 'This computer');
  const nodeHost =
    localNode.host ||
    (typeof window !== 'undefined' ? window.location.host : '');
  const primaryChat = chats[0];
  const primaryDevice = devices.find((d) => d.online && !d.isCurrent) || devices.find((d) => !d.isCurrent);
  const { lang, showTechDetails } = settings;
  const unreadTotal = chats.reduce((acc, c) => acc + c.unread, 0);
  const pendingRequests = accessRequests.filter((r) => r.status === 'pending');
  const onlineDevices = devices.filter((d) => d.online).length;
  const detectedByNode = conditionSource.kind === 'detected';
  // Канал по ручному состоянию — только для симулятора; для определённого узлом состояния конкретный канал не выдумываем.
  const primaryRoute = planTransportRoute('text', networkCondition)[0];
  const featuredVideo = videos.find((v) => v.progressSec > 0) ?? videos[0];
  const featuredTrack = tracks[0];

  const conditionOptions: { id: NetworkCondition; label: string }[] = [
    { id: 'normal', label: tr(lang, 'condNormal') },
    { id: 'restricted', label: tr(lang, 'condRestricted') },
    { id: 'lan_only', label: tr(lang, 'condLanOnly') },
    { id: 'offline', label: tr(lang, 'condOffline') },
  ];

  const progressPct =
    featuredVideo && featuredVideo.durationSec > 0
      ? Math.min(100, Math.round((featuredVideo.progressSec / featuredVideo.durationSec) * 100))
      : 0;


  const scope = `device-${nodeInfo?.deviceId || 'local'}`;
  const [catalog, setCatalog] = React.useState<{ id: string; title: string; min_w: number; min_h: number }[]>([]);
  const [defaultWidgets, setDefaultWidgets] = React.useState<DashWidget[]>(() => withoutHiddenWidgets(FALLBACK_WIDGETS));
  const [widgets, setWidgets] = React.useState<DashWidget[]>(() => withoutHiddenWidgets(FALLBACK_WIDGETS));
  const [editing, setEditing] = React.useState(false);
  const [dragFrom, setDragFrom] = React.useState<number | null>(null);

  React.useEffect(() => {
    nodeApi('/api/dashboard/layouts')
      .then((r) => {
        setCatalog((r.catalog || []).filter((c: any) => SHOW_ACCESS_REQUESTS || c.id !== 'access_requests'));
        const def: DashWidget[] = withoutHiddenWidgets((r.default?.widgets || []).map((w: any) => ({ id: w.id, w: w.w })));
        if (def.length) setDefaultWidgets(def);
        const saved = (r.layouts || []).find((l: any) => l.scope === scope);
        const list: DashWidget[] = withoutHiddenWidgets((saved?.layout?.widgets || def).map((w: any) => ({ id: w.id, w: w.w })));
        if (list.length || saved) setWidgets(list);
      })
      .catch(() => {});
  }, [scope]);

  const messagesWidget = (
    <section className="ms-card p-6 space-y-3 h-full">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Сообщения' : 'Messages'}</h2>
      <div className="text-sm text-[var(--text-secondary)]">
        {lang === 'ru' ? `Непрочитанных: ${unreadTotal}` : `Unread: ${unreadTotal}`}
      </div>
      <ul className="text-sm space-y-1">
        {chats.slice(0, 3).map((c) => (
          <li key={c.id} className="flex justify-between gap-2">
            <span className="truncate text-[var(--text-primary)]">{c.title}</span>
            {c.unread > 0 && <span className="text-[var(--accent)] tabular-nums">{c.unread}</span>}
          </li>
        ))}
      </ul>
      <button type="button" onClick={() => onNavigate('chats')} className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer">
        {lang === 'ru' ? 'Открыть чаты' : 'Open chats'}
      </button>
    </section>
  );
  const filesWidget = (
    <section className="ms-card p-6 space-y-2 h-full">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Файлы и фото' : 'Files & photos'}</h2>
      <div className="text-sm text-[var(--text-secondary)]">
        {lang === 'ru' ? `Файлов: ${filesCount} · фото: ${photosCount}` : `Files: ${filesCount} · photos: ${photosCount}`}
      </div>
      <button type="button" onClick={() => onNavigate('files')} className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer">
        {lang === 'ru' ? 'Открыть файлы' : 'Open files'}
      </button>
    </section>
  );
  const backupsWidget = (
    <section className="ms-card p-6 space-y-2 h-full">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Резервные копии' : 'Backups'}</h2>
      <button type="button" onClick={() => onNavigate('backups')} className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer">
        {lang === 'ru' ? 'Создать или проверить копию' : 'Create or verify a backup'}
      </button>
    </section>
  );

  const widgetNodes: Record<string, React.ReactNode> = {
    network: (
      <section className="ms-card p-5 h-full">
        <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
          <div className="space-y-1">
            <div className="text-xs font-medium text-[var(--text-muted)]">
              {tr(lang, 'ovActiveChannel')}
            </div>
            {detectedByNode ? (
              <div
                className="flex flex-wrap items-center gap-2 text-sm text-[var(--text-primary)] font-medium"
                data-testid="cond-detected"
                data-condition={networkCondition}
              >
                <Icon name="shield" size={17} className="text-[var(--accent)]" />
                <span>{detectedLabel(networkCondition, lang)}</span>
              </div>
            ) : (
              <div className="flex flex-wrap items-center gap-2 text-sm text-[var(--text-primary)] font-medium">
                <Icon name={primaryRoute.spec.icon} size={17} className="text-[var(--accent)]" />
                <span>
                  {lang === 'ru' ? primaryRoute.spec.nameRu : primaryRoute.spec.nameEn}
                </span>
                <span className="text-[var(--text-muted)]" aria-hidden="true">·</span>
                <span className="text-xs font-normal text-[var(--text-secondary)] tabular-nums">
                  {primaryRoute.spec.bandwidthLabel} · {primaryRoute.spec.latencyLabel}
                </span>
              </div>
            )}
            <div className="text-[11px] text-[var(--text-secondary)]" data-testid="cond-source" data-source={conditionSource.kind}>
              {conditionSource.kind === 'detected'
                ? lang === 'ru'
                  ? `По проверке сети в ${formatCheckTime(conditionSource.at, lang)}. Кнопки справа — ручной выбор для проверки сценариев.`
                  : `From the network check at ${formatCheckTime(conditionSource.at, lang)}. The buttons on the right are a manual choice for trying scenarios.`
                : lang === 'ru'
                  ? 'Выбрано вручную (для проверки сценариев). Настоящее состояние сети покажет «Проверка сети».'
                  : 'Chosen manually (for trying scenarios). The network check shows the real state.'}
            </div>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-1 p-1 rounded-lg bg-[var(--bg-subtle)] min-w-0">
            {conditionOptions.map((opt) => (
              <button
                key={opt.id}
                type="button"
                onClick={() => onChangeCondition(opt.id)}
                aria-pressed={!detectedByNode && networkCondition === opt.id}
                className={`px-2.5 py-1.5 rounded-md text-xs font-medium transition-colors whitespace-nowrap cursor-pointer ${
                  !detectedByNode && networkCondition === opt.id
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
      </section>

    ),
    media: (
        <section className="ms-card p-6 space-y-5 h-full">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-base font-semibold text-[var(--text-primary)]">
              {tr(lang, 'ovContinueWatch')}
            </h2>
            <button
              type="button"
              onClick={() => onNavigate('media', 'video')}
              className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer whitespace-nowrap"
            >
              {lang === 'ru' ? 'Вся медиатека' : 'Full library'}
            </button>
          </div>

          {featuredVideo && (
            <div className="group relative rounded-xl overflow-hidden border border-[var(--border-hairline)] bg-[var(--bg-input)]">
              <div className="min-h-[215px] sm:min-h-0 aspect-[16/9] w-full overflow-hidden relative">
                {featuredVideo.poster || !featuredVideo.videoUrl ? (
                  <img
                    src={featuredVideo.poster}
                    alt={featuredVideo.title}
                    referrerPolicy="no-referrer"
                    className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.02]"
                  />
                ) : (
                  <VideoThumb id={featuredVideo.id} src={featuredVideo.videoUrl} />
                )}
                <div className="absolute inset-0 bg-gradient-to-t from-black/85 via-black/30 to-transparent" />
                <div className="absolute bottom-0 inset-x-0 p-4 sm:p-5 flex flex-col sm:flex-row sm:items-end justify-between gap-3">
                  <div className="space-y-1">
                    <div className="text-xs text-slate-300 flex items-center gap-2">
                      {featuredVideo.resolution && (
                        <>
                          <span>{featuredVideo.resolution}</span>
                          <span aria-hidden="true">·</span>
                        </>
                      )}
                      <span>{featuredVideo.codec}</span>
                      <span aria-hidden="true">·</span>
                      <span className="tabular-nums">{progressPct}%</span>
                    </div>
                    <div className="text-base sm:text-lg font-semibold text-white">
                      {featuredVideo.title}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => onOpenVideo(featuredVideo.id)}
                    className="ms-btn-primary text-xs self-start sm:self-auto"
                  >
                    <Icon name="play" size={14} />
                    <span>{tr(lang, 'ovResumeVideo')}</span>
                  </button>
                </div>
              </div>
              <div className="h-1 w-full bg-white/15">
                <div
                  className="h-full bg-[var(--accent)]"
                  style={{ width: `${progressPct}%` }}
                />
              </div>
            </div>
          )}

          {featuredTrack && (
            <div className="pt-4 border-t border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-4">
              <div className="flex items-center gap-3.5 min-w-0">
                {featuredTrack.cover ? (
                  <img
                    src={featuredTrack.cover}
                    alt={featuredTrack.title}
                    referrerPolicy="no-referrer"
                    className="w-13 h-13 rounded-lg object-cover border border-[var(--border-hairline)] shrink-0"
                  />
                ) : (
                  <div className="w-13 h-13 rounded-lg bg-[var(--bg-subtle)] text-[var(--text-muted)] flex items-center justify-center shrink-0">
                    <Icon name="music" size={20} />
                  </div>
                )}
                <div className="min-w-0">
                  <div className="text-sm font-semibold text-[var(--text-primary)] truncate">
                    {featuredTrack.title}
                  </div>
                  <div className="text-xs text-[var(--text-secondary)] truncate">
                    {[featuredTrack.artist, featuredTrack.format, featuredTrack.bitrate].filter(Boolean).join(' · ')}
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={() => onPlayTrack(featuredTrack.id)}
                className="ms-btn-secondary text-xs"
              >
                <Icon name="music" size={14} />
                <span>{tr(lang, 'ovPlayMusic')}</span>
              </button>
            </div>
          )}

          {!featuredVideo && !featuredTrack && (
            <div className="py-8 text-center text-sm text-[var(--text-muted)] border border-dashed border-[var(--border-hairline)] rounded-xl">
              {lang === 'ru'
                ? 'Недавних видео и музыки пока нет. Откройте «Медиатеку» и просканируйте этот компьютер.'
                : 'No recent videos or music yet. Open the Media hub and scan this computer.'}
            </div>
          )}
        </section>

    ),
    access_requests: (
        <section className="ms-card p-6 space-y-5 h-full">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-base font-semibold text-[var(--text-primary)]">
              {tr(lang, 'ovPendingApprovals')}
            </h2>
            <button
              type="button"
              onClick={() => onNavigate('files')}
              className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer whitespace-nowrap"
            >
              {lang === 'ru' ? 'Все запросы' : 'All requests'}
            </button>
          </div>

          {pendingRequests.length === 0 ? (
            <div className="py-6 text-center text-sm text-[var(--text-muted)]">
              {lang === 'ru'
                ? 'Все входящие запросы на доступ обработаны.'
                : 'All incoming access requests have been reviewed.'}
            </div>
          ) : (
            <div className="divide-y divide-[var(--border-hairline)]">
              {pendingRequests.map((req) => (
                <div key={req.id} className="py-3.5 first:pt-0 last:pb-0 space-y-2.5">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="text-sm font-semibold text-[var(--text-primary)]">
                        {req.requesterName}
                      </div>
                      <div className="text-xs text-[var(--text-muted)]">
                        {req.requesterFamily} · {req.transportHint} · {req.expiresIn}
                      </div>
                    </div>
                    <span className="text-xs font-medium text-[var(--status-warn)] whitespace-nowrap">
                      {req.mode === 'stream'
                        ? lang === 'ru'
                          ? 'Просмотр'
                          : 'Stream'
                        : lang === 'ru'
                          ? 'Скачивание'
                          : 'Download'}
                    </span>
                  </div>
                  <div className="text-xs text-[var(--text-secondary)]">
                    {req.resourceName}
                  </div>
                  <div className="flex items-center gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => onResolveRequest(req.id, 'approved')}
                      className="ms-btn-primary text-xs py-1.5 px-3"
                    >
                      <Icon name="check" size={14} />
                      <span>{tr(lang, 'approve')}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onResolveRequest(req.id, 'denied')}
                      className="ms-btn-secondary text-xs py-1.5 px-3"
                    >
                      <Icon name="x" size={14} />
                      <span>{tr(lang, 'deny')}</span>
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}

        </section>
    ),
    devices: (
        <section className="ms-card p-6 space-y-3 h-full">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-[var(--text-muted)]">
                {lang === 'ru' ? 'Подключённые устройства семьи' : 'Connected Family Nodes'}
              </span>
              <button
                type="button"
                onClick={() => onNavigate('network')}
                className="text-xs font-medium text-[var(--accent)] hover:underline cursor-pointer"
              >
                {lang === 'ru' ? 'Схема сети' : 'Topology'}
              </button>
            </div>
            <div className="divide-y divide-[var(--border-hairline)]">
              {devices.slice(0, 3).map((dev) => (
                <div
                  key={dev.id}
                  className="py-2.5 flex items-center justify-between gap-3 text-sm"
                >
                  <div className="min-w-0">
                    <div className="font-medium text-[var(--text-primary)] truncate">
                      {dev.alias || dev.name}
                    </div>
                    <div className="text-xs text-[var(--text-muted)] truncate">
                      {dev.lastSync} · {dev.activeTransport.toUpperCase()}
                    </div>
                  </div>
                  {SHOW_CALLS && !dev.isCurrent && (
                    <button
                      type="button"
                      onClick={() => onStartCall(dev.name, dev.address, 'audio')}
                      className="ms-btn-ghost text-xs px-2 py-1"
                      title={tr(lang, 'audioCall')}
                    >
                      <Icon name="phone" size={15} />
                    </button>
                  )}
                </div>
              ))}
            </div>
          </div>
        </section>
    ),
    messages: messagesWidget,
    files: filesWidget,
    backups: backupsWidget,
  };

  const widgetTitle = (id: string) => catalog.find((c) => c.id === id)?.title || id;
  const widthChoices = [3, 4, 5, 6, 7, 8, 12];
  const moveWidget = (from: number, to: number) => {
    if (from === to || to < 0 || to >= widgets.length) return;
    const next = widgets.slice();
    const [item] = next.splice(from, 1);
    next.splice(to, 0, item);
    setWidgets(next);
  };
  const applyTemplate = (t: string) => {
    const pick = (ids: string[], w: (id: string) => number): DashWidget[] =>
      ids.map((id) => ({ id, w: Math.max(w(id), catalog.find((c) => c.id === id)?.min_w || 3) }));
    if (t === 'compact') setWidgets(pick(SHOW_ACCESS_REQUESTS ? ['network', 'media', 'access_requests', 'devices', 'messages', 'files'] : ['network', 'media', 'devices', 'messages', 'files'], () => 6));
    else if (t === 'media') setWidgets(pick(['media', 'network', 'devices'], (id) => (id === 'media' ? 12 : 6)));
    else if (t === 'minimal') setWidgets(pick(['messages', 'files', 'devices'], () => 4));
    else setWidgets(defaultWidgets);
  };
  const saveLayout = () =>
    nodeApi('/api/dashboard/layouts', 'PUT', {
      scope,
      template: 'custom',
      widgets: widgets.map((w, i) => ({
        id: w.id,
        col: 0,
        row: i,
        w: w.w,
        h: catalog.find((c) => c.id === w.id)?.min_h || 1,
      })),
    })
      .then(() => setEditing(false))
      .catch(() => {});

  return (
    <div className="space-y-6">
      {/* Hero Node Summary */}
      <section className="ms-card p-6">
        <div className="ms-hero-row flex flex-col lg:flex-row lg:items-center lg:justify-between gap-5">
          <div className="space-y-2 max-w-2xl min-w-0">
            <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-muted)]">
              <span className="font-medium text-[var(--accent)]">
                {lang === 'ru'
                  ? `Станция «${nodeName}»`
                  : `Station "${nodeName}"`}
              </span>
              <span aria-hidden="true">·</span>
              <span>
                {lang === 'ru'
                  ? `Устройство: ${localNode.name || nodeName}`
                  : `Device: ${localNode.name || nodeName}`}
              </span>
              {showTechDetails && (
                <>
                  {localNode.deviceId && (
                    <>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono tabular-nums">
                        {localNode.deviceId.length > 16
                          ? `${localNode.deviceId.slice(0, 8)}...${localNode.deviceId.slice(-6)}`
                          : localNode.deviceId}
                      </span>
                    </>
                  )}
                  {nodeHost && (
                    <>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono tabular-nums">{nodeHost}</span>
                    </>
                  )}
                </>
              )}
            </div>
            <h1 className="text-2xl sm:text-3xl font-semibold tracking-tight text-[var(--text-primary)] [text-wrap:balance]">
              {tr(lang, 'ovTitle')}
            </h1>
            <p className="text-sm text-[var(--text-secondary)] leading-relaxed">
              {tr(lang, 'ovDesc')}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2.5 min-w-0">
            <button
              type="button"
              onClick={() => onNavigate('chats')}
              className="ms-btn-primary text-sm"
            >
              <Icon name="chat" size={16} />
              <span>{tr(lang, 'ovQuickChat')}</span>
            </button>
            <button
              type="button"
              onClick={() => onNavigate('media', 'video')}
              className="ms-btn-secondary text-sm"
            >
              <Icon name="media" size={16} />
              <span>{tr(lang, 'ovQuickMedia')}</span>
            </button>
            {SHOW_CALLS && (
            <button
              type="button"
              disabled={!primaryChat}
              onClick={() =>
                primaryChat &&
                onStartCall(
                  primaryChat.title,
                  primaryDevice ? primaryDevice.name : 'LAN',
                  'video'
                )
              }
              className="ms-btn-secondary text-sm disabled:opacity-50 disabled:cursor-not-allowed"
            >
              <Icon name="video" size={16} />
              <span>{tr(lang, 'ovQuickCall')}</span>
            </button>
            )}
          </div>
        </div>

        {/* Clean hairline metric strip — no nested cards */}
        <div className="mt-6 pt-5 border-t border-[var(--border-hairline)] grid grid-cols-2 lg:grid-cols-4 gap-5">
          <button
            type="button"
            onClick={() => onNavigate('network')}
            className="text-left group cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)] group-hover:text-[var(--accent)] transition-colors">
              {tr(lang, 'ovMetricDevices')}
            </div>
            <div className="mt-1 flex items-baseline gap-2">
              <span className="text-2xl font-semibold tabular-nums text-[var(--text-primary)]">
                {onlineDevices}/{devices.length}
              </span>
              <span className="text-xs text-[var(--status-ok)]">
                {lang === 'ru' ? 'в сети' : 'online'}
              </span>
            </div>
          </button>

          <button
            type="button"
            onClick={() => onNavigate('chats')}
            className="text-left group cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)] group-hover:text-[var(--accent)] transition-colors">
              {tr(lang, 'ovMetricUnread')}
            </div>
            <div className="mt-1 flex items-baseline gap-2">
              <span className="text-2xl font-semibold tabular-nums text-[var(--text-primary)]">
                {unreadTotal}
              </span>
              <span className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru' ? `в ${chats.length} чатах` : `across ${chats.length} chats`}
              </span>
            </div>
          </button>

          <button
            type="button"
            onClick={() => onNavigate('media', 'photos')}
            className="text-left group cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)] group-hover:text-[var(--accent)] transition-colors">
              {tr(lang, 'ovMetricMedia')}
            </div>
            <div className="mt-1 flex items-baseline gap-2">
              <span className="text-2xl font-semibold tabular-nums text-[var(--text-primary)]">
                {photosCount + videos.length + tracks.length}
              </span>
              <span className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru' ? `и ${filesCount} док.` : `& ${filesCount} docs`}
              </span>
            </div>
          </button>

          {SHOW_ACCESS_REQUESTS && (
          <button
            type="button"
            onClick={() => onNavigate('files')}
            className="text-left group cursor-pointer"
          >
            <div className="text-xs text-[var(--text-muted)] group-hover:text-[var(--accent)] transition-colors">
              {tr(lang, 'ovMetricApprovals')}
            </div>
            <div className="mt-1 flex items-baseline gap-2">
              <span className="text-2xl font-semibold tabular-nums text-[var(--text-primary)]">
                {pendingRequests.length}
              </span>
              <span
                className="text-xs"
                style={{
                  color:
                    pendingRequests.length > 0 ? 'var(--status-warn)' : 'var(--status-ok)',
                }}
              >
                {pendingRequests.length > 0
                  ? lang === 'ru'
                    ? 'ждут решения'
                    : 'need review'
                  : lang === 'ru'
                    ? 'всё разобрано'
                    : 'all clear'}
              </span>
            </div>
          </button>
          )}
        </div>
      </section>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-[var(--text-secondary)]">
          {lang === 'ru' ? 'Главный экран' : 'Dashboard'}
        </h2>
        {editing ? (
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label={lang === 'ru' ? 'Шаблон' : 'Template'}
              className="ms-input text-xs"
              defaultValue=""
              onChange={(e) => e.target.value && applyTemplate(e.target.value)}
            >
              <option value="">{lang === 'ru' ? 'Шаблон…' : 'Template…'}</option>
              <option value="default">{lang === 'ru' ? 'Стандартный' : 'Default'}</option>
              <option value="compact">{lang === 'ru' ? 'Компактный (2 колонки)' : 'Compact (2 columns)'}</option>
              <option value="media">{lang === 'ru' ? 'Упор на медиа' : 'Media first'}</option>
              <option value="minimal">{lang === 'ru' ? 'Минимальный' : 'Minimal'}</option>
            </select>
            <button type="button" className="ms-btn-primary text-xs" onClick={saveLayout}>
              {lang === 'ru' ? 'Готово' : 'Done'}
            </button>
          </div>
        ) : (
          <button type="button" className="ms-btn-secondary text-xs" onClick={() => setEditing(true)}>
            {lang === 'ru' ? 'Настроить экран' : 'Customize'}
          </button>
        )}
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        {widgets.map((w, i) => (
          <div
            key={w.id}
            data-widget={w.id}
            style={{ ['--w' as any]: w.w }}
            className={`lg:[grid-column:span_var(--w)] min-w-0 ${editing ? 'ring-1 ring-[var(--accent)] rounded-xl p-1' : ''}`}
            draggable={editing}
            onDragStart={() => setDragFrom(i)}
            onDragOver={(e) => editing && e.preventDefault()}
            onDrop={() => {
              if (dragFrom !== null) moveWidget(dragFrom, i);
              setDragFrom(null);
            }}
          >
            {editing && (
              <div className="flex flex-wrap items-center gap-1 px-1 pb-1 text-xs">
                <span className="font-medium text-[var(--text-primary)] me-auto cursor-grab">⠿ {widgetTitle(w.id)}</span>
                <button type="button" aria-label="up" className="ms-btn-ghost px-2" onClick={() => moveWidget(i, i - 1)}>↑</button>
                <button type="button" aria-label="down" className="ms-btn-ghost px-2" onClick={() => moveWidget(i, i + 1)}>↓</button>
                <select
                  aria-label={lang === 'ru' ? 'Ширина' : 'Width'}
                  className="ms-input text-xs"
                  value={w.w}
                  onChange={(e) => setWidgets(widgets.map((x, j) => (j === i ? { ...x, w: Number(e.target.value) } : x)))}
                >
                  {widthChoices
                    .filter((c) => c >= (catalog.find((m) => m.id === w.id)?.min_w || 3))
                    .map((c) => (
                      <option key={c} value={c}>{c}/12</option>
                    ))}
                </select>
                <button type="button" aria-label="remove" className="ms-btn-ghost px-2" onClick={() => setWidgets(widgets.filter((_, j) => j !== i))}>✕</button>
              </div>
            )}
            {widgetNodes[w.id]}
          </div>
        ))}
      </div>

      {editing && catalog.some((c) => !widgets.some((w) => w.id === c.id)) && (
        <div className="ms-card p-4 flex flex-wrap items-center gap-2 text-xs">
          <span className="text-[var(--text-secondary)]">{lang === 'ru' ? 'Добавить блок:' : 'Add block:'}</span>
          {catalog
            .filter((c) => !widgets.some((w) => w.id === c.id))
            .map((c) => (
              <button key={c.id} type="button" className="ms-btn-secondary text-xs" onClick={() => setWidgets([...widgets, { id: c.id, w: Math.max(c.min_w, 4) }])}>
                + {c.title}
              </button>
            ))}
        </div>
      )}
    </div>
  );
};
