import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Celtic:
 * "Celtic Grove" («Роща Друидов» / «Изумрудное нагорье») — misty highland
 * sanctuary inspired by illuminated manuscripts & ancient stone crosses:
 *  - Rolling emerald highland hills, distant stone round tower, cairn arch &
 *    oak canopy silhouette, soft twilight glow & interactive fairy-ring ripple (z-[1])
 *  - Crisp symmetric Celtic knotwork corner braids + unblurred spinning
 *    Triskelion sun-wheel medallion (z-[19]) — zero hanging clutter
 *  - Handcrafted bottom-right diorama (z-[22]): mossy shamrock lantern,
 *    ancient carved Celtic High Cross with glowing Triquetra gem (mood switcher),
 *    stacked cairn holding a luminous will-o'-the-wisp orb, and compact Owl button
 *  - Dual-canvas live engine: rotating translucent Triquetra knot halo & slow
 *    highland mist bands behind cards (z-[2]), drifting moss spores & gilded
 *    motes, glowing will-o'-the-wisps gliding strictly between sidebar & diorama,
 *    expanding braided pulse ring, and a soaring silver-gold Highland Owl
 *    (Белая сова) with broad feathered wings & starlight wake above cards (z-[21]).
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type CelticMood = 'emerald' | 'gold' | 'mist';

export interface CelticMoodSpec {
  id: CelticMood;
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
  stoneDark: string;
  stoneMid: string;
  stoneLight: string;
  mossDark: string;
  mossLight: string;
  knotDark: string;
  knotLight: string;
  owlWingDark: string;
  owlWingLight: string;
  owlTrim: string;
  sparkColors: string[];
}

export const CELTIC_MOODS: Record<CelticMood, CelticMoodSpec> = {
  emerald: {
    id: 'emerald',
    labelRu: 'Изумруд',
    labelEn: 'Emerald',
    core: '#ecfdf5',
    mid: '#10b981',
    glow: '#065f46',
    accent: '#fbbf24',
    skyTopDark: 'rgba(16, 185, 129, 0.20)',
    skyTopLight: 'rgba(5, 150, 105, 0.09)',
    skyMidDark: 'rgba(251, 191, 36, 0.14)',
    skyMidLight: 'rgba(180, 83, 9, 0.06)',
    mistRgbDark: '52, 211, 153',
    mistRgbLight: '4, 120, 87',
    sparkRgbDark: '167, 243, 208',
    sparkRgbLight: '6, 95, 70',
    stoneDark: '#1f2924',
    stoneMid: '#3d4f46',
    stoneLight: '#6b7f74',
    mossDark: '#15803d',
    mossLight: '#4d7c0f',
    knotDark: '#34d399',
    knotLight: '#047857',
    owlWingDark: '#e2e8f0',
    owlWingLight: '#334155',
    owlTrim: '#fbbf24',
    sparkColors: ['#ecfdf5', '#6ee7b7', '#fde047', '#34d399', '#ffffff'],
  },
  gold: {
    id: 'gold',
    labelRu: 'Золото',
    labelEn: 'Kells Gold',
    core: '#fefce8',
    mid: '#d97706',
    glow: '#78350f',
    accent: '#34d399',
    skyTopDark: 'rgba(217, 119, 6, 0.22)',
    skyTopLight: 'rgba(180, 83, 9, 0.10)',
    skyMidDark: 'rgba(16, 185, 129, 0.12)',
    skyMidLight: 'rgba(4, 120, 87, 0.06)',
    mistRgbDark: '251, 191, 36',
    mistRgbLight: '146, 64, 14',
    sparkRgbDark: '253, 224, 71',
    sparkRgbLight: '146, 64, 14',
    stoneDark: '#272219',
    stoneMid: '#524735',
    stoneLight: '#85755a',
    mossDark: '#65a30d',
    mossLight: '#854d0e',
    knotDark: '#fbbf24',
    knotLight: '#b45309',
    owlWingDark: '#fef3c7',
    owlWingLight: '#78350f',
    owlTrim: '#10b981',
    sparkColors: ['#fefce8', '#fde047', '#f59e0b', '#6ee7b7', '#ffffff'],
  },
  mist: {
    id: 'mist',
    labelRu: 'Туман',
    labelEn: 'Mist',
    core: '#f0f9ff',
    mid: '#38bdf8',
    glow: '#1e3a5f',
    accent: '#c084fc',
    skyTopDark: 'rgba(56, 189, 248, 0.18)',
    skyTopLight: 'rgba(3, 105, 161, 0.09)',
    skyMidDark: 'rgba(192, 132, 252, 0.15)',
    skyMidLight: 'rgba(107, 33, 168, 0.06)',
    mistRgbDark: '125, 211, 252',
    mistRgbLight: '30, 58, 95',
    sparkRgbDark: '186, 230, 253',
    sparkRgbLight: '3, 105, 161',
    stoneDark: '#1c2430',
    stoneMid: '#3b4a5e',
    stoneLight: '#6b7d94',
    mossDark: '#0f766e',
    mossLight: '#334155',
    knotDark: '#7dd3fc',
    knotLight: '#0369a1',
    owlWingDark: '#e0f2fe',
    owlWingLight: '#1e293b',
    owlTrim: '#c084fc',
    sparkColors: ['#f0f9ff', '#7dd3fc', '#d8b4fe', '#6ee7b7', '#ffffff'],
  },
};

