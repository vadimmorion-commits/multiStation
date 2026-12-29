import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Halloween:
 * "Samhain Nocturne" — Victorian gothic storybook illustration with layered depth,
 * candlelight moods, interactive lanterns, bouncing spiders, ringing bell tower,
 * carved heirloom pumpkin trio, and bubbling cauldron.
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type HalloweenMood = 'amber' | 'amethyst' | 'spectral';

export interface HalloweenMoodSpec {
  id: HalloweenMood;
  labelRu: string;
  labelEn: string;
  core: string;
  mid: string;
  glow: string;
  ember: string;
  fogRgbDark: string;
  fogRgbLight: string;
  skyTopDark: string;
  skyTopLight: string;
  skyMidDark: string;
  skyMidLight: string;
  potionA: string;
  potionB: string;
}

export const HALLOWEEN_MOODS: Record<HalloweenMood, HalloweenMoodSpec> = {
  amber: {
    id: 'amber',
    labelRu: 'Янтарь',
    labelEn: 'Amber',
    core: '#fff7d6',
    mid: '#fbbf24',
    glow: '#f97316',
    ember: '#fdba74',
    fogRgbDark: '249, 115, 22',
    fogRgbLight: '217, 119, 6',
    skyTopDark: 'rgba(249, 115, 22, 0.34)',
    skyTopLight: 'rgba(234, 88, 12, 0.18)',
    skyMidDark: 'rgba(124, 58, 237, 0.28)',
    skyMidLight: 'rgba(109, 40, 217, 0.12)',
    potionA: '#fbbf24',
    potionB: '#fb7185',
  },
  amethyst: {
    id: 'amethyst',
    labelRu: 'Аметист',
    labelEn: 'Amethyst',
    core: '#faf5ff',
    mid: '#c084fc',
    glow: '#9333ea',
    ember: '#e879f9',
    fogRgbDark: '168, 85, 247',
    fogRgbLight: '126, 34, 206',
    skyTopDark: 'rgba(168, 85, 247, 0.36)',
    skyTopLight: 'rgba(147, 51, 234, 0.17)',
    skyMidDark: 'rgba(244, 114, 182, 0.22)',
    skyMidLight: 'rgba(219, 39, 119, 0.1)',
    potionA: '#c084fc',
    potionB: '#f472b6',
  },
  spectral: {
    id: 'spectral',
    labelRu: 'Призрак',
    labelEn: 'Spectral',
    core: '#ecfdf5',
    mid: '#34d399',
    glow: '#0d9488',
    ember: '#6ee7b7',
    fogRgbDark: '45, 212, 191',
    fogRgbLight: '15, 118, 110',
    skyTopDark: 'rgba(20, 184, 166, 0.32)',
    skyTopLight: 'rgba(13, 148, 136, 0.16)',
    skyMidDark: 'rgba(99, 102, 241, 0.28)',
    skyMidLight: 'rgba(67, 56, 202, 0.12)',
    potionA: '#5eead4',
    potionB: '#a3e635',
  },
};

export const HALLOWEEN_MOOD_ORDER: HalloweenMood[] = ['amber', 'amethyst', 'spectral'];

/* ───────── 1. Painted Sky, Harvest Moon, Manor & Bare Oaks (Backdrop) ───────── */

