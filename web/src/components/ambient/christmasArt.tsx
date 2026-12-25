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

/* ───────── 6. Full-Perimeter Interactive LED Garland ───────── */

function buildPerimeterGarland(width: number, height: number): {
  topPath: string;
  rightPath: string;
  bottomPath: string;
  leftPath: string;
  bulbs: GarlandBulb[];
} {
  const bulbs: GarlandBulb[] = [];
  let seq = 0;

  // Responsive swag & bulb spacing so phone & desktop both look lush and clean
  const isCompact = width < 640;
  const topSwags = Math.max(3, Math.round(width / (isCompact ? 115 : 185)));
  const topSwagW = width / topSwags;
  const topSag = isCompact ? 14 : 20;
  const topPts: { x: number; y: number }[] = [];
  let topPath = `M0,4`;
  for (let s = 0; s < topSwags; s += 1) {
    const x0 = s * topSwagW;
    const xm = x0 + topSwagW * 0.5;
    const x1 = x0 + topSwagW;
    topPath += ` Q${xm.toFixed(1)},${(topSag * 1.45).toFixed(1)} ${x1.toFixed(1)},4`;
    const perSwag = isCompact ? 4 : 5;
    for (let k = 1; k <= perSwag; k += 1) {
      const t = k / (perSwag + 1);
      const mt = 1 - t;
      const px = mt * mt * x0 + 2 * mt * t * xm + t * t * x1;
      const py = mt * mt * 4 + 2 * mt * t * (topSag * 1.45) + t * t * 4;
      topPts.push({ x: px, y: py });
      bulbs.push({ id: `t-${s}-${k}`, x: px, y: py, rot: 0, idx: seq++, side: 'top' });
    }
  }

  // Right vertical drape (gently undulating down the right edge)
  const sideSwags = Math.max(3, Math.round(height / (isCompact ? 155 : 210)));
  const sideSwagH = height / sideSwags;
  const sideSag = isCompact ? 11 : 17;
  let rightPath = `M${width - 4},4`;
  for (let s = 0; s < sideSwags; s += 1) {
    const y0 = s * sideSwagH;
    const ym = y0 + sideSwagH * 0.5;
    const y1 = y0 + sideSwagH;
    const cx = width - sideSag * 1.3;
    rightPath += ` Q${cx.toFixed(1)},${ym.toFixed(1)} ${(width - 4).toFixed(1)},${y1.toFixed(1)}`;
    const perSwag = isCompact ? 3 : 4;
    for (let k = 1; k <= perSwag; k += 1) {
      const t = k / (perSwag + 1);
      const mt = 1 - t;
      const px = mt * mt * (width - 4) + 2 * mt * t * cx + t * t * (width - 4);
      const py = mt * mt * y0 + 2 * mt * t * ym + t * t * y1;
      bulbs.push({ id: `r-${s}-${k}`, x: px, y: py, rot: 90, idx: seq++, side: 'right' });
    }
  }

  // Bottom edge (right to left so chase flows continuously clockwise!)
  const botSwags = topSwags;
  const botSwagW = width / botSwags;
  const botSag = isCompact ? 10 : 14;
  let bottomPath = `M${width},${height - 3}`;
  for (let s = 0; s < botSwags; s += 1) {
    const x0 = width - s * botSwagW;
    const xm = x0 - botSwagW * 0.5;
    const x1 = x0 - botSwagW;
    const cy = height - botSag * 1.35;
    bottomPath += ` Q${xm.toFixed(1)},${cy.toFixed(1)} ${x1.toFixed(1)},${height - 3}`;
    const perSwag = isCompact ? 4 : 5;
    for (let k = 1; k <= perSwag; k += 1) {
      const t = k / (perSwag + 1);
      const mt = 1 - t;
      const px = mt * mt * x0 + 2 * mt * t * xm + t * t * x1;
      const py = mt * mt * (height - 3) + 2 * mt * t * cy + t * t * (height - 3);
      bulbs.push({ id: `b-${s}-${k}`, x: px, y: py, rot: 180, idx: seq++, side: 'bottom' });
    }
  }

  // Left vertical drape (bottom to top so chase completes full loop!)
  let leftPath = `M4,${height}`;
  for (let s = 0; s < sideSwags; s += 1) {
    const y0 = height - s * sideSwagH;
    const ym = y0 - sideSwagH * 0.5;
    const y1 = y0 - sideSwagH;
    const cx = sideSag * 1.3;
    leftPath += ` Q${cx.toFixed(1)},${ym.toFixed(1)} 4,${y1.toFixed(1)}`;
    const perSwag = isCompact ? 3 : 4;
    for (let k = 1; k <= perSwag; k += 1) {
      const t = k / (perSwag + 1);
      const mt = 1 - t;
      const px = mt * mt * 4 + 2 * mt * t * cx + t * t * 4;
      const py = mt * mt * y0 + 2 * mt * t * ym + t * t * y1;
      bulbs.push({ id: `l-${s}-${k}`, x: px, y: py, rot: -90, idx: seq++, side: 'left' });
    }
  }

  return { topPath, rightPath, bottomPath, leftPath, bulbs };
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
  const [dims, setDims] = useState<{ w: number; h: number }>(() => ({
    w: typeof window !== 'undefined' ? window.innerWidth : 1280,
    h: typeof window !== 'undefined' ? window.innerHeight : 720,
  }));
  const [bannerFor, setBannerFor] = useState(0);
  const showBanner = flash > 0 && bannerFor !== flash;

  useEffect(() => {
    const update = () => setDims({ w: window.innerWidth, h: window.innerHeight });
    update();
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);

  useEffect(() => {
    if (!flash) return;
    const t = window.setTimeout(() => setBannerFor(flash), 1700);
    return () => window.clearTimeout(t);
  }, [flash, mode]);

  const garland = useMemo(() => buildPerimeterGarland(dims.w, dims.h), [dims.w, dims.h]);
  const engraved = styleMode === 'engraving';
  const isAtmo = styleMode === 'atmosphere';

  // Ensure LEDs always pop cheerfully even at lower opacity slider settings
  const garlandOpacity = Math.max(0.45, Math.min(1, opacityScale * 1.15));
  const wireColor = engraved
    ? 'var(--accent)'
    : themeMode === 'dark'
      ? '#1d4030'
      : '#234a38';

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    if (!canvasRef.current) return;
    const paint = createGarlandPainter(
      canvasRef.current,
      garland.bulbs,
      dims,
      mode === 'warm' ? WARM_WHITE_COLORS : CHRISTMAS_LED_COLORS,
      {
        haloR: isAtmo ? 13 : engraved ? 6.5 : 9.5,
        coreR: engraved ? 2.4 : isAtmo ? 3.5 : 3.1,
        haloAlpha: themeMode === 'dark' ? (isAtmo ? 0.34 : 0.24) : isAtmo ? 0.26 : 0.18,
        bodyAlpha: engraved ? 0.9 : 1,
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
  }, [garland, dims, mode, isAtmo, engraved, themeMode, isAnimated, safeSpeed]);

  return (
    <div
      className="fixed inset-0 pointer-events-none z-[32] select-none transition-opacity duration-300"
      style={{ opacity: garlandOpacity }}
      data-garland-mode={mode}
    >
      {/* Visual SVG wire + multicolored LED diodes */}
      <svg
        width={dims.w}
        height={dims.h}
        viewBox={`0 0 ${dims.w} ${dims.h}`}
        fill="none"
        className="w-full h-full"
        aria-hidden="true"
      >
        {/* Subtle braided insulated green wire along all 4 perimeter edges */}
        <g
          stroke={wireColor}
          strokeWidth={engraved ? 1.15 : 2}
          strokeLinecap="round"
          opacity={engraved ? 0.58 : 0.9}
        >
          <path d={garland.topPath} />
          <path d={garland.rightPath} />
          <path d={garland.bottomPath} />
          <path d={garland.leftPath} />
        </g>

        {/* Secondary fine metallic accent wire wrap for richness */}
        {!engraved && (
          <g
            stroke={themeMode === 'dark' ? '#3a6f52' : '#4a8564'}
            strokeWidth="0.7"
            strokeDasharray="3 5"
            opacity="0.55"
          >
            <path d={garland.topPath} />
            <path d={garland.rightPath} />
            <path d={garland.bottomPath} />
            <path d={garland.leftPath} />
          </g>
        )}

        {/* Small dark socket collars where the bulbs join the wire */}
        {garland.bulbs.map((b) => (
          <rect
            key={b.id}
            transform={`translate(${b.x.toFixed(1)} ${b.y.toFixed(1)}) rotate(${b.rot})`}
            x="-1.6"
            y="0"
            width="3.2"
            height="3.2"
            rx="0.8"
            fill={engraved ? 'currentColor' : '#142a1f'}
            opacity={engraved ? 0.55 : 0.92}
          />
        ))}
      </svg>

      <canvas ref={canvasRef} className="absolute inset-0 w-full h-full" />

      {/* Fleeting minimal mode toast near top-center when the mode is switched by a click */}
      {showBanner && (
        <div
          key={flash}
          className="pointer-events-none fixed top-16 left-1/2 -translate-x-1/2 px-3 py-1.5 rounded-full text-[11px] font-medium shadow-lg border border-[var(--border-strong)] bg-[var(--bg-surface)]/95 text-[var(--text-primary)] backdrop-blur-md ms-page-enter flex items-center gap-2 whitespace-nowrap"
          role="status"
          aria-live="polite"
        >
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{
              background:
                mode === 'warm'
                  ? '#ffd372'
                  : 'conic-gradient(#ff4d5a, #ffd15c, #2ee58a, #4da6ff, #f472c8, #ff4d5a)',
            }}
            aria-hidden="true"
          />
          <span>
            {lang === 'ru' ? 'Гирлянда: ' : 'Garland: '}
            {GARLAND_MODES.find((m) => m.id === mode)?.[lang === 'ru' ? 'labelRu' : 'labelEn']}
          </span>
        </div>
      )}
    </div>
  );
};
