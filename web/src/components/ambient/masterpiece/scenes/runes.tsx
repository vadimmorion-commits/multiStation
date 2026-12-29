import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Runes:
 * "Elder Futhark Sanctuary" («Каменный круг» / «Древние руны») — serene Nordic
 * standing-stone sanctuary featuring:
 *  - Atmospheric twilight washes, faint northern stars & carved standing-stone
 *    ridge with distant trilithon arch horizon (backdrop z-[1])
 *  - Clean carved Elder Futhark corner stone brackets + crisp unblurred rune
 *    compass medallion (z-[19]) — zero hanging garlands or clutter
 *  - Handcrafted bottom-right diorama (z-[22]): basalt brazier tripod with warm
 *    flickering flame, weathered standing runestone monolith with glowing carved
 *    sigil, mossy stacked rune waystone, and compact raven summon button
 *  - Dual-canvas live engine: rotating translucent runic ring geometry + low
 *    stone mist behind cards (z-[2]), rising glowing Elder Futhark glyphs, ember
 *    motes, expanding runic pulse ring, and a pair of Nordic ravens (Huginn &
 *    Muninn) gliding across the sky above cards (z-[21]).
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type RuneMood = 'amber' | 'frost' | 'crimson';

export interface RuneMoodSpec {
  id: RuneMood;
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
  runeRgbDark: string;
  runeRgbLight: string;
  stoneDark: string;
  stoneMid: string;
  stoneLight: string;
  flameA: string;
  flameB: string;
  sparkColors: string[];
}

export const RUNE_MOODS: Record<RuneMood, RuneMoodSpec> = {
  amber: {
    id: 'amber',
    labelRu: 'Янтарь',
    labelEn: 'Amber',
    core: '#fef3c7',
    mid: '#f59e0b',
    glow: '#b45309',
    accent: '#fde68a',
    skyTopDark: 'rgba(245, 158, 11, 0.22)',
    skyTopLight: 'rgba(180, 83, 9, 0.11)',
    skyMidDark: 'rgba(120, 53, 15, 0.18)',
    skyMidLight: 'rgba(146, 64, 14, 0.08)',
    mistRgbDark: '217, 119, 6',
    mistRgbLight: '120, 53, 15',
    runeRgbDark: '253, 224, 71',
    runeRgbLight: '146, 64, 14',
    stoneDark: '#1c1917',
    stoneMid: '#44403c',
    stoneLight: '#78716c',
    flameA: '#fde68a',
    flameB: '#ea580c',
    sparkColors: ['#fef3c7', '#fde047', '#f59e0b', '#fb923c', '#ffffff'],
  },
  frost: {
    id: 'frost',
    labelRu: 'Иней',
    labelEn: 'Frost',
    core: '#e0f2fe',
    mid: '#38bdf8',
    glow: '#0369a1',
    accent: '#7dd3fc',
    skyTopDark: 'rgba(56, 189, 248, 0.22)',
    skyTopLight: 'rgba(3, 105, 161, 0.11)',
    skyMidDark: 'rgba(30, 58, 138, 0.20)',
    skyMidLight: 'rgba(14, 116, 144, 0.07)',
    mistRgbDark: '56, 189, 248',
    mistRgbLight: '12, 74, 110',
    runeRgbDark: '125, 211, 252',
    runeRgbLight: '3, 105, 161',
    stoneDark: '#0f172a',
    stoneMid: '#334155',
    stoneLight: '#64748b',
    flameA: '#e0f2fe',
    flameB: '#0284c7',
    sparkColors: ['#e0f2fe', '#7dd3fc', '#38bdf8', '#a5f3fc', '#ffffff'],
  },
  crimson: {
    id: 'crimson',
    labelRu: 'Уголь',
    labelEn: 'Ember',
    core: '#ffe4e6',
    mid: '#fb7185',
    glow: '#9f1239',
    accent: '#fda4af',
    skyTopDark: 'rgba(244, 63, 94, 0.22)',
    skyTopLight: 'rgba(159, 18, 57, 0.10)',
    skyMidDark: 'rgba(124, 45, 18, 0.20)',
    skyMidLight: 'rgba(154, 52, 18, 0.07)',
    mistRgbDark: '244, 63, 94',
    mistRgbLight: '136, 19, 55',
    runeRgbDark: '253, 164, 175',
    runeRgbLight: '159, 18, 57',
    stoneDark: '#1f1618',
    stoneMid: '#45373a',
    stoneLight: '#756367',
    flameA: '#ffe4e6',
    flameB: '#e11d48',
    sparkColors: ['#ffe4e6', '#fda4af', '#fb7185', '#fb923c', '#ffffff'],
  },
};

