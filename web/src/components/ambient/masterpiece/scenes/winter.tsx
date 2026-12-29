import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Winter:
 * "Frost Cathedral" («Ледяное царство») — serene Nordic winter landscape with a luminous
 * parhelion (sun-dog) halo, frost constellations, crystalline frozen mirror lake, silver birch
 * grove, hanging window-rime fern swags with glass icicles, glowing ice lantern crystals,
 * floating filigree snowflake medallion, and a rosy-breasted bullfinch (снегирь).
 *
 * Distinct from New Year (`christmas`): no Santa sleigh, tree, or holiday baubles — pure winter poetry.
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type WinterMood = 'glacial' | 'alpenglow' | 'polar';

export interface WinterMoodSpec {
  id: WinterMood;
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
  lakeTopDark: string;
  lakeTopLight: string;
  mistRgbDark: string;
  mistRgbLight: string;
  snowTintDark: string;
  snowTintLight: string;
  flurryColors: string[];
  birdBreast: string;
}

export const WINTER_MOODS: Record<WinterMood, WinterMoodSpec> = {
  glacial: {
    id: 'glacial',
    labelRu: 'Лёд',
    labelEn: 'Glacial',
    core: '#f0f9ff',
    mid: '#7dd3fc',
    glow: '#0ea5e9',
    accent: '#bae6fd',
    skyTopDark: 'rgba(14, 165, 233, 0.28)',
    skyTopLight: 'rgba(2, 132, 199, 0.14)',
    skyMidDark: 'rgba(125, 211, 252, 0.18)',
    skyMidLight: 'rgba(56, 189, 248, 0.11)',
    lakeTopDark: '#0c4a6e',
    lakeTopLight: '#bae6fd',
    mistRgbDark: '125, 211, 252',
    mistRgbLight: '14, 116, 144',
    snowTintDark: '224, 242, 254',
    snowTintLight: '30, 86, 128',
    flurryColors: ['#f0f9ff', '#bae6fd', '#7dd3fc', '#38bdf8', '#ffffff'],
    birdBreast: '#f43f5e',
  },
  alpenglow: {
    id: 'alpenglow',
    labelRu: 'Рассвет',
    labelEn: 'Alpenglow',
    core: '#fff1f2',
    mid: '#fda4af',
    glow: '#f472b6',
    accent: '#c4b5fd',
    skyTopDark: 'rgba(244, 114, 182, 0.26)',
    skyTopLight: 'rgba(219, 39, 119, 0.13)',
    skyMidDark: 'rgba(167, 139, 250, 0.22)',
    skyMidLight: 'rgba(124, 58, 237, 0.11)',
    lakeTopDark: '#4c1d95',
    lakeTopLight: '#fbcfe8',
    mistRgbDark: '249, 168, 212',
    mistRgbLight: '157, 23, 77',
    snowTintDark: '255, 236, 242',
    snowTintLight: '131, 68, 108',
    flurryColors: ['#fff1f2', '#fbcfe8', '#ddd6fe', '#fda4af', '#fef3c7'],
    birdBreast: '#fb7185',
  },
  polar: {
    id: 'polar',
    labelRu: 'Полюс',
    labelEn: 'Polar',
    core: '#f5f3ff',
    mid: '#a5b4fc',
    glow: '#6366f1',
    accent: '#67e8f9',
    skyTopDark: 'rgba(99, 102, 241, 0.30)',
    skyTopLight: 'rgba(79, 70, 229, 0.14)',
    skyMidDark: 'rgba(103, 232, 249, 0.20)',
    skyMidLight: 'rgba(8, 145, 178, 0.10)',
    lakeTopDark: '#1e1b4b',
    lakeTopLight: '#c7d2fe',
    mistRgbDark: '165, 180, 252',
    mistRgbLight: '55, 48, 163',
    snowTintDark: '234, 236, 255',
    snowTintLight: '55, 65, 128',
    flurryColors: ['#f5f3ff', '#c7d2fe', '#67e8f9', '#a5b4fc', '#e0f2fe'],
    birdBreast: '#fb923c',
  },
};

export const WINTER_MOOD_ORDER: WinterMood[] = ['glacial', 'alpenglow', 'polar'];

/* ───────── 1. Parhelion Frost Halo, Starfield, Mirror Lake & Silver Birch Grove ───────── */

