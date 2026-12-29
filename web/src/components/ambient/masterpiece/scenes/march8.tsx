import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for 8 March:
 * "Spring Reverie" («Весенний сад») — luminous dawn garden sanctuary celebrating
 * blossoming sakura, golden mimosa, swaying tulips, wrought-iron garden gazebo over a
 * water-lily pond, porcelain rose-tea cup, crystal tulip vase, fluttering spring butterflies,
 * soaring swallows, and interactive blossom charms.
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type March8Mood = 'sakura' | 'mimosa' | 'lilac';

export interface March8PetalSwatch {
  base: string;
  tip: string;
  edge: string;
}

export interface March8MoodSpec {
  id: March8Mood;
  labelRu: string;
  labelEn: string;
  core: string;
  mid: string;
  glow: string;
  accent: string;
  skyTopDark: string;
  skyTopLight: string;
  skyMidDark: string;
  skyMidLight: string;
  mistRgbDark: string;
  mistRgbLight: string;
  ribbonRgbDark: string;
  ribbonRgbLight: string;
  pondTopDark: string;
  pondTopLight: string;
  canopyA: string;
  canopyB: string;
  canopyC: string;
  mimosaA: string;
  mimosaB: string;
  tulipA: string;
  tulipB: string;
  tulipC: string;
  ribbonColor: string;
  cupColor: string;
  butterflyPalettes: [string, string, string][]; // [outer, inner, rim]
  petalPalettesDark: March8PetalSwatch[];
  petalPalettesLight: March8PetalSwatch[];
  showerColors: string[];
}

export const MARCH8_MOODS: Record<March8Mood, March8MoodSpec> = {
  sakura: {
    id: 'sakura',
    labelRu: 'Сакура',
    labelEn: 'Sakura',
    core: '#fff1f2',
    mid: '#f9a8d4',
    glow: '#f472b6',
    accent: '#fde68a',
    skyTopDark: 'rgba(244, 114, 182, 0.28)',
    skyTopLight: 'rgba(236, 72, 153, 0.14)',
    skyMidDark: 'rgba(253, 224, 71, 0.18)',
    skyMidLight: 'rgba(251, 191, 36, 0.12)',
    mistRgbDark: '249, 168, 212',
    mistRgbLight: '190, 24, 93',
    ribbonRgbDark: '255, 228, 230',
    ribbonRgbLight: '157, 23, 77',
    pondTopDark: '#4a1936',
    pondTopLight: '#fbcfe8',
    canopyA: '#f472b6',
    canopyB: '#fbcfe8',
    canopyC: '#fda4af',
    mimosaA: '#facc15',
    mimosaB: '#fef08a',
    tulipA: '#fb7185',
    tulipB: '#f472b6',
    tulipC: '#fde047',
    ribbonColor: '#f43f5e',
    cupColor: '#fce7f3',
    butterflyPalettes: [
      ['#fda4af', '#fff1f2', '#fbbf24'],
      ['#fde047', '#fef9c3', '#f472b6'],
      ['#f9a8d4', '#fdf2f8', '#f59e0b'],
    ],
    petalPalettesDark: [
      { base: '#fff1f2', tip: '#f472b6', edge: '#fbcfe8' },
      { base: '#fdf2f8', tip: '#fb7185', edge: '#fecdd3' },
      { base: '#fef9c3', tip: '#f9a8d4', edge: '#fef08a' },
      { base: '#ffe4e6', tip: '#ec4899', edge: '#fbcfe8' },
      { base: '#fff7ed', tip: '#fda4af', edge: '#fed7aa' },
    ],
    petalPalettesLight: [
      { base: '#fbcfe8', tip: '#db2777', edge: '#9d174d' },
      { base: '#fecdd3', tip: '#e11d48', edge: '#be123c' },
      { base: '#f9a8d4', tip: '#be185d', edge: '#831843' },
      { base: '#fde68a', tip: '#e11d48', edge: '#f59e0b' },
      { base: '#fda4af', tip: '#ec4899', edge: '#9d174d' },
    ],
    showerColors: ['#fff1f2', '#f9a8d4', '#fda4af', '#fde047', '#fbcfe8', '#ffffff'],
  },
  mimosa: {
    id: 'mimosa',
    labelRu: 'Мимоза',
    labelEn: 'Mimosa',
    core: '#fefce8',
    mid: '#facc15',
    glow: '#f59e0b',
    accent: '#6ee7b7',
    skyTopDark: 'rgba(250, 204, 21, 0.27)',
    skyTopLight: 'rgba(234, 179, 8, 0.16)',
    skyMidDark: 'rgba(52, 211, 153, 0.19)',
    skyMidLight: 'rgba(16, 185, 129, 0.12)',
    mistRgbDark: '253, 224, 71',
    mistRgbLight: '161, 98, 7',
    ribbonRgbDark: '254, 249, 195',
    ribbonRgbLight: '133, 77, 14',
    pondTopDark: '#164e3f',
    pondTopLight: '#fef08a',
    canopyA: '#eab308',
    canopyB: '#fde047',
    canopyC: '#fb923c',
    mimosaA: '#facc15',
    mimosaB: '#fef9c3',
    tulipA: '#fbbf24',
    tulipB: '#fb7185',
    tulipC: '#fef08a',
    ribbonColor: '#10b981',
    cupColor: '#fef9c3',
    butterflyPalettes: [
      ['#fde047', '#fefce8', '#34d399'],
      ['#6ee7b7', '#ecfdf5', '#facc15'],
      ['#fdba74', '#fff7ed', '#f59e0b'],
    ],
    petalPalettesDark: [
      { base: '#fefce8', tip: '#facc15', edge: '#fde047' },
      { base: '#fff7ed', tip: '#fb923c', edge: '#fed7aa' },
      { base: '#fef9c3', tip: '#eab308', edge: '#fef08a' },
      { base: '#fff1f2', tip: '#fda4af', edge: '#fde68a' },
      { base: '#ecfdf5', tip: '#6ee7b7', edge: '#fef08a' },
    ],
    petalPalettesLight: [
      { base: '#fef08a', tip: '#ca8a04', edge: '#854d0e' },
      { base: '#fde68a', tip: '#d97706', edge: '#92400e' },
      { base: '#fed7aa', tip: '#ea580c', edge: '#9a3412' },
      { base: '#fecdd3', tip: '#e11d48', edge: '#be123c' },
      { base: '#a7f3d0', tip: '#059669', edge: '#065f46' },
    ],
    showerColors: ['#fefce8', '#fde047', '#fbbf24', '#6ee7b7', '#fdba74', '#ffffff'],
  },
  lilac: {
    id: 'lilac',
    labelRu: 'Сирень',
    labelEn: 'Lilac',
    core: '#faf5ff',
    mid: '#d8b4fe',
    glow: '#a855f7',
    accent: '#fbcfe8',
    skyTopDark: 'rgba(192, 132, 252, 0.30)',
    skyTopLight: 'rgba(147, 51, 234, 0.14)',
    skyMidDark: 'rgba(244, 114, 182, 0.21)',
    skyMidLight: 'rgba(219, 39, 119, 0.11)',
    mistRgbDark: '216, 180, 254',
    mistRgbLight: '107, 33, 168',
    ribbonRgbDark: '243, 232, 255',
    ribbonRgbLight: '88, 28, 135',
    pondTopDark: '#2e1065',
    pondTopLight: '#e9d5ff',
    canopyA: '#a855f7',
    canopyB: '#e9d5ff',
    canopyC: '#f472b6',
    mimosaA: '#facc15',
    mimosaB: '#fef08a',
    tulipA: '#c084fc',
    tulipB: '#f472b6',
    tulipC: '#f5d0fe',
    ribbonColor: '#9333ea',
    cupColor: '#f3e8ff',
    butterflyPalettes: [
      ['#d8b4fe', '#faf5ff', '#f472b6'],
      ['#f9a8d4', '#fdf2f8', '#c084fc'],
      ['#fde68a', '#fefce8', '#a855f7'],
    ],
    petalPalettesDark: [
      { base: '#faf5ff', tip: '#c084fc', edge: '#e9d5ff' },
      { base: '#fdf4ff', tip: '#e879f9', edge: '#f5d0fe' },
      { base: '#fff1f2', tip: '#f472b6', edge: '#fbcfe8' },
      { base: '#f3e8ff', tip: '#a855f7', edge: '#d8b4fe' },
      { base: '#fef9c3', tip: '#e9d5ff', edge: '#fde68a' },
    ],
    petalPalettesLight: [
      { base: '#e9d5ff', tip: '#7e22ce', edge: '#581c87' },
      { base: '#f5d0fe', tip: '#a21caf', edge: '#701a75' },
      { base: '#fbcfe8', tip: '#be185d', edge: '#831843' },
      { base: '#ddd6fe', tip: '#6d28d9', edge: '#4c1d95' },
      { base: '#fde68a', tip: '#9333ea', edge: '#6b21a8' },
    ],
    showerColors: ['#faf5ff', '#e9d5ff', '#c084fc', '#f9a8d4', '#fde68a', '#ffffff'],
  },
};

