import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Slavic:
 * "Slavic Solstice" («Купальская ночь» / «Солнцеворот») — poetic folkloric
 * river-meadow sanctuary featuring:
 *  - Warm atmospheric twilight washes, rolling meadow hills, winding Kupala
 *    river band, distant wooden izba silhouette & slender birch (backdrop z-[1])
 *  - Crisp symmetric vyshyvanka/rushnyk geometric corner borders + unblurred
 *    8-ray Kolovrat sun-wheel medallion (z-[19]) — clean, no hanging clutter
 *  - Handcrafted bottom-right diorama (z-[22]): painted clay jug with golden
 *    wheat ears, carved oak shrine holding the glowing fern flower (цвет
 *    папоротника), woven Kupala candle wreath, and compact Firebird button
 *  - Dual-canvas live engine: rotating translucent octagonal Alatyr star & low
 *    river mist behind cards (z-[2]), drifting embroidered diamond sparks &
 *    birch pollen, glowing Kupala candle wreaths gliding along the bottom river
 *    edge, expanding solar pulse ring, and a stylized Firebird (Жар-птица)
 *    soaring with flowing ribbon-tail feathers above cards (z-[21]).
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type SlavicMood = 'crimson' | 'indigo' | 'wheat';

export interface SlavicMoodSpec {
  id: SlavicMood;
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
  sparkRgbDark: string;
  sparkRgbLight: string;
  riverDark: string;
  riverLight: string;
  stitchDark: string;
  stitchLight: string;
  woodDark: string;
  woodMid: string;
  woodLight: string;
  birdBody: string;
  birdTailA: string;
  birdTailB: string;
  sparkColors: string[];
}

export const SLAVIC_MOODS: Record<SlavicMood, SlavicMoodSpec> = {
  crimson: {
    id: 'crimson',
    labelRu: 'Кумач',
    labelEn: 'Crimson',
    core: '#fff7ed',
    mid: '#ef4444',
    glow: '#991b1b',
    accent: '#fbbf24',
    skyTopDark: 'rgba(220, 38, 38, 0.22)',
    skyTopLight: 'rgba(185, 28, 28, 0.10)',
    skyMidDark: 'rgba(245, 158, 11, 0.18)',
    skyMidLight: 'rgba(217, 119, 6, 0.08)',
    mistRgbDark: '220, 38, 38',
    mistRgbLight: '153, 27, 27',
    sparkRgbDark: '251, 191, 36',
    sparkRgbLight: '185, 28, 28',
    riverDark: '#1e1b2e',
    riverLight: '#fecaca',
    stitchDark: '#f87171',
    stitchLight: '#b91c1c',
    woodDark: '#2c1810',
    woodMid: '#5c331e',
    woodLight: '#8c5334',
    birdBody: '#f59e0b',
    birdTailA: '#ef4444',
    birdTailB: '#fde047',
    sparkColors: ['#fff7ed', '#fde047', '#f59e0b', '#f87171', '#ffffff'],
  },
  indigo: {
    id: 'indigo',
    labelRu: 'Купала',
    labelEn: 'Solstice',
    core: '#eef2ff',
    mid: '#6366f1',
    glow: '#312e81',
    accent: '#fde047',
    skyTopDark: 'rgba(99, 102, 241, 0.24)',
    skyTopLight: 'rgba(67, 56, 202, 0.10)',
    skyMidDark: 'rgba(250, 204, 21, 0.14)',
    skyMidLight: 'rgba(202, 138, 4, 0.07)',
    mistRgbDark: '129, 140, 248',
    mistRgbLight: '55, 48, 163',
    sparkRgbDark: '253, 224, 71',
    sparkRgbLight: '67, 56, 202',
    riverDark: '#0f172a',
    riverLight: '#c7d2fe',
    stitchDark: '#a5b4fc',
    stitchLight: '#4338ca',
    woodDark: '#1e1b29',
    woodMid: '#3f3850',
    woodLight: '#6b6282',
    birdBody: '#fbbf24',
    birdTailA: '#818cf8',
    birdTailB: '#fef08a',
    sparkColors: ['#eef2ff', '#fde047', '#a5b4fc', '#67e8f9', '#ffffff'],
  },
  wheat: {
    id: 'wheat',
    labelRu: 'Колос',
    labelEn: 'Harvest',
    core: '#fefce8',
    mid: '#eab308',
    glow: '#a16207',
    accent: '#ea580c',
    skyTopDark: 'rgba(234, 179, 8, 0.22)',
    skyTopLight: 'rgba(161, 98, 7, 0.11)',
    skyMidDark: 'rgba(234, 88, 12, 0.16)',
    skyMidLight: 'rgba(194, 65, 12, 0.07)',
    mistRgbDark: '234, 179, 8',
    mistRgbLight: '146, 64, 14',
    sparkRgbDark: '254, 240, 138',
    sparkRgbLight: '161, 98, 7',
    riverDark: '#1c1917',
    riverLight: '#fef08a',
    stitchDark: '#facc15',
    stitchLight: '#a16207',
    woodDark: '#291d11',
    woodMid: '#5c4124',
    woodLight: '#966b3a',
    birdBody: '#fb923c',
    birdTailA: '#facc15',
    birdTailB: '#dc2626',
    sparkColors: ['#fefce8', '#fde047', '#f59e0b', '#fb923c', '#ffffff'],
  },
};

