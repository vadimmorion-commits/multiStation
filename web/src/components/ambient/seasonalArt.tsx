import React, { useId } from 'react';
import { AmbientStyleMode } from '../../types';

/**
 * Handcrafted offline-safe SVG artwork for MultiStation's 4 seasonal themes:
 * - march8    (8 March: swaying tulips, mimosa sprigs & warm spring sun)
 * - halloween (Halloween: spiderwebs, harvest moon, glowing jack-o'-lantern & ghosts)
 * - autumn    (Autumn: broadleaf/birch, lobed oak & classic 5-point maple leaves + acorns)
 * - sea       (Sea: glowing sun with descending rays, gulls, shells, lighthouse & waves)
 */

/** Свои id градиентов у каждого экземпляра рисунка: два одинаковых на странице не мешают друг другу. */
const useArtId = () => `ms-${useId().replace(/[^\w-]/g, '')}`;

export type SeasonalTheme = 'march8' | 'halloween' | 'autumn' | 'sea';

/* ───────── Shared Authentic Botanical Leaf Paths (centered ~0,0) ───────── */

/** Organic sugar/Norway maple leaf with softly curved sinuses, tapered lobes & curved petiole */
export const MAPLE_LEAF_PATH =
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

/** Asymmetrical deeply-lobed English oak leaf (Quercus robur) tapering toward the base */
export const OAK_LEAF_PATH =
  'M-0.2,13.8 C-0.1,11.6 0.0,9.8 0.0,8.2 ' +
  'C-2.2,7.8 -3.4,6.4 -2.8,5.1 C-4.8,4.6 -5.8,3.0 -4.8,1.5 ' +
  'C-7.2,0.8 -7.8,-1.6 -5.8,-2.8 C-8.2,-3.9 -8.0,-6.8 -5.4,-7.6 ' +
  'C-6.6,-9.6 -5.0,-11.6 -2.8,-11.1 C-2.2,-13.2 0.2,-13.8 1.8,-12.6 ' +
  'C3.8,-12.8 5.2,-11.0 4.4,-9.0 C7.0,-8.5 7.8,-5.8 5.8,-4.3 ' +
  'C7.8,-3.1 7.4,-0.4 4.8,0.4 C6.0,1.9 5.2,3.9 3.2,4.6 ' +
  'C3.8,6.2 2.4,7.6 0.6,8.2 C0.6,10.0 0.7,11.8 0.8,13.8 Z';

/** Natural ovate birch/broadleaf with subtly serrated edges, tapered apex & curved stem */
export const BROADLEAF_PATH =
  'M-0.6,13.6 C-0.1,11.0 0.0,9.2 0.0,7.5 ' +
  'C-2.5,7.3 -4.6,6.0 -5.6,4.5 C-5.1,4.1 -5.2,3.4 -6.0,3.1 ' +
  'C-6.8,1.7 -7.0,0.0 -6.4,-1.4 C-5.8,-1.8 -5.7,-2.5 -6.3,-2.9 ' +
  'C-5.7,-4.6 -4.6,-6.2 -3.3,-7.4 C-2.7,-7.6 -2.4,-8.2 -2.6,-8.8 ' +
  'C-1.5,-10.3 -0.5,-11.9 0.0,-13.6 ' +
  'C0.6,-11.9 1.6,-10.3 2.7,-8.7 C2.4,-8.1 2.7,-7.5 3.4,-7.3 ' +
  'C4.8,-6.0 5.8,-4.4 6.4,-2.8 C5.8,-2.4 5.8,-1.7 6.5,-1.2 ' +
  'C7.1,0.3 6.8,1.9 6.0,3.2 C5.3,3.5 5.2,4.2 5.7,4.6 ' +
  'C4.5,6.1 2.5,7.3 0.7,7.5 C0.6,9.4 0.5,11.4 0.2,13.6 Z';

/** Botanical venation lines matching each organic leaf silhouette */
export const MAPLE_VEIN_PATHS = [
  'M0.2,6.2 Q-0.1,-3.8 0,-12.2',
  'M0.1,4.4 Q-4.6,-1.6 -10.8,-3.1',
  'M0.1,4.4 Q4.6,-1.6 10.8,-3.1',
  'M0,5.2 Q-5.2,3.4 -10.2,3.1',
  'M0.2,5.2 Q5.2,3.4 10.2,3.1',
  'M0,-2.4 Q-3.2,-5.2 -6.2,-7.6',
  'M0,-2.4 Q3.2,-5.2 6.2,-7.6',
];

export const OAK_VEIN_PATHS = [
  'M0.2,8.4 Q-0.6,-1.8 0.4,-11.8',
  'M0.1,5.2 Q-2.2,3.8 -3.6,2.2',
  'M0.1,2.6 Q2.6,1.4 4.2,-0.6',
  'M0.0,0.4 Q-3.2,-0.9 -5.2,-2.2',
  'M0.1,-1.8 Q3.2,-3.2 5.4,-5.4',
  'M0.2,-4.4 Q-2.8,-5.8 -4.8,-7.2',
  'M0.2,-6.8 Q2.2,-8.2 3.8,-9.8',
];

export const BROAD_VEIN_PATHS = [
  'M0.2,7.6 Q-0.4,-1.8 0,-12.2',
  'M0.1,4.8 Q-2.6,3.4 -4.5,1.8',
  'M0.1,4.0 Q2.6,2.6 4.6,0.9',
  'M0.0,1.6 Q-2.8,-0.2 -4.9,-2.2',
  'M0.0,0.6 Q2.8,-1.2 4.9,-3.2',
  'M-0.1,-2.2 Q-2.0,-4.0 -3.4,-5.8',
  'M-0.1,-3.2 Q2.0,-4.8 3.5,-6.4',
];

const LeafVeins: React.FC<{ kind: 'maple' | 'oak' | 'broad'; stroke?: string; opacity?: number }> = ({
  kind,
  stroke = 'currentColor',
  opacity = 0.52,
}) => {
  const paths = kind === 'maple' ? MAPLE_VEIN_PATHS : kind === 'oak' ? OAK_VEIN_PATHS : BROAD_VEIN_PATHS;
  return (
    <g stroke={stroke} fill="none" strokeLinecap="round" opacity={opacity}>
      {paths.map((d, i) => (
        <path key={i} d={d} strokeWidth={i === 0 ? 0.52 : 0.34} />
      ))}
    </g>
  );
};