export const CELTIC_MOOD_ORDER: CelticMood[] = ['emerald', 'gold', 'mist'];

const MEDALLION_POS_CLASS = 'top-[54px] right-2.5 sm:top-[64px] sm:right-8 w-11 h-11 sm:w-[78px] sm:h-[78px]';

/* Crisp Triskelion triple-spiral sun medallion */
const CelticTriskelionMedallion: React.FC<{
  pal: CelticMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
}> = ({ pal, isDark, isAnimated, safeSpeed }) => {
  const knot = isDark ? pal.knotDark : pal.knotLight;
  const trim = isDark ? pal.accent : pal.glow;
  return (
    <svg viewBox="0 0 100 100" className="w-full h-full overflow-visible" aria-hidden="true">
      <defs>
        <radialGradient id={`ce-med-${pal.id}`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? '0.90' : '0.40'} />
          <stop offset="56%" stopColor={pal.mid} stopOpacity={isDark ? '0.36' : '0.20'} />
          <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="50" cy="50" r="44" fill={`url(#ce-med-${pal.id})`} />
      {/* Interlaced braided outer halo rings */}
      <circle cx="50" cy="50" r="34" fill="none" stroke={knot} strokeOpacity={isDark ? '0.52' : '0.48'} strokeWidth="1.2" strokeDasharray="6 4" />
      <circle cx="50" cy="50" r="28" fill={isDark ? `${pal.stoneDark}cc` : 'rgba(255,255,255,0.78)'} stroke={trim} strokeWidth="1.25" strokeOpacity={isDark ? '0.78' : '0.62'} />
      {/* Dead-center spinning Triskelion triple spiral (view-box origin!) */}
      <g
        className={isAnimated ? 'ms-ce-spin' : ''}
        style={{
          transformBox: 'view-box',
          transformOrigin: '50px 50px',
          animationDuration: isAnimated ? `${(44 / safeSpeed).toFixed(1)}s` : undefined,
        }}
        fill="none"
        stroke={isDark ? pal.knotDark : pal.knotLight}
        strokeWidth="2.2"
        strokeLinecap="round"
      >
        {[0, 120, 240].map((ang) => (
          <path
            key={ang}
            d="M50,50 C50,41 59,36 62,28 C64,23 58,20 55,24 C53,27 56,31 59,29"
            transform={`rotate(${ang} 50 50)`}
          />
        ))}
        {[0, 120, 240].map((ang) => (
          <circle
            key={`d-${ang}`}
            cx="50"
            cy="28"
            r="1.9"
            fill={isDark ? pal.accent : pal.glow}
            stroke="none"
            transform={`rotate(${ang + 60} 50 50)`}
          />
        ))}
      </g>
      <circle cx="50" cy="50" r="3.4" fill={isDark ? pal.core : pal.glow} />
    </svg>
  );
};

