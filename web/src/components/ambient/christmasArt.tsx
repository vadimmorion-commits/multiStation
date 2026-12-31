import React, { useEffect, useMemo, useRef, useState } from 'react';
import { AmbientStyleMode, ChristmasGarlandMode, Lang } from '../../types';
import { GARLAND_MODES } from './meta';
import { GarlandBulb, createGarlandPainter } from './garlandCanvas';
import { onDecorFrame } from './ticker';

/**
 * Handcrafted offline-safe SVG artwork for MultiStation's Christmas & New Year theme:
 * - Natural spruce / pine branches with multi-tone needles and frost glints
 * - Layered woody pinecones with warm bract edges and light snow dusting
 * - Hand-blown glossy glass baubles with crimped metallic caps & specular reflections
 * - Holly sprigs with crimson berries
 * - Full-viewport interactive perimeter LED string garland with 6 lighting modes
 */

export const CHRISTMAS_LED_COLORS = [
  '#ff4d5a', // ruby red
  '#2ee58a', // emerald green
  '#ffd15c', // warm gold
  '#4da6ff', // sapphire blue
  '#f472c8', // berry magenta
  '#5ce1e6', // ice cyan
];

const WARM_WHITE_COLORS = ['#ffe39c', '#ffd372', '#fff0c4', '#ffca62'];

/* ───────── 1. Organic Botanical Primitives ───────── */

/** Curved woody spruce twig with radiating multi-tone pine needles. */
const SpruceTwig: React.FC<{
  length?: number;
  engraved?: boolean;
  frost?: boolean;
  density?: number;
}> = ({ length = 112, engraved = false, frost = true, density = 14 }) => {
  const needles: React.ReactNode[] = [];
  for (let i = 1; i <= density; i += 1) {
    const t = i / (density + 0.6);
    const bx = t * length;
    const by = Math.sin(t * Math.PI) * -5.5;
    const taper = Math.sin(t * Math.PI * 0.9 + 0.16);
    const nl = (15 + taper * 13) * (1 - t * 0.24);
    const angleSpread = 0.56 + (1 - t) * 0.34;

    for (const side of [-1, 1]) {
      const ang = side * angleSpread + (t - 0.5) * 0.08;
      const nx = bx + Math.cos(ang - 0.2) * nl;
      const ny = by + Math.sin(ang) * nl;
      const mx = bx + Math.cos(ang - 0.2) * (nl * 0.52);
      const my = by + Math.sin(ang) * (nl * 0.52) - 1.2;

      const stroke = engraved
        ? 'currentColor'
        : i % 3 === 0
          ? '#2f825b'
          : i % 2 === 0
            ? '#1e5c40'
            : '#143f2d';

      needles.push(
        <g key={`${i}-${side}`}>
          <path
            d={`M${bx.toFixed(1)},${by.toFixed(1)} Q${mx.toFixed(1)},${my.toFixed(1)} ${nx.toFixed(1)},${ny.toFixed(1)}`}
            stroke={stroke}
            strokeWidth={engraved ? 0.9 : 1.75}
            strokeLinecap="round"
            opacity={engraved ? 0.65 + taper * 0.25 : 0.92}
          />
          {!engraved && frost && i % 3 === 1 && side === -1 && (
            <line
              x1={((bx + nx) * 0.5).toFixed(1)}
              y1={((by + ny) * 0.5).toFixed(1)}
              x2={nx.toFixed(1)}
              y2={ny.toFixed(1)}
              stroke="#e6f4ff"
              strokeWidth="0.9"
              strokeLinecap="round"
              opacity="0.48"
            />
          )}
        </g>
      );
    }
  }

  return (
    <g fill="none">
      {needles}
      {/* Central woody stem */}
      <path
        d={`M0,0 Q${(length * 0.5).toFixed(1)},-6 ${length},0`}
        stroke={engraved ? 'currentColor' : '#6b4226'}
        strokeWidth={engraved ? 1.2 : 2.6}
        strokeLinecap="round"
      />
      {/* Tip needle tuft */}
      <path
        d={`M${length},0 L${length + 11},-4 M${length},0 L${length + 13},0 M${length},0 L${length + 11},4`}
        stroke={engraved ? 'currentColor' : '#358f65'}
        strokeWidth={engraved ? 0.9 : 1.5}
        strokeLinecap="round"
      />
    </g>
  );
};

