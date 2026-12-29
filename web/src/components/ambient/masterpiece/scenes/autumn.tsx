import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Autumn:
 * "Amber Equinox" («Золотой листопад») — golden-hour autumn park sanctuary celebrating the
 * signature veined maple, oak & birch leaves: warm layered afternoon sun with crepuscular shafts,
 * rolling ochre hills, arched wooden bridge over a mirror stream with a glowing park lantern,
 * gnarled golden-canopy maple tree, hanging veined leaf & rowan-berry swags with interactive
 * dangling leaves/acorn, steaming spiced-cider mug, elevated harvest leaf bouquet, and a playful
 * woodland hedgehog that unleashes a sweeping wind whirlwind.
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type AutumnMood = 'amber' | 'crimson' | 'harvest';

export interface AutumnLeafSwatch {
  base: string;
  tip: string;
  vein: string;
}

export interface AutumnMoodSpec {
  id: AutumnMood;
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
  berryColor: string;
  mugColor: string;
  leafPalettesDark: AutumnLeafSwatch[];
  leafPalettesLight: AutumnLeafSwatch[];
  gustColors: string[];
}

export const AUTUMN_MOODS: Record<AutumnMood, AutumnMoodSpec> = {
  amber: {
    id: 'amber',
    labelRu: 'Янтарь',
    labelEn: 'Amber',
    core: '#fffbeb',
    mid: '#fbbf24',
    glow: '#f59e0b',
    accent: '#fde68a',
    skyTopDark: 'rgba(245, 158, 11, 0.30)',
    skyTopLight: 'rgba(217, 119, 6, 0.16)',
    skyMidDark: 'rgba(234, 88, 12, 0.20)',
    skyMidLight: 'rgba(251, 191, 36, 0.13)',
    mistRgbDark: '245, 158, 11',
    mistRgbLight: '180, 83, 9',
    ribbonRgbDark: '254, 243, 199',
    ribbonRgbLight: '146, 64, 14',
    pondTopDark: '#451a03',
    pondTopLight: '#fde68a',
    canopyA: '#d97706',
    canopyB: '#ea580c',
    canopyC: '#facc15',
    berryColor: '#dc2626',
    mugColor: '#b45309',
    leafPalettesDark: [
      { base: '#9a3412', tip: '#f97316', vein: '#ffedd5' },
      { base: '#7c2d12', tip: '#ef4444', vein: '#fecaca' },
      { base: '#78350f', tip: '#d97706', vein: '#fef3c7' },
      { base: '#92400e', tip: '#f59e0b', vein: '#fde68a' },
      { base: '#a16207', tip: '#fde047', vein: '#fef9c3' },
      { base: '#854d0e', tip: '#eab308', vein: '#fef3c7' },
    ],
    leafPalettesLight: [
      { base: '#7c2d12', tip: '#dc2626', vein: '#fed7aa' },
      { base: '#9a3412', tip: '#ea580c', vein: '#ffedd5' },
      { base: '#78350f', tip: '#b45309', vein: '#fde68a' },
      { base: '#854d0e', tip: '#d97706', vein: '#fef3c7' },
      { base: '#a16207', tip: '#ca8a04', vein: '#fef9c3' },
      { base: '#713f12', tip: '#b45309', vein: '#fde68a' },
    ],
    gustColors: ['#fef3c7', '#fbbf24', '#f97316', '#fde047', '#fed7aa'],
  },
  crimson: {
    id: 'crimson',
    labelRu: 'Багрянец',
    labelEn: 'Crimson',
    core: '#fff1f2',
    mid: '#fb7185',
    glow: '#e11d48',
    accent: '#fdba74',
    skyTopDark: 'rgba(225, 29, 72, 0.28)',
    skyTopLight: 'rgba(190, 18, 60, 0.14)',
    skyMidDark: 'rgba(249, 115, 22, 0.22)',
    skyMidLight: 'rgba(234, 88, 12, 0.11)',
    mistRgbDark: '244, 63, 94',
    mistRgbLight: '159, 18, 57',
    ribbonRgbDark: '255, 228, 230',
    ribbonRgbLight: '136, 19, 55',
    pondTopDark: '#4c0519',
    pondTopLight: '#fecdd3',
    canopyA: '#b91c1c',
    canopyB: '#be123c',
    canopyC: '#f97316',
    berryColor: '#f43f5e',
    mugColor: '#9f1239',
    leafPalettesDark: [
      { base: '#881337', tip: '#f43f5e', vein: '#ffe4e6' },
      { base: '#7f1d1d', tip: '#ef4444', vein: '#fecaca' },
      { base: '#9a3412', tip: '#fb923c', vein: '#ffedd5' },
      { base: '#701a2e', tip: '#e11d48', vein: '#fecdd3' },
      { base: '#92400e', tip: '#f59e0b', vein: '#fde68a' },
      { base: '#7c2d12', tip: '#ea580c', vein: '#fed7aa' },
    ],
    leafPalettesLight: [
      { base: '#881337', tip: '#be123c', vein: '#fecdd3' },
      { base: '#7f1d1d', tip: '#dc2626', vein: '#fecaca' },
      { base: '#9a3412', tip: '#ea580c', vein: '#ffedd5' },
      { base: '#6b1d2f', tip: '#9f1239', vein: '#ffe4e6' },
      { base: '#78350f', tip: '#b45309', vein: '#fde68a' },
      { base: '#7c2d12', tip: '#c2410c', vein: '#fed7aa' },
    ],
    gustColors: ['#ffe4e6', '#fb7185', '#fb923c', '#fda4af', '#fef08a'],
  },
  harvest: {
    id: 'harvest',
    labelRu: 'Осенний вечер',
    labelEn: 'Harvest Dusk',
    core: '#fef9e7',
    mid: '#eab308',
    glow: '#a16207',
    accent: '#d97706',
    skyTopDark: 'rgba(202, 138, 4, 0.26)',
    skyTopLight: 'rgba(133, 77, 14, 0.14)',
    skyMidDark: 'rgba(113, 63, 18, 0.24)',
    skyMidLight: 'rgba(63, 98, 18, 0.11)',
    mistRgbDark: '217, 119, 6',
    mistRgbLight: '113, 63, 18',
    ribbonRgbDark: '254, 249, 195',
    ribbonRgbLight: '87, 83, 78',
    pondTopDark: '#292524',
    pondTopLight: '#e7e5e4',
    canopyA: '#854d0e',
    canopyB: '#a16207',
    canopyC: '#65a30d',
    berryColor: '#c2410c',
    mugColor: '#57534e',
    leafPalettesDark: [
      { base: '#713f12', tip: '#eab308', vein: '#fef9c3' },
      { base: '#78350f', tip: '#d97706', vein: '#fde68a' },
      { base: '#3f6212', tip: '#a3e635', vein: '#ecfccb' },
      { base: '#57534e', tip: '#d6a256', vein: '#fef3c7' },
      { base: '#7c2d12', tip: '#f59e0b', vein: '#ffedd5' },
      { base: '#4d7c0f', tip: '#eab308', vein: '#fef9c3' },
    ],
    leafPalettesLight: [
      { base: '#713f12', tip: '#a16207', vein: '#fef3c7' },
      { base: '#78350f', tip: '#b45309', vein: '#fde68a' },
      { base: '#3f6212', tip: '#4d7c0f', vein: '#d9f99d' },
      { base: '#57534e', tip: '#a16207', vein: '#fef3c7' },
      { base: '#7c2d12', tip: '#c2410c', vein: '#fed7aa' },
      { base: '#44403c', tip: '#854d0e', vein: '#fde68a' },
    ],
    gustColors: ['#fef9c3', '#eab308', '#d97706', '#bef264', '#fed7aa'],
  },
};