/* ───────── 1. Backdrop Layer (z-[1]): Misty Highland Hills, Round Tower & Oak Canopy ───────── */

export const CelticMasterpieceBackdrop: React.FC<{
  mood: CelticMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = CELTIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;
  const ridgePx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Calm misty highland washes */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(62% 48% at 82% 16%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 44% at 18% 24%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(92% 38% at 50% 100%, ${isDark ? 'rgba(10, 24, 20, 0.46)' : 'rgba(220, 252, 231, 0.34)'} 0%, transparent 74%)`,
          ].join(', '),
        }}
      />

      {/* Quiet twilight stars in dark mode */}
      {isDark && (
        <svg viewBox="0 0 1440 300" className="hidden sm:block absolute inset-x-0 top-0 h-[34vh] w-full opacity-55" aria-hidden="true">
          {[
            [180, 48, 1.3], [350, 92, 1.1], [540, 42, 1.4], [710, 76, 1.1],
            [890, 56, 1.3], [1040, 98, 1.2], [1190, 50, 1.3], [1340, 88, 1.0],
            [270, 134, 0.9], [790, 128, 1.0],
          ].map(([cx, cy, r], i) => (
            <circle
              key={i}
              cx={cx}
              cy={cy}
              r={r}
              fill={pal.core}
              opacity={0.42 + (i % 3) * 0.2}
              className={isAnimated && i % 2 === 0 ? 'ms-ambient-twinkle' : ''}
              style={{ animationDelay: `${(-i * 0.6).toFixed(1)}s`, animationDuration: isAnimated ? `${(4.2 / safeSpeed).toFixed(1)}s` : undefined }}
            />
          ))}
        </svg>
      )}

      {/* Wide soft aura behind the unblurred Triskelion medallion */}
      <div
        className={`absolute ${MEDALLION_POS_CLASS} transition-transform duration-500 ease-out`}
        style={{ transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 240 240" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="ce-back-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.26' : '0.16'} />
              <stop offset="55%" stopColor={pal.accent} stopOpacity={isDark ? '0.10' : '0.06'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>
          <circle cx="120" cy="120" r="240" fill="url(#ce-back-aura)" />
        </svg>
      </div>

      {/* Misty Highland hills, distant Irish round tower, cairn arch & ancient oak */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[196px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${ridgePx.toFixed(1)}px, 0, 0)`,
          WebkitMaskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.38) 56%, transparent 100%)',
          maskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.38) 56%, transparent 100%)',
        }}
      >
        <svg viewBox="0 0 1440 200" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Far misty glen */}
          <path
            d="M0,148 Q260,108 560,142 Q860,104 1180,140 Q1320,122 1440,144 L1440,200 L0,200 Z"
            fill={isDark ? pal.stoneDark : pal.stoneLight}
            fillOpacity={isDark ? '0.48' : '0.18'}
          />
          {/* Closer mossy highland bank */}
          <path
            d="M0,170 Q340,152 720,172 T1440,164 L1440,200 L0,200 Z"
            fill={isDark ? pal.mossDark : pal.mossLight}
            fillOpacity={isDark ? '0.26' : '0.16'}
          />
          {/* Distant Irish stone Round Tower silhouette on left ridge */}
          <g transform="translate(168 82)" opacity={isDark ? '0.42' : '0.25'}>
            <path d="M12,72 L15,18 L27,18 L30,72 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            <polygon points="21,2 12,18 30,18" fill={isDark ? pal.stoneDark : pal.stoneMid} />
            <rect x="19" y="28" width="4" height="7" rx="2" fill={pal.accent} opacity="0.85" className={isAnimated ? 'ms-ce-breathe' : ''} />
            <rect x="18" y="48" width="6" height="10" rx="2.5" fill={isDark ? pal.stoneDark : '#1e293b'} opacity="0.8" />
          </g>
          {/* Low stone druid arch / dolmen in center distance */}
          <g transform="translate(690 132)" opacity={isDark ? '0.28' : '0.18'}>
            <rect x="0" y="18" width="12" height="32" rx="2" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            <rect x="46" y="18" width="12" height="32" rx="2" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            <path d="M-8,12 Q29,4 66,12 L64,20 L-6,20 Z" fill={isDark ? pal.stoneLight : pal.stoneDark} />
          </g>
          {/* Ancient oak silhouette on right-center hill */}
          <g transform="translate(950 96)" opacity={isDark ? '0.36' : '0.22'}>
            <path d="M26,64 Q24,46 28,28 M26,42 Q14,34 10,26 M27,40 Q38,32 44,24" stroke={isDark ? pal.stoneMid : pal.stoneDark} strokeWidth="3.6" strokeLinecap="round" fill="none" />
            <ellipse cx="26" cy="22" rx="22" ry="15" fill={isDark ? pal.mossDark : pal.mossLight} fillOpacity="0.65" />
            <ellipse cx="14" cy="26" rx="12" ry="9" fill={isDark ? pal.mossDark : pal.mossLight} fillOpacity="0.55" />
            <ellipse cx="38" cy="26" rx="12" ry="9" fill={isDark ? pal.mossDark : pal.mossLight} fillOpacity="0.55" />
          </g>
          {/* Interactive expanding fairy-ring ripple */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(719 178)">
              <ellipse cx="0" cy="0" rx="36" ry="9" fill="none" stroke={pal.knotDark} strokeWidth="1.8" className={isAnimated ? 'ms-ce-ripple' : ''} />
              <ellipse cx="0" cy="0" rx="20" ry="5" fill="none" stroke={pal.accent} strokeWidth="1.3" className={isAnimated ? 'ms-ce-ripple' : ''} style={{ animationDelay: '0.16s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Clean Symmetric Celtic Knotwork Corner Borders & Triskelion Medallion (z-[19]) ───────── */

const CelticCornerKnot: React.FC<{
  pal: CelticMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const knot = isDark ? pal.knotDark : pal.knotLight;
  const trim = isDark ? pal.accent : pal.glow;
  return (
    <svg
      viewBox="0 0 188 90"
      fill="none"
      className="w-full h-full overflow-visible pointer-events-none"
      aria-hidden="true"
    >
      <g style={{ transform: flipX ? 'scaleX(-1)' : undefined, transformOrigin: '94px 45px' }}>
        {/* Crisp double-braided corner frame */}
        <path d="M10,76 L10,14 C10,11 12,9 15,9 L174,9" stroke={knot} strokeOpacity={isDark ? '0.50' : '0.44'} strokeWidth="1.4" />
        <path d="M17,56 L17,17 L138,17" stroke={trim} strokeOpacity={isDark ? '0.32' : '0.28'} strokeWidth="0.9" />
        {/* Corner interlocking diamond-loop knot */}
        <g transform="translate(22 22)">
          <rect x="-8" y="-8" width="16" height="16" rx="3" stroke={knot} strokeWidth="1.35" strokeOpacity={isDark ? '0.72' : '0.62'} />
          <rect x="-8" y="-8" width="16" height="16" rx="3" transform="rotate(45)" stroke={trim} strokeWidth="1.15" strokeOpacity={isDark ? '0.66' : '0.56'} />
          <circle cx="0" cy="0" r="2.1" fill={pal.core} opacity="0.88" />
        </g>
        {/* Woven Celtic figure-eight wave along top border */}
        <path
          d="M42,21 C50,12 58,12 66,21 C74,30 82,30 90,21 C98,12 106,12 114,21 C122,30 130,30 138,21"
          stroke={knot}
          strokeOpacity={isDark ? '0.52' : '0.45'}
          strokeWidth="1.3"
          strokeLinecap="round"
        />
        <path
          d="M42,21 C50,30 58,30 66,21 C74,12 82,12 90,21 C98,30 106,30 114,21 C122,12 130,12 138,21"
          stroke={trim}
          strokeOpacity={isDark ? '0.38' : '0.32'}
          strokeWidth="1.0"
          strokeLinecap="round"
        />
        {/* Vertical triad dots down edge */}
        {[40, 52, 64].map((y, idx) => (
          <circle key={y} cx="10" cy={y} r={idx === 1 ? 2.2 : 1.5} fill={idx === 1 ? trim : knot} fillOpacity={isDark ? '0.68' : '0.55'} />
        ))}
      </g>
    </svg>
  );
};

export const CelticInteractiveMargins: React.FC<{
  mood: CelticMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSummonWisps: (e: React.MouseEvent<HTMLElement>) => void;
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
  onSummonWisps,
}) => {
  const pal = CELTIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.04) }}
    >
      {/* Crisp unblurred Triskelion medallion in upper-right open corner */}
      <div
        className={`pointer-events-none absolute ${MEDALLION_POS_CLASS} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.90 : 0.84,
        }}
      >
        <CelticTriskelionMedallion pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Left Celtic Knotwork Corner */}
      <div className={`hidden sm:block absolute top-12 ${leftOffset} w-48 h-24 transition-all duration-300`}>
        <CelticCornerKnot pal={pal} isDark={isDark} />
      </div>

      {/* Top-Right Celtic Knotwork Corner */}
      <div className="hidden sm:block absolute top-12 right-0 w-48 h-24">
        <CelticCornerKnot pal={pal} isDark={isDark} flipX />
      </div>

      {/* Hidden center fairy-ring hotspot -> summons rising will-o'-the-wisps + ripple */}
      <div data-hotspot
        onClick={onSummonWisps}
        className="hidden lg:block absolute bottom-[20px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Celtic Diorama (z-[22]): Clover Sprig Lantern, High Cross, Wisp Cairn ───────── */

export const CelticMasterpieceDiorama: React.FC<{
  mood: CelticMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onShakeClover: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonWisps: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonOwl: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onShakeClover, onSummonWisps, onSummonOwl }) => {
  const pal = CELTIC_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [cloverKey, setCloverKey] = useState(0);
  const [cairnKey, setCairnKey] = useState(0);

  return (
    <div className="flex items-end gap-1.5 sm:gap-2 select-none">
      {/* 1. Mossy Shamrock & Tiny Dewdrop Sprig (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setCloverKey((k) => k + 1);
          onShakeClover(e);
        }}
        className="hidden sm:block group rounded-lg mb-0.5"
      >
        <div key={cloverKey} className={cloverKey > 0 && isAnimated ? 'ms-ce-hop' : ''}>
          <svg width="48" height="60" viewBox="0 0 48 60" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="24" cy="56" rx="15" ry="3.2" fill="#000000" opacity={isDark ? '0.40' : '0.18'} />
            {/* Small mossy stone base */}
            <ellipse cx="24" cy="51" rx="12" ry="6" fill={isDark ? pal.stoneMid : pal.stoneLight} stroke={pal.stoneDark} strokeWidth="1" />
            {/* Swaying shamrock stem + 3 heart-like leaves */}
            <g className={isAnimated ? 'ms-ce-sway' : ''} style={{ transformBox: 'view-box', transformOrigin: '24px 46px', animationDuration: isAnimated ? `${(5.8 / safeSpeed).toFixed(1)}s` : undefined }}>
              <path d="M24,47 Q22,36 24,25" stroke="#15803d" strokeWidth="2.1" strokeLinecap="round" />
              <circle cx="24" cy="18" r="5.5" fill="#10b981" stroke="#065f46" strokeWidth="0.9" />
              <circle cx="17" cy="24" r="5.3" fill="#059669" stroke="#065f46" strokeWidth="0.9" />
              <circle cx="31" cy="24" r="5.3" fill="#059669" stroke="#065f46" strokeWidth="0.9" />
              {/* Glowing golden dewdrop center */}
              <circle cx="24" cy="22.5" r="2.3" fill={pal.accent} />
            </g>
            {/* Tiny hanging lantern glass */}
            <circle cx="35" cy="40" r="4" fill={pal.core} opacity="0.9" stroke={pal.accent} strokeWidth="0.9" />
          </svg>
        </div>
      </div>

      {/* 2. Centerpiece Ancient Carved Celtic High Cross with Glowing Triquetra (cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <svg width="98" height="114" viewBox="0 0 98 114" fill="none" className="w-[68px] h-[78px] sm:w-[98px] sm:h-[114px] overflow-visible transition-transform duration-300 group-hover:scale-[1.03]">
          <ellipse cx="49" cy="108" rx="34" ry="5" fill="#000000" opacity={isDark ? '0.42' : '0.18'} />
          {/* Ambient glow behind interlaced cross ring */}
          <g transform="translate(49 42)">
            <circle cx="0" cy="0" r="32" fill={pal.mid} opacity={isDark ? '0.20' : '0.12'} className={isAnimated ? 'ms-ce-breathe' : ''} />
          </g>

          {/* Stepped stone plinth */}
          <path d="M22,106 L28,92 L70,92 L76,106 Z" fill={isDark ? pal.stoneDark : '#374151'} stroke={isDark ? pal.stoneLight : '#64748b'} strokeWidth="1.2" strokeLinejoin="round" />
          {/* Mossy cap on plinth */}
          <path d="M28,92 Q40,89 49,92 Q60,89 70,92" stroke={isDark ? '#22c55e' : '#4d7c0f'} strokeWidth="2.4" strokeLinecap="round" fill="none" opacity="0.82" />

          {/* Interlaced stone halo ring */}
          <circle cx="49" cy="42" r="24" fill="none" stroke={isDark ? pal.stoneMid : '#475569'} strokeWidth="7" />
          <circle cx="49" cy="42" r="24" fill="none" stroke={isDark ? pal.knotDark : pal.knotLight} strokeWidth="1.5" strokeDasharray="5 4" opacity="0.88" />

          {/* Cross shaft & horizontal arms */}
          <path d="M40,94 L41,12 L57,12 L58,94 Z" fill={isDark ? pal.stoneDark : '#334155'} stroke={isDark ? pal.stoneLight : '#64748b'} strokeWidth="1.4" strokeLinejoin="round" />
          <rect x="20" y="34" width="58" height="16" rx="2.5" fill={isDark ? pal.stoneDark : '#334155'} stroke={isDark ? pal.stoneLight : '#64748b'} strokeWidth="1.4" />
          {/* Vertical gold braided inlay line */}
          <path d="M49,58 L49,88" stroke={isDark ? pal.accent : pal.knotLight} strokeWidth="1.6" strokeDasharray="3 4" opacity="0.85" />
          <rect x="44" y="64" width="10" height="10" transform="rotate(45 49 69)" stroke={isDark ? pal.knotDark : pal.knotLight} strokeWidth="1.2" fill="none" opacity="0.82" />

          {/* Glowing Triquetra gem dead-center at (49, 42) — outer translate, inner breathe! */}
          <g transform="translate(49 42)">
            <g className={isAnimated ? 'ms-ce-breathe' : ''} style={{ transformOrigin: 'center', animationDuration: isAnimated ? `${(4.4 / safeSpeed).toFixed(1)}s` : undefined }}>
              <circle cx="0" cy="0" r="10.5" fill={isDark ? pal.glow : '#ffffff'} fillOpacity={isDark ? '0.92' : '0.88'} stroke={pal.accent} strokeWidth="1.6" />
              {/* Crisp simplified Triquetra arcs */}
              <g fill="none" stroke={isDark ? pal.core : pal.knotLight} strokeWidth="1.6" strokeLinecap="round">
                <ellipse cx="0" cy="-3.2" rx="3.2" ry="5.2" />
                <ellipse cx="-2.8" cy="2.0" rx="3.2" ry="5.2" transform="rotate(-120 -2.8 2.0)" />
                <ellipse cx="2.8" cy="2.0" rx="3.2" ry="5.2" transform="rotate(120 2.8 2.0)" />
              </g>
              <circle cx="0" cy="0" r="2.0" fill={pal.accent} />
            </g>
          </g>
        </svg>
      </div>

      {/* 3. Standing Cairn with Floating Will-o'-the-Wisp Orb (launches wisps!) */}
      <div data-hotspot
        onClick={(e) => {
          setCairnKey((k) => k + 1);
          onSummonWisps(e);
        }}
        className="group rounded-lg"
      >
        <div key={cairnKey} className={cairnKey > 0 && isAnimated ? 'ms-ce-hop' : ''}>
          <svg width="56" height="60" viewBox="0 0 56 60" fill="none" className="w-[40px] h-[44px] sm:w-[56px] sm:h-[60px] overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="28" cy="54" rx="20" ry="4.5" fill="#000000" opacity={isDark ? '0.38' : '0.16'} />
            {/* Stacked balanced highland stones */}
            <ellipse cx="28" cy="49" rx="16" ry="5.5" fill={isDark ? pal.stoneDark : '#475569'} stroke={isDark ? pal.stoneLight : '#64748b'} strokeWidth="1" />
            <ellipse cx="28" cy="40" rx="12" ry="4.6" fill={isDark ? pal.stoneMid : '#64748b'} stroke={isDark ? pal.stoneLight : '#94a3b8'} strokeWidth="0.9" />
            <ellipse cx="28" cy="32" rx="8.5" ry="3.8" fill={isDark ? pal.stoneDark : '#475569'} stroke={isDark ? pal.knotDark : pal.knotLight} strokeWidth="0.8" strokeOpacity="0.55" />
            {/* Floating Will-o'-the-Wisp spirit orb above cairn */}
            <g transform="translate(28 18)">
              <g className={isAnimated ? 'ms-ce-breathe' : ''} style={{ transformOrigin: 'center', animationDuration: isAnimated ? `${(2.8 / safeSpeed).toFixed(1)}s` : undefined }}>
                <circle cx="0" cy="0" r="12" fill={pal.mid} opacity={isDark ? '0.30' : '0.20'} />
                <circle cx="0" cy="0" r="6" fill={pal.core} stroke={pal.knotDark} strokeWidth="1.2" />
                <circle cx="0" cy="0" r="2.6" fill={pal.accent} />
              </g>
            </g>
          </svg>
        </div>
      </div>

      {/* 4. Compact Highland Owl Trigger Button */}
      <div data-hotspot
        onClick={onSummonOwl}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(24, 38, 32, 0.84)' : 'rgba(255, 255, 255, 0.90)',
          borderColor: `${pal.knotDark}88`,
          color: isDark ? pal.knotDark : pal.knotLight,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M12 4c-3.5 0-6 2.6-6 6 0 4.2 3 8 6 10 3-2 6-5.8 6-10 0-3.4-2.5-6-6-6z" />
          <circle cx="9.8" cy="9.5" r="1" fill="currentColor" />
          <circle cx="14.2" cy="9.5" r="1" fill="currentColor" />
          <path d="M12 11l-1 1.5h2L12 11z" />
        </svg>
      </div>
    </div>
  );
};