export const RUNE_MOOD_ORDER: RuneMood[] = ['amber', 'frost', 'crimson'];

export const ELDER_FUTHARK = [
  'ᚠ', 'ᚢ', 'ᚦ', 'ᚨ', 'ᚱ', 'ᚲ', 'ᚷ', 'ᚹ',
  'ᚺ', 'ᚾ', 'ᛁ', 'ᛃ', 'ᛇ', 'ᛈ', 'ᛉ', 'ᛊ',
  'ᛏ', 'ᛒ', 'ᛖ', 'ᛗ', 'ᛚ', 'ᛜ', 'ᛞ', 'ᛟ',
];

const MEDALLION_POS_CLASS = 'top-[54px] right-2.5 sm:top-[64px] sm:right-8 w-11 h-11 sm:w-[78px] sm:h-[78px]';

const RuneCompassMedallion: React.FC<{
  pal: RuneMoodSpec;
  isDark: boolean;
  isAnimated: boolean;
  safeSpeed: number;
}> = ({ pal, isDark, isAnimated, safeSpeed }) => {
  const stroke = isDark ? pal.accent : pal.glow;
  return (
    <svg viewBox="0 0 100 100" className="w-full h-full overflow-visible" aria-hidden="true">
      <defs>
        <radialGradient id={`rn-med-${pal.id}`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? '0.92' : '0.45'} />
          <stop offset="56%" stopColor={pal.mid} stopOpacity={isDark ? '0.42' : '0.24'} />
          <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="50" cy="50" r="44" fill={`url(#rn-med-${pal.id})`} />
      {/* Slowly rotating outer engraved rune ring */}
      <g
        className={isAnimated ? 'ms-rn-ring-spin' : ''}
        style={{ transformOrigin: '50px 50px', animationDuration: isAnimated ? `${(48 / safeSpeed).toFixed(1)}s` : undefined }}
      >
        <circle cx="50" cy="50" r="34" fill="none" stroke={stroke} strokeOpacity={isDark ? '0.62' : '0.52'} strokeWidth="1.2" strokeDasharray="3 4" />
        {[0, 45, 90, 135, 180, 225, 270, 315].map((ang) => (
          <line
            key={ang}
            x1="50"
            y1="14"
            x2="50"
            y2="21"
            stroke={stroke}
            strokeWidth="1.4"
            strokeLinecap="round"
            strokeOpacity={isDark ? '0.78' : '0.62'}
            transform={`rotate(${ang} 50 50)`}
          />
        ))}
      </g>
      {/* Inner steady carved slate circle */}
      <circle cx="50" cy="50" r="24" fill={isDark ? `${pal.stoneDark}cc` : 'rgba(255,255,255,0.72)'} stroke={stroke} strokeWidth="1.15" strokeOpacity={isDark ? '0.7' : '0.6'} />
      {/* Crisp center Algiz / Othala bind-rune sigil */}
      <g stroke={isDark ? pal.core : pal.glow} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" fill="none" className={isAnimated ? 'ms-rn-glyph-breathe' : ''} style={{ animationDuration: isAnimated ? `${(5.4 / safeSpeed).toFixed(1)}s` : undefined }}>
        <line x1="50" y1="35" x2="50" y2="65" />
        <path d="M40,42 L50,51 L60,42" />
        <path d="M44,61 L50,55 L56,61" />
      </g>
    </svg>
  );
};

/* ───────── 1. Backdrop Layer (z-[1]): Twilight Stone Wash, Northern Stars & Standing-Stone Ridge Horizon ───────── */

