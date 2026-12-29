import React, { useState } from 'react';
import { ChristmasGarlandMode, Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for New Year / Christmas:
 * "Winter Solstice" («Зимняя сказка») — Alpine twilight illustration with shimmering aurora,
 * North Star, snow-capped mountains, cozy timber cabin with chimney smoke, hanging frosted
 * spruce swags with swinging glass baubles, sculpted Nordic tree, popping gift box, and snowman.
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type ChristmasMood = 'hearth' | 'aurora' | 'crystal';

export interface ChristmasMoodSpec {
  id: ChristmasMood;
  labelRu: string;
  labelEn: string;
  core: string;
  mid: string;
  glow: string;
  secondary: string;
  auroraA: string;
  auroraB: string;
  auroraC: string;
  skyTopDark: string;
  skyTopLight: string;
  skyMidDark: string;
  skyMidLight: string;
  snowTintDark: string;
  snowTintLight: string;
  lights: string[];
  fireworkColors: string[];
}

export const CHRISTMAS_MOODS: Record<ChristmasMood, ChristmasMoodSpec> = {
  hearth: {
    id: 'hearth',
    labelRu: 'Камин',
    labelEn: 'Hearth',
    core: '#fff9e6',
    mid: '#fbbf24',
    glow: '#f59e0b',
    secondary: '#ef4444',
    auroraA: 'rgba(251, 191, 36, 0.28)',
    auroraB: 'rgba(239, 68, 68, 0.22)',
    auroraC: 'rgba(16, 185, 129, 0.2)',
    skyTopDark: 'rgba(245, 158, 11, 0.26)',
    skyTopLight: 'rgba(217, 119, 6, 0.14)',
    skyMidDark: 'rgba(16, 185, 129, 0.22)',
    skyMidLight: 'rgba(5, 150, 105, 0.11)',
    snowTintDark: '255, 248, 232',
    snowTintLight: '148, 108, 70',
    lights: ['#ffd15c', '#ff5964', '#34d399', '#fff3c4'],
    fireworkColors: ['#fde047', '#fb7185', '#34d399', '#fef9c3', '#fb923c'],
  },
  aurora: {
    id: 'aurora',
    labelRu: 'Аврора',
    labelEn: 'Aurora',
    core: '#ecfdf5',
    mid: '#34d399',
    glow: '#14b8a6',
    secondary: '#a78bfa',
    auroraA: 'rgba(52, 211, 153, 0.34)',
    auroraB: 'rgba(56, 189, 248, 0.28)',
    auroraC: 'rgba(167, 139, 250, 0.24)',
    skyTopDark: 'rgba(20, 184, 166, 0.3)',
    skyTopLight: 'rgba(13, 148, 136, 0.14)',
    skyMidDark: 'rgba(129, 140, 248, 0.28)',
    skyMidLight: 'rgba(99, 102, 241, 0.11)',
    snowTintDark: '220, 252, 244',
    snowTintLight: '45, 112, 122',
    lights: ['#5eead4', '#a78bfa', '#38bdf8', '#fde68a'],
    fireworkColors: ['#34d399', '#38bdf8', '#c084fc', '#fde68a', '#ecfdf5'],
  },
  crystal: {
    id: 'crystal',
    labelRu: 'Хрусталь',
    labelEn: 'Crystal',
    core: '#f8fafc',
    mid: '#7dd3fc',
    glow: '#38bdf8',
    secondary: '#e2e8f0',
    auroraA: 'rgba(125, 211, 252, 0.3)',
    auroraB: 'rgba(186, 230, 253, 0.24)',
    auroraC: 'rgba(148, 163, 184, 0.22)',
    skyTopDark: 'rgba(56, 189, 248, 0.28)',
    skyTopLight: 'rgba(2, 132, 199, 0.14)',
    skyMidDark: 'rgba(148, 163, 184, 0.24)',
    skyMidLight: 'rgba(100, 116, 139, 0.12)',
    snowTintDark: '236, 246, 255',
    snowTintLight: '51, 88, 132',
    lights: ['#e0f2fe', '#7dd3fc', '#f8fafc', '#bae6fd'],
    fireworkColors: ['#e0f2fe', '#7dd3fc', '#f8fafc', '#93c5fd', '#c4b5fd'],
  },
};

export const CHRISTMAS_MOOD_ORDER: ChristmasMood[] = ['hearth', 'aurora', 'crystal'];

/* ───────── 1. Painted Polar Sky, Aurora Borealis, North Star & Alpine Cabin ───────── */

export const ChristmasMasterpieceBackdrop: React.FC<{
  mood: ChristmasMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  chimeKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  parallax,
  chimeKey,
  hasSidebar,
  sidebarCollapsed,
}) => {
  const pal = CHRISTMAS_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftPad = !hasSidebar ? '0px' : sidebarCollapsed ? '4.25rem' : '15.5rem';

  const starPx = isAnimated ? parallax.x * -10 : 0;
  const starPy = isAnimated ? parallax.y * -6 : 0;
  const auroraPx = isAnimated ? parallax.x * -16 : 0;
  const peakPx = isAnimated ? parallax.x * 7 : 0;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none" aria-hidden="true">
      {/* Winter solstice atmospheric twilight wash */}
      <div
        className="absolute inset-0 transition-colors duration-700"
        style={{
          background: isDark
            ? `radial-gradient(64% 52% at 78% 12%, ${pal.skyTopDark} 0%, transparent 66%), radial-gradient(60% 48% at 22% 16%, ${pal.skyMidDark} 0%, transparent 68%), radial-gradient(85% 28% at 50% 100%, rgba(${pal.snowTintDark}, 0.11) 0%, transparent 72%)`
            : `radial-gradient(64% 52% at 78% 12%, ${pal.skyTopLight} 0%, transparent 66%), radial-gradient(60% 48% at 22% 16%, ${pal.skyMidLight} 0%, transparent 68%), radial-gradient(85% 26% at 50% 100%, rgba(${pal.snowTintLight}, 0.09) 0%, transparent 72%)`,
        }}
      />

      {/* Flowing Aurora Borealis ribbons across the upper polar sky */}
      <svg
        viewBox="0 0 1440 340"
        preserveAspectRatio="none"
        className={`absolute top-0 inset-x-0 w-full h-[38vh] ${isAnimated ? 'ms-xm-aurora' : ''}`}
        style={{
          opacity: isDark ? 0.85 : 0.42,
          transform: `translate3d(${auroraPx.toFixed(1)}px, 0, 0)`,
          animationDuration: isAnimated ? `${(18 / safeSpeed).toFixed(2)}s` : undefined,
        }}
      >
        <defs>
          <linearGradient id="xm-aurora-grad-1" x1="0" y1="0" x2="1" y2="0.4">
            <stop offset="0%" stopColor={pal.auroraA} stopOpacity="0" />
            <stop offset="28%" stopColor={pal.auroraA} stopOpacity="1" />
            <stop offset="62%" stopColor={pal.auroraB} stopOpacity="0.95" />
            <stop offset="100%" stopColor={pal.auroraC} stopOpacity="0" />
          </linearGradient>
          <linearGradient id="xm-aurora-grad-2" x1="0.1" y1="0" x2="0.9" y2="0.5">
            <stop offset="0%" stopColor={pal.auroraC} stopOpacity="0" />
            <stop offset="35%" stopColor={pal.auroraB} stopOpacity="0.88" />
            <stop offset="72%" stopColor={pal.auroraA} stopOpacity="0.82" />
            <stop offset="100%" stopColor={pal.auroraA} stopOpacity="0" />
          </linearGradient>
        </defs>
        <path
          d="M-40,120 C240,20 480,185 780,96 C1040,24 1260,150 1490,74 L1490,210 C1230,270 1000,148 760,218 C460,304 240,152 -40,224 Z"
          fill="url(#xm-aurora-grad-1)"
        />
        <path
          d="M-20,165 C280,82 540,214 860,124 C1120,58 1280,174 1480,118 L1480,256 C1250,298 1060,192 840,244 C520,318 260,186 -20,254 Z"
          fill="url(#xm-aurora-grad-2)"
        />
      </svg>

      {/* Crisp twinkling winter constellations & 8-point North Star */}
      <svg
        viewBox="0 0 1440 340"
        preserveAspectRatio="xMidYMin slice"
        className="absolute top-0 inset-x-0 w-full h-[44vh]"
        style={{
          opacity: isDark ? 0.88 : 0.34,
          transform: `translate3d(${(starPx * 0.45).toFixed(1)}px, ${(starPy * 0.45).toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        {/* Subtle constellation lines */}
        <g stroke={pal.core} strokeWidth="0.6" strokeOpacity="0.22" fill="none">
          <path d="M180,68 L244,44 L318,78 L384,54" />
          <path d="M590,48 L646,84 L708,58 L774,94" />
          <path d="M910,74 L978,42 L1046,80" />
        </g>
        {[
          [94, 42, 1.4], [156, 118, 1.0], [180, 68, 1.8], [244, 44, 1.5], [318, 78, 1.7],
          [384, 54, 1.2], [446, 126, 1.0], [516, 40, 1.5], [590, 48, 1.9], [646, 84, 1.2],
          [708, 58, 1.6], [774, 94, 1.8], [840, 38, 1.3], [910, 74, 1.7], [978, 42, 1.4],
          [1046, 80, 1.1], [1124, 146, 1.2], [1348, 118, 1.4], [1394, 58, 1.1],
        ].map(([cx, cy, r], i) => (
          <g key={i}>
            {r >= 1.7 && (
              <path
                d={`M${cx - 5.5},${cy} L${cx + 5.5},${cy} M${cx},${cy - 5.5} L${cx},${cy + 5.5}`}
                stroke={pal.core}
                strokeWidth="0.68"
                strokeOpacity="0.62"
                className={isAnimated ? 'ms-ambient-twinkle' : ''}
                style={isAnimated ? { animationDelay: `${((i * 0.39) % 3.2) / safeSpeed}s`, animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined}
              />
            )}
            <circle
              cx={cx}
              cy={cy}
              r={r}
              fill={i % 3 === 0 ? pal.mid : pal.core}
              className={isAnimated ? 'ms-ambient-twinkle' : ''}
              style={isAnimated ? { animationDelay: `${((i * 0.31) % 2.8) / safeSpeed}s`, animationDuration: `${(2.6 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          </g>
        ))}

        {/* Radiant 8-point North Star / Star of Bethlehem (upper right sky) */}
        <g transform="translate(1218 86)">
          <circle
            cx="0"
            cy="0"
            r="68"
            fill={pal.mid}
            fillOpacity={isDark ? 0.16 : 0.12}
            className={isAnimated ? 'ms-xm-star-breathe' : ''}
            style={isAnimated ? { animationDuration: `${(4.8 / safeSpeed).toFixed(2)}s` } : undefined}
          />
          {chimeKey > 0 && isAnimated && (
            <circle
              key={chimeKey}
              cx="0"
              cy="0"
              r="18"
              fill="none"
              stroke={pal.core}
              strokeWidth="1.8"
              className="ms-hw-bell-wave"
            />
          )}
          <g className={isAnimated ? 'ms-ambient-twinkle' : ''} style={isAnimated ? { animationDuration: `${(3.6 / safeSpeed).toFixed(2)}s` } : undefined}>
            <polygon points="0,-34 3,-5 34,0 3,5 0,34 -3,5 -34,0 -3,-5" fill={pal.core} fillOpacity="0.96" />
            <polygon points="0,-20 2.5,-2.5 20,0 2.5,2.5 0,20 -2.5,2.5 -20,0 -2.5,-2.5" fill={pal.mid} transform="rotate(45)" fillOpacity="0.82" />
            <circle cx="0" cy="0" r="4.8" fill="#ffffff" />
          </g>
        </g>
      </svg>

      {/* Bottom Alpine winter silhouette: snow-capped peaks, spruce forest & glowing timber cabin */}
      <div
        className="hidden sm:block absolute bottom-0 right-0 h-[185px] sm:h-[220px] lg:h-[248px]"
        style={{
          left: leftPad,
          transform: `translate3d(${peakPx.toFixed(1)}px, 0, 0)`,
          transition: 'transform 320ms ease-out, left 260ms ease',
        }}
      >
        <svg viewBox="0 0 1440 250" preserveAspectRatio="xMidYMax slice" className="w-full h-full">
          <defs>
            <linearGradient id="xm-mtn-far" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#1e293b' : '#94a3b8'} stopOpacity={isDark ? 0.62 : 0.28} />
              <stop offset="100%" stopColor={isDark ? '#0f172a' : '#64748b'} stopOpacity={isDark ? 0.92 : 0.42} />
            </linearGradient>
            <linearGradient id="xm-snow-slope" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#cbd5e1' : '#f1f5f9'} stopOpacity={isDark ? 0.34 : 0.72} />
              <stop offset="35%" stopColor={isDark ? '#1e293b' : '#cbd5e1'} stopOpacity={isDark ? 0.88 : 0.56} />
              <stop offset="100%" stopColor={isDark ? '#090f1d' : '#94a3b8'} stopOpacity={isDark ? 0.96 : 0.58} />
            </linearGradient>
          </defs>

          {/* Far Alpine mountain peaks with snowy caps */}
          <path d="M0,188 L150,92 L292,164 L446,112 L610,178 L792,118 L948,166 L1120,86 L1284,158 L1440,104 L1440,250 L0,250 Z" fill="url(#xm-mtn-far)" />
          <path d="M150,92 L182,126 L160,120 L144,132 L120,122 Z" fill={pal.core} fillOpacity={isDark ? 0.24 : 0.55} />
          <path d="M1120,86 L1164,126 L1138,118 L1116,132 L1082,120 Z" fill={pal.core} fillOpacity={isDark ? 0.28 : 0.58} />
          <path d="M792,118 L820,144 L796,138 L768,144 Z" fill={pal.core} fillOpacity={isDark ? 0.2 : 0.45} />

          {/* Left Nordic snow-dusted spruce cluster */}
          <g transform="translate(24 94)" fill={isDark ? '#0d2624' : '#335c56'} fillOpacity={isDark ? 0.92 : 0.58}>
            {[
              { x: 34, s: 1.0 },
              { x: 86, s: 1.18 },
              { x: 142, s: 0.88 },
              { x: 184, s: 0.72 },
            ].map((t, idx) => (
              <g key={idx} transform={`translate(${t.x} ${134 - t.s * 96}) scale(${t.s})`}>
                <path d="M0,0 L16,28 L7,26 L22,56 L10,54 L28,88 L-28,88 L-10,54 L-22,56 L-7,26 L-16,28 Z" />
                <path d="M0,0 L9,18 Q0,22 -9,18 Z" fill={pal.core} fillOpacity={isDark ? 0.24 : 0.55} />
                <path d="M-12,32 Q0,40 12,32" fill="none" stroke={pal.core} strokeOpacity={isDark ? 0.25 : 0.5} strokeWidth="2.4" strokeLinecap="round" />
                <path d="M-18,60 Q0,70 18,60" fill="none" stroke={pal.core} strokeOpacity={isDark ? 0.2 : 0.44} strokeWidth="2.6" strokeLinecap="round" />
              </g>
            ))}
          </g>

          {/* Cozy Alpine Timber Cabin nestled on the center-right snowy hillside (clear of bottom-right tree diorama) */}
          <g transform="translate(720 124)">
            {/* Chimney smoke curling gently */}
            <g className={isAnimated ? 'ms-xm-smoke' : ''} style={isAnimated ? { animationDuration: `${(5.8 / safeSpeed).toFixed(2)}s` } : undefined}>
              <path d="M108,8 C100,-12 122,-22 114,-44" stroke={pal.core} strokeOpacity={isDark ? 0.28 : 0.42} strokeWidth="6" strokeLinecap="round" fill="none" />
              <circle cx="118" cy="-54" r="5" fill={pal.core} fillOpacity={isDark ? 0.16 : 0.28} />
            </g>
            {/* Chimney */}
            <rect x="98" y="8" width="18" height="34" fill={isDark ? '#1e293b' : '#475569'} />
            {/* Cabin body */}
            <rect x="20" y="40" width="108" height="58" fill={isDark ? '#271a14' : '#6b4f3a'} stroke={isDark ? '#0f172a' : '#3e2c1f'} strokeWidth="1.2" />
            {/* Steep snowy pitched roof */}
            <path d="M6,44 L74,2 L142,44 L132,48 L74,12 L16,48 Z" fill={isDark ? '#e2e8f0' : '#f8fafc'} fillOpacity={isDark ? 0.85 : 0.96} stroke={pal.mid} strokeOpacity="0.28" strokeWidth="1" />
            {/* Timber eaves */}
            <line x1="20" y1="46" x2="128" y2="46" stroke={isDark ? '#451a03' : '#3e2c1f'} strokeWidth="2.4" />
            {/* Flickering warm hearth windows */}
            <g>
              {[
                { x: 36, y: 58, w: 18, h: 18, d: 0 },
                { x: 90, y: 58, w: 18, h: 18, d: 0.9 },
                { x: 67, y: 22, w: 14, h: 14, d: 1.5 },
              ].map((win, idx) => (
                <g key={idx}>
                  <rect
                    x={win.x}
                    y={win.y}
                    width={win.w}
                    height={win.h}
                    rx="2"
                    fill={idx === 2 ? pal.core : pal.mid}
                    className={isAnimated ? 'ms-hw-candle' : ''}
                    style={isAnimated ? { animationDelay: `${win.d / safeSpeed}s`, animationDuration: `${(2.9 / safeSpeed).toFixed(2)}s` } : undefined}
                  />
                  <line x1={win.x + win.w / 2} y1={win.y} x2={win.x + win.w / 2} y2={win.y + win.h} stroke="#451a03" strokeWidth="1.1" />
                  <line x1={win.x} y1={win.y + win.h / 2} x2={win.x + win.w} y2={win.y + win.h / 2} stroke="#451a03" strokeWidth="1.1" />
                </g>
              ))}
            </g>
            {/* Door & tiny wreath */}
            <rect x="64" y="64" width="18" height="34" rx="2" fill={isDark ? '#451a03' : '#523420'} />
            <circle cx="73" cy="75" r="4.2" fill="none" stroke="#16a34a" strokeWidth="2.2" />
            <circle cx="73" cy="71.2" r="1.2" fill="#ef4444" />
          </g>

          {/* Soft foreground rolling snowdrift */}
          <path
            d="M0,214 C210,182 420,230 710,204 C960,182 1170,214 1440,184 L1440,250 L0,250 Z"
            fill="url(#xm-snow-slope)"
          />
          {/* Crisp moonlit crest line */}
          <path
            d="M0,214 C210,182 420,230 710,204 C960,182 1170,214 1440,184"
            fill="none"
            stroke={pal.core}
            strokeOpacity={isDark ? 0.34 : 0.72}
            strokeWidth="2"
          />
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Corner Frosted Spruce Swags & Interactive Swinging Glass Baubles ───────── */

const FrostedSwagCorner: React.FC<{
  pal: ChristmasMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const leafDark = isDark ? '#0f3d2e' : '#1f5e47';
  const leafMid = isDark ? '#1a6449' : '#2f825b';
  const needleCoords = [
    [16, 12, 54, 28], [32, 16, 86, 40], [56, 20, 122, 46], [84, 22, 162, 52], [116, 22, 198, 46],
    [12, 24, 34, 72], [16, 48, 44, 108], [18, 76, 46, 142],
  ];
  return (
    <svg
      viewBox="0 0 220 180"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Draped pine boughs */}
      <path d="M0,8 C66,18 134,26 210,12" stroke="#5c3a21" strokeWidth="3.2" strokeLinecap="round" />
      <path d="M8,0 C18,52 24,104 14,162" stroke="#5c3a21" strokeWidth="2.8" strokeLinecap="round" />
      {needleCoords.map(([x1, y1, x2, y2], idx) => (
        <g key={idx}>
          <path d={`M${x1},${y1} Q${(x1 + x2) * 0.5},${(y1 + y2) * 0.5 - 8} ${x2},${y2}`} stroke={idx % 2 === 0 ? leafDark : leafMid} strokeWidth="6" strokeLinecap="round" strokeOpacity="0.82" />
          <path d={`M${x1},${y1} Q${(x1 + x2) * 0.5},${(y1 + y2) * 0.5 + 6} ${x2 - 6},${y2 + 6}`} stroke={pal.core} strokeWidth="1.3" strokeLinecap="round" strokeOpacity={isDark ? 0.36 : 0.62} />
        </g>
      ))}
      {/* Holly berries cluster */}
      {[[42, 24], [49, 28], [45, 33], [118, 28], [125, 32]].map(([cx, cy], i) => (
        <circle key={i} cx={cx} cy={cy} r="3.6" fill="#dc2626" stroke="#fca5a5" strokeWidth="0.6" />
      ))}
      {/* Golden pinecone accent */}
      <g transform="translate(88 30) rotate(18)">
        <ellipse cx="0" cy="6" rx="8" ry="11" fill="#6b4226" stroke={pal.mid} strokeOpacity="0.45" strokeWidth="0.8" />
        <path d="M-5,2 Q0,6 5,2 M-6,7 Q0,11 6,7 M-4,12 Q0,15 4,12" stroke="#d97706" strokeWidth="0.9" strokeOpacity="0.6" />
      </g>
    </svg>
  );
};

export const ChristmasInteractiveMargins: React.FC<{
  mood: ChristmasMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onBaubleChime: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onLaunchSleigh: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  hasSidebar,
  sidebarCollapsed,
  lang,
  onBaubleChime,
  onLaunchSleigh,
}) => {
  const pal = CHRISTMAS_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [swingKeys, setSwingKeys] = useState<[number, number, number]>([0, 0, 0]);
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  const triggerSwing = (idx: 0 | 1 | 2, e: React.MouseEvent<HTMLElement>, color: string) => {
    setSwingKeys((prev) => {
      const next = [...prev] as [number, number, number];
      next[idx] = prev[idx] + 1;
      return next;
    });
    onBaubleChime(e, color);
  };

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.06) }}
    >
      {/* Top-Left Frosted Spruce Swag + 2 Interactive Glass Baubles */}
      <div className={`absolute top-12 ${leftOffset} w-40 h-36 sm:w-52 sm:h-44 transition-all duration-300`}>
        <FrostedSwagCorner pal={pal} isDark={isDark} />

        {/* Ruby / Primary Hanging Bauble */}
        <div data-hotspot
          onClick={(e) => triggerSwing(0, e, pal.secondary)}
          className="absolute left-[52px] sm:left-[68px] top-[20px] rounded-full"
        >
          <div
            key={swingKeys[0]}
            className={swingKeys[0] > 0 && isAnimated ? 'ms-xm-bauble-kick' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDuration: isAnimated ? `${(5.6 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="28" height="62" viewBox="0 0 28 62" fill="none" className="overflow-visible">
              <line x1="14" y1="0" x2="14" y2="26" stroke={pal.mid} strokeWidth="1" strokeOpacity="0.8" />
              <rect x="10.5" y="25" width="7" height="5" rx="1" fill="#d97706" />
              <circle cx="14" cy="43" r="13" fill={mood === 'crystal' ? '#0284c7' : mood === 'aurora' ? '#0d9488' : '#b91c1c'} stroke={pal.core} strokeOpacity="0.35" strokeWidth="0.9" />
              <ellipse cx="9.5" cy="38" rx="4.2" ry="6" transform="rotate(-24 9.5 38)" fill="#ffffff" fillOpacity="0.36" />
              <path d="M2,43 Q14,49 26,43" stroke={pal.mid} strokeWidth="1.2" strokeOpacity="0.72" />
            </svg>
          </div>
        </div>

        {/* Gold / Mid Hanging Bauble */}
        <div data-hotspot
          onClick={(e) => triggerSwing(1, e, pal.mid)}
          className="hidden sm:block absolute left-[122px] top-[24px] rounded-full"
        >
          <div
            key={swingKeys[1]}
            className={swingKeys[1] > 0 && isAnimated ? 'ms-xm-bauble-kick' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-1.8s', animationDuration: isAnimated ? `${(6.4 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="24" height="50" viewBox="0 0 28 62" fill="none" className="overflow-visible">
              <line x1="14" y1="0" x2="14" y2="24" stroke={pal.core} strokeWidth="1" strokeOpacity="0.8" />
              <rect x="11" y="23" width="6" height="5" rx="1" fill="#f59e0b" />
              <circle cx="14" cy="40" r="12" fill={pal.mid} stroke="#ffffff" strokeOpacity="0.4" strokeWidth="0.9" />
              <ellipse cx="10" cy="35" rx="3.8" ry="5.5" transform="rotate(-24 10 35)" fill="#ffffff" fillOpacity="0.45" />
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Frosted Spruce Swag + Interactive Hanging Bauble */}
      <div className="absolute top-12 right-0 w-36 h-32 sm:w-48 sm:h-40">
        <FrostedSwagCorner pal={pal} isDark={isDark} flipX />
        <div data-hotspot
          onClick={(e) => triggerSwing(2, e, pal.core)}
          className="hidden sm:block absolute right-[70px] top-[22px] rounded-full"
        >
          <div
            key={swingKeys[2]}
            className={swingKeys[2] > 0 && isAnimated ? 'ms-xm-bauble-kick' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-0.9s', animationDuration: isAnimated ? `${(6.0 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="26" height="56" viewBox="0 0 28 62" fill="none" className="overflow-visible">
              <line x1="14" y1="0" x2="14" y2="26" stroke={pal.core} strokeWidth="1" strokeOpacity="0.78" />
              <rect x="10.5" y="25" width="7" height="5" rx="1" fill="#d97706" />
              <circle cx="14" cy="42" r="12.5" fill={mood === 'hearth' ? '#15803d' : mood === 'aurora' ? '#7c3aed' : '#38bdf8'} stroke={pal.core} strokeOpacity="0.4" strokeWidth="0.9" />
              <ellipse cx="9.8" cy="37" rx="3.8" ry="5.5" transform="rotate(-24 9.8 37)" fill="#ffffff" fillOpacity="0.42" />
            </svg>
          </div>
        </div>
      </div>

      {/* Clickable Cabin Hotspot to launch Sleigh & Reindeer */}
      <div data-hotspot
        onClick={onLaunchSleigh}
        className="hidden lg:block absolute bottom-[36px] left-[52%] w-28 h-20 rounded-xl"
        style={{ background: 'transparent' }}
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Interactive Hero Diorama: Nordic Tree, Gift & Snowman ───────── */

export const ChristmasMasterpieceDiorama: React.FC<{
  mood: ChristmasMood;
  garlandMode: ChristmasGarlandMode;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onOpenGift: (e: React.MouseEvent<HTMLElement>) => void;
  onFireworks: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  lang,
  onCycleMood,
  onOpenGift,
  onFireworks,
}) => {
  const pal = CHRISTMAS_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [giftPop, setGiftPop] = useState(0);
  const [snowmanHop, setSnowmanHop] = useState(0);

  const handleGiftClick = (e: React.MouseEvent<HTMLElement>) => {
    setGiftPop((p) => p + 1);
    onOpenGift(e);
  };

  const handleSnowmanClick = (e: React.MouseEvent<HTMLElement>) => {
    setSnowmanHop((h) => h + 1);
    onFireworks(e);
  };

  return (
    <div className="relative flex items-end pointer-events-none select-none">
      {/* Ground warm reflective snow pool */}
      <div
        className="absolute -bottom-2 -right-2 w-52 sm:w-64 h-12 rounded-full pointer-events-none transition-colors duration-500"
        style={{
          background: `radial-gradient(ellipse at center, ${pal.glow}${isDark ? '4a' : '2c'} 0%, transparent 74%)`,
        }}
      />

      {/* Interactive Wrapped Gift Box (pops lid & confetti on click!) */}
      <div data-hotspot
        onClick={handleGiftClick}
        className="hidden sm:block relative -mr-3 mb-0.5 rounded-lg transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <svg width="46" height="50" viewBox="0 0 46 50" fill="none" className="overflow-visible">
          {/* Box body */}
          <rect x="7" y="21" width="32" height="26" rx="3" fill={mood === 'crystal' ? '#0284c7' : mood === 'aurora' ? '#6d28d9' : '#b91c1c'} stroke={pal.core} strokeOpacity="0.35" strokeWidth="0.8" />
          <rect x="20" y="21" width="6" height="26" fill={pal.mid} />
          {/* Lid that springs upward on click */}
          <g
            key={giftPop}
            className={giftPop > 0 && isAnimated ? 'ms-xm-lid-pop' : ''}
            style={{ transformOrigin: '23px 18px' }}
          >
            <rect x="5" y="14" width="36" height="8" rx="2" fill={mood === 'crystal' ? '#0369a1' : mood === 'aurora' ? '#5b21b6' : '#dc2626'} />
            <rect x="20" y="14" width="6" height="8" fill={pal.mid} />
            {/* Satin bow loops */}
            <path d="M23,14 C14,4 8,10 15,14 Z" fill={pal.core} fillOpacity="0.92" />
            <path d="M23,14 C32,4 38,10 31,14 Z" fill={pal.core} fillOpacity="0.92" />
          </g>
        </svg>
      </div>

      {/* Main Sculpted Nordic Christmas Tree */}
      <div data-hotspot
        onClick={onCycleMood}
        className="relative rounded-2xl transition-transform active:scale-95 hover:scale-[1.03]"
      >
        <svg width="118" height="142" viewBox="0 0 118 142" fill="none" className="w-[68px] sm:w-[118px] h-auto overflow-visible">
          <defs>
            <linearGradient id="xm-tree-body" x1="0.2" y1="0" x2="0.8" y2="1">
              <stop offset="0%" stopColor={mood === 'crystal' ? '#0f766e' : '#1f6f52'} />
              <stop offset="55%" stopColor={mood === 'crystal' ? '#134e4a' : '#144d38'} />
              <stop offset="100%" stopColor="#092920" />
            </linearGradient>
            <radialGradient id="xm-star-halo" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity="0.85" />
              <stop offset="55%" stopColor={pal.mid} stopOpacity="0.32" />
              <stop offset="100%" stopColor={pal.mid} stopOpacity="0" />
            </radialGradient>
          </defs>

          {/* Soft back glow */}
          <ellipse cx="59" cy="80" rx="44" ry="48" fill={pal.glow} fillOpacity={isDark ? 0.14 : 0.08} />

          {/* Tree trunk */}
          <rect x="52" y="120" width="14" height="18" rx="2" fill="#451a03" />

          {/* Sculpted continuous organic spruce silhouette */}
          <path
            d="M59,20 C62,30 68,38 74,45 C68,43 64,41 61,40 C69,50 78,60 86,67 C78,65 70,63 65,61 C76,73 88,85 97,94 C86,92 75,89 69,86 C82,99 95,110 105,118 C89,122 73,122 59,122 C45,122 29,122 13,118 C23,110 36,99 49,86 C43,89 32,92 21,94 C30,85 42,73 53,61 C48,63 40,65 32,67 C40,60 49,50 57,40 C54,41 50,43 44,45 C50,38 56,30 59,20 Z"
            fill="url(#xm-tree-body)"
            stroke={pal.core}
            strokeOpacity="0.28"
            strokeWidth="0.9"
            strokeLinejoin="round"
          />

          {/* Soft snow-dusted bough rims */}
          <path d="M47,44 Q59,50 71,44" stroke="#f8fafc" strokeOpacity="0.56" strokeWidth="2.2" strokeLinecap="round" />
          <path d="M36,66 Q59,74 82,66" stroke="#f8fafc" strokeOpacity="0.5" strokeWidth="2.4" strokeLinecap="round" />
          <path d="M26,92 Q59,102 92,92" stroke="#f8fafc" strokeOpacity="0.44" strokeWidth="2.6" strokeLinecap="round" />
          <path d="M18,117 Q59,128 100,117" stroke="#f8fafc" strokeOpacity="0.38" strokeWidth="2.6" strokeLinecap="round" />

          {/* Draped shimmering gold tinsel swags */}
          <path d="M46,50 Q59,59 73,48" stroke={pal.mid} strokeOpacity="0.65" strokeWidth="1.2" strokeDasharray="2 3" />
          <path d="M34,74 Q59,86 84,72" stroke={pal.mid} strokeOpacity="0.65" strokeWidth="1.3" strokeDasharray="2 3" />
          <path d="M23,100 Q59,113 96,99" stroke={pal.mid} strokeOpacity="0.65" strokeWidth="1.4" strokeDasharray="2 3" />

          {/* Twinkling fairy lights synced to active mood */}
          {[
            [52, 42], [65, 48], [43, 64], [58, 60], [74, 66],
            [36, 86], [53, 82], [69, 88], [85, 86],
            [29, 109], [48, 107], [68, 111], [86, 108],
          ].map(([cx, cy], idx) => {
            const c = pal.lights[idx % pal.lights.length];
            return (
              <g
                key={idx}
                className={isAnimated ? 'ms-ambient-twinkle' : ''}
                style={
                  isAnimated
                    ? {
                        animationDelay: `${((idx * 0.28) % 2.4) / safeSpeed}s`,
                        animationDuration: `${(2.4 / safeSpeed).toFixed(2)}s`,
                      }
                    : undefined
                }
              >
                <circle cx={cx} cy={cy} r="5.5" fill={c} fillOpacity="0.28" />
                <circle cx={cx} cy={cy} r="2.4" fill={c} />
              </g>
            );
          })}

          {/* Radiant 8-point Tree-Topper Star */}
          <circle cx="59" cy="15" r="18" fill="url(#xm-star-halo)" className={isAnimated ? 'ms-xm-star-breathe' : ''} />
          <polygon
            points="59,1 62,10 72,11 64,17 67,27 59,21 51,27 54,17 46,11 56,10"
            fill={pal.core}
            stroke={pal.mid}
            strokeWidth="0.9"
          />
        </svg>
      </div>

      {/* Friendly Snowman (hops & triggers sky fireworks on click!) */}
      <div data-hotspot
        onClick={handleSnowmanClick}
        className="relative -ml-3 mb-0.5 rounded-xl transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <div key={snowmanHop} className={snowmanHop > 0 && isAnimated ? 'ms-xm-hop' : ''}>
          <svg width="52" height="72" viewBox="0 0 56 78" fill="none" className="w-[30px] sm:w-[52px] h-auto overflow-visible">
            <circle cx="28" cy="54" r="17" fill="#f1f5f9" stroke="#cbd5e1" strokeWidth="1" />
            <circle cx="28" cy="30" r="12" fill="#ffffff" stroke="#e2e8f0" strokeWidth="1" />
            {/* Knitted scarf */}
            <path d="M18,40 Q28,44 38,40" stroke={pal.secondary} strokeWidth="4.4" strokeLinecap="round" />
            <path d="M34,41 L37,54" stroke={pal.secondary} strokeWidth="3.8" strokeLinecap="round" />
            {/* Top hat */}
            <rect x="18" y="16" width="20" height="3.2" rx="1.5" fill="#1e293b" />
            <rect x="21" y="6" width="14" height="10.5" rx="2" fill="#0f172a" />
            <rect x="21" y="13" width="14" height="2.4" fill={pal.mid} />
            {/* Glowing warm eyes & carrot nose */}
            <circle cx="24" cy="27.5" r="2" fill="#0f172a" />
            <circle cx="32" cy="27.5" r="2" fill="#0f172a" />
            <polygon points="28,30.5 36,32.5 28,34.5" fill="#f97316" />
            {/* Coal buttons */}
            <circle cx="28" cy="50" r="1.6" fill="#334155" />
            <circle cx="28" cy="58" r="1.6" fill="#334155" />
          </svg>
        </div>
      </div>

      {/* Discrete Star button for instant sky fireworks */}
      <div data-hotspot
        onClick={onFireworks}
        className="-ml-1 mb-1 sm:mb-2 w-6 h-6 sm:w-7 sm:h-7 rounded-full border border-[var(--border-strong)] bg-[var(--bg-surface)]/80 flex items-center justify-center hover:border-[var(--accent)] transition-colors"
        style={{ color: pal.mid }}
      >
        <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2L14.5 9L21 9.5L16 14L17.5 21L12 17.2L6.5 21L8 14L3 9.5L9.5 9L12 2Z" />
        </svg>
      </div>
    </div>
  );
};
