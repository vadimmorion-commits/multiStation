import React, { useState } from 'react';
import { Lang, NetworkCondition, NetworkDevice, TransportId } from '../types';
import { Icon } from './Icons';

interface NetworkTopologyMapProps {
  lang: Lang;
  devices: NetworkDevice[];
  networkCondition: NetworkCondition;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  onOpenLanHelp?: () => void;
  invitePanel?: React.ReactNode;
}

function transportShortLabel(t: TransportId): string {
  const map: Record<TransportId, string> = {
    lan_http: 'LAN',
    webrtc_p2p: 'WebRTC',
    https_direct: 'HTTPS',
    yggdrasil: 'Yggdrasil',
    tor_onion: 'Tor v3',
    proxy_tunnel: 'Proxy',
    local_mesh_ble: 'Mesh',
    offline_bundle: 'USB',
  };
  return map[t];
}

function isLinkReachable(
  dev: NetworkDevice,
  condition: NetworkCondition
): { reachable: boolean; effectiveTransport: TransportId } {
  if (!dev.online) {
    return { reachable: false, effectiveTransport: dev.activeTransport };
  }
  if (condition === 'offline') {
    return { reachable: false, effectiveTransport: 'offline_bundle' };
  }
  if (condition === 'lan_only') {
    return {
      reachable: dev.activeTransport === 'lan_http',
      effectiveTransport: dev.activeTransport,
    };
  }
  if (condition === 'restricted') {
    if (dev.activeTransport === 'https_direct') {
      return { reachable: true, effectiveTransport: 'proxy_tunnel' };
    }
    return { reachable: true, effectiveTransport: dev.activeTransport };
  }
  return { reachable: true, effectiveTransport: dev.activeTransport };
}

/**
 * Computes exact intersection point where a ray from (x0, y0) toward (x1, y1)
 * exits a centered rectangle of size (2 * halfW) x (2 * halfH).
 */
function rectBorderPoint(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  halfW: number,
  halfH: number
): { x: number; y: number } {
  const dx = x1 - x0;
  const dy = y1 - y0;
  if (dx === 0 && dy === 0) return { x: x0, y: y0 };
  const tx = dx !== 0 ? halfW / Math.abs(dx) : Number.POSITIVE_INFINITY;
  const ty = dy !== 0 ? halfH / Math.abs(dy) : Number.POSITIVE_INFINITY;
  const t = Math.min(tx, ty);
  return { x: x0 + dx * t, y: y0 + dy * t };
}

/**
 * Deterministic, mathematically collision-free slot placement for 1..N peers
 * inside an 860 x 430 canvas with Center Hub at (430, 212).
 */
function computePeerSlots(
  peers: NetworkDevice[],
  cx: number,
  cy: number
): { x: number; y: number }[] {
  const n = peers.length;
  if (n === 0) return [];
  const rx = 324;
  const ry = 162;
  const step = (2 * Math.PI) / n;
  return peers.map((_, idx) => {
    const angle = -Math.PI / 2 + idx * step;
    return {
      x: cx + Math.cos(angle) * rx,
      y: cy + Math.sin(angle) * ry,
    };
  });
}

