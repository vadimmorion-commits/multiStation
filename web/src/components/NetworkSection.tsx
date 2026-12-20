import React, { useState } from 'react';
import {
  AppSettings,
  BlacklistEntry,
  ConnectionKnock,
  NetworkCondition,
  NetworkDevice,
  PayloadType,
  TransportId,
} from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { planTransportRoute, TRANSPORT_SPECS } from '../data/transports';
import { LanSetupAssistant } from './LanSetupAssistant';
import { NetworkTopologyMap } from './NetworkTopologyMap';
import { ContactsPanel } from './ContactsPanel';

interface NetworkSectionProps {
  settings: AppSettings;
  devices: NetworkDevice[];
  knocks: ConnectionKnock[];
  blacklist: BlacklistEntry[];
  networkCondition: NetworkCondition;
  onChangeCondition: (cond: NetworkCondition) => void;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onRenameAlias: (id: string, alias: string) => void;
  onToggleScope: (
    id: string,
    scope: 'messenger' | 'media' | 'disks' | 'remote_control'
  ) => void;
  onApproveKnock: (knockId: string) => void;
  onRejectKnock: (knockId: string) => void;
  onBlacklistKnock: (knockId: string) => void;
  onManualBlacklist: (peerId: string, displayName: string, reason: string) => void;
  onUnblockPeer: (entryId: string) => void;
  onSimulateKnock: () => void;
  onPairLanDevice: (name: string, address: string) => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  onJoinNetwork: (inviteCode: string) => void;
  enabledTransports: string[];
  onToggleTransport: (name: string, enabled: boolean) => void;
  onNotify: (msg: string) => void;
}

type NetTab = 'map' | 'lan_help' | 'blacklist' | 'transports';

const INVITE_SAMPLE =
  'dpp://invite/eyJuZXR3b3JrIjoi0JzQvtGPINGB0LXRgtGMIiwiYWRkciI6Imh0dHA6Ly8xOTIuMTY4LjAuMjQ1OjQwMDAiLCJ5Z2ciOiJbMjAxOjRmOGE6OTFjMjo6MV06NDAwMCJ9';

