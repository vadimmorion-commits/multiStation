import React, { useEffect, useState } from 'react';
import { AppSettings, PayloadType, TransportId } from '../types';
import { tr } from '../i18n';
import { fetchTransportSettings } from '../api';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';
import { planTransportRoute, TRANSPORT_SPECS } from '../data/transports';
import { LanSetupAssistant } from './LanSetupAssistant';
import { ContactsPanel } from './ContactsPanel';
import { ContactNetworks } from './ContactNetworks';
import { FamilyPanel } from './FamilyPanel';
import { BlacklistPanel } from './BlacklistPanel';
import { useFamily } from '../lib/family';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';
import { NetworkTopologyMap } from './NetworkTopologyMap';
import { toMapDevices } from '../lib/family';

interface NetworkSectionProps {
  settings: AppSettings;
  onNotify: (msg: string) => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  enabledTransports: string[];
  onToggleTransport: (name: string, enabled: boolean) => void;
  /** Состав семьи изменился: App может заново прочитать устройства узла. */
  onFamilyChanged?: () => void;
}

type NetTab = 'family' | 'map' | 'lan_help' | 'blacklist' | 'transports';

/** Каналы, которые реально работают в узле сегодня (запасной список, если узел не прислал поле `ready`). */
const DEFAULT_READY_TRANSPORTS: TransportId[] = ['lan_http', 'https_direct', 'offline_bundle'];

/** Имя канала в узле (/api/transport/settings) и соответствующий ему канал интерфейса. */
const NODE_TRANSPORT_ID: Record<string, TransportId> = {
  lan: 'lan_http',
  https: 'https_direct',
  bundle: 'offline_bundle',
  ygg: 'yggdrasil',
  onion: 'tor_onion',
};

/** Переключатели «разрешённых сетей»; `ready` здесь — запасное значение, если узел не прислал свой (/api/transport/settings). */
const TRANSPORT_SWITCHES: { name: string; labelRu: string; labelEn: string; ready: boolean }[] = [
  { name: 'lan', labelRu: 'Локальная сеть (LAN)', labelEn: 'Local network (LAN)', ready: true },
  { name: 'https', labelRu: 'HTTPS (интернет)', labelEn: 'HTTPS (internet)', ready: true },
  { name: 'bundle', labelRu: 'Пакетный перенос (USB/файл)', labelEn: 'Offline bundle (USB/file)', ready: true },
  { name: 'ygg', labelRu: 'Yggdrasil (mesh)', labelEn: 'Yggdrasil (mesh)', ready: false },
  { name: 'onion', labelRu: 'Tor (onion)', labelEn: 'Tor (onion)', ready: false },
];