export const AUTUMN_MOOD_ORDER: AutumnMood[] = ['amber', 'crimson', 'harvest'];

/** Shared organic botanical leaf silhouettes matching Tier 3 exactly */
const MAPLE_D =
  'M-0.4,13.8 C-0.1,10.5 0.1,8.2 0.2,6.2 ' +
  'C-2.2,6.4 -4.6,7.4 -6.8,8.1 C-6.3,6.6 -5.6,5.2 -6.0,4.2 ' +
  'C-8.0,4.6 -10.4,4.2 -12.6,3.4 C-11.0,2.5 -9.8,1.5 -10.3,0.4 ' +
  'C-11.8,-0.5 -13.0,-2.0 -13.6,-3.6 C-11.5,-3.3 -9.4,-3.5 -8.1,-4.2 ' +
  'C-8.6,-5.8 -8.2,-7.6 -7.4,-9.2 C-6.1,-7.9 -4.8,-7.1 -3.4,-7.4 ' +
  'C-2.6,-9.4 -1.4,-11.7 0.0,-14.0 ' +
  'C1.4,-11.7 2.6,-9.4 3.4,-7.4 C4.8,-7.1 6.1,-7.9 7.4,-9.2 ' +
  'C8.2,-7.6 8.6,-5.8 8.1,-4.2 C9.4,-3.5 11.5,-3.3 13.6,-3.6 ' +
  'C13.0,-2.0 11.8,-0.5 10.3,0.4 C9.8,1.5 11.0,2.5 12.6,3.4 ' +
  'C10.4,4.2 8.0,4.6 6.0,4.2 C5.6,5.2 6.3,6.6 6.8,8.1 ' +
  'C4.6,7.4 2.2,6.4 0.7,6.2 C0.6,8.4 0.3,10.8 0.6,13.8 Z';

const OAK_D =
  'M-0.2,13.8 C-0.1,11.6 0.0,9.8 0.0,8.2 ' +
  'C-2.2,7.8 -3.4,6.4 -2.8,5.1 C-4.8,4.6 -5.8,3.0 -4.8,1.5 ' +
  'C-7.2,0.8 -7.8,-1.6 -5.8,-2.8 C-8.2,-3.9 -8.0,-6.8 -5.4,-7.6 ' +
  'C-6.6,-9.6 -5.0,-11.6 -2.8,-11.1 C-2.2,-13.2 0.2,-13.8 1.8,-12.6 ' +
  'C3.8,-12.8 5.2,-11.0 4.4,-9.0 C7.0,-8.5 7.8,-5.8 5.8,-4.3 ' +
  'C7.8,-3.1 7.4,-0.4 4.8,0.4 C6.0,1.9 5.2,3.9 3.2,4.6 ' +
  'C3.8,6.2 2.4,7.6 0.6,8.2 C0.6,10.0 0.7,11.8 0.8,13.8 Z';

const BROAD_D =
  'M-0.6,13.6 C-0.1,11.0 0.0,9.2 0.0,7.5 ' +
  'C-2.5,7.3 -4.6,6.0 -5.6,4.5 C-5.1,4.1 -5.2,3.4 -6.0,3.1 ' +
  'C-6.8,1.7 -7.0,0.0 -6.4,-1.4 C-5.8,-1.8 -5.7,-2.5 -6.3,-2.9 ' +
  'C-5.7,-4.6 -4.6,-6.2 -3.3,-7.4 C-2.7,-7.6 -2.4,-8.2 -2.6,-8.8 ' +
  'C-1.5,-10.3 -0.5,-11.9 0.0,-13.6 ' +
  'C0.6,-11.9 1.6,-10.3 2.7,-8.7 C2.4,-8.1 2.7,-7.5 3.4,-7.3 ' +
  'C4.8,-6.0 5.8,-4.4 6.4,-2.8 C5.8,-2.4 5.8,-1.7 6.5,-1.2 ' +
  'C7.1,0.3 6.8,1.9 6.0,3.2 C5.3,3.5 5.2,4.2 5.7,4.6 ' +
  'C4.5,6.1 2.5,7.3 0.7,7.5 C0.6,9.4 0.5,11.4 0.2,13.6 Z';

const MAPLE_VEINS = [
  'M0.2,6.2 Q-0.1,-3.8 0,-12.2',
  'M0.1,4.4 Q-4.6,-1.6 -10.8,-3.1',
  'M0.1,4.4 Q4.6,-1.6 10.8,-3.1',
  'M0,5.2 Q-5.2,3.4 -10.2,3.1',
  'M0.2,5.2 Q5.2,3.4 10.2,3.1',
  'M0,-2.4 Q-3.2,-5.2 -6.2,-7.6',
  'M0,-2.4 Q3.2,-5.2 6.2,-7.6',
];