export const NetworkSection: React.FC<NetworkSectionProps> = ({
  settings,
  devices,
  knocks,
  blacklist,
  networkCondition,
  onChangeCondition,
  onUpdateSettings,
  onRenameAlias,
  onToggleScope,
  onApproveKnock,
  onRejectKnock,
  onBlacklistKnock,
  onManualBlacklist,
  onUnblockPeer,
  onSimulateKnock,
  onPairLanDevice,
  onStartCall,
  onJoinNetwork,
  enabledTransports,
  onToggleTransport,
  onNotify,
}) => {
  const { lang, showTechDetails } = settings;
  const [tab, setTab] = useState<NetTab>('map');
  const [payload, setPayload] = useState<PayloadType>('video');
  const [joinInput, setJoinInput] = useState('');
  const [editingDeviceId, setEditingDeviceId] = useState<string | null>(null);
  const [aliasDraft, setAliasDraft] = useState('');
  const [manualPeerId, setManualPeerId] = useState('');
  const [manualPeerName, setManualPeerName] = useState('');
  const [probeStatus, setProbeStatus] = useState<
    Partial<Record<TransportId, { state: 'testing' | 'ok' | 'blocked'; detail: string }>>
  >({});

  const plannedRoute = planTransportRoute(payload, networkCondition);
  const pendingKnocks = knocks.filter((k) => k.status === 'pending');

  const handleProbeTransport = (id: TransportId, availableNow: boolean) => {
    setProbeStatus((prev) => ({
      ...prev,
      [id]: {
        state: 'testing',
        detail: lang === 'ru' ? 'Идёт проверка...' : 'Probing...',
      },
    }));

    window.setTimeout(() => {
      const simulatedLatency: Record<TransportId, string> = {
        lan_http: '1.8 ms · HTTP/1.1 OK',
        webrtc_p2p: '24 ms · ICE Direct',
        https_direct: '38 ms · TLS 1.3 OK',
        yggdrasil: '61 ms · IPv6 [201::] OK',
        tor_onion: '540 ms · Circuit v3 OK',
        proxy_tunnel: '89 ms · SOCKS5h OK',
        local_mesh_ble: '14 ms · Peer Beacon OK',
        offline_bundle: lang === 'ru' ? 'Готов к экспорту USB' : 'USB export ready',
      };

      const result = availableNow
        ? { state: 'ok' as const, detail: simulatedLatency[id] }
        : {
            state: 'blocked' as const,
            detail:
              networkCondition === 'restricted'
                ? lang === 'ru'
                  ? 'Заблокирован DPI — переключитесь на Yggdrasil / Proxy / Tor'
                  : 'Blocked by DPI — fail over to Yggdrasil / Proxy / Tor'
                : lang === 'ru'
                  ? 'Недоступен в текущем профиле сети'
                  : 'Unavailable in current network mode',
          };

      setProbeStatus((prev) => ({ ...prev, [id]: result }));
      onNotify(
        `${TRANSPORT_SPECS.find((s) => s.id === id)?.[lang === 'ru' ? 'nameRu' : 'nameEn']}: ${result.detail}`
      );
    }, 450);
  };

  const conditions: { id: NetworkCondition; label: string }[] = [
    { id: 'normal', label: tr(lang, 'condNormal') },
    { id: 'restricted', label: tr(lang, 'condRestricted') },
    { id: 'lan_only', label: tr(lang, 'condLanOnly') },
    { id: 'offline', label: tr(lang, 'condOffline') },
  ];

  const payloads: { id: PayloadType; label: string }[] = [
    { id: 'text', label: tr(lang, 'payloadText') },
    { id: 'photo', label: tr(lang, 'payloadPhoto') },
    { id: 'video', label: tr(lang, 'payloadVideo') },
    { id: 'call', label: tr(lang, 'payloadCall') },
  ];

  const handleCopyInvite = () => {
    navigator.clipboard?.writeText(INVITE_SAMPLE).catch(() => {});
    onNotify(
      lang === 'ru'
        ? 'Код приглашения скопирован (действует 24 часа)'
        : 'Invite code copied (valid for 24 hours)'
    );
  };

  const handleJoinSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!joinInput.trim()) return;
    onJoinNetwork(joinInput.trim());
    setJoinInput('');
  };

  const handleManualBlockSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!manualPeerId.trim()) return;
    onManualBlacklist(
      manualPeerId.trim(),
      manualPeerName.trim() || manualPeerId.trim(),
      lang === 'ru' ? 'Добавлен владельцем вручную' : 'Blocked manually by owner'
    );
    setManualPeerId('');
    setManualPeerName('');
  };

  const tabs: { id: NetTab; labelRu: string; labelEn: string; badge?: number }[] = [
    { id: 'map', labelRu: 'Карта и устройства', labelEn: 'Map & Devices' },
    { id: 'lan_help', labelRu: 'Помощь настройки LAN', labelEn: 'LAN Setup Help' },
    {
      id: 'blacklist',
      labelRu: 'Запросы и чёрный список',
      labelEn: 'Knocks & Blacklist',
      badge: pendingKnocks.length,
    },
    { id: 'transports', labelRu: '8 каналов связи', labelEn: '8 Transports' },
  ];

  return (
    <div className="space-y-5">
      {/* Header + Quick Network Condition Switcher */}
      <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {tr(lang, 'netTitle')}
          </h1>
          <p className="text-sm text-[var(--text-secondary)]">
            {tr(lang, 'netDesc')}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-1 p-1 rounded-xl bg-[var(--bg-subtle)] self-start">
          {conditions.map((c) => (
            <button
              key={c.id}
              type="button"
              onClick={() => onChangeCondition(c.id)}
              className={`px-2.5 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors whitespace-nowrap ${
                networkCondition === c.id
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              {c.label}
            </button>
          ))}
        </div>
      </div>

      {/* Clear 4-Tab Navigation — LAN Assistant & Blacklist immediately visible */}
      <div className="flex flex-wrap items-center gap-1 p-1 rounded-xl bg-[var(--bg-subtle)] w-fit max-w-full">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            onClick={() => setTab(t.id)}
            className={`px-3.5 py-2 rounded-lg text-xs font-medium inline-flex items-center gap-2 transition-colors cursor-pointer whitespace-nowrap ${
              tab === t.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            <span>{lang === 'ru' ? t.labelRu : t.labelEn}</span>
            {t.badge && t.badge > 0 ? (
              <span className="min-w-[18px] h-[18px] px-1 rounded bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
                {t.badge}
              </span>
            ) : null}
          </button>
        ))}
      </div>

      {/* TAB 1: LIVE TOPOLOGY MAP + FAMILY & FRIENDS DEVICES */}
      {tab === 'map' && (
        <div className="space-y-5">
          {/* Top Hero Card: Full-Width Collision-Free Live Topology + Inspector & Invite */}
          <section className="ms-card p-5">
            <NetworkTopologyMap
              lang={lang}
              devices={devices}
              networkCondition={networkCondition}
              onStartCall={onStartCall}
              onOpenLanHelp={() => setTab('lan_help')}
              invitePanel={
                <div className="p-4 rounded-2xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] space-y-2.5">
                  <div className="text-xs font-semibold text-[var(--text-primary)]">
                    {tr(lang, 'inviteCodeTitle')}
                  </div>
                  <div className="flex gap-2">
                    <div className="flex-1 p-2 rounded-lg bg-[var(--bg-input)] border border-[var(--border-hairline)] font-mono text-[11px] text-[var(--text-secondary)] truncate">
                      {INVITE_SAMPLE}
                    </div>
                    <button
                      type="button"
                      onClick={handleCopyInvite}
                      className="ms-btn-secondary text-xs shrink-0 px-2.5"
                    >
                      <Icon name="copy" size={14} />
                    </button>
                  </div>

                  <form onSubmit={handleJoinSubmit} className="flex gap-2">
                    <input
                      type="text"
                      value={joinInput}
                      onChange={(e) => setJoinInput(e.target.value)}
                      placeholder={
                        lang === 'ru'
                          ? 'Вставить dpp://invite/...'
                          : 'Paste dpp://invite/...'
                      }
                      className="ms-input text-xs py-1.5"
                    />
                    <button type="submit" className="ms-btn-primary text-xs py-1.5 px-3 shrink-0">
                      {tr(lang, 'joinBtn')}
                    </button>
                  </form>
                </div>
              }
            />
          </section>

          {/* Bottom: Family & Friends Device Cards in a clean 2-column grid */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru'
                  ? `Устройства и права доступа (${devices.length})`
                  : `Devices & Access Scopes (${devices.length})`}
              </h2>
              <span className="text-xs text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Гибкие права для каждого узла семьи и друзей'
                  : 'Per-node granular permissions'}
              </span>
            </div>

            <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
              {devices.map((dev) => {
                const isEditing = editingDeviceId === dev.id;
                return (
                  <div key={dev.id} className="ms-card p-4 sm:p-5 space-y-2.5">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="space-y-0.5 min-w-0">
                      {isEditing ? (
                        <div className="flex items-center gap-2">
                          <input
                            type="text"
                            value={aliasDraft}
                            onChange={(e) => setAliasDraft(e.target.value)}
                            className="ms-input py-1 text-xs w-48"
                            autoFocus
                          />
                          <button
                            type="button"
                            onClick={() => {
                              onRenameAlias(dev.id, aliasDraft.trim() || dev.name);
                              setEditingDeviceId(null);
                            }}
                            className="ms-btn-primary text-xs py-1 px-2.5"
                          >
                            {tr(lang, 'save')}
                          </button>
                        </div>
                      ) : (
                        <div className="flex flex-wrap items-center gap-2">
                          <span
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{
                              backgroundColor: dev.online
                                ? dev.role === 'guest_hub'
                                  ? 'var(--status-warn)'
                                  : 'var(--status-ok)'
                                : 'var(--text-muted)',
                            }}
                          />
                          <span className="text-sm font-semibold text-[var(--text-primary)]">
                            {dev.name}
                          </span>
                          <span className="text-xs text-[var(--text-muted)]">
                            ·{' '}
                            {dev.role === 'owner'
                              ? lang === 'ru'
                                ? 'Владелец'
                                : 'Owner'
                              : dev.role === 'family'
                                ? lang === 'ru'
                                  ? 'Семья'
                                  : 'Family'
                                : lang === 'ru'
                                  ? 'Друзья'
                                  : 'Friends'}
                          </span>
                        </div>
                      )}
                      <div className="text-xs text-[var(--text-muted)] tabular-nums">
                        {dev.alias} · {dev.address} · {dev.lastSync}
                        {showTechDetails ? ` · ID ${dev.id.slice(0, 11)}` : ''}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={() => {
                          setEditingDeviceId(dev.id);
                          setAliasDraft(dev.alias || dev.name);
                        }}
                        className="ms-btn-ghost text-xs px-2 py-1"
                      >
                        {lang === 'ru' ? 'Псевдоним' : 'Alias'}
                      </button>
                      {!dev.isCurrent && dev.online && (
                        <button
                          type="button"
                          onClick={() => onStartCall(dev.name, dev.address, 'video')}
                          className="ms-btn-secondary text-xs py-1 px-2.5"
                        >
                          <Icon name="video" size={14} />
                          <span>{lang === 'ru' ? 'Позвонить' : 'Call'}</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {/* Access scopes */}
                  <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                    <span className="text-[11px] text-[var(--text-muted)]">
                      {lang === 'ru' ? 'Доступ:' : 'Scopes:'}
                    </span>
                    {(['messenger', 'media', 'disks', 'remote_control'] as const).map(
                      (scope) => {
                        const granted = dev.scopes.includes(scope);
                        const scopeLabel: Record<typeof scope, string> = {
                          messenger: lang === 'ru' ? 'Чаты' : 'Chats',
                          media: lang === 'ru' ? 'Медиа' : 'Media',
                          disks: lang === 'ru' ? 'Файлы' : 'Files',
                          remote_control: lang === 'ru' ? 'Удалённое упр.' : 'Remote',
                        };
                        return (
                          <button
                            key={scope}
                            type="button"
                            disabled={dev.isCurrent}
                            onClick={() => onToggleScope(dev.id, scope)}
                            className={`px-2 py-0.5 rounded-md text-[11px] font-medium transition-colors cursor-pointer disabled:opacity-60 ${
                              granted
                                ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                                : 'bg-[var(--bg-subtle)] text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                            }`}
                          >
                            {granted ? '✓ ' : '+ '}
                            {scopeLabel[scope]}
                          </button>
                        );
                      }
                    )}
                  </div>
                </div>
              );
            })}
            </div>
          </section>
        </div>
      )}

      {/* TAB 2: PROMINENT LAN SETUP ASSISTANT & FIRST-TIME MULTI-DEVICE GUIDE */}
      {tab === 'lan_help' && (
        <LanSetupAssistant
          lang={lang}
          onPairLanDevice={onPairLanDevice}
          onNotify={onNotify}
        />
      )}

      {/* TAB 3: CONNECTION KNOCKS, RATE LIMITER (1..10) & BLACKLIST */}
      {tab === 'blacklist' && (
        <div className="space-y-5">
          {/* Knock Rate Limit Policy Card */}
          <section className="ms-card p-5 space-y-4">
            <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
              <div className="space-y-1 max-w-2xl">
                <div className="flex items-center gap-2">
                  <Icon name="shield" size={17} className="text-[var(--accent)]" />
                  <h2 className="text-base font-semibold text-[var(--text-primary)]">
                    {lang === 'ru'
                      ? 'Защита от навязчивых подключений и чёрный список'
                      : 'Knock Rate Limiter & Peer Blacklist'}
                  </h2>
                </div>
                <p className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru'
                    ? 'Ограничьте, сколько раз внешний пользователь может постучаться после отказа (от 1 до 10). Либо отправьте его в чёрный список сразу после первого запроса — он больше не сможет стучаться на ваш узел.'
                    : 'Limit how many times an external user may knock after rejection (1–10), or blacklist them immediately on the first knock so they can never reach your node again.'}
                </p>
              </div>

              <button
                type="button"
                onClick={onSimulateKnock}
                className="ms-btn-secondary text-xs shrink-0 self-start"
              >
                <Icon name="plus" size={14} />
                <span>
                  {lang === 'ru' ? 'Тест: входящий стук' : 'Simulate Knock'}
                </span>
              </button>
            </div>

            <div className="p-4 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-4">
              <div className="space-y-0.5">
                <div className="text-xs font-semibold text-[var(--text-primary)]">
                  {lang === 'ru'
                    ? `Лимит попыток подключения до автоблокировки: ${settings.maxKnockAttempts}`
                    : `Max knock attempts before auto-blacklist: ${settings.maxKnockAttempts}`}
                </div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  {settings.maxKnockAttempts === 1
                    ? lang === 'ru'
                      ? 'Строгий режим: первый же отказ сразу отправляет узел в чёрный список.'
                      : 'Strict mode: first rejection immediately blacklists the peer.'
                    : lang === 'ru'
                      ? `После ${settings.maxKnockAttempts} отказов Ed25519-ключ узла автоматически блокируется.`
                      : `After ${settings.maxKnockAttempts} rejections, the peer Ed25519 key is auto-blacklisted.`}
                </div>
              </div>

              <div className="flex items-center gap-3 w-full sm:w-auto sm:min-w-[220px]">
                <span className="text-xs text-[var(--text-muted)] tabular-nums">1</span>
                <input
                  type="range"
                  min={1}
                  max={10}
                  step={1}
                  value={settings.maxKnockAttempts}
                  onChange={(e) =>
                    onUpdateSettings({ maxKnockAttempts: Number(e.target.value) })
                  }
                  className="ms-range flex-1"
                />
                <span className="text-xs font-semibold text-[var(--accent)] tabular-nums w-6 text-right">
                  {settings.maxKnockAttempts}
                </span>
              </div>
            </div>
          </section>

          <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
            {/* Incoming Pending Connection Knocks */}
            <section className="xl:col-span-7 ms-card overflow-hidden">
              <div className="p-4 border-b border-[var(--border-hairline)] flex items-center justify-between">
                <h3 className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru'
                    ? `Входящие запросы на подключение (${pendingKnocks.length})`
                    : `Incoming Connection Knocks (${pendingKnocks.length})`}
                </h3>
              </div>

              {pendingKnocks.length === 0 ? (
                <div className="p-8 text-center text-xs text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Новых запросов на подключение нет.'
                    : 'No pending connection requests.'}
                </div>
              ) : (
                <div className="divide-y divide-[var(--border-hairline)]">
                  {pendingKnocks.map((kn) => {
                    const remaining = Math.max(
                      0,
                      settings.maxKnockAttempts - kn.knockCount
                    );
                    return (
                      <div key={kn.id} className="p-4 space-y-3">
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div className="space-y-0.5">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="text-sm font-semibold text-[var(--text-primary)]">
                                {kn.displayName}
                              </span>
                              <span className="text-xs font-medium text-[var(--status-warn)] tabular-nums">
                                ·{' '}
                                {lang === 'ru'
                                  ? `Стук ${kn.knockCount} из ${settings.maxKnockAttempts}`
                                  : `Knock ${kn.knockCount}/${settings.maxKnockAttempts}`}
                              </span>
                            </div>
                            <div className="text-xs text-[var(--text-secondary)]">
                              {kn.requestedAccess}
                            </div>
                            <div className="text-[11px] text-[var(--text-muted)] font-mono">
                              {kn.peerId} · {kn.transportHint} · {kn.lastKnockAt}
                            </div>
                          </div>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            onClick={() => onApproveKnock(kn.id)}
                            className="ms-btn-primary text-xs py-1.5 px-3"
                          >
                            <Icon name="check" size={14} />
                            <span>{lang === 'ru' ? 'Принять в друзья' : 'Approve'}</span>
                          </button>

                          <button
                            type="button"
                            onClick={() => onRejectKnock(kn.id)}
                            className="ms-btn-secondary text-xs py-1.5 px-3"
                          >
                            <span>
                              {remaining === 0
                                ? lang === 'ru'
                                  ? 'Отклонить (автобан)'
                                  : 'Reject (Auto-ban)'
                                : lang === 'ru'
                                  ? `Отклонить (осталось ${remaining})`
                                  : `Reject (${remaining} left)`}
                            </span>
                          </button>

                          <button
                            type="button"
                            onClick={() => onBlacklistKnock(kn.id)}
                            className="px-3 py-1.5 rounded-lg bg-[var(--status-danger-soft)] text-[var(--status-danger)] text-xs font-semibold cursor-pointer hover:opacity-90"
                          >
                            {lang === 'ru'
                              ? 'В чёрный список сразу'
                              : 'Blacklist Immediately'}
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>

            {/* Active Blacklist + Manual Block Form */}
            <section className="xl:col-span-5 ms-card p-5 space-y-4">
              <div className="flex items-center justify-between">
                <h3 className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru'
                    ? `Чёрный список (${blacklist.length})`
                    : `Blacklist (${blacklist.length})`}
                </h3>
                <span className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru' ? 'Блокировка на уровне узла' : 'Node-level block'}
                </span>
              </div>

              {blacklist.length === 0 ? (
                <div className="py-4 text-center text-xs text-[var(--text-muted)]">
                  {lang === 'ru' ? 'Чёрный список пуст.' : 'Blacklist is empty.'}
                </div>
              ) : (
                <div className="divide-y divide-[var(--border-hairline)] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)]">
                  {blacklist.map((entry) => (
                    <div
                      key={entry.id}
                      className="p-3.5 flex items-start justify-between gap-3"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                          {entry.displayName}
                        </div>
                        <div className="text-[11px] font-mono text-[var(--text-muted)] truncate">
                          {entry.peerId}
                        </div>
                        <div className="text-[11px] text-[var(--text-secondary)]">
                          {entry.reason} · {entry.blockedAt}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => onUnblockPeer(entry.id)}
                        className="ms-btn-ghost text-xs py-1 px-2 text-[var(--accent)] shrink-0"
                      >
                        {lang === 'ru' ? 'Разблокировать' : 'Unblock'}
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {/* Manual Block by Peer ID */}
              <form
                onSubmit={handleManualBlockSubmit}
                className="pt-3 border-t border-[var(--border-hairline)] space-y-2"
              >
                <div className="text-xs font-semibold text-[var(--text-primary)]">
                  {lang === 'ru'
                    ? 'Заблокировать вручную по ID узла'
                    : 'Manually Block Peer ID'}
                </div>
                <input
                  type="text"
                  value={manualPeerId}
                  onChange={(e) => setManualPeerId(e.target.value)}
                  placeholder="ed25519:... или IP / адрес"
                  className="ms-input text-xs font-mono"
                />
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={manualPeerName}
                    onChange={(e) => setManualPeerName(e.target.value)}
                    placeholder={
                      lang === 'ru' ? 'Имя / заметка (необяз.)' : 'Label (optional)'
                    }
                    className="ms-input text-xs"
                  />
                  <button
                    type="submit"
                    className="px-3 py-1.5 rounded-lg bg-[var(--status-danger)] text-white text-xs font-semibold cursor-pointer shrink-0"
                  >
                    {lang === 'ru' ? 'В ЧС' : 'Block'}
                  </button>
                </div>
              </form>
            </section>
          </div>
        </div>
      )}

      {/* TAB 4: ROUTE PLANNER + 8-LAYER TRANSPORT MATRIX WITH INDIVIDUAL PROBES */}
      {tab === 'transports' && (
        <div className="space-y-5">
          <section className="ms-card p-5 space-y-4">
            <div className="space-y-0.5">
              <h2 className="text-base font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? 'Разрешённые сети для связи' : 'Allowed networks for communication'}
              </h2>
              <p className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru'
                  ? 'Отключённые технологии не используются для доставки чатов, файлов и звонков. Например, оставьте только локальную сеть, чтобы трафик не уходил в интернет.'
                  : 'Disabled transports are not used to deliver chats, files or calls. For example, keep only the local network so traffic never leaves it.'}
              </p>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {[
                { name: 'lan', labelRu: 'Локальная сеть (LAN)', labelEn: 'Local network (LAN)' },
                { name: 'ygg', labelRu: 'Yggdrasil (mesh)', labelEn: 'Yggdrasil (mesh)' },
                { name: 'onion', labelRu: 'Tor (onion)', labelEn: 'Tor (onion)' },
                { name: 'https', labelRu: 'HTTPS (интернет)', labelEn: 'HTTPS (internet)' },
                { name: 'bundle', labelRu: 'Пакетный перенос (USB/файл)', labelEn: 'Offline bundle (USB/file)' },
              ].map((item) => {
                const isOn = enabledTransports.includes(item.name);
                const lastOne = isOn && enabledTransports.length === 1;
                return (
                  <div
                    key={item.name}
                    className="flex items-center justify-between gap-3 p-3 rounded-xl border bg-[var(--bg-elevated)] border-[var(--border-hairline)]"
                  >
                    <span className="text-sm font-medium text-[var(--text-primary)]">
                      {lang === 'ru' ? item.labelRu : item.labelEn}
                    </span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={isOn}
                      disabled={lastOne}
                      onClick={() => onToggleTransport(item.name, !isOn)}
                      title={lastOne ? (lang === 'ru' ? 'Должен остаться хотя бы один канал' : 'At least one channel must stay enabled') : undefined}
                      className={`relative w-11 h-6 rounded-full transition-colors shrink-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${
                        isOn ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'
                      }`}
                    >
                      <span
                        className={`absolute top-0.5 w-5 h-5 rounded-full bg-white transition-all ${
                          isOn ? 'left-[22px]' : 'left-0.5'
                        }`}
                      />
                    </button>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="ms-card p-5 space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="space-y-0.5">
                <h2 className="text-base font-semibold text-[var(--text-primary)]">
                  {tr(lang, 'routePlannerTitle')}
                </h2>
                <p className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru'
                    ? 'Выберите тип данных — движок MultiStation покажет цепочку резервирования для текущего профиля сети.'
                    : 'Choose payload type to inspect automatic transport failover order.'}
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {payloads.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => setPayload(p.id)}
                    className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
                      payload === p.id
                        ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                        : 'bg-[var(--bg-elevated)] border border-[var(--border-hairline)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
            </div>

            {plannedRoute.length === 0 ? (
              <div className="p-4 rounded-xl bg-[var(--status-warn-soft)] text-xs text-[var(--status-warn)] flex items-start gap-2.5">
                <Icon name="alert" size={16} className="mt-0.5" />
                <div>
                  {lang === 'ru'
                    ? 'Для живых звонков при полном отсутствии сети связь невозможна. Запишите голосовое сообщение — оно уйдёт через локальный Mesh или USB Bundle.'
                    : 'Live calls cannot run offline. Record a voice note to queue for Mesh or USB Bundle.'}
                </div>
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
                {plannedRoute.map((step) => (
                  <div
                    key={step.spec.id}
                    className={`p-3.5 rounded-xl border space-y-1.5 ${
                      step.rank === 1
                        ? 'bg-[var(--bg-active)] border-[var(--accent)]/45'
                        : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)]'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold tabular-nums text-[var(--accent)]">
                        #{step.rank} · {lang === 'ru' ? step.spec.layerRu : step.spec.layerEn}
                      </span>
                      <Icon name={step.spec.icon} size={15} className="text-[var(--accent)]" />
                    </div>
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {lang === 'ru' ? step.spec.nameRu : step.spec.nameEn}
                    </div>
                    <div className="text-xs text-[var(--text-secondary)]">
                      {lang === 'ru' ? step.reasonRu : step.reasonEn}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="ms-card overflow-hidden">
            <div className="p-5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold text-[var(--text-primary)]">
                {tr(lang, 'transportMatrixTitle')}
              </h2>
              <span className="text-xs text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Поштучная проверка каждого из 8 слоёв связи'
                  : 'Test each of the 8 transport layers independently'}
              </span>
            </div>

            <div className="divide-y divide-[var(--border-hairline)]">
              {TRANSPORT_SPECS.map((spec) => {
                const availableNow = spec.worksIn.includes(networkCondition);
                return (
                  <div
                    key={spec.id}
                    className="p-4 sm:p-5 flex flex-col lg:flex-row lg:items-center justify-between gap-4"
                  >
                    <div className="flex items-start gap-3.5 max-w-3xl">
                      <div
                        className="w-9 h-9 rounded-xl flex items-center justify-center shrink-0 mt-0.5"
                        style={{
                          backgroundColor: availableNow
                            ? 'var(--accent-soft)'
                            : 'var(--bg-subtle)',
                          color: availableNow ? 'var(--accent)' : 'var(--text-muted)',
                        }}
                      >
                        <Icon name={spec.icon} size={18} />
                      </div>
                      <div className="space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-sm font-semibold text-[var(--text-primary)]">
                            {lang === 'ru' ? spec.nameRu : spec.nameEn}
                          </span>
                          <span
                            className="text-xs font-medium"
                            style={{
                              color: availableNow
                                ? 'var(--status-ok)'
                                : 'var(--text-muted)',
                            }}
                          >
                            ·{' '}
                            {availableNow
                              ? lang === 'ru'
                                ? 'Доступен сейчас'
                                : 'Active in mode'
                              : lang === 'ru'
                                ? 'Недоступен в этом режиме'
                                : 'Unavailable in mode'}
                          </span>
                        </div>
                        <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                          {lang === 'ru' ? spec.summaryRu : spec.summaryEn}
                        </p>
                        <div className="text-[11px] text-[var(--text-muted)]">
                          {lang === 'ru'
                            ? spec.implementationNoteRu
                            : spec.implementationNoteEn}
                          {showTechDetails ? ` · ${spec.protocolDetail}` : ''}
                        </div>
                      </div>
                    </div>

                    <div className="lg:text-right shrink-0 flex flex-row lg:flex-col items-center lg:items-end justify-between gap-2 text-xs tabular-nums">
                      <div className="space-y-0.5">
                        <div className="font-semibold text-[var(--text-primary)]">
                          {spec.bandwidthLabel}
                        </div>
                        <div className="text-[var(--text-muted)]">{spec.latencyLabel}</div>
                      </div>

                      <div className="flex flex-col items-end gap-1">
                        <button
                          type="button"
                          onClick={() => handleProbeTransport(spec.id, availableNow)}
                          disabled={probeStatus[spec.id]?.state === 'testing'}
                          className="ms-btn-secondary text-[11px] py-1 px-2.5"
                        >
                          <Icon
                            name="sync"
                            size={12}
                            className={
                              probeStatus[spec.id]?.state === 'testing'
                                ? 'animate-spin'
                                : ''
                            }
                          />
                          <span>
                            {probeStatus[spec.id]?.state === 'testing'
                              ? lang === 'ru'
                                ? 'Тест...'
                                : 'Testing...'
                              : lang === 'ru'
                                ? 'Проверить канал'
                                : 'Probe channel'}
                          </span>
                        </button>
                        {probeStatus[spec.id] && (
                          <span
                            className="text-[11px] font-medium max-w-[210px] text-right leading-tight"
                            style={{
                              color:
                                probeStatus[spec.id]?.state === 'ok'
                                  ? 'var(--status-ok)'
                                  : probeStatus[spec.id]?.state === 'blocked'
                                    ? 'var(--status-warn)'
                                    : 'var(--text-muted)',
                            }}
                          >
                            {probeStatus[spec.id]?.detail}
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      )}
      <ContactsPanel lang={settings.lang} onNotify={onNotify} />
    </div>
  );
};