export const NetworkSection: React.FC<NetworkSectionProps> = ({
  settings,
  onNotify,
  onStartCall,
  enabledTransports,
  onToggleTransport,
  onFamilyChanged,
}) => {
  const { lang, showTechDetails } = settings;
  const ru = lang === 'ru';
  const [tab, setTab] = useState<NetTab>('family');
  const [payload, setPayload] = useState<PayloadType>('text');
  const { state: family, reload } = useFamily();
  // Готовность каналов берётся из ответа узла (`ready`); старый узел поля не шлёт — тогда прежний список.
  const [nodeReady, setNodeReady] = useState<Record<string, boolean> | null>(null);
  useEffect(() => {
    let alive = true;
    fetchTransportSettings()
      .then((list) => {
        const map: Record<string, boolean> = {};
        for (const t of list) if (typeof t.ready === 'boolean') map[t.transport] = t.ready;
        if (alive && Object.keys(map).length) setNodeReady(map);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);
  const isReadyName = (name: string, fallback: boolean) => (nodeReady && name in nodeReady ? nodeReady[name] : fallback);
  const READY_TRANSPORTS: TransportId[] = nodeReady
    ? (Object.keys(NODE_TRANSPORT_ID).filter((n) => isReadyName(n, false)).map((n) => NODE_TRANSPORT_ID[n]) as TransportId[])
    : DEFAULT_READY_TRANSPORTS;

  /** Переключатели каналов меняет только взрослый. */
  const childProfile = useDeviceRole().child;
  const pendingCount = family.devices.filter((d) => d.status === 'pending').length;

  const switches = TRANSPORT_SWITCHES.map((s) => ({ ...s, ready: isReadyName(s.name, s.ready) }));
  const readyEnabled = switches.filter((s) => s.ready && enabledTransports.includes(s.name));
  const plannedRoute = planTransportRoute(payload, 'normal').filter((s) => READY_TRANSPORTS.includes(s.spec.id));

  const payloads: { id: PayloadType; label: string }[] = [
    { id: 'text', label: tr(lang, 'payloadText') },
    { id: 'photo', label: tr(lang, 'payloadPhoto') },
    { id: 'video', label: tr(lang, 'payloadVideo') },
    { id: 'call', label: tr(lang, 'payloadCall') },
  ];

  const tabs: { id: NetTab; label: string; badge?: number }[] = [
    { id: 'family', label: ru ? 'Семья и устройства' : 'Family & devices', badge: pendingCount },
    { id: 'map', label: ru ? 'Карта и устройства' : 'Map & devices' },
    { id: 'lan_help', label: ru ? 'Помощь по локальной сети' : 'Local network help' },
    { id: 'blacklist', label: ru ? 'Чёрный список' : 'Blocklist' },
    { id: 'transports', label: ru ? 'Каналы связи' : 'Channels' },
  ];

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">{tr(lang, 'netTitle')}</h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {ru
            ? 'Ваша семья, её устройства и то, как они связываются друг с другом.'
            : 'Your family, its devices and how they connect to each other.'}
        </p>
      </div>
      <ChildModeNotice lang={lang} place="network" />

      <ScrollTabs lang={lang} role="tablist">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            role="tab"
            aria-selected={tab === t.id}
            onClick={() => setTab(t.id)}
            className={`px-3 sm:px-3.5 py-2 rounded-lg text-xs font-medium inline-flex items-center gap-2 transition-colors cursor-pointer whitespace-nowrap shrink-0 ${
              tab === t.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            <span>{t.label}</span>
            {t.badge && t.badge > 0 ? (
              <span className="min-w-[18px] h-[18px] px-1 rounded bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
                {t.badge}
              </span>
            ) : null}
          </button>
        ))}
      </ScrollTabs>

      {tab === 'family' && (
        <div className="space-y-5">
          <FamilyPanel
            lang={lang}
            family={family}
            reload={reload}
            showTechDetails={showTechDetails}
            onNotify={onNotify}
            onStartCall={onStartCall}
            onOpenLanHelp={() => setTab('lan_help')}
            onFamilyChanged={onFamilyChanged}
          />
          {family.network && <ContactsPanel lang={lang} onNotify={onNotify} />}
        </div>
      )}

      {/* Пока в семье одно устройство, связывать нечего: карту не запрашиваем */}
      {tab === 'map' && (
        <section className="ms-card p-4 sm:p-5">
          {family.devices.filter((d) => d.status === 'active').length >= 2 ? (
            <NetworkTopologyMap
              lang={lang}
              devices={toMapDevices(family.devices, lang)}
              networkCondition="normal"
              onStartCall={onStartCall}
              onOpenLanHelp={() => setTab('lan_help')}
            />
          ) : (
            <p className="text-xs text-[var(--text-secondary)]" data-testid="map-no-devices">
              {ru
                ? 'Карта появится, когда в семье будет хотя бы два устройства. Добавить устройство можно на вкладке «Семья и устройства».'
                : 'The map appears once the family has at least two devices. Add one on the “Family & devices” tab.'}
            </p>
          )}
        </section>
      )}

      {tab === 'lan_help' && <LanSetupAssistant lang={lang} onNotify={onNotify} onOpenFamily={() => setTab('family')} />}

      {tab === 'blacklist' && <BlacklistPanel lang={lang} onNotify={onNotify} />}

      {tab === 'transports' && (
        <div className="space-y-5">
          <section className="ms-card p-4 sm:p-5 space-y-4">
            <div className="space-y-0.5">
              <h2 className="text-base font-semibold text-[var(--text-primary)]">
                {ru ? 'Разрешённые сети для связи' : 'Allowed networks for communication'}
              </h2>
              <p className="text-xs text-[var(--text-secondary)]">
                {ru
                  ? 'Отключённые технологии не используются для доставки чатов, файлов и звонков. Например, оставьте только локальную сеть, чтобы трафик не уходил в интернет.'
                  : 'Disabled transports are not used to deliver chats, files or calls. For example, keep only the local network so traffic never leaves it.'}
              </p>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {switches.map((item) => {
                const isOn = enabledTransports.includes(item.name);
                const lastOne = item.ready && isOn && readyEnabled.length === 1;
                return (
                  <div
                    key={item.name}
                    className="flex items-center justify-between gap-3 p-3 rounded-xl border bg-[var(--bg-elevated)] border-[var(--border-hairline)]"
                  >
                    <span className="text-sm font-medium text-[var(--text-primary)] min-w-0 break-words">
                      {ru ? item.labelRu : item.labelEn}
                    </span>
                    {item.ready ? (
                      <button
                        type="button"
                        role="switch"
                        aria-checked={isOn}
                        aria-label={ru ? item.labelRu : item.labelEn}
                        disabled={lastOne || childProfile}
                        onClick={() => onToggleTransport(item.name, !isOn)}
                        title={lastOne ? (ru ? 'Должен остаться хотя бы один рабочий канал' : 'At least one working channel must stay enabled') : undefined}
                        className={`relative w-11 h-6 rounded-full transition-colors shrink-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed ${
                          isOn ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'
                        }`}
                      >
                        <span
                          className={`absolute top-0.5 w-5 h-5 rounded-full bg-white transition-all ${isOn ? 'left-[22px]' : 'left-0.5'}`}
                        />
                      </button>
                    ) : (
                      <span className="px-2 py-0.5 rounded-md text-[11px] font-medium bg-[var(--bg-subtle)] text-[var(--text-muted)] shrink-0">
                        {item.name === 'onion' || item.name === 'ygg'
                          ? ru
                            ? 'Для контактов, ниже'
                            : 'For contacts, below'
                          : ru
                            ? 'В разработке'
                            : 'In development'}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          </section>

          <ContactNetworks lang={lang} onNotify={onNotify} />

          <section className="ms-card p-4 sm:p-5 space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="space-y-0.5">
                <h2 className="text-base font-semibold text-[var(--text-primary)]">{tr(lang, 'routePlannerTitle')}</h2>
                <p className="text-xs text-[var(--text-secondary)]">
                  {ru
                    ? 'Порядок, в котором узел пробует рабочие каналы для выбранного типа данных.'
                    : 'The order in which the node tries the working channels for the chosen kind of data.'}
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

            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
              {plannedRoute.map((step, i) => (
                <div
                  key={step.spec.id}
                  className={`p-3.5 rounded-xl border space-y-1.5 ${
                    i === 0 ? 'bg-[var(--bg-active)] border-[var(--accent)]/45' : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold tabular-nums text-[var(--accent)]">
                      #{i + 1} · {ru ? step.spec.layerRu : step.spec.layerEn}
                    </span>
                    <Icon name={step.spec.icon} size={15} className="text-[var(--accent)]" />
                  </div>
                  <div className="text-sm font-semibold text-[var(--text-primary)]">{ru ? step.spec.nameRu : step.spec.nameEn}</div>
                  <div className="text-xs text-[var(--text-secondary)]">{ru ? step.reasonRu : step.reasonEn}</div>
                </div>
              ))}
            </div>
          </section>

          <section className="ms-card overflow-hidden">
            <div className="p-4 sm:p-5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold text-[var(--text-primary)]">{tr(lang, 'transportMatrixTitle')}</h2>
              <span className="text-xs text-[var(--text-muted)]">
                {ru ? 'Что работает сегодня, а что ещё в разработке' : 'What works today and what is still in development'}
              </span>
            </div>
            <div className="divide-y divide-[var(--border-hairline)]">
              {TRANSPORT_SPECS.map((spec) => {
                const ready = READY_TRANSPORTS.includes(spec.id);
                return (
                  <div key={spec.id} className="p-4 sm:p-5 flex items-start gap-3.5">
                    <div
                      className="w-9 h-9 rounded-xl flex items-center justify-center shrink-0 mt-0.5"
                      style={{
                        backgroundColor: ready ? 'var(--accent-soft)' : 'var(--bg-subtle)',
                        color: ready ? 'var(--accent)' : 'var(--text-muted)',
                      }}
                    >
                      <Icon name={spec.icon} size={18} />
                    </div>
                    <div className="space-y-1 min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-[var(--text-primary)] break-words">
                          {ru ? spec.nameRu : spec.nameEn}
                        </span>
                        <span className="text-xs font-medium" style={{ color: ready ? 'var(--status-ok)' : 'var(--text-muted)' }}>
                          · {ready
                            ? ru
                              ? 'Работает'
                              : 'Working'
                            : spec.id === 'tor_onion' || spec.id === 'yggdrasil'
                              ? ru
                                ? 'Только для контактов, по вашему выбору'
                                : 'Contacts only, if you turn it on'
                              : ru
                                ? 'В разработке'
                                : 'In development'}
                        </span>
                      </div>
                      <p className="text-xs text-[var(--text-secondary)] leading-relaxed">{ru ? spec.summaryRu : spec.summaryEn}</p>
                      {ready && (
                        <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
                          {ru ? 'Обычно: ' : 'Typically: '}
                          {spec.bandwidthLabel} · {spec.latencyLabel}
                          {showTechDetails ? ` · ${spec.protocolDetail}` : ''}
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      )}
    </div>
  );
};
