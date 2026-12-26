import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Lang, NetTopology, NetworkCondition, NetworkDevice, TopoEdge, TopoEdgeKind, TopoEdgeStatus, TopoNode, TopoVia } from '../types';
import { Icon, IconName } from './Icons';
import { fetchNetworkTopology } from '../api';
import { agoFromSeconds } from '../lib/dates';
import { SHOW_CALLS } from '../lib/hiddenFeatures';

interface NetworkTopologyMapProps {
  lang: Lang;
  /** Устройства семьи из /api/status: нужны для кнопок звонка и как запасной список, если карта недоступна. */
  devices?: NetworkDevice[];
  /** Не используется: состояние сети карта берёт у узла сама. Поле оставлено для совместимости со старым вызовом. */
  networkCondition?: NetworkCondition;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  onOpenLanHelp?: () => void;
  invitePanel?: React.ReactNode;
}

type LoadState = 'loading' | 'ok' | 'unavailable' | 'retry';

const POLL_MS = 30_000;
/** После «карта недоступна на этом узле» (старый узел) заново спрашиваем не чаще, чем раз в 5 минут. */
const UNAVAILABLE_RETRY_MS = 5 * 60_000;
/** Возврат на вкладку: обновляем, если последняя попытка была не только что. */
const VISIBLE_MIN_GAP_MS = 5_000;

/** Как именно идёт связь: подпись на линии. */
const VIA_LABEL: Record<TopoVia, { ru: string; en: string }> = {
  same_computer: { ru: 'на этом компьютере', en: 'on this computer' },
  lan: { ru: 'в своей сети', en: 'on your network' },
  ipv6: { ru: 'IPv6', en: 'IPv6' },
  internet: { ru: 'через интернет', en: 'over the internet' },
  ygg: { ru: 'через Yggdrasil', en: 'via Yggdrasil' },
  onion: { ru: 'через Tor', en: 'via Tor' },
  relay: { ru: 'через посредника', en: 'via a relay' },
  none: { ru: 'нет связи', en: 'no connection' },
};

const KIND_LABEL: Record<TopoEdgeKind, { ru: string; en: string }> = {
  family: { ru: 'Синхронизация семьи', en: 'Family sync' },
  contact: { ru: 'Обмен сообщениями', en: 'Messaging' },
  hub_link: { ru: 'Подключение к посреднику', en: 'Relay connection' },
  nearby: { ru: 'Найдено рядом', en: 'Found nearby' },
};

/** Дополнительные связи (не основная для этой карточки): подписываются отдельно и не меняют статус карточки. */
const ALSO_LABEL: Partial<Record<TopoEdgeKind, { ru: string; en: string }>> = {
  hub_link: { ru: 'Также через посредника', en: 'Also via a relay' },
  nearby: { ru: 'Также найдено рядом', en: 'Also found nearby' },
};

/** Какие связи определяют статус карточки: у устройства семьи — синхронизация, у контакта — обмен, у соседа — «рядом». */
const PRIMARY_EDGE_KINDS: Record<string, TopoEdgeKind[]> = {
  family: ['family'],
  contact: ['contact'],
  nearby: ['nearby'],
};

const NODE_KIND: Record<string, { ru: string; en: string; icon: IconName }> = {
  this: { ru: 'Этот компьютер', en: 'This computer', icon: 'device' },
  family: { ru: 'Семья', en: 'Family', icon: 'network' },
  contact: { ru: 'Контакт', en: 'Contact', icon: 'share' },
  nearby: { ru: 'Рядом', en: 'Nearby', icon: 'wifi' },
  other: { ru: 'Устройство', en: 'Device', icon: 'device' },
};
const NODE_KIND_UNKNOWN = { ru: 'Устройство', en: 'Device', icon: 'device' as IconName };

const RELATION_LABEL: Record<string, { ru: string; en: string }> = {
  friend: { ru: 'друг', en: 'friend' },
  neighbor: { ru: 'сосед', en: 'neighbor' },
  trial: { ru: 'пробный доступ', en: 'trial access' },
  family: { ru: 'из вашей семьи', en: 'from your family' },
  other: { ru: 'другая семья', en: 'another family' },
};