/** Clean curved tulip flower cup drawn upright around (0,0) */
const TulipCup: React.FC<{
  scale?: number;
  fill?: string;
  fillOpacity?: number;
  stroke?: string;
  strokeWidth?: number;
}> = ({ scale = 1, fill = 'currentColor', fillOpacity = 0.14, stroke = 'currentColor', strokeWidth = 1.1 }) => (
  <g transform={`scale(${scale})`} stroke={stroke} strokeWidth={strokeWidth} strokeLinejoin="round" strokeLinecap="round">
    {/* Rear inner petal */}
    <path d="M-4,-4 C-4,-11 -1,-16 0,-17 C1,-16 4,-11 4,-4 Z" fill={fill} fillOpacity={fillOpacity * 0.85} />
    {/* Left cupped petal */}
    <path d="M0,4 C-8,4 -11,-5 -9,-13 C-4,-11 -1,-4 0,4 Z" fill={fill} fillOpacity={fillOpacity} />
    {/* Right cupped petal */}
    <path d="M0,4 C8,4 11,-5 9,-13 C4,-11 1,-4 0,4 Z" fill={fill} fillOpacity={fillOpacity} />
    {/* Soft front center petal highlight */}
    <path d="M-4.5,-2 C-2,-8 2,-8 4.5,-2 C3.5,3 1.5,4 0,4 C-1.5,4 -3.5,3 -4.5,-2 Z" fill={fill} fillOpacity={fillOpacity * 1.15} />
  </g>
);

/** Crisp geometric spiderweb quadrant anchored at (0,0) */
const SpiderWebCorner: React.FC<{ size?: number }> = ({ size = 220 }) => {
  const spokes = [6, 20, 35, 50, 66, 82];
  const rings = [34, 68, 104, 144, 184];
  return (
    <g stroke="currentColor" fill="none" strokeLinecap="round">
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
            opacity="0.7"
          />
        );
      })}
      {rings.map((r, rIdx) => {
        let d = '';
        for (let i = 0; i < spokes.length - 1; i += 1) {
          const a1 = (spokes[i] * Math.PI) / 180;
          const a2 = (spokes[i + 1] * Math.PI) / 180;
          const am = ((spokes[i] + spokes[i + 1]) * 0.5 * Math.PI) / 180;
          const x1 = Math.cos(a1) * r;
          const y1 = Math.sin(a1) * r;
          const x2 = Math.cos(a2) * r;
          const y2 = Math.sin(a2) * r;
          // Inward silk sag for authentic spiderweb feel
          const cx = Math.cos(am) * (r * 0.87);
          const cy = Math.sin(am) * (r * 0.87);
          d += `${i === 0 ? `M${x1.toFixed(1)},${y1.toFixed(1)}` : ''} Q${cx.toFixed(1)},${cy.toFixed(1)} ${x2.toFixed(1)},${y2.toFixed(1)} `;
        }
        return <path key={r} d={d} strokeWidth={rIdx % 2 === 0 ? 0.95 : 0.72} opacity={0.78 - rIdx * 0.08} />;
      })}
    </g>
  );
};

/* ───────── 1. VERTICAL SIDE STRIPS (Engraving style) ───────── */

export const SeasonalSideStrip: React.FC<{
  theme: SeasonalTheme;
  className?: string;
  isAnimated?: boolean;
  safeSpeed?: number;
}> = ({ theme, className = '', isAnimated = false, safeSpeed = 1 }) => {
  if (theme === 'march8') {
    const swayStyle = isAnimated ? { animationDuration: `${(6.8 / safeSpeed).toFixed(2)}s` } : undefined;
    return (
      <svg
        viewBox="0 0 46 340"
        fill="none"
        stroke="currentColor"
        strokeWidth="0.95"
        strokeLinecap="round"
        strokeLinejoin="round"
        className={`${className} ${isAnimated ? 'ms-ambient-botanical-sway' : ''}`}
        style={swayStyle}
        preserveAspectRatio="xMidYMid slice"
        aria-hidden="true"
      >
        <path d="M23 340 Q18 240 24 148 Q28 74 22 0" opacity="0.72" />
        {/* Alternating tulip buds & mimosa puffs */}
        {[46, 118, 190, 262].map((y, idx) =>
          idx % 2 === 0 ? (
            <g key={y} transform={`translate(23 ${y}) rotate(${idx === 0 ? -18 : 16})`}>
              <path d="M0 14 Q-10 4 -12 -6" strokeWidth="0.85" opacity="0.58" />
              <g transform="translate(0 -4)">
                <TulipCup scale={0.72} fillOpacity={0.12} strokeWidth={0.95} />
              </g>
            </g>
          ) : (
            <g key={y} transform={`translate(22 ${y})`}>
              <path d="M0 8 L12 -6" strokeWidth="0.8" opacity="0.55" />
              {[
                [12, -8, 2.2],
                [16, -3, 1.9],
                [8, -11, 1.8],
                [14, -13, 1.7],
              ].map(([cx, cy, r], i) => (
                <circle key={i} cx={cx} cy={cy} r={r} fill="currentColor" fillOpacity="0.45" stroke="none" />
              ))}
              <path d="M0 12 Q-12 6 -16 -4 Q-6 -1 0 12 Z" fill="currentColor" fillOpacity="0.06" opacity="0.65" />
            </g>
          )
        )}
      </svg>
    );
  }

  if (theme === 'halloween') {
    return (
      <svg
        viewBox="0 0 42 340"
        fill="none"
        stroke="currentColor"
        strokeWidth="0.95"
        strokeLinecap="round"
        strokeLinejoin="round"
        className={className}
        preserveAspectRatio="xMidYMid slice"
        aria-hidden="true"
      >
        <path d="M20 0 Q14 82 22 172 Q28 256 18 340" opacity="0.65" />
        {/* Bare gnarled side twigs */}
        <path d="M18 68 L32 48 M26 56 L36 52" opacity="0.55" />
        <path d="M21 158 L7 136 M12 144 L4 146" opacity="0.55" />
        <path d="M23 238 L35 218 M30 226 L38 230" opacity="0.55" />
        {/* Small dangling diamond charm & tiny hanging spider */}
        <line x1="28" y1="53" x2="28" y2="86" strokeDasharray="2 3" opacity="0.48" />
        <circle cx="28" cy="89" r="3" fill="currentColor" fillOpacity="0.6" stroke="none" />
        <path d="M25 87 L22 85 M31 87 L34 85 M25 90 L22 92 M31 90 L34 92" strokeWidth="0.7" opacity="0.65" />
        {/* Tiny crescent moon accent */}
        <path d="M12 204 A7 7 0 1 0 19 214 A5.5 5.5 0 1 1 12 204 Z" fill="currentColor" fillOpacity="0.18" strokeWidth="0.85" opacity="0.8" />
      </svg>
    );
  }

  if (theme === 'autumn') {
    const swayStyle = isAnimated ? { animationDuration: `${(7.8 / safeSpeed).toFixed(2)}s` } : undefined;
    return (
      <svg
        viewBox="0 0 46 340"
        fill="none"
        stroke="currentColor"
        strokeWidth="0.95"
        strokeLinecap="round"
        strokeLinejoin="round"
        className={`${className} ${isAnimated ? 'ms-ambient-botanical-sway' : ''}`}
        style={swayStyle}
        preserveAspectRatio="xMidYMid slice"
        aria-hidden="true"
      >
        <path d="M23 0 Q17 88 25 174 Q30 262 21 340" opacity="0.62" />
        {[
          { y: 46, kind: 'maple' as const, rot: -22, tx: 18 },
          { y: 122, kind: 'oak' as const, rot: 26, tx: 27 },
          { y: 198, kind: 'broad' as const, rot: -28, tx: 19 },
          { y: 274, kind: 'maple' as const, rot: 18, tx: 26 },
        ].map((item) => (
          <g key={item.y} transform={`translate(${item.tx} ${item.y}) rotate(${item.rot})`}>
            <path
              d={item.kind === 'maple' ? MAPLE_LEAF_PATH : item.kind === 'oak' ? OAK_LEAF_PATH : BROADLEAF_PATH}
              fill="currentColor"
              fillOpacity="0.08"
              opacity="0.86"
            />
            <LeafVeins kind={item.kind} opacity={0.48} />
          </g>
        ))}
      </svg>
    );
  }

  // sea: delicate vertical nautical wave & shell border
  return (
    <svg
      viewBox="0 0 42 340"
      fill="none"
      stroke="currentColor"
      strokeWidth="0.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      <path d="M14 0 C22 28, 6 56, 14 84 C22 112, 6 140, 14 168 C22 196, 6 224, 14 252 C22 280, 6 308, 14 340" opacity="0.58" />
      <path d="M24 0 C32 28, 16 56, 24 84 C32 112, 16 140, 24 168 C32 196, 16 224, 24 252 C32 280, 16 308, 24 340" strokeDasharray="3 6" opacity="0.38" />
      {[56, 168, 280].map((y) => (
        <g key={y} transform={`translate(21 ${y})`} opacity="0.72">
          <path d="M-8 4 C-8 -6 8 -6 8 4 L0 8 Z" />
          <line x1="0" y1="8" x2="0" y2="-3" strokeWidth="0.65" />
          <line x1="0" y1="8" x2="-4" y2="-1" strokeWidth="0.6" />
          <line x1="0" y1="8" x2="4" y2="-1" strokeWidth="0.6" />
        </g>
      ))}
    </svg>
  );
};

