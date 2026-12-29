import React, { useState } from 'react';
import { Lang } from '../../../../types';

/**
 * Tier 4 («Шедевр» / «Masterpiece») handcrafted interactive artwork for Sea:
 * "Azure Horizon" («Лазурный горизонт») — sunlit coastal sanctuary featuring a striped
 * cliffside lighthouse with sweeping beam, gently rocking sailboat, shimmering sun/moon water
 * reflection path, nautical rope & seashell corner swags, message in a sea-glass bottle,
 * pearl oyster & coral starfish, leaping dolphin pod, rising iridescent bubbles, and seagulls.
 *
 * 100% offline SVG + compositor-only CSS animations. Supports light & dark modes.
 */

export type SeaMood = 'azure' | 'sunset' | 'biolum';

export interface SeaMoodSpec {
  id: SeaMood;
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
  waveRgbDark: [string, string, string, string]; // 4 layers deep -> crest
  waveRgbLight: [string, string, string, string];
  foamRgbDark: string;
  foamRgbLight: string;
  mistRgbDark: string;
  mistRgbLight: string;
  ribbonRgbDark: string;
  ribbonRgbLight: string;
  beaconColor: string;
  lighthouseStripe: string;
  sailColor: string;
  dolphinFillDark: string;
  dolphinFillLight: string;
  dolphinBellyDark: string;
  dolphinBellyLight: string;
  dolphinRim: string;
  starfishColor: string;
  sprayColors: string[];
}

export const SEA_MOODS: Record<SeaMood, SeaMoodSpec> = {
  azure: {
    id: 'azure',
    labelRu: 'Лазурь',
    labelEn: 'Azure',
    core: '#f0f9ff',
    mid: '#38bdf8',
    glow: '#0284c7',
    accent: '#fde047',
    skyTopDark: 'rgba(14, 165, 233, 0.30)',
    skyTopLight: 'rgba(2, 132, 199, 0.16)',
    skyMidDark: 'rgba(56, 189, 248, 0.18)',
    skyMidLight: 'rgba(253, 224, 71, 0.14)',
    waveRgbDark: ['12, 74, 110', '3, 105, 161', '14, 165, 233', '56, 189, 248'],
    waveRgbLight: ['2, 132, 199', '14, 165, 233', '56, 189, 248', '125, 211, 252'],
    foamRgbDark: '224, 242, 254',
    foamRgbLight: '255, 255, 255',
    mistRgbDark: '125, 211, 252',
    mistRgbLight: '14, 116, 144',
    ribbonRgbDark: '224, 242, 254',
    ribbonRgbLight: '3, 105, 161',
    beaconColor: '#fef08a',
    lighthouseStripe: '#ef4444',
    sailColor: '#f8fafc',
    dolphinFillDark: '#38bdf8',
    dolphinFillLight: '#0c4a6e',
    dolphinBellyDark: '#e0f2fe',
    dolphinBellyLight: '#bae6fd',
    dolphinRim: '#f0f9ff',
    starfishColor: '#fb7185',
    sprayColors: ['#f0f9ff', '#bae6fd', '#38bdf8', '#fde047', '#ffffff'],
  },
  sunset: {
    id: 'sunset',
    labelRu: 'Закат',
    labelEn: 'Sunset',
    core: '#fff7ed',
    mid: '#fb923c',
    glow: '#e11d48',
    accent: '#fde047',
    skyTopDark: 'rgba(249, 115, 22, 0.30)',
    skyTopLight: 'rgba(234, 88, 12, 0.16)',
    skyMidDark: 'rgba(225, 29, 72, 0.24)',
    skyMidLight: 'rgba(244, 63, 94, 0.13)',
    waveRgbDark: ['49, 46, 129', '131, 24, 67', '194, 65, 12', '251, 146, 60'],
    waveRgbLight: ['109, 40, 217', '190, 24, 93', '234, 88, 12', '253, 186, 116'],
    foamRgbDark: '254, 243, 199',
    foamRgbLight: '255, 247, 237',
    mistRgbDark: '251, 146, 60',
    mistRgbLight: '154, 52, 18',
    ribbonRgbDark: '255, 237, 213',
    ribbonRgbLight: '159, 18, 57',
    beaconColor: '#fde68a',
    lighthouseStripe: '#be123c',
    sailColor: '#ffedd5',
    dolphinFillDark: '#64748b',
    dolphinFillLight: '#334155',
    dolphinBellyDark: '#fde68a',
    dolphinBellyLight: '#fef3c7',
    dolphinRim: '#fed7aa',
    starfishColor: '#f97316',
    sprayColors: ['#fff7ed', '#fdba74', '#fb7185', '#fde047', '#fed7aa'],
  },
  biolum: {
    id: 'biolum',
    labelRu: 'Сияние',
    labelEn: 'Biolum',
    core: '#ecfeff',
    mid: '#22d3ee',
    glow: '#06b6d4',
    accent: '#5eead4',
    skyTopDark: 'rgba(34, 211, 238, 0.26)',
    skyTopLight: 'rgba(6, 182, 212, 0.15)',
    skyMidDark: 'rgba(52, 211, 153, 0.22)',
    skyMidLight: 'rgba(13, 148, 136, 0.12)',
    waveRgbDark: ['15, 23, 42', '17, 94, 89', '6, 182, 212', '45, 212, 191'],
    waveRgbLight: ['19, 78, 74', '15, 118, 110', '8, 145, 178', '45, 212, 191'],
    foamRgbDark: '165, 243, 252',
    foamRgbLight: '204, 251, 241',
    mistRgbDark: '45, 212, 191',
    mistRgbLight: '15, 118, 110',
    ribbonRgbDark: '165, 243, 252',
    ribbonRgbLight: '17, 94, 89',
    beaconColor: '#67e8f9',
    lighthouseStripe: '#0d9488',
    sailColor: '#cffafe',
    dolphinFillDark: '#22d3ee',
    dolphinFillLight: '#0f766e',
    dolphinBellyDark: '#ccfbf1',
    dolphinBellyLight: '#a5f3fc',
    dolphinRim: '#ecfeff',
    starfishColor: '#2dd4bf',
    sprayColors: ['#ecfeff', '#67e8f9', '#2dd4bf', '#34d399', '#a5f3fc'],
  },
};