/** Layered woody pinecone drawn around (0,0), pointing downward. */
const PineCone: React.FC<{
  scale?: number;
  engraved?: boolean;
  snow?: boolean;
}> = ({ scale = 1, engraved = false, snow = true }) => {
  const rows = [
    { y: -11, count: 2, w: 6.2, h: 5.5 },
    { y: -5, count: 3, w: 6.6, h: 6 },
    { y: 2, count: 3, w: 7.2, h: 6.5 },
    { y: 9, count: 2, w: 6.8, h: 6.4 },
    { y: 15, count: 1, w: 6.2, h: 5.8 },
  ];

  return (
    <g transform={`scale(${scale})`} strokeLinejoin="round" strokeLinecap="round">
      {/* Stem */}
      <line
        x1="0"
        y1="-19"
        x2="0"
        y2="-14"
        stroke={engraved ? 'currentColor' : '#52301a'}
        strokeWidth="2.1"
      />
      {/* Overlapping scalloped scales */}
      {rows.map((row, ri) => {
        const span = (row.count - 1) * (row.w * 1.18);
        return Array.from({ length: row.count }).map((_, ci) => {
          const cx = -span * 0.5 + ci * (row.w * 1.18);
          const cy = row.y;
          const d = `M${(cx - row.w).toFixed(1)},${(cy - row.h * 0.35).toFixed(1)} ` +
            `Q${cx.toFixed(1)},${(cy + row.h * 1.15).toFixed(1)} ${(cx + row.w).toFixed(1)},${(cy - row.h * 0.35).toFixed(1)} ` +
            `Q${cx.toFixed(1)},${(cy - row.h * 0.85).toFixed(1)} ${(cx - row.w).toFixed(1)},${(cy - row.h * 0.35).toFixed(1)} Z`;
          const shade = ri % 2 === 0 ? '#6e3f21' : '#854d27';
          return (
            <g key={`${ri}-${ci}`}>
              <path
                d={d}
                fill={engraved ? 'var(--bg-canvas)' : shade}
                fillOpacity={engraved ? 0.9 : 1}
                stroke={engraved ? 'currentColor' : '#3d2210'}
                strokeWidth={engraved ? 0.95 : 0.8}
              />
              {!engraved && (
                <path
                  d={`M${(cx - row.w * 0.58).toFixed(1)},${(cy + row.h * 0.16).toFixed(1)} Q${cx.toFixed(1)},${(cy + row.h * 0.68).toFixed(1)} ${(cx + row.w * 0.58).toFixed(1)},${(cy + row.h * 0.16).toFixed(1)}`}
                  fill="none"
                  stroke={snow && ri <= 1 ? '#f8fafc' : '#c98a55'}
                  strokeWidth={snow && ri <= 1 ? 1.1 : 0.75}
                  opacity={snow && ri <= 1 ? 0.78 : 0.62}
                />
              )}
            </g>
          );
        });
      })}
    </g>
  );
};