export const SLAVIC_MOOD_ORDER: SlavicMood[] = ['crimson', 'indigo', 'wheat'];

const MEDALLION_POS_CLASS = 'top-[54px] right-2.5 sm:top-[64px] sm:right-8 w-11 h-11 sm:w-[78px] sm:h-[78px]';

/* 8-ray Kolovrat sun-wheel medallion */
const SlavicKolovratMedallion: React.FC<{
  pal: SlavicMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
}> = ({ pal, isDark, isAnimated, safeSpeed }) => {
  const stroke = isDark ? pal.accent : pal.glow;
  const stitch = isDark ? pal.stitchDark : pal.stitchLight;
  return (
    <svg viewBox="0 0 100 100" className="w-full h-full overflow-visible" aria-hidden="true">
      <defs>
        <radialGradient id={`sl-med-${pal.id}`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? '0.92' : '0.42'} />
          <stop offset="56%" stopColor={pal.accent} stopOpacity={isDark ? '0.40' : '0.24'} />
          <stop offset="100%" stopColor={pal.mid} stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="50" cy="50" r="44" fill={`url(#sl-med-${pal.id})`} />
      {/* Subtle static octagonal embroidered Alatyr rim */}
      <g fill="none" stroke={stitch} strokeOpacity={isDark ? '0.58' : '0.52'} strokeWidth="1.15">
        <rect x="24" y="24" width="52" height="52" rx="2" />
        <rect x="24" y="24" width="52" height="52" rx="2" transform="rotate(45 50 50)" />
      </g>
      <circle cx="50" cy="50" r="24" fill={isDark ? `${pal.woodDark}cc` : 'rgba(255,255,255,0.76)'} stroke={stroke} strokeWidth="1.1" strokeOpacity={isDark ? '0.72' : '0.62'} />
      {/* Gently spinning 8-ray Kolovrat solar emblem */}
      <g
        className={isAnimated ? 'ms-sl-wheel-spin' : ''}
        style={{ transformBox: 'view-box', transformOrigin: '50px 50px', animationDuration: isAnimated ? `${(42 / safeSpeed).toFixed(1)}s` : undefined }}
        stroke={isDark ? pal.accent : pal.stitchLight}
        strokeWidth="2.1"
        strokeLinecap="round"
        strokeLinejoin="round"
        fill="none"
      >
        {[0, 45, 90, 135, 180, 225, 270, 315].map((ang) => (
          <path key={ang} d="M50,50 L50,34 L57,37" transform={`rotate(${ang} 50 50)`} />
        ))}
      </g>
      <circle cx="50" cy="50" r="3.4" fill={isDark ? pal.core : pal.glow} />
    </svg>
  );
};

/* ───────── 1. Backdrop Layer (z-[1]): Folk Twilight Wash, Meadow Hills, Winding River & Village Silhouette ───────── */