function renderNodeGlyph(
  role: NetworkDevice['role'],
  name: string,
  color: string
) {
  const lower = name.toLowerCase();
  if (role === 'owner') {
    // Desktop Hub monitor glyph
    return (
      <g stroke={color} strokeWidth="1.7" fill="none" strokeLinecap="round" strokeLinejoin="round">
        <rect x="-8" y="-7" width="16" height="11" rx="2" />
        <path d="M-4 7h8M0 4v3" />
      </g>
    );
  }
  if (role === 'guest_hub') {
    // Friends / external hub globe-peer glyph
    return (
      <g stroke={color} strokeWidth="1.65" fill="none" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="-2.5" cy="-2.5" r="3.2" />
        <path d="M-8 6.5c.7-2.6 2.9-4 5.5-4s4.8 1.4 5.5 4" />
        <circle cx="5.5" cy="-3.5" r="2.2" />
        <path d="M5.5 1c1.8.2 3.1 1.2 3.6 3" />
      </g>
    );
  }
  if (lower.includes('телефон') || lower.includes('phone') || lower.includes('планшет')) {
    // Phone / tablet glyph
    return (
      <g stroke={color} strokeWidth="1.65" fill="none" strokeLinecap="round" strokeLinejoin="round">
        <rect x="-5.5" y="-8" width="11" height="16" rx="2.2" />
        <circle cx="0" cy="4.8" r="0.8" fill={color} stroke="none" />
      </g>
    );
  }
  // Laptop glyph
  return (
    <g stroke={color} strokeWidth="1.65" fill="none" strokeLinecap="round" strokeLinejoin="round">
      <rect x="-7" y="-6.5" width="14" height="9.5" rx="1.6" />
      <path d="M-9.5 6h19" />
    </g>
  );
}