/** Glossy hand-blown glass bauble hanging from (0,0) with metallic cap & thread. */
const ChristmasBauble: React.FC<{
  r?: number;
  cord?: number;
  color: 'ruby' | 'gold' | 'emerald' | 'sapphire' | 'pearl';
  engraved?: boolean;
  swayClass?: string;
  swayDuration?: string;
  swayDelay?: string;
  filigree?: boolean;
}> = ({
  r = 12,
  cord = 24,
  color,
  engraved = false,
  swayClass = '',
  swayDuration,
  swayDelay,
  filigree = false,
}) => {
  const palette = {
    ruby: { main: '#d12c38', dark: '#6d0e1a', light: '#ff8a8f', band: '#f6d27a' },
    gold: { main: '#e2a832', dark: '#7c4e08', light: '#fff0ad', band: '#fff8db' },
    emerald: { main: '#1e8c5a', dark: '#0b3d28', light: '#88f0be', band: '#f5d787' },
    sapphire: { main: '#2563c9', dark: '#102a61', light: '#99c4ff', band: '#e2e8f0' },
    pearl: { main: '#dce4ef', dark: '#7c8ca3', light: '#ffffff', band: '#d6a444' },
  }[color];

  const cy = cord + r + 3;

  return (
    <g
      className={swayClass}
      style={
        swayDuration
          ? { animationDuration: swayDuration, animationDelay: swayDelay }
          : undefined
      }
    >
      {/* Hanging gold thread */}
      <line
        x1="0"
        y1="0"
        x2="0"
        y2={cord - 1}
        stroke={engraved ? 'currentColor' : '#d8b45c'}
        strokeWidth={engraved ? 0.85 : 0.95}
        opacity={engraved ? 0.7 : 0.9}
      />
      {/* Top metal ring */}
      <circle
        cx="0"
        cy={cord - 1.5}
        r="2.4"
        fill="none"
        stroke={engraved ? 'currentColor' : '#e7c671'}
        strokeWidth="0.95"
      />
      {/* Crimped metallic cap */}
      <rect
        x={-r * 0.28}
        y={cord}
        width={r * 0.56}
        height={4.2}
        rx="1.2"
        fill={engraved ? 'var(--bg-canvas)' : '#d9b151'}
        stroke={engraved ? 'currentColor' : '#785719'}
        strokeWidth={engraved ? 0.9 : 0.7}
      />
      {/* Glass sphere body */}
      <circle
        cx="0"
        cy={cy}
        r={r}
        fill={engraved ? 'var(--bg-canvas)' : palette.main}
        fillOpacity={engraved ? 0.88 : 0.96}
        stroke={engraved ? 'currentColor' : palette.dark}
        strokeWidth={engraved ? 1.1 : 0.9}
      />
      {/* Soft inner shadow crescent */}
      {!engraved && (
        <path
          d={`M${(-r * 0.55).toFixed(1)},${(cy + r * 0.65).toFixed(1)} A${r},${r} 0 0,0 ${(r * 0.78).toFixed(1)},${(cy - r * 0.45).toFixed(1)} A${(r * 0.95).toFixed(1)},${(r * 0.95).toFixed(1)} 0 0,1 ${(-r * 0.55).toFixed(1)},${(cy + r * 0.65).toFixed(1)} Z`}
          fill={palette.dark}
          fillOpacity="0.34"
        />
      )}
      {/* Optional festive filigree belt */}
      {filigree && (
        <g stroke={engraved ? 'currentColor' : palette.band} strokeWidth="0.85" fill="none" opacity={engraved ? 0.7 : 0.82}>
          <path d={`M${(-r * 0.92).toFixed(1)},${cy} Q0,${(cy + r * 0.34).toFixed(1)} ${(r * 0.92).toFixed(1)},${cy}`} />
          <path d={`M${(-r * 0.65).toFixed(1)},${(cy + r * 0.08).toFixed(1)} L${(-r * 0.42).toFixed(1)},${(cy + r * 0.25).toFixed(1)} L${(-r * 0.18).toFixed(1)},${(cy + r * 0.12).toFixed(1)} L0,${(cy + r * 0.28).toFixed(1)} L${(r * 0.18).toFixed(1)},${(cy + r * 0.12).toFixed(1)} L${(r * 0.42).toFixed(1)},${(cy + r * 0.25).toFixed(1)} L${(r * 0.65).toFixed(1)},${(cy + r * 0.08).toFixed(1)}`} />
        </g>
      )}
      {/* Curved specular glass highlight */}
      <path
        d={`M${(-r * 0.52).toFixed(1)},${(cy - r * 0.15).toFixed(1)} Q${(-r * 0.46).toFixed(1)},${(cy - r * 0.6).toFixed(1)} ${(-r * 0.12).toFixed(1)},${(cy - r * 0.65).toFixed(1)}`}
        fill="none"
        stroke={engraved ? 'currentColor' : '#ffffff'}
        strokeWidth={engraved ? 0.9 : Math.max(1.2, r * 0.15)}
        strokeLinecap="round"
        opacity={engraved ? 0.48 : 0.72}
      />
      {!engraved && (
        <circle
          cx={-r * 0.36}
          cy={cy - r * 0.24}
          r={Math.max(1, r * 0.11)}
          fill="#ffffff"
          fillOpacity="0.65"
        />
      )}
    </g>
  );
};

