import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Tech:
 * "NetLab & Starlink" («Серверная и Starlink») — clean, authentic computer &
 * network hardware aesthetic:
 *  - Real 19-inch server rack cabinet (1U patch panel with RJ45 loops, core switch,
 *    2U compute blades, 2U hot-swap HDD/NVMe RAID bays with latches, 1U UPS)
 *  - Iconic flat rectangular Starlink phased-array dish on tripod mast that tracks
 *    passing Starlink satellite trains overhead and locks an active uplink beam
 *  - Minimalist mesh router / gateway connected by an Ethernet cable (cycles moods)
 *  - Clean PCB corner brackets & unblurred orbital signal gauge (NO hanging charms,
 *    NO crystals, NO drones, NO wavy wind ribbons!)
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type TechMood = 'cyber' | 'matrix' | 'quantum';

export interface TechMoodSpec {
  id: TechMood;
  labelRu: string;
  labelEn: string;
  core: string;
  mid: string;
  glow: string;
  accent: string;
  ledOk: string;
  ledAct: string;
  skyTopDark: string;
  skyTopLight: string;
  skyMidDark: string;
  skyMidLight: string;
  traceRgbDark: string;
  traceRgbLight: string;
  meshRgbDark: string;
  meshRgbLight: string;
  chassisDark: string;
  chassisLight: string;
  chassisFaceDark: string;
  chassisFaceLight: string;
  chassisStrokeDark: string;
  chassisStrokeLight: string;
  dishTopDark: string;
  dishTopLight: string;
  sparkColors: string[];
}

export const TECH_MOODS: Record<TechMood, TechMoodSpec> = {
  cyber: {
    id: 'cyber',
    labelRu: 'LAN',
    labelEn: 'LAN',
    core: '#e0f2fe',
    mid: '#38bdf8',
    glow: '#0284c7',
    accent: '#22c55e',
    ledOk: '#22c55e',
    ledAct: '#fbbf24',
    skyTopDark: 'rgba(14, 165, 233, 0.16)',
    skyTopLight: 'rgba(2, 132, 199, 0.08)',
    skyMidDark: 'rgba(30, 64, 175, 0.12)',
    skyMidLight: 'rgba(3, 105, 161, 0.05)',
    traceRgbDark: '56, 189, 248',
    traceRgbLight: '2, 132, 199',
    meshRgbDark: '125, 211, 252',
    meshRgbLight: '3, 105, 161',
    chassisDark: '#0f172a',
    chassisLight: '#1e293b',
    chassisFaceDark: '#172033',
    chassisFaceLight: '#334155',
    chassisStrokeDark: '#475569',
    chassisStrokeLight: '#0f172a',
    dishTopDark: '#e2e8f0',
    dishTopLight: '#f8fafc',
    sparkColors: ['#e0f2fe', '#38bdf8', '#22c55e', '#fbbf24', '#ffffff'],
  },
  matrix: {
    id: 'matrix',
    labelRu: 'Оптика',
    labelEn: 'Fiber',
    core: '#dcfce7',
    mid: '#10b981',
    glow: '#047857',
    accent: '#38bdf8',
    ledOk: '#34d399',
    ledAct: '#38bdf8',
    skyTopDark: 'rgba(16, 185, 129, 0.16)',
    skyTopLight: 'rgba(5, 150, 105, 0.08)',
    skyMidDark: 'rgba(15, 118, 110, 0.12)',
    skyMidLight: 'rgba(4, 120, 87, 0.05)',
    traceRgbDark: '16, 185, 129',
    traceRgbLight: '5, 150, 105',
    meshRgbDark: '52, 211, 153',
    meshRgbLight: '4, 120, 87',
    chassisDark: '#0c1614',
    chassisLight: '#1a2e28',
    chassisFaceDark: '#132420',
    chassisFaceLight: '#28423b',
    chassisStrokeDark: '#3f6258',
    chassisStrokeLight: '#0f241e',
    dishTopDark: '#e2e8f0',
    dishTopLight: '#f8fafc',
    sparkColors: ['#dcfce7', '#34d399', '#10b981', '#38bdf8', '#ffffff'],
  },
  quantum: {
    id: 'quantum',
    labelRu: 'ЦОД',
    labelEn: 'NOC',
    core: '#fef3c7',
    mid: '#f59e0b',
    glow: '#b45309',
    accent: '#60a5fa',
    ledOk: '#22c55e',
    ledAct: '#fbbf24',
    skyTopDark: 'rgba(245, 158, 11, 0.15)',
    skyTopLight: 'rgba(217, 119, 6, 0.08)',
    skyMidDark: 'rgba(30, 58, 138, 0.13)',
    skyMidLight: 'rgba(37, 99, 235, 0.05)',
    traceRgbDark: '245, 158, 11',
    traceRgbLight: '180, 83, 9',
    meshRgbDark: '251, 191, 36',
    meshRgbLight: '180, 83, 9',
    chassisDark: '#111827',
    chassisLight: '#1f2937',
    chassisFaceDark: '#1f2937',
    chassisFaceLight: '#374151',
    chassisStrokeDark: '#52525b',
    chassisStrokeLight: '#111827',
    dishTopDark: '#e5e7eb',
    dishTopLight: '#f9fafb',
    sparkColors: ['#fef3c7', '#fbbf24', '#f59e0b', '#60a5fa', '#ffffff'],
  },
};