export const RunesMasterpieceBackdrop: React.FC<{
  mood: RuneMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = RUNE_MOODS[mood];
  const isDark = themeMode === 'dark';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;
  const ridgePx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const etchCol = isDark ? pal.accent : pal.glow;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Calm Nordic twilight washes */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(62% 48% at 82% 16%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 44% at 18% 24%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(92% 38% at 50% 100%, ${isDark ? 'rgba(15, 14, 18, 0.48)' : 'rgba(226, 232, 240, 0.46)'} 0%, transparent 74%)`,
          ].join(', '),
        }}
      />

      {/* Subtle northern stars in dark mode */}
      {isDark && (
        <svg viewBox="0 0 1440 320" className="hidden sm:block absolute inset-x-0 top-0 h-[36vh] w-full opacity-55" aria-hidden="true">
          {[
            [180, 48, 1.4], [320, 92, 1.1], [485, 42, 1.6], [640, 78, 1.0],
            [820, 56, 1.5], [960, 108, 1.2], [1120, 44, 1.3], [1290, 96, 1.1],
            [260, 134, 0.9], [730, 128, 1.1], [1040, 152, 0.9], [560, 118, 1.0],
          ].map(([cx, cy, r], i) => (
            <circle
              key={i}
              cx={cx}
              cy={cy}
              r={r}
              fill={pal.core}
              opacity={0.45 + (i % 3) * 0.2}
              className={isAnimated && i % 2 === 0 ? 'ms-ambient-twinkle' : ''}
              style={{ animationDelay: `${(-i * 0.7).toFixed(1)}s`, animationDuration: isAnimated ? `${(3.8 / safeSpeed).toFixed(1)}s` : undefined }}
            />
          ))}
        </svg>
      )}

      {/* Wide soft aura centered behind the unblurred rune compass medallion */}
      <div
        className={`absolute ${MEDALLION_POS_CLASS} transition-transform duration-500 ease-out`}
        style={{ transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 240 240" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="rn-back-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.mid} stopOpacity={isDark ? '0.28' : '0.16'} />
              <stop offset="55%" stopColor={pal.glow} stopOpacity={isDark ? '0.12' : '0.07'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
          </defs>
          <circle cx="120" cy="120" r="240" fill="url(#rn-back-aura)" />
        </svg>
      </div>

      {/* Standing-stone ridge & distant trilithon circle horizon */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[196px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${ridgePx.toFixed(1)}px, 0, 0)`,
          WebkitMaskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.36) 56%, transparent 100%)',
          maskImage: 'linear-gradient(0deg, rgba(0,0,0,0.94) 0%, rgba(0,0,0,0.36) 56%, transparent 100%)',
        }}
      >
        <svg viewBox="0 0 1440 200" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Layered distant basalt ridges */}
          <path
            d="M0,162 L180,136 L340,152 L540,126 L740,148 L950,122 L1170,144 L1320,132 L1440,150 L1440,200 L0,200 Z"
            fill={isDark ? pal.stoneDark : pal.stoneLight}
            fillOpacity={isDark ? '0.46' : '0.18'}
          />
          {/* Subtle carved standing-stone circle & central trilithon arch */}
          <g transform="translate(560 72)" opacity={isDark ? '0.32' : '0.24'}>
            {/* Outer ground stone circle ellipse */}
            <ellipse cx="160" cy="108" rx="220" ry="22" fill="none" stroke={etchCol} strokeWidth="1.2" strokeDasharray="8 6" />
            {/* Left menhir */}
            <path d="M52,112 L58,52 L72,44 L80,58 L78,112 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            {/* Central trilithon arch */}
            <path d="M118,112 L124,42 L142,42 L142,112 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            <path d="M178,112 L178,42 L196,42 L202,112 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            <path d="M114,44 L206,44 L200,26 L120,26 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
            {/* Faint carved keystone sigil glow */}
            <line x1="160" y1="29" x2="160" y2="41" stroke={pal.core} strokeWidth="1.5" opacity="0.85" />
            {/* Right leaning menhir */}
            <path d="M242,112 L248,58 L264,48 L274,64 L268,112 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} />
          </g>
          {/* Low left menhir silhouette */}
          <path d="M92,190 L102,126 L118,114 L132,128 L138,190 Z" fill={isDark ? pal.stoneMid : pal.stoneDark} opacity={isDark ? '0.32' : '0.20'} />
          {/* Interactive expanding runic resonance ripple on hotspot click */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(720 172)">
              <ellipse cx="0" cy="0" rx="34" ry="10" fill="none" stroke={pal.core} strokeWidth="1.8" className={isAnimated ? 'ms-rn-ripple' : ''} />
              <ellipse cx="0" cy="0" rx="18" ry="5" fill="none" stroke={pal.mid} strokeWidth="1.3" className={isAnimated ? 'ms-rn-ripple' : ''} style={{ animationDelay: '0.16s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Carved Corner Rune Brackets & Crisp Medallion (z-[19]) ───────── */

const RuneCornerBracket: React.FC<{
  pal: RuneMoodSpec;
  isDark: boolean;
  glyph: string;
  flipX?: boolean;
}> = ({ pal, isDark, glyph, flipX = false }) => {
  const stroke = isDark ? pal.accent : pal.glow;
  return (
    <svg
      viewBox="0 0 180 96"
      fill="none"
      className="w-full h-full overflow-visible pointer-events-none"
      aria-hidden="true"
    >
      <g style={{ transform: flipX ? 'scaleX(-1)' : undefined, transformOrigin: '90px 48px' }}>
        {/* Crisp angular Nordic stone-carved frame line */}
        <path
          d="M10,82 L10,16 L24,10 L166,10"
          stroke={stroke}
          strokeOpacity={isDark ? '0.46' : '0.40'}
          strokeWidth="1.4"
        />
        <path
          d="M18,54 L18,22 L28,17 L116,17"
          stroke={stroke}
          strokeOpacity={isDark ? '0.24' : '0.22'}
          strokeWidth="0.9"
        />
        {/* Corner carved diamond knot */}
        <polygon
          points="16,16 21,11 26,16 21,21"
          fill={isDark ? pal.mid : pal.glow}
          fillOpacity={isDark ? '0.68' : '0.52'}
        />
      </g>
      <text
        x={flipX ? 142 : 38}
        y="34"
        textAnchor={flipX ? 'end' : 'start'}
        fill={stroke}
        fillOpacity={isDark ? '0.62' : '0.56'}
        fontSize="12"
        fontFamily="ui-serif, Georgia, serif"
        letterSpacing="4"
      >
        {glyph}
      </text>
    </svg>
  );
};

export const RunesInteractiveMargins: React.FC<{
  mood: RuneMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSummonRavens: (e: React.MouseEvent<HTMLElement>) => void;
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
  onSummonRavens,
}) => {
  const pal = RUNE_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const haloPx = parallax.x * -10;
  const haloPy = parallax.y * -6;

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.04) }}
    >
      {/* Crisp unblurred Elder Futhark compass medallion in open upper-right corner */}
      <div
        className={`pointer-events-none absolute ${MEDALLION_POS_CLASS} transition-all duration-500 ease-out`}
        style={{
          transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.90 : 0.84,
        }}
      >
        <RuneCompassMedallion pal={pal} isDark={isDark} isAnimated={isAnimated} safeSpeed={safeSpeed} />
      </div>

      {/* Top-Left Carved Corner Bracket (hidden on narrow phones) */}
      <div className={`hidden sm:block absolute top-12 ${leftOffset} w-44 h-24 transition-all duration-300`}>
        <RuneCornerBracket pal={pal} isDark={isDark} glyph="ᚠ ᚢ ᚦ" />
      </div>

      {/* Top-Right Carved Corner Bracket */}
      <div className="hidden sm:block absolute top-12 right-0 w-44 h-24">
        <RuneCornerBracket pal={pal} isDark={isDark} glyph="ᚨ ᚱ ᚲ" flipX />
      </div>

      {/* Hidden stone circle hotspot -> summons Nordic ravens & runic ripple */}
      <div data-hotspot
        onClick={onSummonRavens}
        className="hidden lg:block absolute bottom-[22px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Runic Sanctuary Diorama (z-[22]): Brazier, Standing Runestone, Waystone ───────── */