/** Holly leaves & glossy crimson berries cluster. */
const HollySprig: React.FC<{ scale?: number; engraved?: boolean }> = ({
  scale = 1,
  engraved = false,
}) => (
  <g transform={`scale(${scale})`} strokeLinecap="round" strokeLinejoin="round">
    {/* Two serrated holly leaves */}
    {[-32, 32].map((rot, idx) => (
      <g key={idx} transform={`rotate(${rot})`}>
        <path
          d="M0,0 C-5,-4 -9,-10 -6,-15 C-11,-17 -10,-24 -4,-25 C-2,-30 2,-30 4,-25 C10,-24 11,-17 6,-15 C9,-10 5,-4 0,0 Z"
          fill={engraved ? 'var(--bg-canvas)' : idx === 0 ? '#1b5e3c' : '#23734a'}
          stroke={engraved ? 'currentColor' : '#0f3823'}
          strokeWidth={engraved ? 0.95 : 0.85}
        />
        <line
          x1="0"
          y1="-2"
          x2="0"
          y2="-24"
          stroke={engraved ? 'currentColor' : '#5bb384'}
          strokeWidth="0.7"
          opacity="0.7"
        />
      </g>
    ))}
    {/* Trio of crimson berries */}
    {[
      [0, -2, 4.4],
      [-5, 2.5, 4],
      [5, 2.5, 4],
    ].map(([bx, by, br], i) => (
      <g key={i}>
        <circle
          cx={bx}
          cy={by}
          r={br}
          fill={engraved ? 'currentColor' : '#dc2626'}
          fillOpacity={engraved ? 0.25 : 1}
          stroke={engraved ? 'currentColor' : '#7f1d1d'}
          strokeWidth="0.7"
        />
        {!engraved && (
          <circle cx={bx - 1.3} cy={by - 1.3} r="1.2" fill="#fecaca" fillOpacity="0.88" />
        )}
      </g>
    ))}
  </g>
);

/* ───────── 2. Corner Spruce & Ornament Festoons ───────── */