export const MARCH8_MOOD_ORDER: March8Mood[] = ['sakura', 'mimosa', 'lilac'];

/* Shared delicate 5-petal sakura blossom helper */
const SakuraFlower: React.FC<{
  x: number;
  y: number;
  r: number;
  rot?: number;
  fill: string;
  center?: string;
  opacity?: number;
}> = ({ x, y, r, rot = 0, fill, center = '#fde047', opacity = 0.94 }) => (
  <g transform={`translate(${x} ${y}) rotate(${rot})`} opacity={opacity}>
    {[0, 72, 144, 216, 288].map((a) => (
      <path
        key={a}
        d={`M0,0 C${-r * 0.48},${-r * 0.35} ${-r * 0.42},${-r * 0.98} ${-r * 0.1},${-r * 0.96} L0,${-r * 0.8} L${r * 0.1},${-r * 0.96} C${r * 0.42},${-r * 0.98} ${r * 0.48},${-r * 0.35} 0,0 Z`}
        fill={fill}
        transform={`rotate(${a})`}
      />
    ))}
    <circle cx="0" cy="0" r={r * 0.22} fill={center} />
    {[0, 60, 120, 180, 240, 300].map((a) => (
      <circle
        key={`s-${a}`}
        cx={Math.cos((a * Math.PI) / 180) * r * 0.32}
        cy={Math.sin((a * Math.PI) / 180) * r * 0.32}
        r={Math.max(0.45, r * 0.065)}
        fill="#fffbeb"
      />
    ))}
  </g>
);

/* Fluffy golden mimosa cluster helper */
const MimosaCluster: React.FC<{
  x: number;
  y: number;
  scale?: number;
  colorA: string;
  colorB: string;
}> = ({ x, y, scale = 1, colorA, colorB }) => (
  <g transform={`translate(${x} ${y}) scale(${scale})`}>
    {[
      [-5, -4, 3.2],
      [2, -7, 2.8],
      [6, -1, 3.4],
      [-2, 2, 3.6],
      [-8, 3, 2.5],
      [4, 5, 2.9],
      [-3, 8, 2.4],
      [0, -1, 3.1],
    ].map(([cx, cy, r], i) => (
      <circle
        key={i}
        cx={cx}
        cy={cy}
        r={r}
        fill={i % 2 === 0 ? colorA : colorB}
        opacity={0.94}
      />
    ))}
  </g>
);

/* ───────── 1. Backdrop Layer (z-[1]): Dawn Sky, Sun Rays, Blossom Halo, Hills, Water-Lily Pond, Gazebo & Sakura Tree ───────── */