/* ───────── 2. CORNER ORNAMENTS (Ornament style) ───────── */

export const SeasonalCornerArt: React.FC<{
  theme: SeasonalTheme;
  className?: string;
  flipX?: boolean;
  flipY?: boolean;
  isAnimated?: boolean;
  safeSpeed?: number;
}> = ({ theme, className = '', flipX = false, flipY = false, isAnimated = false, safeSpeed = 1 }) => {
  const wrapStyle: React.CSSProperties = {
    transform: `scale(${flipX ? -1 : 1}, ${flipY ? -1 : 1})`,
  };
  const swayStyle = isAnimated ? { animationDuration: `${(7.6 / safeSpeed).toFixed(2)}s` } : undefined;

  if (theme === 'march8') {
    return (
      <svg viewBox="0 0 236 236" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        <g className={isAnimated ? 'ms-ambient-botanical-corner' : ''} style={swayStyle}>
          {/* Arching tulip garland */}
          <path d="M4 12 C62 18, 128 32, 198 66" strokeWidth="1.25" opacity="0.78" />
          <path d="M12 4 C18 62, 32 128, 66 198" strokeWidth="1.15" opacity="0.72" />
          {/* Long tulip leaves */}
          <path d="M44 18 C54 42, 74 56, 94 52 C74 34, 58 22, 44 18 Z" fill="currentColor" fillOpacity="0.08" strokeWidth="0.95" opacity="0.74" />
          <path d="M18 44 C42 54, 56 74, 52 94 C34 74, 22 58, 18 44 Z" fill="currentColor" fillOpacity="0.08" strokeWidth="0.95" opacity="0.7" />
          {/* Graceful tulip blossoms along corner */}
          <g transform="translate(116 42) rotate(68)">
            <TulipCup scale={0.95} fillOpacity={0.14} />
          </g>
          <g transform="translate(42 116) rotate(16)">
            <TulipCup scale={0.88} fillOpacity={0.14} />
          </g>
          {/* Mimosa puff sprig */}
          <g transform="translate(160 66)">
            <line x1="-18" y1="-12" x2="10" y2="6" strokeWidth="0.85" opacity="0.6" />
            {[
              [-2, -6, 2.8],
              [6, -2, 2.4],
              [12, 6, 2.2],
              [0, 3, 2.5],
              [8, -9, 2.2],
            ].map(([cx, cy, r], i) => (
              <circle key={i} cx={cx} cy={cy} r={r} fill="currentColor" fillOpacity="0.45" stroke="none" />
            ))}
          </g>
        </g>
      </svg>
    );
  }

  if (theme === 'halloween') {
    return (
      <svg viewBox="0 0 236 236" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        <SpiderWebCorner size={215} />
        {/* Tiny dangling spider on silk thread */}
        <g className={isAnimated ? 'ms-ambient-sway' : ''} style={isAnimated ? { animationDuration: `${(6.5 / safeSpeed).toFixed(2)}s` } : undefined}>
          <line x1="78" y1="62" x2="78" y2="112" strokeWidth="0.75" opacity="0.58" />
          <circle cx="78" cy="116" r="3.8" fill="currentColor" stroke="none" opacity="0.82" />
          <circle cx="78" cy="121" r="2.6" fill="currentColor" stroke="none" opacity="0.82" />
          <path d="M74 115 L69 112 M82 115 L87 112 M74 117 L68 118 M82 117 L88 118 M75 119 L70 123 M81 119 L86 123" strokeWidth="0.75" opacity="0.8" />
        </g>
      </svg>
    );
  }

  if (theme === 'autumn') {
    return (
      <svg viewBox="0 0 236 236" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        <g className={isAnimated ? 'ms-ambient-botanical-corner' : ''} style={swayStyle}>
          <path d="M4 12 C64 16, 134 32, 202 68" strokeWidth="1.25" opacity="0.78" />
          <path d="M12 4 C16 64, 32 134, 68 202" strokeWidth="1.2" opacity="0.72" />
          {/* Maple leaf */}
          <g transform="translate(86 44) rotate(42) scale(1.18)">
            <path d={MAPLE_LEAF_PATH} fill="currentColor" fillOpacity="0.11" strokeWidth="0.9" />
            <LeafVeins kind="maple" opacity={0.5} />
          </g>
          {/* Oak leaf */}
          <g transform="translate(148 56) rotate(112) scale(1.08)">
            <path d={OAK_LEAF_PATH} fill="currentColor" fillOpacity="0.09" strokeWidth="0.9" />
            <LeafVeins kind="oak" opacity={0.48} />
          </g>
          {/* Birch / broadleaf */}
          <g transform="translate(46 96) rotate(-32) scale(1.12)">
            <path d={BROADLEAF_PATH} fill="currentColor" fillOpacity="0.09" strokeWidth="0.88" />
            <LeafVeins kind="broad" opacity={0.48} />
          </g>
          {/* Small acorn */}
          <g transform="translate(56 156) rotate(18)" opacity="0.78">
            <path d="M-6 0 C-6 8 0 13 0 13 C0 13 6 8 6 0 Z" fill="currentColor" fillOpacity="0.08" />
            <path d="M-7 0 Q0 -6 7 0 Z" fill="currentColor" fillOpacity="0.32" />
            <path d="M-4 -1 L-1 -3.5 M0 -0.5 L3.5 -3 M-2.5 -0.5 L1 -3" strokeWidth="0.5" opacity="0.55" />
            <line x1="0" y1="-3" x2="0" y2="-7" strokeWidth="1" />
          </g>
        </g>
      </svg>
    );
  }

  // sea: graceful curled coastal wave flourishes & starfish
  return (
    <svg viewBox="0 0 236 236" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
      <path d="M6 12 C62 10, 128 24, 178 52 C194 61, 198 76, 186 84 C176 90, 166 80, 172 72" strokeWidth="1.25" opacity="0.8" />
      <path d="M12 24 C56 24, 114 36, 152 60 C164 68, 166 78, 158 84" strokeWidth="0.9" opacity="0.56" />
      <path d="M12 6 C10 62, 24 128, 52 178 C61 194, 76 198, 84 186 C90 176, 80 166, 72 172" strokeWidth="1.2" opacity="0.76" />
      <path d="M24 12 C24 56, 36 114, 60 152" strokeWidth="0.85" opacity="0.5" />
      {/* Tiny corner starfish */}
      <g transform="translate(56 56) rotate(-14)" opacity="0.76">
        <polygon points="0,-16 4,-5 15,-5 6,2 9,13 0,7 -9,13 -6,2 -15,-5 -4,-5" fill="currentColor" fillOpacity="0.1" strokeWidth="1" />
        <circle cx="0" cy="0" r="1.8" fill="currentColor" stroke="none" />
      </g>
      {/* Floating sea bubbles */}
      {[
        [102, 48, 3.2],
        [114, 62, 2],
        [48, 102, 3],
        [64, 114, 2],
      ].map(([cx, cy, r], i) => (
        <circle key={i} cx={cx} cy={cy} r={r} strokeWidth="0.9" opacity="0.58" />
      ))}
    </svg>
  );
};