export const ChristmasCornerArt: React.FC<{
  flipX?: boolean;
  flipY?: boolean;
  isAnimated: boolean;
  safeSpeed: number;
  styleMode: Exclude<AmbientStyleMode, 'off'>;
  className?: string;
}> = ({ flipX = false, flipY = false, isAnimated, safeSpeed, styleMode, className = '' }) => {
  const engraved = styleMode === 'engraving';
  const swayDur = `${(5.8 / safeSpeed).toFixed(2)}s`;

  return (
    <svg
      viewBox="0 0 240 240"
      fill="none"
      className={className}
      style={{ transform: `scale(${flipX ? -1 : 1}, ${flipY ? -1 : 1})` }}
      aria-hidden="true"
    >
      {/* Sweeping spruce fan radiating from corner */}
      <g transform="translate(8 8) rotate(12)">
        <SpruceTwig length={138} engraved={engraved} frost={!engraved} density={15} />
      </g>
      <g transform="translate(6 14) rotate(36)">
        <SpruceTwig length={112} engraved={engraved} frost={!engraved} density={13} />
      </g>
      <g transform="translate(10 18) rotate(68)">
        <SpruceTwig length={124} engraved={engraved} frost={!engraved} density={14} />
      </g>
      <g transform="translate(14 4) rotate(24) scale(0.75)">
        <SpruceTwig length={86} engraved={engraved} frost={!engraved} density={10} />
      </g>

      {/* Pinecones & holly anchored near corner (don't mirror awkwardly when top corners) */}
      <g transform={`translate(46 42) rotate(${flipY ? 160 : 18})`}>
        <PineCone scale={0.92} engraved={engraved} snow={!engraved} />
      </g>
      <g transform="translate(22 24) rotate(135)">
        <HollySprig scale={0.9} engraved={engraved} />
      </g>

      {/* Hanging glass baubles only on top corners so gravity feels real */}
      {!flipY && (
        <>
          <g transform="translate(88 20)">
            <ChristmasBauble
              r={10.5}
              cord={24}
              color={flipX ? 'sapphire' : 'ruby'}
              engraved={engraved}
              filigree
              swayClass={isAnimated ? 'ms-bauble-sway' : ''}
              swayDuration={isAnimated ? swayDur : undefined}
              swayDelay={flipX ? '-1.4s' : '-0.4s'}
            />
          </g>
          <g transform="translate(128 14)">
            <ChristmasBauble
              r={8.5}
              cord={18}
              color="gold"
              engraved={engraved}
              swayClass={isAnimated ? 'ms-bauble-sway' : ''}
              swayDuration={isAnimated ? `${(6.4 / safeSpeed).toFixed(2)}s` : undefined}
              swayDelay={flipX ? '-2.1s' : '-0.9s'}
            />
          </g>
          <g transform="translate(36 86)">
            <ChristmasBauble
              r={8.5}
              cord={16}
              color={flipX ? 'pearl' : 'emerald'}
              engraved={engraved}
              swayClass={isAnimated ? 'ms-bauble-sway' : ''}
              swayDuration={isAnimated ? `${(5.2 / safeSpeed).toFixed(2)}s` : undefined}
              swayDelay="-2.6s"
            />
          </g>
        </>
      )}

      {/* Subtle corner sparkles */}
      {!engraved &&
        [
          [72, 18, 2.2],
          [148, 36, 1.8],
          [18, 126, 2],
        ].map(([sx, sy, sr], idx) => (
          <path
            key={idx}
            d={`M${sx},${sy - sr * 2.1} L${sx + sr * 0.55},${sy - sr * 0.55} L${sx + sr * 2.1},${sy} L${sx + sr * 0.55},${sy + sr * 0.55} L${sx},${sy + sr * 2.1} L${sx - sr * 0.55},${sy + sr * 0.55} L${sx - sr * 2.1},${sy} L${sx - sr * 0.55},${sy - sr * 0.55} Z`}
            fill="#ffe599"
            opacity="0.72"
            className={isAnimated ? 'ms-ambient-twinkle' : ''}
            style={
              isAnimated
                ? { animationDelay: `${idx * 0.65}s`, animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` }
                : undefined
            }
          />
        ))}
    </svg>
  );
};

/* ───────── 3. Minimal Engraving Side Strip ───────── */

export const ChristmasSideStrip: React.FC<{ className?: string }> = ({ className = '' }) => (
  <svg
    viewBox="0 0 36 320"
    fill="none"
    stroke="currentColor"
    strokeWidth="0.9"
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className}
    preserveAspectRatio="xMidYMid slice"
    aria-hidden="true"
  >
    <line x1="18" y1="0" x2="18" y2="320" strokeDasharray="4 6" opacity="0.5" />
    {[34, 114, 194, 274].map((y, idx) => (
      <g key={y} transform={`translate(18 ${y})`}>
        {idx % 2 === 0 ? (
          <>
            <circle cx="0" cy="0" r="6.5" opacity="0.82" />
            <rect x="-2.4" y="-9" width="4.8" height="2.6" rx="0.6" />
            <path d="M-4,1 Q0,4 4,1" opacity="0.55" />
          </>
        ) : (
          <>
            <path d="M0,-9 L-6,-3 M0,-9 L6,-3 M0,-2 L-8,4 M0,-2 L8,4 M0,5 L-5,10 M0,5 L5,10" opacity="0.68" />
            <line x1="0" y1="-11" x2="0" y2="12" opacity="0.55" />
          </>
        )}
      </g>
    ))}
  </svg>
);

/* ───────── 4. Static Margin Accents (when motion === 'static' or paused) ───────── */

export const ChristmasStaticAccents: React.FC = () => {
  const spots = [
    { left: 'calc(16rem + 3.5%)', top: '20%', scale: 0.72, cls: 'hidden lg:block', kind: 'star' },
    { left: 'calc(16rem + 6.5%)', top: '56%', scale: 0.65, cls: 'hidden lg:block', kind: 'cone' },
    { left: '93%', top: '22%', scale: 0.75, cls: '', kind: 'bauble' },
    { left: '89%', top: '58%', scale: 0.62, cls: 'hidden sm:block', kind: 'star' },
  ];
  return (
    <div className="absolute inset-0 pointer-events-none text-[var(--accent)]">
      {spots.map((s, i) => (
        <svg
          key={i}
          width="36"
          height="36"
          viewBox="-20 -20 40 40"
          fill="none"
          className={`absolute opacity-60 ${s.cls}`}
          style={{ left: s.left, top: s.top, transform: `scale(${s.scale})` }}
          aria-hidden="true"
        >
          {s.kind === 'star' && (
            <polygon
              points="0,-14 3.4,-4.2 14,-3.8 5.6,2.8 8.4,13 0,7.2 -8.4,13 -5.6,2.8 -14,-3.8 -3.4,-4.2"
              stroke="currentColor"
              strokeWidth="1.2"
              fill="currentColor"
              fillOpacity="0.16"
            />
          )}
          {s.kind === 'cone' && <PineCone scale={0.78} engraved />}
          {s.kind === 'bauble' && (
            <g transform="translate(0 -20)">
              <ChristmasBauble r={9} cord={11} color="ruby" engraved />
            </g>
          )}
        </svg>
      ))}
    </div>
  );
};

/* ───────── 5. Interactive Bottom-Right Festive Arrangement ───────── */

export const ChristmasCornerHero: React.FC<{
  styleMode: Exclude<AmbientStyleMode, 'off'>;
  isAnimated: boolean;
  safeSpeed: number;
  garlandMode: ChristmasGarlandMode;
}> = ({ styleMode, isAnimated, safeSpeed, garlandMode }) => {
  const engraved = styleMode === 'engraving';
  const isAtmo = styleMode === 'atmosphere';
  const swayDur = `${(5.4 / safeSpeed).toFixed(2)}s`;
  const leadColor =
    garlandMode === 'warm'
      ? '#ffd87a'
      : CHRISTMAS_LED_COLORS[0];

  return (
    <div className="relative">
      {isAtmo && (
        <div
          className="absolute -bottom-1 right-0 w-36 h-16 rounded-full pointer-events-none"
          style={{
            background: `radial-gradient(circle, ${leadColor}40 0%, transparent 72%)`,
            filter: 'blur(9px)',
          }}
        />
      )}
      <svg
        width={isAtmo ? 114 : 104}
        height={isAtmo ? 104 : 96}
        viewBox="0 0 124 112"
        fill="none"
        className="text-[var(--accent)]"
        aria-hidden="true"
      >
        {/* Layered spruce bough fan */}
        <g transform="translate(18 82) rotate(-32) scale(0.76)">
          <SpruceTwig length={100} engraved={engraved} frost={!engraved} density={11} />
        </g>
        <g transform="translate(16 86) rotate(-8) scale(0.74)">
          <SpruceTwig length={96} engraved={engraved} frost={!engraved} density={11} />
        </g>
        <g transform="translate(26 88) rotate(-58) scale(0.64)">
          <SpruceTwig length={88} engraved={engraved} frost={!engraved} density={10} />
        </g>

        {/* Pinecone nestled in boughs */}
        <g transform="translate(46 74) rotate(-22)">
          <PineCone scale={0.95} engraved={engraved} snow={!engraved} />
        </g>

        {/* Glossy ruby & champagne gold glass baubles */}
        <g transform="translate(76 28)">
          <ChristmasBauble
            r={16}
            cord={18}
            color="ruby"
            engraved={engraved}
            filigree
            swayClass={isAnimated ? 'ms-bauble-sway' : ''}
            swayDuration={isAnimated ? swayDur : undefined}
          />
        </g>
        <g transform="translate(50 40)">
          <ChristmasBauble
            r={11.5}
            cord={20}
            color="gold"
            engraved={engraved}
            swayClass={isAnimated ? 'ms-bauble-sway' : ''}
            swayDuration={isAnimated ? `${(6.2 / safeSpeed).toFixed(2)}s` : undefined}
            swayDelay="-1.8s"
          />
        </g>

        {/* Holly & red berries bow accent */}
        <g transform="translate(64 80) rotate(-14)">
          <HollySprig scale={1.08} engraved={engraved} />
        </g>

        {/* Tiny fairy LED dot peeking from boughs */}
        {[
          [32, 68, 0],
          [60, 48, 1],
          [94, 72, 2],
          [48, 92, 3],
        ].map(([lx, ly, idx]) => {
          const col =
            garlandMode === 'warm'
              ? WARM_WHITE_COLORS[idx % WARM_WHITE_COLORS.length]
              : CHRISTMAS_LED_COLORS[idx % CHRISTMAS_LED_COLORS.length];
          return (
            <g
              key={idx}
              className={
                !isAnimated
                  ? ''
                  : garlandMode === 'twinkle'
                    ? 'ms-led-twinkle'
                    : garlandMode === 'pulse'
                      ? 'ms-led-pulse'
                      : ''
              }
              style={
                isAnimated
                  ? { animationDelay: `${idx * 0.4}s`, animationDuration: `${(2.2 / safeSpeed).toFixed(2)}s` }
                  : undefined
              }
            >
              {!engraved && <circle cx={lx} cy={ly} r={isAtmo ? 6.5 : 4.6} fill={col} fillOpacity="0.34" />}
              <circle cx={lx} cy={ly} r={engraved ? 2.2 : 2.6} fill={engraved ? 'currentColor' : col} />
            </g>
          );
        })}
      </svg>
    </div>
  );
};

/* ───────── 6. Деликатная гирлянда у верхнего края ───────── */

const FAIRY_LIGHT_COLORS = [
  '#f7da92', // шампань
  '#fff1cc', // тёплая слоновая кость
  '#f0a6b4', // приглушённая роза
  '#b8dcf5', // бледно-голубой
  '#a6e0c4', // шалфей
  '#f5c378', // тёплый янтарь
];

const FAIRY_WARM_COLORS = ['#fff3d4', '#f8dea3', '#ffedc7', '#f0cf88'];

/** Нить и огоньки только сверху. На телефоне провода нет, лишь несколько точек у самой кромки. */
function buildTopFairyTrim(width: number): {
  isCompact: boolean;
  wirePath: string;
  drops: { x: number; y: number; to: number }[];
  bulbs: GarlandBulb[];
} {
  const bulbs: GarlandBulb[] = [];
  const drops: { x: number; y: number; to: number }[] = [];

  if (width < 640) {
    const count = Math.max(5, Math.min(9, Math.round(width / 46)));
    const padX = Math.max(18, width * 0.06);
    const span = Math.max(1, width - padX * 2);
    for (let i = 0; i < count; i += 1) {
      const t = count === 1 ? 0.5 : i / (count - 1);
      bulbs.push({
        x: padX + t * span,
        y: 3.2 + Math.sin(t * Math.PI * 2 + 0.5) * 1.4,
        idx: i,
        r: i % 2 === 0 ? 1.55 : 1.2,
      });
    }
    return { isCompact: true, wirePath: '', drops, bulbs };
  }

  const swags = Math.max(4, Math.min(10, Math.round(width / 210)));
  const swagW = width / swags;
  const sag = width < 1024 ? 5.5 : 7.5;
  const perSwag = width < 1024 ? 3 : 4;
  let wirePath = 'M0,1.5';
  let seq = 0;

  for (let s = 0; s < swags; s += 1) {
    const x0 = s * swagW;
    const xm = x0 + swagW * 0.5;
    const x1 = x0 + swagW;
    wirePath += ` Q${xm.toFixed(1)},${(1.5 + sag * 1.65).toFixed(1)} ${x1.toFixed(1)},1.5`;
    for (let k = 1; k <= perSwag; k += 1) {
      const t = k / (perSwag + 1);
      const mt = 1 - t;
      const px = mt * mt * x0 + 2 * mt * t * xm + t * t * x1;
      const py = mt * mt * 1.5 + 2 * mt * t * (1.5 + sag * 1.65) + t * t * 1.5;
      const idx = seq++;
      const drop = seq % 3 === 0 ? 2.6 : 1.4;
      drops.push({ x: px, y: py, to: py + drop });
      bulbs.push({ x: px, y: py + drop, idx, r: k === 2 || k === 3 ? 1.85 : 1.45 });
    }
  }

  return { isCompact: false, wirePath, drops, bulbs };
}

export const ChristmasPerimeterGarland: React.FC<{
  mode: ChristmasGarlandMode;
  styleMode: Exclude<AmbientStyleMode, 'off'>;
  isAnimated: boolean;
  safeSpeed: number;
  opacityScale: number;
  themeMode: 'light' | 'dark';
  lang: Lang;
  /** Увеличивается, когда режим сменили нажатием: показываем название режима. */
  flash: number;
}> = ({ mode, styleMode, isAnimated, safeSpeed, opacityScale, themeMode, lang, flash }) => {
  const [width, setWidth] = useState<number>(() => (typeof window !== 'undefined' ? window.innerWidth : 1280));
  const [bannerFor, setBannerFor] = useState(0);
  const showBanner = flash > 0 && bannerFor !== flash;
  // Гравюра рисуется акцентом темы: холст перерисовывается, когда тема или тон сменились.
  const [themeKey, setThemeKey] = useState(0);

  useEffect(() => {
    const update = () => setWidth(window.innerWidth);
    update();
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);

  useEffect(() => {
    const watch = new MutationObserver(() => setThemeKey((k) => k + 1));
    watch.observe(document.documentElement, { attributeFilter: ['data-theme', 'data-tone', 'data-decor-accent'] });
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    if (!flash) return;
    const t = window.setTimeout(() => setBannerFor(flash), 1700);
    return () => window.clearTimeout(t);
  }, [flash, mode]);

  const trim = useMemo(() => buildTopFairyTrim(width), [width]);
  const engraved = styleMode === 'engraving';
  const isAtmo = styleMode === 'atmosphere';
  const dark = themeMode === 'dark';

  const trimOpacity = trim.isCompact
    ? Math.max(0.28, Math.min(0.68, opacityScale * 0.78))
    : Math.max(0.36, Math.min(0.88, opacityScale * 0.95));
  const wireColor = engraved ? 'var(--accent)' : dark ? 'rgba(246, 218, 152, 0.34)' : 'rgba(176, 134, 68, 0.30)';
  const svgH = trim.isCompact ? 18 : 30;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const paint = createGarlandPainter(
      canvas,
      trim.bulbs,
      { w: width, h: svgH + 14 },
      engraved ? [getComputedStyle(canvas).color] : mode === 'warm' ? FAIRY_WARM_COLORS : FAIRY_LIGHT_COLORS,
      {
        glowR: trim.isCompact ? (isAtmo ? 7.5 : 6) : engraved ? 5.5 : isAtmo ? 13 : 10,
        glow: dark ? [0.62, 0.22] : [0.44, 0.14],
        flatGlow: engraved ? 0.18 : null,
        bodyAlpha: engraved ? 0.78 : dark ? 0.92 : 0.82,
        coreAlpha: dark ? 0.9 : 0.8,
      },
      mode,
    );
    if (!isAnimated || mode === 'steady') {
      paint(null, safeSpeed);
      return;
    }
    const start = performance.now();
    paint(0, safeSpeed);
    return onDecorFrame((now) => paint(Math.max(0, now - start) / 1000, safeSpeed));
  }, [trim, width, svgH, mode, isAtmo, engraved, dark, isAnimated, safeSpeed, themeKey]);

  const wash = engraved
    ? 'linear-gradient(to bottom, color-mix(in srgb, var(--accent) 10%, transparent), transparent)'
    : mode === 'warm'
      ? dark
        ? 'linear-gradient(to bottom, rgba(255, 224, 150, 0.14), transparent)'
        : 'linear-gradient(to bottom, rgba(212, 166, 78, 0.11), transparent)'
      : dark
        ? 'linear-gradient(to bottom, rgba(246, 214, 150, 0.11), rgba(184, 220, 245, 0.04) 48%, transparent)'
        : 'linear-gradient(to bottom, rgba(212, 162, 84, 0.09), rgba(154, 198, 228, 0.04) 48%, transparent)';

  return (
    <>
      <div
        className="fixed inset-x-0 top-0 pointer-events-none z-[31] select-none transition-opacity duration-300 overflow-hidden"
        data-ambient-layer="true"
        style={{ opacity: trimOpacity, height: `${svgH + 14}px` }}
        data-garland-mode={mode}
        data-garland-variant={trim.isCompact ? 'micro-phone' : 'fairy-top'}
        aria-hidden="true"
      >
        <div className="w-full" style={{ height: trim.isCompact ? '10px' : '22px', background: wash }} />
        <svg
          width={width}
          height={svgH}
          viewBox={`0 0 ${width} ${svgH}`}
          fill="none"
          className="w-full absolute top-0 inset-x-0"
        >
          <line x1="0" y1="0.75" x2={width} y2="0.75" stroke={wireColor} strokeWidth={trim.isCompact ? 0.75 : 0.9} opacity={engraved ? 0.45 : 0.7} />
          {trim.wirePath && (
            <path d={trim.wirePath} stroke={wireColor} strokeWidth={engraved ? 0.7 : 0.85} strokeLinecap="round" opacity={engraved ? 0.45 : 0.85} />
          )}
          {trim.drops.map((d) => (
            <line key={d.x} x1={d.x} y1={d.y} x2={d.x} y2={d.to} stroke={wireColor} strokeWidth="0.6" opacity="0.75" />
          ))}
        </svg>
        <canvas ref={canvasRef} className="absolute top-0 left-0 w-full text-[var(--accent)]" style={{ height: `${svgH + 14}px` }} />
      </div>

      {/* Название режима, когда его сменили нажатием */}
      {showBanner && (
        <div
          key={flash}
          className="pointer-events-none fixed z-[32] top-16 left-1/2 -translate-x-1/2 px-3 py-1.5 rounded-full text-[11px] font-medium shadow-lg border border-[var(--border-strong)] bg-[var(--bg-surface)]/95 text-[var(--text-primary)] backdrop-blur-md ms-page-enter flex items-center gap-2 whitespace-nowrap"
          role="status"
          aria-live="polite"
        >
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{ background: mode === 'warm' ? '#f8dea3' : 'conic-gradient(#f7da92, #f0a6b4, #b8dcf5, #a6e0c4, #f7da92)' }}
            aria-hidden="true"
          />
          <span>
            {lang === 'ru' ? 'Гирлянда: ' : 'Garland: '}
            {GARLAND_MODES.find((m) => m.id === mode)?.[lang === 'ru' ? 'labelRu' : 'labelEn']}
          </span>
        </div>
      )}
    </>
  );
};