export const SEA_MOOD_ORDER: SeaMood[] = ['azure', 'sunset', 'biolum'];

/* Tiny shared 5-arm starfish SVG helper */
const StarfishIcon: React.FC<{
  x: number;
  y: number;
  r: number;
  rot?: number;
  fill: string;
  stroke?: string;
}> = ({ x, y, r, rot = 0, fill, stroke = '#fff7ed' }) => (
  <g transform={`translate(${x} ${y}) rotate(${rot})`}>
    <path
      d={`M0,${-r} L${r * 0.28},${-r * 0.3} L${r * 0.95},${-r * 0.3} L${r * 0.42},${r * 0.14} L${r * 0.62},${r * 0.85} L0,${r * 0.44} L${-r * 0.62},${r * 0.85} L${-r * 0.42},${r * 0.14} L${-r * 0.95},${-r * 0.3} L${-r * 0.28},${-r * 0.3} Z`}
      fill={fill}
      stroke={stroke}
      strokeWidth={Math.max(0.5, r * 0.08)}
      strokeLinejoin="round"
    />
    {[0, 72, 144, 216, 288].map((a) => (
      <circle
        key={a}
        cx={Math.sin((a * Math.PI) / 180) * r * 0.45}
        cy={-Math.cos((a * Math.PI) / 180) * r * 0.45}
        r={Math.max(0.6, r * 0.09)}
        fill="#fffbeb"
        opacity="0.72"
      />
    ))}
  </g>
);

/* Shared pixel anchor so backdrop aura/rays (z-[1]) and crisp celestial disc (z-[19]) share the exact same center */
const CELESTIAL_POS_CLASS = {
  day: 'top-[68px] right-4 sm:top-[132px] sm:right-14 w-16 h-16 sm:w-28 sm:h-28',
  sunset: 'top-[68px] right-4 sm:top-[136px] sm:right-14 w-16 h-16 sm:w-[7.5rem] sm:h-[7.5rem]',
};