const ROLE_LABEL: Record<string, { ru: string; en: string }> = {
  hub: { ru: 'Посредник семьи', en: 'Family relay' },
  contacts_hub: { ru: 'Посредник для друзей и соседей', en: 'Relay for friends and neighbors' },
  relay: { ru: 'Принимает через него', en: 'Receives through it' },
};

/** Состояние связи словами и значком: цвет только дополняет их. */
const EDGE_STATUS: Record<
  TopoEdgeStatus,
  { icon: IconName; color: string; soft: string; ru: string; en: string; line: 'solid' | 'dashed' | 'dotted' }
> = {
  ok: { icon: 'check', color: 'var(--status-ok)', soft: 'var(--status-ok-soft)', ru: 'Недавно на связи', en: 'Recently in contact', line: 'solid' },
  stale: { icon: 'clock', color: 'var(--status-warn)', soft: 'var(--status-warn-soft)', ru: 'Давно не было связи', en: 'No contact for a while', line: 'dashed' },
  failing: { icon: 'alert', color: 'var(--status-danger)', soft: 'var(--status-danger-soft)', ru: 'Сейчас не отвечает', en: 'Not answering now', line: 'dotted' },
  never: { icon: 'info', color: 'var(--text-secondary)', soft: 'var(--bg-subtle)', ru: 'Связи ещё не было', en: 'No contact yet', line: 'dashed' },
  unknown: { icon: 'info', color: 'var(--text-secondary)', soft: 'var(--bg-subtle)', ru: 'Не определено', en: 'Not determined', line: 'dashed' },
};

/** Цвет значка по роли узла. */
const KIND_TONE: Record<string, { backgroundColor: string; color: string }> = {
  family: { backgroundColor: 'var(--status-ok-soft)', color: 'var(--status-ok)' },
  contact: { backgroundColor: 'var(--status-warn-soft)', color: 'var(--status-warn)' },
  nearby: { backgroundColor: 'var(--bg-subtle)', color: 'var(--text-secondary)' },
  other: { backgroundColor: 'var(--accent-soft)', color: 'var(--accent)' },
};

/** Запасное состояние узла без связи (нет ребра): по признаку online. */
const NODE_ONLINE = {
  true: { icon: 'check' as IconName, color: 'var(--status-ok)', soft: 'var(--status-ok-soft)', ru: 'На связи', en: 'Online' },
  false: { icon: 'alert' as IconName, color: 'var(--status-danger)', soft: 'var(--status-danger-soft)', ru: 'Не отвечает', en: 'Not answering' },
  null: { icon: 'info' as IconName, color: 'var(--text-secondary)', soft: 'var(--bg-subtle)', ru: 'Состояние неизвестно', en: 'Status unknown' },
};

/** Чем больше, тем хуже. */
function statusRank(s: TopoEdgeStatus): number {
  return s === 'ok' ? 0 : s === 'stale' ? 1 : s === 'never' || s === 'unknown' ? 2 : 3;
}

interface NodeView {
  node: TopoNode;
  edges: { edge: TopoEdge; peerName: string | null; primary: boolean }[];
  /** Итоговое состояние карточки: худшее по основным связям (семья / контакт / рядом); дополнительные связи не считаются. */
  status: TopoEdgeStatus | null;
}

/** Состояние карточки для счётчика: по связям, а без связей — по признаку online узла. */
function isRecentlyInContact(v: NodeView): boolean {
  return v.status === 'ok' || (v.status === null && v.node.online === true);
}

function buildViews(topo: NetTopology): { self: TopoNode | null; views: NodeView[] } {
  const byId = new Map(topo.nodes.map((n) => [n.id, n]));
  const self = topo.nodes.find((n) => n.kind === 'this') ?? null;
  const selfId = self?.id ?? 'this';
  const views = new Map<string, NodeView>();
  for (const n of topo.nodes) if (n.id !== selfId) views.set(n.id, { node: n, edges: [], status: null });
  const add = (id: string, edge: TopoEdge, peerName: string | null) => {
    const v = views.get(id);
    if (!v) return;
    v.edges.push({ edge, peerName, primary: (PRIMARY_EDGE_KINDS[v.node.kind] ?? []).includes(edge.kind) });
  };
  for (const e of topo.edges) {
    const otherId = e.from === selfId ? e.to : e.to === selfId ? e.from : null;
    if (otherId) {
      add(otherId, e, null);
    } else {
      // связь между двумя другими узлами: показываем у того, кто подключается
      add(e.from, e, byId.get(e.to)?.name ?? null);
    }
  }
  const list = [...views.values()];
  for (const v of list) {
    // Основные связи сверху (худшая первой), дополнительные — ниже.
    v.edges.sort(
      (a, b) => Number(b.primary) - Number(a.primary) || statusRank(b.edge.status) - statusRank(a.edge.status),
    );
    const primary = v.edges.filter((x) => x.primary);
    v.status = primary.length ? primary[0].edge.status : null;
  }
  return { self, views: list };
}