const OAK_VEINS = [
  'M0.2,8.4 Q-0.6,-1.8 0.4,-11.8',
  'M0.1,5.2 Q-2.2,3.8 -3.6,2.2',
  'M0.1,2.6 Q2.6,1.4 4.2,-0.6',
  'M0.0,0.4 Q-3.2,-0.9 -5.2,-2.2',
  'M0.1,-1.8 Q3.2,-3.2 5.4,-5.4',
  'M0.2,-4.4 Q-2.8,-5.8 -4.8,-7.2',
  'M0.2,-6.8 Q2.2,-8.2 3.8,-9.8',
];

const BROAD_VEINS = [
  'M0.2,7.6 Q-0.4,-1.8 0,-12.2',
  'M0.1,4.8 Q-2.6,3.4 -4.5,1.8',
  'M0.1,4.0 Q2.6,2.6 4.6,0.9',
  'M0.0,1.6 Q-2.8,-0.2 -4.9,-2.2',
  'M0.0,0.6 Q2.8,-1.2 4.9,-3.2',
  'M-0.1,-2.2 Q-2.0,-4.0 -3.4,-5.8',
  'M-0.1,-3.2 Q2.0,-4.8 3.5,-6.4',
];

const LeafVeins: React.FC<{ kind: 'maple' | 'oak' | 'broad'; stroke: string; opacity?: number }> = ({
  kind,
  stroke,
  opacity = 0.56,
}) => {
  const list = kind === 'maple' ? MAPLE_VEINS : kind === 'oak' ? OAK_VEINS : BROAD_VEINS;
  return (
    <g stroke={stroke} fill="none" strokeLinecap="round" opacity={opacity}>
      {list.map((d, i) => (
        <path key={i} d={d} strokeWidth={i === 0 ? 0.55 : 0.34} />
      ))}
    </g>
  );
};

/* ───────── 1. Golden-Hour Sun, Crepuscular Rays, Bridge Over Mirror Stream & Maple Canopy ───────── */