export const March8MasterpieceBackdrop: React.FC<{
  mood: March8Mood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = MARCH8_MOODS[mood];
  const isDark = themeMode === 'dark';
  const sunPx = parallax.x * -10;
  const sunPy = parallax.y * -6;
  const cloudPx = parallax.x * -16;
  const hillPx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Soft luminous spring dawn sky wash */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(66% 54% at 80% 14%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 46% at 18% 22%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(90% 34% at 50% 100%, ${isDark ? 'rgba(24, 16, 30, 0.56)' : 'rgba(255, 241, 242, 0.34)'} 0%, transparent 72%)`,
          ].join(', '),
        }}
      />

      {/* Diagonal soft morning sunbeams */}
      <svg
        viewBox="0 0 1440 760"
        preserveAspectRatio="xMidYMin slice"
        className="absolute inset-0 w-full h-[80vh]"
        style={{ transform: `translate3d(${(sunPx * 0.55).toFixed(1)}px, ${(sunPy * 0.4).toFixed(1)}px, 0)` }}
        aria-hidden="true"
      >
        <defs>
          <linearGradient id="m8-ray-grad" x1="0.82" y1="0.04" x2="0.22" y2="1">
            <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.26' : '0.20'} />
            <stop offset="55%" stopColor={pal.accent} stopOpacity={isDark ? '0.09' : '0.07'} />
            <stop offset="100%" stopColor={pal.core} stopOpacity="0" />
          </linearGradient>
        </defs>
        <g
          className={isAnimated ? 'ms-ambient-sunbeam' : ''}
          style={{ animationDuration: isAnimated ? `${(10.8 / safeSpeed).toFixed(2)}s` : undefined }}
        >
          <polygon points="1080,-20 1230,-20 560,760 320,760" fill="url(#m8-ray-grad)" />
          <polygon points="1240,-20 1370,-20 960,760 760,760" fill="url(#m8-ray-grad)" opacity="0.72" />
          <polygon points="940,-20 1030,-20 260,760 80,760" fill="url(#m8-ray-grad)" opacity="0.52" />
        </g>
      </svg>

      {/* Luminous spring morning sun with delicate blossom halo & drifting rosy clouds */}
      <div
        className="absolute top-2 sm:top-4 right-2 sm:right-8 w-52 h-52 sm:w-72 sm:h-72 transition-transform duration-500 ease-out"
        style={{ transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 300 300" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="m8-sun-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? '0.88' : '0.74'} />
              <stop offset="30%" stopColor={pal.mid} stopOpacity={isDark ? '0.44' : '0.32'} />
              <stop offset="62%" stopColor={pal.glow} stopOpacity={isDark ? '0.18' : '0.10'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <radialGradient id="m8-sun-disc" cx="42%" cy="38%" r="62%">
              <stop offset="0%" stopColor="#ffffff" />
              <stop offset="56%" stopColor={pal.core} />
              <stop offset="100%" stopColor={pal.mid} />
            </radialGradient>
          </defs>

          <circle
            cx="150"
            cy="150"
            r="136"
            fill="url(#m8-sun-aura)"
            className={isAnimated ? 'ms-m8-sun-breathe' : ''}
            style={{ animationDuration: isAnimated ? `${(7.2 / safeSpeed).toFixed(2)}s` : undefined }}
          />
          {/* Rotating delicate floral ring halo */}
          <g
            style={{ transformOrigin: '150px 150px', animationDuration: isAnimated ? `${(110 / safeSpeed).toFixed(1)}s` : undefined }}
            className={isAnimated ? 'ms-ambient-sun-rotate' : ''}
          >
            <circle
              cx="150"
              cy="150"
              r="92"
              fill="none"
              stroke={pal.core}
              strokeOpacity={isDark ? '0.26' : '0.34'}
              strokeWidth="1.2"
              strokeDasharray="4 10"
            />
            {[0, 45, 90, 135, 180, 225, 270, 315].map((deg) => (
              <circle
                key={deg}
                cx="150"
                cy="58"
                r={deg % 90 === 0 ? 3.2 : 1.9}
                fill={deg % 90 === 0 ? pal.accent : pal.core}
                opacity={isDark ? '0.68' : '0.58'}
                transform={`rotate(${deg} 150 150)`}
              />
            ))}
          </g>
          {/* Radiant morning sun core */}
          <circle cx="150" cy="150" r="46" fill="url(#m8-sun-disc)" opacity={isDark ? '0.96' : '0.84'} />
          <circle cx="136" cy="136" r="16" fill="#ffffff" opacity="0.52" />

          {/* Soft pastel clouds */}
          <g
            style={{ transform: `translate3d(${cloudPx.toFixed(1)}px, 0, 0)` }}
            opacity={isDark ? '0.44' : '0.62'}
          >
            <g className={isAnimated ? 'ms-m8-cloud-drift' : ''} style={{ animationDuration: isAnimated ? `${(24 / safeSpeed).toFixed(1)}s` : undefined }}>
              <path d="M22,190 Q48,176 78,184 Q102,168 134,180 Q156,174 176,188 Q120,200 22,190 Z" fill={pal.core} />
              <path d="M168,118 Q192,106 218,114 Q238,104 260,116 Q230,126 168,118 Z" fill={pal.mid} opacity="0.55" />
            </g>
          </g>
        </svg>
      </div>

      {/* Spring Garden Horizon: rolling hills, water-lily pond, wrought-iron blossom gazebo & framing sakura tree */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[175px] lg:h-[222px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{ transform: `translate3d(${hillPx.toFixed(1)}px, 0, 0)` }}
      >
        <svg viewBox="0 0 1440 256" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <linearGradient id="m8-hill-far" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#3b1f3a' : '#fce7f3'} stopOpacity={isDark ? '0.72' : '0.78'} />
              <stop offset="100%" stopColor={isDark ? '#1a0f22' : '#f5d0fe'} stopOpacity={isDark ? '0.9' : '0.52'} />
            </linearGradient>
            <linearGradient id="m8-hill-near" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#1f2924' : '#dcfce7'} stopOpacity={isDark ? '0.94' : '0.88'} />
              <stop offset="100%" stopColor={isDark ? '#0f1714' : '#86efac'} stopOpacity={isDark ? '0.98' : '0.72'} />
            </linearGradient>
            <linearGradient id="m8-pond" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? pal.pondTopDark : pal.pondTopLight} stopOpacity={isDark ? '0.82' : '0.72'} />
              <stop offset="55%" stopColor={isDark ? '#1e293b' : '#bae6fd'} stopOpacity={isDark ? '0.88' : '0.68'} />
              <stop offset="100%" stopColor={isDark ? '#0f172a' : '#e0f2fe'} stopOpacity={isDark ? '0.94' : '0.82'} />
            </linearGradient>
            <linearGradient id="m8-bark" x1="0" y1="0" x2="1" y2="0">
              <stop offset="0%" stopColor={isDark ? '#3f222a' : '#5b343e'} />
              <stop offset="100%" stopColor={isDark ? '#271319' : '#3d2129'} />
            </linearGradient>
          </defs>

          {/* Far blooming spring hills */}
          <path
            d="M0,164 Q210,104 420,144 Q640,100 880,136 Q1130,96 1440,138 L1440,256 L0,256 Z"
            fill="url(#m8-hill-far)"
          />
          <path
            d="M0,164 Q210,104 420,144 Q640,100 880,136 Q1130,96 1440,138"
            fill="none"
            stroke={pal.core}
            strokeOpacity={isDark ? '0.22' : '0.52'}
            strokeWidth="2"
          />

          {/* Calm pastel garden pond */}
          <ellipse cx="690" cy="222" rx="450" ry="38" fill="url(#m8-pond)" />
          <ellipse cx="690" cy="204" rx="185" ry="6" fill={pal.core} opacity={isDark ? '0.18' : '0.45'} />
          <ellipse cx="725" cy="222" rx="124" ry="4" fill={pal.mid} opacity={isDark ? '0.22' : '0.38'} />
          <ellipse cx="660" cy="236" rx="74" ry="2.8" fill={pal.accent} opacity={isDark ? '0.22' : '0.34'} />

          {/* Floating lily pads & lotus blossoms */}
          {[
            [560, 219, 1, pal.canopyB],
            [792, 224, 0.85, pal.canopyA],
            [638, 232, 0.72, pal.core],
          ].map(([lx, ly, ls, lc], idx) => (
            <g key={idx} transform={`translate(${lx} ${ly}) scale(${ls})`}>
              <path d="M-16,0 A16,5.5 0 1 1 15,-1 L2,0 Z" fill={isDark ? '#14532d' : '#16a34a'} opacity="0.88" />
              <path d="M-7,-2 Q-5,-11 0,-12 Q5,-11 7,-2 Z" fill={String(lc)} opacity="0.94" />
              <path d="M-10,-1 Q-8,-8 -3,-7 Q-3,-3 0,-1 Z" fill={pal.core} opacity="0.8" />
              <path d="M10,-1 Q8,-8 3,-7 Q3,-3 0,-1 Z" fill={pal.core} opacity="0.8" />
              <circle cx="0" cy="-4" r="2" fill="#fde047" />
            </g>
          ))}

          {/* Interactive pond ripple expanding from gazebo hotspot */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(690 218)">
              <ellipse
                cx="0"
                cy="0"
                rx="32"
                ry="8"
                fill="none"
                stroke={pal.core}
                strokeWidth="2.4"
                className={isAnimated ? 'ms-m8-pond-ripple' : ''}
              />
              <ellipse
                cx="0"
                cy="0"
                rx="18"
                ry="4.5"
                fill="none"
                stroke={pal.mid}
                strokeWidth="1.8"
                className={isAnimated ? 'ms-m8-pond-ripple' : ''}
                style={{ animationDelay: '0.16s' }}
              />
            </g>
          )}

          {/* Delicate wrought-iron garden blossom gazebo / arch near center-right (clear of diorama) */}
          <g transform="translate(650 132)" opacity={isDark ? '0.92' : '0.88'}>
            {/* Soft luminous aura behind arch */}
            <ellipse cx="42" cy="36" rx="52" ry="44" fill={pal.mid} opacity={isDark ? '0.14' : '0.18'} />
            {/* Wrought-iron dome & pillars */}
            <path d="M6,72 L6,30 C6,2 78,2 78,30 L78,72" fill="none" stroke={isDark ? '#f8fafc' : '#475569'} strokeWidth="2.2" />
            <path d="M16,72 L16,32 C16,12 68,12 68,32 L68,72" fill="none" stroke={isDark ? '#e2e8f0' : '#64748b'} strokeWidth="1.4" opacity="0.8" />
            <path d="M24,18 Q42,-8 60,18 M42,2 L42,-6" fill="none" stroke={isDark ? '#f8fafc' : '#475569'} strokeWidth="1.6" />
            <circle cx="42" cy="-7" r="2.6" fill={pal.accent} />
            {/* Draped arch blossoms & mimosa accents */}
            <SakuraFlower x={12} y={24} r={7.5} rot={-18} fill={pal.canopyB} />
            <SakuraFlower x={26} y={11} r={8.5} rot={14} fill={pal.canopyA} />
            <SakuraFlower x={44} y={7} r={7} rot={32} fill={pal.core} />
            <SakuraFlower x={62} y={13} r={8.2} rot={-12} fill={pal.canopyC} />
            <SakuraFlower x={74} y={27} r={7} rot={24} fill={pal.canopyB} />
            <MimosaCluster x={20} y={22} scale={0.55} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            <MimosaCluster x={68} y={22} scale={0.52} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            {/* Hanging warm garden fairy glow bead */}
            <line x1="42" y1="10" x2="42" y2="28" stroke={pal.accent} strokeWidth="0.9" strokeOpacity="0.7" />
            <circle cx="42" cy="31" r="6" fill={pal.accent} opacity="0.28" className={isAnimated ? 'ms-hw-candle' : ''} />
            <circle cx="42" cy="31" r="2.6" fill={pal.core} stroke={pal.accent} strokeWidth="0.8" />
            {/* Wooden garden bench tucked gently inside arch */}
            <rect x="24" y="60" width="36" height="4" rx="1.5" fill={isDark ? '#5c3a21' : '#78350f'} />
            <path d="M27,64 L27,72 M57,64 L57,72" stroke={isDark ? '#e2e8f0' : '#475569'} strokeWidth="1.6" />
          </g>

          {/* Foreground fresh meadow banks framing the pond */}
          <path d="M0,192 Q155,172 308,200 Q412,226 484,256 L0,256 Z" fill="url(#m8-hill-near)" />
          <path d="M880,256 Q990,206 1164,196 Q1315,186 1440,204 L1440,256 Z" fill="url(#m8-hill-near)" />

          {/* Tiny meadow tulips & scattered fallen petals along the grass bank */}
          {[
            [182, 198, pal.tulipA],
            [194, 202, pal.tulipC],
            [208, 199, pal.tulipB],
            [328, 218, pal.tulipA],
            [340, 222, pal.tulipB],
            [1010, 220, pal.tulipC],
            [1024, 216, pal.tulipA],
            [1038, 222, pal.tulipB],
          ].map(([tx, ty, tc], idx) => (
            <g key={idx} transform={`translate(${tx} ${ty})`}>
              <line x1="0" y1="0" x2="0" y2="11" stroke={isDark ? '#4ade80' : '#15803d'} strokeWidth="1.3" />
              <path d="M-3.5,-1 C-4,-6 0,-7 0,-3 C0,-7 4,-6 3.5,-1 Q0,2 -3.5,-1 Z" fill={String(tc)} />
            </g>
          ))}

          {/* Framing blossoming sakura tree on the left */}
          <g transform="translate(88 206)">
            <path
              d="M12,18 C6,-28 -2,-74 -12,-124 C-2,-112 10,-94 22,-78 C36,-96 58,-112 80,-122 C60,-100 38,-72 28,-50 C48,-60 72,-66 96,-64 C70,-50 40,-38 26,-16 C28,0 32,10 38,18 Z"
              fill="url(#m8-bark)"
            />
            <g
              className={isAnimated ? 'ms-m8-canopy-sway' : ''}
              style={{ animationDuration: isAnimated ? `${(8.2 / safeSpeed).toFixed(2)}s` : undefined }}
            >
              <ellipse cx="-26" cy="-120" rx="58" ry="30" fill={pal.canopyA} opacity="0.88" />
              <ellipse cx="48" cy="-128" rx="64" ry="32" fill={pal.canopyB} opacity="0.90" />
              <ellipse cx="14" cy="-152" rx="56" ry="26" fill={pal.canopyC} opacity="0.92" />
              <ellipse cx="96" cy="-84" rx="46" ry="22" fill={pal.canopyA} opacity="0.85" />
              <SakuraFlower x={-18} y={-124} r={10} rot={-14} fill={pal.core} />
              <SakuraFlower x={36} y={-146} r={11} rot={22} fill={pal.core} />
              <SakuraFlower x={82} y={-92} r={9} rot={-28} fill={pal.canopyB} />
              <SakuraFlower x={12} y={-110} r={8.5} rot={16} fill={pal.canopyB} />
              <MimosaCluster x={64} y={-118} scale={0.85} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            </g>
          </g>
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Corner Sakura & Mimosa Boughs + Interactive Hanging Charms ───────── */

const SpringBoughCorner: React.FC<{
  pal: March8MoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const bark = isDark ? '#54303a' : '#4a2630';
  const leaf = isDark ? '#4ade80' : '#16a34a';
  return (
    <svg
      viewBox="0 0 230 185"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Graceful arching cherry-wood boughs */}
      <path d="M0,12 C62,18 134,30 218,16" stroke={bark} strokeWidth="3.2" strokeLinecap="round" />
      <path d="M8,0 C14,56 24,114 10,168" stroke={bark} strokeWidth="2.6" strokeLinecap="round" />
      <path d="M44,16 Q72,46 102,52" stroke={bark} strokeWidth="1.6" strokeLinecap="round" />

      {/* Delicate spring green leaves */}
      <path d="M68,20 C76,4 94,4 98,18 C88,26 76,26 68,20 Z" fill={leaf} opacity="0.78" />
      <path d="M138,24 C150,8 166,10 168,24 C156,30 144,30 138,24 Z" fill={leaf} opacity="0.72" />
      <path d="M22,74 C38,68 48,80 42,92 C30,90 22,82 22,74 Z" fill={leaf} opacity="0.75" />

      {/* Layered sakura blossoms */}
      <SakuraFlower x={44} y={24} r={14} rot={-18} fill={pal.canopyB} />
      <SakuraFlower x={96} y={32} r={12.5} rot={24} fill={pal.canopyA} />
      <SakuraFlower x={148} y={26} r={11.5} rot={-8} fill={pal.core} />
      <SakuraFlower x={28} y={56} r={11} rot={32} fill={pal.canopyC} />
      <SakuraFlower x={18} y={108} r={9.5} rot={-22} fill={pal.canopyB} />
      {/* Golden mimosa sprig */}
      <MimosaCluster x={122} y={40} scale={0.92} colorA={pal.mimosaA} colorB={pal.mimosaB} />
      <MimosaCluster x={66} y={48} scale={0.72} colorA={pal.mimosaA} colorB={pal.mimosaB} />
    </svg>
  );
};

export const March8InteractiveMargins: React.FC<{
  mood: March8Mood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onPetalCharmBurst: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onSummonSwallows: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  hasSidebar,
  sidebarCollapsed,
  lang,
  onPetalCharmBurst,
  onSummonSwallows,
}) => {
  const pal = MARCH8_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [swingKeys, setSwingKeys] = useState<[number, number, number]>([0, 0, 0]);
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  const triggerSwing = (idx: 0 | 1 | 2, e: React.MouseEvent<HTMLElement>, color: string) => {
    setSwingKeys((prev) => {
      const next = [...prev] as [number, number, number];
      next[idx] = prev[idx] + 1;
      return next;
    });
    onPetalCharmBurst(e, color);
  };

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.06) }}
    >
      {/* Top-Left Spring Bough + Interactive Sakura Blossom Charm & Mimosa Sprig */}
      <div className={`absolute top-12 ${leftOffset} w-40 h-36 sm:w-52 sm:h-44 transition-all duration-300`}>
        <SpringBoughCorner pal={pal} isDark={isDark} />

        {/* Hanging sakura medallion with silk tassel */}
        <div data-hotspot
          onClick={(e) => triggerSwing(0, e, pal.mid)}
          className="absolute left-[52px] sm:left-[68px] top-[18px] rounded-full"
        >
          <div
            key={swingKeys[0]}
            className={swingKeys[0] > 0 && isAnimated ? 'ms-m8-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDuration: isAnimated ? `${(6.0 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="34" height="72" viewBox="-17 0 34 72" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="26" stroke={pal.accent} strokeOpacity="0.72" strokeWidth="1" strokeDasharray="2 2" />
              <line x1="0" y1="46" x2="0" y2="66" stroke={pal.ribbonColor} strokeWidth="1.5" strokeOpacity="0.78" />
              <path d="M-4,66 L0,56 L4,66 Z" fill={pal.ribbonColor} opacity="0.82" />
              <circle cx="0" cy="37" r="11" fill={pal.core} fillOpacity="0.24" />
              <SakuraFlower x={0} y={37} r={10.5} fill={pal.canopyB} />
            </svg>
          </div>
        </div>

        {/* Hanging golden mimosa sprig tied with satin bow */}
        <div data-hotspot
          onClick={(e) => triggerSwing(1, e, pal.mimosaA)}
          className="hidden sm:block absolute left-[124px] top-[24px] rounded-full"
        >
          <div
            key={swingKeys[1]}
            className={swingKeys[1] > 0 && isAnimated ? 'ms-m8-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-1.5s', animationDuration: isAnimated ? `${(6.6 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="30" height="62" viewBox="-15 0 30 62" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="24" stroke={pal.accent} strokeOpacity="0.7" strokeWidth="1" />
              <path d="M-7,27 Q0,22 7,27 Q0,31 -7,27 Z" fill={pal.ribbonColor} opacity="0.88" />
              <MimosaCluster x={0} y={40} scale={0.95} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Spring Bough + Interactive Rose-Crystal Dewdrop Prism */}
      <div className="absolute top-12 right-0 w-36 h-32 sm:w-48 sm:h-40">
        <SpringBoughCorner pal={pal} isDark={isDark} flipX />
        <div data-hotspot
          onClick={(e) => triggerSwing(2, e, pal.glow)}
          className="hidden sm:block absolute right-[72px] top-[20px] rounded-full"
        >
          <div
            key={swingKeys[2]}
            className={swingKeys[2] > 0 && isAnimated ? 'ms-m8-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-0.9s', animationDuration: isAnimated ? `${(5.8 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="30" height="66" viewBox="-15 0 30 66" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="26" stroke={pal.core} strokeOpacity="0.68" strokeWidth="1" />
              <path d="M0,26 L9,42 L0,56 L-9,42 Z" fill={pal.mid} fillOpacity="0.85" stroke={pal.core} strokeWidth="0.9" />
              <path d="M0,26 L4,42 L0,56" stroke="#ffffff" strokeOpacity="0.58" strokeWidth="0.9" />
              <circle cx="-2.5" cy="39" r="2.1" fill="#ffffff" opacity="0.82" />
            </svg>
          </div>
        </div>
      </div>

      {/* Hidden Garden Gazebo / Pond Hotspot -> launches soaring spring swallows + pond ripple */}
      <div data-hotspot
        onClick={onSummonSwallows}
        className="hidden lg:block absolute bottom-[24px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Signature Diorama (z-[22]): Porcelain Rose-Tea Cup, Crystal Tulip & Mimosa Vase, Fluttering Butterfly & Star ───────── */

export const March8MasterpieceDiorama: React.FC<{
  mood: March8Mood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onSipTea: (e: React.MouseEvent<HTMLElement>) => void;
  onPetalShower: () => void;
  onSummonSwallows: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onSipTea, onPetalShower, onSummonSwallows }) => {
  const pal = MARCH8_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [steamKey, setSteamKey] = useState(0);
  const [flutterKey, setFlutterKey] = useState(0);

  return (
    <div className="flex items-end gap-1.5 sm:gap-2.5 select-none">
      {/* Porcelain Rose-Tea Cup (hidden on narrow mobile to keep UI clear) */}
      <div data-hotspot
        onClick={(e) => {
          setSteamKey((k) => k + 1);
          onSipTea(e);
        }}
        className="hidden sm:block group rounded-lg"
      >
        <svg width="52" height="62" viewBox="0 0 52 62" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
          {/* Curling rose-tea steam */}
          <g key={steamKey} opacity={isDark ? '0.78' : '0.64'}>
            <path
              d="M19,22 Q15,14 21,9 Q26,4 22,-2"
              stroke={pal.core}
              strokeWidth="1.9"
              strokeLinecap="round"
              fill="none"
              className={isAnimated ? 'ms-m8-steam' : ''}
              style={{ animationDuration: isAnimated ? `${(3.6 / safeSpeed).toFixed(2)}s` : undefined }}
            />
            <path
              d="M28,22 Q32,14 26,8 Q22,3 28,-1"
              stroke={pal.mid}
              strokeWidth="1.6"
              strokeLinecap="round"
              fill="none"
              className={isAnimated ? 'ms-m8-steam' : ''}
              style={{ animationDelay: '-1.3s', animationDuration: isAnimated ? `${(4.1 / safeSpeed).toFixed(2)}s` : undefined }}
            />
          </g>
          {/* Saucer */}
          <ellipse cx="24" cy="53" rx="20" ry="5" fill={pal.cupColor} stroke={isDark ? '#f8fafc' : '#94a3b8'} strokeWidth={isDark ? '1' : '1.2'} />
          <ellipse cx="24" cy="52" rx="14" ry="2.8" fill={pal.mid} opacity={isDark ? '0.28' : '0.42'} />
          {/* Handle */}
          <path d="M36,33 C45,33 45,45 35,45" stroke={isDark ? '#eab308' : '#b45309'} strokeWidth="2.4" fill="none" strokeLinecap="round" />
          {/* Porcelain cup body */}
          <path d="M10,30 L40,30 C39,46 33,52 25,52 C17,52 11,46 10,30 Z" fill={pal.cupColor} stroke={isDark ? '#eab308' : '#b45309'} strokeWidth="1.3" />
          {/* Tea surface with tiny pink rose petal */}
          <ellipse cx="25" cy="30" rx="14.5" ry="3.6" fill="#be185d" opacity="0.76" />
          <ellipse cx="22" cy="29.6" rx="3.4" ry="1.6" fill={pal.canopyB} />
          {/* Gold motif on cup */}
          <SakuraFlower x={25} y={41} r={5} fill={pal.canopyA} center="#fde047" />
        </svg>
      </div>

      {/* Centerpiece: Crystal Vase with Lush Tulips & Golden Mimosa Bouquet (click cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <div
          className={isAnimated ? 'ms-m8-bouquet-sway' : ''}
          style={{ animationDuration: isAnimated ? `${(6.2 / safeSpeed).toFixed(2)}s` : undefined }}
        >
          <svg width="132" height="128" viewBox="0 0 132 128" fill="none" className="w-[82px] h-[80px] sm:w-[132px] sm:h-[128px] overflow-visible transition-transform duration-300 group-hover:scale-105">
            <defs>
              <radialGradient id="m8-vase-aura" cx="50%" cy="46%" r="54%">
                <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.32' : '0.24'} />
                <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
              </radialGradient>
              <linearGradient id="m8-vase-glass" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0%" stopColor={isDark ? '#ffffff' : pal.core} stopOpacity={isDark ? '0.52' : '0.82'} />
                <stop offset="50%" stopColor={pal.core} stopOpacity={isDark ? '0.24' : '0.52'} />
                <stop offset="100%" stopColor={pal.mid} stopOpacity={isDark ? '0.38' : '0.62'} />
              </linearGradient>
            </defs>

            {/* Warm luminous backdrop glow */}
            <circle cx="66" cy="60" r="56" fill="url(#m8-vase-aura)" />

            {/* Lush dark-emerald stems & long curved tulip leaves */}
            <g stroke={isDark ? '#34d399' : '#15803d'} strokeLinecap="round" fill="none">
              <path d="M66,78 Q44,50 32,28" strokeWidth="3.2" />
              <path d="M66,78 Q58,42 56,18" strokeWidth="3.4" />
              <path d="M66,78 Q78,42 84,22" strokeWidth="3.3" />
              <path d="M66,78 Q92,50 102,32" strokeWidth="3.0" />
              <path d="M66,78 Q40,66 20,50" strokeWidth="2.4" />
              <path d="M66,78 Q96,62 112,48" strokeWidth="2.4" />
            </g>
            <path d="M58,82 Q30,66 16,44 Q38,54 60,76 Z" fill={isDark ? '#10b981' : '#16a34a'} opacity="0.88" />
            <path d="M74,82 Q102,68 116,42 Q94,54 72,76 Z" fill={isDark ? '#059669' : '#15803d'} opacity="0.85" />

            {/* Golden mimosa sprigs tucked around the tulips */}
            <MimosaCluster x={24} y={48} scale={1.12} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            <MimosaCluster x={106} y={46} scale={1.08} colorA={pal.mimosaA} colorB={pal.mimosaB} />
            <MimosaCluster x={72} y={32} scale={0.78} colorA={pal.mimosaA} colorB={pal.mimosaB} />

            {/* Handcrafted layered Tulips */}
            {/* Far left tulip */}
            <g transform="translate(32 26) rotate(-22)">
              <path d="M-11,4 C-13,-14 -4,-18 0,-8 C4,-18 13,-14 11,4 C8,12 -8,12 -11,4 Z" fill={pal.tulipB} stroke={isDark ? pal.core : '#9d174d'} strokeOpacity={isDark ? '0.95' : '0.45'} strokeWidth="0.9" />
              <path d="M-5,8 C-6,-8 0,-18 0,-18 C0,-18 6,-8 5,8 Z" fill={pal.core} fillOpacity="0.34" />
            </g>
            {/* Tall center-left tulip */}
            <g transform="translate(56 17) rotate(-6)">
              <path d="M-12,5 C-14,-15 -4,-20 0,-9 C4,-20 14,-15 12,5 C9,14 -9,14 -12,5 Z" fill={pal.tulipA} stroke={isDark ? pal.core : '#9d174d'} strokeOpacity={isDark ? '0.95' : '0.45'} strokeWidth="1" />
              <path d="M-6,9 C-7,-10 0,-20 0,-20 C0,-20 7,-10 6,9 Z" fill="#ffffff" fillOpacity="0.28" />
            </g>
            {/* Center-right golden tulip */}
            <g transform="translate(84 22) rotate(12)">
              <path d="M-11.5,4 C-13,-14 -4,-18 0,-8 C4,-18 13,-14 11.5,4 C8,13 -8,13 -11.5,4 Z" fill={pal.tulipC} stroke={isDark ? '#fffbeb' : '#b45309'} strokeWidth="0.9" />
              <path d="M-5,8 C-6,-9 0,-18 0,-18 C0,-18 6,-9 5,8 Z" fill="#ffffff" fillOpacity="0.32" />
            </g>
            {/* Right rose tulip */}
            <g transform="translate(102 32) rotate(26)">
              <path d="M-10,4 C-11.5,-13 -3.5,-16 0,-7 C3.5,-16 11.5,-13 10,4 C7,11 -7,11 -10,4 Z" fill={pal.tulipA} stroke={isDark ? pal.core : '#9d174d'} strokeOpacity={isDark ? '0.95' : '0.45'} strokeWidth="0.85" />
            </g>

            {/* Sakura blossom accent at bouquet collar */}
            <SakuraFlower x={48} y={56} r={10} rot={-12} fill={pal.core} />
            <SakuraFlower x={84} y={58} r={9.5} rot={18} fill={pal.canopyB} />
            <SakuraFlower x={66} y={48} r={8.5} rot={4} fill={pal.canopyC} />

            {/* Crystal Glass Vase */}
            <ellipse cx="66" cy="121" rx="28" ry="5" fill={pal.glow} opacity="0.24" />
            <path
              d="M50,74 L82,74 L92,102 C95,113 84,121 66,121 C48,121 37,113 40,102 Z"
              fill="url(#m8-vase-glass)"
              stroke={isDark ? pal.core : pal.ribbonColor}
              strokeOpacity={isDark ? '0.78' : '0.52'}
              strokeWidth="1.5"
            />
            {/* Glass shimmer highlights */}
            <path d="M47,82 Q44,100 50,114" stroke="#ffffff" strokeWidth="2.4" strokeLinecap="round" opacity="0.58" />
            <path d="M84,86 Q87,100 82,110" stroke={pal.mid} strokeWidth="1.6" strokeLinecap="round" opacity="0.45" />
            {/* Satin Ribbon Bow tied around vase neck */}
            <path d="M48,74 Q66,79 84,74" stroke={pal.ribbonColor} strokeWidth="3.5" strokeLinecap="round" />
            <path d="M66,77 C54,68 48,74 52,81 C57,84 64,79 66,77 Z" fill={pal.ribbonColor} />
            <path d="M66,77 C78,68 84,74 80,81 C75,84 68,79 66,77 Z" fill={pal.ribbonColor} />
            <path d="M63,79 L54,96 L59,95 L66,80 L73,95 L78,96 L69,79 Z" fill={pal.ribbonColor} opacity="0.9" />
            <circle cx="66" cy="77" r="3.4" fill={pal.core} stroke={pal.ribbonColor} strokeWidth="1.2" />
          </svg>
        </div>
      </div>

      {/* Playful Spring Butterfly perched on a tulip bud (click unleashes Petal Shower!) */}
      <div data-hotspot
        onClick={() => {
          setFlutterKey((k) => k + 1);
          onPetalShower();
        }}
        className="group rounded-lg mb-0.5"
      >
        <div
          key={flutterKey}
          className={flutterKey > 0 && isAnimated ? 'ms-m8-flutter-burst' : ''}
        >
          <svg width="58" height="58" viewBox="0 0 58 58" fill="none" className="w-[38px] h-[38px] sm:w-[58px] sm:h-[58px] overflow-visible transition-transform duration-300 group-hover:scale-110">
            {/* Soft aura behind butterfly */}
            <circle cx="29" cy="24" r="19" fill={pal.mid} opacity={isDark ? '0.26' : '0.18'} />
            {/* Small blooming bud perch */}
            <path d="M29,56 Q28,44 26,38" stroke={isDark ? '#4ade80' : '#15803d'} strokeWidth="2.4" strokeLinecap="round" />
            <path d="M22,40 C22,33 27,32 28,36 C29,32 34,33 34,40 Q28,44 22,40 Z" fill={pal.tulipB} stroke={pal.core} strokeWidth="0.7" />
            {/* Butterfly wings */}
            <g transform="translate(29 24)">
              <g
                className={isAnimated ? 'ms-m8-wing-flutter' : ''}
                style={{ animationDuration: isAnimated ? `${(2.8 / safeSpeed).toFixed(2)}s` : undefined }}
              >
                {/* Left upper & lower wings */}
                <path d="M-2,0 C-14,-14 -24,-8 -20,4 C-16,10 -6,6 -2,2 Z" fill={pal.mid} stroke={pal.core} strokeWidth="0.9" />
                <path d="M-2,2 C-12,6 -16,14 -8,15 C-3,15 -1,8 -2,2 Z" fill={pal.accent} stroke={pal.core} strokeWidth="0.8" />
                <circle cx="-12" cy="-2" r="2.2" fill={pal.core} opacity="0.85" />
                {/* Right upper & lower wings */}
                <path d="M2,0 C14,-14 24,-8 20,4 C16,10 6,6 2,2 Z" fill={pal.mid} stroke={pal.core} strokeWidth="0.9" />
                <path d="M2,2 C12,6 16,14 8,15 C3,15 1,8 2,2 Z" fill={pal.accent} stroke={pal.core} strokeWidth="0.8" />
                <circle cx="12" cy="-2" r="2.2" fill={pal.core} opacity="0.85" />
              </g>
              {/* Body & antennae */}
              <ellipse cx="0" cy="3" rx="2" ry="7.5" fill={isDark ? '#3f222a' : '#4a2630'} />
              <path d="M-1,-4 Q-5,-10 -8,-11 M1,-4 Q5,-10 8,-11" stroke={isDark ? '#fde68a' : '#4a2630'} strokeWidth="1" strokeLinecap="round" />
            </g>
          </svg>
        </div>
      </div>

      {/* Discrete Star Button -> summons soaring spring swallows + pond ripple */}
      <div data-hotspot
        onClick={onSummonSwallows}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(30, 18, 32, 0.72)' : 'rgba(255, 255, 255, 0.82)',
          borderColor: `${pal.mid}80`,
          color: isDark ? pal.core : pal.ribbonColor,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="currentColor" aria-hidden="true">
          <path d="M12 2l2.1 6.4L20.5 10l-6.4 1.6L12 18l-2.1-6.4L3.5 10l6.4-1.6L12 2z" />
        </svg>
      </div>
    </div>
  );
};