/* ───────── 3. ATMOSPHERE BACKDROP ELEMENTS (Sun, Rays, Moon, Gulls) ───────── */

export const SeasonalAtmosphereBackdrop: React.FC<{
  theme: SeasonalTheme;
  isAnimated: boolean;
  safeSpeed: number;
  themeMode: 'light' | 'dark';
}> = ({ theme, isAnimated, safeSpeed, themeMode }) => {
  const uid = useArtId();
  const rayStyle = isAnimated ? { animationDuration: `${(9 / safeSpeed).toFixed(2)}s` } : undefined;
  const spinStyle = isAnimated ? { animationDuration: `${(46 / safeSpeed).toFixed(2)}s` } : undefined;

  if (theme === 'march8') {
    return (
      <svg viewBox="0 0 1200 420" preserveAspectRatio="xMaxYMin slice" className="absolute top-10 right-0 w-full max-w-[920px] h-[340px] pointer-events-none" aria-hidden="true">
        {/* Warm spring sun with soft rotating glow rays */}
        <g transform="translate(1040 82)">
          <circle cx="0" cy="0" r="120" fill="#fde047" fillOpacity={themeMode === 'dark' ? 0.12 : 0.22} />
          <g className={isAnimated ? 'ms-ambient-sun-spin' : ''} style={spinStyle} stroke="#fbbf24" strokeLinecap="round" opacity={themeMode === 'dark' ? 0.35 : 0.55}>
            {[0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330].map((deg) => (
              <line key={deg} x1="0" y1="-58" x2="0" y2={deg % 60 === 0 ? '-106' : '-86'} strokeWidth={deg % 60 === 0 ? 2.4 : 1.5} transform={`rotate(${deg})`} />
            ))}
          </g>
          <circle cx="0" cy="0" r="40" fill="#fde68a" fillOpacity={themeMode === 'dark' ? 0.78 : 0.9} />
          <circle cx="0" cy="0" r="28" fill="#fef9c3" fillOpacity={0.95} />
        </g>
      </svg>
    );
  }

  if (theme === 'halloween') {
    return (
      <svg viewBox="0 0 1200 380" preserveAspectRatio="xMaxYMin slice" className="absolute top-12 right-0 w-full max-w-[820px] h-[300px] pointer-events-none" aria-hidden="true">
        {/* Luminous full harvest moon */}
        <g transform="translate(1010 92)">
          <circle cx="0" cy="0" r="115" fill="#fb923c" fillOpacity={themeMode === 'dark' ? 0.12 : 0.14} />
          <circle cx="0" cy="0" r="56" fill="#fde68a" fillOpacity={themeMode === 'dark' ? 0.86 : 0.72} />
          {/* Subtle lunar craters */}
          <circle cx="-18" cy="-14" r="10" fill="#f59e0b" fillOpacity="0.16" />
          <circle cx="16" cy="12" r="13" fill="#f59e0b" fillOpacity="0.14" />
          <circle cx="6" cy="-22" r="6" fill="#f59e0b" fillOpacity="0.14" />
        </g>
        {/* Distant drifting cloud wisps */}
        <g fill={themeMode === 'dark' ? '#1e1b2e' : '#475569'} fillOpacity={themeMode === 'dark' ? 0.55 : 0.14}>
          <path d="M880 124 Q920 104 970 116 Q1020 98 1068 122 L1068 134 L880 134 Z" />
          <path d="M980 72 Q1035 52 1095 66 Q1135 58 1170 76 L1170 84 L980 84 Z" />
        </g>
      </svg>
    );
  }

  if (theme === 'autumn') {
    const isDark = themeMode === 'dark';
    return (
      <svg
        viewBox="0 0 1440 720"
        preserveAspectRatio="xMaxYMin slice"
        className="absolute top-0 right-0 w-full h-full pointer-events-none"
        aria-hidden="true"
      >
        <defs>
          {/* Broad golden-amber atmospheric sky scattering */}
          <radialGradient id={`${uid}-autumn-sky-haze`} cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor={isDark ? '#fbbf24' : '#fde68a'} stopOpacity={isDark ? 0.34 : 0.42} />
            <stop offset="28%" stopColor={isDark ? '#f59e0b' : '#fbbf24'} stopOpacity={isDark ? 0.2 : 0.24} />
            <stop offset="56%" stopColor={isDark ? '#d97706' : '#f59e0b'} stopOpacity={isDark ? 0.08 : 0.09} />
            <stop offset="100%" stopColor="#ea580c" stopOpacity="0" />
          </radialGradient>

          {/* Soft inner solar corona (no hard concentric step rings) */}
          <radialGradient id={`${uid}-autumn-corona`} cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#fffbeb" stopOpacity={isDark ? 0.94 : 0.98} />
            <stop offset="22%" stopColor="#fef3c7" stopOpacity={isDark ? 0.86 : 0.92} />
            <stop offset="44%" stopColor="#fde047" stopOpacity={isDark ? 0.48 : 0.56} />
            <stop offset="72%" stopColor="#f59e0b" stopOpacity={isDark ? 0.14 : 0.16} />
            <stop offset="100%" stopColor="#f59e0b" stopOpacity="0" />
          </radialGradient>

          {/* Natural luminous solar disc */}
          <radialGradient id={`${uid}-autumn-disc`} cx="46%" cy="44%" r="54%">
            <stop offset="0%" stopColor="#ffffff" stopOpacity="0.98" />
            <stop offset="48%" stopColor="#fef9c3" stopOpacity="0.96" />
            <stop offset="82%" stopColor="#fde68a" stopOpacity={isDark ? 0.72 : 0.8} />
            <stop offset="100%" stopColor="#fbbf24" stopOpacity="0" />
          </radialGradient>

          {/* Low-angle golden afternoon crepuscular rays */}
          <linearGradient id={`${uid}-autumn-ray`} x1="1" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={isDark ? '#fde68a' : '#fef3c7'} stopOpacity={isDark ? 0.18 : 0.28} />
            <stop offset="42%" stopColor={isDark ? '#fbbf24' : '#fde047'} stopOpacity={isDark ? 0.08 : 0.11} />
            <stop offset="100%" stopColor="#f59e0b" stopOpacity="0" />
          </linearGradient>

          {/* Delicate warm optical halo */}
          <radialGradient id={`${uid}-autumn-ring`} cx="50%" cy="50%" r="50%">
            <stop offset="78%" stopColor="#fbbf24" stopOpacity="0" />
            <stop offset="88%" stopColor="#fde68a" stopOpacity={isDark ? 0.09 : 0.12} />
            <stop offset="94%" stopColor="#fb923c" stopOpacity={isDark ? 0.05 : 0.07} />
            <stop offset="100%" stopColor="#fb923c" stopOpacity="0" />
          </radialGradient>

          <filter id={`${uid}-autumn-blur-soft`} x="-40%" y="-40%" width="180%" height="180%">
            <feGaussianBlur stdDeviation="14" />
          </filter>
          <filter id={`${uid}-autumn-blur-disc`} x="-50%" y="-50%" width="200%" height="200%">
            <feGaussianBlur stdDeviation="5" />
          </filter>
        </defs>

        {/* Whisper-soft diagonal golden-hour shafts of light */}
        <g className={isAnimated ? 'ms-ambient-sunbeam' : ''} style={rayStyle} filter={`url(#${uid}-autumn-blur-soft)`}>
          <polygon points="1240,118 760,720 560,720 1205,108" fill={`url(#${uid}-autumn-ray)`} />
          <polygon points="1268,128 1080,720 910,720 1228,120" fill={`url(#${uid}-autumn-ray)`} opacity="0.78" />
          <polygon points="1210,112 430,680 280,580 1185,102" fill={`url(#${uid}-autumn-ray)`} opacity="0.52" />
          <polygon points="1296,136 1440,560 1280,720 1265,134" fill={`url(#${uid}-autumn-ray)`} opacity="0.46" />
        </g>

        {/* Natural layered autumn afternoon sun */}
        <g transform="translate(1248 126)">
          <ellipse cx="0" cy="0" rx="340" ry="270" fill={`url(#${uid}-autumn-sky-haze)`} />
          <circle cx="0" cy="0" r="142" fill={`url(#${uid}-autumn-ring)`} />
          <circle cx="0" cy="0" r="126" fill={`url(#${uid}-autumn-corona)`} />
          <circle cx="0" cy="0" r="46" fill={`url(#${uid}-autumn-disc)`} filter={`url(#${uid}-autumn-blur-disc)`} />
          <circle cx="0" cy="0" r="24" fill="#fffdf5" fillOpacity={isDark ? 0.85 : 0.92} filter={`url(#${uid}-autumn-blur-disc)`} />
        </g>

        {/* Subtle distant autumn haze wisps softening the sky */}
        <g fill={isDark ? '#fde68a' : '#fff7ed'} fillOpacity={isDark ? 0.05 : 0.22} filter={`url(#${uid}-autumn-blur-soft)`}>
          <ellipse cx="1110" cy="176" rx="165" ry="18" />
          <ellipse cx="1310" cy="204" rx="120" ry="14" />
          <ellipse cx="980" cy="138" rx="95" ry="12" />
        </g>
      </svg>
    );
  }

  // sea: radiant sun in top-right + soft descending diagonal sunbeams + gliding seabirds
  const beamColor = themeMode === 'dark' ? '#fde68a' : '#fef08a';
  return (
    <svg viewBox="0 0 1440 760" preserveAspectRatio="xMaxYMin slice" className="absolute top-0 right-0 w-full h-full pointer-events-none" aria-hidden="true">
      <defs>
        <linearGradient id={`${uid}-sea-ray-grad`} x1="1" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={beamColor} stopOpacity={themeMode === 'dark' ? 0.28 : 0.4} />
          <stop offset="55%" stopColor={beamColor} stopOpacity={themeMode === 'dark' ? 0.09 : 0.14} />
          <stop offset="100%" stopColor={beamColor} stopOpacity="0" />
        </linearGradient>
        <radialGradient id={`${uid}-sea-sun-halo`} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#fef9c3" stopOpacity="0.95" />
          <stop offset="30%" stopColor="#fde047" stopOpacity="0.55" />
          <stop offset="65%" stopColor="#fbbf24" stopOpacity="0.16" />
          <stop offset="100%" stopColor="#fbbf24" stopOpacity="0" />
        </radialGradient>
      </defs>

      {/* Soft diagonal descending crepuscular sunbeams */}
      <g className={isAnimated ? 'ms-ambient-sunbeam' : ''} style={rayStyle}>
        <polygon points="1290,72 910,760 720,760 1245,72" fill={`url(#${uid}-sea-ray-grad)`} />
        <polygon points="1310,92 1180,760 1005,760 1265,86" fill={`url(#${uid}-sea-ray-grad)`} opacity="0.82" />
        <polygon points="1250,62 560,760 400,760 1218,58" fill={`url(#${uid}-sea-ray-grad)`} opacity="0.58" />
        <polygon points="1340,108 1440,560 1320,760 1295,105" fill={`url(#${uid}-sea-ray-grad)`} opacity="0.6" />
      </g>

      {/* Warm radiant sun */}
      <circle cx="1290" cy="86" r="170" fill={`url(#${uid}-sea-sun-halo)`} />
      <circle cx="1290" cy="86" r="38" fill="#fef9c3" fillOpacity={themeMode === 'dark' ? 0.92 : 0.98} />
    </svg>
  );
};

