import React from 'react';
import { AmbientStyleMode, AmbientThemeId } from '../../types';

/**
 * Handcrafted offline-safe monochrome/accent SVG artwork for MultiStation's 5 everyday themes:
 * - tech      (Home P2P Network, Isometric Workstation & Chamfered PCB Routing)
 * - botanical (Swaying Herbarium Ferns, Meadow Bouquets & Evening Garden)
 * - slavic    (Authentic Alatyr, Sown Field, 3-Tier Tree of Life & Bereginya)
 * - celtic    (True Over-Under Interlace Weave, Triskelion, Triquetra & Shield Knot)
 * - runes     (Authentic Elder Futhark Staves, Ægishjálmur, Vegvísir & Runestone)
 *
 * All strokes inherit `currentColor` (`var(--accent)`), and over-under Celtic gaps
 * mask with `var(--bg-canvas)` so every one of the 12 light/dark themes blends seamlessly.
 *
 * Motion rule:
 * - ONLY `botanical` sways on the breeze (+ wandering fireflies on canvas).
 * - `tech`, `slavic`, `celtic`, `runes` remain strictly stationary with optional calm shimmer glow.
 */

type EverydayTheme = Exclude<AmbientThemeId, 'winter'>;

/* ───────── Shared Authentic Geometry Helpers ───────── */

/** Strictly vertical & diagonal Elder Futhark glyph paths centered at (0,0) in ~12x22 box */
const ELDER_RUNES: { name: string; d: string }[] = [
  { name: 'Fehu', d: 'M-4,10 L-4,-10 M-4,-7 L4,-11 M-4,0 L3,-4' },
  { name: 'Uruz', d: 'M-4,10 L-4,-10 L4,-4 L4,10' },
  { name: 'Thurisaz', d: 'M-3,10 L-3,-10 M-3,-5 L4,0 L-3,5' },
  { name: 'Ansuz', d: 'M-3,10 L-3,-10 M-3,-9 L4,-3 M-3,-2 L4,4' },
  { name: 'Raido', d: 'M-4,10 L-4,-10 L4,-4 L-4,2 L5,10' },
  { name: 'Kenaz', d: 'M4,-9 L-4,0 L4,9' },
  { name: 'Gebo', d: 'M-5,-9 L5,9 M5,-9 L-5,9' },
  { name: 'Algiz', d: 'M0,10 L0,-10 M0,-1 L-5,-8 M0,-1 L5,-8' },
  { name: 'Sowilo', d: 'M4,-10 L-4,-2 L4,2 L-4,10' },
  { name: 'Tiwaz', d: 'M0,10 L0,-10 M-5,-4 L0,-10 L5,-4' },
  { name: 'Berkano', d: 'M-4,10 L-4,-10 L4,-5 L-4,0 L4,5 L-4,10' },
  { name: 'Othala', d: 'M-4,10 L4,-2 L0,-10 L-4,-2 L4,10' },
];

/** Authentic 8 distinct Vegvísir galdrastafir stave arms drawn pointing UP from (50,50) */
function renderVegvisirArm(idx: number): React.ReactNode {
  switch (idx) {
    case 0: // North — forked trident with twin crossbars
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="12" />
          <path d="M44 20 L50 13 L56 20" />
          <path d="M46 25 L50 21 L54 25" />
          <line x1="45" y1="31" x2="55" y2="31" />
          <line x1="46" y1="36" x2="54" y2="36" />
        </>
      );
    case 1: // NE — double chevron with top crescent bar
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="18" />
          <path d="M43 18 Q50 11 57 18" />
          <path d="M45 27 L50 22 L55 27" />
          <line x1="46" y1="34" x2="54" y2="34" />
        </>
      );
    case 2: // East — stepped diamond stave
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="15" />
          <polygon points="50,15 55,21 50,27 45,21" />
          <line x1="45" y1="32" x2="55" y2="32" />
          <line x1="47" y1="37" x2="53" y2="37" />
        </>
      );
    case 3: // SE — triple diagonal spur stave
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="16" />
          <line x1="44" y1="22" x2="50" y2="16" />
          <line x1="56" y1="22" x2="50" y2="16" />
          <path d="M44 29 L50 25 L56 29" />
          <path d="M45 35 L50 31 L55 35" />
          <line x1="46" y1="40" x2="54" y2="40" />
        </>
      );
    case 4: // South — twin semicircle ward stave
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="14" />
          <line x1="44" y1="14" x2="56" y2="14" />
          <path d="M44 20 A6 6 0 0 0 56 20" />
          <line x1="45" y1="29" x2="55" y2="29" />
          <line x1="46" y1="35" x2="54" y2="35" />
        </>
      );
    case 5: // SW — twin barbed fork stave
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="16" />
          <path d="M44 17 L44 24 L56 24 L56 17" />
          <line x1="46" y1="30" x2="54" y2="30" />
          <path d="M45 36 L50 33 L55 36" />
        </>
      );
    case 6: // West — cross-barred Y-stave with tiny finials
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="17" />
          <path d="M44 15 L50 21 L56 15" />
          <line x1="44" y1="26" x2="56" y2="26" />
          <line x1="46" y1="32" x2="54" y2="32" />
          <circle cx="44" cy="15" r="1.2" fill="currentColor" stroke="none" />
          <circle cx="56" cy="15" r="1.2" fill="currentColor" stroke="none" />
        </>
      );
    default: // NW — spear-head with flanking ward ticks
      return (
        <>
          <line x1="50" y1="50" x2="50" y2="13" />
          <path d="M45 21 L50 13 L55 21" />
          <line x1="43" y1="25" x2="57" y2="25" />
          <line x1="45" y1="31" x2="55" y2="31" />
          <line x1="47" y1="36" x2="53" y2="36" />
        </>
      );
  }
}

/** Authentic Sown Field (Засіяне поле) Slavic rhombus subdivided into 4 seeded quadrants */
const SownFieldRhombus: React.FC<{ cx: number; cy: number; r: number; strokeWidth?: number }> = ({
  cx,
  cy,
  r,
  strokeWidth = 0.95,
}) => (
  <g transform={`translate(${cx} ${cy})`} strokeWidth={strokeWidth}>
    <polygon points={`0,${-r} ${r},0 0,${r} ${-r},0`} />
    <line x1={-r * 0.5} y1={-r * 0.5} x2={r * 0.5} y2={r * 0.5} />
    <line x1={r * 0.5} y1={-r * 0.5} x2={-r * 0.5} y2={r * 0.5} />
    {[
      [0, -r * 0.48],
      [r * 0.48, 0],
      [0, r * 0.48],
      [-r * 0.48, 0],
    ].map(([dx, dy], i) => (
      <circle key={i} cx={dx} cy={dy} r={Math.max(1, r * 0.11)} fill="currentColor" stroke="none" />
    ))}
  </g>
);

/* ───────── 1. VERTICAL SIDE STRIPS (used in Engraving style) ───────── */