export const TECH_MOOD_ORDER: TechMood[] = ['cyber', 'matrix', 'quantum'];

/* Shared pixel anchor so subtle halo (z-[1]) and crisp orbital signal reticle (z-[19]) align exactly */
const GAUGE_POS_CLASS = 'top-[54px] right-2.5 sm:top-[136px] sm:right-14 w-11 h-11 sm:w-24 sm:h-24';

const TechSignalGauge: React.FC<{
  pal: TechMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
}> = ({ pal, isDark, isAnimated, safeSpeed }) => {
  const stroke = isDark ? pal.mid : pal.glow;
  return (
    <svg viewBox="0 0 100 100" className="w-full h-full overflow-visible" aria-hidden="true">
      {/* Subtle concentric RF horizon rings */}
      <circle cx="50" cy="50" r="42" fill="none" stroke={stroke} strokeOpacity={isDark ? '0.26' : '0.32'} strokeWidth="1" strokeDasharray="3 5" />
      <circle cx="50" cy="50" r="29" fill="none" stroke={stroke} strokeOpacity={isDark ? '0.38' : '0.42'} strokeWidth="1.1" />
      {/* Clean hairline crosshairs */}
      <line x1="50" y1="6" x2="50" y2="18" stroke={stroke} strokeOpacity="0.45" strokeWidth="1" />
      <line x1="50" y1="82" x2="50" y2="94" stroke={stroke} strokeOpacity="0.45" strokeWidth="1" />
      <line x1="6" y1="50" x2="18" y2="50" stroke={stroke} strokeOpacity="0.45" strokeWidth="1" />
      <line x1="82" y1="50" x2="94" y2="50" stroke={stroke} strokeOpacity="0.45" strokeWidth="1" />

      {/* Rotating subtle satellite tracking marker along outer orbit */}
      <g
        className={isAnimated ? 'ms-tech-orb-tick' : ''}
        style={{ transformOrigin: '50px 50px', animationDuration: isAnimated ? `${(26 / safeSpeed).toFixed(1)}s` : undefined }}
      >
        <path d="M50,8 A42,42 0 0,1 83,24" fill="none" stroke={stroke} strokeWidth="1.6" strokeOpacity={isDark ? '0.78' : '0.72'} strokeLinecap="round" />
        <circle cx="50" cy="8" r="2.8" fill={isDark ? pal.core : pal.glow} />
      </g>

      {/* Center signal-strength bars (clean real-world Wi-Fi/Starlink telemetry icon) */}
      <rect x="35" y="54" width="5" height="9" rx="1" fill={pal.mid} fillOpacity="0.82" />
      <rect x="43" y="48" width="5" height="15" rx="1" fill={pal.mid} fillOpacity="0.9" />
      <rect x="51" y="42" width="5" height="21" rx="1" fill={isDark ? pal.core : pal.glow} />
      <rect x="59" y="36" width="5" height="27" rx="1" fill={pal.accent} />
    </svg>
  );
};

/* ───────── 1. Backdrop Layer (z-[1]): Subtle Wash, Dot Blueprint Horizon & Telemetry Baseline ───────── */