/* ───────── 4. BOTTOM-RIGHT INTERACTIVE HERO SCENES ───────── */

export const SeasonalCornerHero: React.FC<{
  theme: SeasonalTheme;
  styleMode: Exclude<AmbientStyleMode, 'off'>;
  isAnimated: boolean;
  safeSpeed: number;
  themeMode: 'light' | 'dark';
}> = ({ theme, styleMode, isAnimated, safeSpeed, themeMode }) => {
  const uid = useArtId();
  const isAtmo = styleMode === 'atmosphere';
  const swayStyle = isAnimated ? { animationDuration: `${(5.8 / safeSpeed).toFixed(2)}s` } : undefined;
  const shimmerStyle = isAnimated ? { animationDuration: `${(3.6 / safeSpeed).toFixed(2)}s` } : undefined;

  /* ── 8 MARCH: Swaying tulip bouquet ── */
  if (theme === 'march8') {
    const petalColor = isAtmo ? (themeMode === 'dark' ? '#fb7185' : '#e11d48') : 'currentColor';
    const stemColor = isAtmo ? (themeMode === 'dark' ? '#4ade80' : '#16a34a') : 'currentColor';
    return (
      <svg width="112" height="114" viewBox="0 0 116 118" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        {isAtmo && (
          <circle
            cx="58"
            cy="48"
            r="44"
            fill="#fb7185"
            fillOpacity="0.14"
            className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
            style={shimmerStyle}
          />
        )}
        <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={swayStyle}>
          {/* Long curved leaves */}
          <path d="M56 106 Q30 78 24 46 Q44 62 56 106 Z" fill={stemColor} fillOpacity={isAtmo ? 0.3 : 0.08} stroke={stemColor} strokeWidth="1.2" />
          <path d="M60 106 Q86 80 94 48 Q74 64 60 106 Z" fill={stemColor} fillOpacity={isAtmo ? 0.3 : 0.08} stroke={stemColor} strokeWidth="1.2" />
          {/* Three graceful tulip stems */}
          <path d="M56 106 Q44 74 36 42" stroke={stemColor} strokeWidth="1.6" />
          <path d="M58 106 Q58 68 58 28" stroke={stemColor} strokeWidth="1.7" />
          <path d="M60 106 Q72 74 82 44" stroke={stemColor} strokeWidth="1.6" />
          {/* Left tulip */}
          <g transform="translate(36 38) rotate(-18)">
            <TulipCup scale={0.95} fill={isAtmo ? '#f472b6' : petalColor} fillOpacity={isAtmo ? 0.8 : 0.16} stroke={isAtmo ? '#fda4af' : petalColor} strokeWidth={1.15} />
          </g>
          {/* Right tulip */}
          <g transform="translate(82 40) rotate(18)">
            <TulipCup scale={0.92} fill={isAtmo ? '#fbbf24' : petalColor} fillOpacity={isAtmo ? 0.78 : 0.16} stroke={isAtmo ? '#fde68a' : petalColor} strokeWidth={1.15} />
          </g>
          {/* Center tall tulip */}
          <g transform="translate(58 24)">
            <TulipCup scale={1.12} fill={petalColor} fillOpacity={isAtmo ? 0.86 : 0.22} stroke={isAtmo ? '#fecdd3' : petalColor} strokeWidth={1.2} />
          </g>
          {/* Satin bow ribbon */}
          <path d="M46 86 Q58 92 70 86" stroke={petalColor} strokeWidth="1.8" />
          <path d="M58 89 C48 83 42 93 52 93 C55 93 58 89 58 89 Z" fill={petalColor} fillOpacity={isAtmo ? 0.7 : 0.18} stroke={petalColor} strokeWidth="1" />
          <path d="M58 89 C68 83 74 93 64 93 C61 93 58 89 58 89 Z" fill={petalColor} fillOpacity={isAtmo ? 0.7 : 0.18} stroke={petalColor} strokeWidth="1" />
        </g>
      </svg>
    );
  }

  /* ── HALLOWEEN: Glowing Jack-o'-Lantern Pumpkin (click to launch witch!) ── */
  if (theme === 'halloween') {
    const pumpStroke = isAtmo ? '#fb923c' : 'currentColor';
    return (
      <svg width="104" height="96" viewBox="0 0 112 104" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        {isAtmo && (
          <ellipse
            cx="56"
            cy="60"
            rx="46"
            ry="34"
            fill="#f97316"
            fillOpacity="0.18"
            className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
            style={shimmerStyle}
          />
        )}
        {/* Curved stem */}
        <path d="M53 30 Q52 16 62 12 Q65 18 60 30" fill={isAtmo ? '#78350f' : 'none'} stroke={isAtmo ? '#a16207' : 'currentColor'} strokeWidth="2.2" />
        {/* Outer pumpkin ribs */}
        <ellipse cx="56" cy="60" rx="38" ry="29" fill={isAtmo ? '#ea580c' : 'var(--bg-surface)'} fillOpacity={isAtmo ? 0.88 : 0.85} stroke={pumpStroke} strokeWidth="1.4" />
        <ellipse cx="56" cy="60" rx="22" ry="29" fill={isAtmo ? '#f97316' : 'none'} fillOpacity={isAtmo ? 0.45 : 0} stroke={pumpStroke} strokeWidth="1.1" opacity="0.65" />
        <ellipse cx="56" cy="60" rx="9" ry="29" stroke={pumpStroke} strokeWidth="0.9" opacity="0.35" />
        {/* Glowing carved eyes & smile */}
        <g className={isAnimated ? 'ms-ambient-eyes' : ''} style={shimmerStyle}>
          <polygon points="36,52 46,44 48,55" fill={isAtmo ? '#fef08a' : 'currentColor'} stroke="none" />
          <polygon points="76,52 66,44 64,55" fill={isAtmo ? '#fef08a' : 'currentColor'} stroke="none" />
          <polygon points="56,55 52,61 60,61" fill={isAtmo ? '#fef08a' : 'currentColor'} stroke="none" opacity="0.9" />
          <path d="M35 66 L41 72 L47 67 L53 74 L59 74 L65 67 L71 72 L77 66 Q71 80 56 80 Q41 80 35 66 Z" fill={isAtmo ? '#fde047' : 'currentColor'} stroke="none" />
        </g>
        {/* Tiny side ghost silhouette in Atmosphere */}
        {isAtmo && (
          <g transform="translate(88 22)" className={isAnimated ? 'ms-ambient-ghost' : ''}>
            <path d="M0 10 C0 2 14 2 14 10 V22 L11 19 L7 23 L3 19 L0 22 Z" fill="#f1f5f9" fillOpacity="0.82" stroke="none" />
            <circle cx="4.5" cy="10" r="1.2" fill="#0f172a" />
            <circle cx="9.5" cy="10" r="1.2" fill="#0f172a" />
          </g>
        )}
      </svg>
    );
  }

  /* ── AUTUMN: Maple, Oak, Birch/Broadleaf & Acorn Harvest Cluster ── */
  if (theme === 'autumn') {
    return (
      <svg width="118" height="102" viewBox="0 0 124 106" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        <defs>
          <radialGradient id={`${uid}-autumn-hero-glow`} cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#f59e0b" stopOpacity="0.26" />
            <stop offset="60%" stopColor="#ea580c" stopOpacity="0.09" />
            <stop offset="100%" stopColor="#ea580c" stopOpacity="0" />
          </radialGradient>
          <linearGradient id={`${uid}-leaf-maple-grad`} x1="0" y1="1" x2="0.8" y2="0">
            <stop offset="0%" stopColor="#9a3412" />
            <stop offset="48%" stopColor="#dc2626" />
            <stop offset="86%" stopColor="#ea580c" />
            <stop offset="100%" stopColor="#f59e0b" />
          </linearGradient>
          <linearGradient id={`${uid}-leaf-oak-grad`} x1="0.2" y1="1" x2="0.8" y2="0">
            <stop offset="0%" stopColor="#92400e" />
            <stop offset="52%" stopColor="#c2410c" />
            <stop offset="100%" stopColor="#d97706" />
          </linearGradient>
          <linearGradient id={`${uid}-leaf-birch-grad`} x1="0" y1="1" x2="0.6" y2="0">
            <stop offset="0%" stopColor="#a16207" />
            <stop offset="55%" stopColor="#eab308" />
            <stop offset="100%" stopColor="#fde047" />
          </linearGradient>
          <linearGradient id={`${uid}-acorn-nut-grad`} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#b45309" />
            <stop offset="55%" stopColor="#92400e" />
            <stop offset="100%" stopColor="#451a03" />
          </linearGradient>
        </defs>
        {isAtmo && (
          <circle
            cx="62"
            cy="52"
            r="50"
            fill={`url(#${uid}-autumn-hero-glow)`}
            className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
            style={shimmerStyle}
          />
        )}
        {/* Oak leaf */}
        <g transform="translate(38 58) rotate(-32) scale(1.92)">
          <path
            d={OAK_LEAF_PATH}
            fill={isAtmo ? `url(#${uid}-leaf-oak-grad)` : 'currentColor'}
            fillOpacity={isAtmo ? 0.9 : 0.12}
            stroke={isAtmo ? '#78350f' : 'currentColor'}
            strokeWidth="0.45"
          />
          <LeafVeins kind="oak" stroke={isAtmo ? '#fde68a' : 'currentColor'} opacity={isAtmo ? 0.56 : 0.55} />
        </g>
        {/* Sugar/Norway Maple leaf centerpiece */}
        <g transform="translate(69 49) rotate(13) scale(2.2)">
          <path
            d={MAPLE_LEAF_PATH}
            fill={isAtmo ? `url(#${uid}-leaf-maple-grad)` : 'currentColor'}
            fillOpacity={isAtmo ? 0.92 : 0.18}
            stroke={isAtmo ? '#7c2d12' : 'currentColor'}
            strokeWidth="0.42"
          />
          <LeafVeins kind="maple" stroke={isAtmo ? '#ffedd5' : 'currentColor'} opacity={isAtmo ? 0.62 : 0.55} />
        </g>
        {/* Golden Birch / Broadleaf */}
        <g transform="translate(91 71) rotate(52) scale(1.5)">
          <path
            d={BROADLEAF_PATH}
            fill={isAtmo ? `url(#${uid}-leaf-birch-grad)` : 'currentColor'}
            fillOpacity={isAtmo ? 0.9 : 0.14}
            stroke={isAtmo ? '#854d0e' : 'currentColor'}
            strokeWidth="0.45"
          />
          <LeafVeins kind="broad" stroke={isAtmo ? '#fef9c3' : 'currentColor'} opacity={isAtmo ? 0.58 : 0.55} />
        </g>
        {/* Small textured acorn */}
        <g transform="translate(57 81) rotate(-18)">
          <path
            d="M-7.8 0 C-7.8 9.8 0 15.8 0 15.8 C0 15.8 7.8 9.8 7.8 0 Z"
            fill={isAtmo ? `url(#${uid}-acorn-nut-grad)` : 'var(--bg-surface)'}
            fillOpacity="0.94"
            stroke={isAtmo ? '#451a03' : 'currentColor'}
            strokeWidth="0.85"
          />
          {isAtmo && <path d="M-4.2 3.2 Q-3.5 8.5 -1.4 11.8" stroke="#fde68a" strokeWidth="1" opacity="0.32" />}
          <path
            d="M-9.2 0 Q0 -8.2 9.2 0 Z"
            fill={isAtmo ? '#78350f' : 'currentColor'}
            fillOpacity={isAtmo ? 0.96 : 0.4}
            stroke={isAtmo ? '#451a03' : 'currentColor'}
            strokeWidth="0.8"
          />
          <path
            d="M-5.5 -1.2 L-2 -4.8 M-1 -0.6 L3.2 -4.5 M3.2 -0.6 L6 -3 M-6.5 -0.8 L-3.8 -0.8 M-3.5 -3 L1 -3"
            stroke={isAtmo ? '#d97706' : 'currentColor'}
            strokeWidth="0.55"
            opacity="0.58"
          />
          <line x1="0" y1="-4.2" x2="0.6" y2="-9" stroke={isAtmo ? '#78350f' : 'currentColor'} strokeWidth="1.35" />
        </g>
      </svg>
    );
  }

  /* ── SEA: Lighthouse (engraving) / Seashell & Starfish (ornament/atmosphere) ── */
  if (styleMode === 'engraving') {
    return (
      <svg width="96" height="106" viewBox="0 0 100 112" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        {/* Lighthouse tower */}
        <polygon points="40,94 44,36 56,36 60,94" fill="var(--bg-canvas)" fillOpacity="0.85" />
        <line x1="43" y1="54" x2="57" y2="54" opacity="0.55" />
        <line x1="42" y1="72" x2="58" y2="72" opacity="0.55" />
        <rect x="42" y="24" width="16" height="12" rx="1" />
        <path d="M40 24 L50 14 L60 24 Z" fill="currentColor" fillOpacity="0.16" />
        <circle cx="50" cy="30" r="2.6" fill="currentColor" className={isAnimated ? 'ms-ambient-shimmer' : ''} style={shimmerStyle} />
        {/* Light beams */}
        <line x1="58" y1="30" x2="88" y2="20" strokeDasharray="3 4" opacity="0.48" />
        <line x1="42" y1="30" x2="12" y2="20" strokeDasharray="3 4" opacity="0.48" />
        {/* Rolling shoreline lines */}
        <path d="M10 96 Q30 88 50 96 T90 96" opacity="0.8" />
        <path d="M18 103 Q36 97 54 103 T86 103" opacity="0.5" />
      </svg>
    );
  }

  return (
    <svg width="104" height="84" viewBox="0 0 112 88" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
      {/* Graceful Scallop Shell */}
      <g transform="translate(46 52)">
        <path d="M-24 6 C-24 -20 24 -20 24 6 L0 22 Z" fill={isAtmo ? '#f8fafc' : 'var(--bg-surface)'} fillOpacity={isAtmo ? 0.72 : 0.8} stroke={isAtmo ? '#bae6fd' : 'currentColor'} strokeWidth="1.25" />
        {[-12, -4, 4, 12].map((dx) => (
          <line key={dx} x1="0" y1="22" x2={dx} y2="-11" stroke={isAtmo ? '#7dd3fc' : 'currentColor'} strokeWidth="0.9" opacity="0.65" />
        ))}
      </g>
      {/* Cute coastal Starfish */}
      <g transform="translate(80 62) rotate(14)">
        <polygon points="0,-16 4.5,-5 16,-5 6.5,2 10,14 0,7 -10,14 -6.5,2 -16,-5 -4.5,-5" fill={isAtmo ? '#fb923c' : 'currentColor'} fillOpacity={isAtmo ? 0.82 : 0.16} stroke={isAtmo ? '#fed7aa' : 'currentColor'} strokeWidth="1.1" />
        <circle cx="0" cy="0" r="2" fill={isAtmo ? '#ffedd5' : 'currentColor'} stroke="none" opacity="0.8" />
      </g>
    </svg>
  );
};

