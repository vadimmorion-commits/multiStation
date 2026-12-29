import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Botanical:
 * "Glasshouse Conservatory" («Оранжерея» / «Стеклянный сад») — serene sunlit
 * greenhouse sanctuary featuring:
 *  - Subtle Victorian arched glasshouse mullions & diagonal sunbeams (backdrop z-[1])
 *  - Trailing botanical ivy & eucalyptus corner vines + crisp sunlit orb gauge (z-[19])
 *  - Handcrafted bottom-right diorama (z-[22]): vintage brass watering can, terracotta
 *    pot with fenestrated Monstera deliciosa & fern fronds, glass cloche terrarium bell-jar,
 *    and compact hummingbird summon button
 *  - Dual-canvas live engine: low-lying conservatory dew mist behind cards (z-[2]),
 *    wandering glowing fireflies, drifting spores/dandelion seeds, mist shower, and a
 *    jewel-toned hovering hummingbird above cards (z-[21]).
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type BotanicalMood = 'fern' | 'mint' | 'amber';

export interface BotanicalMoodSpec {
  id: BotanicalMood;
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
  leafDark: string;
  leafMid: string;
  leafLight: string;
  stem: string;
  fireflyCore: string;
  fireflyGlow: string;
  birdBody: string;
  birdThroat: string;
  sparkColors: string[];
}

export const BOTANICAL_MOODS: Record<BotanicalMood, BotanicalMoodSpec> = {
  fern: {
    id: 'fern',
    labelRu: 'Папоротник',
    labelEn: 'Fern',
    core: '#fef9c3',
    mid: '#4ade80',
    glow: '#15803d',
    accent: '#fbbf24',
    skyTopDark: 'rgba(74, 222, 128, 0.20)',
    skyTopLight: 'rgba(22, 163, 74, 0.11)',
    skyMidDark: 'rgba(251, 191, 36, 0.14)',
    skyMidLight: 'rgba(202, 138, 4, 0.08)',
    mistRgbDark: '74, 222, 128',
    mistRgbLight: '22, 101, 52',
    leafDark: '#14532d',
    leafMid: '#16a34a',
    leafLight: '#86efac',
    stem: '#15803d',
    fireflyCore: '#fef9c3',
    fireflyGlow: '#facc15',
    birdBody: '#10b981',
    birdThroat: '#fbbf24',
    sparkColors: ['#fef9c3', '#fde047', '#86efac', '#4ade80', '#ffffff'],
  },
  mint: {
    id: 'mint',
    labelRu: 'Роса',
    labelEn: 'Dew',
    core: '#ecfeff',
    mid: '#34d399',
    glow: '#0f766e',
    accent: '#7dd3fc',
    skyTopDark: 'rgba(52, 211, 153, 0.20)',
    skyTopLight: 'rgba(13, 148, 136, 0.11)',
    skyMidDark: 'rgba(125, 211, 252, 0.14)',
    skyMidLight: 'rgba(2, 132, 199, 0.07)',
    mistRgbDark: '110, 231, 183',
    mistRgbLight: '15, 118, 110',
    leafDark: '#115e59',
    leafMid: '#14b8a6',
    leafLight: '#99f6e4',
    stem: '#0f766e',
    fireflyCore: '#ecfeff',
    fireflyGlow: '#5eead4',
    birdBody: '#14b8a6',
    birdThroat: '#38bdf8',
    sparkColors: ['#ecfeff', '#bae6fd', '#99f6e4', '#34d399', '#ffffff'],
  },
  amber: {
    id: 'amber',
    labelRu: 'Вечер',
    labelEn: 'Dusk',
    core: '#fff7ed',
    mid: '#f59e0b',
    glow: '#166534',
    accent: '#fb923c',
    skyTopDark: 'rgba(245, 158, 11, 0.22)',
    skyTopLight: 'rgba(217, 119, 6, 0.10)',
    skyMidDark: 'rgba(34, 197, 94, 0.14)',
    skyMidLight: 'rgba(21, 128, 61, 0.07)',
    mistRgbDark: '251, 191, 36',
    mistRgbLight: '146, 64, 14',
    leafDark: '#1a2e05',
    leafMid: '#4d7c0f',
    leafLight: '#bef264',
    stem: '#3f6212',
    fireflyCore: '#fffbeb',
    fireflyGlow: '#fbbf24',
    birdBody: '#059669',
    birdThroat: '#f97316',
    sparkColors: ['#fffbeb', '#fde68a', '#fbbf24', '#bef264', '#fb923c'],
  },
};