function matchDevice(node: TopoNode, devices: NetworkDevice[]): NetworkDevice | null {
  if (node.kind !== 'family') return null;
  const others = devices.filter((d) => !d.isCurrent);
  if (node.short_id) {
    const hit = others.find((d) => d.id.startsWith(node.short_id!));
    if (hit) return hit;
  }
  return others.find((d) => d.name === node.name || d.alias === node.name) ?? null;
}

const LineStyle = ({ kind, color }: { kind: 'solid' | 'dashed' | 'dotted'; color: string }) => (
  <span
    aria-hidden="true"
    className="h-0 flex-1 min-w-3"
    style={{ borderTopWidth: 2, borderTopStyle: kind, borderTopColor: color }}
  />
);

/** Схема на широком экране: этот компьютер в центре, вокруг устройства; цвет и вид линии — настоящее состояние связи. */
const RadialView = ({ views, lang, selected, onSelect }: { views: NodeView[]; lang: Lang; selected: string | null; onSelect: (id: string) => void }) => {
  const ru = lang === 'ru';
  const points = views.map((v, i) => {
    const angle = -Math.PI / 2 + (i * 2 * Math.PI) / views.length + (views.length === 2 ? Math.PI / 2 : 0);
    const st = v.status ? EDGE_STATUS[v.status] : NODE_ONLINE[String(v.node.online) as 'true' | 'false' | 'null'];
    return { v, st, line: v.status ? EDGE_STATUS[v.status].line : 'dashed', x: 50 + 36 * Math.cos(angle), y: 50 + 37 * Math.sin(angle) };
  });
  return (
    <div className="hidden md:block relative h-[340px]" data-testid="topology-radial">
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="absolute inset-0 w-full h-full" aria-hidden="true">
        {points.map((p) => (
          <line
            key={p.v.node.id}
            x1="50"
            y1="50"
            x2={p.x}
            y2={p.y}
            stroke={p.st.color}
            strokeWidth="2"
            strokeDasharray={p.line === 'solid' ? undefined : p.line === 'dashed' ? '7 5' : '2 5'}
            vectorEffect="non-scaling-stroke"
          />
        ))}
      </svg>
      <span
        className="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-14 h-14 rounded-2xl bg-[var(--bg-surface)] border-2 border-[var(--accent)] text-[var(--accent)] flex items-center justify-center shadow-[var(--shadow-soft)]"
        aria-hidden="true"
      >
        <Icon name="device" size={22} />
      </span>
      {points.map(({ v, st, x, y }) => (
        <button
          key={v.node.id}
          type="button"
          onClick={() => onSelect(v.node.id)}
          aria-pressed={selected === v.node.id}
          aria-label={`${v.node.name || (ru ? 'Без имени' : 'Unnamed')}: ${ru ? st.ru : st.en}`}
          style={{ left: `${x}%`, top: `${y}%` }}
          className={`absolute -translate-x-1/2 -translate-y-1/2 max-w-[26%] px-2.5 py-1.5 rounded-xl bg-[var(--bg-surface)] border text-left flex items-center gap-2 cursor-pointer shadow-[var(--shadow-soft)] ${
            selected === v.node.id ? 'border-[var(--accent)] ring-2 ring-[var(--accent-soft)]' : 'border-[var(--border-strong)] hover:border-[var(--accent)]'
          }`}
        >
          <span className="w-7 h-7 rounded-lg flex items-center justify-center shrink-0" style={{ backgroundColor: st.soft, color: st.color }}>
            <Icon name={(NODE_KIND[v.node.kind] ?? NODE_KIND_UNKNOWN).icon} size={14} />
          </span>
          <span className="min-w-0 text-[11px] font-semibold text-[var(--text-primary)] truncate">
            {v.node.name || (ru ? 'Без имени' : 'Unnamed')}
          </span>
        </button>
      ))}
    </div>
  );
};