const SeaCelestialDisc: React.FC<{
  mood: SeaMood;
  isDark: boolean;
}> = ({ mood, isDark }) => {
  const gradPrefix = isDark ? 'd' : 'l';
  return (
    <svg viewBox="0 0 120 120" className="w-full h-full overflow-visible" aria-hidden="true">
      <defs>
        <linearGradient id={`sea-fg-sun-${gradPrefix}`} x1="0.5" y1="0" x2="0.5" y2="1">
          <stop offset="0%" stopColor="#fffef5" />
          <stop offset="46%" stopColor={mood === 'sunset' ? '#fde047' : '#fef08a'} />
          <stop offset="100%" stopColor={mood === 'sunset' ? '#f97316' : '#f59e0b'} />
        </linearGradient>
        <radialGradient id={`sea-fg-moon-${gradPrefix}`} cx="34%" cy="30%" r="72%">
          <stop offset="0%" stopColor="#ffffff" />
          <stop offset="46%" stopColor="#e2e8f0" />
          <stop offset="80%" stopColor="#cbd5e1" />
          <stop offset="100%" stopColor="#94a3b8" />
        </radialGradient>
        <clipPath id={`sea-fg-moon-clip-${gradPrefix}`}>
          <circle cx="60" cy="60" r="42" />
        </clipPath>
      </defs>

      {mood === 'biolum' ? (
        /* Unmistakable sculpted silver Moon with craters, maria & crescent shadow */
        <g>
          <circle cx="60" cy="60" r="52" fill="#e2e8f0" opacity={isDark ? '0.14' : '0.18'} />
          <circle cx="60" cy="60" r="42" fill={`url(#sea-fg-moon-${gradPrefix})`} />
          <g clipPath={`url(#sea-fg-moon-clip-${gradPrefix})`}>
            {/* Lunar seas (maria) */}
            <ellipse cx="46" cy="46" rx="14" ry="10" transform="rotate(-18 46 46)" fill="#64748b" opacity="0.32" />
            <ellipse cx="70" cy="54" rx="12" ry="14" transform="rotate(14 70 54)" fill="#475569" opacity="0.28" />
            <ellipse cx="52" cy="76" rx="11" ry="7" transform="rotate(8 52 76)" fill="#64748b" opacity="0.28" />
            {/* Crisp shaded craters */}
            <circle cx="38" cy="64" r="6" fill="#64748b" opacity="0.28" stroke="#f8fafc" strokeOpacity="0.45" strokeWidth="1" />
            <circle cx="64" cy="78" r="4.5" fill="#475569" opacity="0.26" stroke="#f8fafc" strokeOpacity="0.36" strokeWidth="0.8" />
            <circle cx="60" cy="36" r="3.6" fill="#64748b" opacity="0.30" stroke="#f8fafc" strokeOpacity="0.35" strokeWidth="0.7" />
            <circle cx="46" cy="57" r="2.4" fill="#475569" opacity="0.24" />
            {/* Clear 3D waxing/waning crescent terminator shadow */}
            <circle cx="80" cy="58" r="40" fill={isDark ? '#0f172a' : '#334155'} opacity={isDark ? '0.52' : '0.26'} />
          </g>
          <circle cx="60" cy="60" r="42" fill="none" stroke="#f8fafc" strokeOpacity={isDark ? '0.58' : '0.72'} strokeWidth="1" />
        </g>
      ) : (
        /* Crisp radiant Sun (azure) / warm low Setting Sun with cloud wisps (sunset) */
        <g>
          <circle cx="60" cy="60" r="52" fill={mood === 'sunset' ? '#fb923c' : '#fde047'} opacity={isDark ? '0.20' : '0.22'} />
          <circle cx="60" cy="60" r={mood === 'sunset' ? '44' : '40'} fill={`url(#sea-fg-sun-${gradPrefix})`} />
          <circle cx="49" cy="48" r="12" fill="#ffffff" opacity="0.42" />
          {mood === 'sunset' && (
            <g opacity={isDark ? '0.68' : '0.55'}>
              <rect x="8" y="72" width="104" height="4.8" rx="2.4" fill="#e11d48" opacity="0.52" />
              <rect x="18" y="83" width="84" height="3.8" rx="1.9" fill="#9f1239" opacity="0.46" />
            </g>
          )}
          <circle
            cx="60"
            cy="60"
            r={mood === 'sunset' ? '44' : '40'}
            fill="none"
            stroke="#fffbeb"
            strokeOpacity={isDark ? '0.45' : '0.58'}
            strokeWidth="0.9"
          />
        </g>
      )}
    </svg>
  );
};

/* ───────── 1. Backdrop Layer (z-[1]): Coastal Sky, Center-Origin Sun Rays / Moon Aura, Cliffside Lighthouse, Sailboat & Water Reflection ───────── */