export const RunesMasterpieceDiorama: React.FC<{
  mood: RuneMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onStokeBrazier: (e: React.MouseEvent<HTMLElement>) => void;
  onCastRunes: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonRavens: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onStokeBrazier, onCastRunes, onSummonRavens }) => {
  const pal = RUNE_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [brazierKey, setBrazierKey] = useState(0);
  const [waystoneKey, setWaystoneKey] = useState(0);

  return (
    <div className="flex items-end gap-1.5 sm:gap-2 select-none">
      {/* 1. Carved Basalt Brazier Tripod (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setBrazierKey((k) => k + 1);
          onStokeBrazier(e);
        }}
        className="hidden sm:block group rounded-lg mb-0.5"
      >
        <div key={brazierKey} className={brazierKey > 0 && isAnimated ? 'ms-rn-hop' : ''}>
          <svg width="52" height="58" viewBox="0 0 52 58" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="26" cy="54" rx="16" ry="3.4" fill="#000000" opacity={isDark ? '0.40' : '0.18'} />
            {/* Forged iron tripod legs */}
            <path d="M16,36 L11,53 M36,36 L41,53 M26,38 L26,54" stroke={isDark ? '#78716c' : '#44403c'} strokeWidth="2.6" strokeLinecap="round" />
            {/* Soft warm halo behind brazier fire */}
            <circle cx="26" cy="21" r="14" fill={pal.mid} opacity={isDark ? '0.26' : '0.16'} className={isAnimated ? 'ms-rn-glyph-breathe' : ''} />
            {/* Flickering carved flame */}
            <g className={isAnimated ? 'ms-rn-flame' : ''} style={{ transformOrigin: '26px 29px' }}>
              <path d="M26,8 C32,16 35,23 30,29 L22,29 C17,23 20,16 26,8 Z" fill={pal.flameB} />
              <path d="M26,14 C29.5,19 31,24 28,28 L24,28 C21,24 22.5,19 26,14 Z" fill={pal.flameA} />
            </g>
            {/* Dark stone bowl */}
            <path d="M11,29 L41,29 L36,39 L16,39 Z" fill={pal.stoneMid} stroke={pal.stoneDark} strokeWidth="1.2" strokeLinejoin="round" />
            <rect x="9.5" y="27" width="33" height="4" rx="2" fill={pal.stoneLight} stroke={pal.stoneDark} strokeWidth="1" />
            {/* Tiny etched glow seam */}
            <line x1="17" y1="34" x2="35" y2="34" stroke={pal.accent} strokeWidth="1.1" opacity="0.72" />
          </svg>
        </div>
      </div>

      {/* 2. Centerpiece Standing Runestone / Menhir (cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <svg width="96" height="114" viewBox="0 0 96 114" fill="none" className="w-[66px] h-[78px] sm:w-[96px] sm:h-[114px] overflow-visible transition-transform duration-300 group-hover:scale-[1.03]">
          <ellipse cx="48" cy="108" rx="34" ry="5" fill="#000000" opacity={isDark ? '0.45' : '0.20'} />
          {/* Ambient glow behind engraved monolith */}
          <ellipse cx="48" cy="56" rx="32" ry="44" fill={pal.mid} opacity={isDark ? '0.16' : '0.08'} className={isAnimated ? 'ms-rn-glyph-breathe' : ''} />

          {/* Weathered carved basalt standing stone */}
          <path
            d="M24,106 L22,42 L34,12 L48,6 L64,14 L74,40 L72,106 Z"
            fill={isDark ? pal.stoneMid : '#475569'}
            stroke={isDark ? pal.stoneDark : '#1e293b'}
            strokeWidth="1.5"
            strokeLinejoin="round"
          />
          {/* Subtle sunlit chiseled bevel along right ridge */}
          <path
            d="M48,7 L63,15 L73,40 L71,105 L63,105 L64,42 L56,19 Z"
            fill={isDark ? pal.stoneLight : '#64748b'}
            fillOpacity={isDark ? '0.36' : '0.38'}
          />
          {/* Ground moss tufts */}
          <ellipse cx="30" cy="105" rx="9" ry="3.4" fill="#3f6212" opacity="0.82" />
          <ellipse cx="66" cy="105" rx="8" ry="3" fill="#365314" opacity="0.78" />

          {/* Glowing carved Nordic knot border & central Algiz/Othala sigil */}
          <g
            className={isAnimated ? 'ms-rn-glyph-breathe' : ''}
            style={{ animationDuration: isAnimated ? `${(4.8 / safeSpeed).toFixed(1)}s` : undefined }}
          >
            <path
              d="M32,96 L31,44 L40,21 L48,17 L56,21 L65,44 L64,96"
              stroke={pal.mid}
              strokeWidth="1.15"
              strokeOpacity="0.65"
              strokeDasharray="4 3"
              fill="none"
            />
            {/* Engraved glow halo stroke */}
            <g stroke={pal.mid} strokeWidth="5.2" strokeLinecap="round" strokeLinejoin="round" opacity={isDark ? '0.36' : '0.24'}>
              <line x1="48" y1="30" x2="48" y2="86" />
              <path d="M36,42 L48,54 L60,42" />
              <path d="M38,76 L48,66 L58,76" />
            </g>
            {/* Crisp hot engraved core stroke */}
            <g stroke={pal.core} strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round">
              <line x1="48" y1="30" x2="48" y2="86" />
              <path d="M36,42 L48,54 L60,42" />
              <path d="M38,76 L48,66 L58,76" />
            </g>
            {/* Small carved dot accents */}
            <circle cx="48" cy="24" r="1.8" fill={pal.accent} />
            <circle cx="48" cy="92" r="1.8" fill={pal.accent} />
          </g>
        </svg>
      </div>

      {/* 3. Stacked Runic Waystone (click casts floating Elder Futhark glyphs!) */}
      <div data-hotspot
        onClick={(e) => {
          setWaystoneKey((k) => k + 1);
          onCastRunes(e);
        }}
        className="group rounded-lg"
      >
        <div key={waystoneKey} className={waystoneKey > 0 && isAnimated ? 'ms-rn-hop' : ''}>
          <svg width="56" height="62" viewBox="0 0 56 62" fill="none" className="w-[40px] h-[46px] sm:w-[56px] sm:h-[62px] overflow-visible transition-transform duration-300 group-hover:scale-105">
            <ellipse cx="28" cy="57" rx="22" ry="4" fill="#000000" opacity={isDark ? '0.42' : '0.18'} />
            {/* Base broad stone */}
            <path d="M8,56 L10,38 L22,34 L46,37 L48,56 Z" fill={isDark ? pal.stoneMid : '#475569'} stroke={isDark ? pal.stoneDark : '#1e293b'} strokeWidth="1.2" strokeLinejoin="round" />
            {/* Etched Fehu rune on base stone */}
            <path d="M25,51 L25,40 M25,43 L32,40 M25,47 L31,44.5" stroke={pal.core} strokeWidth="1.6" strokeLinecap="round" className={isAnimated ? 'ms-rn-glyph-breathe' : ''} />
            {/* Balanced upper cairn stone */}
            <path d="M16,35 L19,17 L30,13 L40,18 L41,35 Z" fill={isDark ? pal.stoneLight : '#64748b'} stroke={isDark ? pal.stoneDark : '#1e293b'} strokeWidth="1.1" strokeLinejoin="round" />
            {/* Etched Sowilo/diamond rune on top stone */}
            <polygon points="28.5,19 32.5,24.5 28.5,30 24.5,24.5" fill="none" stroke={pal.core} strokeWidth="1.4" />
            {/* Small flat cap pebble */}
            <ellipse cx="29" cy="11" rx="7" ry="3.2" fill={isDark ? pal.stoneMid : '#475569'} stroke={isDark ? pal.stoneDark : '#1e293b'} strokeWidth="1" />
          </svg>
        </div>
      </div>

      {/* 4. Compact Raven Trigger Button */}
      <div data-hotspot
        onClick={onSummonRavens}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(28, 25, 23, 0.84)' : 'rgba(255, 255, 255, 0.90)',
          borderColor: `${pal.mid}88`,
          color: isDark ? pal.core : pal.glow,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M12 3v18" />
          <path d="M5 10l7 5 7-5" />
          <path d="M7 18l5-4 5 4" />
        </svg>
      </div>
    </div>
  );
};