export const BOTANICAL_MOOD_ORDER: BotanicalMood[] = ['fern', 'mint', 'amber'];

const SUN_POS_CLASS = 'top-[54px] right-2.5 sm:top-[64px] sm:right-8 w-11 h-11 sm:w-[78px] sm:h-[78px]';

const BotanicalSunMedallion: React.FC<{
  pal: BotanicalMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
}> = ({ pal, isDark, isAnimated, safeSpeed }) => (
  <svg viewBox="0 0 100 100" className="w-full h-full overflow-visible" aria-hidden="true">
    <defs>
      <radialGradient id={`bot-sun-${pal.id}`} cx="50%" cy="50%" r="50%">
        <stop offset="0%" stopColor={pal.core} stopOpacity="0.96" />
        <stop offset="52%" stopColor={pal.accent} stopOpacity={isDark ? '0.62' : '0.46'} />
        <stop offset="100%" stopColor={pal.mid} stopOpacity="0" />
      </radialGradient>
    </defs>
    {/* Soft sunlit conservatory window glow */}
    <circle
      cx="50"
      cy="50"
      r="42"
      fill={`url(#bot-sun-${pal.id})`}
      className={isAnimated ? 'ms-bot-sun-breathe' : ''}
      style={{ animationDuration: isAnimated ? `${(7.2 / safeSpeed).toFixed(1)}s` : undefined }}
    />
    {/* Delicate brass botanical ring + leaf ticks */}
    <circle cx="50" cy="50" r="28" fill="none" stroke={isDark ? pal.accent : pal.glow} strokeOpacity={isDark ? '0.44' : '0.38'} strokeWidth="1" strokeDasharray="6 4" />
    <circle cx="50" cy="50" r="18" fill={pal.core} fillOpacity={isDark ? '0.88' : '0.78'} />
    {/* Minimal delicate leaf silhouette emblem tucked inside rim */}
    <path
      d="M50,40 Q58,46 50,60 Q42,46 50,40 Z"
      fill={pal.leafMid}
      fillOpacity={isDark ? '0.82' : '0.72'}
    />
    <line x1="50" y1="42" x2="50" y2="59" stroke={pal.core} strokeWidth="0.9" opacity="0.85" />
  </svg>
);

/* ───────── 1. Backdrop Layer (z-[1]): Sunlit Conservatory Wash, Light Shafts & Arched Glasshouse Horizon ───────── */