export const SeaMasterpieceBackdrop: React.FC<{
  mood: SeaMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  parallax: { x: number; y: number };
  rippleKey: number;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}> = ({ mood, themeMode, isAnimated, safeSpeed, parallax, rippleKey, hasSidebar, sidebarCollapsed }) => {
  const pal = SEA_MOODS[mood];
  const isDark = themeMode === 'dark';
  const sunPx = parallax.x * -10;
  const sunPy = parallax.y * -6;
  const cloudPx = parallax.x * -16;
  const shorePx = parallax.x * 7;
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';

  return (
    <div className="absolute inset-0 overflow-hidden pointer-events-none select-none">
      {/* Coastal sky wash */}
      <div
        className="absolute inset-0 transition-all duration-700"
        style={{
          background: [
            `radial-gradient(66% 54% at 80% 16%, ${isDark ? pal.skyTopDark : pal.skyTopLight} 0%, transparent 66%)`,
            `radial-gradient(56% 46% at 18% 22%, ${isDark ? pal.skyMidDark : pal.skyMidLight} 0%, transparent 64%)`,
            `radial-gradient(92% 36% at 50% 100%, ${isDark ? 'rgba(8, 28, 46, 0.62)' : 'rgba(224, 242, 254, 0.42)'} 0%, transparent 72%)`,
          ].join(', '),
        }}
      />

      {/* Coastal stars for Moonlit Bioluminescence or dark Sunset */}
      {isDark && (mood === 'biolum' || mood === 'sunset') && (
        <svg viewBox="0 0 1440 280" preserveAspectRatio="xMidYMin slice" className="absolute top-12 inset-x-0 w-full h-56" aria-hidden="true">
          {[
            [110, 42, 1.4, 0.72], [240, 88, 1.1, 0.55], [380, 34, 1.8, 0.85], [510, 74, 1.1, 0.6],
            [640, 26, 1.6, 0.82], [760, 82, 1.2, 0.64], [900, 38, 1.7, 0.88], [1030, 70, 1.0, 0.52],
            [175, 134, 1.2, 0.5], [445, 120, 1.0, 0.45], [705, 138, 1.3, 0.56], [965, 118, 1.1, 0.48],
          ].map(([cx, cy, r, op], i) => (
            <circle key={i} cx={cx} cy={cy} r={r} fill={mood === 'biolum' ? '#e0f2fe' : '#fff7ed'} opacity={mood === 'biolum' ? op : op * 0.65} />
          ))}
        </svg>
      )}

      {/* Ambient aura & center-origin volumetric rays behind cards — mathematically aligned with SeaCelestialDisc */}
      <div
        className={`absolute ${mood === 'sunset' ? CELESTIAL_POS_CLASS.sunset : CELESTIAL_POS_CLASS.day} transition-all duration-700 ease-out`}
        style={{ transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)` }}
      >
        <svg viewBox="0 0 300 300" className="w-full h-full overflow-visible" aria-hidden="true">
          <defs>
            <radialGradient id="sea-sun-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor={mood === 'sunset' ? '#fef08a' : '#fffbeb'} stopOpacity={isDark ? '0.88' : '0.80'} />
              <stop offset="28%" stopColor={mood === 'sunset' ? '#fb923c' : '#fde047'} stopOpacity={isDark ? '0.44' : '0.32'} />
              <stop offset="62%" stopColor={mood === 'sunset' ? '#e11d48' : '#38bdf8'} stopOpacity={isDark ? '0.16' : '0.10'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <linearGradient id="sea-sun-ray" x1="0.5" y1="0" x2="0.5" y2="1">
              <stop offset="0%" stopColor={mood === 'sunset' ? '#fde047' : '#fef9c3'} stopOpacity={isDark ? '0.30' : '0.26'} />
              <stop offset="45%" stopColor={mood === 'sunset' ? '#fb923c' : '#fde047'} stopOpacity={isDark ? '0.12' : '0.10'} />
              <stop offset="100%" stopColor={pal.core} stopOpacity="0" />
            </linearGradient>
            <radialGradient id="sea-moon-aura" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor="#f1f5f9" stopOpacity={isDark ? '0.68' : '0.52'} />
              <stop offset="32%" stopColor="#94a3b8" stopOpacity={isDark ? '0.26' : '0.18'} />
              <stop offset="68%" stopColor="#38bdf8" stopOpacity={isDark ? '0.10' : '0.06'} />
              <stop offset="100%" stopColor="#0f172a" stopOpacity="0" />
            </radialGradient>
          </defs>

          {mood === 'biolum' ? (
            <g>
              <circle
                cx="150"
                cy="150"
                r="290"
                fill="url(#sea-moon-aura)"
                className={isAnimated ? 'ms-sea-orb-breathe' : ''}
                style={{ animationDuration: isAnimated ? `${(8.2 / safeSpeed).toFixed(2)}s` : undefined }}
              />
              <circle cx="150" cy="150" r="158" fill="none" stroke="#e2e8f0" strokeOpacity={isDark ? '0.20' : '0.28'} strokeWidth="2.4" />
            </g>
          ) : (
            <g>
              {/* Soft volumetric sunbeams fanning directly FROM the exact center of the Sun (150, 150) */}
              <g
                className={isAnimated ? 'ms-ambient-sunbeam' : ''}
                style={{ transformOrigin: '150px 150px', animationDuration: isAnimated ? `${(12 / safeSpeed).toFixed(2)}s` : undefined }}
              >
                {[
                  { a: 16, w: 92, len: 1650, op: 0.9 },
                  { a: 42, w: 120, len: 2100, op: 0.85 },
                  { a: 68, w: 102, len: 1950, op: 0.72 },
                  { a: 96, w: 80, len: 1450, op: 0.52 },
                  { a: -18, w: 72, len: 1200, op: 0.45 },
                ].map((ray, i) => (
                  <g key={i} transform={`rotate(${ray.a} 150 150)`} opacity={ray.op}>
                    <polygon
                      points={`150,150 ${150 - ray.w},${150 + ray.len} ${150 + ray.w},${150 + ray.len}`}
                      fill="url(#sea-sun-ray)"
                    />
                  </g>
                ))}
              </g>
              <circle
                cx="150"
                cy="150"
                r={mood === 'sunset' ? '340' : '300'}
                fill="url(#sea-sun-aura)"
                className={isAnimated ? 'ms-sea-orb-breathe' : ''}
                style={{ animationDuration: isAnimated ? `${(7.0 / safeSpeed).toFixed(2)}s` : undefined }}
              />
            </g>
          )}

          {/* Drifting coastal clouds */}
          <g style={{ transform: `translate3d(${cloudPx.toFixed(1)}px, 0, 0)` }} opacity={isDark ? '0.36' : '0.60'}>
            <g className={isAnimated ? 'ms-sea-cloud-drift' : ''} style={{ animationDuration: isAnimated ? `${(25 / safeSpeed).toFixed(1)}s` : undefined }}>
              <path d="M-190,220 Q-120,185 -40,205 Q20,165 100,195 Q160,180 215,215 Q65,245 -190,220 Z" fill={pal.core} />
            </g>
          </g>
        </svg>
      </div>

      {/* Coastal Horizon: distant misty islands, shimmering sun/moon path & interactive ripple (sailboat & dolphins now animate directly on top of the real waves!) */}
      <div
        className={`hidden sm:block absolute inset-x-0 bottom-0 h-[184px] lg:h-[234px] ${leftOffset} transition-all duration-500 ease-out`}
        style={{ transform: `translate3d(${shorePx.toFixed(1)}px, 0, 0)` }}
      >
        <svg viewBox="0 0 1440 264" preserveAspectRatio="xMidYMax slice" className="w-full h-full overflow-visible" aria-hidden="true">
          {/* Distant misty coastal islands */}
          <path
            d="M0,186 Q160,152 340,174 Q510,162 670,184 L670,210 L0,210 Z"
            fill={isDark ? '#1e293b' : '#94a3b8'}
            opacity={isDark ? '0.46' : '0.24'}
          />
          <path
            d="M840,186 Q1020,154 1210,170 Q1350,158 1440,176 L1440,210 L840,210 Z"
            fill={isDark ? '#1e293b' : '#94a3b8'}
            opacity={isDark ? '0.42' : '0.22'}
          />

          {/* Shimmering vertical water reflection path under the sun/moon */}
          <g className={isAnimated ? 'ms-sea-glitter' : ''} opacity={isDark ? '0.52' : '0.62'}>
            <rect x="1080" y="186" width="120" height="3.2" rx="2" fill={pal.core} />
            <rect x="1062" y="196" width="156" height="3.8" rx="2" fill={pal.accent} opacity="0.72" />
            <rect x="1090" y="208" width="108" height="3.2" rx="2" fill={pal.core} />
            <rect x="1074" y="220" width="138" height="4" rx="2" fill={pal.mid} opacity="0.75" />
          </g>

          {/* Interactive concentric water ripple from horizon hotspot */}
          {rippleKey > 0 && (
            <g key={rippleKey} transform="translate(690 212)">
              <ellipse cx="0" cy="0" rx="34" ry="8" fill="none" stroke={pal.core} strokeWidth="2.4" className={isAnimated ? 'ms-sea-ripple' : ''} />
              <ellipse cx="0" cy="0" rx="18" ry="4.5" fill="none" stroke={pal.mid} strokeWidth="1.8" className={isAnimated ? 'ms-sea-ripple' : ''} style={{ animationDelay: '0.16s' }} />
            </g>
          )}
        </svg>
      </div>
    </div>
  );
};

/* ───────── 2. Corner Nautical Rope & Seashell Swags + Interactive Hanging Charms ───────── */

const NauticalSwagCorner: React.FC<{
  pal: SeaMoodSpec;
  isDark: boolean;
  flipX?: boolean;
}> = ({ pal, isDark, flipX = false }) => {
  const rope = isDark ? '#cbd5e1' : '#78350f';
  return (
    <svg
      viewBox="0 0 230 185"
      fill="none"
      className="w-full h-full pointer-events-none"
      style={{ transform: flipX ? 'scaleX(-1)' : undefined }}
      aria-hidden="true"
    >
      {/* Draped braided nautical rope */}
      <path d="M0,12 C64,34 136,38 218,16" stroke={rope} strokeWidth="2.6" strokeDasharray="6 3" strokeLinecap="round" opacity="0.72" />
      <path d="M10,0 C16,58 24,114 12,166" stroke={rope} strokeWidth="2.2" strokeLinecap="round" opacity="0.65" />
      {/* Subtle draped net arcs */}
      <path d="M0,12 Q42,46 86,28 Q132,52 178,24" stroke={pal.core} strokeOpacity={isDark ? '0.26' : '0.34'} strokeWidth="1" fill="none" />

      {/* Coral sprig */}
      <g transform="translate(152 24)" stroke={pal.starfishColor} strokeWidth="2.2" strokeLinecap="round" opacity="0.88">
        <path d="M0,18 L0,2 M0,12 L-8,4 M0,9 L9,2 M-4,8 L-10,12" />
      </g>
      {/* Corner Starfish */}
      <StarfishIcon x={44} y={28} r={14} rot={-18} fill={pal.starfishColor} stroke={pal.core} />
      <StarfishIcon x={18} y={96} r={10} rot={24} fill={pal.accent} stroke={isDark ? '#fffbeb' : '#92400e'} />
      {/* Scallop shell */}
      <g transform="translate(106 32) rotate(12)">
        <path d="M-11,4 C-11,-10 11,-10 11,4 L6,11 L-6,11 Z" fill={pal.core} stroke={pal.mid} strokeWidth="1" />
        <path d="M0,10 L0,-6 M-4,10 L-7,-3 M4,10 L7,-3" stroke={pal.mid} strokeWidth="0.8" opacity="0.65" />
      </g>
      {/* Tiny glass float bead */}
      <circle cx="76" cy="28" r="5" fill={pal.mid} fillOpacity="0.65" stroke={pal.core} strokeWidth="0.8" />
    </svg>
  );
};

export const SeaInteractiveMargins: React.FC<{
  mood: SeaMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  parallax?: { x: number; y: number };
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  lang: Lang;
  onSeaCharmBurst: (e: React.MouseEvent<HTMLElement>, color: string) => void;
  onSummonDolphins: (e: React.MouseEvent<HTMLElement>) => void;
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
  onSeaCharmBurst,
  onSummonDolphins,
}) => {
  const pal = SEA_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [swingKeys, setSwingKeys] = useState<[number, number, number]>([0, 0, 0]);
  const leftOffset = !hasSidebar ? 'left-0' : sidebarCollapsed ? 'left-0 lg:left-[4.25rem]' : 'left-0 lg:left-[15.5rem]';
  const sunPx = parallax.x * -10;
  const sunPy = parallax.y * -6;

  const triggerSwing = (idx: 0 | 1 | 2, e: React.MouseEvent<HTMLElement>, color: string) => {
    setSwingKeys((prev) => {
      const next = [...prev] as [number, number, number];
      next[idx] = prev[idx] + 1;
      return next;
    });
    onSeaCharmBurst(e, color);
  };

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[2] lg:z-[19] select-none transition-opacity duration-300"
      style={{ opacity: Math.min(1, opacityScale * 1.06) }}
    >
      {/* Crisp unblurred Moon (with craters & crescent shadow) or Sun/Setting Sun right at the ray origin in the open right sky */}
      <div
        className={`pointer-events-none absolute ${
          mood === 'sunset' ? CELESTIAL_POS_CLASS.sunset : CELESTIAL_POS_CLASS.day
        } transition-all duration-700 ease-out`}
        style={{
          transform: `translate3d(${sunPx.toFixed(1)}px, ${sunPy.toFixed(1)}px, 0)`,
          opacity: isDark ? 0.92 : 0.88,
        }}
      >
        <SeaCelestialDisc mood={mood} isDark={isDark} />
      </div>
      {/* Top-Left Nautical Swag + Hanging Sea-Glass Lantern & Brass Anchor */}
      <div className={`absolute top-12 ${leftOffset} w-40 h-36 sm:w-52 sm:h-44 transition-all duration-300`}>
        <NauticalSwagCorner pal={pal} isDark={isDark} />

        {/* Hanging glowing sea-glass float */}
        <div data-hotspot
          onClick={(e) => triggerSwing(0, e, pal.mid)}
          className="absolute left-[52px] sm:left-[68px] top-[18px] rounded-full"
        >
          <div
            key={swingKeys[0]}
            className={swingKeys[0] > 0 && isAnimated ? 'ms-sea-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDuration: isAnimated ? `${(6.1 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="32" height="66" viewBox="-16 0 32 66" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="26" stroke={pal.core} strokeOpacity="0.65" strokeWidth="1" strokeDasharray="2 2" />
              <circle cx="0" cy="40" r="12" fill={pal.mid} fillOpacity="0.28" />
              <circle cx="0" cy="40" r="9.5" fill={pal.mid} fillOpacity="0.72" stroke={pal.core} strokeWidth="1" />
              <path d="M-8,36 Q0,44 8,36 M-8,44 Q0,36 8,44" stroke={pal.core} strokeOpacity="0.58" strokeWidth="0.85" />
              <circle cx="-3" cy="36" r="2.2" fill="#ffffff" opacity="0.78" />
            </svg>
          </div>
        </div>

        {/* Hanging miniature brass anchor (tucked cleanly in top margin) */}
        <div data-hotspot
          onClick={(e) => triggerSwing(1, e, pal.accent)}
          className="hidden sm:block absolute left-[138px] top-[14px] rounded-full"
        >
          <div
            key={swingKeys[1]}
            className={swingKeys[1] > 0 && isAnimated ? 'ms-sea-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-1.5s', animationDuration: isAnimated ? `${(6.7 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="28" height="46" viewBox="-14 0 28 46" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="14" stroke={pal.accent} strokeOpacity="0.68" strokeWidth="1" />
              <g transform="translate(0 28) scale(0.86)" stroke={isDark ? '#fde047' : '#b45309'} strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round">
                <circle cx="0" cy="-12" r="3" />
                <line x1="0" y1="-9" x2="0" y2="11" />
                <line x1="-6" y1="-3" x2="6" y2="-3" />
                <path d="M-9,4 C-9,11 0,13 0,11 C0,13 9,11 9,4" fill="none" />
              </g>
            </svg>
          </div>
        </div>
      </div>

      {/* Top-Right Nautical Swag + Hanging Nautilus / Spiral Shell */}
      <div className="absolute top-12 right-0 w-36 h-32 sm:w-48 sm:h-40">
        <NauticalSwagCorner pal={pal} isDark={isDark} flipX />
        <div data-hotspot
          onClick={(e) => triggerSwing(2, e, pal.starfishColor)}
          className="hidden sm:block absolute right-[72px] top-[20px] rounded-full"
        >
          <div
            key={swingKeys[2]}
            className={swingKeys[2] > 0 && isAnimated ? 'ms-sea-charm-swing' : isAnimated ? 'ms-bauble-sway' : ''}
            style={{ transformOrigin: 'top center', animationDelay: '-0.8s', animationDuration: isAnimated ? `${(5.9 / safeSpeed).toFixed(2)}s` : undefined }}
          >
            <svg width="30" height="64" viewBox="-15 0 30 64" fill="none" className="overflow-visible">
              <line x1="0" y1="0" x2="0" y2="25" stroke={pal.core} strokeOpacity="0.65" strokeWidth="1" />
              <g transform="translate(0 40)">
                <path d="M0,-13 C9,-11 12,0 6,10 L0,15 L-6,10 C-12,0 -9,-11 0,-13 Z" fill={pal.core} stroke={pal.starfishColor} strokeWidth="1.2" />
                <path d="M-4,-6 Q0,-2 5,-5 M-6,1 Q0,5 6,1" stroke={pal.starfishColor} strokeWidth="0.9" opacity="0.7" />
              </g>
            </svg>
          </div>
        </div>
      </div>

      {/* Hidden Ocean Horizon Hotspot -> launches leaping dolphin pod + splash ripple */}
      <div data-hotspot
        onClick={onSummonDolphins}
        className="hidden lg:block absolute bottom-[24px] left-[45%] w-40 h-16 rounded-full"
      />
    </div>
  );
};

/* ───────── 3. Bottom-Right Signature Diorama (z-[22]): Message Bottle, Miniature Lighthouse, Pearl Oyster & Star ───────── */

export const SeaMasterpieceDiorama: React.FC<{
  mood: SeaMood;
  themeMode: 'light' | 'dark';
  isAnimated: boolean;
  safeSpeed: number;
  lang: Lang;
  onCycleMood: (e: React.MouseEvent<HTMLElement>) => void;
  onPopBottle: (e: React.MouseEvent<HTMLElement>) => void;
  onSeaBreeze: () => void;
  onSummonDolphins: (e: React.MouseEvent<HTMLElement>) => void;
}> = ({ mood, themeMode, isAnimated, safeSpeed, lang, onCycleMood, onPopBottle, onSeaBreeze, onSummonDolphins }) => {
  const pal = SEA_MOODS[mood];
  const isDark = themeMode === 'dark';
  const [bottleKey, setBottleKey] = useState(0);
  const [shellKey, setShellKey] = useState(0);

  return (
    <div className="flex items-end gap-1.5 sm:gap-2.5 select-none">
      {/* Message in a Corked Sea-Glass Bottle (hidden on narrow phones) */}
      <div data-hotspot
        onClick={(e) => {
          setBottleKey((k) => k + 1);
          onPopBottle(e);
        }}
        className="hidden sm:block group rounded-lg"
      >
        <div key={bottleKey} className={bottleKey > 0 && isAnimated ? 'ms-sea-hop' : isAnimated ? 'ms-sea-boat-bob' : ''} style={{ animationDuration: isAnimated ? `${(4.8 / safeSpeed).toFixed(2)}s` : undefined }}>
          <svg width="46" height="60" viewBox="0 0 46 60" fill="none" className="overflow-visible transition-transform duration-300 group-hover:scale-105">
            {/* Cork */}
            <rect x="19" y="8" width="8" height="8" rx="1.5" fill="#b45309" stroke="#78350f" strokeWidth="0.9" />
            {/* Glass neck & body */}
            <path
              d="M18,16 L28,16 L28,24 L36,34 L36,50 C36,54 31,56 23,56 C15,56 10,54 10,50 L10,34 L18,24 Z"
              fill={pal.mid}
              fillOpacity={isDark ? '0.42' : '0.36'}
              stroke={isDark ? pal.core : pal.glow}
              strokeWidth="1.4"
            />
            {/* Rolled parchment scroll inside */}
            <g transform="translate(23 41) rotate(-18)">
              <rect x="-5" y="-11" width="10" height="22" rx="2.5" fill="#fef3c7" stroke="#d97706" strokeWidth="0.8" />
              <line x1="-5" y1="0" x2="5" y2="0" stroke={pal.lighthouseStripe} strokeWidth="2" />
            </g>
            {/* Glass specular highlight */}
            <path d="M14,36 L14,49" stroke="#ffffff" strokeWidth="2" strokeLinecap="round" opacity="0.65" />
          </svg>
        </div>
      </div>

      {/* Centerpiece: Handcrafted Miniature Striped Lighthouse on Coastal Rock (click cycles mood!) */}
      <div data-hotspot
        onClick={onCycleMood}
        className="group rounded-xl"
      >
        <svg width="112" height="128" viewBox="0 0 112 128" fill="none" className="w-[58px] h-[66px] sm:w-[112px] sm:h-[128px] overflow-visible transition-transform duration-300 group-hover:scale-105">
          <defs>
            <radialGradient id="sea-diorama-glow" cx="50%" cy="28%" r="54%">
              <stop offset="0%" stopColor={pal.beaconColor} stopOpacity={isDark ? '0.46' : '0.32'} />
              <stop offset="60%" stopColor={pal.mid} stopOpacity={isDark ? '0.18' : '0.10'} />
              <stop offset="100%" stopColor={pal.glow} stopOpacity="0" />
            </radialGradient>
            <linearGradient id="sea-rock-grad" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor={isDark ? '#475569' : '#64748b'} />
              <stop offset="100%" stopColor={isDark ? '#1e293b' : '#334155'} />
            </linearGradient>
          </defs>

          {/* Beacon glow halo */}
          <circle cx="56" cy="34" r="46" fill="url(#sea-diorama-glow)" className={isAnimated ? 'ms-sea-beacon-pulse' : ''} />

          {/* Twin soft light rays peeking left & right */}
          <g className={isAnimated ? 'ms-sea-beacon-pulse' : ''} opacity={isDark ? '0.52' : '0.34'}>
            <polygon points="56,30 -6,12 -6,48 56,38" fill={pal.beaconColor} />
            <polygon points="56,30 118,12 118,48 56,38" fill={pal.beaconColor} />
          </g>

          {/* Coastal rock base with foam wash */}
          <ellipse cx="56" cy="119" rx="46" ry="7" fill={pal.mid} opacity="0.28" />
          <path d="M12,118 Q24,96 42,98 Q56,92 74,98 Q92,98 100,118 Z" fill="url(#sea-rock-grad)" stroke={isDark ? '#64748b' : '#1e293b'} strokeWidth="1" />

          {/* Striped Lighthouse Tower */}
          <polygon points="36,102 44,44 68,44 76,102" fill="#f8fafc" stroke={isDark ? '#94a3b8' : '#475569'} strokeWidth="1.2" />
          {/* Three classic stripes */}
          <polygon points="38.5,86 73.5,86 71.5,72 40.5,72" fill={pal.lighthouseStripe} />
          <polygon points="41.5,60 70.5,60 69,48 43,48" fill={pal.lighthouseStripe} />
          {/* Tiny arched doorway & round porthole */}
          <path d="M51,102 L51,92 C51,88 61,88 61,92 L61,102 Z" fill={isDark ? '#1e293b' : '#334155'} />
          <circle cx="56" cy="66" r="3.4" fill={pal.beaconColor} stroke={isDark ? '#334155' : '#475569'} strokeWidth="1" />

          {/* Gallery railing & lantern room */}
          <rect x="38" y="40" width="36" height="5" rx="1.5" fill={isDark ? '#1e293b' : '#334155'} />
          <rect x="46" y="24" width="20" height="16" rx="2" fill={pal.beaconColor} stroke={isDark ? '#f8fafc' : '#334155'} strokeWidth="1.3" />
          <line x1="56" y1="24" x2="56" y2="40" stroke={isDark ? '#94a3b8' : '#475569'} strokeWidth="0.9" opacity="0.65" />
          {/* Dome roof & lightning finial */}
          <path d="M42,24 Q56,4 70,24 Z" fill={pal.lighthouseStripe} stroke={isDark ? '#f8fafc' : '#334155'} strokeWidth="1" />
          <line x1="56" y1="10" x2="56" y2="3" stroke={pal.accent} strokeWidth="2" strokeLinecap="round" />
          <circle cx="56" cy="3" r="2.5" fill={pal.core} />

          {/* Little starfish perched on the rock */}
          <StarfishIcon x={28} y={110} r={8} rot={-14} fill={pal.starfishColor} stroke={pal.core} />
        </svg>
      </div>

      {/* Open Pearl Oyster Shell (click unleashes Sea Breeze & Bubble Cascade!) */}
      <div data-hotspot
        onClick={() => {
          setShellKey((k) => k + 1);
          onSeaBreeze();
        }}
        className="group rounded-lg mb-0.5"
      >
        <div key={shellKey} className={shellKey > 0 && isAnimated ? 'ms-sea-hop' : ''}>
          <svg width="56" height="54" viewBox="0 0 56 54" fill="none" className="w-[32px] h-[30px] sm:w-[56px] sm:h-[54px] overflow-visible transition-transform duration-300 group-hover:scale-110">
            {/* Soft aura behind pearl */}
            <circle cx="28" cy="30" r="18" fill={pal.core} opacity={isDark ? '0.22' : '0.16'} />
            {/* Open upper scalloped lid */}
            <path d="M8,32 C6,10 50,10 48,32 Q28,36 8,32 Z" fill={pal.core} stroke={pal.mid} strokeWidth="1.3" />
            <path d="M28,32 L28,14 M19,31 L15,17 M37,31 L41,17" stroke={pal.mid} strokeWidth="1" opacity="0.58" />
            {/* Lower cradle */}
            <path d="M6,34 Q28,50 50,34 Q28,28 6,34 Z" fill={pal.mid} fillOpacity={isDark ? '0.72' : '0.64'} stroke={pal.core} strokeWidth="1.2" />
            {/* Luminous glowing pearl */}
            <circle cx="28" cy="30" r="8" fill="#ffffff" stroke={pal.accent} strokeWidth="1" />
            <circle cx="25" cy="27" r="2.6" fill={pal.core} />
          </svg>
        </div>
      </div>

      {/* Discrete Star Button -> summons leaping dolphin pod + ripple */}
      <div data-hotspot
        onClick={onSummonDolphins}
        className="w-6 h-6 sm:w-7 sm:h-7 rounded-full flex items-center justify-center mb-1.5 border transition-transform duration-200 hover:scale-110 active:scale-95"
        style={{
          background: isDark ? 'rgba(12, 34, 54, 0.72)' : 'rgba(255, 255, 255, 0.84)',
          borderColor: `${pal.mid}80`,
          color: isDark ? pal.core : pal.glow,
        }}
      >
        <svg viewBox="0 0 24 24" className="w-3.5 h-3.5" fill="currentColor" aria-hidden="true">
          <path d="M12 2l2.1 6.4L20.5 10l-6.4 1.6L12 18l-2.1-6.4L3.5 10l6.4-1.6L12 2z" />
        </svg>
      </div>
    </div>
  );
};