export const EverydaySideStrip: React.FC<{
  theme: EverydayTheme;
  className?: string;
  isAnimated?: boolean;
  safeSpeed?: number;
}> = ({ theme, className = '', isAnimated = false, safeSpeed = 1 }) => {
  if (theme === 'tech') {
    return (
      <svg
        viewBox="0 0 44 340"
        fill="none"
        stroke="currentColor"
        strokeWidth="0.9"
        strokeLinecap="round"
        strokeLinejoin="round"
        className={className}
        preserveAspectRatio="xMidYMid slice"
        aria-hidden="true"
      >
        {/* Parallel PCB bus rails with 45° chamfered jogs */}
        <path d="M12 0 V68 L20 76 V152 L12 160 V252 L20 260 V340" opacity="0.58" />
        <path d="M22 0 V42 L30 50 V126 L22 134 V218 L30 226 V340" opacity="0.42" />
        <path d="M32 0 V88 L26 94 V178 L32 184 V288 L26 294 V340" strokeDasharray="4 6" opacity="0.34" />
        {/* IC microcontroller outlines along the bus */}
        {[92, 200, 302].map((y) => (
          <g key={y} transform={`translate(22 ${y})`} opacity="0.78">
            <rect x="-8" y="-12" width="16" height="24" rx="1.5" fill="var(--bg-canvas)" fillOpacity="0.85" />
            <rect x="-4" y="-8" width="8" height="16" rx="0.8" opacity="0.5" />
            {[-8, -2.5, 2.5, 8].map((py) => (
              <g key={py}>
                <line x1="-12" y1={py} x2="-8" y2={py} />
                <line x1="8" y1={py} x2="12" y2={py} />
              </g>
            ))}
          </g>
        ))}
        {/* Via solder rings */}
        {[
          [12, 34],
          [30, 62],
          [20, 146],
          [12, 240],
          [30, 266],
        ].map(([cx, cy], i) => (
          <g key={i}>
            <circle cx={cx} cy={cy} r="2.6" fill="var(--bg-canvas)" />
            <circle cx={cx} cy={cy} r="1.1" fill="currentColor" stroke="none" opacity="0.7" />
          </g>
        ))}
      </svg>
    );
  }

  if (theme === 'botanical') {
    const swayStyle = isAnimated
      ? { animationDuration: `${(7.2 / safeSpeed).toFixed(2)}s` }
      : undefined;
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
        <path d="M23 340 Q14 252 24 166 Q32 82 21 0" opacity="0.78" />
        {[36, 86, 136, 186, 236, 286].map((y, i) => {
          const dir = i % 2 === 0 ? 1 : -1;
          return (
            <g key={y} transform={`translate(${i % 2 === 0 ? 22 : 24} ${y}) scale(${dir} 1)`}>
              <path d="M0 0 C6 -8, 15 -11, 18 -3 C13 3, 6 2, 0 0 Z" fill="currentColor" fillOpacity="0.06" opacity="0.76" />
              <path d="M0 0 Q9 -4 16 -3" opacity="0.45" strokeWidth="0.7" />
              {i % 2 === 0 && (
                <g transform="translate(-8 -12)" opacity="0.65">
                  <line x1="8" y1="12" x2="0" y2="0" strokeWidth="0.75" />
                  {[0, 72, 144, 216, 288].map((deg) => (
                    <ellipse key={deg} cx="0" cy="-3.4" rx="1.6" ry="2.8" transform={`rotate(${deg})`} strokeWidth="0.7" />
                  ))}
                  <circle cx="0" cy="0" r="1.2" fill="currentColor" stroke="none" />
                </g>
              )}
            </g>
          );
        })}
      </svg>
    );
  }

  if (theme === 'slavic') {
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
        {/* Framing woven rushnyk rails */}
        <line x1="5" y1="0" x2="5" y2="340" opacity="0.4" />
        <line x1="8" y1="0" x2="8" y2="340" strokeDasharray="3 4" opacity="0.3" />
        <line x1="34" y1="0" x2="34" y2="340" strokeDasharray="3 4" opacity="0.3" />
        <line x1="37" y1="0" x2="37" y2="340" opacity="0.4" />
        {/* Alternating Sown Field rhombi and stepped cross stars */}
        {[34, 102, 170, 238, 306].map((y, idx) =>
          idx % 2 === 0 ? (
            <g key={y}>
              <SownFieldRhombus cx={21} cy={y} r={12} strokeWidth={0.95} />
              {/* Flanking embroidered hooks (кривульки) */}
              <path d={`M10 ${y - 16} L15 ${y - 21} L21 ${y - 16} L27 ${y - 21} L32 ${y - 16}`} opacity="0.52" strokeWidth="0.8" />
              <path d={`M10 ${y + 16} L15 ${y + 21} L21 ${y + 16} L27 ${y + 21} L32 ${y + 16}`} opacity="0.52" strokeWidth="0.8" />
            </g>
          ) : (
            <g key={y} transform={`translate(21 ${y})`} opacity="0.85">
              <rect x="-7.5" y="-7.5" width="15" height="15" />
              <rect x="-7.5" y="-7.5" width="15" height="15" transform="rotate(45)" />
              <circle cx="0" cy="0" r="1.8" fill="currentColor" stroke="none" />
              <line x1="-12" y1="0" x2="-15" y2="0" />
              <line x1="12" y1="0" x2="15" y2="0" />
            </g>
          )
        )}
      </svg>
    );
  }

  if (theme === 'celtic') {
    // True over-under braided vertical plait using background halo masks
    const segYs = [0, 48, 96, 144, 192, 240, 288];
    return (
      <svg
        viewBox="0 0 40 336"
        fill="none"
        strokeLinecap="round"
        className={className}
        preserveAspectRatio="xMidYMid slice"
        aria-hidden="true"
      >
        <line x1="5" y1="0" x2="5" y2="336" stroke="currentColor" strokeWidth="0.85" opacity="0.38" />
        <line x1="35" y1="0" x2="35" y2="336" stroke="currentColor" strokeWidth="0.85" opacity="0.38" />
        {segYs.map((y, idx) => {
          const dA = `M12,${y} C12,${y + 22} 28,${y + 26} 28,${y + 48}`;
          const dB = `M28,${y} C28,${y + 22} 12,${y + 26} 12,${y + 48}`;
          const first = idx % 2 === 0 ? dA : dB;
          const over = idx % 2 === 0 ? dB : dA;
          return (
            <g key={y}>
              {/* Strand underneath */}
              <path d={first} stroke="currentColor" strokeWidth="1.9" opacity="0.62" />
              {/* Cut-out halo creating true woven gap */}
              <path d={over} stroke="var(--bg-canvas)" strokeWidth="6.2" />
              {/* Strand weaving OVER */}
              <path d={over} stroke="currentColor" strokeWidth="1.9" opacity="0.9" />
            </g>
          );
        })}
      </svg>
    );
  }

  // runes: authentic Elder Futhark vertical carved strip
  const stripRunes = [0, 1, 2, 3, 4, 5, 7, 8, 9, 11];
  return (
    <svg
      viewBox="0 0 40 340"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      <line x1="6" y1="0" x2="6" y2="340" strokeWidth="0.8" opacity="0.35" />
      <line x1="34" y1="0" x2="34" y2="340" strokeWidth="0.8" opacity="0.35" />
      {stripRunes.map((runeIdx, i) => {
        const r = ELDER_RUNES[runeIdx];
        const y = 20 + i * 33;
        return (
          <g key={r.name} transform={`translate(20 ${y})`}>
            <path d={r.d} strokeWidth="1.25" opacity="0.85" />
            {i < stripRunes.length - 1 && (
              <circle cx="0" cy="16.5" r="1.1" fill="currentColor" stroke="none" opacity="0.4" />
            )}
          </g>
        );
      })}
    </svg>
  );
};

/* ───────── 2. CORNER ORNAMENTS (used in Ornament style) ───────── */