export const SlavicMasterpieceBackdrop: React.FC<{
  mood: SlavicMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = SLAVIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;
  const ridgePx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Calm folkloric washes */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(62% 48% at 82% 16%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 44% at 18% 24%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(92% 38% at 50% 100%, ${isDark ? 'rgba(20, 14, 18, 0.44)' : 'rgba(254, 243, 199, 0.40)'} 0%, transparent 74%)`,
          ].join(', '),
        }}
      />

      {/* Soft solstice stars in dark mode */}
      {isDark && (
        <svg viewBox="0 0 1440 300" className="hidden sm:block absolute inset-x-0 top-0 h-[34vh] w-full opacity-55" aria-hidden="true">
          {[
            [170, 52, 1.4], [330, 88, 1.1], [510, 44, 1.5], [680, 74, 1.1],
            [860, 58, 1.4], [1010, 102, 1.2], [1160, 48, 1.3], [1310, 92, 1.1],
            [260, 130, 0.9], [770, 126, 1.0],
          ].map(([cx, cy, r], i) => (
            <circle
              key={i}
              cx={cx}
              cy={cy}
              r={r}
              fill={pal.core}
              opacity={0.42 + (i % 3) * 0.2}
              className={isAnimated && i % 2 === 0 ? 'ms-ambient-twinkle' : ''}
              style={{ animationDelay: `${(-i * 0.7).toFixed(1)}s`, animationDuration: isAnimated ? `${(4.0 / safeSpeed).toFixed(1)}s` : undefined }}
            />
          ))}
        </svg>
      )}

      {/* Wide soft solar halo behind the unblurred Kolovrat medallion */}
      <div
        className={`absolute ${MEDALLION_POS_CLASS} transition-transform duration-500 ease-out`}
        style={{ transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 240 240" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="sl-back-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.accent} stopOpacity={isDark ? '0.28' : '0.18'} />
              <stop offset="55%" stopColor={pal.mid} stopOpacity={isDark ? '0.12' : '0.07'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>
          <circle cx="120" cy="120" r="240" fill="url(#sl-back-aura)" />
        </svg>
      </div>

      {/* Gentle Slavic meadow hills, Kupala river shimmer & distant wooden izba silhouette */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[196px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${ridgePx.toFixed(1)}px, 0, 0)`,
          WebkitMaskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.38) 56%, transparent 100%)',
          maskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.38) 56%, transparent 100%)',
        }}
      >
        <svg viewBox="0 0 1440 200" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Rolling distant hills */}
          <path
            d="M0,156 Q240,120 520,148 Q840,114 1140,144 Q1300,128 1440,146 L1440,200 L0,200 Z"
            fill={isDark ? pal.woodDark : pal.woodLight}
            fillOpacity={isDark ? '0.46' : '0.18'}
          />
          {/* Subtle Kupala river band along bottom horizon */}
          <path
            d="M0,174 Q360,162 720,176 T1440,172 L1440,200 L0,200 Z"
            fill={isDark ? pal.riverDark : pal.riverLight}
            fillOpacity={isDark ? '0.58' : '0.46'}
          />
          {/* Faint moonlight/sunlight shimmer lines across river */}
          <g stroke={pal.core} strokeWidth="1.2" strokeLinecap="round" opacity={isDark ? '0.28' : '0.42'}>
            <line x1="650" y1="181" x2="780" y2="181" />
            <line x1="680" y1="187" x2="752" y2="187" />
          </g>
          {/* Delicate wooden izba silhouette on gentle left hill */}
          <g transform="translate(152 106)" opacity={isDark ? '0.38' : '0.24'}>
            {/* Gabled roof */}
            <path d="M-8,30 L28,4 L64,30 Z" fill={isDark ? pal.woodMid : pal.woodDark} />
            {/* Log cabin body */}
            <rect x="4" y="30" width="48" height="28" fill={isDark ? pal.woodDark : pal.woodMid} />
            {/* Warm tiny glowing carved window */}
            <rect x="20" y="38" width="14" height="12" rx="1.5" fill={pal.accent} opacity={isDark ? '0.88' : '0.68'} className={isAnimated ? 'ms-sl-breathe' : ''} />
            {/* Chimney */}
            <rect x="40" y="8" width="8" height="16" fill={isDark ? pal.woodDark : pal.woodMid} />
          </g>
          {/* Slender birch silhouette on right-center hill */}
          <g transform="translate(940 94)" opacity={isDark ? '0.32' : '0.22'}>
            <line x1="16" y1="62" x2="16" y2="12" stroke={isDark ? '#cbd5e1' : '#475569'} strokeWidth="2.6" strokeLinecap="round" />
            <ellipse cx="16" cy="18" rx="15" ry="20" fill={isDark ? pal.woodMid : '#4d7c0f'} fillOpacity="0.6" />
          </g>
          {/* Interactive expanding water-wreath ripple */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(720 182)">
              <ellipse cx="0" cy="0" rx="34" ry="9" fill="none" stroke={pal.accent} strokeWidth="1.8" className={isAnimated ? 'ms-sl-ripple' : ''} />
              <ellipse cx="0" cy="0" rx="18" ry="5" fill="none" stroke={pal.core} strokeWidth="1.3" className={isAnimated ? 'ms-sl-ripple' : ''} style={{ animationDelay: '0.16s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Clean Symmetric Vyshyvanka/Rushnyk Corner Borders & Kolovrat Medallion (z-[19]) ───────── */

const SlavicCornerRushnyk: React.FC<{
  pal: SlavicMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const stitch = isDark ? pal.stitchDark : pal.stitchLight;
  const gold = isDark ? pal.accent : pal.glow;
  return (
    <svg
      viewBox="0 0 188 90"
      fill="none"
      className="w-full h-full overflow-visible pointer-events-none"
      aria-hidden="true"
    >
      <g style={{ transform: flipX ? 'scaleX(-1)' : undefined, transformOrigin: '94px 45px' }}>
        {/* Crisp woven border lines */}
        <path d="M10,74 L10,12 L176,12" stroke={stitch} strokeOpacity={isDark ? '0.48' : '0.44'} strokeWidth="1.4" />
        <path d="M17,50 L17,19 L126,19" stroke={gold} strokeOpacity={isDark ? '0.32' : '0.28'} strokeWidth="0.9" />
        {/* Traditional geometric cross-stitch diamond frieze along top */}
        {[34, 54, 74, 94, 114].map((x, idx) => (
          <g key={x} transform={`translate(${x} 26)`}>
            <polygon
              points="0,-5 6,0 0,5 -6,0"
              fill={idx % 2 === 0 ? stitch : gold}
              fillOpacity={isDark ? '0.58' : '0.48'}
            />
            <circle cx="0" cy="0" r="1.3" fill={pal.core} opacity="0.85" />
          </g>
        ))}
        {/* Vertical diamond accents descending down edge */}
        {[36, 52].map((y) => (
          <polygon
            key={y}
            points={`17,${y - 4} 22,${y} 17,${y + 4} 12,${y}`}
            fill={stitch}
            fillOpacity={isDark ? '0.50' : '0.42'}
          />
        ))}
      </g>
    </svg>
  );
};

export const SlavicInteractiveMargins: React.FC<{
  mood: SlavicMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSummonWreath: (e: React.MouseEvent<HTMLElement>) => void;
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
  onSummonWreath,
}) => {
  const pal = SLAVIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.04) }}
    >
      {/* Crisp unblurred Kolovrat sun-wheel medallion in upper-right open corner */}
      <div
        className={`pointer-events-none absolute ${MEDALLION_POS_CLASS} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.90 : 0.84,
        }}
      >
        <SlavicKolovratMedallion pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Left Vyshyvanka Corner Frame */}
      <div className={`hidden sm:block absolute top-12 ${leftOffset} w-48 h-24 transition-all duration-300`}>
        <SlavicCornerRushnyk pal={pal} isDark={isDark} />
      </div>

      {/* Top-Right Vyshyvanka Corner Frame */}
      <div className="hidden sm:block absolute top-12 right-0 w-48 h-24">
        <SlavicCornerRushnyk pal={pal} isDark={isDark} flipX />
      </div>

      {/* Hidden center river hotspot -> launches glowing Kupala wreath + ripple */}
      <div data-hotspot
        onClick={onSummonWreath}
        className="hidden lg:block absolute bottom-[20px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Slavic Diorama (z-[22]): Clay Jug & Wheat, Fern-Flower Shrine, Candle Wreath ───────── */

export const SlavicMasterpieceDiorama: React.FC<{
  mood: SlavicMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onShakeWheat: (e: React.MouseEvent<HTMLElement>) => void;
  onLaunchWreath: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonFirebird: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onShakeWheat, onLaunchWreath, onSummonFirebird }) => {
  const pal = SLAVIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [jugKey, setJugKey] = useState(0);
  const [wreathKey, setWreathKey] = useState(0);

  return (
    <div className="flex items-end gap-1.5 sm:gap-2 select-none">
      {/* 1. Painted Clay Jug (крынка) with Golden Wheat Ears (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setJugKey((k) => k + 1);
          onShakeWheat(e);
        }}
        className="hidden sm:block group rounded-lg mb-0.5"
      >
        <div key={jugKey} className={jugKey > 0 && isAnimated ? 'ms-sl-hop' : ''}>
          <svg width="50" height="62" viewBox="0 0 50 62" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="25" cy="58" rx="15" ry="3.2" fill="#000000" opacity={isDark ? '0.40' : '0.18'} />
            {/* Swaying golden wheat stalks */}
            <g className={isAnimated ? 'ms-sl-sway' : ''} style={{ transformOrigin: '25px 30px', animationDuration: isAnimated ? `${(5.6 / safeSpeed).toFixed(1)}s` : undefined }}>
              <path d="M23,31 Q17,18 11,6" stroke="#eab308" strokeWidth="1.5" strokeLinecap="round" />
              <ellipse cx="14" cy="12" rx="2.6" ry="5.5" transform="rotate(-28 14 12)" fill="#facc15" />
              <ellipse cx="11" cy="7" rx="2.2" ry="4.5" transform="rotate(-32 11 7)" fill="#fef08a" />
              <path d="M27,31 Q33,17 39,5" stroke="#ca8a04" strokeWidth="1.5" strokeLinecap="round" />
              <ellipse cx="36" cy="12" rx="2.6" ry="5.5" transform="rotate(28 36 12)" fill="#facc15" />
              <ellipse cx="39" cy="6.5" rx="2.2" ry="4.5" transform="rotate(32 39 6.5)" fill="#fef08a" />
              <path d="M25,31 Q25,16 25,3" stroke="#eab308" strokeWidth="1.6" strokeLinecap="round" />
              <ellipse cx="25" cy="8" rx="2.8" ry="6" fill="#fde047" />
            </g>
            {/* Rounded earthenware jug (крынка) */}
            <path d="M18,28 L32,28 C34,34 39,38 38,48 C37,54 32,58 25,58 C18,58 13,54 12,48 C11,38 16,34 18,28 Z" fill="#b45309" stroke="#78350f" strokeWidth="1.2" strokeLinejoin="round" />
            <ellipse cx="25" cy="28" rx="8" ry="2.4" fill="#d97706" stroke="#78350f" strokeWidth="1" />
            {/* Painted folk band */}
            <path d="M13,44 Q25,48 37,44" stroke={pal.core} strokeWidth="1.4" opacity="0.82" />
            <polygon points="25,42 29,46 25,50 21,46" fill={pal.stitchDark} opacity="0.88" />
          </svg>
        </div>
      </div>

      {/* 2. Centerpiece Carved Oak Shrine with Glowing Fern Flower (cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <svg width="98" height="114" viewBox="0 0 98 114" fill="none" className="w-[68px] h-[78px] sm:w-[98px] sm:h-[114px] overflow-visible transition-transform duration-300 group-hover:scale-[1.03]">
          <ellipse cx="49" cy="108" rx="35" ry="5" fill="#000000" opacity={isDark ? '0.42' : '0.18'} />
          {/* Ambient warm aura behind fern flower */}
          <circle cx="49" cy="52" r="34" fill={pal.accent} opacity={isDark ? '0.18' : '0.10'} className={isAnimated ? 'ms-sl-breathe' : ''} />

          {/* Carved wooden arched shrine frame */}
          <path d="M18,105 L18,40 L49,12 L80,40 L80,105 Z" fill={isDark ? pal.woodDark : '#451a03'} fillOpacity={isDark ? '0.92' : '0.88'} stroke={isDark ? pal.woodLight : '#78350f'} strokeWidth="1.6" strokeLinejoin="round" />
          {/* Embroidered carved gable eaves */}
          <path d="M11,44 L49,9 L87,44" stroke={isDark ? pal.accent : '#d97706'} strokeWidth="3.2" strokeLinecap="round" strokeLinejoin="round" fill="none" />
          <circle cx="49" cy="9" r="3.8" fill={pal.accent} />

          {/* Inner rushnyk base band */}
          <rect x="22" y="84" width="54" height="18" rx="2" fill={isDark ? pal.glow : '#991b1b'} fillOpacity="0.82" />
          {[32, 49, 66].map((x) => (
            <polygon key={x} points={`${x},88 ${x + 6},93 ${x},98 ${x - 6},93`} fill={pal.core} opacity="0.88" />
          ))}

          {/* Arching carved emerald fern fronds framing flower */}
          <g stroke="#22c55e" strokeWidth="2.1" strokeLinecap="round" fill="none" opacity={isDark ? '0.9' : '0.95'}>
            <path d="M49,78 Q32,68 28,46" />
            <path d="M49,78 Q66,68 70,46" />
            <path d="M35,66 L27,62 M31,56 L24,52 M63,66 L71,62 M67,56 L74,52" />
          </g>

          {/* Blooming Glowing Fern Flower (8-petal Alatyr blossom) */}
          <g transform="translate(49 52)">
            <g
              className={isAnimated ? 'ms-sl-breathe' : ''}
              style={{ transformOrigin: 'center', animationDuration: isAnimated ? `${(4.4 / safeSpeed).toFixed(1)}s` : undefined }}
            >
              {[0, 45, 90, 135, 180, 225, 270, 315].map((ang, i) => (
                <path
                  key={ang}
                  d="M0,0 Q-5,-12 0,-21 Q5,-12 0,0 Z"
                  fill={i % 2 === 0 ? pal.accent : pal.mid}
                  fillOpacity="0.95"
                  transform={`rotate(${ang})`}
                />
              ))}
              <circle cx="0" cy="0" r="6" fill={pal.core} />
              <circle cx="0" cy="0" r="2.8" fill={pal.mid} />
            </g>
          </g>
        </svg>
      </div>

      {/* 3. Kupala Floral Wreath with Flickering Candle (launches glowing river wreaths!) */}
      <div data-hotspot
        onClick={(e) => {
          setWreathKey((k) => k + 1);
          onLaunchWreath(e);
        }}
        className="group rounded-lg"
      >
        <div key={wreathKey} className={wreathKey > 0 && isAnimated ? 'ms-sl-hop' : ''}>
          <svg width="58" height="60" viewBox="0 0 58 60" fill="none" className="w-[40px] h-[44px] sm:w-[58px] sm:h-[60px] overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="29" cy="54" rx="23" ry="5" fill="#000000" opacity={isDark ? '0.38' : '0.16'} />
            {/* Woven green floral wreath ring */}
            <ellipse cx="29" cy="46" rx="20" ry="8" fill="none" stroke="#15803d" strokeWidth="6" />
            <ellipse cx="29" cy="46" rx="20" ry="8" fill="none" stroke="#4ade80" strokeWidth="1.6" strokeDasharray="4 4" />
            {/* Tiny folk blossoms around wreath */}
            {[[12, 45, '#ef4444'], [20, 52, '#facc15'], [38, 52, '#fb7185'], [46, 45, '#facc15'], [29, 39, '#fff7ed']].map(([cx, cy, c], i) => (
              <circle key={i} cx={cx as number} cy={cy as number} r="3" fill={c as string} />
            ))}
            {/* Beeswax candle + flickering flame */}
            <rect x="25.5" y="25" width="7" height="19" rx="1.8" fill="#fef3c7" stroke="#d97706" strokeWidth="0.9" />
            <circle cx="29" cy="18" r="10" fill={pal.accent} opacity={isDark ? '0.28' : '0.18'} className={isAnimated ? 'ms-sl-breathe' : ''} />
            <g className={isAnimated ? 'ms-sl-flame' : ''} style={{ transformOrigin: '29px 25px' }}>
              <path d="M29,8 C33,14 34,20 29,25 C24,20 25,14 29,8 Z" fill="#f97316" />
              <path d="M29,13 C31.5,17 32,21 29,24 C26,21 26.5,17 29,13 Z" fill="#fef9c3" />
            </g>
          </svg>
        </div>
      </div>

      {/* 4. Compact Firebird Trigger Button */}
      <div data-hotspot
        onClick={onSummonFirebird}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(44, 24, 16, 0.84)' : 'rgba(255, 255, 255, 0.90)',
          borderColor: `${pal.accent}88`,
          color: isDark ? pal.accent : pal.glow,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M12 2L14.8 9.2L22 12L14.8 14.8L12 22L9.2 14.8L2 12L9.2 9.2Z" />
        </svg>
      </div>
    </div>
  );
};