export const NetworkTopologyMap: React.FC<NetworkTopologyMapProps> = ({
  lang,
  devices,
  networkCondition,
  onStartCall,
  onOpenLanHelp,
  invitePanel,
}) => {
  const [showFriends, setShowFriends] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const owner = devices.find((d) => d.isCurrent || d.role === 'owner') ?? devices[0];
  const familyPeers = devices.filter((d) => d.role === 'family');
  const friendPeers = devices.filter((d) => d.role === 'guest_hub');

  const visiblePeers = showFriends ? [...familyPeers, ...friendPeers] : familyPeers;
  const selectedDevice =
    devices.find((d) => d.id === selectedId) ?? visiblePeers[0] ?? owner;

  // Wide high-clarity coordinate system
  const W = 860;
  const H = 430;
  const cx = W / 2;
  const cy = 212;

  const OWNER_W = 160;
  const OWNER_H = 62;
  const PEER_W = 168;
  const PEER_H = 60;

  const slots = computePeerSlots(visiblePeers, cx, cy);

  const placedPeers = visiblePeers.map((dev, idx) => {
    const pos = slots[idx] ?? { x: cx, y: 74 };
    const status = isLinkReachable(dev, networkCondition);

    // Exact exit point from center card border + entry point on peer card border
    const p1 = rectBorderPoint(
      cx,
      cy,
      pos.x,
      pos.y,
      OWNER_W / 2 + 3,
      OWNER_H / 2 + 3
    );
    const p2 = rectBorderPoint(
      pos.x,
      pos.y,
      cx,
      cy,
      PEER_W / 2 + 3,
      PEER_H / 2 + 3
    );

    // Midpoint strictly halfway along the unobstructed visible segment
    const mx = (p1.x + p2.x) / 2;
    const my = (p1.y + p2.y) / 2;

    return { dev, x: pos.x, y: pos.y, p1, p2, mx, my, ...status };
  });

  const onlineFamilyCount = familyPeers.filter(
    (d) => isLinkReachable(d, networkCondition).reachable
  ).length;
  const onlineFriendsCount = friendPeers.filter(
    (d) => isLinkReachable(d, networkCondition).reachable
  ).length;

  const selectedReach = selectedDevice
    ? isLinkReachable(selectedDevice, networkCondition)
    : null;

  return (
    <div className="space-y-4">
      {/* Header + Family / Family + Friends Segmented Switch */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="space-y-0.5">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">
            {lang === 'ru'
              ? 'Живая карта доступности и каналов связи'
              : 'Live Availability & Transport Topology'}
          </h2>
          <p className="text-xs text-[var(--text-muted)] tabular-nums">
            {lang === 'ru'
              ? `Семья, недавно синхронизировалось: ${onlineFamilyCount} из ${familyPeers.length}`
              : `Family synced recently: ${onlineFamilyCount}/${familyPeers.length}`}
            {showFriends
              ? lang === 'ru'
                ? ` · Друзья на связи: ${onlineFriendsCount} из ${friendPeers.length}`
                : ` · Friends reachable: ${onlineFriendsCount}/${friendPeers.length}`
              : ''}
          </p>
        </div>

        <div className="flex items-center gap-1 p-1 rounded-xl bg-[var(--bg-subtle)]">
          <button
            type="button"
            onClick={() => setShowFriends(false)}
            className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
              !showFriends
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            {lang === 'ru' ? 'Только семья' : 'Family only'}
          </button>
          <button
            type="button"
            onClick={() => setShowFriends(true)}
            className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer transition-colors ${
              showFriends
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            {lang === 'ru'
              ? `Семья + Друзья (+${friendPeers.length})`
              : `Family + Friends (+${friendPeers.length})`}
          </button>
        </div>
      </div>

      {/* Main Split: Wide Interactive Topology Canvas (8 cols) + Live Node Inspector & Invite (4 cols) */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-stretch">
        <div className="lg:col-span-8 rounded-2xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] p-3 sm:p-4 flex flex-col justify-between overflow-hidden">
          <svg
            viewBox={`0 0 ${W} ${H}`}
            className="w-full h-auto select-none"
            style={{ fontFamily: 'var(--font-sans)' }}
            role="img"
            aria-label={
              lang === 'ru'
                ? 'Карта доступности и связи семьи и друзей'
                : 'Family and friends network availability topology'
            }
          >
            <defs>
              {/* Subtle blueprint dot grid */}
              <pattern
                id="ms-topo-grid"
                width="24"
                height="24"
                patternUnits="userSpaceOnUse"
              >
                <circle
                  cx="12"
                  cy="12"
                  r="1"
                  fill="var(--border-strong)"
                  opacity="0.45"
                />
              </pattern>

              {/* Soft ambient radial halo under Owner Hub */}
              <radialGradient id="ms-hub-halo" cx="50%" cy="50%" r="50%">
                <stop offset="0%" stopColor="var(--accent)" stopOpacity="0.16" />
                <stop offset="70%" stopColor="var(--accent)" stopOpacity="0.04" />
                <stop offset="100%" stopColor="var(--accent)" stopOpacity="0" />
              </radialGradient>

              {/* Clean architectural elevation shadow for node cards */}
              <filter id="ms-node-shadow" x="-15%" y="-20%" width="130%" height="150%">
                <feDropShadow
                  dx="0"
                  dy="3"
                  stdDeviation="4"
                  floodColor="#000000"
                  floodOpacity="0.09"
                />
              </filter>

              <filter id="ms-pill-shadow" x="-15%" y="-30%" width="130%" height="160%">
                <feDropShadow
                  dx="0"
                  dy="1.5"
                  stdDeviation="2"
                  floodColor="#000000"
                  floodOpacity="0.07"
                />
              </filter>
            </defs>

            {/* Background Grid */}
            <rect x="0" y="0" width={W} height={H} rx="12" fill="url(#ms-topo-grid)" />

            {/* Soft Owner Hub Aura */}
            <circle cx={cx} cy={cy} r="135" fill="url(#ms-hub-halo)" />

            {/* Subtle Concentric Zone Guide Rings */}
            <ellipse
              cx={cx}
              cy={cy}
              rx={showFriends ? 235 : 275}
              ry={showFriends ? 128 : 148}
              fill="none"
              stroke="var(--border-hairline)"
              strokeWidth="1.2"
              strokeDasharray="4 6"
            />
            {showFriends && (
              <ellipse
                cx={cx}
                cy={cy}
                rx={355}
                ry={178}
                fill="none"
                stroke="var(--status-warn)"
                strokeOpacity="0.22"
                strokeWidth="1.2"
                strokeDasharray="3 7"
              />
            )}

            {/* LAYER 1: Exact Border-to-Border Links + Live Animated Signal Pulse */}
            {placedPeers.map(({ dev, p1, p2, reachable, effectiveTransport }) => {
              const isSelected = selectedDevice?.id === dev.id;
              const isFriend = dev.role === 'guest_hub';
              const strokeColor = !reachable
                ? 'var(--text-muted)'
                : effectiveTransport === 'lan_http'
                  ? 'var(--accent)'
                  : isFriend
                    ? 'var(--status-warn)'
                    : 'var(--status-ok)';

              const dash = !reachable
                ? '4 6'
                : effectiveTransport === 'lan_http'
                  ? undefined
                  : effectiveTransport === 'tor_onion'
                    ? '3 5'
                    : '7 5';

              const pulseDur =
                effectiveTransport === 'lan_http'
                  ? '2.1s'
                  : effectiveTransport === 'tor_onion'
                    ? '4.8s'
                    : '3.2s';

              const pathD = `M ${p1.x.toFixed(1)} ${p1.y.toFixed(1)} L ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;

              return (
                <g key={`link-${dev.id}`}>
                  {/* Subtle glow stroke under selected active link */}
                  {isSelected && reachable && (
                    <path
                      d={pathD}
                      fill="none"
                      stroke={strokeColor}
                      strokeWidth="7"
                      strokeOpacity="0.14"
                      strokeLinecap="round"
                    />
                  )}

                  {/* Main transport link */}
                  <path
                    d={pathD}
                    fill="none"
                    stroke={strokeColor}
                    strokeWidth={isSelected ? 2.6 : 2}
                    strokeDasharray={dash}
                    strokeLinecap="round"
                    strokeOpacity={reachable ? 0.9 : 0.4}
                  />

                  {/* Crisp terminal anchor points on card borders */}
                  <circle
                    cx={p1.x}
                    cy={p1.y}
                    r={3.2}
                    fill={strokeColor}
                    stroke="var(--bg-surface)"
                    strokeWidth="1.5"
                    opacity={reachable ? 1 : 0.45}
                  />
                  <circle
                    cx={p2.x}
                    cy={p2.y}
                    r={3.2}
                    fill={strokeColor}
                    stroke="var(--bg-surface)"
                    strokeWidth="1.5"
                    opacity={reachable ? 1 : 0.45}
                  />

                  {/* Subtle live traffic pulse along active link */}
                  {reachable && (
                    <circle r="3" fill={strokeColor} opacity="0.85">
                      <animateMotion
                        dur={pulseDur}
                        repeatCount="indefinite"
                        path={pathD}
                      />
                    </circle>
                  )}
                </g>
              );
            })}

            {/* LAYER 2: Crisp Opaque Transport Pills (Strictly Centered on Visible Link Segment) */}
            {placedPeers.map(({ dev, mx, my, reachable, effectiveTransport }) => {
              const isFriend = dev.role === 'guest_hub';
              const accentColor = !reachable
                ? 'var(--text-muted)'
                : effectiveTransport === 'lan_http'
                  ? 'var(--accent)'
                  : isFriend
                    ? 'var(--status-warn)'
                    : 'var(--status-ok)';

              const badgeText = reachable
                ? `${transportShortLabel(effectiveTransport)}${dev.latencyMs ? ` · ${dev.latencyMs}ms` : ''}`
                : lang === 'ru'
                  ? 'Офлайн'
                  : 'Offline';

              // Exact monospace width calculation + dot + generous padding
              const pillW = Math.max(72, Math.round(badgeText.length * 6.5 + 26));
              const pillH = 24;

              return (
                <g
                  key={`pill-${dev.id}`}
                  filter="url(#ms-pill-shadow)"
                  onClick={() => setSelectedId(dev.id)}
                  style={{ cursor: 'pointer' }}
                >
                  <rect
                    x={mx - pillW / 2}
                    y={my - pillH / 2}
                    width={pillW}
                    height={pillH}
                    rx={12}
                    fill="var(--bg-surface)"
                    stroke={accentColor}
                    strokeOpacity={reachable ? 0.42 : 0.3}
                    strokeWidth="1.2"
                  />
                  <circle
                    cx={mx - pillW / 2 + 11}
                    cy={my}
                    r={3}
                    fill={accentColor}
                    opacity={reachable ? 1 : 0.55}
                  />
                  <text
                    x={mx + 5}
                    y={my + 3.5}
                    textAnchor="middle"
                    fill={reachable ? 'var(--text-primary)' : 'var(--text-muted)'}
                    fontSize="10"
                    fontWeight="600"
                    style={{ fontFamily: 'var(--font-mono)' }}
                  >
                    {badgeText}
                  </text>
                </g>
              );
            })}

            {/* LAYER 3: Satellite Peer Node Cards */}
            {placedPeers.map(({ dev, x, y, reachable }) => {
              const isSelected = selectedDevice?.id === dev.id;
              const isFriend = dev.role === 'guest_hub';
              const statusColor = !reachable
                ? 'var(--text-muted)'
                : isFriend
                  ? 'var(--status-warn)'
                  : 'var(--status-ok)';
              const iconBg = !reachable
                ? 'var(--bg-subtle)'
                : isFriend
                  ? 'var(--status-warn-soft)'
                  : 'var(--status-ok-soft)';

              const shortName = dev.name.split(' (')[0];
              const displayName =
                shortName.length > 13 ? `${shortName.slice(0, 12)}…` : shortName;
              const subText = isFriend
                ? `${lang === 'ru' ? 'Друзья' : 'Friends'} · ${reachable ? (lang === 'ru' ? 'в сети' : 'online') : lang === 'ru' ? 'офлайн' : 'offline'}`
                : `${lang === 'ru' ? 'Семья' : 'Family'} · ${reachable ? (lang === 'ru' ? 'в сети' : 'online') : lang === 'ru' ? 'офлайн' : 'offline'}`;

              const left = x - PEER_W / 2;
              const top = y - PEER_H / 2;

              return (
                <g
                  key={`node-${dev.id}`}
                  onClick={() => setSelectedId(dev.id)}
                  style={{ cursor: 'pointer' }}
                  filter="url(#ms-node-shadow)"
                >
                  {/* Selection outer focus ring */}
                  {isSelected && (
                    <rect
                      x={left - 3.5}
                      y={top - 3.5}
                      width={PEER_W + 7}
                      height={PEER_H + 7}
                      rx={17}
                      fill="none"
                      stroke="var(--accent)"
                      strokeOpacity="0.35"
                      strokeWidth="2.5"
                    />
                  )}

                  {/* Solid card background */}
                  <rect
                    x={left}
                    y={top}
                    width={PEER_W}
                    height={PEER_H}
                    rx={14}
                    fill="var(--bg-surface)"
                    stroke={isSelected ? 'var(--accent)' : statusColor}
                    strokeOpacity={isSelected ? 1 : reachable ? 0.55 : 0.35}
                    strokeWidth={isSelected ? 2 : 1.4}
                  />

                  {/* Device icon container */}
                  <rect
                    x={left + 11}
                    y={top + 13}
                    width={34}
                    height={34}
                    rx={10}
                    fill={iconBg}
                  />
                  <g transform={`translate(${left + 28}, ${top + 30})`}>
                    {renderNodeGlyph(dev.role, dev.name, statusColor)}
                  </g>

                  {/* Node title */}
                  <text
                    x={left + 54}
                    y={top + 27}
                    textAnchor="start"
                    fill="var(--text-primary)"
                    fontSize="12.5"
                    fontWeight="700"
                  >
                    {displayName}
                  </text>

                  {/* Live status dot + subtitle */}
                  <circle
                    cx={left + 57.5}
                    cy={top + 41}
                    r={3.2}
                    fill={statusColor}
                  />
                  <text
                    x={left + 65}
                    y={top + 44.5}
                    textAnchor="start"
                    fill="var(--text-secondary)"
                    fontSize="10.2"
                    fontWeight="500"
                  >
                    {subText}
                  </text>
                </g>
              );
            })}

            {/* LAYER 4: Central Owner Hub Card (Hero Focal Point) */}
            {owner && (() => {
              const isSelected = selectedDevice?.id === owner.id;
              const left = cx - OWNER_W / 2;
              const top = cy - OWNER_H / 2;

              return (
                <g
                  onClick={() => setSelectedId(owner.id)}
                  style={{ cursor: 'pointer' }}
                  filter="url(#ms-node-shadow)"
                >
                  {/* Soft accent halo ring */}
                  <rect
                    x={left - 4}
                    y={top - 4}
                    width={OWNER_W + 8}
                    height={OWNER_H + 8}
                    rx={19}
                    fill="none"
                    stroke="var(--accent)"
                    strokeOpacity={isSelected ? 0.45 : 0.18}
                    strokeWidth="3"
                  />

                  {/* Card body */}
                  <rect
                    x={left}
                    y={top}
                    width={OWNER_W}
                    height={OWNER_H}
                    rx={15}
                    fill="var(--bg-surface)"
                    stroke="var(--accent)"
                    strokeWidth="2.2"
                  />

                  {/* Accent hub badge */}
                  <rect
                    x={left + 11}
                    y={top + 13}
                    width={36}
                    height={36}
                    rx={10}
                    fill="var(--accent-soft)"
                  />
                  <g transform={`translate(${left + 29}, ${top + 31})`}>
                    {renderNodeGlyph('owner', owner.name, 'var(--accent)')}
                  </g>

                  <text
                    x={left + 56}
                    y={top + 28}
                    textAnchor="start"
                    fill="var(--text-primary)"
                    fontSize="13.5"
                    fontWeight="700"
                  >
                    {owner.name}
                  </text>
                  <text
                    x={left + 56}
                    y={top + 45}
                    textAnchor="start"
                    fill="var(--accent)"
                    fontSize="10.5"
                    fontWeight="600"
                  >
                    {lang === 'ru' ? 'Ваш узел · Центр' : 'Owner Hub'}
                  </text>
                </g>
              );
            })()}
          </svg>

          {/* Compact Legend Footer */}
          <div className="mt-2 pt-2.5 border-t border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
            <div className="flex flex-wrap items-center gap-3.5">
              <span className="inline-flex items-center gap-1.5">
                <span className="w-4 h-0.5 bg-[var(--accent)] inline-block rounded" />
                <span>LAN</span>
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="w-4 h-0.5 border-t-2 border-dashed border-[var(--status-ok)] inline-block" />
                <span>Yggdrasil / Tor</span>
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="w-4 h-0.5 border-t-2 border-dashed border-[var(--status-warn)] inline-block" />
                <span>{lang === 'ru' ? 'Друзья (по правам)' : 'Friends (scoped)'}</span>
              </span>
            </div>
            <span>
              {lang === 'ru'
                ? 'Нажмите на любой узел на схеме'
                : 'Click any node on the map'}
            </span>
          </div>
        </div>

        {/* Right Column: Live Selected Node Inspector + Invite / LAN Help */}
        <div className="lg:col-span-4 flex flex-col justify-between gap-4">
          {selectedDevice && (
            <div className="p-4 rounded-2xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] space-y-3.5">
              <div className="flex items-start justify-between gap-2">
                <div className="space-y-0.5 min-w-0">
                  <div className="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Выбранный узел' : 'Selected Node'}
                  </div>
                  <div className="text-sm font-semibold text-[var(--text-primary)] truncate">
                    {selectedDevice.name}
                  </div>
                  <div className="text-xs text-[var(--text-secondary)]">
                    {selectedDevice.alias} ·{' '}
                    {selectedDevice.role === 'owner'
                      ? lang === 'ru'
                        ? 'Владелец'
                        : 'Owner'
                      : selectedDevice.role === 'family'
                        ? lang === 'ru'
                          ? 'Семья'
                          : 'Family'
                        : lang === 'ru'
                          ? 'Друзья'
                          : 'Friends'}
                  </div>
                </div>
                <span
                  className="px-2 py-0.5 rounded-md text-[11px] font-semibold shrink-0"
                  style={{
                    backgroundColor: selectedReach?.reachable
                      ? 'var(--status-ok-soft)'
                      : 'var(--bg-subtle)',
                    color: selectedReach?.reachable
                      ? 'var(--status-ok)'
                      : 'var(--text-muted)',
                  }}
                >
                  {selectedDevice.isCurrent
                    ? lang === 'ru'
                      ? 'Локальный'
                      : 'Local'
                    : selectedReach?.reachable
                      ? lang === 'ru'
                        ? 'В сети'
                        : 'Online'
                      : lang === 'ru'
                        ? 'Не в сети'
                        : 'Offline'}
                </span>
              </div>

              <div className="grid grid-cols-2 gap-2 text-xs">
                <div className="p-2.5 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-hairline)]">
                  <div className="text-[10px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Активный канал' : 'Active Link'}
                  </div>
                  <div className="font-semibold text-[var(--text-primary)] mt-0.5 tabular-nums">
                    {selectedReach
                      ? transportShortLabel(selectedReach.effectiveTransport)
                      : transportShortLabel(selectedDevice.activeTransport)}
                    {selectedDevice.latencyMs !== undefined && selectedReach?.reachable
                      ? ` · ${selectedDevice.latencyMs}ms`
                      : ''}
                  </div>
                </div>
                <div className="p-2.5 rounded-xl bg-[var(--bg-surface)] border border-[var(--border-hairline)]">
                  <div className="text-[10px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Синхронизация' : 'Last Sync'}
                  </div>
                  <div className="font-semibold text-[var(--text-primary)] mt-0.5 truncate">
                    {selectedDevice.lastSync}
                  </div>
                </div>
              </div>

              <div className="text-[11px] font-mono text-[var(--text-muted)] px-2.5 py-1.5 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-hairline)] truncate">
                {selectedDevice.address}
              </div>

              <div className="flex flex-wrap items-center gap-2 pt-0.5">
                {!selectedDevice.isCurrent && selectedReach?.reachable && (
                  <>
                    <button
                      type="button"
                      onClick={() =>
                        onStartCall(selectedDevice.name, selectedDevice.address, 'video')
                      }
                      className="ms-btn-primary text-xs py-1.5 px-3 flex-1"
                    >
                      <Icon name="video" size={14} />
                      <span>{lang === 'ru' ? 'Видеозвонок' : 'Video Call'}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        onStartCall(selectedDevice.name, selectedDevice.address, 'audio')
                      }
                      className="ms-btn-secondary text-xs py-1.5 px-3"
                    >
                      <Icon name="phone" size={14} />
                      <span>{lang === 'ru' ? 'Аудио' : 'Audio'}</span>
                    </button>
                  </>
                )}
                {onOpenLanHelp && (
                  <button
                    type="button"
                    onClick={onOpenLanHelp}
                    className="ms-btn-ghost text-xs py-1.5 px-2 text-[var(--accent)] w-full justify-start"
                  >
                    <Icon name="wifi" size={14} />
                    <span>
                      {lang === 'ru'
                        ? 'Помощь с настройкой локальной сети →'
                        : 'LAN setup assistant →'}
                    </span>
                  </button>
                )}
              </div>
            </div>
          )}

          {invitePanel}
        </div>
      </div>
    </div>
  );
};