export const EverydayCornerArt: React.FC<{
  theme: EverydayTheme;
  className?: string;
  flipX?: boolean;
  flipY?: boolean;
  isAnimated?: boolean;
  safeSpeed?: number;
}> = ({ theme, className = '', flipX = false, flipY = false, isAnimated = false, safeSpeed = 1 }) => {
  const sx = flipX ? -1 : 1;
  const sy = flipY ? -1 : 1;
  const wrapStyle: React.CSSProperties = {
    transform: `scale(${sx}, ${sy})`,
  };

  if (theme === 'tech') {
    return (
      <svg viewBox="0 0 230 230" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        {/* Crisp chamfered 45° multi-lane PCB bus */}
        <path d="M8 8 H164 L182 26 H208" strokeWidth="1.25" opacity="0.78" />
        <path d="M8 16 H148 L166 34 H192" strokeWidth="0.95" opacity="0.58" />
        <path d="M8 24 H116 L142 50 H174" strokeWidth="0.85" opacity="0.45" />
        <path d="M8 8 V164 L26 182 V208" strokeWidth="1.25" opacity="0.78" />
        <path d="M16 8 V148 L34 166 V192" strokeWidth="0.95" opacity="0.58" />
        <path d="M24 8 V116 L50 142 V174" strokeWidth="0.85" opacity="0.45" />
        {/* Corner IC socket chip */}
        <g transform="translate(56 56)">
          <rect x="-18" y="-18" width="36" height="36" rx="3" strokeWidth="1.15" opacity="0.82" fill="var(--bg-canvas)" fillOpacity="0.65" />
          <rect x="-10" y="-10" width="20" height="20" rx="1.5" strokeWidth="0.9" opacity="0.62" />
          <circle cx="0" cy="0" r="3" fill="currentColor" fillOpacity="0.35" stroke="none" />
          {[-12, -4, 4, 12].map((p) => (
            <g key={p} strokeWidth="0.9" opacity="0.6">
              <line x1={p} y1="-23" x2={p} y2="-18" />
              <line x1={p} y1="18" x2={p} y2="23" />
              <line x1="-23" y1={p} x2="-18" y2={p} />
              <line x1="18" y1={p} x2="23" y2={p} />
            </g>
          ))}
        </g>
        {/* Routing traces off the IC to P2P vias */}
        <path d="M74 52 H104 L118 38" strokeWidth="0.85" strokeDasharray="3 4" opacity="0.5" />
        <path d="M52 74 V104 L38 118" strokeWidth="0.85" strokeDasharray="3 4" opacity="0.5" />
        {[
          [118, 38],
          [174, 50],
          [208, 26],
          [38, 118],
          [50, 174],
          [26, 208],
          [94, 94],
        ].map(([cx, cy], i) => (
          <g key={i}>
            <circle cx={cx} cy={cy} r="3.4" fill="var(--bg-canvas)" strokeWidth="1.1" opacity="0.8" />
            <circle cx={cx} cy={cy} r="1.4" fill="currentColor" stroke="none" opacity="0.8" />
          </g>
        ))}
        <line x1="74" y1="74" x2="94" y2="94" strokeWidth="0.85" opacity="0.5" />
      </svg>
    );
  }

  if (theme === 'botanical') {
    const innerAnimStyle = isAnimated
      ? { animationDuration: `${(8.2 / safeSpeed).toFixed(2)}s` }
      : undefined;
    return (
      <svg viewBox="0 0 236 236" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        <g className={isAnimated ? 'ms-ambient-botanical-corner' : ''} style={innerAnimStyle}>
          {/* Arching primary flowering branches */}
          <path d="M2 10 C60 18, 134 32, 206 66" strokeWidth="1.3" opacity="0.82" />
          <path d="M10 2 C18 60, 32 134, 66 206" strokeWidth="1.2" opacity="0.76" />
          <path d="M40 16 C64 46, 86 68, 108 78" strokeWidth="0.95" opacity="0.55" />
          {/* Tapered veined leaves */}
          <path d="M38 18 C44 36, 58 45, 66 40 C61 25, 49 16, 38 18 Z" fill="currentColor" fillOpacity="0.06" strokeWidth="0.95" opacity="0.78" />
          <path d="M76 24 C86 6, 104 6, 110 15 C100 26, 86 27, 76 24 Z" fill="currentColor" fillOpacity="0.06" strokeWidth="0.9" opacity="0.72" />
          <path d="M114 34 C122 52, 139 58, 148 51 C141 37, 126 31, 114 34 Z" fill="currentColor" fillOpacity="0.06" strokeWidth="0.9" opacity="0.68" />
          <path d="M152 46 C164 28, 182 28, 188 37 C176 47, 162 49, 152 46 Z" strokeWidth="0.85" opacity="0.6" />
          <path d="M18 42 C36 48, 45 62, 40 70 C25 65, 16 53, 18 42 Z" fill="currentColor" fillOpacity="0.06" strokeWidth="0.95" opacity="0.76" />
          <path d="M24 80 C6 88, 6 106, 15 112 C26 102, 27 88, 24 80 Z" fill="currentColor" fillOpacity="0.06" strokeWidth="0.9" opacity="0.7" />
          <path d="M34 118 C52 126, 58 144, 51 152 C37 145, 31 130, 34 118 Z" strokeWidth="0.9" opacity="0.64" />
          {/* Curling tendril */}
          <path d="M178 52 C194 58, 198 72, 188 76 C181 78, 179 71, 184 68" strokeWidth="0.8" opacity="0.52" />
          {/* Open 5-petal wildflower */}
          <g transform="translate(108 78)" strokeWidth="0.95" opacity="0.86">
            {[0, 72, 144, 216, 288].map((deg) => (
              <ellipse key={deg} cx="0" cy="-10" rx="4.4" ry="7.4" transform={`rotate(${deg})`} fill="currentColor" fillOpacity="0.09" />
            ))}
            <circle cx="0" cy="0" r="2.8" fill="currentColor" fillOpacity="0.6" stroke="none" />
          </g>
          {/* Smaller side blossom */}
          <g transform="translate(160 72)" strokeWidth="0.85" opacity="0.68">
            {[0, 60, 120, 180, 240, 300].map((deg) => (
              <ellipse key={deg} cx="0" cy="-5.4" rx="2.4" ry="4.2" transform={`rotate(${deg})`} />
            ))}
            <circle cx="0" cy="0" r="1.5" fill="currentColor" stroke="none" />
          </g>
        </g>
      </svg>
    );
  }

  if (theme === 'slavic') {
    return (
      <svg viewBox="0 0 228 228" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        {/* Authentic vyshyvanka stepped border */}
        <path d="M8 8 H172 M8 8 V172" strokeWidth="1.3" opacity="0.85" />
        <path d="M16 16 H148 M16 16 V148" strokeWidth="0.8" strokeDasharray="3 3" opacity="0.5" />
        {/* Stepped corner diamonds chain */}
        {[58, 98, 138].map((pos) => (
          <g key={pos}>
            <SownFieldRhombus cx={pos} cy={28} r={7.5} strokeWidth={0.85} />
            <SownFieldRhombus cx={28} cy={pos} r={7.5} strokeWidth={0.85} />
          </g>
        ))}
        {/* Corner Alatyr + Sown Field medallion */}
        <g transform="translate(68 68)" strokeWidth="1.05" opacity="0.9">
          <rect x="-18" y="-18" width="36" height="36" />
          <rect x="-18" y="-18" width="36" height="36" transform="rotate(45)" />
          <polygon points="0,-28 7,-7 28,0 7,7 0,28 -7,7 -28,0 -7,-7" fill="currentColor" fillOpacity="0.08" />
          <SownFieldRhombus cx={0} cy={0} r={9} strokeWidth={0.9} />
        </g>
        {/* Finial hooks (кривульки) */}
        <path d="M172 8 L184 15 L172 22 L166 15" strokeWidth="0.9" opacity="0.62" />
        <path d="M8 172 L15 184 L22 172 L15 166" strokeWidth="0.9" opacity="0.62" />
      </svg>
    );
  }

  if (theme === 'celtic') {
    // True over-under woven square corner knot + braided border
    return (
      <svg viewBox="0 0 228 228" fill="none" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
        <path d="M8 8 H172" stroke="currentColor" strokeWidth="1.3" opacity="0.78" />
        <path d="M8 8 V172" stroke="currentColor" strokeWidth="1.3" opacity="0.78" />
        <path d="M22 22 H152" stroke="currentColor" strokeWidth="0.85" opacity="0.45" />
        <path d="M22 22 V152" stroke="currentColor" strokeWidth="0.85" opacity="0.45" />
        {/* Woven horizontal border twist */}
        {[92, 128].map((x) => (
          <g key={`h-${x}`}>
            <path d={`M${x} 10 C${x + 10} 10 ${x + 12} 20 ${x + 22} 20`} stroke="currentColor" strokeWidth="1.7" opacity="0.68" />
            <path d={`M${x} 20 C${x + 10} 20 ${x + 12} 10 ${x + 22} 10`} stroke="var(--bg-canvas)" strokeWidth="5.2" />
            <path d={`M${x} 20 C${x + 10} 20 ${x + 12} 10 ${x + 22} 10`} stroke="currentColor" strokeWidth="1.7" opacity="0.85" />
          </g>
        ))}
        {/* Woven vertical border twist */}
        {[92, 128].map((y) => (
          <g key={`v-${y}`}>
            <path d={`M10 ${y} C10 ${y + 10} 20 ${y + 12} 20 ${y + 22}`} stroke="currentColor" strokeWidth="1.7" opacity="0.68" />
            <path d={`M20 ${y} C20 ${y + 10} 10 ${y + 12} 10 ${y + 22}`} stroke="var(--bg-canvas)" strokeWidth="5.2" />
            <path d={`M20 ${y} C20 ${y + 10} 10 ${y + 12} 10 ${y + 22}`} stroke="currentColor" strokeWidth="1.7" opacity="0.85" />
          </g>
        ))}
        {/* True over-under interlaced corner knot */}
        <g transform="translate(56 56)">
          {/* Ring underneath */}
          <circle cx="0" cy="0" r="19" stroke="currentColor" strokeWidth="2.1" opacity="0.72" />
          {/* First diamond-oval loop weaving OVER top-bottom */}
          <rect x="-20" y="-11" width="40" height="22" rx="11" stroke="var(--bg-canvas)" strokeWidth="5.8" />
          <rect x="-20" y="-11" width="40" height="22" rx="11" stroke="currentColor" strokeWidth="2" opacity="0.88" />
          {/* Second perpendicular oval loop weaving OVER left-right */}
          <rect x="-11" y="-20" width="22" height="40" rx="11" stroke="var(--bg-canvas)" strokeWidth="5.8" />
          <rect x="-11" y="-20" width="22" height="40" rx="11" stroke="currentColor" strokeWidth="2" opacity="0.92" />
          {/* Restore one side of horizontal loop OVER for authentic alternating weave */}
          <path d="M-20,0 C-20,-6 -15,-11 -9,-11 H9" stroke="var(--bg-canvas)" strokeWidth="5.6" />
          <path d="M-20,0 C-20,-6 -15,-11 -9,-11 H9" stroke="currentColor" strokeWidth="2" opacity="0.92" />
          <circle cx="0" cy="0" r="3" fill="currentColor" fillOpacity="0.45" />
        </g>
      </svg>
    );
  }

  // runes: carved Nordic arc inscribed with authentic Elder Futhark glyphs
  const cornerRunes = [0, 2, 7, 8, 9, 11];
  return (
    <svg viewBox="0 0 228 228" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" className={className} style={wrapStyle} aria-hidden="true">
      <line x1="10" y1="10" x2="184" y2="10" strokeWidth="1" opacity="0.6" />
      <line x1="10" y1="10" x2="10" y2="184" strokeWidth="1" opacity="0.6" />
      <path d="M10 144 A134 134 0 0 0 144 10" strokeWidth="1.15" opacity="0.78" />
      <path d="M10 108 A98 98 0 0 0 108 10" strokeWidth="0.9" opacity="0.52" />
      <path d="M10 154 A144 144 0 0 0 154 10" strokeWidth="0.7" strokeDasharray="3 6" opacity="0.42" />
      {/* Authentic carved runes oriented radially along the stone ring */}
      {cornerRunes.map((runeIdx, i) => {
        const deg = 12 + i * 13.2;
        const rad = (deg * Math.PI) / 180;
        const r = 121;
        const cx = 10 + Math.cos(rad) * r;
        const cy = 10 + Math.sin(rad) * r;
        return (
          <g
            key={runeIdx}
            transform={`translate(${cx.toFixed(1)} ${cy.toFixed(1)}) rotate(${deg - 90}) scale(0.68)`}
          >
            <path d={ELDER_RUNES[runeIdx].d} strokeWidth="1.5" opacity="0.88" />
          </g>
        );
      })}
      {/* Subtle carved inner Algiz ward */}
      <g transform="translate(52 52) rotate(-45) scale(1.1)" opacity="0.72">
        <path d={ELDER_RUNES[7].d} strokeWidth="1.2" />
      </g>
    </svg>
  );
};