export const TechMasterpieceBackdrop: React.FC<{
  mood: TechMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  pingKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, pingKey, hasSidebar, sidebarCollapsed }) => {
  const pal = TECH_MOODS[mood];
  const isDark = themeMode === 'dark';
  const auraPx = parallax.x * -8;
  const auraPy = parallax.y * -5;
  const gridPx = parallax.x * 6;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const lineColor = isDark ? pal.mid : pal.glow;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Subtle engineering ambient gradient */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(58% 46% at 86% 18%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(52% 40% at 16% 24%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(84% 34% at 50% 100%, ${isDark ? 'rgba(2, 6, 23, 0.56)' : 'rgba(226, 232, 240, 0.42)'} 0%, transparent 74%)`,
          ].join(', '),
        }}
      />

      {/* Quiet radial glow behind top-right signal gauge */}
      <div
        className={`absolute ${GAUGE_POS_CLASS} transition-transform duration-500 ease-out`}
        style={{ transform: `translate3d(${auraPx.toFixed(1)}px, ${auraPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 200 200" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="tech-gauge-glow" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.26' : '0.16'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>
          <circle cx="100" cy="100" r="190" fill="url(#tech-gauge-glow)" />
        </svg>
      </div>

      {/* Subtle architectural perspective grid along bottom horizon */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[176px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${gridPx.toFixed(1)}px, 0, 0)`,
          WebkitMaskImage: 'linear-gradient(0deg, rgba(0,0,0,0.88) 0%, rgba(0,0,0,0.28) 54%, transparent 100%)',
          maskImage: 'linear-gradient(0deg, rgba(0,0,0,0.88) 0%, rgba(0,0,0,0.28) 54%, transparent 100%)',
        }}
      >
        <svg viewBox="0 0 1440 180" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Clean orthogonal blueprint grid */}
          {Array.from({ length: 19 }, (_, i) => (
            <line
              key={`v-${i}`}
              x1={i * 80}
              y1="10"
              x2={i * 80}
              y2="180"
              stroke={lineColor}
              strokeOpacity={isDark ? '0.10' : '0.10'}
              strokeWidth="1"
            />
          ))}
          {[42, 78, 114, 150].map((y, idx) => (
            <line
              key={`h-${idx}`}
              x1="0"
              y1={y}
              x2="1440"
              y2={y}
              stroke={lineColor}
              strokeOpacity={isDark ? `${0.07 + idx * 0.03}` : `${0.06 + idx * 0.028}`}
              strokeWidth="1"
            />
          ))}

          {/* Crisp square-wave telemetry baseline across bottom edge */}
          <path
            d="M0,152 L240,152 L252,136 L264,152 L420,152 L428,142 L436,158 L446,152 L680,152 L690,130 L702,152 L900,152 L910,140 L920,152 L1140,152 L1152,138 L1164,152 L1440,152"
            fill="none"
            stroke={lineColor}
            strokeOpacity={isDark ? '0.26' : '0.22'}
            strokeWidth="1.2"
          />

          {/* Interactive ping echo ellipse on horizon */}
          {pingKey > 0 && (
            <g key={pingKey} transform="translate(720 148)">
              <ellipse cx="0" cy="0" rx="28" ry="8" fill="none" stroke={pal.core} strokeWidth="1.8" className={isAnimated ? 'ms-tech-ping' : ''} />
              <ellipse cx="0" cy="0" rx="16" ry="4.5" fill="none" stroke={pal.mid} strokeWidth="1.3" className={isAnimated ? 'ms-tech-ping' : ''} style={{ animationDelay: '0.16s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Clean Hardware PCB Corner Brackets & Orbital Signal Gauge (z-[19], NO hanging garlands) ───────── */

const TechPcbCorner: React.FC<{
  pal: TechMoodSpec;
  isDark: boolean;
  flipX?: boolean;
  labelLeft?: string;
}> = ({ pal, isDark, flipX = false, labelLeft }) => {
  const stroke = isDark ? pal.mid : pal.glow;
  return (
    <svg
      viewBox="0 0 220 130"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Crisp chamfered outer PCB edge */}
      <path d="M8,108 L8,26 L26,8 L198,8" stroke={stroke} strokeOpacity={isDark ? '0.45' : '0.38'} strokeWidth="1.5" strokeLinejoin="round" />
      {/* Secondary parallel copper trace */}
      <path d="M16,74 L16,30 L30,16 L126,16" stroke={stroke} strokeOpacity={isDark ? '0.25' : '0.24'} strokeWidth="1" />
      {/* Branching 45-degree bus spurs with clean vias */}
      <path d="M56,8 L68,20 L108,20" stroke={stroke} strokeOpacity={isDark ? '0.34' : '0.28'} strokeWidth="1" />
      <circle cx="110" cy="20" r="2.3" fill={isDark ? '#0f172a' : '#f8fafc'} stroke={stroke} strokeWidth="1.2" />
      <path d="M8,52 L22,66 L22,94" stroke={stroke} strokeOpacity={isDark ? '0.26' : '0.22'} strokeWidth="1" />
      <circle cx="22" cy="96" r="2.1" fill={pal.accent} fillOpacity="0.82" />
      <circle cx="26" cy="8" r="2.4" fill={stroke} />
      {/* Tiny RJ45 / LED status bar ticks */}
      {[150, 158, 166, 174].map((x, idx) => (
        <rect
          key={x}
          x={x}
          y="13"
          width="5"
          height="2.8"
          rx="0.8"
          fill={idx === 2 ? pal.ledAct : idx === 0 ? pal.ledOk : stroke}
          opacity={isDark ? '0.78' : '0.68'}
        />
      ))}
      {labelLeft && !flipX && (
        <text x="34" y="34" fill={stroke} fillOpacity={isDark ? '0.42' : '0.46'} fontSize="7.5" fontFamily="monospace" letterSpacing="1">
          {labelLeft}
        </text>
      )}
    </svg>
  );
};

export const TechInteractiveMargins: React.FC<{
  mood: TechMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSummonSatellites: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  parallax = { x: 0, y: 0 },
  hasSidebar,
  sidebarCollapsed,
  lang,
  onSummonSatellites,
}) => {
  const pal = TECH_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const auraPx = parallax.x * -8;
  const auraPy = parallax.y * -5;

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.04) }}
    >
      {/* Crisp unblurred signal-strength orbital gauge in open upper-right corner */}
      <div
        className={`pointer-events-none absolute ${GAUGE_POS_CLASS} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${auraPx.toFixed(1)}px, ${auraPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.88 : 0.84,
        }}
      >
        <TechSignalGauge pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Left Clean PCB Corner Bracket (no hanging charms!) */}
      <div className={`absolute top-12 ${leftOffset} w-32 h-20 sm:w-52 sm:h-32 transition-all duration-300`}>
        <TechPcbCorner pal={pal} isDark={isDark} labelLeft={mood === 'matrix' ? 'SFP+' : mood === 'quantum' ? 'NOC-01' : 'ETH0'} />
      </div>

      {/* Top-Right Clean PCB Corner Bracket */}
      <div className="absolute top-12 right-0 w-28 h-20 sm:w-48 sm:h-28">
        <TechPcbCorner pal={pal} isDark={isDark} flipX />
      </div>

      {/* Hidden center horizon hotspot -> triggers Starlink satellite train + uplink */}
      <div data-hotspot
        onClick={onSummonSatellites}
        className="hidden lg:block absolute bottom-[22px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Authentic Hardware Diorama (z-[22]): 19" Server Rack + Mesh Router + Starlink Dish ───────── */

export const TechMasterpieceDiorama: React.FC<{
  mood: TechMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onRackBurst: (e: React.MouseEvent<HTMLElement>) => void;
  onPing: () => void;
  onLaunchSatellites: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onRackBurst, onPing, onLaunchSatellites }) => {
  const pal = TECH_MOODS[mood];
  const isDark = themeMode === 'dark';
  const cabinet = isDark ? pal.chassisDark : pal.chassisLight;
  const face = isDark ? pal.chassisFaceDark : pal.chassisFaceLight;
  const rim = isDark ? pal.chassisStrokeDark : pal.chassisStrokeLight;
  const [rackKey, setRackKey] = useState(0);
  const [dishKey, setDishKey] = useState(0);

  return (
    <div className="relative flex items-end gap-1 sm:gap-2 select-none">
      {/* Ground patch-cord jumper connecting Rack -> Router -> Starlink dish */}
      <svg
        viewBox="0 0 210 18"
        fill="none"
        className="hidden sm:block pointer-events-none absolute -bottom-0.5 left-10 w-[184px] h-[18px] -z-10"
        aria-hidden="true"
      >
        <path d="M8,6 C26,15 44,15 62,10" stroke={isDark ? '#475569' : '#64748b'} strokeWidth="2.2" strokeLinecap="round" />
        <path d="M96,10 C122,16 144,16 168,8" stroke={isDark ? '#475569' : '#64748b'} strokeWidth="2.2" strokeLinecap="round" />
        <path d="M8,6 C26,15 44,15 62,10" stroke={pal.mid} strokeOpacity="0.45" strokeWidth="0.9" strokeDasharray="3 4" />
        <path d="M96,10 C122,16 144,16 168,8" stroke={pal.mid} strokeOpacity="0.45" strokeWidth="0.9" strokeDasharray="3 4" />
      </svg>

      {/* 1. Real 19" Server Rack Cabinet (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setRackKey((k) => k + 1);
          onRackBurst(e);
        }}
        className="hidden sm:block group rounded-md"
      >
        <div key={rackKey} className={rackKey > 0 && isAnimated ? 'ms-tech-rack-pulse' : ''}>
          <svg width="70" height="104" viewBox="0 0 70 104" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-[1.03]">
            {/* Ground shadow */}
            <ellipse cx="35" cy="99" rx="31" ry="4" fill="#000000" opacity={isDark ? '0.42' : '0.18'} />
            {/* Cabinet leveling feet */}
            <rect x="9" y="96" width="8" height="3.5" rx="1" fill="#0f172a" />
            <rect x="53" y="96" width="8" height="3.5" rx="1" fill="#0f172a" />

            {/* Outer steel 19" cabinet housing */}
            <rect x="5" y="6" width="60" height="91" rx="3" fill={cabinet} stroke={rim} strokeWidth="1.4" />
            {/* Top exhaust vent slots */}
            {[16, 24, 32, 40, 48].map((x) => (
              <rect key={`tv-${x}`} x={x} y="9" width="5" height="1.6" rx="0.8" fill={rim} opacity="0.65" />
            ))}
            {/* Side rack mounting rails */}
            <rect x="8.5" y="13" width="3" height="80" fill="#0b1120" opacity="0.7" />
            <rect x="58.5" y="13" width="3" height="80" fill="#0b1120" opacity="0.7" />

            {/* Unit 1: 1U Patch Panel (RJ45 ports + tiny patch loops) */}
            <rect x="12" y="14" width="46" height="10" rx="1" fill={face} stroke="#334155" strokeWidth="0.8" />
            {[15, 20, 25, 30, 35, 40, 45, 50].map((x) => (
              <rect key={`p-${x}`} x={x} y="16.5" width="3.5" height="4.8" rx="0.4" fill="#090d16" stroke="#475569" strokeWidth="0.45" />
            ))}

            {/* Unit 2: 1U Core Switch (glowing link LEDs + SFP+ uplinks) */}
            <rect x="12" y="26" width="46" height="10.5" rx="1" fill={face} stroke="#334155" strokeWidth="0.8" />
            {[15, 20, 25, 30, 35, 40].map((x, idx) => (
              <g key={`sw-${x}`}>
                <rect x={x} y="29.5" width="3.4" height="4.4" rx="0.4" fill="#090d16" />
                <circle
                  cx={x + 1.7}
                  cy="27.9"
                  r="1"
                  fill={idx % 3 === 1 ? pal.ledAct : pal.ledOk}
                  className={isAnimated ? (idx % 2 === 0 ? 'ms-tech-led-blink' : 'ms-tech-led-fast') : ''}
                  style={{ animationDelay: `${(idx * 0.27).toFixed(2)}s` }}
                />
              </g>
            ))}
            {/* Dual SFP+ fiber cages */}
            <rect x="46.5" y="28.5" width="4.2" height="5.4" rx="0.5" fill="#090d16" stroke={pal.mid} strokeWidth="0.65" />
            <rect x="52" y="28.5" width="4.2" height="5.4" rx="0.5" fill="#090d16" stroke={pal.mid} strokeWidth="0.65" />
            {/* Tiny jumper patch cords connecting Patch Panel -> Core Switch */}
            <path d="M16.7,21 C16.7,25 16.7,25 16.7,29.5" stroke={pal.mid} strokeWidth="1" strokeLinecap="round" opacity="0.8" />
            <path d="M31.7,21 C31.7,25.5 36.7,25.5 36.7,29.5" stroke={pal.accent} strokeWidth="1" strokeLinecap="round" opacity="0.72" />

            {/* Unit 3: 2U Compute Server Blade (ventilated mesh + power LED) */}
            <rect x="12" y="38.5" width="46" height="15" rx="1" fill={face} stroke="#334155" strokeWidth="0.8" />
            {/* Left cooling grille */}
            {[15, 19, 23, 27, 31, 35, 39, 43].map((x) => (
              <g key={`vg-${x}`} opacity="0.6">
                <rect x={x} y="41.5" width="2.2" height="2.4" rx="0.4" fill="#090d16" />
                <rect x={x} y="45.2" width="2.2" height="2.4" rx="0.4" fill="#090d16" />
                <rect x={x} y="48.9" width="2.2" height="2.4" rx="0.4" fill="#090d16" />
              </g>
            ))}
            {/* Drive badge / power & NIC LEDs */}
            <circle cx="52.5" cy="43" r="1.5" fill={pal.mid} className={isAnimated ? 'ms-tech-led-blink' : ''} />
            <rect x="49" y="47.5" width="6.5" height="2.2" rx="0.8" fill={pal.ledOk} opacity="0.85" />

            {/* Unit 4: 2U Storage NAS / RAID (4 unmistakable hot-swap HDD caddies with latches) */}
            <rect x="12" y="55.5" width="46" height="24" rx="1" fill={cabinet} stroke="#334155" strokeWidth="0.8" />
            {[57.5, 63, 68.5, 74].map((y, idx) => (
              <g key={`hdd-${y}`}>
                <rect x="14" y={y} width="42" height="4.4" rx="0.7" fill={face} stroke="#475569" strokeWidth="0.45" />
                {/* Drive latch button */}
                <rect x="15.2" y={y + 0.9} width="5.5" height="2.6" rx="0.4" fill={idx === 2 ? pal.mid : '#64748b'} opacity="0.85" />
                {/* Drive perf vents */}
                <line x1="23" y1={y + 2.2} x2="45" y2={y + 2.2} stroke="#090d16" strokeWidth="1.2" strokeDasharray="2 1.8" />
                {/* Activity LED */}
                <circle
                  cx="51.5"
                  cy={y + 2.2}
                  r="1.1"
                  fill={idx === 1 ? pal.ledAct : pal.mid}
                  className={isAnimated ? 'ms-tech-led-fast' : ''}
                  style={{ animationDelay: `${(idx * 0.38).toFixed(2)}s` }}
                />
              </g>
            ))}

            {/* Unit 5: 1U UPS / Power Distribution Unit */}
            <rect x="12" y="81.5" width="46" height="11.5" rx="1" fill={face} stroke="#334155" strokeWidth="0.8" />
            {/* Small monochrome LCD voltage readout */}
            <rect x="15" y="84" width="14" height="6.4" rx="0.8" fill="#09131c" stroke={pal.mid} strokeOpacity="0.55" strokeWidth="0.6" />
            <line x1="17" y1="86.5" x2="26.5" y2="86.5" stroke={pal.mid} strokeWidth="0.9" strokeOpacity="0.85" />
            <line x1="17" y1="88.7" x2="23" y2="88.7" stroke={pal.ledOk} strokeWidth="0.9" strokeOpacity="0.85" />
            {/* Right vent slits & green ONLINE indicator */}
            {[34, 38, 42, 46].map((x) => (
              <rect key={`uv-${x}`} x={x} y="84" width="2" height="6.4" rx="0.5" fill="#090d16" />
            ))}
            <circle cx="52.5" cy="87.2" r="1.4" fill={pal.ledOk} />

            {/* Subtle rack mounting screw dots */}
            {[19, 31, 46, 67, 87].map((y) => (
              <React.Fragment key={`scr-${y}`}>
                <circle cx="10" cy={y} r="0.8" fill="#94a3b8" opacity="0.6" />
                <circle cx="60" cy={y} r="0.8" fill="#94a3b8" opacity="0.6" />
              </React.Fragment>
            ))}
          </svg>
        </div>
      </div>

      {/* 2. Minimalist Home Mesh Router / Gateway (clicking cycles LAN / Оптика / ЦОД) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-lg"
      >
        <svg width="54" height="62" viewBox="0 0 54 62" fill="none" className="w-[40px] h-[46px] sm:w-[54px] sm:h-[62px] overflow-visible transition-transform duration-300 group-hover:scale-105">
          {/* Subtle dual-band Wi-Fi micro arcs above gateway */}
          <g opacity={isDark ? '0.82' : '0.72'}>
            <path d="M21,21 Q27,15 33,21" stroke={pal.mid} strokeWidth="1.4" strokeLinecap="round" className={isAnimated ? 'ms-tech-wifi-arc' : ''} />
            <path d="M16.5,16.5 Q27,7 37.5,16.5" stroke={pal.mid} strokeWidth="1.2" strokeLinecap="round" className={isAnimated ? 'ms-tech-wifi-arc' : ''} style={{ animationDelay: '0.45s' }} />
            <path d="M12,12 Q27,-1 42,12" stroke={pal.accent} strokeWidth="1" strokeLinecap="round" className={isAnimated ? 'ms-tech-wifi-arc' : ''} style={{ animationDelay: '0.9s' }} />
          </g>

          {/* Ground shadow */}
          <ellipse cx="27" cy="57" rx="22" ry="4" fill="#000000" opacity={isDark ? '0.38' : '0.16'} />

          {/* Clean vertical router chassis (sleek matte white/slate Ubiquiti/mesh feel) */}
          <rect x="9" y="25" width="36" height="31" rx="6" fill={isDark ? '#1e293b' : '#f8fafc'} stroke={isDark ? pal.mid : rim} strokeOpacity={isDark ? '0.68' : '0.85'} strokeWidth="1.4" />
          {/* Top recessed bezel */}
          <rect x="14" y="28.5" width="26" height="4" rx="2" fill={isDark ? '#0f172a' : '#e2e8f0'} />
          {/* Subtle front status LED lightbar */}
          <rect x="16" y="36" width="22" height="2.4" rx="1.2" fill={pal.mid} className={isAnimated ? 'ms-tech-led-blink' : ''} />
          {/* Minimal ventilation lines & port dots */}
          <line x1="16" y1="43" x2="38" y2="43" stroke={isDark ? '#334155' : '#cbd5e1'} strokeWidth="1.2" strokeLinecap="round" />
          <line x1="16" y1="47" x2="38" y2="47" stroke={isDark ? '#334155' : '#cbd5e1'} strokeWidth="1.2" strokeLinecap="round" />
          {[19, 24.3, 29.6, 35].map((x, idx) => (
            <circle key={`rl-${x}`} cx={x} cy="51.5" r="1.2" fill={idx === 0 ? pal.ledOk : idx === 1 ? pal.mid : idx === 2 ? pal.ledAct : '#64748b'} />
          ))}
        </svg>
      </div>

      {/* 3. Authentic Flat Rectangular Starlink Phased-Array Dish Antenna (click launches Starlink train!) */}
      <div data-hotspot
        onClick={(e) => {
          setDishKey((k) => k + 1);
          onLaunchSatellites(e);
        }}
        className="group rounded-lg"
      >
        <div key={dishKey} className={dishKey > 0 && isAnimated ? 'ms-tech-rack-pulse' : ''}>
          <svg width="96" height="106" viewBox="0 0 96 106" fill="none" className="w-[66px] h-[74px] sm:w-[96px] sm:h-[106px] overflow-visible transition-transform duration-300 group-hover:scale-[1.04]">
            <defs>
              <linearGradient id={`sl-uplink-${pal.id}`} x1="0.5" y1="1" x2="0.5" y2="0">
                <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.32' : '0.24'} />
                <stop offset="65%" stopColor={pal.core} stopOpacity="0.06" />
                <stop offset="100%" stopColor={pal.core} stopOpacity="0" />
              </linearGradient>
              <linearGradient id={`sl-dish-face-${pal.id}`} x1="0" y1="0" x2="1" y2="1">
                <stop offset="0%" stopColor="#ffffff" />
                <stop offset="62%" stopColor={isDark ? '#cbd5e1' : '#e2e8f0'} />
                <stop offset="100%" stopColor={isDark ? '#94a3b8' : '#cbd5e1'} />
              </linearGradient>
            </defs>

            {/* Ground shadow */}
            <ellipse cx="48" cy="100" rx="28" ry="4.5" fill="#000000" opacity={isDark ? '0.42' : '0.18'} />

            {/* Subtle upward RF uplink beam emitted cleanly from phased-array face */}
            <polygon
              points="41,44 55,44 26,-16 8,-16"
              fill={`url(#sl-uplink-${pal.id})`}
              className={isAnimated ? 'ms-tech-uplink-pulse' : ''}
              style={{ animationDuration: isAnimated ? `${(4.2 / safeSpeed).toFixed(2)}s` : undefined }}
            />

            {/* Routing cable dropping gently from stem base */}
            <path d="M51,78 C55,92 40,98 20,97" stroke={isDark ? '#475569' : '#64748b'} strokeWidth="1.9" strokeLinecap="round" fill="none" />

            {/* Four-legged iconic Starlink X-stand tripod */}
            <path d="M48,79 L23,98" stroke={isDark ? '#64748b' : '#475569'} strokeWidth="3.2" strokeLinecap="round" />
            <path d="M48,79 L73,98" stroke={isDark ? '#64748b' : '#475569'} strokeWidth="3.2" strokeLinecap="round" />
            <path d="M48,79 L36,102" stroke={isDark ? '#334155' : '#1e293b'} strokeWidth="2.8" strokeLinecap="round" />
            <path d="M48,79 L60,102" stroke={isDark ? '#334155' : '#1e293b'} strokeWidth="2.8" strokeLinecap="round" />
            {/* Stand hub collar */}
            <rect x="43.5" y="75" width="9" height="7" rx="2" fill={isDark ? '#334155' : '#475569'} />

            {/* Vertical dark graphite mast stem */}
            <rect x="46" y="48" width="4.4" height="28" rx="1.6" fill={isDark ? '#94a3b8' : '#334155'} />
            {/* Tilt hinge joint */}
            <circle cx="48.2" cy="49" r="3.4" fill={isDark ? '#475569' : '#1e293b'} stroke={isDark ? '#cbd5e1' : '#64748b'} strokeWidth="0.9" />

            {/* Iconic Flat Rectangular Starlink Phased-Array Dish (tilted up-left toward satellite orbit) */}
            <g
              className={isAnimated ? 'ms-tech-dish-track' : ''}
              style={{ transformOrigin: '48px 49px', animationDuration: isAnimated ? `${(9.5 / safeSpeed).toFixed(1)}s` : undefined }}
            >
              {/* Dark graphite underside thickness rim */}
              <path
                d="M17,32 Q15,28 19,26 L75,45 Q79,47 77,51 L73,57 Q71,60 67,58 L19,40 Q15,38 17,34 Z"
                fill={isDark ? '#334155' : '#475569'}
              />
              {/* Crisp flat white/silver phased-array top face */}
              <path
                d="M16,29 Q14,25 18,23 L76,43 Q80,45 78,49 L74,54 Q72,57 68,55 L18,37 Q14,35 16,31 Z"
                fill={`url(#sl-dish-face-${pal.id})`}
                stroke={isDark ? '#e2e8f0' : '#94a3b8'}
                strokeWidth="0.9"
                strokeLinejoin="round"
              />
              {/* Ultra-subtle phased-array cell seam lines */}
              <line x1="29" y1="27" x2="65" y2="53" stroke="#94a3b8" strokeOpacity="0.28" strokeWidth="0.7" />
              <line x1="45" y1="32" x2="50" y2="48" stroke="#94a3b8" strokeOpacity="0.24" strokeWidth="0.7" />
              <line x1="23" y1="34" x2="71" y2="46" stroke="#94a3b8" strokeOpacity="0.22" strokeWidth="0.7" />
              {/* Tiny active link status LED dot on rim */}
              <circle cx="67.5" cy="53" r="1.4" fill={pal.mid} className={isAnimated ? 'ms-tech-led-blink' : ''} />
            </g>
          </svg>
        </div>
      </div>

      {/* 4. Compact Ping Trigger Button */}
      <div data-hotspot
        onClick={onPing}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(15, 23, 42, 0.82)' : 'rgba(255, 255, 255, 0.92)',
          borderColor: `${pal.mid}88`,
          color: isDark ? pal.core : pal.glow,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
          <path d="M5 12.55a11 11 0 0 1 14.08 0" />
          <path d="M8.53 16.11a6 6 0 0 1 6.95 0" />
          <circle cx="12" cy="19.5" r="1.2" fill="currentColor" />
        </svg>
      </div>
    </div>
  );
};