export const HalloweenMasterpieceBackdrop: React.FC<{
  mood: HalloweenMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  bellKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  parallax,
  bellKey,
  hasSidebar,
  sidebarCollapsed,
}) => {
  const pal = HALLOWEEN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const leftPad = !hasSidebar ? '0px' : sidebarCollapsed ? '4.25rem' : '15.5rem';

  const moonPx = isAnimated ? parallax.x * -10 : 0;
  const moonPy = isAnimated ? parallax.y * -7 : 0;
  const cloudPx = isAnimated ? parallax.x * -18 : 0;
  const cloudPy = isAnimated ? parallax.y * -10 : 0;
  const hillPx = isAnimated ? parallax.x * 8 : 0;

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none" aria-hidden="true">
      {/* Moody Samhain sky atmospheric wash */}
      <div
        className="absolute inset-0 transition-colors duration-700"
        style={{
          background: isDark
            ? `radial-gradient(62% 55% at 84% 16%, ${pal.skyTopDark} 0%, transparent 66%), radial-gradient(58% 48% at 18% 22%, ${pal.skyMidDark} 0%, transparent 68%), radial-gradient(85% 32% at 50% 100%, rgba(${pal.fogRgbDark}, 0.16) 0%, transparent 72%)`
            : `radial-gradient(62% 55% at 84% 16%, ${pal.skyTopLight} 0%, transparent 66%), radial-gradient(58% 48% at 18% 22%, ${pal.skyMidLight} 0%, transparent 68%), radial-gradient(85% 30% at 50% 100%, rgba(${pal.fogRgbLight}, 0.11) 0%, transparent 72%)`,
        }}
      />

      {/* Twinkling starfield & delicate autumn constellations (dark mode richest) */}
      <svg
        viewBox="0 0 1440 380"
        preserveAspectRatio="xMidYMin slice"
        className="absolute top-0 inset-x-0 w-full h-[46vh]"
        style={{
          opacity: isDark ? 0.78 : 0.24,
          transform: `translate3d(${(moonPx * 0.35).toFixed(1)}px, ${(moonPy * 0.35).toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        {/* Subtle constellation lines */}
        <g stroke={isDark ? '#fde68a' : '#475569'} strokeWidth="0.6" strokeOpacity="0.22" fill="none">
          <path d="M220,76 L278,52 L342,88 L398,64" />
          <path d="M560,44 L612,78 L668,54 L718,96" />
          <path d="M842,68 L904,42 L958,76" />
        </g>
        {[
          [110, 48, 1.4], [176, 118, 1.0], [220, 76, 2.0], [278, 52, 1.5], [342, 88, 1.7],
          [398, 64, 1.2], [452, 132, 1.1], [508, 42, 1.5], [560, 44, 1.9], [612, 78, 1.3],
          [668, 54, 1.6], [718, 96, 1.8], [778, 36, 1.2], [842, 68, 1.7], [904, 42, 1.4],
          [958, 76, 1.1], [1036, 148, 1.2], [1112, 46, 1.6], [1340, 128, 1.4], [1392, 64, 1.1],
          [304, 168, 1.0], [648, 144, 0.9], [744, 186, 1.0], [924, 162, 1.1],
        ].map(([cx, cy, r], i) => (
          <g key={i}>
            {r >= 1.7 && (
              <path
                d={`M${cx - 5},${cy} L${cx + 5},${cy} M${cx},${cy - 5} L${cx},${cy + 5}`}
                stroke={isDark ? '#fff7d6' : '#64748b'}
                strokeWidth="0.65"
                strokeOpacity="0.6"
                className={isAnimated ? 'ms-ambient-twinkle' : ''}
                style={isAnimated ? { animationDelay: `${((i * 0.43) % 3.2) / safeSpeed}s`, animationDuration: `${(3.1 / safeSpeed).toFixed(2)}s` } : undefined}
              />
            )}
            <circle
              cx={cx}
              cy={cy}
              r={r}
              fill={i % 4 === 0 ? pal.mid : isDark ? '#fef9c3' : '#475569'}
              className={isAnimated ? 'ms-ambient-twinkle' : ''}
              style={isAnimated ? { animationDelay: `${((i * 0.37) % 3.0) / safeSpeed}s`, animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          </g>
        ))}
      </svg>

      {/* Luminous Harvest Moon with layered craters, astrolabe ring & mist wisps */}
      <div
        className="absolute top-12 sm:top-14 right-4 sm:right-10 md:right-16 w-[180px] h-[180px] sm:w-[250px] sm:h-[250px] lg:w-[300px] lg:h-[300px]"
        style={{
          transform: `translate3d(${moonPx.toFixed(1)}px, ${moonPy.toFixed(1)}px, 0)`,
          transition: 'transform 260ms ease-out',
        }}
      >
        <svg viewBox="0 0 300 300" className="w-full h-full overflow-visible">
          <defs>
            <radialGradient id="hw-moon-corona" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity={isDark ? 0.56 : 0.48} />
              <stop offset="34%" stopColor={pal.mid} stopOpacity={isDark ? 0.28 : 0.22} />
              <stop offset="68%" stopColor={pal.glow} stopOpacity={isDark ? 0.11 : 0.08} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <radialGradient id="hw-moon-body" cx="38%" cy="34%" r="66%">
              <stop offset="0%" stopColor="#fffdf2" stopOpacity={isDark ? 0.98 : 0.94} />
              <stop offset="52%" stopColor={mood === 'spectral' ? '#d1fae5' : mood === 'amethyst' ? '#f3e8ff' : '#fde68a'} stopOpacity={isDark ? 0.94 : 0.86} />
              <stop offset="86%" stopColor={mood === 'spectral' ? '#6ee7b7' : mood === 'amethyst' ? '#d8b4fe' : '#f59e0b'} stopOpacity={isDark ? 0.82 : 0.72} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity={isDark ? 0.65 : 0.52} />
            </radialGradient>
            <radialGradient id="hw-crater-shade" cx="36%" cy="36%" r="64%">
              <stop offset="0%" stopColor={isDark ? '#78350f' : '#64748b'} stopOpacity="0.06" />
              <stop offset="76%" stopColor={isDark ? '#78350f' : '#64748b'} stopOpacity="0.18" />
              <stop offset="100%" stopColor={isDark ? '#451a03' : '#475569'} stopOpacity="0.26" />
            </radialGradient>
            <clipPath id="hw-moon-clip">
              <circle cx="150" cy="150" r="74" />
            </clipPath>
          </defs>

          {/* Breathing atmospheric corona */}
          <circle
            cx="150"
            cy="150"
            r="142"
            fill="url(#hw-moon-corona)"
            className={isAnimated ? 'ms-hw-moon-breathe' : ''}
            style={isAnimated ? { animationDuration: `${(7.2 / safeSpeed).toFixed(2)}s` } : undefined}
          />

          {/* Faint celestial astrolabe ring */}
          <g
            stroke={pal.mid}
            strokeOpacity={isDark ? 0.22 : 0.28}
            fill="none"
            className={isAnimated ? 'ms-ambient-sun-spin' : ''}
            style={isAnimated ? { animationDuration: `${(96 / safeSpeed).toFixed(2)}s` } : undefined}
          >
            <circle cx="150" cy="150" r="94" strokeWidth="0.7" strokeDasharray="3 9" />
            <circle cx="150" cy="150" r="102" strokeWidth="0.45" strokeOpacity="0.14" />
            {[0, 90, 180, 270].map((deg) => (
              <path
                key={deg}
                d="M150,51 L153,56 L150,61 L147,56 Z"
                fill={pal.core}
                fillOpacity="0.45"
                stroke="none"
                transform={`rotate(${deg} 150 150)`}
              />
            ))}
          </g>

          {/* Main sculpted moon disc */}
          <circle cx="150" cy="150" r="74" fill="url(#hw-moon-body)" />

          {/* Lunar maria & realistic crater shading */}
          <g clipPath="url(#hw-moon-clip)">
            <ellipse cx="122" cy="128" rx="34" ry="26" transform="rotate(-22 122 128)" fill="url(#hw-crater-shade)" />
            <ellipse cx="174" cy="166" rx="28" ry="22" transform="rotate(18 174 166)" fill="url(#hw-crater-shade)" />
            <ellipse cx="164" cy="116" rx="18" ry="13" transform="rotate(-10 164 116)" fill="url(#hw-crater-shade)" />
            <circle cx="116" cy="176" r="15" fill="url(#hw-crater-shade)" />
            <circle cx="142" cy="158" r="8" fill={isDark ? '#451a03' : '#475569'} fillOpacity="0.12" />
            <circle cx="186" cy="138" r="6" fill={isDark ? '#451a03' : '#475569'} fillOpacity="0.11" />
            <circle cx="132" cy="108" r="5" fill={isDark ? '#451a03' : '#475569'} fillOpacity="0.09" />
            {/* Soft inner crescent rim light */}
            <circle cx="138" cy="140" r="74" fill="none" stroke="#ffffff" strokeOpacity="0.28" strokeWidth="6" />
          </g>
        </svg>

        {/* Drifting layered silhouette clouds across the moon */}
        <svg
          viewBox="0 0 360 120"
          className={`absolute -left-14 bottom-4 sm:bottom-8 w-[140%] h-auto opacity-85 ${isAnimated ? 'ms-hw-cloud-drift' : ''}`}
          style={{
            transform: `translate3d(${cloudPx.toFixed(1)}px, ${cloudPy.toFixed(1)}px, 0)`,
            animationDuration: isAnimated ? `${(28 / safeSpeed).toFixed(2)}s` : undefined,
          }}
        >
          <path
            d="M0,96 C26,74 58,72 86,84 C112,56 158,52 192,76 C220,58 262,60 288,82 C314,72 340,78 360,96 L360,116 L0,116 Z"
            fill={isDark ? '#141122' : '#475569'}
            fillOpacity={isDark ? 0.68 : 0.16}
          />
          <path
            d="M32,102 C62,84 102,82 134,94 C162,72 204,70 238,90 C268,78 304,80 338,102 Z"
            fill={pal.glow}
            fillOpacity={isDark ? 0.1 : 0.08}
          />
        </svg>
      </div>

      {/* Bottom Gothic horizon silhouette: distant hills, bare gnarled oaks & Victorian Manor */}
      <div
        className="hidden sm:block absolute bottom-0 right-0 h-[190px] sm:h-[225px] lg:h-[255px]"
        style={{
          left: leftPad,
          transform: `translate3d(${hillPx.toFixed(1)}px, 0, 0)`,
          transition: 'transform 320ms ease-out, left 260ms ease',
        }}
      >
        <svg
          viewBox="0 0 1440 260"
          preserveAspectRatio="xMidYMax slice"
          className="w-full h-full"
        >
          <defs>
            <linearGradient id="hw-ridge-far" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#1b162e' : '#64748b'} stopOpacity={isDark ? 0.66 : 0.24} />
              <stop offset="100%" stopColor={isDark ? '#0e0b1a' : '#475569'} stopOpacity={isDark ? 0.92 : 0.38} />
            </linearGradient>
            <linearGradient id="hw-ridge-near" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#0f0c1d' : '#334155'} stopOpacity={isDark ? 0.92 : 0.42} />
              <stop offset="100%" stopColor={isDark ? '#07050f' : '#1e293b'} stopOpacity={isDark ? 0.98 : 0.52} />
            </linearGradient>
          </defs>

          {/* Far rolling mist hills */}
          <path
            d="M0,196 C160,152 340,188 560,174 C780,160 1000,190 1210,148 C1320,126 1390,148 1440,164 L1440,260 L0,260 Z"
            fill="url(#hw-ridge-far)"
          />

          {/* Distant Gothic Manor & Bell Tower anchored on the right hillside */}
          <g transform="translate(1078 36)" fill={isDark ? '#0e0b1b' : '#2c374b'} fillOpacity={isDark ? 0.95 : 0.72}>
            {/* Bell chime soundwave ring when clicked */}
            {bellKey > 0 && isAnimated && (
              <g key={bellKey}>
                <circle
                  cx="92"
                  cy="52"
                  r="24"
                  fill="none"
                  stroke={pal.mid}
                  strokeWidth="2"
                  className="ms-hw-bell-wave"
                />
                <circle
                  cx="92"
                  cy="52"
                  r="14"
                  fill="none"
                  stroke={pal.core}
                  strokeWidth="1.5"
                  className="ms-hw-bell-wave"
                  style={{ animationDelay: '120ms' }}
                />
              </g>
            )}

            {/* Main gabled hall */}
            <path d="M18,162 L18,108 L46,84 L74,108 L74,162 Z" />
            <path d="M110,162 L110,104 L144,78 L178,104 L178,162 Z" />
            <rect x="66" y="102" width="54" height="60" />
            {/* Steep Victorian Bell Tower */}
            <rect x="74" y="42" width="36" height="68" />
            <path d="M68,46 L92,2 L116,46 Z" />
            {/* Weathervane finial */}
            <line x1="92" y1="2" x2="92" y2="-10" stroke={isDark ? '#0e0b1b' : '#2c374b'} strokeWidth="2" />
            <circle cx="92" cy="-10" r="2.2" />
            {/* Left turret spire */}
            <rect x="0" y="92" width="22" height="72" />
            <path d="M-4,94 L11,56 L26,94 Z" />
            {/* Right conservatory chimney & gable */}
            <rect x="172" y="114" width="26" height="48" />
            <rect x="184" y="88" width="9" height="28" />
            {/* Faint rim moonlight along roofs */}
            <path
              d="M-4,94 L11,56 L26,94 M46,84 L74,108 M68,46 L92,2 L116,46 M144,78 L178,104"
              fill="none"
              stroke={pal.mid}
              strokeOpacity={isDark ? 0.36 : 0.25}
              strokeWidth="1.2"
            />
            {/* Arched belfry opening */}
            <path d="M84,64 C84,54 100,54 100,64 L100,76 L84,76 Z" fill={pal.glow} fillOpacity="0.24" />
            {/* Flickering warm candlelit windows */}
            <g>
              {[
                { x: 87, y: 58, w: 10, h: 16, d: 0 },
                { x: 41, y: 112, w: 9, h: 14, d: 0.7 },
                { x: 138, y: 108, w: 11, h: 15, d: 1.4 },
                { x: 155, y: 110, w: 7, h: 12, d: 0.3 },
                { x: 8, y: 108, w: 6, h: 12, d: 1.9 },
                { x: 84, y: 114, w: 7, h: 13, d: 1.1 },
                { x: 96, y: 114, w: 7, h: 13, d: 2.1 },
                { x: 180, y: 124, w: 8, h: 10, d: 0.5 },
              ].map((win, idx) => (
                <rect
                  key={idx}
                  x={win.x}
                  y={win.y}
                  width={win.w}
                  height={win.h}
                  rx="2.5"
                  fill={idx % 3 === 0 ? pal.core : pal.mid}
                  className={isAnimated ? 'ms-hw-candle' : ''}
                  style={
                    isAnimated
                      ? {
                          animationDelay: `${win.d / safeSpeed}s`,
                          animationDuration: `${((2.6 + (idx % 3) * 0.7) / safeSpeed).toFixed(2)}s`,
                        }
                      : undefined
                  }
                />
              ))}
            </g>
          </g>

          {/* Left gnarled ancient oak tree silhouette */}
          <g transform="translate(22 24)" fill="none" stroke={isDark ? '#0e0b1a' : '#2c374b'} strokeLinecap="round" strokeOpacity={isDark ? 0.94 : 0.62}>
            <path d="M74,236 C78,196 62,162 56,124 C50,92 60,64 48,38" strokeWidth="18" />
            <path d="M58,146 C34,124 14,116 -4,94" strokeWidth="8.5" />
            <path d="M28,122 C24,96 34,82 32,64" strokeWidth="4.2" />
            <path d="M62,126 C92,102 126,96 154,70" strokeWidth="7.5" />
            <path d="M110,98 C126,76 136,68 158,64" strokeWidth="3.6" />
            <path d="M54,96 C82,66 106,52 128,24" strokeWidth="5.2" />
            <path d="M50,74 C28,54 12,48 0,26" strokeWidth="4.6" />
            <path d="M126,86 C138,100 156,104 174,100" strokeWidth="2.8" />
            <path d="M98,64 C112,42 126,38 144,36" strokeWidth="2.6" />
          </g>

          {/* Right wrought-iron cemetery fence silhouette */}
          <g transform="translate(888 188)" stroke={isDark ? '#0c0916' : '#334155'} strokeOpacity={isDark ? 0.9 : 0.56} fill="none">
            <line x1="0" y1="22" x2="178" y2="22" strokeWidth="2" />
            <line x1="0" y1="48" x2="178" y2="48" strokeWidth="2" />
            {[8, 22, 36, 50, 64, 78, 92, 106, 120, 134, 148, 162].map((x) => (
              <path key={x} d={`M${x},62 L${x},12 L${x - 2.5},16 M${x},12 L${x + 2.5},16`} strokeWidth="1.8" />
            ))}
          </g>

          {/* Foreground rolling hillside */}
          <path
            d="M0,224 C190,192 410,236 690,214 C940,194 1140,216 1440,186 L1440,260 L0,260 Z"
            fill="url(#hw-ridge-near)"
          />
          {/* Subtle top moonlight rim on ridge */}
          <path
            d="M0,224 C190,192 410,236 690,214 C940,194 1140,216 1440,186"
            fill="none"
            stroke={pal.mid}
            strokeOpacity={isDark ? 0.22 : 0.16}
            strokeWidth="1.5"
          />
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Gilded Hanging Spiderwebs & Interactive Victorian Lanterns ───────── */

const GildedSpiderWeb: React.FC<{ size?: number; stroke: string; dewColor: string; flipX?: boolean }> = ({
  size = 240,
  stroke,
  dewColor,
  flipX = false,
}) => {
  const spokes = [4, 17, 31, 45, 59, 73, 86];
  const rings = [32, 64, 98, 136, 176, 214];
  const dewCoords = [
    [64, 17], [98, 45], [136, 31], [176, 59], [98, 73], [136, 4], [176, 17],
  ];
  return (
    <svg
      viewBox={`0 0 ${size} ${size}`}
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      <g stroke={stroke} strokeLinecap="round">
        {spokes.map((deg) => {
          const rad = (deg * Math.PI) / 180;
          return (
            <line
              key={deg}
              x1="0"
              y1="0"
              x2={(Math.cos(rad) * size).toFixed(1)}
              y2={(Math.sin(rad) * size).toFixed(1)}
              strokeWidth="0.9"
              strokeOpacity="0.58"
            />
          );
        })}
        {rings.map((r, rIdx) => {
          let d = '';
          for (let i = 0; i < spokes.length - 1; i += 1) {
            const a1 = (spokes[i] * Math.PI) / 180;
            const a2 = (spokes[i + 1] * Math.PI) / 180;
            const am = ((spokes[i] + spokes[i + 1]) * 0.5 * Math.PI) / 180;
            const sag = r * 0.86;
            d += `${i === 0 ? `M${(Math.cos(a1) * r).toFixed(1)},${(Math.sin(a1) * r).toFixed(1)}` : ''} Q${(Math.cos(am) * sag).toFixed(1)},${(Math.sin(am) * sag).toFixed(1)} ${(Math.cos(a2) * r).toFixed(1)},${(Math.sin(a2) * r).toFixed(1)} `;
          }
          return (
            <path
              key={r}
              d={d}
              strokeWidth={rIdx % 2 === 0 ? 0.92 : 0.65}
              strokeOpacity={Math.max(0.22, 0.64 - rIdx * 0.07)}
            />
          );
        })}
      </g>
      {/* Glistening silk dew drops */}
      {dewCoords.map(([r, deg], i) => {
        const rad = (deg * Math.PI) / 180;
        return (
          <circle
            key={i}
            cx={(Math.cos(rad) * r).toFixed(1)}
            cy={(Math.sin(rad) * r).toFixed(1)}
            r={i % 2 === 0 ? 2.1 : 1.5}
            fill={dewColor}
            fillOpacity="0.78"
          />
        );
      })}
    </svg>
  );
};

export const HalloweenInteractiveMargins: React.FC<{
  mood: HalloweenMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onLanternBurst: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onRingBell: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  opacityScale,
  hasSidebar,
  sidebarCollapsed,
  lang,
  onLanternBurst,
  onRingBell,
}) => {
  const pal = HALLOWEEN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [spiderDroppedLeft, setSpiderDroppedLeft] = useState(false);
  const [spiderDroppedRight, setSpiderDroppedRight] = useState(false);
  const [leftLanternLit, setLeftLanternLit] = useState(true);
  const [rightLanternLit, setRightLanternLit] = useState(true);

  const webStroke = isDark ? pal.mid : '#475569';
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.08) }}
    >
      {/* Top-Left Gilded Spiderweb + Interactive Spider + Victorian Hanging Lantern */}
      <div className={`absolute top-12 ${leftOffset} w-36 h-36 sm:w-52 sm:h-52 transition-all duration-300`}>
        <GildedSpiderWeb size={220} stroke={webStroke} dewColor={pal.core} />

        {/* Interactive dangling spider (click or hover zips down/up!) */}
        <div data-hotspot
          onClick={(e) => {
            setSpiderDroppedLeft((v) => !v);
            onLanternBurst(e, pal.ember);
          }}
          onMouseEnter={() => {
            if (isAnimated) setSpiderDroppedLeft((v) => !v);
          }}
          className="absolute left-[52px] sm:left-[72px] top-[34px] rounded-full"
          style={{
            transform: `translateY(${spiderDroppedLeft ? 54 : 0}px)`,
            transition: 'transform 620ms cubic-bezier(0.34, 1.56, 0.64, 1)',
          }}
        >
          <svg width="26" height="96" viewBox="0 0 26 96" className="-mt-[68px] overflow-visible" fill="none">
            <line x1="13" y1="0" x2="13" y2="74" stroke={webStroke} strokeWidth="0.9" strokeOpacity="0.72" />
            <g className={isAnimated ? 'ms-ambient-sway' : ''} style={isAnimated ? { animationDuration: `${(5.4 / safeSpeed).toFixed(2)}s` } : undefined}>
              <ellipse cx="13" cy="80" rx="5.2" ry="6.2" fill={isDark ? '#0f0d1c' : '#1e293b'} stroke={pal.mid} strokeWidth="0.7" strokeOpacity="0.55" />
              <circle cx="13" cy="72.5" r="3.2" fill={isDark ? '#0f0d1c' : '#1e293b'} />
              {/* Tiny glowing eyes */}
              <circle cx="11.7" cy="72.2" r="0.9" fill={pal.core} />
              <circle cx="14.3" cy="72.2" r="0.9" fill={pal.core} />
              {/* 8 jointed legs */}
              <path
                d="M9,75 L3,70 L1,75 M9,77 L2,76 L0,82 M9,80 L3,83 L2,90 M9,83 L5,88 L5,93 M17,75 L23,70 L25,75 M17,77 L24,76 L26,82 M17,80 L23,83 L24,90 M17,83 L21,88 L21,93"
                stroke={isDark ? '#cbd5e1' : '#1e293b'}
                strokeWidth="1.05"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </g>
          </svg>
        </div>

        {/* Swaying Victorian Wrought-Iron Lantern (click to flare / toggle candle) */}
        <div data-hotspot
          onClick={(e) => {
            setLeftLanternLit((v) => !v);
            onLanternBurst(e, leftLanternLit ? pal.mid : pal.core);
          }}
          className="hidden sm:block absolute left-5 top-[82px] rounded-lg"
        >
          <div
            className={isAnimated ? 'ms-hw-lantern-sway' : ''}
            style={isAnimated ? { animationDuration: `${(6.8 / safeSpeed).toFixed(2)}s` } : undefined}
          >
            <svg width="46" height="92" viewBox="0 0 46 92" fill="none" className="overflow-visible">
              {/* Warm lantern aura halo */}
              {leftLanternLit && (
                <circle
                  cx="23"
                  cy="62"
                  r="34"
                  fill={pal.glow}
                  fillOpacity={isDark ? 0.24 : 0.16}
                  className={isAnimated ? 'ms-hw-candle' : ''}
                  style={isAnimated ? { animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined}
                />
              )}
              {/* Suspension chain */}
              <line x1="23" y1="0" x2="23" y2="30" stroke={isDark ? '#475569' : '#334155'} strokeWidth="1.6" strokeDasharray="3 2" />
              {/* Cap & finial */}
              <path d="M13,44 L23,31 L33,44 Z" fill={isDark ? '#181426' : '#1e293b'} stroke={pal.mid} strokeOpacity="0.45" strokeWidth="0.9" />
              <circle cx="23" cy="30" r="2.6" stroke={isDark ? '#94a3b8' : '#334155'} strokeWidth="1.3" />
              {/* Glass lantern housing */}
              <path
                d="M15,44 L31,44 L29,74 L17,74 Z"
                fill={leftLanternLit ? pal.mid : isDark ? '#1e1b2e' : '#cbd5e1'}
                fillOpacity={leftLanternLit ? 0.28 : 0.45}
                stroke={isDark ? '#334155' : '#1e293b'}
                strokeWidth="1.6"
              />
              {/* Mullion bars */}
              <line x1="20" y1="44" x2="20.5" y2="74" stroke={isDark ? '#1e1b2e' : '#1e293b'} strokeWidth="1" />
              <line x1="26" y1="44" x2="25.5" y2="74" stroke={isDark ? '#1e1b2e' : '#1e293b'} strokeWidth="1" />
              {/* Candle & flame */}
              <rect x="21" y="64" width="4" height="9" rx="1" fill="#f8fafc" fillOpacity="0.88" />
              {leftLanternLit && (
                <g className={isAnimated ? 'ms-hw-candle' : ''} style={isAnimated ? { animationDuration: `${(1.9 / safeSpeed).toFixed(2)}s` } : undefined}>
                  <path d="M23,51 C26.5,56 26.5,62 23,64 C19.5,62 19.5,56 23,51 Z" fill={pal.glow} />
                  <path d="M23,55 C24.8,58 24.8,61.5 23,63 C21.2,61.5 21.2,58 23,55 Z" fill={pal.core} />
                </g>
              )}
              {/* Bottom iron finial */}
              <path d="M15,74 L31,74 L27,79 L19,79 Z" fill={isDark ? '#181426' : '#1e293b'} />
              <path d="M23,79 L23,86" stroke={isDark ? '#475569' : '#1e293b'} strokeWidth="1.5" strokeLinecap="round" />
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Gilded Spiderweb + Spider + Lantern */}
      <div className="absolute top-12 right-0 w-32 h-32 sm:w-48 sm:h-48">
        <GildedSpiderWeb size={205} stroke={webStroke} dewColor={pal.core} flipX />
        <div data-hotspot
          onClick={(e) => {
            setSpiderDroppedRight((v) => !v);
            onLanternBurst(e, pal.ember);
          }}
          onMouseEnter={() => {
            if (isAnimated) setSpiderDroppedRight((v) => !v);
          }}
          className="hidden sm:block absolute right-[62px] top-[28px] rounded-full"
          style={{
            transform: `translateY(${spiderDroppedRight ? 46 : 0}px)`,
            transition: 'transform 620ms cubic-bezier(0.34, 1.56, 0.64, 1)',
          }}
        >
          <svg width="20" height="72" viewBox="0 0 26 96" className="-mt-[52px] overflow-visible" fill="none">
            <line x1="13" y1="0" x2="13" y2="74" stroke={webStroke} strokeWidth="0.85" strokeOpacity="0.68" />
              <ellipse cx="13" cy="80" rx="4.4" ry="5.2" fill={isDark ? '#0f0d1c' : '#1e293b'} />
              <circle cx="13" cy="73" r="2.7" fill={isDark ? '#0f0d1c' : '#1e293b'} />
              <circle cx="11.9" cy="72.8" r="0.8" fill={pal.mid} />
              <circle cx="14.1" cy="72.8" r="0.8" fill={pal.mid} />
              <path
                d="M9,76 L3,71 M9,78 L2,79 M9,81 L4,87 M17,76 L23,71 M17,78 L24,79 M17,81 L22,87"
                stroke={isDark ? '#cbd5e1' : '#1e293b'}
                strokeWidth="1"
                strokeLinecap="round"
              />
          </svg>
        </div>

        {/* Right hanging lantern */}
        <div data-hotspot
          onClick={(e) => {
            setRightLanternLit((v) => !v);
            onLanternBurst(e, rightLanternLit ? pal.mid : pal.core);
          }}
          className="hidden md:block absolute right-5 top-[72px] rounded-lg"
        >
          <div
            className={isAnimated ? 'ms-hw-lantern-sway' : ''}
            style={isAnimated ? { animationDelay: '-1.9s', animationDuration: `${(7.4 / safeSpeed).toFixed(2)}s` } : undefined}
          >
            <svg width="38" height="78" viewBox="0 0 46 92" fill="none" className="overflow-visible">
              {rightLanternLit && (
                <circle cx="23" cy="62" r="30" fill={pal.glow} fillOpacity={isDark ? 0.22 : 0.14} className={isAnimated ? 'ms-hw-candle' : ''} />
              )}
              <line x1="23" y1="0" x2="23" y2="30" stroke={isDark ? '#475569' : '#334155'} strokeWidth="1.5" strokeDasharray="3 2" />
              <path d="M13,44 L23,31 L33,44 Z" fill={isDark ? '#181426' : '#1e293b'} />
              <path
                d="M15,44 L31,44 L29,74 L17,74 Z"
                fill={rightLanternLit ? pal.mid : isDark ? '#1e1b2e' : '#cbd5e1'}
                fillOpacity={rightLanternLit ? 0.28 : 0.45}
                stroke={isDark ? '#334155' : '#1e293b'}
                strokeWidth="1.6"
              />
              <rect x="21" y="64" width="4" height="9" rx="1" fill="#f8fafc" fillOpacity="0.88" />
              {rightLanternLit && (
                <g className={isAnimated ? 'ms-hw-candle' : ''}>
                  <path d="M23,51 C26.5,56 26.5,62 23,64 C19.5,62 19.5,56 23,51 Z" fill={pal.glow} />
                  <path d="M23,55 C24.8,58 24.8,61.5 23,63 C21.2,61.5 21.2,58 23,55 Z" fill={pal.core} />
                </g>
              )}
              <path d="M15,74 L31,74 L27,79 L19,79 Z" fill={isDark ? '#181426' : '#1e293b'} />
            </svg>
          </div>
        </div>
      </div>

      {/* Clickable Bell Tower Hotspot (desktop/tablet right ridge) */}
      <div data-hotspot
        onClick={onRingBell}
        className="hidden lg:block absolute bottom-[92px] right-[205px] w-16 h-24 rounded-t-full"
        style={{ background: 'transparent' }}
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Interactive Hero Diorama: Pumpkins, Cauldron & Spirit ───────── */

export const HalloweenMasterpieceDiorama: React.FC<{
  mood: HalloweenMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onBrewPotion: (e: React.MouseEvent<HTMLElement>) => void;
  onLaunchWitch: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({
  mood,
  themeMode,
  isAnimated,
  safeSpeed,
  lang,
  onCycleMood,
  onBrewPotion,
  onLaunchWitch,
}) => {
  const pal = HALLOWEEN_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [brewPulse, setBrewPulse] = useState(0);
  const [faceStep, setFaceStep] = useState(0);

  const handlePumpkinClick = (e: React.MouseEvent<HTMLElement>) => {
    setFaceStep((f) => (f + 1) % 3);
    onCycleMood(e);
  };

  const handleCauldronClick = (e: React.MouseEvent<HTMLElement>) => {
    setBrewPulse((p) => p + 1);
    onBrewPotion(e);
  };

  return (
    <div className="relative flex items-end pointer-events-none select-none">
      {/* Ground warm candlelight pool */}
      <div
        className="absolute -bottom-2 -right-2 w-48 sm:w-64 h-14 rounded-full pointer-events-none transition-colors duration-500"
        style={{
          background: `radial-gradient(ellipse at center, ${pal.glow}${isDark ? '55' : '30'} 0%, transparent 74%)`,
        }}
      />

      {/* Interactive Cauldron (smaller left companion, hidden on very narrow phones if tight) */}
      <div data-hotspot
        onClick={handleCauldronClick}
        className="hidden sm:block relative -mr-6 mb-0.5 rounded-full transition-transform active:scale-95 hover:scale-[1.04]"
      >
        <svg width="76" height="84" viewBox="0 0 82 90" fill="none" className="overflow-visible">
          <defs>
            <linearGradient id="hw-pot-metal" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#334155" />
              <stop offset="45%" stopColor="#1e1b2e" />
              <stop offset="100%" stopColor="#090710" />
            </linearGradient>
            <radialGradient id="hw-potion-glow" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={pal.core} stopOpacity="0.95" />
              <stop offset="45%" stopColor={pal.potionA} stopOpacity="0.82" />
              <stop offset="100%" stopColor={pal.potionB} stopOpacity="0" />
            </radialGradient>
          </defs>

          {/* Rising shimmer steam wisps */}
          <g className={isAnimated ? 'ms-hw-steam' : ''} style={isAnimated ? { animationDuration: `${(4.2 / safeSpeed).toFixed(2)}s` } : undefined}>
            <path d="M32,36 C26,24 38,16 32,4" stroke={pal.potionA} strokeWidth="2.4" strokeLinecap="round" strokeOpacity="0.42" />
            <path d="M46,35 C52,22 40,14 48,2" stroke={pal.potionB} strokeWidth="2" strokeLinecap="round" strokeOpacity="0.34" />
          </g>

          {/* Swirling brew glow */}
          <ellipse cx="40" cy="36" rx="30" ry="11" fill="url(#hw-potion-glow)" />

          {/* Iron legs */}
          <path d="M24,74 L19,86 M56,74 L61,86" stroke="#0f172a" strokeWidth="4.5" strokeLinecap="round" />

          {/* Sculpted cauldron belly */}
          <path
            d="M18,40 C10,50 12,72 30,78 C36,80 44,80 50,78 C68,72 70,50 62,40 Z"
            fill="url(#hw-pot-metal)"
            stroke={pal.mid}
            strokeOpacity="0.28"
            strokeWidth="1"
          />
          {/* Subtle firelight rim reflection on belly */}
          <path d="M58,46 C64,54 62,67 52,73" stroke={pal.glow} strokeOpacity="0.52" strokeWidth="2.2" strokeLinecap="round" />
          <path d="M22,48 C18,55 19,64 25,70" stroke="#94a3b8" strokeOpacity="0.22" strokeWidth="1.8" strokeLinecap="round" />

          {/* Brass-rimmed lip & glowing liquid top */}
          <ellipse cx="40" cy="40" rx="23" ry="6.5" fill="#1e1b2e" stroke={pal.mid} strokeOpacity="0.62" strokeWidth="1.6" />
          <ellipse cx="40" cy="40" rx="19" ry="4.5" fill={pal.potionA} fillOpacity="0.88" />
          <ellipse cx="37" cy="39.5" rx="9" ry="2.2" fill={pal.core} fillOpacity="0.72" />

          {/* Floating animated potion bubbles */}
          {[
            { cx: 31, cy: 32, r: 3.4, d: 0 },
            { cx: 43, cy: 26, r: 2.5, d: 0.9 },
            { cx: 50, cy: 33, r: 2.1, d: 1.6 },
          ].map((b, i) => (
            <circle
              key={`${i}-${brewPulse}`}
              cx={b.cx}
              cy={b.cy}
              r={b.r}
              fill={i % 2 === 0 ? pal.potionA : pal.potionB}
              fillOpacity="0.85"
              stroke={pal.core}
              strokeWidth="0.7"
              className={isAnimated ? 'ms-hw-bubble-rise' : ''}
              style={isAnimated ? { animationDelay: `${b.d / safeSpeed}s`, animationDuration: `${(2.6 / safeSpeed).toFixed(2)}s` } : undefined}
            />
          ))}
        </svg>
      </div>

      {/* Main Carved Heirloom Pumpkin Trio & Shy Spirit */}
      <div data-hotspot
        onClick={handlePumpkinClick}
        className="relative rounded-2xl transition-transform active:scale-95 hover:scale-[1.03]"
      >
        <svg width="144" height="122" viewBox="0 0 164 138" fill="none" className="w-[116px] sm:w-[144px] h-auto overflow-visible">
          <defs>
            <linearGradient id="hw-pump-body" x1="0.2" y1="0" x2="0.8" y2="1">
              <stop offset="0%" stopColor="#fb923c" />
              <stop offset="44%" stopColor="#ea580c" />
              <stop offset="86%" stopColor="#9a3412" />
              <stop offset="100%" stopColor="#431407" />
            </linearGradient>
            <linearGradient id="hw-pump-side" x1="0.1" y1="0" x2="0.9" y2="1">
              <stop offset="0%" stopColor="#f59e0b" />
              <stop offset="56%" stopColor="#c2410c" />
              <stop offset="100%" stopColor="#451a03" />
            </linearGradient>
            <radialGradient id="hw-carve-glow" cx="50%" cy="55%" r="55%">
              <stop offset="0%" stopColor={pal.core} />
              <stop offset="65%" stopColor={pal.mid} />
              <stop offset="100%" stopColor={pal.glow} />
            </radialGradient>
          </defs>

          {/* Shy velvet ghost peeking behind the hero pumpkin */}
          <g transform="translate(112 24)" className={isAnimated ? 'ms-ambient-ghost' : ''} style={isAnimated ? { animationDuration: `${(5.2 / safeSpeed).toFixed(2)}s` } : undefined}>
            <circle cx="15" cy="18" r="18" fill={pal.core} fillOpacity="0.14" />
            <path
              d="M3,18 C3,6 27,6 27,18 L29,40 L23,35 L18,41 L12,35 L7,41 L1,36 Z"
              fill={isDark ? '#f1f5f9' : '#e2e8f0'}
              fillOpacity="0.88"
              stroke={pal.mid}
              strokeOpacity="0.35"
              strokeWidth="0.9"
            />
            <ellipse cx="11" cy="18" rx="2.1" ry="2.6" fill="#0f172a" />
            <ellipse cx="19" cy="18" rx="2.1" ry="2.6" fill="#0f172a" />
            <ellipse cx="15" cy="24" rx="1.6" ry="2.1" fill="#0f172a" fillOpacity="0.72" />
          </g>

          {/* Autumn vine leaves resting around the pumpkins */}
          <path d="M18,116 C6,102 22,90 36,102 C30,114 24,118 18,116 Z" fill="#b45309" fillOpacity="0.82" stroke="#451a03" strokeWidth="0.8" />
          <path d="M138,116 C152,104 148,88 128,98 C130,110 132,115 138,116 Z" fill="#9a3412" fillOpacity="0.82" stroke="#451a03" strokeWidth="0.8" />
          {/* Curling vine tendril */}
          <path d="M72,48 C60,34 44,38 48,48 C52,55 62,48 56,42" stroke="#4d7c0f" strokeWidth="1.8" strokeLinecap="round" fill="none" />

          {/* Back-Right Mini Gourd */}
          <g transform="translate(108 82)">
            <path d="M16,6 Q18,-4 23,-6" stroke="#3f6212" strokeWidth="3.2" strokeLinecap="round" fill="none" />
            <ellipse cx="16" cy="22" rx="20" ry="16" fill="url(#hw-pump-side)" stroke="#431407" strokeWidth="0.9" />
            <ellipse cx="16" cy="22" rx="11" ry="16" fill="#ea580c" fillOpacity="0.35" stroke="#7c2d12" strokeWidth="0.7" />
            <polygon points="8,19 13,15 14,22" fill="url(#hw-carve-glow)" />
            <polygon points="24,19 19,15 18,22" fill="url(#hw-carve-glow)" />
            <path d="M9,27 Q16,32 23,27" stroke={pal.core} strokeWidth="1.8" strokeLinecap="round" />
          </g>

          {/* Hero Carved Heirloom Pumpkin */}
          <g transform="translate(16 32)">
            {/* Sculpted twisted stem */}
            <path
              d="M54,28 C52,12 62,4 72,6 C68,12 66,18 66,28 Z"
              fill="#3f6212"
              stroke="#1a2e05"
              strokeWidth="1.2"
              strokeLinejoin="round"
            />
            <path d="M58,24 C57,16 61,11 66,9" stroke="#a3e635" strokeOpacity="0.35" strokeWidth="1.2" strokeLinecap="round" />

            {/* Deep multi-lobed ribs */}
            <ellipse cx="32" cy="59" rx="24" ry="33" fill="url(#hw-pump-side)" stroke="#431407" strokeWidth="1" />
            <ellipse cx="88" cy="59" rx="24" ry="33" fill="url(#hw-pump-side)" stroke="#431407" strokeWidth="1" />
            <ellipse cx="44" cy="60" rx="24" ry="35" fill="url(#hw-pump-body)" stroke="#7c2d12" strokeWidth="0.9" />
            <ellipse cx="76" cy="60" rx="24" ry="35" fill="url(#hw-pump-body)" stroke="#7c2d12" strokeWidth="0.9" />
            <ellipse cx="60" cy="60" rx="18" ry="36" fill="url(#hw-pump-body)" stroke="#7c2d12" strokeWidth="0.85" />
            {/* Moonlight rim highlight on upper curve */}
            <path d="M36,34 C48,26 72,26 84,34" stroke={pal.core} strokeOpacity="0.38" strokeWidth="2" strokeLinecap="round" />

            {/* Glowing carved gothic face (cycles on click!) */}
            <g
             
              className={isAnimated ? 'ms-hw-candle' : ''}
              style={isAnimated ? { animationDuration: `${(2.9 / safeSpeed).toFixed(2)}s` } : undefined}
            >
              {faceStep === 0 && (
                <>
                  {/* Classic mischievous gothic grin */}
                  <polygon points="34,54 49,42 52,58" fill="url(#hw-carve-glow)" />
                  <polygon points="86,54 71,42 68,58" fill="url(#hw-carve-glow)" />
                  <polygon points="60,57 54,67 66,67" fill="url(#hw-carve-glow)" />
                  <path
                    d="M32,71 L40,78 L47,72 L54,80 L60,74 L66,80 L73,72 L80,78 L88,71 Q80,90 60,90 Q40,90 32,71 Z"
                    fill="url(#hw-carve-glow)"
                  />
                </>
              )}
              {faceStep === 1 && (
                <>
                  {/* Enchanted crescent eyes & starry grin */}
                  <path d="M34,52 Q43,40 52,52 Q43,48 34,52 Z" fill="url(#hw-carve-glow)" />
                  <path d="M68,52 Q77,40 86,52 Q77,48 68,52 Z" fill="url(#hw-carve-glow)" />
                  <circle cx="60" cy="61" r="4.5" fill="url(#hw-carve-glow)" />
                  <path d="M38,76 Q60,91 82,76 Q60,82 38,76 Z" fill="url(#hw-carve-glow)" />
                  <path d="M49,78 L52,85 L55,79 M65,79 L68,85 L71,78" stroke="#9a3412" strokeWidth="1.6" />
                </>
              )}
              {faceStep === 2 && (
                <>
                  {/* Friendly winking lantern face */}
                  <polygon points="34,56 48,43 51,57" fill="url(#hw-carve-glow)" />
                  <path d="M68,51 Q77,44 86,51" stroke={pal.core} strokeWidth="4" strokeLinecap="round" fill="none" />
                  <polygon points="60,56 55,64 65,64" fill="url(#hw-carve-glow)" />
                  <path d="M36,72 Q60,92 84,72 Q72,78 60,76 Q48,78 36,72 Z" fill="url(#hw-carve-glow)" />
                </>
              )}
            </g>
          </g>
        </svg>
      </div>

      {/* Tiny discrete broomstick-witch launch icon beside the diorama */}
      <div data-hotspot
        onClick={onLaunchWitch}
        className="-ml-3 mb-2 w-7 h-7 rounded-full border border-[var(--border-strong)] bg-[var(--bg-surface)]/80 flex items-center justify-center text-[var(--text-secondary)] hover:text-[var(--accent)] hover:border-[var(--accent)] transition-colors"
        style={{ color: pal.mid }}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2L14.5 9L21 9.5L16 14L17.5 21L12 17.2L6.5 21L8 14L3 9.5L9.5 9L12 2Z" />
        </svg>
      </div>
    </div>
  );
};