/* ───────── 3. ATMOSPHERE CORNER ACCENTS (distinct for Atmosphere style) ───────── */

export const EverydayAtmosphereCorners: React.FC<{
  theme: EverydayTheme;
  isAnimated: boolean;
  safeSpeed: number;
  palette: string[];
}> = ({ theme, isAnimated, safeSpeed, palette }) => {
  const shimmerStyle = isAnimated
    ? { animationDuration: `${(5.2 / safeSpeed).toFixed(2)}s` }
    : undefined;

  if (theme === 'tech') {
    return (
      <svg viewBox="0 0 420 260" className="hidden sm:block absolute top-12 right-0 w-[360px] h-[220px] text-[var(--accent)] opacity-45" fill="none" stroke="currentColor">
        <path d="M120 40 L200 72 L270 36 L345 92 L405 64" strokeWidth="0.9" strokeDasharray="3 5" opacity="0.6" />
        <path d="M200 72 L245 142 L345 92" strokeWidth="0.85" opacity="0.5" />
        <path d="M245 142 L335 168 L405 130" strokeWidth="0.8" strokeDasharray="2 5" opacity="0.45" />
        {[
          [120, 40, 3],
          [200, 72, 4.5],
          [270, 36, 3],
          [345, 92, 5],
          [405, 64, 3.5],
          [245, 142, 4],
          [335, 168, 3],
        ].map(([cx, cy, r], i) => (
          <g key={i} className={isAnimated ? 'ms-ambient-shimmer' : ''} style={isAnimated ? { animationDelay: `${i * 0.55}s`, ...shimmerStyle } : undefined}>
            <circle cx={cx} cy={cy} r={r * 2.2} fill={palette[0]} fillOpacity="0.16" stroke="none" />
            <circle cx={cx} cy={cy} r={r} fill="var(--bg-canvas)" strokeWidth="1.2" />
            <circle cx={cx} cy={cy} r={r * 0.4} fill="currentColor" stroke="none" />
          </g>
        ))}
      </svg>
    );
  }

  if (theme === 'botanical') {
    const swayStyle = isAnimated ? { animationDuration: `${(8.5 / safeSpeed).toFixed(2)}s` } : undefined;
    return (
      <svg viewBox="0 0 280 260" className="hidden sm:block absolute bottom-0 left-0 lg:left-64 w-56 h-52 text-[var(--accent)] opacity-36" fill="currentColor">
        <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={swayStyle}>
          <path d="M18 260 Q28 190 56 142 Q40 202 36 260 Z" opacity="0.55" />
          <path d="M48 260 Q68 182 112 132 Q80 198 68 260 Z" opacity="0.45" />
          <path d="M84 260 Q98 206 138 176 Q112 218 102 260 Z" opacity="0.38" />
          <path d="M12 260 Q10 212 24 188 Q22 224 24 260 Z" opacity="0.5" />
        </g>
      </svg>
    );
  }

  if (theme === 'slavic') {
    return (
      <svg viewBox="0 0 240 240" className="hidden md:block absolute top-14 right-4 w-48 h-48 text-[var(--accent)] opacity-32" fill="none" stroke="currentColor" strokeWidth="1">
        <g transform="translate(130 98)" className={isAnimated ? 'ms-ambient-shimmer' : ''} style={shimmerStyle}>
          <circle cx="0" cy="0" r="68" strokeDasharray="3 6" opacity="0.65" />
          <circle cx="0" cy="0" r="52" opacity="0.4" />
          <rect x="-34" y="-34" width="68" height="68" opacity="0.55" />
          <rect x="-34" y="-34" width="68" height="68" transform="rotate(45)" opacity="0.55" />
          <circle cx="0" cy="0" r="10" fill={palette[0]} fillOpacity="0.28" stroke="none" />
        </g>
      </svg>
    );
  }

  if (theme === 'celtic') {
    return (
      <svg viewBox="0 0 220 220" className="hidden md:block absolute top-14 right-6 w-44 h-44 text-[var(--accent)] opacity-30" fill="none" stroke="currentColor" strokeWidth="1.2">
        <g transform="translate(110 100)" className={isAnimated ? 'ms-ambient-shimmer' : ''} style={shimmerStyle}>
          <circle cx="0" cy="0" r="62" opacity="0.55" />
          <circle cx="0" cy="0" r="54" strokeDasharray="2 6" opacity="0.45" />
          {[0, 120, 240].map((deg) => (
            <path
              key={deg}
              transform={`rotate(${deg})`}
              d="M0,0 C12,-14 26,-16 26,-4 C26,8 12,12 6,2 C2,-4 6,-12 14,-10"
              opacity="0.72"
            />
          ))}
        </g>
      </svg>
    );
  }

  // runes: faint glowing Nordic concentric compass halo
  return (
    <svg viewBox="0 0 260 260" className="hidden md:block absolute top-12 right-4 w-52 h-52 text-[var(--accent)] opacity-30" fill="none" stroke="currentColor" strokeWidth="1">
      <g transform="translate(135 112)" className={isAnimated ? 'ms-ambient-shimmer' : ''} style={shimmerStyle}>
        <circle cx="0" cy="0" r="76" strokeDasharray="2 7" opacity="0.65" />
        <circle cx="0" cy="0" r="58" opacity="0.45" />
        {[0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330].map((deg) => (
          <line key={deg} x1="0" y1="-70" x2="0" y2="-62" transform={`rotate(${deg})`} strokeWidth="1.3" opacity="0.7" />
        ))}
      </g>
    </svg>
  );
};