export const WinterMasterpieceBackdrop: React.FC<{
  mood: WinterMood;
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
  const pal = WINTER_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftPad = !hasSidebar ? '0px' : sidebarCollapsed ? '4.25rem' : '15.5rem';

  const haloPx = isAnimated ? parallax.x * -11 : 0;
  const haloPy = isAnimated ? parallax.y * -7 : 0;
  const ridgePx = isAnimated ? parallax.x * 7 : 0;
  const mistPx = isAnimated ? parallax.x * -16 : 0;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none" aria-hidden="true">
      {/* Crisp Nordic atmospheric sky wash */}
      <div
        className="absolute inset-0 transition-colors duration-700"
        style={{
          background: isDark
            ? `radial-gradient(64% 52% at 76% 16%, ${pal.skyTopDark} 0%, transparent 66%), radial-gradient(56% 44% at 20% 22%, ${pal.skyMidDark} 0%, transparent 68%), radial-gradient(88% 30% at 50% 100%, rgba(${pal.mistRgbDark}, 0.14) 0%, transparent 72%)`
            : `radial-gradient(64% 52% at 76% 16%, ${pal.skyTopLight} 0%, transparent 66%), radial-gradient(56% 44% at 20% 22%, ${pal.skyMidLight} 0%, transparent 68%), radial-gradient(88% 28% at 50% 100%, rgba(${pal.mistRgbLight}, 0.10) 0%, transparent 72%)`,
        }}
      />

      {/* Delicate Frost Constellations */}
      <svg
        viewBox="0 0 1440 360"
        preserveAspectRatio="xMidYMin slice"
        className="absolute top-0 inset-x-0 w-full h-[46vh]"
        style={{
          opacity: isDark ? 0.8 : 0.28,
          transform: `translate3d(${(haloPx * 0.4).toFixed(1)}px, ${(haloPy * 0.4).toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        <g stroke={pal.core} strokeWidth="0.6" strokeOpacity="0.22" fill="none">
          <path d="M168,84 L234,50 L298,92 L364,60" />
          <path d="M540,64 L608,42 L674,88 L738,54" />
          <path d="M890,80 L962,48 L1026,96" />
        </g>
        {[
          [88, 56, 1.3], [168, 84, 1.8], [234, 50, 1.5], [298, 92, 1.2], [364, 60, 1.7],
          [442, 118, 1.1], [540, 64, 1.9], [608, 42, 1.4], [674, 88, 1.6], [738, 54, 1.2],
          [822, 128, 1.0], [890, 80, 1.8], [962, 48, 1.5], [1026, 96, 1.2], [1110, 144, 1.1],
          [1352, 92, 1.4], [1396, 142, 1.0], [312, 168, 1.1], [634, 154, 1.0],
        ].map(([cx, cy, r], i) => (
          <g key={i}>
            {r >= 1.7 && (
              <path
                d={`M${cx - 5.5},${cy} L${cx + 5.5},${cy} M${cx},${cy - 5.5} L${cx},${cy + 5.5}`}
                stroke={pal.core}
                strokeWidth="0.65"
                strokeOpacity="0.6"
                className={isAnimated ? 'ms-ambient-twinkle' : ''}
                style={isAnimated ? { animationDelay: `${((i * 0.41) % 3.0) / safeSpeed}s`, animationDuration: `${(3.2 / safeSpeed).toFixed(2)}s` } : undefined}
              />
            )}
            <circle
              cx={cx}
              cy={cy}
              r={r}
              fill={i % 3 === 0 ? pal.mid : pal.core}
              className={isAnimated ? 'ms-ambient-twinkle' : ''}
              style={isAnimated ? { animationDelay: `${((i * 0.29) % 2.8) / safeSpeed}s`, animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          </g>
        ))}
      </svg>

      {/* Luminous Winter Sun-Dog / Parhelion Ice Halo (upper-right sky) */}
      <div
        className="absolute top-12 sm:top-14 right-6 sm:right-12 lg:right-20 w-[190px] h-[190px] sm:w-[250px] sm:h-[250px] lg:w-[290px] lg:h-[290px]"
        style={{
          transform: `translate3d(${haloPx.toFixed(1)}px, ${haloPy.toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        <svg viewBox="0 0 300 300" className="w-full h-full overflow-visible">
          <defs>
            <radialGradient id="wt-halo-core" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.85 : 0.72} />
              <stop offset="28%" stopColor={pal.mid} stopOpacity={isDark ? 0.36 : 0.22} />
              <stop offset="68%" stopColor={pal.glow} stopOpacity={isDark ? 0.12 : 0.08} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <radialGradient id="wt-sundog" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor="#ffffff" stopOpacity={isDark ? 0.9 : 0.7} />
              <stop offset="45%" stopColor={pal.mid} stopOpacity={isDark ? 0.45 : 0.25} />
              <stop offset="100%" stopColor={pal.mid} stopOpacity="0" />
            </radialGradient>
          </defs>

          {/* Soft breathing frost aura */}
          <circle
            cx="150"
            cy="150"
            r="138"
            fill="url(#wt-halo-core)"
            className={isAnimated ? 'ms-wt-halo-breathe' : ''}
            style={isAnimated ? { animationDuration: `${(6.4 / safeSpeed).toFixed(2)}s` } : undefined}
          />

          {/* 22° ice-crystal halo ring & sun-dog flares */}
          <g
            className={isAnimated ? 'ms-ambient-sun-spin' : ''}
            style={isAnimated ? { animationDuration: `${(110 / safeSpeed).toFixed(2)}s` } : undefined}
          >
            <circle cx="150" cy="150" r="88" fill="none" stroke={pal.core} strokeOpacity={isDark ? 0.28 : 0.4} strokeWidth="1" strokeDasharray="4 8" />
            <circle cx="150" cy="150" r="102" fill="none" stroke={pal.mid} strokeOpacity={isDark ? 0.2 : 0.3} strokeWidth="0.65" />
            {[0, 60, 120, 180, 240, 300].map((deg) => (
              <path
                key={deg}
                d="M150,42 L152.5,48 L150,54 L147.5,48 Z"
                fill={pal.core}
                fillOpacity="0.65"
                transform={`rotate(${deg} 150 150)`}
              />
            ))}
          </g>

          {/* Parhelion horizontal light pillar & side sun dogs */}
          <rect x="44" y="148.5" width="212" height="3" rx="1.5" fill={pal.core} fillOpacity={isDark ? 0.22 : 0.28} />
          <circle cx="62" cy="150" r="18" fill="url(#wt-sundog)" />
          <circle cx="238" cy="150" r="18" fill="url(#wt-sundog)" />

          {/* Crisp luminous pale winter disc */}
          <circle cx="150" cy="150" r="34" fill={pal.core} fillOpacity={isDark ? 0.88 : 0.82} />
          <circle cx="150" cy="150" r="24" fill="#ffffff" fillOpacity={isDark ? 0.65 : 0.72} />
        </svg>

        {/* Soft icy drift haze across lower halo */}
        <svg
          viewBox="0 0 360 80"
          className={`absolute -left-10 bottom-8 w-[128%] h-auto ${isAnimated ? 'ms-wt-veil-drift' : ''}`}
          style={{
            transform: `translate3d(${mistPx.toFixed(1)}px, 0, 0)`,
            animationDuration: isAnimated ? `${(24 / safeSpeed).toFixed(2)}s` : undefined,
          }}
        >
          <path
            d="M0,56 C62,34 118,52 178,36 C236,22 296,48 360,34 L360,80 L0,80 Z"
            fill={pal.core}
            fillOpacity={isDark ? 0.1 : 0.18}
          />
        </svg>
      </div>

      {/* Bottom Nordic Winter Horizon: Frosted Peaks, Frozen Mirror Lake & Silver Birch Grove */}
      <div
        className="hidden sm:block absolute bottom-0 right-0 h-[190px] sm:h-[225px] lg:h-[252px]"
        style={{
          left: leftPad,
          transform: `translate3d(${ridgePx.toFixed(1)}px, 0, 0)`,
          transition: 'transform 320ms ease-out, left 260ms ease',
        }}
      >
        <svg viewBox="0 0 1440 250" preserveAspectRatio="xMidYMax slice" className="w-full h-full">
          <defs>
            <linearGradient id="wt-peak-far" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#334155' : '#94a3b8'} stopOpacity={isDark ? 0.56 : 0.34} />
              <stop offset="100%" stopColor={isDark ? '#0f172a' : '#cbd5e1'} stopOpacity={isDark ? 0.92 : 0.56} />
            </linearGradient>
            <linearGradient id="wt-lake-grad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={pal.lakeTopDark} stopOpacity={isDark ? 0.72 : 0.22} />
              <stop offset="45%" stopColor={pal.lakeTopLight} stopOpacity={isDark ? 0.18 : 0.42} />
              <stop offset="100%" stopColor={isDark ? '#082f49' : '#94a3b8'} stopOpacity={isDark ? 0.88 : 0.38} />
            </linearGradient>
            <linearGradient id="wt-bank-snow" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.28 : 0.82} />
              <stop offset="100%" stopColor={isDark ? '#0f172a' : '#cbd5e1'} stopOpacity={isDark ? 0.96 : 0.68} />
            </linearGradient>
          </defs>

          {/* Far crystalline mountain silhouettes with bright sunlit facets */}
          <path d="M0,186 L138,88 L268,158 L412,98 L586,174 L768,108 L930,162 L1118,82 L1292,154 L1440,112 L1440,250 L0,250 Z" fill="url(#wt-peak-far)" />
          {/* Lit left alpine ridge facets */}
          <path d="M138,88 L108,148 L142,138 L138,88 Z" fill={pal.core} fillOpacity={isDark ? 0.24 : 0.62} />
          <path d="M412,98 L374,152 L416,140 L412,98 Z" fill={pal.core} fillOpacity={isDark ? 0.2 : 0.56} />
          <path d="M768,108 L734,156 L772,146 L768,108 Z" fill={pal.core} fillOpacity={isDark ? 0.22 : 0.58} />
          <path d="M1118,82 L1076,144 L1120,134 L1118,82 Z" fill={pal.core} fillOpacity={isDark ? 0.26 : 0.64} />

          {/* Frozen Glassy Mirror Lake across the valley center */}
          <ellipse cx="720" cy="216" rx="460" ry="38" fill="url(#wt-lake-grad)" />
          {/* Subtle shimmering ice reflection lines */}
          {[
            { x1: 520, x2: 670, y: 204, d: 0 },
            { x1: 630, x2: 810, y: 214, d: 0.9 },
            { x1: 710, x2: 910, y: 224, d: 1.7 },
          ].map((l, idx) => (
            <line
              key={idx}
              x1={l.x1}
              y1={l.y}
              x2={l.x2}
              y2={l.y}
              stroke={pal.core}
              strokeWidth="1.2"
              strokeLinecap="round"
              strokeOpacity={isDark ? 0.34 : 0.62}
              className={isAnimated ? 'ms-ambient-shimmer' : ''}
              style={isAnimated ? { animationDelay: `${l.d / safeSpeed}s`, animationDuration: `${(4.2 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          ))}

          {/* Expanding frost ripple on the lake when clicked */}
          {rippleKey > 0 && isAnimated && (
            <ellipse
              key={rippleKey}
              cx="720"
              cy="214"
              rx="28"
              ry="7"
              fill="none"
              stroke={pal.core}
              strokeWidth="1.8"
              className="ms-wt-lake-ripple"
            />
          )}

          {/* Left Snow-Laden Silver Birch Grove (signature distinct silhouette!) */}
          <g transform="translate(30 46)">
            {[
              { x: 24, w: 6, h: 170, lean: -4 },
              { x: 64, w: 8, h: 192, lean: 5 },
              { x: 108, w: 5.5, h: 158, lean: -3 },
              { x: 146, w: 6.5, h: 176, lean: 6 },
            ].map((b, i) => (
              <g key={i} transform={`translate(${b.x} ${204 - b.h})`}>
                {/* White/pale bark trunk */}
                <path
                  d={`M0,${b.h} Q${b.lean * 0.5},${b.h * 0.5} ${b.lean},0`}
                  stroke={isDark ? '#cbd5e1' : '#f8fafc'}
                  strokeOpacity={isDark ? 0.68 : 0.92}
                  strokeWidth={b.w}
                  strokeLinecap="round"
                  fill="none"
                />
                {/* Crisp birch bark charcoal notches */}
                {[0.25, 0.45, 0.66, 0.82].map((t, j) => (
                  <line
                    key={j}
                    x1={b.lean * (1 - t) - b.w * 0.35}
                    y1={b.h * t}
                    x2={b.lean * (1 - t) + b.w * 0.25}
                    y2={b.h * t + 1.5}
                    stroke={isDark ? '#1e293b' : '#475569'}
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeOpacity="0.65"
                  />
                ))}
                {/* Delicate frosted drooping winter twigs */}
                <path
                  d={`M${b.lean},16 Q${b.lean - 24},38 ${b.lean - 32},64 M${b.lean + 1},28 Q${b.lean + 26},46 ${b.lean + 30},76`}
                  stroke={pal.core}
                  strokeOpacity={isDark ? 0.38 : 0.62}
                  strokeWidth="1.2"
                  strokeLinecap="round"
                  fill="none"
                />
              </g>
            ))}
          </g>

          {/* Right-center frosted crystalline ice arch/boulder outcrop (clear of bottom-right diorama) */}
          <g transform="translate(820 156)" fillOpacity={isDark ? 0.42 : 0.65}>
            <polygon points="0,58 18,12 34,58" fill={pal.mid} stroke={pal.core} strokeWidth="0.9" strokeOpacity="0.55" />
            <polygon points="24,58 44,2 62,58" fill={pal.core} stroke={pal.mid} strokeWidth="0.9" strokeOpacity="0.6" />
            <polygon points="52,58 68,24 84,58" fill={pal.accent} stroke={pal.core} strokeWidth="0.8" strokeOpacity="0.5" />
          </g>

          {/* Foreground sculpted snow banks framing the lake */}
          <path
            d="M0,206 C160,180 340,218 520,224 C320,242 150,244 0,250 Z"
            fill="url(#wt-bank-snow)"
          />
          <path
            d="M900,226 C1090,218 1260,182 1440,198 L1440,250 L900,250 Z"
            fill="url(#wt-bank-snow)"
          />
          {/* Crisp crystalline snow rim highlights */}
          <path d="M0,206 C160,180 340,218 520,224" fill="none" stroke={pal.core} strokeOpacity={isDark ? 0.42 : 0.8} strokeWidth="1.8" />
          <path d="M900,226 C1090,218 1260,182 1440,198" fill="none" stroke={pal.core} strokeOpacity={isDark ? 0.42 : 0.8} strokeWidth="1.8" />
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Corner Frosted Fern Filigree & Interactive Hanging Glass Icicles ───────── */

const FrostedRimeCorner: React.FC<{
  pal: WinterMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const strokeMain = isDark ? pal.core : '#475569';
  const strokeAccent = isDark ? pal.mid : '#0284c7';
  return (
    <svg
      viewBox="0 0 220 170"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Window-rime frost fern fronds curling from corner */}
      <g strokeLinecap="round" strokeLinejoin="round">
        <path d="M0,6 C58,12 126,18 206,8" stroke={strokeMain} strokeOpacity={isDark ? 0.52 : 0.44} strokeWidth="1.6" />
        <path d="M4,0 C12,48 16,96 8,154" stroke={strokeMain} strokeOpacity={isDark ? 0.48 : 0.4} strokeWidth="1.5" />
        {/* Delicate curling rime fronds */}
        <path d="M8,10 Q48,22 72,54 Q52,42 36,46 Q56,64 62,88" stroke={strokeAccent} strokeOpacity={isDark ? 0.58 : 0.46} strokeWidth="1.15" />
        <path d="M52,12 Q94,20 132,48 Q108,34 90,34" stroke={strokeMain} strokeOpacity={isDark ? 0.46 : 0.36} strokeWidth="1.0" />
        <path d="M12,42 Q32,74 28,118 Q20,96 14,94" stroke={strokeAccent} strokeOpacity={isDark ? 0.48 : 0.38} strokeWidth="1.05" />
        <path d="M114,10 Q152,22 184,38" stroke={strokeMain} strokeOpacity={isDark ? 0.36 : 0.28} strokeWidth="0.9" />
      </g>
      {/* Tiny frost diamond nodes */}
      {[[38, 28], [72, 54], [108, 24], [148, 22], [28, 76]].map(([cx, cy], i) => (
        <path
          key={i}
          d={`M${cx},${cy - 4} L${cx + 3},${cy} L${cx},${cy + 4} L${cx - 3},${cy} Z`}
          fill={pal.core}
          fillOpacity={isDark ? 0.72 : 0.58}
        />
      ))}
    </svg>
  );
};

export const WinterInteractiveMargins: React.FC<{
  mood: WinterMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onIcicleChime: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onSummonOwl: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  hasSidebar,
  sidebarCollapsed,
  lang,
  onIcicleChime,
  onSummonOwl,
}) => {
  const pal = WINTER_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [shimmerKeys, setShimmerKeys] = useState<[number, number, number]>([0, 0, 0]);
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  const triggerIcicle = (idx: 0 | 1 | 2, e: React.MouseEvent<HTMLElement>, color: string) => {
    setShimmerKeys((prev) => {
      const next = [...prev] as [number, number, number];
      next[idx] = prev[idx] + 1;
      return next;
    });
    onIcicleChime(e, color);
  };

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.06) }}
    >
      {/* Top-Left Frosted Rime Corner + Interactive Glass Icicles */}
      <div className={`absolute top-12 ${leftOffset} w-40 h-32 sm:w-52 sm:h-40 transition-all duration-300`}>
        <FrostedRimeCorner pal={pal} isDark={isDark} />

        {/* Left main crystal icicle */}
        <div data-hotspot
          onClick={(e) => triggerIcicle(0, e, pal.mid)}
          className="absolute left-[54px] sm:left-[70px] top-[12px] rounded-b-full"
        >
          <div
            key={shimmerKeys[0]}
            className={shimmerKeys[0] > 0 && isAnimated ? 'ms-wt-icicle-shimmer' : ''}
            style={{ transformOrigin: 'top center' }}
          >
            <svg width="18" height="62" viewBox="0 0 18 62" fill="none" className="overflow-visible">
              <defs>
                <linearGradient id="wt-ice-l1" x1="0" y1="0" x2="1" y2="1">
                  <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.92 : 0.88} />
                  <stop offset="55%" stopColor={pal.mid} stopOpacity={isDark ? 0.62 : 0.56} />
                  <stop offset="100%" stopColor={pal.glow} stopOpacity={isDark ? 0.3 : 0.25} />
                </linearGradient>
              </defs>
              <polygon points="3,0 15,0 10.5,42 9,60 7,38" fill="url(#wt-ice-l1)" stroke={pal.core} strokeOpacity="0.65" strokeWidth="0.7" />
              <line x1="7" y1="2" x2="8.5" y2="48" stroke="#ffffff" strokeOpacity="0.65" strokeWidth="1" />
              <circle cx="9" cy="60" r="2.2" fill={pal.core} fillOpacity="0.75" className={isAnimated ? 'ms-ambient-twinkle' : ''} style={isAnimated ? { animationDuration: `${(2.6 / safeSpeed).toFixed(2)}s` } : undefined} />
            </svg>
          </div>
        </div>

        {/* Left secondary slender icicle */}
        <div data-hotspot
          onClick={(e) => triggerIcicle(1, e, pal.core)}
          className="hidden sm:block absolute left-[118px] top-[14px] rounded-b-full"
        >
          <div
            key={shimmerKeys[1]}
            className={shimmerKeys[1] > 0 && isAnimated ? 'ms-wt-icicle-shimmer' : ''}
            style={{ transformOrigin: 'top center' }}
          >
            <svg width="14" height="46" viewBox="0 0 14 46" fill="none" className="overflow-visible">
              <polygon points="2,0 12,0 7.6,34 7,45 6,30" fill={pal.mid} fillOpacity={isDark ? 0.56 : 0.48} stroke={pal.core} strokeOpacity="0.65" strokeWidth="0.6" />
              <line x1="5.5" y1="2" x2="6.8" y2="36" stroke="#ffffff" strokeOpacity="0.65" strokeWidth="0.8" />
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Frosted Rime Corner + Hanging Icicle */}
      <div className="absolute top-12 right-0 w-36 h-32 sm:w-48 sm:h-36">
        <FrostedRimeCorner pal={pal} isDark={isDark} flipX />
        <div data-hotspot
          onClick={(e) => triggerIcicle(2, e, pal.accent)}
          className="hidden sm:block absolute right-[72px] top-[12px] rounded-b-full"
        >
          <div
            key={shimmerKeys[2]}
            className={shimmerKeys[2] > 0 && isAnimated ? 'ms-wt-icicle-shimmer' : ''}
            style={{ transformOrigin: 'top center' }}
          >
            <svg width="16" height="54" viewBox="0 0 16 54" fill="none" className="overflow-visible">
              <polygon points="2.5,0 13.5,0 9,38 8,52 6.5,35" fill={pal.accent} fillOpacity={isDark ? 0.62 : 0.52} stroke={pal.core} strokeOpacity="0.7" strokeWidth="0.65" />
              <line x1="6" y1="2" x2="7.5" y2="40" stroke="#ffffff" strokeOpacity="0.7" strokeWidth="0.9" />
              <circle cx="8" cy="52" r="2" fill={pal.core} fillOpacity="0.78" className={isAnimated ? 'ms-ambient-twinkle' : ''} style={isAnimated ? { animationDelay: '-1s', animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined} />
            </svg>
          </div>
        </div>
      </div>

      {/* Clickable Frozen Lake Hotspot to summon Snowy Owl & water ripple */}
      <div data-hotspot
        onClick={onSummonOwl}
        className="hidden lg:block absolute bottom-[18px] left-[48%] w-40 h-14 rounded-full"
        style={{ background: 'transparent' }}
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Hero Diorama: Ice Crystals, Snowflake Medallion & Bullfinch ───────── */

export const WinterMasterpieceDiorama: React.FC<{
  mood: WinterMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onPulseCrystals: (e: React.MouseEvent<HTMLElement>) => void;
  onFlurry: (e: React.MouseEvent<HTMLElement>) => void;
  onSummonOwl: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  lang,
  onCycleMood,
  onPulseCrystals,
  onFlurry,
  onSummonOwl,
}) => {
  const pal = WINTER_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [spinStep, setSpinStep] = useState(0);
  const [crystalPulse, setCrystalPulse] = useState(0);
  const [birdHop, setBirdHop] = useState(0);

  const handleSnowflakeClick = (e: React.MouseEvent<HTMLElement>) => {
    setSpinStep((s) => s + 1);
    onCycleMood(e);
  };

  const handleCrystalClick = (e: React.MouseEvent<HTMLElement>) => {
    setCrystalPulse((p) => p + 1);
    onPulseCrystals(e);
  };

  const handleBirdClick = (e: React.MouseEvent<HTMLElement>) => {
    setBirdHop((h) => h + 1);
    onFlurry(e);
  };

  return (
    <div className="relative flex items-end pointer-events-none select-none">
      {/* Ground frost-blue ambient reflection */}
      <div
        className="absolute -bottom-2 -right-2 w-48 sm:w-64 h-12 rounded-full pointer-events-none transition-colors duration-500"
        style={{
          background: `radial-gradient(ellipse at center, ${pal.glow}${isDark ? '44' : '26'} 0%, transparent 74%)`,
        }}
      />

      {/* Glowing Ice Crystal Cluster (left companion on sm+) */}
      <div data-hotspot
        onClick={handleCrystalClick}
        className="hidden sm:block relative -mr-2 mb-0.5 rounded-xl transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <div key={crystalPulse} className={crystalPulse > 0 && isAnimated ? 'ms-wt-crystal-pulse' : ''}>
          <svg width="52" height="58" viewBox="0 0 56 62" fill="none" className="overflow-visible">
            <defs>
              <linearGradient id="wt-cryst-grad" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0%" stopColor={pal.core} stopOpacity="0.95" />
                <stop offset="55%" stopColor={pal.mid} stopOpacity="0.72" />
                <stop offset="100%" stopColor={pal.glow} stopOpacity="0.48" />
              </linearGradient>
            </defs>
            <ellipse cx="28" cy="52" rx="22" ry="7" fill={pal.glow} fillOpacity={isDark ? 0.25 : 0.16} />
            <polygon points="8,54 15,24 23,54" fill="url(#wt-cryst-grad)" stroke={pal.core} strokeWidth="0.8" strokeOpacity="0.75" />
            <polygon points="20,54 28,8 37,54" fill="url(#wt-cryst-grad)" stroke="#ffffff" strokeWidth="0.9" strokeOpacity="0.82" />
            <polygon points="34,54 42,26 49,54" fill={pal.accent} fillOpacity="0.76" stroke={pal.core} strokeWidth="0.75" />
            {/* Facet glints */}
            <line x1="28" y1="10" x2="26" y2="52" stroke="#ffffff" strokeOpacity="0.65" strokeWidth="1" />
            <line x1="15" y1="26" x2="14" y2="52" stroke="#ffffff" strokeOpacity="0.5" strokeWidth="0.8" />
          </svg>
        </div>
      </div>

      {/* Centerpiece: Floating Sculpted Filigree Snowflake Medallion */}
      <div data-hotspot
        onClick={handleSnowflakeClick}
        className="relative rounded-full transition-transform active:scale-95 hover:scale-[1.05]"
      >
        <div
          className={isAnimated ? 'ms-wt-float' : ''}
          style={isAnimated ? { animationDuration: `${(5.4 / safeSpeed).toFixed(2)}s` } : undefined}
        >
          <svg
            width="104"
            height="104"
            viewBox="0 0 120 120"
            fill="none"
            className="w-[66px] sm:w-[104px] h-auto overflow-visible"
            style={{
              transform: `rotate(${spinStep * 60}deg)`,
              transition: 'transform 680ms cubic-bezier(0.22, 1, 0.36, 1)',
            }}
          >
            <defs>
              <radialGradient id="wt-flake-halo" cx="50%" cy="50%" r="50%">
                <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.42 : 0.34} />
                <stop offset="60%" stopColor={pal.mid} stopOpacity={isDark ? 0.16 : 0.12} />
                <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
              </radialGradient>
            </defs>

            <circle cx="60" cy="60" r="56" fill="url(#wt-flake-halo)" />
            {/* Six sculpted crystalline arms */}
            {[0, 60, 120, 180, 240, 300].map((deg) => (
              <g key={deg} transform={`rotate(${deg} 60 60)`}>
                <line x1="60" y1="60" x2="60" y2="12" stroke={pal.core} strokeWidth="2.8" strokeLinecap="round" />
                <line x1="60" y1="60" x2="60" y2="12" stroke={pal.mid} strokeWidth="1.2" strokeLinecap="round" />
                {/* Outer V-chevrons */}
                <path d="M51,28 L60,19 L69,28" stroke={pal.core} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                <path d="M48,40 L60,29 L72,40" stroke={pal.mid} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
                {/* Diamond tip */}
                <polygon points="60,6 64,13 60,18 56,13" fill={pal.core} stroke={pal.mid} strokeWidth="0.7" />
              </g>
            ))}
            {/* Hexagonal icy core medallion */}
            <polygon
              points="60,44 74,52 74,68 60,76 46,68 46,52"
              fill={pal.mid}
              fillOpacity={isDark ? 0.38 : 0.28}
              stroke={pal.core}
              strokeWidth="1.6"
            />
            <circle cx="60" cy="60" r="5" fill="#ffffff" />
          </svg>
        </div>
      </div>

      {/* Rosy-Breasted Bullfinch (Снегирь) perched on a frosted birch twig */}
      <div data-hotspot
        onClick={handleBirdClick}
        className="relative -ml-3 mb-0.5 rounded-xl transition-transform active:scale-95 hover:scale-[1.06]"
      >
        <div key={birdHop} className={birdHop > 0 && isAnimated ? 'ms-wt-chirp' : ''}>
          <svg width="56" height="62" viewBox="0 0 60 66" fill="none" className="w-[38px] sm:w-[56px] h-auto overflow-visible">
            {/* Soft frosted backing glow behind bird in dark mode for crisp legibility */}
            {isDark && <circle cx="29" cy="34" r="19" fill={pal.core} fillOpacity="0.09" />}
            {/* Frosted birch twig & two crimson winter berries */}
            <path d="M4,54 Q28,48 56,52" stroke={isDark ? '#cbd5e1' : '#64748b'} strokeWidth="2.8" strokeLinecap="round" />
            <circle cx="46" cy="54" r="3" fill="#e11d48" stroke="#fda4af" strokeWidth="0.6" />
            <circle cx="51" cy="51" r="2.6" fill="#be123c" stroke="#fda4af" strokeWidth="0.5" />
            {/* Tiny legs */}
            <path d="M26,45 L25,51 M31,44 L32,50" stroke={isDark ? '#94a3b8' : '#1e293b'} strokeWidth="1.4" strokeLinecap="round" />
            {/* Tail feathers */}
            <polygon points="18,38 4,48 8,41 2,42" fill={isDark ? '#334155' : '#0f172a'} stroke={isDark ? pal.core : 'none'} strokeOpacity="0.45" strokeWidth="0.8" />
            {/* Back & pale slate wing */}
            <ellipse cx="28" cy="34" rx="14" ry="12" transform="rotate(-12 28 34)" fill={isDark ? '#94a3b8' : '#64748b'} stroke={isDark ? pal.core : 'none'} strokeOpacity="0.5" strokeWidth="0.8" />
            {/* Signature rosy-crimson bullfinch breast */}
            <path d="M24,25 C34,20 44,27 41,39 C38,46 25,47 20,40 C19,35 20,29 24,25 Z" fill={pal.birdBreast} />
            {/* Soft belly highlight */}
            <ellipse cx="33" cy="37" rx="5" ry="6" fill="#ffffff" fillOpacity="0.28" />
            {/* Glossy dark wing bar with crisp white winter stripe */}
            <path d="M16,35 Q25,30 33,36 Q24,41 16,35 Z" fill={isDark ? '#1e293b' : '#0f172a'} stroke={isDark ? pal.core : 'none'} strokeOpacity="0.4" strokeWidth="0.7" />
            <path d="M18.5,34.5 L29.5,33.5" stroke="#f8fafc" strokeWidth="1.7" strokeLinecap="round" />
            {/* Black cap & bright eye with frosty rim */}
            <path d="M27,21.5 C31.5,15.5 40.5,16.5 42.5,24 C38,26 31.5,25 27,21.5 Z" fill={isDark ? '#1e293b' : '#0f172a'} stroke={isDark ? pal.core : 'none'} strokeOpacity="0.6" strokeWidth="0.9" />
            <circle cx="36.5" cy="21.8" r="1.5" fill="#ffffff" />
            {/* Short dark beak */}
            <polygon points="41.5,21.8 47.5,23.5 41.5,26.2" fill={isDark ? '#cbd5e1' : '#1e293b'} />
          </svg>
        </div>
      </div>

      {/* Discrete Star button to summon the gliding Snowy Owl */}
      <div data-hotspot
        onClick={onSummonOwl}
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