export const AutumnMasterpieceBackdrop: React.FC<{
  mood: AutumnMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  parallax,
  rippleKey,
  hasSidebar,
  sidebarCollapsed,
}) => {
  const pal = AUTUMN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftPad = !hasSidebar ? '0px' : sidebarCollapsed ? '4.25rem' : '15.5rem';

  const sunPx = isAnimated ? parallax.x * -10 : 0;
  const sunPy = isAnimated ? parallax.y * -6 : 0;
  const hillPx = isAnimated ? parallax.x * 7 : 0;
  const hazePx = isAnimated ? parallax.x * -16 : 0;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none" aria-hidden="true">
      {/* Golden-hour atmospheric sky wash */}
      <div
        className="absolute inset-0 transition-colors duration-700"
        style={{
          background: isDark
            ? `radial-gradient(66% 54% at 80% 14%, ${pal.skyTopDark} 0%, transparent 66%), radial-gradient(56% 46% at 18% 22%, ${pal.skyMidDark} 0%, transparent 68%), radial-gradient(88% 30% at 50% 100%, rgba(${pal.mistRgbDark}, 0.16) 0%, transparent 72%)`
            : `radial-gradient(66% 54% at 80% 14%, ${pal.skyTopLight} 0%, transparent 66%), radial-gradient(56% 46% at 18% 22%, ${pal.skyMidLight} 0%, transparent 68%), radial-gradient(88% 28% at 50% 100%, rgba(${pal.mistRgbLight}, 0.10) 0%, transparent 72%)`,
        }}
      />

      {/* Crepuscular diagonal golden-hour shafts across the sky */}
      <svg
        viewBox="0 0 1440 680"
        preserveAspectRatio="xMaxYMin slice"
        className="absolute top-0 right-0 w-full h-[85vh] pointer-events-none"
        style={{
          transform: `translate3d(${(sunPx * 0.55).toFixed(1)}px, ${(sunPy * 0.4).toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        <defs>
          <linearGradient id="au-ray-grad" x1="1" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={pal.accent} stopOpacity={isDark ? 0.18 : 0.28} />
            <stop offset="46%" stopColor={pal.mid} stopOpacity={isDark ? 0.08 : 0.11} />
            <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
          </linearGradient>
        </defs>
        <g
          className={isAnimated ? 'ms-ambient-sunbeam' : ''}
          style={isAnimated ? { animationDuration: `${(10.5 / safeSpeed).toFixed(2)}s` } : undefined}
        >
          <polygon points="1240,108 700,680 480,680 1200,96" fill="url(#au-ray-grad)" />
          <polygon points="1266,118 1060,680 880,680 1226,110" fill="url(#au-ray-grad)" opacity="0.82" />
          <polygon points="1204,102 380,620 220,520 1178,90" fill="url(#au-ray-grad)" opacity="0.54" />
        </g>
      </svg>

      {/* Layered Golden Autumn Sun (upper-right sky) */}
      <div
        className="absolute top-10 sm:top-12 right-4 sm:right-10 lg:right-16 w-[200px] h-[200px] sm:w-[270px] sm:h-[270px] lg:w-[310px] lg:h-[310px]"
        style={{
          transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        <svg viewBox="0 0 300 300" className="w-full h-full overflow-visible">
          <defs>
            <radialGradient id="au-sun-corona" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.9 : 0.92} />
              <stop offset="22%" stopColor={pal.accent} stopOpacity={isDark ? 0.62 : 0.56} />
              <stop offset="52%" stopColor={pal.mid} stopOpacity={isDark ? 0.22 : 0.19} />
              <stop offset="80%" stopColor={pal.glow} stopOpacity={isDark ? 0.08 : 0.06} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <radialGradient id="au-sun-disc" cx="46%" cy="44%" r="54%">
              <stop offset="0%" stopColor="#ffffff" stopOpacity="0.96" />
              <stop offset="55%" stopColor={pal.core} stopOpacity="0.92" />
              <stop offset="100%" stopColor={pal.mid} stopOpacity="0.2" />
            </radialGradient>
          </defs>

          {/* Soft breathing golden aura */}
          <circle
            cx="150"
            cy="150"
            r="142"
            fill="url(#au-sun-corona)"
            className={isAnimated ? 'ms-au-sun-breathe' : ''}
            style={isAnimated ? { animationDuration: `${(7.4 / safeSpeed).toFixed(2)}s` } : undefined}
          />
          {/* Delicate warm optical halo ring */}
          <circle
            cx="150"
            cy="150"
            r="96"
            fill="none"
            stroke={pal.accent}
            strokeOpacity={isDark ? 0.18 : 0.26}
            strokeWidth="0.9"
            strokeDasharray="5 11"
            className={isAnimated ? 'ms-ambient-sun-spin' : ''}
            style={isAnimated ? { animationDuration: `${(120 / safeSpeed).toFixed(2)}s` } : undefined}
          />
          {/* Natural solar disc */}
          <circle cx="150" cy="150" r="42" fill="url(#au-sun-disc)" />
          <circle cx="150" cy="150" r="26" fill="#fffdf5" fillOpacity={isDark ? 0.85 : 0.92} />
        </svg>

        {/* Soft silk amber clouds drifting across lower sun */}
        <svg
          viewBox="0 0 360 80"
          className={`absolute -left-10 bottom-10 w-[126%] h-auto ${isAnimated ? 'ms-au-cloud-drift' : ''}`}
          style={{
            transform: `translate3d(${hazePx.toFixed(1)}px, 0, 0)`,
            animationDuration: isAnimated ? `${(26 / safeSpeed).toFixed(2)}s` : undefined,
          }}
        >
          <path
            d="M0,56 C58,36 118,52 178,34 C238,20 296,46 360,36 L360,80 L0,80 Z"
            fill={pal.core}
            fillOpacity={isDark ? 0.08 : 0.22}
          />
        </svg>
      </div>

      {/* Bottom Autumn Park Horizon: Rolling Ochre Hills, Mirror Stream, Arched Bridge, Lantern & Maple Canopy */}
      <div
        className="hidden sm:block absolute bottom-0 right-0 h-[195px] sm:h-[228px] lg:h-[256px]"
        style={{
          left: leftPad,
          transform: `translate3d(${hillPx.toFixed(1)}px, 0, 0)`,
          transition: 'transform 320ms ease-out, left 260ms ease',
        }}
      >
        <svg viewBox="0 0 1440 256" preserveAspectRatio="xMidYMax slice" className="w-full h-full">
          <defs>
            <linearGradient id="au-hill-far" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#78350f' : '#d97706'} stopOpacity={isDark ? 0.32 : 0.22} />
              <stop offset="100%" stopColor={isDark ? '#1c120c' : '#fde68a'} stopOpacity={isDark ? 0.85 : 0.42} />
            </linearGradient>
            <linearGradient id="au-hill-mid" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#451a03' : '#b45309'} stopOpacity={isDark ? 0.72 : 0.28} />
              <stop offset="100%" stopColor={isDark ? '#0f0b08' : '#78350f'} stopOpacity={isDark ? 0.94 : 0.36} />
            </linearGradient>
            <linearGradient id="au-pond-grad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={pal.pondTopDark} stopOpacity={isDark ? 0.76 : 0.22} />
              <stop offset="45%" stopColor={pal.pondTopLight} stopOpacity={isDark ? 0.24 : 0.46} />
              <stop offset="100%" stopColor={isDark ? '#1c120c' : '#92400e'} stopOpacity={isDark ? 0.88 : 0.32} />
            </linearGradient>
            <radialGradient id="au-lantern-halo" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.78 : 0.56} />
              <stop offset="45%" stopColor={pal.mid} stopOpacity={isDark ? 0.28 : 0.16} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>

          {/* Far soft rolling golden hills */}
          <path
            d="M0,176 C220,108 420,164 680,126 C940,92 1180,152 1440,108 L1440,256 L0,256 Z"
            fill="url(#au-hill-far)"
          />
          {/* Sunlit warm golden rim along far hillside */}
          <path
            d="M0,176 C220,108 420,164 680,126 C940,92 1180,152 1440,108"
            fill="none"
            stroke={pal.accent}
            strokeOpacity={isDark ? 0.24 : 0.46}
            strokeWidth="1.6"
          />

          {/* Calm amber mirror pond across center valley */}
          <ellipse cx="700" cy="222" rx="440" ry="38" fill="url(#au-pond-grad)" />
          {/* Shimmering sunlit water reflection bars */}
          {[
            { x1: 560, x2: 710, y: 210, d: 0 },
            { x1: 635, x2: 815, y: 221, d: 0.9 },
            { x1: 690, x2: 890, y: 232, d: 1.8 },
          ].map((l, idx) => (
            <line
              key={idx}
              x1={l.x1}
              y1={l.y}
              x2={l.x2}
              y2={l.y}
              stroke={pal.accent}
              strokeWidth="1.3"
              strokeLinecap="round"
              strokeOpacity={isDark ? 0.36 : 0.62}
              className={isAnimated ? 'ms-ambient-shimmer' : ''}
              style={isAnimated ? { animationDelay: `${l.d / safeSpeed}s`, animationDuration: `${(4.4 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          ))}

          {/* Expanding golden ripple on the stream when clicked */}
          {rippleKey > 0 && isAnimated && (
            <ellipse
              key={rippleKey}
              cx="700"
              cy="220"
              rx="28"
              ry="7"
              fill="none"
              stroke={pal.accent}
              strokeWidth="1.8"
              className="ms-au-pond-ripple"
            />
          )}

          {/* Picturesque arched wooden park footbridge spanning the stream */}
          <g transform="translate(612 162)">
            {/* Shadow reflection below arch */}
            <path d="M12,56 Q88,24 164,56" fill="none" stroke={pal.pondTopDark} strokeOpacity="0.34" strokeWidth="6" />
            {/* Vertical railing posts */}
            {[24, 52, 88, 124, 152].map((px) => {
              const t = (px - 88) / 76;
              const yBase = 48 - (1 - t * t) * 20;
              return (
                <line
                  key={px}
                  x1={px}
                  y1={yBase}
                  x2={px}
                  y2={yBase - 18}
                  stroke={isDark ? '#451a03' : '#5c3a21'}
                  strokeWidth="3.2"
                  strokeLinecap="round"
                />
              );
            })}
            {/* Handrail curve */}
            <path
              d="M14,34 Q88,0 162,34"
              fill="none"
              stroke={isDark ? '#78350f' : '#6b4226'}
              strokeWidth="3.4"
              strokeLinecap="round"
            />
            <path
              d="M14,34 Q88,0 162,34"
              fill="none"
              stroke={pal.accent}
              strokeOpacity={isDark ? 0.32 : 0.44}
              strokeWidth="1"
              strokeLinecap="round"
            />
            {/* Arch deck */}
            <path
              d="M2,54 Q88,18 174,54 L168,62 Q88,28 8,62 Z"
              fill={isDark ? '#2d160b' : '#5c3a21'}
              stroke={pal.mid}
              strokeOpacity={isDark ? 0.25 : 0.3}
              strokeWidth="0.9"
            />
            {/* Warm vintage park lantern beside the bridge */}
            <g transform="translate(184 8)">
              <circle cx="0" cy="-2" r="28" fill="url(#au-lantern-halo)" className={isAnimated ? 'ms-hw-candle' : ''} style={isAnimated ? { animationDuration: `${(3.1 / safeSpeed).toFixed(2)}s` } : undefined} />
              <line x1="0" y1="6" x2="0" y2="54" stroke={isDark ? '#1c1917' : '#3e2c1f'} strokeWidth="3.2" strokeLinecap="round" />
              <path d="M-7,5 L7,5 L5,16 L-5,16 Z" fill={pal.mid} stroke={isDark ? '#0f172a' : '#292524'} strokeWidth="1" className={isAnimated ? 'ms-hw-candle' : ''} style={isAnimated ? { animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined} />
              <polygon points="-9,5 0,-3 9,5" fill={isDark ? '#1c1917' : '#292524'} />
              <circle cx="0" cy="10.5" r="2.6" fill="#fffdf5" />
            </g>
          </g>

          {/* Left Framing Gnarled Maple Tree with Layered Golden-Crimson Canopy */}
          <g transform="translate(14 14)">
            {/* Dark rich bark trunk & reaching branches */}
            <path
              d="M68,242 Q76,184 62,126 Q54,96 36,64 M62,126 Q86,98 118,84 M68,162 Q108,142 138,132"
              stroke={isDark ? '#271a14' : '#4a3222'}
              strokeWidth="12"
              strokeLinecap="round"
              fill="none"
            />
            <path
              d="M68,242 Q76,184 62,126 Q54,96 36,64 M62,126 Q86,98 118,84"
              stroke={pal.mid}
              strokeOpacity={isDark ? 0.2 : 0.26}
              strokeWidth="1.5"
              strokeLinecap="round"
              fill="none"
            />
            {/* Layered painterly foliage clusters */}
            <g className={isAnimated ? 'ms-au-canopy-sway' : ''} style={isAnimated ? { animationDuration: `${(8.6 / safeSpeed).toFixed(2)}s` } : undefined}>
              <ellipse cx="48" cy="76" rx="64" ry="42" fill={pal.canopyB} fillOpacity={isDark ? 0.72 : 0.62} />
              <ellipse cx="98" cy="88" rx="54" ry="36" fill={pal.canopyA} fillOpacity={isDark ? 0.78 : 0.66} />
              <ellipse cx="144" cy="114" rx="44" ry="28" fill={pal.canopyB} fillOpacity={isDark ? 0.64 : 0.56} />
              <ellipse cx="64" cy="54" rx="42" ry="28" fill={pal.canopyC} fillOpacity={isDark ? 0.52 : 0.58} />
              <ellipse cx="112" cy="72" rx="34" ry="22" fill={pal.accent} fillOpacity={isDark ? 0.34 : 0.44} />
              {/* Scattered individual maple leaves peeking out of canopy */}
              <g transform="translate(178 106) rotate(42) scale(0.9)">
                <path d={MAPLE_D} fill={pal.canopyC} fillOpacity="0.88" />
              </g>
              <g transform="translate(152 62) rotate(-24) scale(0.75)">
                <path d={OAK_D} fill={pal.canopyA} fillOpacity="0.86" />
              </g>
            </g>
          </g>

          {/* Right-side distant autumn cypress/maple ridge (keeps bottom-right diorama clean) */}
          <g transform="translate(940 132)" fillOpacity={isDark ? 0.56 : 0.45}>
            <ellipse cx="32" cy="58" rx="36" ry="30" fill={pal.canopyB} />
            <ellipse cx="62" cy="48" rx="30" ry="24" fill={pal.canopyA} />
            <ellipse cx="96" cy="64" rx="28" ry="22" fill={pal.canopyC} />
          </g>

          {/* Foreground sculpted mossy banks framing the stream */}
          <path d="M0,210 C175,180 355,222 528,232 C310,248 148,252 0,256 Z" fill="url(#au-hill-mid)" />
          <path d="M892,232 C1070,222 1255,184 1440,202 L1440,256 L892,256 Z" fill="url(#au-hill-mid)" />
          {/* Warm backlit bank crest highlights */}
          <path d="M0,210 C175,180 355,222 528,232" fill="none" stroke={pal.mid} strokeOpacity={isDark ? 0.36 : 0.55} strokeWidth="1.8" />
          <path d="M892,232 C1070,222 1255,184 1440,202" fill="none" stroke={pal.mid} strokeOpacity={isDark ? 0.36 : 0.55} strokeWidth="1.8" />

          {/* Tiny fallen glowing leaves scattered along the left bank */}
          {[
            { x: 112, y: 222, r: 28, c: pal.canopyC, d: 'm' },
            { x: 186, y: 234, r: -42, c: pal.canopyB, d: 'o' },
            { x: 248, y: 226, r: 64, c: pal.canopyA, d: 'b' },
            { x: 320, y: 238, r: -18, c: pal.canopyC, d: 'm' },
          ].map((lf, i) => (
            <g key={i} transform={`translate(${lf.x} ${lf.y}) rotate(${lf.r}) scale(0.68)`} opacity={isDark ? 0.72 : 0.65}>
              <path d={lf.d === 'm' ? MAPLE_D : lf.d === 'o' ? OAK_D : BROAD_D} fill={lf.c} />
            </g>
          ))}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Corner Botanical Leaf & Rowan-Berry Swags + Interactive Hanging Leaves/Acorn ───────── */

const AutumnBoughCorner: React.FC<{
  pal: AutumnMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const bark = isDark ? '#5c3a21' : '#4a2e19';
  return (
    <svg
      viewBox="0 0 230 185"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Draped arching dark-bark boughs */}
      <path d="M0,10 C64,18 136,28 216,14" stroke={bark} strokeWidth="3.4" strokeLinecap="round" />
      <path d="M8,0 C16,56 22,112 12,168" stroke={bark} strokeWidth="2.8" strokeLinecap="round" />
      <path d="M46,16 Q72,44 96,52" stroke={bark} strokeWidth="1.7" strokeLinecap="round" />

      {/* Signature veined Maple leaf */}
      <g transform="translate(88 26) rotate(42) scale(1.42)">
        <path d={MAPLE_D} fill={pal.canopyB} fillOpacity="0.92" stroke={bark} strokeWidth="0.5" />
        <LeafVeins kind="maple" stroke={pal.core} opacity={0.62} />
      </g>
      {/* Lobed Oak leaf */}
      <g transform="translate(154 30) rotate(108) scale(1.25)">
        <path d={OAK_D} fill={pal.canopyA} fillOpacity="0.9" stroke={bark} strokeWidth="0.5" />
        <LeafVeins kind="oak" stroke={pal.accent} opacity={0.58} />
      </g>
      {/* Golden Birch leaf */}
      <g transform="translate(32 82) rotate(-26) scale(1.32)">
        <path d={BROAD_D} fill={pal.canopyC} fillOpacity="0.9" stroke={bark} strokeWidth="0.5" />
        <LeafVeins kind="broad" stroke={isDark ? '#451a03' : '#78350f'} opacity={0.5} />
      </g>
      {/* Scarlet rowan berry cluster */}
      <g transform="translate(122 36)">
        <path d="M-8,-14 Q-2,-4 -4,4 M-8,-14 Q4,-6 6,2 M-8,-14 Q0,-2 2,8" stroke={bark} strokeWidth="1" fill="none" />
        {[[-4, 5], [2, 8], [7, 2], [-1, 1], [4, -1]].map(([cx, cy], i) => (
          <circle key={i} cx={cx} cy={cy} r="3.6" fill={pal.berryColor} stroke="#fecaca" strokeWidth="0.55" />
        ))}
      </g>
    </svg>
  );
};

export const AutumnInteractiveMargins: React.FC<{
  mood: AutumnMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onLeafBurst: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onSummonFlock: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  hasSidebar,
  sidebarCollapsed,
  lang,
  onLeafBurst,
  onSummonFlock,
}) => {
  const pal = AUTUMN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [swingKeys, setSwingKeys] = useState<[number, number, number]>([0, 0, 0]);
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  const triggerSwing = (idx: 0 | 1 | 2, e: React.MouseEvent<HTMLElement>, color: string) => {
    setSwingKeys((prev) => {
      const next = [...prev] as [number, number, number];
      next[idx] = prev[idx] + 1;
      return next;
    });
    onLeafBurst(e, color);
  };

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.06) }}
    >
      {/* Top-Left Autumn Bough + Interactive Hanging Maple Leaf & Acorn */}
      <div className={`absolute top-12 ${leftOffset} w-40 h-36 sm:w-52 sm:h-44 transition-all duration-300`}>
        <AutumnBoughCorner pal={pal} isDark={isDark} />

        {/* Hanging golden maple leaf on fine stem */}
        <div data-hotspot
          onClick={(e) => triggerSwing(0, e, pal.mid)}
          className="absolute left-[52px] sm:left-[68px] top-[18px] rounded-full"
        >
          <div
            key={swingKeys[0]}
            className={swingKeys[0] > 0 && isAnimated ? 'ms-au-leaf-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDuration: isAnimated ? `${(6.2 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="34" height="68" viewBox="-17 0 34 68" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="28" stroke={pal.accent} strokeOpacity="0.65" strokeWidth="1" strokeDasharray="2 2" />
              <g transform="translate(0 44) rotate(12) scale(1.12)">
                <path d={MAPLE_D} fill={pal.canopyC} stroke="#78350f" strokeWidth="0.65" />
                <LeafVeins kind="maple" stroke="#451a03" opacity={0.45} />
              </g>
            </svg>
          </div>
        </div>

        {/* Hanging glossy brass-capped acorn */}
        <div data-hotspot
          onClick={(e) => triggerSwing(1, e, pal.accent)}
          className="hidden sm:block absolute left-[124px] top-[24px] rounded-full"
        >
          <div
            key={swingKeys[1]}
            className={swingKeys[1] > 0 && isAnimated ? 'ms-au-leaf-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-1.6s', animationDuration: isAnimated ? `${(6.8 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="26" height="58" viewBox="-13 0 26 58" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="24" stroke={pal.accent} strokeOpacity="0.62" strokeWidth="1" />
              <g transform="translate(0 36)">
                <path d="M-7,0 C-7,9.5 0,14.5 0,14.5 C0,14.5 7,9.5 7,0 Z" fill="#92400e" stroke="#451a03" strokeWidth="0.8" />
                <path d="M-3.2,3 Q-2.5,7.5 -1,10.5" stroke="#fde68a" strokeOpacity="0.38" strokeWidth="1" strokeLinecap="round" />
                <path d="M-8.6,0 Q0,-7.5 8.6,0 Z" fill="#5c3a21" stroke="#292524" strokeWidth="0.7" />
                <path d="M-4.5,-1 L-1.5,-4 M0,-0.5 L3,-3.5" stroke="#d97706" strokeWidth="0.65" opacity="0.6" />
              </g>
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Autumn Bough + Interactive Hanging Scarlet Leaf */}
      <div className="absolute top-12 right-0 w-36 h-32 sm:w-48 sm:h-40">
        <AutumnBoughCorner pal={pal} isDark={isDark} flipX />
        <div data-hotspot
          onClick={(e) => triggerSwing(2, e, pal.berryColor)}
          className="hidden sm:block absolute right-[72px] top-[20px] rounded-full"
        >
          <div
            key={swingKeys[2]}
            className={swingKeys[2] > 0 && isAnimated ? 'ms-au-leaf-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-0.8s', animationDuration: isAnimated ? `${(5.9 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="32" height="62" viewBox="-16 0 32 62" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="26" stroke={pal.accent} strokeOpacity="0.62" strokeWidth="1" strokeDasharray="2 2" />
              <g transform="translate(0 40) rotate(-18) scale(1.06)">
                <path d={MAPLE_D} fill={pal.canopyB} stroke="#450a0a" strokeWidth="0.65" />
                <LeafVeins kind="maple" stroke="#ffedd5" opacity={0.56} />
              </g>
            </svg>
          </div>
        </div>
      </div>

      {/* Clickable Bridge / Mirror Pond Hotspot to summon migrating birds & water ripple */}
      <div data-hotspot
        onClick={onSummonFlock}
        className="hidden lg:block absolute bottom-[24px] left-[45%] w-40 h-16 rounded-full"
        style={{ background: 'transparent' }}
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Hero Diorama: Steaming Cider Mug, Leaf Bouquet & Hedgehog ───────── */

export const AutumnMasterpieceDiorama: React.FC<{
  mood: AutumnMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onWarmSteam: (e: React.MouseEvent<HTMLElement>) => void;
  onGust: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonFlock: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  lang,
  onCycleMood,
  onWarmSteam,
  onGust,
  onSummonFlock,
}) => {
  const pal = AUTUMN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [steamPulse, setSteamPulse] = useState(0);
  const [hedgehogHop, setHedgehogHop] = useState(0);

  const handleMugClick = (e: React.MouseEvent<HTMLElement>) => {
    setSteamPulse((s) => s + 1);
    onWarmSteam(e);
  };

  const handleHedgehogClick = (e: React.MouseEvent<HTMLElement>) => {
    setHedgehogHop((h) => h + 1);
    onGust(e);
  };

  return (
    <div className="relative flex items-end pointer-events-none select-none">
      {/* Ground warm amber ambient reflection pool */}
      <div
        className="absolute -bottom-2 -right-2 w-56 sm:w-72 h-12 rounded-full pointer-events-none transition-colors duration-500"
        style={{
          background: `radial-gradient(ellipse at center, ${pal.glow}${isDark ? '46' : '28'} 0%, transparent 74%)`,
        }}
      />

      {/* Left Companion: Cozy Steaming Spiced-Cider / Tea Mug */}
      <div data-hotspot
        onClick={handleMugClick}
        className="hidden sm:block relative -mr-3 mb-0.5 rounded-xl transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <svg width="50" height="64" viewBox="0 0 50 64" fill="none" className="overflow-visible">
          {/* Gentle curling steam wisps */}
          <g
            key={steamPulse}
            className={isAnimated ? 'ms-au-steam' : ''}
            style={isAnimated ? { animationDuration: `${(3.8 / safeSpeed).toFixed(2)}s` } : undefined}
            stroke={pal.core}
            strokeOpacity={isDark ? 0.56 : 0.45}
            strokeWidth="2.1"
            strokeLinecap="round"
            fill="none"
          >
            <path d="M18,22 C13,15 23,11 18,3" />
            <path d="M27,20 C32,13 22,9 28,2" />
          </g>
          {/* Cinnamon stick peeking out */}
          <line x1="28" y1="24" x2="36" y2="12" stroke="#78350f" strokeWidth="3.6" strokeLinecap="round" />
          {/* Mug handle */}
          <path d="M35,32 C46,32 46,48 35,48" stroke={pal.core} strokeOpacity="0.72" strokeWidth="3.4" strokeLinecap="round" fill="none" />
          {/* Ceramic body */}
          <rect x="9" y="25" width="28" height="31" rx="6" fill={pal.mugColor} stroke={pal.core} strokeOpacity="0.38" strokeWidth="1" />
          {/* Hot golden surface inside rim */}
          <ellipse cx="23" cy="26" rx="13" ry="4" fill="#451a03" stroke={pal.accent} strokeOpacity="0.5" strokeWidth="0.9" />
          {/* Tiny painted maple emblem */}
          <g transform="translate(23 41) scale(0.55)">
            <path d={MAPLE_D} fill={pal.accent} fillOpacity="0.9" />
          </g>
        </svg>
      </div>

      {/* Centerpiece: Elevated Signature Autumn Harvest Leaf Bouquet */}
      <div data-hotspot
        onClick={onCycleMood}
        className="relative rounded-2xl transition-transform active:scale-95 hover:scale-[1.04]"
      >
        <div
          className={isAnimated ? 'ms-au-bouquet-sway' : ''}
          style={{ transformOrigin: 'bottom center', animationDuration: isAnimated ? `${(6.8 / safeSpeed).toFixed(2)}s` : undefined }}
        >
          <svg
            width="138"
            height="118"
            viewBox="0 0 144 122"
            fill="none"
            strokeLinecap="round"
            strokeLinejoin="round"
            className="w-[82px] sm:w-[138px] h-auto overflow-visible"
          >
            <defs>
              <radialGradient id="au-hero-aura" cx="50%" cy="50%" r="50%">
                <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? 0.34 : 0.24} />
                <stop offset="60%" stopColor={pal.glow} stopOpacity={isDark ? 0.12 : 0.08} />
                <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
              </radialGradient>
              <linearGradient id="au-maple-fill" x1="0" y1="1" x2="0.8" y2="0">
                <stop offset="0%" stopColor="#7c2d12" />
                <stop offset="48%" stopColor={pal.canopyB} />
                <stop offset="86%" stopColor={pal.canopyA} />
                <stop offset="100%" stopColor={pal.canopyC} />
              </linearGradient>
              <linearGradient id="au-oak-fill" x1="0.2" y1="1" x2="0.8" y2="0">
                <stop offset="0%" stopColor="#78350f" />
                <stop offset="55%" stopColor={pal.canopyA} />
                <stop offset="100%" stopColor={pal.mid} />
              </linearGradient>
              <linearGradient id="au-birch-fill" x1="0" y1="1" x2="0.6" y2="0">
                <stop offset="0%" stopColor="#a16207" />
                <stop offset="58%" stopColor={pal.canopyC} />
                <stop offset="100%" stopColor={pal.core} />
              </linearGradient>
            </defs>

            <ellipse cx="72" cy="60" rx="62" ry="50" fill="url(#au-hero-aura)" />

            {/* Scarlet rowan berry sprig peeking out upper-right */}
            <g transform="translate(106 32)">
              <path d="M-12,24 Q-4,8 2,-4 M-4,10 Q6,4 12,0" stroke="#5c3a21" strokeWidth="1.8" fill="none" />
              {[[2, -4], [8, 2], [-3, 1], [5, -10], [11, -5]].map(([cx, cy], i) => (
                <circle key={i} cx={cx} cy={cy} r="4.2" fill={pal.berryColor} stroke="#fecaca" strokeWidth="0.65" />
              ))}
            </g>

            {/* Left lobed oak leaf */}
            <g transform="translate(42 64) rotate(-30) scale(2.15)">
              <path d={OAK_D} fill="url(#au-oak-fill)" fillOpacity="0.94" stroke="#451a03" strokeWidth="0.45" />
              <LeafVeins kind="oak" stroke={pal.accent} opacity={0.62} />
            </g>

            {/* Golden birch leaf right */}
            <g transform="translate(100 76) rotate(48) scale(1.75)">
              <path d={BROAD_D} fill="url(#au-birch-fill)" fillOpacity="0.94" stroke="#78350f" strokeWidth="0.45" />
              <LeafVeins kind="broad" stroke="#fef9c3" opacity={0.6} />
            </g>

            {/* Hero Sugar/Norway Maple leaf centerpiece */}
            <g transform="translate(72 52) rotate(10) scale(2.55)">
              <path d={MAPLE_D} fill="url(#au-maple-fill)" fillOpacity="0.96" stroke="#451a03" strokeWidth="0.42" />
              <LeafVeins kind="maple" stroke={pal.core} opacity={0.68} />
            </g>

            {/* Twin glossy cross-hatched acorns at base */}
            <g transform="translate(56 90) rotate(-18)">
              <path d="M-8,0 C-8,10.5 0,16.5 0,16.5 C0,16.5 8,10.5 8,0 Z" fill="#92400e" stroke="#451a03" strokeWidth="0.9" />
              <path d="M-4,3.5 Q-3,8.5 -1.2,12" stroke="#fde68a" strokeWidth="1" opacity="0.38" />
              <path d="M-9.6,0 Q0,-8.5 9.6,0 Z" fill="#5c3a21" stroke="#292524" strokeWidth="0.85" />
              <path d="M-5.5,-1.2 L-2,-5 M-1,-0.6 L3.2,-4.5 M3,-0.6 L6,-3" stroke="#d97706" strokeWidth="0.6" opacity="0.62" />
              <line x1="0" y1="-4" x2="0.6" y2="-9" stroke="#5c3a21" strokeWidth="1.4" />
            </g>
            <g transform="translate(77 95) rotate(24) scale(0.8)">
              <path d="M-8,0 C-8,10.5 0,16.5 0,16.5 C0,16.5 8,10.5 8,0 Z" fill="#b45309" stroke="#451a03" strokeWidth="0.9" />
              <path d="M-9.6,0 Q0,-8.5 9.6,0 Z" fill="#451a03" stroke="#292524" strokeWidth="0.85" />
            </g>
          </svg>
        </div>
      </div>

      {/* Right Companion: Playful Woodland Hedgehog (Ёжик) carrying a red maple leaf */}
      <div data-hotspot
        onClick={handleHedgehogClick}
        className="relative -ml-3 mb-0.5 rounded-xl transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <div key={hedgehogHop} className={hedgehogHop > 0 && isAnimated ? 'ms-au-hop' : ''}>
          <svg width="56" height="50" viewBox="0 0 60 52" fill="none" className="w-[36px] sm:w-[56px] h-auto overflow-visible">
            {/* Soft warm backing rim in dark mode for crisp legibility */}
            {isDark && <ellipse cx="29" cy="30" rx="22" ry="15" fill={pal.accent} fillOpacity="0.1" />}
            {/* Spiky warm-russet coat */}
            <path
              d="M10,38 L6,31 L12,28 L9,21 L17,20 L18,12 L26,15 L31,10 L35,16 L43,15 L41,23 L48,27 L42,38 Z"
              fill={isDark ? '#78350f' : '#5c3a21'}
              stroke={isDark ? pal.accent : '#292524'}
              strokeOpacity={isDark ? 0.55 : 0.7}
              strokeWidth="0.9"
              strokeLinejoin="round"
            />
            {/* Warm cream snout & belly */}
            <path
              d="M18,38 C18,29 29,24 39,25 C46,26 52,31 54,34 C51,39 42,40 18,38 Z"
              fill={isDark ? '#fde68a' : '#f5e1c0'}
              stroke="#78350f"
              strokeWidth="0.8"
            />
            {/* Tiny ear */}
            <circle cx="38" cy="24" r="3" fill={isDark ? '#d97706' : '#92400e'} stroke={pal.core} strokeOpacity="0.4" strokeWidth="0.7" />
            {/* Cute bright eye & dark button nose */}
            <circle cx="44" cy="30.5" r="1.9" fill="#0f172a" />
            <circle cx="44.6" cy="30" r="0.65" fill="#ffffff" />
            <circle cx="53.5" cy="33.5" r="2.2" fill="#1e293b" />
            {/* Tiny paws */}
            <ellipse cx="22" cy="40" rx="3.4" ry="2.2" fill="#451a03" />
            <ellipse cx="38" cy="40" rx="3.4" ry="2.2" fill="#451a03" />
            {/* Iconic tiny crimson maple leaf perched on its spines! */}
            <g transform="translate(24 14) rotate(-26) scale(0.58)">
              <path d={MAPLE_D} fill={pal.berryColor} stroke="#fef3c7" strokeWidth="0.7" />
            </g>
          </svg>
        </div>
      </div>

      {/* Discrete Star button to launch the migrating bird V-flock */}
      <div data-hotspot
        onClick={onSummonFlock}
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