/* ───────── 4. BOTTOM-RIGHT HERO SCENES (DISTINCT FOR ALL 3 STYLES) ───────── */

export const EverydayCornerHero: React.FC<{
  theme: EverydayTheme;
  styleMode: Exclude<AmbientStyleMode, 'off'>;
  isAnimated: boolean;
  safeSpeed: number;
  palette: string[];
}> = ({ theme, styleMode, isAnimated, safeSpeed, palette }) => {
  const isAtmo = styleMode === 'atmosphere';
  const glowColor = isAtmo ? palette[0] : 'var(--accent)';
  const shimmerStyle = isAnimated
    ? { animationDuration: `${(4.2 / safeSpeed).toFixed(2)}s` }
    : undefined;
  const swayStyle = isAnimated
    ? { animationDuration: `${(6.4 / safeSpeed).toFixed(2)}s` }
    : undefined;

  /* ── TECH: Distinct Engraving Workstation / Ornament P2P Hub / Atmosphere Backlit Hub ── */
  if (theme === 'tech') {
    if (styleMode === 'engraving') {
      // Detailed architectural wireframe desktop workstation + open laptop + smartphone
      return (
        <svg width="132" height="94" viewBox="0 0 144 100" fill="none" stroke="currentColor" strokeWidth="1.15" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
          {/* Baseline */}
          <line x1="6" y1="88" x2="138" y2="88" opacity="0.4" />
          {/* Desktop monitor (rear left) */}
          <rect x="14" y="18" width="60" height="40" rx="3.5" />
          <rect x="18" y="22" width="52" height="30" rx="1.5" strokeWidth="0.8" opacity="0.65" />
          {/* Subtle architectural UI wireframe inside monitor */}
          <rect x="21" y="25" width="12" height="24" rx="1" strokeWidth="0.65" opacity="0.48" />
          <line x1="36" y1="28" x2="66" y2="28" strokeWidth="0.7" opacity="0.55" />
          <rect x="36" y="32" width="14" height="10" rx="1" strokeWidth="0.65" opacity="0.42" />
          <rect x="52" y="32" width="14" height="10" rx="1" strokeWidth="0.65" opacity="0.42" />
          <line x1="36" y1="46" x2="62" y2="46" strokeWidth="0.65" opacity="0.4" />
          {/* Monitor pedestal */}
          <path d="M40 58 L38 69 M48 58 L50 69 M30 69 H58" strokeWidth="1.15" />
          {/* Sleek open laptop (center-right) */}
          <path d="M68 48 H110 V72 H68 Z" fill="var(--bg-canvas)" fillOpacity="0.9" />
          <rect x="71" y="51" width="36" height="18" rx="1" strokeWidth="0.7" opacity="0.55" />
          <line x1="74" y1="56" x2="94" y2="56" strokeWidth="0.65" opacity="0.45" />
          <line x1="74" y1="60" x2="100" y2="60" strokeWidth="0.65" opacity="0.38" />
          <path d="M68 72 L58 84 H120 L110 72 Z" />
          {/* Keyboard rows on laptop deck */}
          <line x1="68" y1="76" x2="110" y2="76" strokeWidth="0.6" strokeDasharray="3 2" opacity="0.45" />
          <line x1="66" y1="79" x2="112" y2="79" strokeWidth="0.6" strokeDasharray="4 2" opacity="0.45" />
          <rect x="83" y="81" width="12" height="2" rx="0.5" strokeWidth="0.6" opacity="0.5" />
          {/* Standing smartphone (right) */}
          <rect x="118" y="48" width="18" height="34" rx="3" fill="var(--bg-canvas)" fillOpacity="0.9" />
          <line x1="124" y1="52" x2="130" y2="52" strokeWidth="0.7" opacity="0.5" />
          <line x1="121" y1="58" x2="133" y2="58" strokeWidth="0.65" opacity="0.45" />
          <line x1="121" y1="63" x2="130" y2="63" strokeWidth="0.65" opacity="0.38" />
          <rect x="122" y="68" width="10" height="8" rx="1" strokeWidth="0.65" opacity="0.42" />
          <line x1="124" y1="79" x2="130" y2="79" strokeWidth="0.8" opacity="0.55" />
        </svg>
      );
    }

    // Ornament & Atmosphere: Isometric Family P2P Hub (NAS cube + Monitor + Laptop + Tablet + Phone + routed PCB traces)
    return (
      <svg width="142" height="104" viewBox="0 0 156 112" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        {isAtmo && (
          <ellipse
            cx="78"
            cy="58"
            rx="62"
            ry="44"
            fill={glowColor}
            fillOpacity="0.14"
            stroke="none"
            className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
            style={shimmerStyle}
          />
        )}
        {/* Chamfered PCB / fiber routing links from central hub */}
        <path d="M78 44 L78 30 L56 30" strokeWidth="0.95" strokeDasharray={isAtmo ? '2 3' : undefined} opacity="0.62" />
        <path d="M78 44 L96 32 H112" strokeWidth="0.95" strokeDasharray={isAtmo ? '2 3' : undefined} opacity="0.62" />
        <path d="M68 62 L52 72 V82" strokeWidth="0.9" strokeDasharray="3 3" opacity="0.52" />
        <path d="M88 62 L112 72 V80" strokeWidth="0.9" strokeDasharray="3 3" opacity="0.52" />
        {/* Desktop monitor (top-left) */}
        <g transform="translate(10 14)">
          <rect x="0" y="0" width="46" height="32" rx="3" fill={isAtmo ? 'var(--bg-surface)' : 'var(--bg-canvas)'} fillOpacity={isAtmo ? 0.92 : 0.78} />
          <rect x="4" y="4" width="38" height="22" rx="1.2" strokeWidth="0.7" opacity="0.6" />
          <line x1="8" y1="9" x2="22" y2="9" strokeWidth="0.7" opacity="0.55" />
          <line x1="8" y1="14" x2="36" y2="14" strokeWidth="0.6" opacity="0.4" />
          <rect x="8" y="18" width="12" height="5" rx="0.8" strokeWidth="0.6" opacity="0.45" />
          <rect x="24" y="18" width="12" height="5" rx="0.8" strokeWidth="0.6" opacity="0.45" />
          <path d="M18 32 L16 38 H30 L28 32" strokeWidth="1" />
        </g>
        {/* Open laptop (top-right) */}
        <g transform="translate(108 16)">
          <rect x="4" y="0" width="32" height="22" rx="2" fill={isAtmo ? 'var(--bg-surface)' : 'var(--bg-canvas)'} fillOpacity={isAtmo ? 0.92 : 0.78} />
          <rect x="7" y="3" width="26" height="16" rx="1" strokeWidth="0.65" opacity="0.55" />
          <line x1="10" y1="8" x2="26" y2="8" strokeWidth="0.65" opacity="0.5" />
          <line x1="10" y1="13" x2="22" y2="13" strokeWidth="0.6" opacity="0.4" />
          <path d="M4 22 L-1 29 H41 L36 22 Z" />
          <line x1="6" y1="25.5" x2="34" y2="25.5" strokeWidth="0.6" strokeDasharray="2.5 2" opacity="0.48" />
        </g>
        {/* Central isometric home NAS / Router Hub */}
        <g transform="translate(78 56)">
          <polygon points="0,-16 18,-7 0,2 -18,-7" fill={isAtmo ? 'var(--bg-elevated)' : 'var(--bg-canvas)'} fillOpacity="0.94" />
          <polygon points="-18,-7 0,2 0,18 -18,9" fill={isAtmo ? 'var(--bg-surface)' : 'var(--bg-canvas)'} fillOpacity="0.92" />
          <polygon points="18,-7 0,2 0,18 18,9" fill={isAtmo ? 'var(--bg-subtle)' : 'var(--bg-canvas)'} fillOpacity="0.9" />
          {/* Tiny antenna fin + disk bay lines */}
          <line x1="-13" y1="3" x2="-4" y2="7.5" strokeWidth="0.7" opacity="0.55" />
          <line x1="-13" y1="7" x2="-4" y2="11.5" strokeWidth="0.7" opacity="0.45" />
          {/* Calm breathing LED indicators (NO flying particles) */}
          {[
            [6, 6],
            [11, 3.5],
          ].map(([cx, cy], idx) => (
            <circle
              key={idx}
              cx={cx}
              cy={cy}
              r={isAtmo ? 2.1 : 1.7}
              fill={glowColor}
              stroke="none"
              className={isAnimated ? 'ms-ambient-shimmer' : ''}
              style={isAnimated ? { animationDelay: `${idx * 0.9}s`, ...shimmerStyle } : undefined}
            />
          ))}
        </g>
        {/* Tablet (bottom-left) */}
        <g transform="translate(36 74)">
          <rect x="0" y="0" width="30" height="28" rx="3" fill={isAtmo ? 'var(--bg-surface)' : 'var(--bg-canvas)'} fillOpacity={isAtmo ? 0.92 : 0.78} />
          <rect x="3.5" y="3.5" width="23" height="19" rx="1" strokeWidth="0.65" opacity="0.52" />
          <line x1="7" y1="9" x2="21" y2="9" strokeWidth="0.65" opacity="0.45" />
          <line x1="7" y1="14" x2="17" y2="14" strokeWidth="0.6" opacity="0.4" />
          <circle cx="15" cy="25.2" r="1" fill="currentColor" stroke="none" />
        </g>
        {/* Smartphone (bottom-right) */}
        <g transform="translate(104 72)">
          <rect x="0" y="0" width="18" height="30" rx="3" fill={isAtmo ? 'var(--bg-surface)' : 'var(--bg-canvas)'} fillOpacity={isAtmo ? 0.92 : 0.78} />
          <line x1="6" y1="3.5" x2="12" y2="3.5" strokeWidth="0.65" opacity="0.5" />
          <line x1="3.5" y1="9" x2="14.5" y2="9" strokeWidth="0.65" opacity="0.48" />
          <rect x="3.5" y="13" width="11" height="8" rx="1" strokeWidth="0.6" opacity="0.42" />
          <line x1="6" y1="26" x2="12" y2="26" strokeWidth="0.8" opacity="0.55" />
        </g>
      </svg>
    );
  }

  /* ── BOTANICAL: Distinct swaying herbarium sprig / lush meadow bouquet / dusk garden ── */
  if (theme === 'botanical') {
    if (styleMode === 'engraving') {
      return (
        <svg width="96" height="106" viewBox="0 0 100 112" fill="none" stroke="currentColor" strokeWidth="1.15" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
          <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={swayStyle}>
            <path d="M52 106 Q46 72 56 38" />
            <path d="M50 86 Q28 78 20 62 Q39 62 50 86 Z" />
            <path d="M50 86 Q34 74 22 63" strokeWidth="0.65" opacity="0.5" />
            <path d="M51 74 Q74 68 82 50 Q64 52 51 74 Z" />
            <path d="M51 74 Q68 62 80 51" strokeWidth="0.65" opacity="0.5" />
            <g transform="translate(56 34)">
              {[0, 45, 90, 135, 180, 225, 270, 315].map((deg) => (
                <ellipse key={deg} cx="0" cy="-12" rx="3.4" ry="8.5" transform={`rotate(${deg})`} fill="currentColor" fillOpacity="0.06" />
              ))}
              <circle cx="0" cy="0" r="4.5" fill="var(--bg-canvas)" />
              <circle cx="0" cy="0" r="2.2" fill="currentColor" fillOpacity="0.55" stroke="none" />
            </g>
          </g>
        </svg>
      );
    }

    return (
      <svg width="114" height="114" viewBox="0 0 120 120" fill="none" stroke="currentColor" strokeWidth="1.15" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        {isAtmo && (
          <circle
            cx="62"
            cy="52"
            r="44"
            fill={glowColor}
            fillOpacity="0.12"
            stroke="none"
            className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
            style={shimmerStyle}
          />
        )}
        {/* Background grass blades */}
        <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={isAnimated ? { animationDuration: `${(5.4 / safeSpeed).toFixed(2)}s`, animationDelay: '-1.2s' } : undefined}>
          <path d="M40 112 Q28 84 22 64" opacity="0.48" />
          <path d="M84 112 Q96 86 104 68" opacity="0.45" />
        </g>
        {/* Secondary bud stem */}
        <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={isAnimated ? { animationDuration: `${(7.1 / safeSpeed).toFixed(2)}s`, animationDelay: '-0.8s' } : undefined}>
          <path d="M74 112 Q84 82 90 52" opacity="0.82" />
          <path d="M82 86 Q98 80 104 68 Q90 70 82 86 Z" fill="currentColor" fillOpacity={isAtmo ? 0.22 : 0.08} />
          <g transform="translate(90 48)">
            {[0, 72, 144, 216, 288].map((deg) => (
              <ellipse
                key={deg}
                cx="0"
                cy="-7"
                rx="3.2"
                ry="5.5"
                transform={`rotate(${deg})`}
                fill={isAtmo ? palette[1] : 'currentColor'}
                fillOpacity={isAtmo ? 0.22 : 0.1}
              />
            ))}
            <circle cx="0" cy="0" r="2.6" fill={glowColor} fillOpacity={isAtmo ? 0.9 : 0.6} stroke="none" />
          </g>
        </g>
        {/* Main tall blooming stem */}
        <g className={isAnimated ? 'ms-ambient-botanical-sway' : ''} style={swayStyle}>
          <path d="M56 112 Q46 78 52 40" strokeWidth="1.25" />
          <path d="M52 88 Q28 80 20 62 Q40 62 52 88 Z" fill="currentColor" fillOpacity={isAtmo ? 0.26 : 0.1} />
          <path d="M51 74 Q74 66 80 48 Q62 52 51 74 Z" fill="currentColor" fillOpacity={isAtmo ? 0.24 : 0.09} />
          <g transform="translate(52 36)">
            {[0, 60, 120, 180, 240, 300].map((deg) => (
              <ellipse
                key={deg}
                cx="0"
                cy="-12.5"
                rx="5"
                ry="9.2"
                transform={`rotate(${deg})`}
                fill={isAtmo ? palette[0] : 'currentColor'}
                fillOpacity={isAtmo ? 0.22 : 0.1}
              />
            ))}
            <circle
              cx="0"
              cy="0"
              r="4.5"
              fill={isAtmo ? '#fde68a' : glowColor}
              fillOpacity={isAtmo ? 0.95 : 0.68}
              stroke="none"
              className={isAnimated ? 'ms-ambient-shimmer' : ''}
              style={shimmerStyle}
            />
          </g>
        </g>
      </svg>
    );
  }

  /* ── SLAVIC: Alatyr / 3-Tier Tree of Life / Bereginya Mandala ── */
  if (theme === 'slavic') {
    if (styleMode === 'engraving') {
      // Engraved Alatyr 8-point sacred star
      return (
        <svg width="96" height="96" viewBox="0 0 100 100" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
          <rect x="26" y="26" width="48" height="48" opacity="0.82" />
          <rect x="26" y="26" width="48" height="48" transform="rotate(45 50 50)" opacity="0.82" />
          <polygon points="50,8 57,43 92,50 57,57 50,92 43,57 8,50 43,43" fill="currentColor" fillOpacity="0.06" />
          <SownFieldRhombus cx={50} cy={50} r={14} strokeWidth={1.05} />
          {/* Cardinal stepped ticks */}
          {[0, 90, 180, 270].map((deg) => (
            <path key={deg} d="M46 15 L50 11 L54 15" transform={`rotate(${deg} 50 50)`} strokeWidth="0.9" opacity="0.6" />
          ))}
        </svg>
      );
    }

    if (styleMode === 'ornament') {
      // Authentic 3-Tier Slavic Tree of Life (Древо Жизни)
      return (
        <svg width="104" height="114" viewBox="0 0 110 120" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
          {/* Tier 1: Roots & earth plinth */}
          <path d="M22 108 H88" opacity="0.55" />
          <path d="M55 96 L38 108 M55 96 L72 108 M55 96 L55 108" opacity="0.72" />
          <polygon points="55,86 68,96 55,106 42,96" fill="currentColor" fillOpacity="0.06" />
          {/* Tier 2: Stepped diamond trunk */}
          <line x1="55" y1="86" x2="55" y2="28" strokeWidth="1.4" />
          <SownFieldRhombus cx={55} cy={70} r={11} strokeWidth={1.05} />
          {/* Symmetrical lower arching branches */}
          <path d="M55 62 C36 62 22 52 20 38" />
          <path d="M55 62 C74 62 88 52 90 38" />
          <path d="M20 38 L14 44 M20 38 L26 44" strokeWidth="0.95" opacity="0.7" />
          <path d="M90 38 L84 44 M90 38 L96 44" strokeWidth="0.95" opacity="0.7" />
          {/* Flanking diamond blossoms */}
          <polygon points="20,27 27,34 20,41 13,34" fill="currentColor" fillOpacity="0.08" />
          <polygon points="90,27 97,34 90,41 83,34" fill="currentColor" fillOpacity="0.08" />
          {/* Tier 3: Crown Alatyr solar star */}
          <path d="M55 46 C42 42 36 32 34 22" opacity="0.78" />
          <path d="M55 46 C68 42 74 32 76 22" opacity="0.78" />
          <g transform="translate(55 24)">
            <rect x="-10" y="-10" width="20" height="20" />
            <rect x="-10" y="-10" width="20" height="20" transform="rotate(45)" />
            <circle
              cx="0"
              cy="0"
              r="4"
              fill="var(--accent)"
              fillOpacity="0.85"
              stroke="none"
              className={isAnimated ? 'ms-ambient-shimmer' : ''}
              style={shimmerStyle}
            />
          </g>
        </svg>
      );
    }

    // Atmosphere: Illuminated Bereginya guardian inside luminous Alatyr mandala
    return (
      <svg width="108" height="108" viewBox="0 0 112 112" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        <circle
          cx="56"
          cy="56"
          r="46"
          fill={glowColor}
          fillOpacity="0.14"
          stroke="none"
          className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
          style={shimmerStyle}
        />
        <circle cx="56" cy="56" r="44" strokeDasharray="3 5" opacity="0.55" />
        <rect x="28" y="28" width="56" height="56" transform="rotate(45 56 56)" opacity="0.38" />
        {/* Stylized Bereginya geometric figure */}
        <g transform="translate(56 56)">
          {/* Diamond head with solar crown */}
          <polygon points="0,-28 6,-22 0,-16 -6,-22" fill="var(--bg-surface)" fillOpacity="0.85" />
          <path d="M-9,-28 L0,-36 L9,-28" opacity="0.72" />
          {/* Raised protective arms */}
          <path d="M-16,-24 V-12 L0,-6 L16,-12 V-24" strokeWidth="1.35" />
          {/* Flared diamond skirt (sown field base) */}
          <polygon points="0,-6 18,22 0,32 -18,22" fill="var(--bg-surface)" fillOpacity="0.88" />
          <SownFieldRhombus cx={0} cy={14} r={10} strokeWidth={0.95} />
          {/* Warm glowing heart core */}
          <circle
            cx="0"
            cy="-6"
            r="3.2"
            fill={glowColor}
            stroke="none"
            className={isAnimated ? 'ms-ambient-shimmer' : ''}
            style={shimmerStyle}
          />
        </g>
      </svg>
    );
  }

  /* ── CELTIC: True Over-Under Weave (Triskelion / Triquetra+Circle / Shield Knot) ── */
  if (theme === 'celtic') {
    if (styleMode === 'engraving') {
      // Authentic La Tène Triskelion (3 rotational spirals)
      return (
        <svg width="96" height="96" viewBox="0 0 100 100" fill="none" stroke="currentColor" strokeLinecap="round" className="text-[var(--accent)]">
          <circle cx="50" cy="50" r="40" strokeWidth="1.2" opacity="0.72" />
          <circle cx="50" cy="50" r="35" strokeWidth="0.75" opacity="0.42" />
          {[0, 120, 240].map((deg) => (
            <g key={deg} transform={`translate(50 50) rotate(${deg})`}>
              <path
                d="M0,0 C4,-12 18,-20 26,-12 C32,-4 26,8 16,6 C9,5 8,-2 13,-5 C16,-7 20,-4 18,-1"
                strokeWidth="1.8"
                opacity="0.9"
              />
            </g>
          ))}
          <circle cx="50" cy="50" r="2.6" fill="currentColor" stroke="none" opacity="0.8" />
        </svg>
      );
    }

    if (styleMode === 'ornament') {
      // True over-under interwoven Triquetra inside continuous circle
      const arcD = 'M50,14 C69,30 69,56 50,64 C31,56 31,30 50,14';
      return (
        <svg width="102" height="102" viewBox="0 0 100 100" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
          {/* Outer faint framing ring */}
          <circle cx="50" cy="50" r="44" stroke="currentColor" strokeWidth="0.85" strokeDasharray="2 5" opacity="0.45" />
          {/* Base continuous circle */}
          <circle cx="50" cy="50" r="26" stroke="currentColor" strokeWidth="2.8" opacity="0.82" />
          {/* Three pointed vesica arcs with background cut-out halos */}
          {[0, 120, 240].map((deg) => (
            <g key={deg} transform={`rotate(${deg} 50 50)`}>
              <path d={arcD} stroke="var(--bg-canvas)" strokeWidth="7.4" />
              <path d={arcD} stroke="currentColor" strokeWidth="2.8" opacity="0.92" />
            </g>
          ))}
          {/* Re-draw short circle segments OVER alternate crossing for authentic over-under rhythm */}
          {[32, 152, 272].map((startDeg) => {
            const a1 = ((startDeg - 16) * Math.PI) / 180;
            const a2 = ((startDeg + 16) * Math.PI) / 180;
            const x1 = 50 + Math.cos(a1) * 26;
            const y1 = 50 + Math.sin(a1) * 26;
            const x2 = 50 + Math.cos(a2) * 26;
            const y2 = 50 + Math.sin(a2) * 26;
            const seg = `M${x1.toFixed(1)},${y1.toFixed(1)} A26,26 0 0 1 ${x2.toFixed(1)},${y2.toFixed(1)}`;
            return (
              <g key={startDeg}>
                <path d={seg} stroke="var(--bg-canvas)" strokeWidth="7.2" />
                <path d={seg} stroke="currentColor" strokeWidth="2.8" opacity="0.94" />
              </g>
            );
          })}
          <circle
            cx="50"
            cy="50"
            r="3.2"
            fill="currentColor"
            stroke="none"
            className={isAnimated ? 'ms-ambient-shimmer' : ''}
            style={shimmerStyle}
          />
        </svg>
      );
    }

    // Atmosphere: Luminous Celtic Shield Knot (4-corner interwoven protective loop)
    return (
      <svg width="106" height="106" viewBox="0 0 100 100" fill="none" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        <circle
          cx="50"
          cy="50"
          r="42"
          fill={glowColor}
          fillOpacity="0.14"
          stroke="none"
          className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
          style={shimmerStyle}
        />
        <circle cx="50" cy="50" r="39" stroke="currentColor" strokeWidth="1" opacity="0.52" />
        {/* Four interlaced corner shield loops */}
        {[0, 90, 180, 270].map((deg) => (
          <g key={deg} transform={`rotate(${deg} 50 50)`}>
            <path d="M22,22 C36,22 46,32 50,48" stroke="var(--bg-canvas)" strokeWidth="6.4" />
            <path d="M22,22 C36,22 46,32 50,48" stroke="currentColor" strokeWidth="2.6" opacity="0.9" />
            <path d="M22,22 C22,36 32,46 48,50" stroke="var(--bg-canvas)" strokeWidth="6.4" />
            <path d="M22,22 C22,36 32,46 48,50" stroke="currentColor" strokeWidth="2.6" opacity="0.82" />
          </g>
        ))}
        {/* Square frame woven over */}
        <rect x="22" y="22" width="56" height="56" rx="14" stroke="currentColor" strokeWidth="1.6" opacity="0.65" />
        <circle
          cx="50"
          cy="50"
          r="6"
          fill="var(--bg-canvas)"
          stroke="currentColor"
          strokeWidth="1.6"
        />
        <circle
          cx="50"
          cy="50"
          r="3.2"
          fill={glowColor}
          stroke="none"
          className={isAnimated ? 'ms-ambient-shimmer' : ''}
          style={shimmerStyle}
        />
      </svg>
    );
  }

  /* ── RUNES: Ægishjálmur / Vegvísir / Moonlit Carved Runestone ── */
  if (styleMode === 'engraving') {
    // Authentic Ægishjálmur (Helm of Awe) — 8 radial trident arms + concentric rings
    return (
      <svg width="98" height="98" viewBox="0 0 100 100" fill="none" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        <circle cx="50" cy="50" r="39" opacity="0.48" />
        <circle cx="50" cy="50" r="14" opacity="0.65" />
        {[0, 45, 90, 135, 180, 225, 270, 315].map((deg) => (
          <g key={deg} transform={`rotate(${deg} 50 50)`}>
            <line x1="50" y1="50" x2="50" y2="12" strokeWidth="1.35" />
            {/* Classic triple trident prongs */}
            <path d="M43 21 Q50 26 57 21" strokeWidth="1.25" />
            <line x1="43" y1="21" x2="43" y2="15" />
            <line x1="57" y1="21" x2="57" y2="15" />
            {/* Triple concentric cross-bars */}
            <line x1="46" y1="29" x2="54" y2="29" />
            <line x1="46" y1="34" x2="54" y2="34" />
            <line x1="46" y1="39" x2="54" y2="39" />
          </g>
        ))}
        <circle cx="50" cy="50" r="4" fill="var(--bg-canvas)" strokeWidth="1.35" />
      </svg>
    );
  }

  if (styleMode === 'ornament') {
    // Authentic Vegvísir (Icelandic Wayfinder) — 8 DISTINCT galdrastafir stave arms
    return (
      <svg width="104" height="104" viewBox="0 0 100 100" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
        <circle cx="50" cy="50" r="44" strokeDasharray="2 5" opacity="0.52" />
        <circle cx="50" cy="50" r="39" opacity="0.38" />
        {[0, 45, 90, 135, 180, 225, 270, 315].map((deg, idx) => (
          <g key={deg} transform={`rotate(${deg} 50 50)`} opacity={idx % 2 === 0 ? 0.94 : 0.78}>
            {renderVegvisirArm(idx)}
          </g>
        ))}
        <circle cx="50" cy="50" r="6" fill="var(--bg-canvas)" strokeWidth="1.2" />
        <circle
          cx="50"
          cy="50"
          r="2.8"
          fill="var(--accent)"
          stroke="none"
          className={isAnimated ? 'ms-ambient-shimmer' : ''}
          style={shimmerStyle}
        />
      </svg>
    );
  }

  // Atmosphere: Moonlit carved Nordic Runestone arch with glowing Vegvísir + Othala/Algiz/Dagaz
  return (
    <svg width="104" height="114" viewBox="0 0 108 120" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
      <ellipse
        cx="54"
        cy="60"
        rx="44"
        ry="52"
        fill={glowColor}
        fillOpacity="0.14"
        stroke="none"
        className={isAnimated ? 'ms-ambient-shimmer-halo' : ''}
        style={shimmerStyle}
      />
      {/* Standing carved boulder silhouette */}
      <path
        d="M16 112 L20 42 Q26 12 54 8 Q82 12 88 42 L92 112 Z"
        fill="var(--bg-surface)"
        fillOpacity="0.88"
        strokeOpacity="0.62"
      />
      {/* Inner carved arch line */}
      <path d="M24 106 L27 45 Q32 20 54 16 Q76 20 81 45 L84 106" strokeWidth="0.85" strokeDasharray="3 4" opacity="0.48" />
      {/* Glowing Vegvísir centerpiece */}
      <g
        transform="translate(54 54) scale(0.62) translate(-50 -50)"
        stroke={glowColor}
        className={isAnimated ? 'ms-ambient-shimmer' : ''}
        style={shimmerStyle}
      >
        {[0, 45, 90, 135, 180, 225, 270, 315].map((deg, idx) => (
          <g key={deg} transform={`rotate(${deg} 50 50)`}>
            {renderVegvisirArm(idx)}
          </g>
        ))}
        <circle cx="50" cy="50" r="3.5" fill={glowColor} stroke="none" />
      </g>
      {/* Carved Elder Futhark triad along stone base: Algiz · Othala · Tiwaz */}
      <g transform="translate(54 96)" stroke={glowColor} strokeOpacity="0.82">
        <g transform="translate(-20 0) scale(0.52)">
          <path d={ELDER_RUNES[7].d} strokeWidth="1.8" />
        </g>
        <g transform="translate(0 0) scale(0.52)">
          <path d={ELDER_RUNES[11].d} strokeWidth="1.8" />
        </g>
        <g transform="translate(20 0) scale(0.52)">
          <path d={ELDER_RUNES[9].d} strokeWidth="1.8" />
        </g>
      </g>
    </svg>
  );
};