/* ───────── 5. STATIC MARGIN ACCENTS (when static or auto-paused) ───────── */

export const SeasonalStaticAccents: React.FC<{
  theme: SeasonalTheme;
}> = ({ theme }) => {
  const spots = [
    { left: 'calc(16rem + 3.5%)', top: '20%', size: 22, rot: -18, cls: 'hidden lg:block' },
    { left: 'calc(16rem + 7%)', top: '54%', size: 18, rot: 26, cls: 'hidden lg:block' },
    { left: '93%', top: '22%', size: 24, rot: 14, cls: '' },
    { left: '89%', top: '56%', size: 18, rot: -22, cls: 'hidden sm:block' },
    { left: '6%', top: '34%', size: 18, rot: 15, cls: 'lg:hidden' },
  ];

  if (theme === 'sea') {
    return (
      <svg viewBox="0 0 1440 120" preserveAspectRatio="none" className="absolute bottom-0 inset-x-0 w-full h-24 text-[var(--accent)] opacity-35 pointer-events-none">
        <path d="M0,48 C220,18 440,76 680,44 C940,12 1180,72 1440,40 L1440,120 L0,120 Z" fill="currentColor" fillOpacity="0.32" />
        <path d="M0,74 C260,46 520,96 780,68 C1040,42 1260,90 1440,66 L1440,120 L0,120 Z" fill="currentColor" fillOpacity="0.52" />
        <path d="M0,74 C260,46 520,96 780,68 C1040,42 1260,90 1440,66" fill="none" stroke="#f8fafc" strokeWidth="2.2" strokeOpacity="0.55" />
      </svg>
    );
  }

  return (
    <div className="absolute inset-0 pointer-events-none text-[var(--accent)]">
      {spots.map((s, i) => (
        <svg
          key={i}
          width={s.size}
          height={s.size}
          viewBox="-16 -16 32 32"
          fill="currentColor"
          fillOpacity="0.14"
          stroke="currentColor"
          strokeWidth="1.05"
          strokeLinecap="round"
          strokeLinejoin="round"
          className={`absolute opacity-55 ${s.cls}`}
          style={{ left: s.left, top: s.top, transform: `rotate(${s.rot}deg)` }}
          aria-hidden="true"
        >
          {theme === 'autumn' && (
            <>
              <path d={i % 3 === 0 ? MAPLE_LEAF_PATH : i % 3 === 1 ? OAK_LEAF_PATH : BROADLEAF_PATH} />
              <LeafVeins kind={i % 3 === 0 ? 'maple' : i % 3 === 1 ? 'oak' : 'broad'} opacity={0.5} />
            </>
          )}
          {theme === 'march8' && (
            <ellipse cx="0" cy="0" rx="5" ry="9" />
          )}
          {theme === 'halloween' && (
            <path d="M-12,0 Q-6,-7 0,-2 Q6,-7 12,0 Q7,2 4,7 Q0,2 -4,7 Q-7,2 -12,0 Z" />
          )}
        </svg>
      ))}
    </div>
  );
};