export const NetworkTopologyMap: React.FC<NetworkTopologyMapProps> = ({
  lang,
  devices = [],
  onStartCall,
  onOpenLanHelp,
  invitePanel,
}) => {
  const ru = lang === 'ru';
  const [state, setState] = useState<LoadState>('loading');
  const [topo, setTopo] = useState<NetTopology | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  /** Последнее обновление не удалось, на экране прежние данные. */
  const [staleNote, setStaleNote] = useState(false);
  const [showOthers, setShowOthers] = useState(false);
  /** Выбранное на схеме устройство: его карточка подсвечивается. */
  const [selected, setSelected] = useState<string | null>(null);
  const selectNode = (id: string) => {
    setSelected(id);
    document.querySelector(`[data-node-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' });
  };
  const alive = useRef(true);
  /** Номер последнего запроса: ответ от более раннего запроса (устаревший) отбрасывается. */
  const reqSeq = useRef(0);
  /** Идёт ли запрос и каким он был (ручным или по таймеру): параллельных автоматических запросов не делаем. */
  const inFlight = useRef<{ id: number; manual: boolean } | null>(null);
  const lastAttempt = useRef(0);
  const unavailableAt = useRef<number | null>(null);

  const load = useCallback(async (manual: boolean) => {
    const now = Date.now();
    if (!manual) {
      if (inFlight.current) return;
      // Старый узел без карты: не опрашиваем чаще, чем раз в 5 минут (ручное «Обновить» работает всегда).
      if (unavailableAt.current !== null && now - unavailableAt.current < UNAVAILABLE_RETRY_MS) return;
    } else if (inFlight.current?.manual) {
      return;
    }
    const id = ++reqSeq.current;
    inFlight.current = { id, manual };
    lastAttempt.current = now;
    if (manual) setRefreshing(true);
    try {
      const res = await fetchNetworkTopology();
      if (!alive.current || id !== reqSeq.current) return;
      if (res.state === 'unavailable') {
        unavailableAt.current = Date.now();
        setState('unavailable');
        setTopo(null);
        setStaleNote(false);
      } else {
        unavailableAt.current = null;
        setTopo(res.data);
        setState('ok');
        setStaleNote(false);
      }
    } catch {
      // Сбой запроса не должен пугать: остаётся последняя карта (с спокойной пометкой) или запасной список устройств.
      if (!alive.current || id !== reqSeq.current) return;
      setState((s) => (s === 'ok' || s === 'unavailable' ? s : 'retry'));
      setStaleNote(true);
    } finally {
      if (inFlight.current?.id === id) inFlight.current = null;
      if (alive.current && manual && id === reqSeq.current) setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    void load(false);
    const timer = window.setInterval(() => {
      if (document.visibilityState !== 'hidden') void load(false);
    }, POLL_MS);
    // Вернулись на вкладку: обновляем сразу, если последняя попытка была не только что.
    const onVisible = () => {
      if (document.visibilityState === 'visible' && Date.now() - lastAttempt.current >= VISIBLE_MIN_GAP_MS) void load(false);
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      alive.current = false;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [load]);

  const { self, views } = topo ? buildViews(topo) : { self: null, views: [] as NodeView[] };
  const familyViews = views.filter((v) => v.node.kind === 'family');
  const otherViews = views.filter((v) => v.node.kind !== 'family');
  const shown = showOthers ? [...familyViews, ...otherViews] : familyViews;
  const onlineCount = (list: NodeView[]) => list.filter(isRecentlyInContact).length;
  const checkedAt = topo
    ? new Date(topo.checked_at * 1000).toLocaleTimeString(ru ? 'ru-RU' : 'en-GB', { hour: '2-digit', minute: '2-digit' })
    : '';
  const truncatedTotal = topo ? topo.truncated.family + topo.truncated.contacts + topo.truncated.nearby : 0;

  const renderNode = (v: NodeView) => {
    const n = v.node;
    const kind = NODE_KIND[n.kind] ?? NODE_KIND_UNKNOWN;
    const st = v.status ? EDGE_STATUS[v.status] : NODE_ONLINE[String(n.online) as 'true' | 'false' | 'null'];
    const device = matchDevice(n, devices);
    // Звонок только если связь по семье в порядке (посредник или «рядом» для этого не считаются).
    const canCall = !!device && n.kind === 'family' && v.status === 'ok';
    const knownRoles = n.roles.filter((r) => ROLE_LABEL[r]);
    const relation = n.relation ? RELATION_LABEL[n.relation] : null;
    return (
      <li
        key={n.id}
        data-testid="topology-node"
        data-node-id={n.id}
        data-kind={n.kind}
        data-status={v.status ?? 'none'}
        className={`p-3.5 rounded-xl bg-[var(--bg-elevated)] border shadow-[var(--shadow-soft)] transition-colors space-y-2.5 min-w-0 ${
          selected === n.id ? 'border-[var(--accent)]' : 'border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
        }`}
      >
        <div className="flex items-start justify-between gap-2">
          <div className="flex items-start gap-2.5 min-w-0">
            <span
              className="w-9 h-9 rounded-xl flex items-center justify-center shrink-0 border border-[var(--border-hairline)]"
              style={KIND_TONE[n.kind] ?? KIND_TONE.other}
              aria-hidden="true"
            >
              <Icon name={kind.icon} size={17} />
            </span>
            <div className="min-w-0">
              <div className="text-sm font-semibold text-[var(--text-primary)] break-words" data-testid="topology-node-name">
                {n.name || (ru ? 'Без имени' : 'Unnamed')}
              </div>
              <div className="text-[11px] text-[var(--text-muted)] break-words">
                {ru ? kind.ru : kind.en}
                {relation ? ` · ${ru ? relation.ru : relation.en}` : ''}
              </div>
            </div>
          </div>
          <span
            data-testid="topology-status"
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold shrink-0 max-w-[55%] text-right"
            style={{ backgroundColor: st.soft, color: st.color }}
          >
            <Icon name={st.icon} size={12} />
            <span>{ru ? st.ru : st.en}</span>
          </span>
        </div>

        {knownRoles.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {knownRoles.map((r) => (
              <span
                key={r}
                className="px-2 py-0.5 rounded-md text-[11px] font-medium bg-[var(--bg-surface)] text-[var(--text-secondary)] border border-[var(--border-hairline)]"
              >
                {ru ? ROLE_LABEL[r].ru : ROLE_LABEL[r].en}
              </span>
            ))}
          </div>
        )}

        {v.edges.map(({ edge, peerName, primary }, i) => {
          const es = EDGE_STATUS[edge.status];
          const via = edge.via;
          const viaText = ru ? VIA_LABEL[via].ru : VIA_LABEL[via].en;
          const lineKind = via === 'none' ? 'dotted' : es.line;
          const lineColor = via === 'none' ? 'var(--text-muted)' : es.color;
          const labels = !primary && ALSO_LABEL[edge.kind] ? ALSO_LABEL[edge.kind]! : KIND_LABEL[edge.kind];
          const kindLabel = ru ? labels.ru : labels.en;
          return (
            <div
              key={`${edge.kind}-${i}`}
              data-testid="topology-edge"
              data-via={via}
              data-kind={edge.kind}
              data-status={edge.status}
              data-primary={primary ? 'true' : 'false'}
              className="space-y-1"
            >
              <div className="text-[11px] text-[var(--text-muted)] break-words">
                {kindLabel}
                {peerName ? ` → ${peerName}` : ''}
              </div>
              <div className="flex items-center gap-1.5">
                <span aria-hidden="true" className="w-2 h-2 rounded-full shrink-0" style={{ backgroundColor: lineColor }} />
                <LineStyle kind={lineKind} color={lineColor} />
                <span
                  data-testid="topology-via"
                  className="px-2 py-0.5 rounded-full text-[11px] font-medium text-[var(--text-primary)] bg-[var(--bg-surface)] border text-center"
                  style={{ borderColor: lineColor }}
                >
                  {viaText}
                </span>
                <LineStyle kind={lineKind} color={lineColor} />
                <span aria-hidden="true" className="w-2 h-2 rounded-full shrink-0" style={{ backgroundColor: lineColor }} />
              </div>
              <div className="text-[11px] text-[var(--text-secondary)] tabular-nums break-words" data-testid="topology-fresh">
                {edge.last_contact_ago === null
                  ? ru ? 'Связи ещё не было' : 'No contact yet'
                  : `${ru ? 'Последняя связь' : 'Last contact'}: ${agoFromSeconds(edge.last_contact_ago, lang)}`}
                {edge.kind === 'family' && edge.last_sync_ago !== null && edge.last_sync_ago !== edge.last_contact_ago
                  ? ` · ${ru ? 'синхронизация' : 'sync'}: ${agoFromSeconds(edge.last_sync_ago, lang)}`
                  : ''}
                {edge.queued > 0
                  ? ` · ${ru ? `сообщений ждёт доставки: ${edge.queued}` : `messages waiting: ${edge.queued}`}`
                  : ''}
              </div>
              {edge.kind === 'family' &&
                edge.last_inbound_ago != null &&
                (edge.last_sync_ago === null || edge.last_inbound_ago < edge.last_sync_ago) && (
                  <div className="text-[11px] text-[var(--text-secondary)] tabular-nums break-words" data-testid="topology-inbound">
                    {ru ? 'Устройство само обращалось' : 'The device itself connected'}{' '}
                    {agoFromSeconds(edge.last_inbound_ago, lang)}
                  </div>
                )}
            </div>
          );
        })}

        {SHOW_CALLS && canCall && device && (
          <div className="flex flex-wrap items-center gap-2 pt-0.5">
            <button
              type="button"
              onClick={() => onStartCall(device.name, device.address, 'video')}
              aria-label={ru ? `Видеозвонок: ${n.name}` : `Video call: ${n.name}`}
              className="ms-btn-primary text-xs py-1.5 px-3 min-h-[44px] flex-1 sm:flex-none"
            >
              <Icon name="video" size={14} />
              <span>{ru ? 'Видеозвонок' : 'Video call'}</span>
            </button>
            <button
              type="button"
              onClick={() => onStartCall(device.name, device.address, 'audio')}
              aria-label={ru ? `Аудиозвонок: ${n.name}` : `Audio call: ${n.name}`}
              className="ms-btn-secondary text-xs py-1.5 px-3 min-h-[44px] flex-1 sm:flex-none"
            >
              <Icon name="phone" size={14} />
              <span>{ru ? 'Аудио' : 'Audio'}</span>
            </button>
          </div>
        )}
      </li>
    );
  };

  const fallbackDevices = devices.filter((d) => !d.isCurrent);

  return (
    <div className="space-y-4" data-testid="topology-map" data-state={state}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-0.5 min-w-0">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">{ru ? 'Карта связи' : 'Connection map'}</h2>
          <p className="text-xs text-[var(--text-muted)] tabular-nums">
            {/* Объявляется только счётчик; время обновления в живую область не входит. */}
            <span role="status" aria-live="polite" data-testid="topology-summary">
              {state === 'ok' && topo
                ? ru
                  ? `Семья, недавно на связи: ${onlineCount(familyViews)} из ${familyViews.length}${
                      showOthers ? ` · контакты и соседи: ${onlineCount(otherViews)} из ${otherViews.length}` : ''
                    }`
                  : `Family recently in contact: ${onlineCount(familyViews)} of ${familyViews.length}${
                      showOthers ? ` · contacts and neighbors: ${onlineCount(otherViews)} of ${otherViews.length}` : ''
                    }`
                : state === 'loading'
                  ? ru ? 'Загружаем карту связи…' : 'Loading the connection map…'
                  : ru ? 'Как устройства связаны друг с другом' : 'How the devices are connected to each other'}
            </span>
            {state === 'ok' && topo && (
              <span data-testid="topology-updated">{ru ? ` · обновлено ${checkedAt}` : ` · updated ${checkedAt}`}</span>
            )}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {state === 'ok' && otherViews.length > 0 && (
            <div className="flex items-center gap-1 p-1 rounded-xl bg-[var(--bg-subtle)]" role="group" aria-label={ru ? 'Что показывать на карте' : 'What to show on the map'}>
              <button
                type="button"
                onClick={() => setShowOthers(false)}
                aria-pressed={!showOthers}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors min-h-[36px] ${
                  !showOthers
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
              >
                {ru ? 'Только семья' : 'Family only'}
              </button>
              <button
                type="button"
                onClick={() => setShowOthers(true)}
                aria-pressed={showOthers}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors min-h-[36px] ${
                  showOthers
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
              >
                {ru ? `Семья и контакты (+${otherViews.length})` : `Family and contacts (+${otherViews.length})`}
              </button>
            </div>
          )}
          <button
            type="button"
            onClick={() => void load(true)}
            disabled={refreshing}
            aria-label={ru ? 'Обновить карту связи' : 'Refresh the connection map'}
            className="ms-btn-secondary text-xs min-h-[36px] px-3"
          >
            <Icon name="sync" size={14} className={refreshing ? 'animate-spin motion-reduce:animate-none' : ''} />
            <span>{ru ? 'Обновить' : 'Refresh'}</span>
          </button>
        </div>
      </div>

      {state === 'loading' && (
        <p className="text-xs text-[var(--text-secondary)] flex items-center gap-2" data-testid="topology-loading">
          <Icon name="clock" size={14} className="text-[var(--text-muted)]" />
          <span>{ru ? 'Собираем данные о связи…' : 'Gathering connection data…'}</span>
        </p>
      )}

      {(state === 'unavailable' || state === 'retry') && (
        <div className="space-y-3">
          <p
            data-testid={state === 'unavailable' ? 'topology-unavailable' : 'topology-retry'}
            className="flex items-start gap-2 text-xs text-[var(--text-secondary)] px-3 py-2.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] leading-relaxed"
          >
            <Icon name="info" size={15} className="mt-0.5 shrink-0 text-[var(--text-muted)]" />
            <span>
              {state === 'unavailable'
                ? ru
                  ? `Карта связи недоступна на этом узле. Она появится после обновления приложения на этом устройстве.${fallbackDevices.length > 0 ? ' Ниже список устройств семьи.' : ''}`
                  : `The connection map is not available on this node. It will appear after the app on this device is updated.${fallbackDevices.length > 0 ? ' Family devices are listed below.' : ''}`
                : ru
                  ? `Карта пока не загрузилась. Нажмите «Обновить» через минуту.${fallbackDevices.length > 0 ? ' Ниже список устройств семьи.' : ''}`
                  : `The map has not loaded yet. Press "Refresh" in a minute.${fallbackDevices.length > 0 ? ' Family devices are listed below.' : ''}`}
            </span>
          </p>
          {fallbackDevices.length > 0 && (
            <ul className="grid grid-cols-1 md:grid-cols-2 gap-2.5" data-testid="topology-fallback">
              {fallbackDevices.map((d) => (
                <li
                  key={d.id}
                  className="p-3 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex items-start justify-between gap-2 min-w-0"
                >
                  <div className="min-w-0">
                    <div className="text-sm font-semibold text-[var(--text-primary)] break-words">{d.name}</div>
                    <div className="text-[11px] text-[var(--text-muted)] break-words">{d.lastSync}</div>
                  </div>
                  <span
                    className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold shrink-0"
                    style={{
                      backgroundColor: d.online ? 'var(--status-ok-soft)' : 'var(--bg-subtle)',
                      color: d.online ? 'var(--status-ok)' : 'var(--text-secondary)',
                    }}
                  >
                    <Icon name={d.online ? 'check' : 'info'} size={12} />
                    <span>{d.online ? (ru ? 'Недавно на связи' : 'Recently in contact') : ru ? 'Нет недавней связи' : 'No recent contact'}</span>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {state === 'ok' && topo && staleNote && (
        <p
          data-testid="topology-stale"
          className="flex items-start gap-2 text-xs text-[var(--text-secondary)] px-3 py-2 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] leading-relaxed"
        >
          <Icon name="info" size={15} className="mt-0.5 shrink-0 text-[var(--text-muted)]" />
          <span>
            {ru
              ? 'Не удалось обновить карту, показаны прежние данные. Попробуем ещё раз чуть позже.'
              : 'Could not refresh the map, the previous data is shown. We will try again a bit later.'}
          </span>
        </p>
      )}

      {state === 'ok' && topo && (
        <div
          className="space-y-3 rounded-2xl border border-[var(--border-hairline)] p-3 sm:p-4"
          style={{
            backgroundImage:
              'radial-gradient(circle at 50% 0%, var(--accent-soft) 0%, transparent 55%), radial-gradient(var(--border-strong) 0.75px, transparent 0.75px)',
            backgroundSize: '100% 100%, 22px 22px',
          }}
        >
          {/* Центр карты: этот компьютер */}
          <div
            data-testid="topology-self"
            className="p-3.5 rounded-xl bg-[var(--bg-surface)] border border-[var(--accent)] shadow-[var(--shadow-soft)] flex flex-wrap items-center gap-x-3 gap-y-2"
          >
            <span className="w-9 h-9 rounded-xl flex items-center justify-center shrink-0 bg-[var(--accent-soft)] text-[var(--accent)]" aria-hidden="true">
              <Icon name="device" size={17} />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-sm font-semibold text-[var(--text-primary)] break-words">{self?.name || (ru ? 'Этот компьютер' : 'This computer')}</div>
              <div className="text-[11px] text-[var(--text-secondary)]">{ru ? 'Этот компьютер · центр карты' : 'This computer · center of the map'}</div>
            </div>
            {self && self.roles.some((r) => ROLE_LABEL[r]) && (
              <div className="flex flex-wrap gap-1.5">
                {self.roles
                  .filter((r) => ROLE_LABEL[r])
                  .map((r) => (
                    <span
                      key={r}
                      className="px-2 py-0.5 rounded-md text-[11px] font-medium bg-[var(--bg-surface)] text-[var(--text-primary)] border border-[var(--border-hairline)]"
                    >
                      {ru ? ROLE_LABEL[r].ru : ROLE_LABEL[r].en}
                    </span>
                  ))}
              </div>
            )}
          </div>

          {shown.length > 0 && shown.length <= 10 && <RadialView views={shown} lang={lang} selected={selected} onSelect={selectNode} />}

          {shown.length === 0 ? (
            <p className="text-xs text-[var(--text-secondary)] px-3 py-2.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)]" data-testid="topology-empty">
              {ru
                ? 'Других устройств на карте пока нет. Добавьте устройство по приглашению, и здесь появится связь с ним.'
                : 'There are no other devices on the map yet. Add a device by invitation and its connection will appear here.'}
            </p>
          ) : (
            <ul className="grid grid-cols-1 md:grid-cols-2 gap-3" data-testid="topology-list" aria-label={ru ? 'Устройства и связь с ними' : 'Devices and their connections'}>
              {shown.map(renderNode)}
            </ul>
          )}

          {truncatedTotal > 0 && (
            <p className="text-[11px] text-[var(--text-muted)]">
              {ru ? `Показаны не все устройства: ещё ${truncatedTotal}.` : `Not every device is shown: ${truncatedTotal} more.`}
            </p>
          )}

          {/* Условные обозначения */}
          <div className="pt-2 border-t border-[var(--border-hairline)] flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[11px] text-[var(--text-muted)]">
            {(['ok', 'stale', 'failing', 'never'] as TopoEdgeStatus[]).map((s) => (
              <span key={s} className="inline-flex items-center gap-1.5">
                <span
                  aria-hidden="true"
                  className="w-5 h-0 inline-block"
                  style={{ borderTopWidth: 2, borderTopStyle: EDGE_STATUS[s].line, borderTopColor: EDGE_STATUS[s].color }}
                />
                <span>{ru ? EDGE_STATUS[s].ru : EDGE_STATUS[s].en}</span>
              </span>
            ))}
            {(['family', 'contact', 'nearby'] as const).map((k) => (
              <span key={k} className="inline-flex items-center gap-1.5">
                <span aria-hidden="true" className="w-2.5 h-2.5 rounded-full" style={{ backgroundColor: KIND_TONE[k].color }} />
                <span>{ru ? NODE_KIND[k].ru : NODE_KIND[k].en}</span>
              </span>
            ))}
          </div>
        </div>
      )}

      {onOpenLanHelp && (
        <button
          type="button"
          onClick={onOpenLanHelp}
          className="ms-btn-ghost text-xs py-1.5 px-2 min-h-[44px] text-[var(--accent)] justify-start whitespace-normal text-left"
        >
          <Icon name="wifi" size={14} />
          <span>{ru ? 'Помощь с настройкой локальной сети →' : 'Local network help →'}</span>
        </button>
      )}

      {invitePanel}
    </div>
  );
};