/* ───────── 5. STATIC MARGIN ACCENTS (when motion === 'static' or auto-paused) ───────── */

export const EverydayStaticAccents: React.FC<{
  theme: EverydayTheme;
}> = ({ theme }) => {
  // Keep static accents super clean and only for botanical (resting leaves) — heritage/tech stay crisp & uncluttered
  if (theme !== 'botanical') {
    return null;
  }

  const spots = [
    { left: 'calc(16rem + 3.5%)', top: '20%', size: 16, rot: -18, cls: 'hidden lg:block' },
    { left: 'calc(16rem + 6.5%)', top: '52%', size: 14, rot: 26, cls: 'hidden lg:block' },
    { left: '94%', top: '24%', size: 18, rot: 14, cls: '' },
    { left: '91%', top: '56%', size: 14, rot: -22, cls: 'hidden sm:block' },
    { left: '6%', top: '34%', size: 14, rot: 15, cls: 'lg:hidden' },
  ];
  return (
    <div className="absolute inset-0 pointer-events-none text-[var(--accent)]">
      {spots.map((s, i) => (
        <svg
          key={i}
          width={s.size}
          height={s.size}
          viewBox="0 0 24 24"
          fill="currentColor"
          fillOpacity="0.1"
          stroke="currentColor"
          strokeWidth="1.15"
          strokeLinecap="round"
          strokeLinejoin="round"
          className={`absolute opacity-50 ${s.cls}`}
          style={{ left: s.left, top: s.top, transform: `rotate(${s.rot}deg)` }}
          aria-hidden="true"
        >
          <path d="M12 21 C5 15, 5 7, 12 3 C19 7, 19 15, 12 21 Z M12 21 V5" />
        </svg>
      ))}
    </div>
  );
};