export const BotanicalMasterpieceBackdrop: React.FC<{
  mood: BotanicalMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = BOTANICAL_MOODS[mood];
  const isDark = themeMode === 'dark';
  const sunPx = parallax.x * -10;
  const sunPy = parallax.y * -6;
  const archPx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const mullion = isDark ? pal.leafLight : pal.glow;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Lush calm sunlit greenhouse washes */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(62% 48% at 84% 18%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 44% at 18% 24%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(92% 38% at 50% 100%, ${isDark ? 'rgba(5, 46, 22, 0.42)' : 'rgba(220, 252, 231, 0.46)'} 0%, transparent 74%)`,
          ].join(', '),
        }}
      />

      {/* Soft diagonal sunbeams streaming through conservatory glass panes */}
      <div
        className="hidden sm:block absolute inset-0 overflow-hidden transition-transform duration-500 ease-out"
        style={{ transform: `translate3d(${(sunPx * 0.5).toFixed(1)}px, ${(sunPy * 0.35).toFixed(1)}px, 0)` }}
      >
        <div
          className={`absolute -top-24 right-[10%] w-[180px] h-[90vh] origin-top rotate-[22deg] ${isAnimated ? 'ms-ambient-sunbeam' : ''}`}
          style={{
            animationDuration: isAnimated ? `${(12 / safeSpeed).toFixed(1)}s` : undefined,
            background: `linear-gradient(180deg, ${isDark ? `${pal.core}22` : `${pal.accent}1a`} 0%, transparent 72%)`,
          }}
        />
        <div
          className={`absolute -top-24 right-[24%] w-[110px] h-[82vh] origin-top rotate-[25deg] ${isAnimated ? 'ms-ambient-sunbeam' : ''}`}
          style={{
            animationDelay: '-4s',
            animationDuration: isAnimated ? `${(14 / safeSpeed).toFixed(1)}s` : undefined,
            background: `linear-gradient(180deg, ${isDark ? `${pal.leafLight}18` : `${pal.mid}14`} 0%, transparent 68%)`,
          }}
        />
      </div>

      {/* Wide warm halo centered behind the unblurred sunlit medallion */}
      <div
        className={`absolute ${SUN_POS_CLASS} transition-transform duration-500 ease-out`}
        style={{ transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 240 240" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="bot-back-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.accent} stopOpacity={isDark ? '0.32' : '0.20'} />
              <stop offset="50%" stopColor={pal.mid} stopOpacity={isDark ? '0.14' : '0.09'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>
          <circle cx="120" cy="120" r="240" fill="url(#bot-back-aura)" />
        </svg>
      </div>

      {/* Subtle Victorian glasshouse arched conservatory silhouette along bottom horizon */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[196px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${archPx.toFixed(1)}px, 0, 0)`,
          WebkitMaskImage: 'linear-gradient(0deg, rgba(0,0,0,0.92) 0%, rgba(0,0,0,0.34) 56%, transparent 100%)',
          maskImage: 'linear-gradient(0deg, rgba(0,0,0,0.92) 0%, rgba(0,0,0,0.34) 56%, transparent 100%)',
        }}
      >
        <svg viewBox="0 0 1440 200" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Gentle distant botanical hill & arched glass conservatory dome */}
          <path
            d="M0,164 Q260,126 520,152 Q860,118 1180,148 Q1320,136 1440,156 L1440,200 L0,200 Z"
            fill={isDark ? pal.leafDark : pal.leafLight}
            fillOpacity={isDark ? '0.34' : '0.24'}
          />
          {/* Subtle glasshouse dome arches in center distance */}
          <g transform="translate(520 56)" opacity={isDark ? '0.28' : '0.24'} stroke={mullion} strokeWidth="1.2" fill="none">
            <path d="M0,144 L0,64 A200,90 0 0,1 400,64 L400,144" />
            <path d="M56,144 L56,52 A144,68 0 0,1 344,52 L344,144" />
            <line x1="200" y1="-26" x2="200" y2="144" />
            <line x1="120" y1="6" x2="120" y2="144" />
            <line x1="280" y1="6" x2="280" y2="144" />
            <line x1="0" y1="64" x2="400" y2="64" />
            <line x1="0" y1="104" x2="400" y2="104" />
          </g>
          {/* Soft low fern silhouettes peeking on left horizon */}
          <g transform="translate(68 158)" fill={isDark ? pal.leafMid : pal.leafDark} opacity={isDark ? '0.28' : '0.20'}>
            <path d="M0,42 Q-12,12 -32,-6 Q-6,4 8,42 Z" />
            <path d="M12,42 Q18,6 42,-12 Q28,12 22,42 Z" />
            <path d="M4,42 Q2,0 6,-22 Q16,2 14,42 Z" />
          </g>
          {/* Interactive dew ripple when horizon hotspot is clicked */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(720 162)">
              <ellipse cx="0" cy="0" rx="30" ry="9" fill="none" stroke={pal.core} strokeWidth="1.8" className={isAnimated ? 'ms-bot-ripple' : ''} />
              <ellipse cx="0" cy="0" rx="16" ry="5" fill="none" stroke={pal.mid} strokeWidth="1.3" className={isAnimated ? 'ms-bot-ripple' : ''} style={{ animationDelay: '0.18s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Trailing Botanical Ivy/Eucalyptus Corner Vines & Sun Medallion (z-[19]) ───────── */

const BotanicalCornerVine: React.FC<{
  pal: BotanicalMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
  flipX?: boolean;
}> = ({ pal, isDark, isAnimated, safeSpeed, flipX = false }) => (
  <svg
    viewBox="0 0 220 150"
    fill="none"
    className="w-full h-full overflow-visible pointer-events-none"
    style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
    aria-hidden="true"
  >
    <g
      className={isAnimated ? 'ms-bot-vine-sway' : ''}
      style={{ transformOrigin: '0px 0px', animationDuration: isAnimated ? `${(9.2 / safeSpeed).toFixed(1)}s` : undefined }}
    >
      {/* Graceful curved main botanical stem */}
      <path
        d="M-6,12 C38,24 72,18 118,22 C152,25 182,14 206,6"
        stroke={isDark ? pal.leafMid : pal.stem}
        strokeOpacity={isDark ? '0.68' : '0.58'}
        strokeWidth="2.1"
        strokeLinecap="round"
      />
      {/* Secondary trailing ivy tendril */}
      <path
        d="M28,18 C36,52 24,84 42,118"
        stroke={isDark ? pal.leafMid : pal.stem}
        strokeOpacity={isDark ? '0.58' : '0.50'}
        strokeWidth="1.5"
        strokeLinecap="round"
      />

      {/* Rounded eucalyptus & tapered ivy leaves */}
      {[
        { x: 24, y: 16, r: -28, s: 1.0, c: pal.leafMid },
        { x: 56, y: 20, r: 22, s: 0.92, c: pal.leafLight },
        { x: 92, y: 20, r: -18, s: 0.88, c: pal.leafMid },
        { x: 132, y: 22, r: 16, s: 0.78, c: pal.leafLight },
        { x: 168, y: 17, r: -14, s: 0.68, c: pal.leafMid },
        // Trailing vine leaves
        { x: 30, y: 46, r: -52, s: 0.76, c: pal.leafLight },
        { x: 28, y: 74, r: 42, s: 0.68, c: pal.leafMid },
        { x: 36, y: 98, r: -46, s: 0.56, c: pal.leafLight },
      ].map((lf, idx) => (
        <g key={idx} transform={`translate(${lf.x} ${lf.y}) rotate(${lf.r}) scale(${lf.s})`}>
          <path
            d="M0,0 C10,-12 22,-8 26,0 C22,8 10,12 0,0 Z"
            fill={lf.c}
            fillOpacity={isDark ? '0.68' : '0.60'}
            stroke={isDark ? pal.leafDark : pal.stem}
            strokeOpacity="0.45"
            strokeWidth="0.9"
          />
          <line x1="2" y1="0" x2="22" y2="0" stroke={pal.core} strokeOpacity="0.42" strokeWidth="0.7" />
        </g>
      ))}
    </g>
  </svg>
);

export const BotanicalInteractiveMargins: React.FC<{
  mood: BotanicalMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSummonHummingbird: (e: React.MouseEvent<HTMLElement>) => void;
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
  onSummonHummingbird,
}) => {
  const pal = BOTANICAL_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const sunPx = parallax.x * -10;
  const sunPy = parallax.y * -6;

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.04) }}
    >
      {/* Crisp unblurred sunlit botanical medallion in open upper-right corner */}
      <div
        className={`pointer-events-none absolute ${SUN_POS_CLASS} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.90 : 0.84,
        }}
      >
        <BotanicalSunMedallion pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Left Trailing Ivy Corner (hidden on narrow mobile to keep card headline clear) */}
      <div className={`hidden sm:block absolute top-12 ${leftOffset} w-52 h-36 transition-all duration-300`}>
        <BotanicalCornerVine pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Right Trailing Ivy Corner */}
      <div className="hidden sm:block absolute top-12 right-0 w-48 h-32">
        <BotanicalCornerVine pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} flipX />
      </div>

      {/* Hidden center conservatory hotspot -> summons hummingbird & dew ripple */}
      <div data-hotspot
        onClick={onSummonHummingbird}
        className="hidden lg:block absolute bottom-[22px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Botanical Conservatory Diorama (z-[22]): Watering Can, Terracotta Monstera, Terrarium Cloche ───────── */

export const BotanicalMasterpieceDiorama: React.FC<{
  mood: BotanicalMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onMistShower: (e: React.MouseEvent<HTMLElement>) => void;
  onFireflyBloom: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonHummingbird: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onMistShower, onFireflyBloom, onSummonHummingbird }) => {
  const pal = BOTANICAL_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [canKey, setCanKey] = useState(0);
  const [domeKey, setDomeKey] = useState(0);

  return (
    <div className="flex items-end gap-1 sm:gap-2 select-none">
      {/* 1. Vintage Brass Watering Can (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setCanKey((k) => k + 1);
          onMistShower(e);
        }}
        className="hidden sm:block group rounded-lg mb-0.5"
      >
        <div key={canKey} className={canKey > 0 && isAnimated ? 'ms-bot-pour' : ''}>
          <svg width="56" height="52" viewBox="0 0 56 52" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="26" cy="48" rx="18" ry="3.6" fill="#000000" opacity={isDark ? '0.35' : '0.15'} />
            {/* Curved back handle */}
            <path d="M16,24 C4,20 4,40 16,42" stroke="#d97706" strokeWidth="3.2" strokeLinecap="round" fill="none" />
            <path d="M16,24 C6,21 6,38 16,41" stroke="#fde68a" strokeWidth="1" strokeLinecap="round" opacity="0.65" fill="none" />
            {/* Long slender watering spout */}
            <path d="M35,34 L48,18 L51,21 L36,41 Z" fill="#b45309" stroke="#78350f" strokeWidth="0.9" strokeLinejoin="round" />
            {/* Rose sprinkler head */}
            <ellipse cx="50.5" cy="18.5" rx="3.4" ry="4.8" transform="rotate(-38 50.5 18.5)" fill="#fbbf24" stroke="#92400e" strokeWidth="0.9" />
            {/* Body drum */}
            <path d="M15,23 L35,23 L37,45 L13,45 Z" fill="#d97706" stroke="#92400e" strokeWidth="1.2" strokeLinejoin="round" />
            <path d="M18,24 L23,24 L22,44 L17,44 Z" fill="#fde68a" opacity="0.34" />
            {/* Top rim collar */}
            <ellipse cx="25" cy="23" rx="10" ry="2.8" fill="#fbbf24" stroke="#92400e" strokeWidth="1" />
          </svg>
        </div>
      </div>

      {/* 2. Centerpiece Terracotta Planter with Fenestrated Monstera & Arching Fern Fronds (cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <svg width="104" height="118" viewBox="0 0 104 118" fill="none" className="w-[68px] h-[78px] sm:w-[104px] sm:h-[118px] overflow-visible transition-transform duration-300 group-hover:scale-[1.03]">
          {/* Soft floor shadow */}
          <ellipse cx="52" cy="112" rx="34" ry="5" fill="#000000" opacity={isDark ? '0.40' : '0.18'} />

          {/* Lush swaying Monstera & Fern foliage */}
          <g
            className={isAnimated ? 'ms-bot-frond-sway' : ''}
            style={{ transformOrigin: '52px 76px', animationDuration: isAnimated ? `${(6.4 / safeSpeed).toFixed(1)}s` : undefined }}
          >
            {/* Left arching fern frond */}
            <path d="M48,76 Q28,54 14,28" stroke={pal.stem} strokeWidth="2" strokeLinecap="round" />
            {[
              [40, 66, -12, 10],
              [33, 56, -16, 9],
              [26, 46, -22, 8],
              [20, 36, -26, 6],
            ].map(([x, y, ang, len], idx) => (
              <g key={`fl-${idx}`} transform={`translate(${x} ${y}) rotate(${ang})`}>
                <path d={`M0,0 Q-${len},-${len * 0.45} -${len * 1.15},0 Q-${len * 0.5},${len * 0.35} 0,0 Z`} fill={pal.leafMid} />
                <path d={`M0,0 Q${len * 0.4},-${len * 0.85} ${len * 0.75},-${len * 0.5} Q${len * 0.5},${len * 0.2} 0,0 Z`} fill={pal.leafLight} fillOpacity="0.88" />
              </g>
            ))}

            {/* Right tall fern sprig */}
            <path d="M56,76 Q74,52 88,24" stroke={pal.stem} strokeWidth="1.9" strokeLinecap="round" />
            {[
              [64, 65, 14, 10],
              [71, 54, 18, 9],
              [77, 43, 24, 7.5],
              [82, 33, 28, 5.5],
            ].map(([x, y, ang, len], idx) => (
              <g key={`fr-${idx}`} transform={`translate(${x} ${y}) rotate(${ang})`}>
                <path d={`M0,0 Q${len},-${len * 0.45} ${len * 1.15},0 Q${len * 0.5},${len * 0.35} 0,0 Z`} fill={pal.leafMid} />
                <path d={`M0,0 Q-${len * 0.35},-${len * 0.8} -${len * 0.65},-${len * 0.45} Q-${len * 0.4},${len * 0.2} 0,0 Z`} fill={pal.leafLight} fillOpacity="0.88" />
              </g>
            ))}

            {/* Back Monstera leaf (right) */}
            <path d="M54,76 Q62,56 68,46" stroke={pal.stem} strokeWidth="2.4" strokeLinecap="round" />
            <g transform="translate(69 44) rotate(24)">
              <path d="M0,18 C-16,12 -18,-10 0,-22 C18,-10 16,12 0,18 Z" fill={pal.leafDark} />
              <path d="M0,14 C-11,9 -12,-7 0,-16 C12,-7 11,9 0,14 Z" fill={pal.leafMid} opacity="0.72" />
              {/* Characteristic fenestration splits */}
              <path d="M-12,-2 L-4,-1 M12,-2 L4,-1 M-11,-9 L-4,-7 M11,-9 L4,-7" stroke={isDark ? '#0b1120' : '#f8fafc'} strokeOpacity="0.55" strokeWidth="1.7" strokeLinecap="round" />
              <line x1="0" y1="16" x2="0" y2="-16" stroke={pal.leafLight} strokeOpacity="0.55" strokeWidth="1" />
            </g>

            {/* Front Hero Monstera Leaf (left-center) */}
            <path d="M49,76 Q44,50 42,32" stroke={pal.stem} strokeWidth="2.6" strokeLinecap="round" />
            <g transform="translate(41 28) rotate(-14)">
              <path d="M0,22 C-20,16 -24,-12 0,-26 C24,-12 20,16 0,22 Z" fill={pal.leafMid} stroke={pal.leafDark} strokeWidth="1.2" />
              <path d="M-2,16 C-12,10 -14,-8 -1,-18" fill={pal.leafLight} fillOpacity="0.28" />
              {/* Iconic Monstera slits */}
              <path d="M-16,2 L-5,1 M16,2 L5,1 M-15,-7 L-6,-5 M15,-7 L6,-5" stroke={isDark ? '#0b1120' : '#e2e8f0'} strokeOpacity="0.65" strokeWidth="2" strokeLinecap="round" />
              <line x1="0" y1="20" x2="0" y2="-20" stroke={pal.leafLight} strokeOpacity="0.72" strokeWidth="1.2" />
            </g>
          </g>

          {/* Handcrafted Terracotta Pot + Saucer */}
          <ellipse cx="52" cy="110" rx="27" ry="4.5" fill="#9a3412" stroke="#7c2d12" strokeWidth="1" />
          <path d="M30,80 L74,80 L67,108 L37,108 Z" fill="#c2410c" stroke="#7c2d12" strokeWidth="1.2" strokeLinejoin="round" />
          {/* Warm sunlight highlight stripe on clay pot */}
          <path d="M35,81 L43,81 L41,107 L38,107 Z" fill="#fb923c" opacity="0.32" />
          {/* Pot rim lip */}
          <rect x="26" y="73" width="52" height="9" rx="3" fill="#ea580c" stroke="#7c2d12" strokeWidth="1.2" />
          <rect x="28" y="74.5" width="48" height="2.4" rx="1.2" fill="#fdba74" opacity="0.45" />
          {/* Tiny moss cap peeking over soil */}
          <ellipse cx="52" cy="73" rx="20" ry="3.2" fill={pal.leafDark} />
          <circle cx="43" cy="72.5" r="2.2" fill={pal.leafMid} />
          <circle cx="58" cy="72.5" r="2.4" fill={pal.leafLight} opacity="0.82" />
        </svg>
      </div>

      {/* 3. Glass Bell-Jar Terrarium Cloche Dome (click spawns glowing fireflies & spores!) */}
      <div data-hotspot
        onClick={(e) => {
          setDomeKey((k) => k + 1);
          onFireflyBloom(e);
        }}
        className="group rounded-lg"
      >
        <div key={domeKey} className={domeKey > 0 && isAnimated ? 'ms-bot-hop' : ''}>
          <svg width="62" height="68" viewBox="0 0 62 68" fill="none" className="w-[42px] h-[48px] sm:w-[62px] sm:h-[68px] overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="31" cy="63" rx="26" ry="4" fill="#000000" opacity={isDark ? '0.36' : '0.16'} />
            {/* Wooden pedestal base */}
            <rect x="6" y="55" width="50" height="7" rx="3" fill="#78350f" stroke="#451a03" strokeWidth="1.1" />
            <rect x="9" y="56.5" width="44" height="2" rx="1" fill="#b45309" opacity="0.55" />
            {/* Lush moss mound + miniature fern + tiny pale flower inside dome */}
            <path d="M12,55 Q31,38 50,55 Z" fill={pal.leafDark} />
            <path d="M18,54 Q31,42 44,54 Z" fill={pal.leafMid} opacity="0.82" />
            <path d="M27,48 Q22,36 20,28" stroke={pal.leafLight} strokeWidth="1.6" strokeLinecap="round" />
            <path d="M35,48 Q40,38 42,32" stroke={pal.leafLight} strokeWidth="1.6" strokeLinecap="round" />
            <circle cx="29" cy="40" r="2.6" fill={pal.fireflyCore} className={isAnimated ? 'ms-bot-sun-breathe' : ''} />
            <circle cx="38" cy="36" r="1.8" fill={pal.accent} />
            {/* Bell-jar glass dome shell */}
            <path
              d="M10,55 L10,32 A21,21 0 0,1 52,32 L52,55 Z"
              fill={isDark ? `${pal.leafLight}14` : 'rgba(255,255,255,0.42)'}
              stroke={isDark ? pal.leafLight : pal.glow}
              strokeOpacity={isDark ? '0.62' : '0.52'}
              strokeWidth="1.35"
            />
            {/* Curved specular glass sheen */}
            <path d="M16,32 A15,15 0 0,1 26,18" stroke="#ffffff" strokeOpacity={isDark ? '0.55' : '0.88'} strokeWidth="2" strokeLinecap="round" />
            {/* Top glass finial knob */}
            <circle cx="31" cy="8.5" r="3.4" fill={isDark ? '#e2e8f0' : '#ffffff'} stroke={isDark ? pal.leafLight : pal.glow} strokeWidth="1.1" />
          </svg>
        </div>
      </div>

      {/* 4. Compact Hummingbird Trigger Button */}
      <div data-hotspot
        onClick={onSummonHummingbird}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(5, 46, 22, 0.78)' : 'rgba(255, 255, 255, 0.90)',
          borderColor: `${pal.mid}88`,
          color: isDark ? pal.core : pal.glow,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z" />
          <path d="M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12" />
        </svg>
      </div>
    </div>
  );
};
