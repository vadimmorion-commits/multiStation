import React, { memo, useEffect, useRef, useState } from 'react';
import {
  AmbientMotionMode,
  AmbientStyleMode,
  AmbientThemeId,
  ChristmasGarlandMode,
  Lang,
} from '../../types';
import { GARLAND_MODES, hasFloatingObjects, isWeakDevice } from './meta';
import MasterpieceLayer from './masterpiece/MasterpieceLayer';
import { BUSY_TARGET } from './masterpiece/busy';
import { onDecorFrame, onSmoothFrame } from './ticker';
import './ambient.css';
import { SnowLayers, softwareRendering } from './SnowLayers';
import {
  CHRISTMAS_LED_COLORS,
  ChristmasCornerArt,
  ChristmasCornerHero,
  ChristmasPerimeterGarland,
  ChristmasSideStrip,
  ChristmasStaticAccents,
} from './christmasArt';
import {
  EverydayAtmosphereCorners,
  EverydayCornerArt,
  EverydayCornerHero,
  EverydaySideStrip,
  EverydayStaticAccents,
} from './themesArt';
import {
  BROADLEAF_PATH,
  BROAD_VEIN_PATHS,
  MAPLE_LEAF_PATH,
  MAPLE_VEIN_PATHS,
  OAK_LEAF_PATH,
  OAK_VEIN_PATHS,
  SeasonalAtmosphereBackdrop,
  SeasonalCornerArt,
  SeasonalCornerHero,
  SeasonalSideStrip,
  SeasonalStaticAccents,
  SeasonalTheme,
} from './seasonalArt';

const isSeasonalTheme = (t: AmbientThemeId): t is SeasonalTheme =>
  t === 'march8' || t === 'halloween' || t === 'autumn' || t === 'sea';

interface AmbientDecorLayerProps {
  theme: AmbientThemeId;
  styleMode: AmbientStyleMode;
  motion: AmbientMotionMode;
  opacity: number; // 5..100
  speed: number; // 0.2..2.5
  density: number; // 0.2..2.5
  /** Кадров в секунду для летящих украшений. */
  fps: 30 | 60;
  themeMode: 'light' | 'dark';
  lang: Lang;
  /** Видео, звонок, фоторамка: рисунки остаются, движение останавливается. */
  paused: boolean;
  /** Внизу мини-плеер или строка ввода чата: уголок поднимается над ними. */
  raised: 'player' | 'chat' | null;
  garlandMode: ChristmasGarlandMode;
  /** Нажатие по самому краю экрана меняет режим гирлянды. */
  edgeClicks: boolean;
  onChangeGarlandMode: (m: ChristmasGarlandMode) => void;
  /** Есть ли боковое меню слева и свёрнуто ли оно: сцены «Шедевр» отступают на его ширину. */
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
}

/** Шаг движения внутри SVG-рисунков: их перерисовывает главный поток, поэтому реже, чем частицы на canvas. */
const SVG_STEP_MS = 60;

/** Ширина полосы у края экрана, по которой проходит гирлянда. */
const EDGE_PX = 18;

interface Particle {
  x: number;
  y: number;
  r: number;
  vy: number;
  vx: number;
  driftPhase: number;
  driftAmp: number;
  alpha: number;
  layer: 0 | 1 | 2;
  kind: 'dot' | 'crystal' | 'firefly' | 'petal' | 'maple' | 'oak' | 'broadleaf' | 'ghost' | 'bat' | 'gull';
  rot: number;
  vrot: number;
  heading: number;
  wanderSpeed: number;
  blinkPhase: number;
  blinkSpeed: number;
  color: string;
  color2?: string;
  veinColor?: string;
  tumblePhase?: number;
  tumbleSpeed?: number;
  flapPhase: number;
}

interface SparkParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  r: number;
  color: string;
}

const LIGHT_PALETTES = [
  ['#f5c451', '#ffe8a3', '#f0a63a', '#ffd27d'], // warm gold
  ['#5ec7ff', '#a98bff', '#6ee7b7', '#f8fafc'], // aurora / cool
  ['#fb7185', '#fbbf24', '#34d399', '#60a5fa'], // festive triad
];

/** Single continuous organic spruce silhouette — zero overlapping triangles. */
const NATURAL_SPRUCE_PATH =
  'M50,15 ' +
  'C52,21 55,27 59,32 C56,31 53,30 51,29 ' +
  'C56,36 63,43 68,48 C64,47 59,46 55,44 ' +
  'C62,53 71,61 77,67 C71,66 64,64 59,62 ' +
  'C68,72 78,82 85,89 C77,88 68,85 62,82 ' +
  'C71,92 81,100 89,106 C79,107 69,105 61,103 ' +
  'C56,104 54,104 53,104 L53,115 L47,115 L47,104 ' +
  'C46,104 44,104 39,103 ' +
  'C31,105 21,107 11,106 C19,100 29,92 38,82 ' +
  'C32,85 23,88 15,89 C22,82 32,72 41,62 ' +
  'C36,64 29,66 23,67 C29,61 38,53 45,44 ' +
  'C41,46 36,47 32,48 C37,43 44,36 49,29 ' +
  'C47,30 44,31 41,32 C45,27 48,21 50,15 Z';

const CrystalFlake: React.FC<{
  size?: number;
  className?: string;
  strokeWidth?: number;
  style?: React.CSSProperties;
}> = ({ size = 48, className = '', strokeWidth = 1, style }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    stroke="currentColor"
    strokeWidth={strokeWidth}
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className}
    style={style}
    aria-hidden="true"
  >
    {[0, 60, 120].map((deg) => (
      <g key={deg} transform={`rotate(${deg} 32 32)`}>
        <line x1="32" y1="6" x2="32" y2="58" />
        <polyline points="26.5,14 32,19 37.5,14" />
        <polyline points="27.5,50 32,45 36.5,50" />
        <polyline points="28.5,22.5 32,25.5 35.5,22.5" />
        <polyline points="28.5,41.5 32,38.5 35.5,41.5" />
      </g>
    ))}
    <polygon points="32,26.5 36.8,29.2 36.8,34.8 32,37.5 27.2,34.8 27.2,29.2" />
  </svg>
);

function buildFrostFrond(
  ox: number,
  oy: number,
  length: number,
  angleDeg: number,
  curve: number,
  barbs: number
): React.ReactNode {
  const rad = (angleDeg * Math.PI) / 180;
  const ex = ox + Math.cos(rad) * length;
  const ey = oy + Math.sin(rad) * length;
  const nx = -Math.sin(rad);
  const ny = Math.cos(rad);
  const cx = (ox + ex) * 0.5 + nx * curve;
  const cy = (oy + ey) * 0.5 + ny * curve;

  const evalPoint = (t: number) => {
    const mt = 1 - t;
    return {
      x: mt * mt * ox + 2 * mt * t * cx + t * t * ex,
      y: mt * mt * oy + 2 * mt * t * cy + t * t * ey,
      tx: 2 * mt * (cx - ox) + 2 * t * (ex - cx),
      ty: 2 * mt * (cy - oy) + 2 * t * (ey - cy),
    };
  };

  const barbEls: React.ReactNode[] = [];
  for (let i = 1; i <= barbs; i += 1) {
    const t = 0.14 + (i / (barbs + 1)) * 0.78;
    const pt = evalPoint(t);
    const tangentAngle = Math.atan2(pt.ty, pt.tx);
    const taper = Math.sin(t * Math.PI * 0.92);
    const bl = length * 0.19 * (0.42 + taper * 0.65);

    for (const side of [-1, 1]) {
      const ba = tangentAngle + side * (0.68 + (i % 2) * 0.08);
      const bx = pt.x + Math.cos(ba) * bl;
      const by = pt.y + Math.sin(ba) * bl;
      const subLen = bl * 0.36;
      const mx = pt.x + Math.cos(ba) * bl * 0.52;
      const my = pt.y + Math.sin(ba) * bl * 0.52;

      barbEls.push(
        <g key={`${i}-${side}`}>
          <line
            x1={pt.x.toFixed(1)}
            y1={pt.y.toFixed(1)}
            x2={bx.toFixed(1)}
            y2={by.toFixed(1)}
            strokeWidth="0.9"
            opacity={(0.48 + taper * 0.38).toFixed(2)}
          />
          {bl > 14 && (
            <>
              <line
                x1={mx.toFixed(1)}
                y1={my.toFixed(1)}
                x2={(mx + Math.cos(ba + 0.55) * subLen).toFixed(1)}
                y2={(my + Math.sin(ba + 0.55) * subLen).toFixed(1)}
                strokeWidth="0.65"
                opacity="0.52"
              />
              <line
                x1={mx.toFixed(1)}
                y1={my.toFixed(1)}
                x2={(mx + Math.cos(ba - 0.55) * subLen).toFixed(1)}
                y2={(my + Math.sin(ba - 0.55) * subLen).toFixed(1)}
                strokeWidth="0.65"
                opacity="0.52"
              />
            </>
          )}
        </g>
      );
    }
  }

  return (
    <g>
      <path
        d={`M ${ox} ${oy} Q ${cx.toFixed(1)} ${cy.toFixed(1)} ${ex.toFixed(1)} ${ey.toFixed(1)}`}
        strokeWidth="1.15"
        opacity="0.88"
      />
      {barbEls}
    </g>
  );
}

const WindowFrostFern: React.FC<{
  className?: string;
  flipX?: boolean;
  flipY?: boolean;
}> = ({ className = '', flipX = false, flipY = false }) => (
  <svg
    viewBox="0 0 240 240"
    fill="none"
    stroke="currentColor"
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className}
    style={{ transform: `scale(${flipX ? -1 : 1}, ${flipY ? -1 : 1})` }}
    aria-hidden="true"
  >
    {buildFrostFrond(2, 2, 198, 12, -16, 11)}
    {buildFrostFrond(4, 4, 152, 34, 14, 9)}
    {buildFrostFrond(2, 6, 134, 58, -12, 8)}
    {buildFrostFrond(2, 2, 186, 78, 18, 10)}
    {buildFrostFrond(22, 2, 92, 22, -8, 6)}
    {buildFrostFrond(2, 22, 88, 68, 9, 6)}
    {[
      [118, 48, 8],
      [72, 108, 7],
      [152, 74, 6],
      [44, 162, 6],
      [176, 36, 5],
    ].map(([cx, cy, r], idx) => (
      <g key={idx} transform={`translate(${cx} ${cy})`} strokeWidth="0.7" opacity="0.6">
        <line x1={-r} y1="0" x2={r} y2="0" />
        <line x1="0" y1={-r} x2="0" y2={r} />
        <line x1={-r * 0.7} y1={-r * 0.7} x2={r * 0.7} y2={r * 0.7} />
        <line x1={-r * 0.7} y1={r * 0.7} x2={r * 0.7} y2={-r * 0.7} />
      </g>
    ))}
  </svg>
);

const WinterSideStrip: React.FC<{ className?: string }> = ({ className = '' }) => (
  <svg
    viewBox="0 0 36 320"
    fill="none"
    stroke="currentColor"
    strokeWidth="0.85"
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className}
    preserveAspectRatio="xMidYMid slice"
    aria-hidden="true"
  >
    <line x1="18" y1="0" x2="18" y2="320" strokeDasharray="3 7" opacity="0.55" />
    {[32, 96, 160, 224, 288].map((y) => (
      <g key={y} transform={`translate(18 ${y})`}>
        <polygon points="0,-10 7,0 0,10 -7,0" opacity="0.85" />
        <line x1="-11" y1="0" x2="11" y2="0" opacity="0.5" />
        <circle cx="0" cy="0" r="1.3" fill="currentColor" stroke="none" />
        <path d="M0,-18 L4,-24 M0,-18 L-4,-24 M0,18 L4,24 M0,18 L-4,24" opacity="0.45" />
      </g>
    ))}
  </svg>
);

const StaticDrawnSnowflakes: React.FC<{ styleMode: AmbientStyleMode }> = ({ styleMode }) => {
  const scale = styleMode === 'engraving' ? 0.85 : styleMode === 'ornament' ? 1 : 1.08;
  const flakes = [
    { left: 'calc(16rem + 3%)', top: '16%', size: 22, rot: 12, op: 0.55, cls: 'hidden lg:block' },
    { left: 'calc(16rem + 7%)', top: '38%', size: 15, rot: 35, op: 0.38, cls: 'hidden lg:block' },
    { left: 'calc(16rem + 4%)', top: '64%', size: 26, rot: 8, op: 0.48, cls: 'hidden lg:block' },
    { left: '94%', top: '22%', size: 28, rot: 22, op: 0.62 },
    { left: '89%', top: '36%', size: 16, rot: 45, op: 0.42, cls: 'hidden sm:block' },
    { left: '93%', top: '54%', size: 20, rot: 18, op: 0.5, cls: 'hidden sm:block' },
    { left: '86%', top: '68%', size: 14, rot: 30, op: 0.36, cls: 'hidden md:block' },
    { left: '6%', top: '28%', size: 20, rot: 14, op: 0.45, cls: 'lg:hidden' },
    { left: '8%', top: '58%', size: 16, rot: 40, op: 0.38, cls: 'lg:hidden' },
  ];
  return (
    <div className="absolute inset-0 pointer-events-none text-[var(--accent)]">
      {flakes.map((fl, i) => (
        <CrystalFlake
          key={i}
          size={Math.round(fl.size * scale)}
          strokeWidth={1.05}
          className={`absolute ${fl.cls ?? ''}`}
          style={{
            left: fl.left,
            top: fl.top,
            opacity: fl.op,
            transform: `rotate(${fl.rot}deg)`,
          }}
        />
      ))}
    </div>
  );
};

const AmbientDecorLayer: React.FC<AmbientDecorLayerProps> = ({
  theme,
  styleMode,
  motion,
  opacity,
  speed,
  density,
  fps,
  themeMode,
  lang,
  paused,
  raised,
  garlandMode,
  edgeClicks,
  onChangeGarlandMode,
  hasSidebar,
  sidebarCollapsed,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const pointerRef = useRef<{ x: number; y: number; active: boolean }>({
    x: -999,
    y: -999,
    active: false,
  });
  const speedRef = useRef(speed);
  speedRef.current = speed;
  const opacityRef = useRef(opacity);
  opacityRef.current = opacity;

  const sparksRef = useRef<SparkParticle[]>([]);
  const witchRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    vx: number;
    phase: number;
    cooldown: number;
  }>({ active: false, x: -120, y: 130, vx: 2.8, phase: 0, cooldown: 220 });
  const [lightPaletteIdx, setLightPaletteIdx] = useState(0);
  const [sparkRingKey, setSparkRingKey] = useState(0);
  const [garlandFlash, setGarlandFlash] = useState(0);
  const heroRef = useRef<HTMLDivElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const svgAnimations = useRef<Animation[]>([]);
  const cycleGarlandMode = () => {
    const idx = GARLAND_MODES.findIndex((m) => m.id === garlandMode);
    onChangeGarlandMode(GARLAND_MODES[(idx + 1) % GARLAND_MODES.length].id);
    setGarlandFlash((k) => k + 1);
  };
  const [prefersReducedMotion, setPrefersReducedMotion] = useState<boolean>(() =>
    typeof window !== 'undefined' && window.matchMedia
      ? window.matchMedia('(prefers-reduced-motion: reduce)').matches
      : false
  );

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const sync = () => setPrefersReducedMotion(mq.matches);
    sync();
    mq.addEventListener('change', sync);
    return () => mq.removeEventListener('change', sync);
  }, []);

  // Окно скрыто: кадры не рисуются, анимации CSS стоят на месте.
  const [suspended, setSuspended] = useState(() => document.hidden);
  useEffect(() => {
    const sync = () => setSuspended(document.hidden);
    document.addEventListener('visibilitychange', sync);
    return () => document.removeEventListener('visibilitychange', sync);
  }, []);

  const safeSpeed = Math.max(0.2, Math.min(2.5, speed || 1));
  const safeDensity = Math.max(0, Math.min(2.5, Number.isFinite(density) ? density : 1));
  const isOff = styleMode === 'off';
  // «Шедевр» рисует свою сцену; гирлянда и неподвижные рисунки по краям остаются от «Атмосферы».
  const isMasterpiece = styleMode === 'masterpiece';
  const activeStyle = (isOff ? 'ornament' : isMasterpiece ? 'atmosphere' : styleMode) as 'engraving' | 'ornament' | 'atmosphere';
  const isStaticMode = motion === 'static';
  const effectiveStatic = isStaticMode || paused || prefersReducedMotion;
  const isAnimated = !effectiveStatic;
  const isInteractive = motion === 'interactive' && !paused && !prefersReducedMotion;
  const isAtmosphere = styleMode === 'atmosphere';
  const usesCanvasParticles = !isMasterpiece && (hasFloatingObjects(theme, styleMode) || theme === 'sea');
  const opacityScale = Math.max(0.05, Math.min(1, (opacity ?? 55) / 100));
  // Снег без отклика на курсор падает слоями CSS; canvas тогда нужен только для искр по нажатию.
  const narrow = window.innerWidth < 640;
  const snowCount = Math.round(
    (styleMode === 'engraving' ? (narrow ? 16 : 26) : styleMode === 'ornament' ? (narrow ? 22 : 40) : narrow ? 34 : 68) *
      safeDensity *
      (window.innerWidth < 400 ? 0.72 : 1) *
      (isWeakDevice ? 0.5 : 1),
  );
  const layeredSnow = !isMasterpiece && (theme === 'winter' || theme === 'christmas') && !isInteractive && !softwareRendering();
  const palette = theme === 'christmas' ? CHRISTMAS_LED_COLORS : LIGHT_PALETTES[lightPaletteIdx % LIGHT_PALETTES.length];

  const launchWitch = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    witchRef.current = {
      active: true,
      x: -110,
      y: Math.max(88, h * (0.14 + Math.random() * 0.24)),
      vx: 3.1 + Math.random() * 0.9,
      phase: 0,
      cooldown: 600,
    };
  };

  // Track cursor softly for interactive particle repulsion
  useEffect(() => {
    if (!isInteractive || isOff) return;
    const onMove = (e: PointerEvent) => {
      pointerRef.current = { x: e.clientX, y: e.clientY, active: true };
    };
    const onLeave = () => {
      pointerRef.current.active = false;
    };
    window.addEventListener('pointermove', onMove, { passive: true });
    document.documentElement.addEventListener('pointerleave', onLeave, { passive: true });
    return () => {
      window.removeEventListener('pointermove', onMove);
      document.documentElement.removeEventListener('pointerleave', onLeave);
    };
  }, [isInteractive, isOff]);

  const triggerSparkBurst = (rect: DOMRect) => {
    setSparkRingKey((k) => k + 1);
    if (!isAnimated || !usesCanvasParticles) return;
    const cx = rect.left + rect.width * 0.5;
    const cy = rect.top + rect.height * 0.45;
    const count = isAtmosphere ? 26 : 16;
    const newSparks: SparkParticle[] = Array.from({ length: count }, (_, i) => {
      const ang = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.4;
      const spd = 1.2 + Math.random() * 2.6;
      return {
        x: cx,
        y: cy,
        vx: Math.cos(ang) * spd,
        vy: Math.sin(ang) * spd - 0.6,
        life: 0,
        maxLife: 38 + Math.random() * 22,
        r: 1.4 + Math.random() * 2.5,
        color:
          styleMode === 'engraving'
            ? themeMode === 'dark'
              ? '#e2e8f0'
              : '#334155'
            : palette[i % palette.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-40), ...newSparks];
  };

  // Слои декора целиком прозрачны для нажатий (pointer-events: none). Отклик уголка и гирлянды — по нажатию на пустое
  // место страницы под ними: кнопки, поля и окна программы всегда важнее.
  const onEmptyClick = (e: MouseEvent) => {
    if (e.defaultPrevented || e.button !== 0 || isOff) return;
    if (!(e.target instanceof Element) || e.target.closest(BUSY_TARGET)) return;
    if (window.getSelection()?.toString()) return;
    const { clientX: x, clientY: y } = e;
    for (const el of heroRef.current?.querySelectorAll('[data-hero]') ?? []) {
      const rect = el.getBoundingClientRect();
      if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) continue;
      const action = el.getAttribute('data-hero');
      if (action === 'witch' && isAnimated) {
        launchWitch();
        return;
      }
      if (action === 'garland') cycleGarlandMode();
      else if (action !== 'spark') setLightPaletteIdx((p) => (p + 1) % LIGHT_PALETTES.length);
      triggerSparkBurst(rect);
      return;
    }
    // «Горячие точки» сцены «Шедевр»: они прозрачны для нажатий, поэтому нажатие передаётся отсюда (верхняя первой).
    const spots = Array.from(rootRef.current?.querySelectorAll('[data-hotspot]') ?? []).reverse();
    for (const el of spots) {
      const rect = el.getBoundingClientRect();
      if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) continue;
      el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y }));
      return;
    }
    const nearEdge = Math.min(x, y, window.innerWidth - x, window.innerHeight - y) <= EDGE_PX;
    if (edgeClicks && theme === 'christmas' && nearEdge) cycleGarlandMode();
  };
  // Анимации CSS внутри SVG переводим на свой шаг: останавливаем и сами двигаем их время. После каждой отрисовки набор мог измениться.
  useEffect(() => {
    const all = isAnimated ? (rootRef.current?.getAnimations?.({ subtree: true }) ?? []) : [];
    svgAnimations.current = all.filter((a) => {
      const target = (a.effect as KeyframeEffect | null)?.target;
      // сцена «Шедевр» двигает свои рисунки сама
      return target instanceof SVGElement && target.ownerSVGElement && !target.closest('.ms-masterpiece');
    });
    svgAnimations.current.forEach((a) => a.pause());
  });
  useEffect(() => {
    if (!isAnimated) return;
    let last = performance.now();
    return onDecorFrame((now) => {
      const dt = now - last;
      if (dt < SVG_STEP_MS) return;
      last = now;
      for (const a of svgAnimations.current) a.currentTime = Number(a.currentTime) + Math.min(dt, 200);
    });
  }, [isAnimated]);

  const onEmptyClickRef = useRef(onEmptyClick);
  onEmptyClickRef.current = onEmptyClick;
  useEffect(() => {
    const onClick = (e: MouseEvent) => onEmptyClickRef.current(e);
    window.addEventListener('click', onClick);
    return () => window.removeEventListener('click', onClick);
  }, []);

  // Canvas Engine:
  // - winter:    falling snowflakes
  // - botanical: organic wandering golden-yellow fireflies curving in ALL directions
  // - march8:    soft floating spring blossom petals
  // - autumn:    falling maple, oak & broadleaf leaves with calm flutter + periodic wind gusts
  // - halloween: floating ghosts, flapping bats & periodic/clickable flying witch on broomstick
  // - sea:       layered live ocean waves lapping bottom shore with foam & sunlit water reflection
  // - tech / slavic / celtic / runes: DISABLED (strictly static art + calm CSS shimmer)
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || isOff || effectiveStatic || !usesCanvasParticles) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let width = window.innerWidth;
    let height = window.innerHeight;
    let lastTs = performance.now();
    let elapsedSim = 0;
    const getDpr = () =>
      Math.min(window.devicePixelRatio || 1, isWeakDevice ? 1 : window.innerWidth < 640 ? 1.5 : 2);

    const resize = () => {
      const dpr = getDpr();
      width = window.innerWidth;
      height = window.innerHeight;
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();

    const maplePath = typeof Path2D !== 'undefined' ? new Path2D(MAPLE_LEAF_PATH) : null;
    const oakPath = typeof Path2D !== 'undefined' ? new Path2D(OAK_LEAF_PATH) : null;
    const broadPath = typeof Path2D !== 'undefined' ? new Path2D(BROADLEAF_PATH) : null;
    const mapleVeinPaths = typeof Path2D !== 'undefined' ? MAPLE_VEIN_PATHS.map((d) => new Path2D(d)) : [];
    const oakVeinPaths = typeof Path2D !== 'undefined' ? OAK_VEIN_PATHS.map((d) => new Path2D(d)) : [];
    const broadVeinPaths = typeof Path2D !== 'undefined' ? BROAD_VEIN_PATHS.map((d) => new Path2D(d)) : [];

    // Authentic multi-tone autumn blade gradients (base -> sunlit tip)
    const autumnLeafPalettes =
      themeMode === 'dark'
        ? [
            { base: '#9a3412', tip: '#f97316', vein: '#ffedd5' }, // fiery maple
            { base: '#7c2d12', tip: '#ef4444', vein: '#fecaca' }, // crimson maple
            { base: '#78350f', tip: '#d97706', vein: '#fef3c7' }, // russet oak
            { base: '#92400e', tip: '#f59e0b', vein: '#fde68a' }, // amber oak
            { base: '#a16207', tip: '#fde047', vein: '#fef9c3' }, // golden birch
            { base: '#854d0e', tip: '#eab308', vein: '#fef3c7' }, // honey leaf
          ]
        : [
            { base: '#7c2d12', tip: '#dc2626', vein: '#fed7aa' }, // crimson maple
            { base: '#9a3412', tip: '#ea580c', vein: '#ffedd5' }, // burnt orange maple
            { base: '#78350f', tip: '#b45309', vein: '#fde68a' }, // russet oak
            { base: '#854d0e', tip: '#d97706', vein: '#fef3c7' }, // amber oak
            { base: '#a16207', tip: '#ca8a04', vein: '#fef9c3' }, // ochre birch
            { base: '#713f12', tip: '#b45309', vein: '#fde68a' }, // bronze leaf
          ];
    const petalColors =
      themeMode === 'dark'
        ? ['#fda4af', '#fbcfe8', '#fef3c7', '#f9a8d4']
        : ['#e11d48', '#db2777', '#f43f5e', '#fb7185'];

    const isFireflies = theme === 'botanical';
    const isAutumn = theme === 'autumn';
    const isMarch8 = theme === 'march8';
    const isHalloween = theme === 'halloween';
    const isSea = theme === 'sea';

    const baseCount = isSea
      ? isAtmosphere
        ? width < 640
          ? 4
          : 7
        : 0
      : isHalloween
        ? styleMode === 'engraving'
          ? 5
          : styleMode === 'ornament'
            ? 8
            : 12
        : isAutumn
          ? styleMode === 'engraving'
            ? width < 640
              ? 8
              : 14
            : styleMode === 'ornament'
              ? width < 640
                ? 12
                : 22
              : width < 640
                ? 16
                : 30
          : isMarch8
            ? styleMode === 'engraving'
              ? width < 640
                ? 9
                : 15
              : styleMode === 'ornament'
                ? width < 640
                  ? 14
                  : 24
                : width < 640
                  ? 18
                  : 34
            : isFireflies
              ? styleMode === 'engraving'
                ? width < 640
                  ? 7
                  : 12
                : styleMode === 'ornament'
                  ? width < 640
                    ? 10
                    : 18
                  : width < 640
                    ? 14
                    : 26
              : styleMode === 'engraving'
                ? width < 640
                  ? 16
                  : 26
                : styleMode === 'ornament'
                  ? width < 640
                    ? 22
                    : 40
                  : width < 640
                    ? 34
                    : 68;

    // Gentle eco density reduction on very narrow portrait phones to conserve battery
    const mobileEcoScale = (width < 400 ? 0.72 : 1) * (isWeakDevice ? 0.5 : 1);
    const targetCount =
      safeDensity <= 0 || layeredSnow
        ? 0
        : Math.max(
            isSea && !isAtmosphere ? 0 : 1,
            Math.round(baseCount * safeDensity * mobileEcoScale)
          );
    const particles: Particle[] = Array.from({ length: targetCount }, (_, idx) => {
      const layer = (isSea
        ? (idx % 3)
        : isAtmosphere
          ? Math.random() < 0.55
            ? 0
            : Math.random() < 0.82
              ? 1
              : 2
          : 1) as 0 | 1 | 2;

      let kind: Particle['kind'] = 'dot';
      if (isSea) kind = 'gull';
      else if (isFireflies) kind = 'firefly';
      else if (isMarch8) kind = 'petal';
      else if (isAutumn) {
        const mod = idx % 3;
        kind = mod === 0 ? 'maple' : mod === 1 ? 'oak' : 'broadleaf';
      } else if (isHalloween) {
        kind = idx % 2 === 0 ? 'ghost' : 'bat';
      } else if (styleMode === 'ornament' && Math.random() < 0.3) {
        kind = 'crystal';
      }

      const baseR =
        kind === 'gull'
          ? layer === 0
            ? 8 + Math.random() * 4
            : layer === 1
              ? 14 + Math.random() * 5
              : 21 + Math.random() * 6
          : kind === 'ghost'
            ? 12 + Math.random() * 7
            : kind === 'bat'
              ? 8 + Math.random() * 6
              : kind === 'maple' || kind === 'oak' || kind === 'broadleaf'
                ? 0.65 + Math.random() * 0.55
                : kind === 'petal'
                  ? 3.8 + Math.random() * 3.4
                  : isFireflies
                    ? 1.8 + Math.random() * 1.9
                    : styleMode === 'engraving'
                      ? 1.1 + Math.random() * 1.3
                      : layer === 0
                        ? 1 + Math.random() * 1.1
                        : layer === 1
                          ? 1.6 + Math.random() * 1.8
                          : 3.1 + Math.random() * 2.5;

      const speedMag =
        kind === 'gull'
          ? layer === 0
            ? 0.28 + Math.random() * 0.16
            : layer === 1
              ? 0.52 + Math.random() * 0.24
              : 0.85 + Math.random() * 0.32
          : kind === 'bat'
            ? 1.05 + Math.random() * 0.9
            : kind === 'ghost'
              ? 0.24 + Math.random() * 0.3
              : isAutumn
                ? 0.45 + Math.random() * 0.58
                : isMarch8
                  ? 0.32 + Math.random() * 0.42
                  : isFireflies
                    ? 0.28 + Math.random() * 0.42
                    : layer === 0
                      ? 0.32 + Math.random() * 0.35
                      : layer === 1
                        ? 0.6 + Math.random() * 0.62
                        : 0.95 + Math.random() * 0.72;

      const autumnPal = isAutumn ? autumnLeafPalettes[idx % autumnLeafPalettes.length] : null;
      const color = isAutumn && autumnPal
        ? autumnPal.base
        : isMarch8
          ? petalColors[idx % petalColors.length]
          : '';

      return {
        x: Math.random() * width,
        y:
          kind === 'gull'
            ? 62 + Math.random() * (height * (layer === 0 ? 0.26 : layer === 1 ? 0.34 : 0.4))
            : kind === 'bat'
              ? 56 + Math.random() * (height * 0.42)
              : Math.random() * height,
        r:
          isAutumn
            ? baseR * (layer === 0 ? 0.78 : layer === 1 ? 0.96 : 1.18)
            : baseR,
        vy: speedMag,
        vx:
          kind === 'gull'
            ? (Math.random() < 0.72 ? 1 : -1) * speedMag
            : kind === 'bat'
              ? (Math.random() < 0.5 ? 1 : -1) * speedMag
              : kind === 'ghost'
                ? (Math.random() < 0.5 ? 1 : -1) * speedMag
                : (Math.random() - 0.5) * 0.35,
        driftPhase: Math.random() * Math.PI * 2,
        driftAmp: isAutumn ? 0.8 + Math.random() * 1.1 : 0.22 + Math.random() * 0.45,
        alpha:
          kind === 'gull'
            ? layer === 0
              ? 0.3 + Math.random() * 0.14
              : layer === 1
                ? 0.48 + Math.random() * 0.16
                : 0.66 + Math.random() * 0.18
            : isFireflies
              ? 0.78 + Math.random() * 0.22
              : isAutumn
                ? styleMode === 'engraving'
                  ? layer === 0
                    ? 0.34 + Math.random() * 0.16
                    : 0.52 + Math.random() * 0.24
                  : layer === 0
                    ? 0.46 + Math.random() * 0.18
                    : layer === 1
                      ? 0.66 + Math.random() * 0.2
                      : 0.8 + Math.random() * 0.16
                : isMarch8
                  ? 0.42 + Math.random() * 0.32
                  : kind === 'ghost'
                    ? 0.28 + Math.random() * 0.24
                    : kind === 'bat'
                      ? 0.48 + Math.random() * 0.3
                      : styleMode === 'engraving'
                        ? 0.28 + Math.random() * 0.25
                        : layer === 0
                          ? 0.26 + Math.random() * 0.24
                          : layer === 1
                            ? 0.38 + Math.random() * 0.32
                            : 0.28 + Math.random() * 0.26,
        layer,
        kind,
        rot: Math.random() * Math.PI * 2,
        vrot: (Math.random() - 0.5) * (isAutumn ? 0.02 : 0.018),
        heading: Math.random() * Math.PI * 2,
        wanderSpeed: speedMag,
        blinkPhase: Math.random() * Math.PI * 2,
        blinkSpeed: 0.018 + Math.random() * 0.022,
        color,
        color2: autumnPal?.tip,
        veinColor: autumnPal?.vein,
        tumblePhase: Math.random() * Math.PI * 2,
        tumbleSpeed: 0.016 + Math.random() * 0.018,
        flapPhase: Math.random() * Math.PI * 2,
      };
    });

    const snowRgb = themeMode === 'dark' ? '226, 238, 255' : '64, 92, 134';
    const fireflyCoreRgb = themeMode === 'dark' ? '255, 243, 150' : '217, 155, 20';
    const fireflyGlowRgb = themeMode === 'dark' ? '250, 204, 21' : '234, 179, 8';
    const batColor = themeMode === 'dark' ? '#cbd5e1' : '#334155';
    const ghostFill = themeMode === 'dark' ? '#e2e8f0' : '#475569';
    const witchColor = themeMode === 'dark' ? '#0f172a' : '#1e293b';

    const drawCrystal = (x: number, y: number, r: number, rot: number, alpha: number) => {
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(rot);
      ctx.strokeStyle = `rgba(${snowRgb}, ${alpha})`;
      ctx.lineWidth = 0.85;
      for (let i = 0; i < 3; i += 1) {
        ctx.beginPath();
        ctx.moveTo(0, -r * 1.9);
        ctx.lineTo(0, r * 1.9);
        ctx.stroke();
        ctx.rotate(Math.PI / 3);
      }
      ctx.restore();
    };

    const drawFirefly = (x: number, y: number, r: number, alpha: number) => {
      const haloR = r * 5.2;
      const grad = ctx.createRadialGradient(x, y, 0, x, y, haloR);
      grad.addColorStop(0, `rgba(${fireflyCoreRgb}, ${Math.min(1, alpha)})`);
      grad.addColorStop(0.28, `rgba(${fireflyGlowRgb}, ${(alpha * 0.58).toFixed(3)})`);
      grad.addColorStop(1, `rgba(${fireflyGlowRgb}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(x, y, haloR, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = `rgba(${fireflyCoreRgb}, ${Math.min(1, alpha * 1.15)})`;
      ctx.beginPath();
      ctx.arc(x, y, r * 0.72, 0, Math.PI * 2);
      ctx.fill();
    };

    const drawAutumnLeaf = (p: Particle, alpha: number, time: number) => {
      const path =
        p.kind === 'maple' ? maplePath : p.kind === 'oak' ? oakPath : broadPath;
      const veins =
        p.kind === 'maple' ? mapleVeinPaths : p.kind === 'oak' ? oakVeinPaths : broadVeinPaths;
      if (!path) return;

      // Subtle 3D tumbling tilt as air catches the curved leaf blade
      const tumble = Math.cos(time * (p.tumbleSpeed ?? 0.02) + (p.tumblePhase ?? p.driftPhase));
      const tiltX = 0.32 + Math.abs(tumble) * 0.68;
      const tiltY = 0.88 + Math.sin(time * (p.tumbleSpeed ?? 0.02) * 0.7 + p.driftPhase) * 0.12;

      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(p.rot);
      ctx.scale(p.r * tiltX, p.r * tiltY);
      ctx.globalAlpha = alpha;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';

      if (styleMode === 'engraving') {
        const ink = themeMode === 'dark' ? '#e2e8f0' : '#78350f';
        ctx.strokeStyle = ink;
        ctx.lineWidth = 0.9;
        ctx.stroke(path);
        ctx.globalAlpha = alpha * 0.56;
        ctx.lineWidth = 0.42;
        for (let v = 0; v < veins.length; v += 1) {
          ctx.stroke(veins[v]);
        }
        ctx.restore();
        return;
      }

      // Soft depth shadow beneath foreground/midground leaves
      if (p.layer === 2) {
        ctx.shadowColor = themeMode === 'dark' ? 'rgba(0,0,0,0.34)' : 'rgba(69,26,3,0.18)';
        ctx.shadowBlur = 4;
        ctx.shadowOffsetX = 1;
        ctx.shadowOffsetY = 2;
      }

      // Organic multi-tone leaf blade gradient (darker base -> sunlit outer edge)
      const grad = ctx.createLinearGradient(-4, 12, 5, -13);
      grad.addColorStop(0, p.color);
      grad.addColorStop(0.62, p.color2 ?? p.color);
      grad.addColorStop(1, themeMode === 'dark' ? '#fde68a' : p.color2 ?? p.color);
      ctx.fillStyle = grad;
      ctx.fill(path);

      ctx.shadowColor = 'transparent';
      ctx.shadowBlur = 0;

      // Delicate edge outline so translucent leaves read naturally
      ctx.strokeStyle = themeMode === 'dark' ? 'rgba(254, 243, 199, 0.32)' : 'rgba(69, 26, 3, 0.38)';
      ctx.lineWidth = 0.42;
      ctx.stroke(path);

      // Authentic botanical branching venation (midrib slightly stronger)
      ctx.strokeStyle = p.veinColor ?? (themeMode === 'dark' ? '#fef3c7' : '#fde68a');
      for (let v = 0; v < veins.length; v += 1) {
        ctx.globalAlpha = alpha * (v === 0 ? 0.62 : 0.42);
        ctx.lineWidth = v === 0 ? 0.5 : 0.32;
        ctx.stroke(veins[v]);
      }

      ctx.restore();
    };

    const drawBlossomPetal = (p: Particle, alpha: number) => {
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(p.rot);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = styleMode === 'engraving' ? (themeMode === 'dark' ? '#fbcfe8' : '#be123c') : p.color;
      ctx.beginPath();
      ctx.moveTo(0, -p.r);
      ctx.bezierCurveTo(p.r * 0.9, -p.r * 0.6, p.r * 0.7, p.r * 0.85, 0, p.r);
      ctx.bezierCurveTo(-p.r * 0.7, p.r * 0.85, -p.r * 0.9, -p.r * 0.6, 0, -p.r);
      ctx.fill();
      ctx.restore();
    };

    const drawGhost = (p: Particle, alpha: number, time: number) => {
      const s = p.r;
      const wave = Math.sin(time * 0.045 + p.driftPhase) * 2.2;
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = ghostFill;
      ctx.beginPath();
      ctx.arc(0, -s * 0.2, s * 0.68, Math.PI, 0, false);
      ctx.lineTo(s * 0.68, s * 0.75);
      ctx.quadraticCurveTo(s * 0.42, s * 0.45 + wave, s * 0.2, s * 0.78);
      ctx.quadraticCurveTo(0, s * 0.45 - wave, -s * 0.22, s * 0.78);
      ctx.quadraticCurveTo(-s * 0.45, s * 0.45 + wave, -s * 0.68, s * 0.75);
      ctx.closePath();
      ctx.fill();

      // Cute tiny eyes
      ctx.fillStyle = themeMode === 'dark' ? '#0f172a' : '#f8fafc';
      ctx.beginPath();
      ctx.arc(-s * 0.22, -s * 0.22, Math.max(1.2, s * 0.11), 0, Math.PI * 2);
      ctx.arc(s * 0.22, -s * 0.22, Math.max(1.2, s * 0.11), 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    };

    const drawGull = (p: Particle, alpha: number, time: number) => {
      const s = p.r;
      // Realistic alternating wingbeat & calm coastal gliding
      const glideGate = Math.max(0, Math.sin(time * 0.014 + p.driftPhase * 2.1));
      const flapAmp = 0.22 + glideGate * 0.78;
      const flap = Math.sin(time * (0.115 - p.layer * 0.012) + p.flapPhase) * flapAmp;
      const dir = p.vx >= 0 ? 1 : -1;

      const wristX = s * 0.48;
      const wristY = -s * (0.24 + flap * 0.32);
      const tipX = s * 1.08;
      const tipY = -s * (0.04 + flap * 0.66);

      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.scale(dir, 1);
      ctx.globalAlpha = alpha;
      ctx.strokeStyle =
        themeMode === 'dark'
          ? p.layer === 2
            ? '#f1f5f9'
            : '#cbd5e1'
          : p.layer === 2
            ? '#1e293b'
            : '#475569';
      ctx.lineWidth = p.layer === 2 ? 2.1 : p.layer === 1 ? 1.6 : 1.15;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';

      // Graceful dual-arc seagull wings
      ctx.beginPath();
      ctx.moveTo(-tipX, tipY);
      ctx.quadraticCurveTo(-wristX * 1.15, wristY * 1.25, -wristX, wristY);
      ctx.quadraticCurveTo(-wristX * 0.42, wristY * 0.65, 0, s * 0.08 - flap * 1.2);
      ctx.quadraticCurveTo(wristX * 0.42, wristY * 0.65, wristX, wristY);
      ctx.quadraticCurveTo(wristX * 1.15, wristY * 1.25, tipX, tipY);
      ctx.stroke();

      // Tiny sleek body dot on mid/foreground gulls
      if (p.layer > 0) {
        ctx.fillStyle = ctx.strokeStyle;
        ctx.beginPath();
        ctx.ellipse(0, s * 0.06 - flap * 1.2, s * 0.14, s * 0.055, -0.08, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    };

    const drawBat = (p: Particle, alpha: number, time: number) => {
      const w = p.r;
      const flap = Math.sin(time * 0.18 + p.flapPhase) * 0.55;
      const dir = p.vx >= 0 ? 1 : -1;
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.scale(dir, 1);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = batColor;
      ctx.beginPath();
      ctx.moveTo(0, -w * 0.25);
      ctx.quadraticCurveTo(-w * 0.8, -w * (0.9 + flap), -w * 1.45, -w * (0.1 - flap));
      ctx.quadraticCurveTo(-w * 0.9, w * 0.1, -w * 0.5, w * 0.35);
      ctx.quadraticCurveTo(-w * 0.2, w * 0.12, 0, w * 0.3);
      ctx.quadraticCurveTo(w * 0.2, w * 0.12, w * 0.5, w * 0.35);
      ctx.quadraticCurveTo(w * 0.9, w * 0.1, w * 1.45, -w * (0.1 - flap));
      ctx.quadraticCurveTo(w * 0.8, -w * (0.9 + flap), 0, -w * 0.25);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    };

    const drawWitch = (time: number, dt: number, spd: number, opFactor: number) => {
      const w = witchRef.current;
      if (!w.active) {
        w.cooldown -= dt * spd;
        if (w.cooldown <= 0) {
          w.active = true;
          w.x = -110;
          w.y = Math.max(88, height * (0.13 + Math.random() * 0.22));
          w.vx = 2.6 + Math.random() * 0.9;
          w.phase = 0;
        }
        return;
      }

      w.phase += 0.045 * dt * spd;
      w.x += w.vx * dt * spd;
      const wy = w.y + Math.sin(w.phase) * 14;
      if (w.x > width + 140) {
        w.active = false;
        w.cooldown = 420 + Math.random() * 440;
        return;
      }

      // Soft broomstick sparkles trailing behind
      if (Math.random() < 0.35 * dt) {
        sparksRef.current.push({
          x: w.x - 28,
          y: wy + 8 + (Math.random() - 0.5) * 6,
          vx: -0.4 - Math.random() * 0.5,
          vy: (Math.random() - 0.5) * 0.5,
          life: 0,
          maxLife: 24 + Math.random() * 14,
          r: 1.5 + Math.random() * 1.6,
          color: '#fde047',
        });
      }

      ctx.save();
      ctx.translate(w.x, wy);
      ctx.globalAlpha = Math.min(0.86, 0.78 * Math.max(0.45, opFactor));
      ctx.fillStyle = witchColor;
      ctx.strokeStyle = themeMode === 'dark' ? '#fde68a' : '#f97316';
      ctx.lineWidth = 0.7;

      // Broomstick handle + bristles
      ctx.beginPath();
      ctx.moveTo(-36, 10);
      ctx.lineTo(30, 0);
      ctx.lineWidth = 2.2;
      ctx.strokeStyle = themeMode === 'dark' ? '#a16207' : '#78350f';
      ctx.stroke();

      ctx.fillStyle = themeMode === 'dark' ? '#d97706' : '#92400e';
      ctx.beginPath();
      ctx.moveTo(-26, 8);
      ctx.lineTo(-42, 4);
      ctx.lineTo(-40, 17);
      ctx.lineTo(-26, 11);
      ctx.closePath();
      ctx.fill();

      // Silhouette rider, flowing cape & pointed hat
      ctx.fillStyle = themeMode === 'dark' ? '#cbd5e1' : '#1e293b';
      ctx.beginPath();
      // Cape trailing back
      ctx.moveTo(-4, -10);
      ctx.quadraticCurveTo(-22, -6 + Math.sin(time * 0.14) * 3, -30, 4);
      ctx.lineTo(-10, 6);
      // Torso sitting on broom
      ctx.lineTo(6, 5);
      ctx.lineTo(8, -10);
      ctx.closePath();
      ctx.fill();
      // Head
      ctx.beginPath();
      ctx.arc(4, -14, 5.2, 0, Math.PI * 2);
      ctx.fill();
      // Iconic pointed witch hat
      ctx.beginPath();
      ctx.moveTo(-6, -16);
      ctx.lineTo(14, -16);
      ctx.lineTo(5, -31);
      ctx.lineTo(-2, -16);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    };

    const drawSeaWaves = (time: number, opFactor: number) => {
      const t = time * 0.025;
      const baseAlpha = Math.max(0.14, Math.min(0.85, opFactor));

      if (styleMode === 'engraving') {
        // Minimal crisp undulating shoreline lines
        const strokeCol = themeMode === 'dark' ? '125, 211, 252' : '3, 105, 161';
        [0, 1, 2].forEach((layerIdx) => {
          const yBase = height - (56 - layerIdx * 16);
          const amp = 7 + (2 - layerIdx) * 2.5;
          const speedMul = 0.7 + layerIdx * 0.28;
          ctx.save();
          ctx.strokeStyle = `rgba(${strokeCol}, ${(baseAlpha * (0.42 + layerIdx * 0.2)).toFixed(3)})`;
          ctx.lineWidth = layerIdx === 2 ? 1.5 : 1.05;
          ctx.beginPath();
          for (let x = 0; x <= width + 24; x += 20) {
            const y =
              yBase +
              Math.sin(x * 0.0085 + t * speedMul + layerIdx * 1.4) * amp +
              Math.sin(x * 0.019 - t * 0.7) * (amp * 0.35);
            if (x === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.stroke();
          ctx.restore();
        });
        return;
      }

      // Layered rolling translucent ocean waves (ornament & full atmosphere)
      const waveConfigs =
        themeMode === 'dark'
          ? [
              { yOff: 96, amp: 11, freq: 0.0062, spd: 0.65, col: '12, 74, 110', a: 0.28, foam: false },
              { yOff: 68, amp: 13, freq: 0.0078, spd: 0.92, col: '14, 116, 144', a: 0.34, foam: false },
              { yOff: 44, amp: 12, freq: 0.0096, spd: 1.18, col: '56, 189, 248', a: 0.32, foam: true },
            ]
          : [
              { yOff: 96, amp: 11, freq: 0.0062, spd: 0.65, col: '3, 105, 161', a: 0.16, foam: false },
              { yOff: 68, amp: 13, freq: 0.0078, spd: 0.92, col: '14, 165, 233', a: 0.2, foam: false },
              { yOff: 44, amp: 12, freq: 0.0096, spd: 1.18, col: '56, 189, 248', a: 0.26, foam: true },
            ];

      // Gentle tide lap breathing vertically like surf meeting shore
      const tideLap = Math.sin(t * 0.55) * 8;

      waveConfigs.forEach((wc, idx) => {
        const yBase = height - wc.yOff + tideLap * (0.4 + idx * 0.35);
        const pts: { x: number; y: number }[] = [];
        for (let x = 0; x <= width + 24; x += 18) {
          const y =
            yBase +
            Math.sin(x * wc.freq + t * wc.spd + idx * 2.1) * wc.amp +
            Math.cos(x * wc.freq * 2.1 - t * wc.spd * 0.62) * (wc.amp * 0.32);
          pts.push({ x, y });
        }

        ctx.save();
        ctx.beginPath();
        ctx.moveTo(0, height);
        pts.forEach((pt) => ctx.lineTo(pt.x, pt.y));
        ctx.lineTo(width, height);
        ctx.closePath();

        const grad = ctx.createLinearGradient(0, yBase - wc.amp, 0, height);
        grad.addColorStop(0, `rgba(${wc.col}, ${(wc.a * baseAlpha).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${wc.col}, ${(wc.a * 1.45 * baseAlpha).toFixed(3)})`);
        ctx.fillStyle = grad;
        ctx.fill();

        // Frothy coastal foam line gently tracing the lapping wave crest
        if (wc.foam) {
          ctx.beginPath();
          pts.forEach((pt, i) => {
            if (i === 0) ctx.moveTo(pt.x, pt.y);
            else ctx.lineTo(pt.x, pt.y);
          });
          ctx.strokeStyle = `rgba(248, 250, 252, ${(0.58 * baseAlpha).toFixed(3)})`;
          ctx.lineWidth = isAtmosphere ? 2.6 : 1.8;
          ctx.stroke();

          // Soft secondary lacy foam bubbles near crest
          for (let i = 0; i < pts.length; i += 2) {
            const pt = pts[i];
            const bubble = Math.sin(t * 1.8 + i * 0.9);
            if (bubble > 0.15) {
              ctx.fillStyle = `rgba(255, 255, 255, ${(bubble * 0.35 * baseAlpha).toFixed(3)})`;
              ctx.beginPath();
              ctx.arc(pt.x, pt.y + 5 + bubble * 4, 1.5 + bubble * 2.2, 0, Math.PI * 2);
              ctx.fill();
            }
          }
        }
        ctx.restore();
      });

      // Shimmering golden sunlit reflection path (солнечная дорожка) under top-right sun
      if (isAtmosphere) {
        const sunX = width * 0.86;
        for (let r = 0; r < 14; r += 1) {
          const ry = height - 86 + r * 6.2;
          const halfW = 14 + r * 5.2 + Math.sin(t * 2.2 + r * 1.3) * 12;
          const sparkle = (0.14 + Math.max(0, Math.sin(t * 2.6 + r * 1.7)) * 0.28) * baseAlpha;
          ctx.fillStyle = `rgba(254, 240, 138, ${sparkle.toFixed(3)})`;
          ctx.beginPath();
          ctx.rect(sunX - halfW, ry, halfW * 2, 2.2);
          ctx.fill();
        }
      }
    };

    let dirty = false;
    const drawFrame = (ts: number) => {
      // Падающие слои canvas не трогают: без искр перерисовывать нечего.
      if (layeredSnow && sparksRef.current.length === 0 && !dirty) {
        lastTs = ts;
        return;
      }
      dirty = sparksRef.current.length > 0;
      const dt = Math.min(3, Math.max(0.2, (ts - lastTs) / 16.67));
      lastTs = ts;
      const spd = Math.max(0.2, Math.min(2.5, speedRef.current || 1));
      const opFactor = Math.max(0.05, Math.min(1, (opacityRef.current ?? 55) / 100));
      elapsedSim += dt * spd;

      ctx.clearRect(0, 0, width, height);
      const ptr = pointerRef.current;

      if (isSea) {
        drawSeaWaves(elapsedSim, opFactor);
      }

      // Alternating calm vs smooth autumn wind gust
      const windGust = isAutumn
        ? Math.max(0, Math.sin(elapsedSim * 0.0042) * 0.65 + Math.sin(elapsedSim * 0.0097) * 0.35)
        : 0;

      for (let i = 0; i < particles.length; i += 1) {
        const p = particles[i];

        if (p.kind === 'firefly') {
          const turn =
            Math.sin(elapsedSim * 0.011 + p.driftPhase) * 0.032 +
            Math.cos(elapsedSim * 0.0063 + p.driftPhase * 1.7) * 0.022;
          p.heading += turn * dt * spd;
          p.x += Math.cos(p.heading) * p.wanderSpeed * dt * spd;
          p.y += Math.sin(p.heading) * p.wanderSpeed * dt * spd;

          if (p.x < -24) p.x = width + 20;
          if (p.x > width + 24) p.x = -20;
          if (p.y < -24) p.y = height + 20;
          if (p.y > height + 24) p.y = -20;

          if (isInteractive && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const distSq = dx * dx + dy * dy;
            if (distSq < 110 * 110 && distSq > 1) {
              const dist = Math.sqrt(distSq);
              const push = ((110 - dist) / 110) * 0.9 * dt;
              p.x += (dx / dist) * push;
              p.y += (dy / dist) * push;
            }
          }

          const rawBlink = Math.sin(elapsedSim * p.blinkSpeed + p.blinkPhase);
          const blink = Math.pow(Math.max(0, (rawBlink + 1) * 0.5), 2.1);
          drawFirefly(p.x, p.y, p.r, (0.08 + blink * 0.88) * p.alpha * opFactor);
          continue;
        }

        if (p.kind === 'ghost') {
          p.x += p.vx * dt * spd;
          p.y += Math.sin(elapsedSim * 0.022 + p.driftPhase) * 0.45 * dt * spd;
          if (p.x < -40) p.x = width + 36;
          if (p.x > width + 40) p.x = -36;
          drawGhost(p, Math.min(0.8, p.alpha * opFactor), elapsedSim);
          continue;
        }

        if (p.kind === 'gull') {
          const flapLift = Math.sin(elapsedSim * (0.115 - p.layer * 0.012) + p.flapPhase);
          p.x += p.vx * dt * spd;
          p.y += (Math.sin(elapsedSim * 0.018 + p.driftPhase) * 0.22 - flapLift * 0.09) * dt * spd;
          if (p.x > width + 52) {
            p.x = -48;
            p.y = 62 + Math.random() * (height * (p.layer === 0 ? 0.26 : p.layer === 1 ? 0.34 : 0.4));
          } else if (p.x < -52) {
            p.x = width + 48;
            p.y = 62 + Math.random() * (height * (p.layer === 0 ? 0.26 : p.layer === 1 ? 0.34 : 0.4));
          }
          drawGull(p, Math.min(0.88, p.alpha * Math.max(0.45, opFactor)), elapsedSim);
          continue;
        }

        if (p.kind === 'bat') {
          p.x += p.vx * dt * spd;
          p.y += Math.sin(elapsedSim * 0.036 + p.driftPhase) * 0.72 * dt * spd;
          if (p.x < -36) p.x = width + 32;
          if (p.x > width + 36) p.x = -32;
          drawBat(p, Math.min(0.85, p.alpha * opFactor), elapsedSim);
          continue;
        }

        if (p.kind === 'maple' || p.kind === 'oak' || p.kind === 'broadleaf') {
          // Graceful pendulum flutter + smooth autumn gusts
          const flutter = Math.sin(elapsedSim * 0.024 + p.driftPhase) * p.driftAmp;
          const gustPush = windGust * (1.85 + (p.layer + 1) * 0.55);
          p.y += p.vy * (1 - windGust * 0.16) * dt * spd;
          p.x += (flutter * 0.82 + gustPush) * dt * spd;
          p.rot += (p.vrot + flutter * 0.012 + gustPush * 0.008) * dt * spd;

          if (isInteractive && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const distSq = dx * dx + dy * dy;
            if (distSq < 120 * 120 && distSq > 1) {
              const dist = Math.sqrt(distSq);
              const force = ((120 - dist) / 120) * 1.9 * dt;
              p.x += (dx / dist) * force;
              p.y += (dy / dist) * force * 0.55;
            }
          }

          if (p.y > height + 24) {
            p.y = -20;
            p.x = Math.random() * width;
          }
          if (p.x > width + 24) p.x = -18;
          if (p.x < -24) p.x = width + 18;
          drawAutumnLeaf(p, Math.min(0.94, p.alpha * Math.max(0.35, opFactor)), elapsedSim);
          continue;
        }

        if (p.kind === 'petal') {
          const sway = Math.sin(elapsedSim * 0.02 + p.driftPhase) * 0.58;
          p.y += p.vy * dt * spd;
          p.x += (p.vx + sway) * dt * spd;
          p.rot += p.vrot * dt * spd;
          if (p.y > height + 16) {
            p.y = -14;
            p.x = Math.random() * width;
          }
          if (p.x > width + 16) p.x = -12;
          if (p.x < -16) p.x = width + 12;
          drawBlossomPetal(p, Math.min(0.86, p.alpha * opFactor));
          continue;
        }

        // Winter falling snowflakes
        const sway = Math.sin(elapsedSim * 0.02 + p.driftPhase) * p.driftAmp;
        p.y += p.vy * dt * spd;
        p.x += (p.vx + sway * 0.42) * dt * spd;
        p.rot += p.vrot * dt * spd;

        if (isInteractive && ptr.active) {
          const dx = p.x - ptr.x;
          const dy = p.y - ptr.y;
          const distSq = dx * dx + dy * dy;
          const radius = isAtmosphere ? 120 : 88;
          if (distSq < radius * radius && distSq > 1) {
            const dist = Math.sqrt(distSq);
            const force = ((radius - dist) / radius) * 1.4 * dt;
            p.x += (dx / dist) * force;
            p.y += (dy / dist) * force * 0.65;
          }
        }

        if (p.y > height + 16) {
          p.y = -12;
          p.x = Math.random() * width;
        }
        if (p.x < -16) p.x = width + 12;
        if (p.x > width + 16) p.x = -12;

        const effectiveAlpha = Math.min(0.88, p.alpha * opFactor);
        if (p.kind === 'crystal') {
          drawCrystal(p.x, p.y, p.r, p.rot, effectiveAlpha);
        } else if (isAtmosphere && p.layer === 2) {
          const grad = ctx.createRadialGradient(p.x, p.y, 0, p.x, p.y, p.r * 2.2);
          grad.addColorStop(0, `rgba(${snowRgb}, ${effectiveAlpha})`);
          grad.addColorStop(1, `rgba(${snowRgb}, 0)`);
          ctx.fillStyle = grad;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 2.2, 0, Math.PI * 2);
          ctx.fill();
        } else {
          ctx.fillStyle = `rgba(${snowRgb}, ${effectiveAlpha})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      if (isHalloween) {
        drawWitch(elapsedSim, dt, spd, opFactor);
      }

      if (sparksRef.current.length > 0) {
        sparksRef.current = sparksRef.current.filter((sp) => {
          sp.life += dt * spd;
          if (sp.life > sp.maxLife) return false;
          sp.x += sp.vx * dt * spd;
          sp.y += sp.vy * dt * spd;
          sp.vy += 0.035 * dt * spd;
          const a = Math.max(0, 1 - sp.life / sp.maxLife);
          ctx.save();
          ctx.globalAlpha = a * Math.max(0.3, opFactor);
          ctx.fillStyle = sp.color;
          ctx.beginPath();
          ctx.arc(sp.x, sp.y, sp.r * (0.5 + 0.5 * a), 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
          return true;
        });
      }
    };

    drawFrame(lastTs);
    const stop = onSmoothFrame(drawFrame, fps);
    window.addEventListener('resize', resize);
    return () => {
      stop();
      window.removeEventListener('resize', resize);
    };
  }, [theme, styleMode, isOff, isAtmosphere, usesCanvasParticles, effectiveStatic, isAnimated, isInteractive, themeMode, safeDensity, fps, layeredSnow]);

  const bottomOffsetClass = raised
    ? `${raised === 'chat' ? 'bottom-[calc(9.75rem+var(--safe-bottom))]' : 'bottom-[calc(7rem+var(--safe-bottom))]'} lg:bottom-[calc(5rem+var(--safe-bottom)+var(--dock-space))]`
    : 'bottom-[calc(4rem+var(--safe-bottom))] lg:bottom-[calc(0.75rem+var(--safe-bottom)+var(--dock-space))]';

  // Top atmospheric glow palette per theme
  const atmosphereGradient =
    theme === 'christmas'
      ? themeMode === 'dark'
        ? 'radial-gradient(60% 80% at 20% 10%, rgba(16, 185, 129, 0.34) 0%, transparent 65%), radial-gradient(55% 75% at 80% 14%, rgba(239, 68, 68, 0.3) 0%, transparent 66%), radial-gradient(48% 68% at 50% 0%, rgba(251, 191, 36, 0.34) 0%, transparent 70%)'
        : 'radial-gradient(60% 80% at 22% 10%, rgba(16, 185, 129, 0.24) 0%, transparent 65%), radial-gradient(55% 75% at 78% 12%, rgba(220, 38, 38, 0.18) 0%, transparent 66%), radial-gradient(48% 68% at 50% 0%, rgba(245, 158, 11, 0.24) 0%, transparent 70%)'
      : theme === 'winter'
      ? themeMode === 'dark'
        ? 'radial-gradient(65% 80% at 28% 15%, var(--accent) 0%, transparent 65%), radial-gradient(55% 75% at 72% 20%, rgba(52, 211, 153, 0.55) 0%, transparent 68%), radial-gradient(45% 65% at 50% 0%, rgba(96, 165, 250, 0.45) 0%, transparent 70%)'
        : 'radial-gradient(60% 80% at 25% 15%, var(--accent) 0%, transparent 65%), radial-gradient(55% 75% at 75% 15%, rgba(56, 189, 248, 0.4) 0%, transparent 68%)'
      : theme === 'march8'
        ? 'radial-gradient(60% 80% at 85% 10%, rgba(253, 224, 71, 0.48) 0%, transparent 65%), radial-gradient(55% 75% at 25% 15%, rgba(244, 114, 182, 0.36) 0%, transparent 68%)'
        : theme === 'autumn'
          ? 'radial-gradient(60% 80% at 82% 12%, rgba(245, 158, 11, 0.48) 0%, transparent 66%), radial-gradient(55% 75% at 24% 18%, rgba(220, 38, 38, 0.28) 0%, transparent 68%)'
          : theme === 'halloween'
            ? 'radial-gradient(58% 78% at 82% 12%, rgba(249, 115, 22, 0.45) 0%, transparent 65%), radial-gradient(55% 75% at 25% 14%, rgba(139, 92, 246, 0.38) 0%, transparent 68%)'
            : theme === 'sea'
              ? 'radial-gradient(65% 85% at 88% 8%, rgba(253, 224, 71, 0.5) 0%, transparent 62%), radial-gradient(60% 75% at 26% 14%, rgba(56, 189, 248, 0.42) 0%, transparent 68%)'
              : theme === 'tech'
                ? 'radial-gradient(60% 75% at 30% 10%, var(--accent) 0%, transparent 66%), radial-gradient(55% 75% at 75% 15%, rgba(56, 189, 248, 0.45) 0%, transparent 68%)'
                : theme === 'slavic'
                  ? 'radial-gradient(60% 75% at 35% 12%, rgba(251, 191, 36, 0.45) 0%, transparent 65%), radial-gradient(55% 75% at 75% 18%, var(--accent) 0%, transparent 68%)'
                  : theme === 'botanical'
                    ? 'radial-gradient(60% 75% at 25% 12%, rgba(52, 211, 153, 0.4) 0%, transparent 65%), radial-gradient(55% 75% at 78% 18%, var(--accent) 0%, transparent 68%)'
                    : theme === 'celtic'
                      ? 'radial-gradient(60% 75% at 28% 10%, rgba(16, 185, 129, 0.45) 0%, transparent 66%), radial-gradient(50% 70% at 76% 18%, var(--accent) 0%, transparent 68%)'
                      : 'radial-gradient(60% 75% at 32% 10%, rgba(96, 165, 250, 0.45) 0%, transparent 66%), radial-gradient(50% 70% at 72% 18%, var(--accent) 0%, transparent 68%)';

  return (
    <div ref={rootRef} className="contents ms-ambient-root" data-testid="ambient-decor" data-paused={paused || suspended} data-suspended={suspended} aria-hidden="true">
      {/* ─── Background Visual Layers (pointer-events: none) ─── */}
      {!isOff && (
        <div
          className="fixed inset-0 pointer-events-none overflow-hidden z-[-1] select-none transition-opacity duration-200"
          data-ambient-layer="true"
          style={{ opacity: opacityScale }}
          aria-hidden="true"
          data-ambient-theme={theme}
          data-ambient-style={styleMode}
          data-ambient-motion={motion}
        >
          {/* ===== STYLE 1: «Гравюра» (Minimal Monochrome Side Borders) ===== */}
          {styleMode === 'engraving' && (
            <div className="absolute inset-0 text-[var(--accent)]">
              {theme === 'christmas' ? (
                <>
                  <ChristmasSideStrip className="hidden md:block absolute left-4 lg:left-64 top-16 h-[78vh] w-9 opacity-65" />
                  <ChristmasSideStrip className="hidden md:block absolute right-4 top-16 h-[78vh] w-9 opacity-65" />
                </>
              ) : theme === 'winter' ? (
                <>
                  <WinterSideStrip className="hidden md:block absolute left-2 lg:left-64 top-16 h-[78vh] w-8 opacity-65" />
                  <WinterSideStrip className="hidden md:block absolute right-2 top-16 h-[78vh] w-8 opacity-65" />
                  <CrystalFlake size={62} strokeWidth={0.95} className="absolute left-3 lg:left-[17rem] top-14 opacity-50 hidden sm:block" />
                  <CrystalFlake size={48} strokeWidth={0.95} className="absolute right-6 top-16 opacity-60" />
                </>
              ) : isSeasonalTheme(theme) ? (
                <>
                  <SeasonalSideStrip
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="hidden md:block absolute left-2 lg:left-64 top-16 h-[78vh] w-10 opacity-72"
                  />
                  <SeasonalSideStrip
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="hidden md:block absolute right-2 top-16 h-[78vh] w-10 opacity-72"
                  />
                </>
              ) : (
                <>
                  <EverydaySideStrip
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="hidden md:block absolute left-2 lg:left-64 top-16 h-[78vh] w-10 opacity-70"
                  />
                  <EverydaySideStrip
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="hidden md:block absolute right-2 top-16 h-[78vh] w-10 opacity-70"
                  />
                </>
              )}
              <svg viewBox="0 0 120 120" className="absolute top-14 left-0 lg:left-64 w-20 h-20 opacity-35 hidden sm:block" fill="none" stroke="currentColor" strokeWidth="0.9">
                <path d="M12 96V20a8 8 0 018-8h76" />
              </svg>
              <svg viewBox="0 0 120 120" className="absolute bottom-0 right-0 w-20 h-20 opacity-35 hidden sm:block" fill="none" stroke="currentColor" strokeWidth="0.9">
                <path d="M108 24v76a8 8 0 01-8 8H24" />
              </svg>
            </div>
          )}

          {/* ===== STYLE 2: «Узоры» (Rich 4-Corner Art) ===== */}
          {styleMode === 'ornament' && (
            <div className="absolute inset-0 text-[var(--accent)]">
              {theme === 'christmas' ? (
                <>
                  <ChristmasCornerArt
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode={activeStyle}
                    className="absolute top-12 left-0 lg:left-64 w-40 h-40 sm:w-52 sm:h-52 opacity-92"
                  />
                  <ChristmasCornerArt
                    flipX
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode={activeStyle}
                    className="absolute top-12 right-0 w-40 h-40 sm:w-56 sm:h-56 opacity-95"
                  />
                  <ChristmasCornerArt
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode={activeStyle}
                    className="hidden sm:block absolute bottom-0 left-0 lg:left-64 w-36 h-36 sm:w-44 sm:h-44 opacity-78"
                  />
                  <ChristmasCornerArt
                    flipX
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode={activeStyle}
                    className="hidden sm:block absolute bottom-0 right-0 w-36 h-36 sm:w-44 sm:h-44 opacity-82"
                  />
                </>
              ) : theme === 'winter' ? (
                <>
                  <WindowFrostFern className="absolute top-14 left-0 lg:left-64 w-44 h-44 sm:w-56 sm:h-56 opacity-85" />
                  <WindowFrostFern flipX className="absolute top-14 right-0 w-44 h-44 sm:w-60 sm:h-60 opacity-90" />
                  <WindowFrostFern flipY className="absolute bottom-0 left-0 lg:left-64 w-40 h-40 sm:w-52 sm:h-52 opacity-75" />
                  <WindowFrostFern flipX flipY className="absolute bottom-0 right-0 w-44 h-44 sm:w-56 sm:h-56 opacity-85" />
                  <svg
                    viewBox="0 0 180 76"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="0.95"
                    className={`hidden sm:block absolute top-14 right-24 w-44 h-20 opacity-75 ${isAnimated ? 'ms-ambient-sway' : ''}`}
                    style={isAnimated ? { animationDuration: `${(7 / safeSpeed).toFixed(2)}s` } : undefined}
                  >
                    <line x1="28" y1="0" x2="28" y2="34" />
                    <polygon points="28,34 31,42 39,42 32,47 35,55 28,50 21,55 24,47 17,42 25,42" />
                    <line x1="90" y1="0" x2="90" y2="20" />
                    <polygon points="90,20 93,26 99,26 94,30 96,36 90,32 84,36 86,30 81,26 87,26" />
                    <line x1="142" y1="0" x2="142" y2="42" />
                    <polygon points="142,42 144,48 150,48 145,52 147,58 142,54 137,58 139,52 134,48 140,48" />
                  </svg>
                </>
              ) : isSeasonalTheme(theme) ? (
                <>
                  <SeasonalCornerArt
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute top-14 left-0 lg:left-64 w-40 h-40 sm:w-52 sm:h-52 opacity-85"
                  />
                  <SeasonalCornerArt
                    theme={theme}
                    flipX
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute top-14 right-0 w-40 h-40 sm:w-56 sm:h-56 opacity-90"
                  />
                  <SeasonalCornerArt
                    theme={theme}
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute bottom-0 left-0 lg:left-64 w-36 h-36 sm:w-48 sm:h-48 opacity-75"
                  />
                  <SeasonalCornerArt
                    theme={theme}
                    flipX
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute bottom-0 right-0 w-40 h-40 sm:w-52 sm:h-52 opacity-80"
                  />
                </>
              ) : (
                <>
                  <EverydayCornerArt
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute top-14 left-0 lg:left-64 w-40 h-40 sm:w-52 sm:h-52 opacity-85"
                  />
                  <EverydayCornerArt
                    theme={theme}
                    flipX
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute top-14 right-0 w-40 h-40 sm:w-56 sm:h-56 opacity-90"
                  />
                  <EverydayCornerArt
                    theme={theme}
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute bottom-0 left-0 lg:left-64 w-36 h-36 sm:w-48 sm:h-48 opacity-75"
                  />
                  <EverydayCornerArt
                    theme={theme}
                    flipX
                    flipY
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    className="absolute bottom-0 right-0 w-40 h-40 sm:w-52 sm:h-52 opacity-80"
                  />
                </>
              )}
            </div>
          )}

          {/* ===== STYLE 3: «Атмосфера» (Soft Glow + Sun/Rays/Moon + Horizon) ===== */}
          {styleMode === 'atmosphere' && (
            <div className="absolute inset-0">
              <div
                className={`absolute -top-24 inset-x-0 h-72 ${isAnimated && !isWeakDevice ? 'ms-ambient-aurora' : ''}`}
                style={{
                  opacity: themeMode === 'dark' ? 0.52 : 0.34,
                  animationDuration: isAnimated ? `${(16 / safeSpeed).toFixed(2)}s` : undefined,
                  background: atmosphereGradient,
                }}
              />
              {themeMode === 'dark' && theme !== 'sea' && theme !== 'march8' && (
                <svg viewBox="0 0 1200 220" className="absolute top-12 inset-x-0 w-full h-44 text-white opacity-55">
                  {[
                    [90, 32, 1.3],
                    [210, 68, 1],
                    [340, 26, 1.6],
                    [465, 58, 1.1],
                    [610, 24, 1.4],
                    [735, 76, 1.2],
                    [880, 30, 1.5],
                    [995, 64, 1.1],
                    [1110, 28, 1.7],
                    [1160, 88, 1],
                  ].map(([cx, cy, r], idx) => (
                    <circle
                      key={idx}
                      cx={cx}
                      cy={cy}
                      r={r}
                      fill="currentColor"
                      className={isAnimated ? 'ms-ambient-twinkle' : ''}
                      style={
                        isAnimated
                          ? {
                              animationDelay: `${(idx * 0.4) / safeSpeed}s`,
                              animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s`,
                            }
                          : undefined
                      }
                    />
                  ))}
                </svg>
              )}
              {isSeasonalTheme(theme) ? (
                <SeasonalAtmosphereBackdrop
                  theme={theme}
                  isAnimated={isAnimated}
                  safeSpeed={safeSpeed}
                  themeMode={themeMode}
                />
              ) : theme === 'christmas' ? (
                <>
                  <ChristmasCornerArt
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode="atmosphere"
                    className="absolute top-12 left-0 lg:left-64 w-40 h-40 sm:w-52 sm:h-52 opacity-92"
                  />
                  <ChristmasCornerArt
                    flipX
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    styleMode="atmosphere"
                    className="absolute top-12 right-0 w-40 h-40 sm:w-56 sm:h-56 opacity-95"
                  />
                </>
              ) : (
                theme !== 'winter' && (
                  <EverydayAtmosphereCorners
                    theme={theme}
                    isAnimated={isAnimated}
                    safeSpeed={safeSpeed}
                    palette={palette}
                  />
                )
              )}
              {theme !== 'sea' && (
                <svg viewBox="0 0 1440 160" preserveAspectRatio="none" className="absolute bottom-0 inset-x-0 w-full h-24 sm:h-32 text-[var(--accent)] opacity-22">
                  <path d="M0,120 C240,78 480,136 740,104 C1020,72 1240,118 1440,92 L1440,160 L0,160 Z" fill="currentColor" opacity="0.45" />
                  <path d="M0,138 C280,110 560,152 880,128 C1120,110 1320,138 1440,122 L1440,160 L0,160 Z" fill="currentColor" opacity="0.7" />
                </svg>
              )}
            </div>
          )}

          {/* Static drawn margin accents when motion === 'static' OR auto-paused during video/call/screen share */}
          {effectiveStatic &&
            (theme === 'christmas' ? (
              <ChristmasStaticAccents />
            ) : theme === 'winter' ? (
              <StaticDrawnSnowflakes styleMode={styleMode} />
            ) : isSeasonalTheme(theme) ? (
              <SeasonalStaticAccents theme={theme} />
            ) : (
              <EverydayStaticAccents theme={theme} />
            ))}
        </div>
      )}

      {/* ─── Full-Perimeter Interactive LED Garland (Christmas / New Year) ─── */}
      {!isOff && theme === 'christmas' && (
        <ChristmasPerimeterGarland
          mode={garlandMode}
          styleMode={activeStyle}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          themeMode={themeMode}
          lang={lang}
          flash={garlandFlash}
        />
      )}

      {/* ─── Canvas Layer (winter, botanical, march8, autumn, halloween, sea) ─── */}
      {!isOff && !effectiveStatic && usesCanvasParticles && (
        <canvas
          ref={canvasRef}
          className="fixed inset-0 pointer-events-none z-[18]" data-ambient-layer="true"
          aria-hidden="true"
        />
      )}

      {!isOff && !effectiveStatic && layeredSnow && (
        <SnowLayers
          styleMode={activeStyle}
          dark={themeMode === 'dark'}
          count={snowCount}
          speed={safeSpeed}
          opacity={opacityScale}
          fps={fps}
        />
      )}

      {isMasterpiece && (
        <MasterpieceLayer
          theme={theme}
          motion={motion}
          opacity={opacity}
          speed={speed}
          density={density}
          fps={fps}
          themeMode={themeMode}
          lang={lang}
          paused={paused}
          raised={raised}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          garlandMode={garlandMode}
          prefersReducedMotion={prefersReducedMotion}
        />
      )}

      {/* ─── Bottom-right Signature Corner Scene (отклик на нажатие — в onEmptyClick) ─── */}
      {!isOff && !isMasterpiece && (
        <div
          ref={heroRef}
          className={`fixed right-3 sm:right-5 ${bottomOffsetClass} z-[22] pointer-events-none select-none transition-opacity duration-200`}
          data-ambient-layer="true"
          style={{ opacity: opacityScale }}
        >
          {theme === 'christmas' ? (
            <div data-hero="garland" className="relative">
              <ChristmasCornerHero
                styleMode={activeStyle}
                isAnimated={isAnimated}
                safeSpeed={safeSpeed}
                garlandMode={garlandMode}
              />
              {sparkRingKey > 0 && isAnimated && (
                <span
                  key={sparkRingKey}
                  className="ms-ambient-spark absolute inset-0 rounded-full border border-[var(--accent)] pointer-events-none"
                />
              )}
            </div>
          ) : isSeasonalTheme(theme) ? (
            <div data-hero={theme === 'halloween' ? 'witch' : 'lights'} className="relative">
              <SeasonalCornerHero
                theme={theme}
                styleMode={activeStyle}
                isAnimated={isAnimated}
                safeSpeed={safeSpeed}
                themeMode={themeMode}
              />
              {sparkRingKey > 0 && isAnimated && (
                <span
                  key={sparkRingKey}
                  className="ms-ambient-spark absolute inset-0 rounded-full border border-[var(--accent)] pointer-events-none"
                />
              )}
            </div>
          ) : theme !== 'winter' ? (
            <div data-hero="lights" className="relative">
              <EverydayCornerHero
                theme={theme}
                styleMode={activeStyle}
                isAnimated={isAnimated}
                safeSpeed={safeSpeed}
                palette={palette}
              />
              {sparkRingKey > 0 && isAnimated && (
                <span
                  key={sparkRingKey}
                  className="ms-ambient-spark absolute inset-0 rounded-full border border-[var(--accent)] pointer-events-none"
                />
              )}
            </div>
          ) : styleMode === 'engraving' ? (
            <div data-hero="spark" className="relative">
              <svg width="76" height="96" viewBox="0 0 100 124" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" className="text-[var(--accent)]">
                <line x1="16" y1="115" x2="84" y2="115" opacity="0.55" />
                <path d={NATURAL_SPRUCE_PATH} />
                <path d="M40 43 Q50 47 60 43" opacity="0.45" strokeWidth="0.9" />
                <path d="M32 63 Q50 69 68 63" opacity="0.4" strokeWidth="0.9" />
                <path d="M24 85 Q50 93 76 85" opacity="0.35" strokeWidth="0.9" />
                <polygon points="50,3 52,8.5 58,9 53.5,12.5 55,18 50,15 45,18 46.5,12.5 42,9 48,8.5" strokeWidth="1.1" />
              </svg>
              {sparkRingKey > 0 && isAnimated && (
                <span key={sparkRingKey} className="ms-ambient-spark absolute inset-0 rounded-full border border-[var(--accent)] pointer-events-none" />
              )}
            </div>
          ) : (
            <div className="flex items-end gap-1.5 relative">
              {isAtmosphere && (
                <div
                  className="absolute -bottom-2 right-0 w-36 h-12 rounded-full pointer-events-none"
                  style={{
                    background: `radial-gradient(circle, ${palette[0]}48 0%, transparent 72%)`,
                    filter: 'blur(8px)',
                  }}
                />
              )}
              <div data-hero="lights" className="relative">
                <svg width={isAtmosphere ? 92 : 84} height={isAtmosphere ? 116 : 106} viewBox="0 0 100 124" fill="none">
                  {isAtmosphere && <circle cx="50" cy="64" r="42" fill={palette[0]} fillOpacity="0.1" />}
                  <path
                    d={NATURAL_SPRUCE_PATH}
                    fill={isAtmosphere ? (themeMode === 'dark' ? '#0f2729' : '#1f4d45') : 'var(--accent)'}
                    fillOpacity={isAtmosphere ? 1 : 0.28}
                    stroke={isAtmosphere ? palette[1] : 'var(--accent)'}
                    strokeOpacity={isAtmosphere ? 0.34 : 1}
                    strokeWidth={isAtmosphere ? 0.95 : 1.35}
                    strokeLinejoin="round"
                  />
                  <path d="M41 31 Q50 35 59 31" stroke="#f8fafc" strokeOpacity="0.58" strokeWidth="1.9" strokeLinecap="round" />
                  <path d="M32 47 Q50 54 68 47" stroke="#f8fafc" strokeOpacity="0.5" strokeWidth="2.1" strokeLinecap="round" />
                  <path d="M23 67 Q50 75 77 67" stroke="#f8fafc" strokeOpacity="0.46" strokeWidth="2.2" strokeLinecap="round" />
                  <path d="M16 89 Q50 98 84 89" stroke="#f8fafc" strokeOpacity="0.4" strokeWidth="2.4" strokeLinecap="round" />
                  {isAtmosphere && <circle cx="50" cy="11" r="9" fill={palette[0]} fillOpacity="0.28" />}
                  <polygon
                    points="50,3 52.5,9 59,9.5 54,13.5 55.5,19.5 50,16 44.5,19.5 46,13.5 41,9.5 47.5,9"
                    fill={palette[0]}
                    className={isAnimated ? 'ms-ambient-twinkle' : ''}
                    style={isAnimated ? { animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s` } : undefined}
                  />
                  {[
                    [45, 36],
                    [56, 40],
                    [39, 55],
                    [51, 52],
                    [62, 58],
                    [33, 74],
                    [47, 72],
                    [60, 77],
                    [27, 94],
                    [44, 92],
                    [58, 96],
                    [72, 94],
                  ].map(([cx, cy], idx) => {
                    const col = palette[idx % palette.length];
                    return (
                      <g
                        key={idx}
                        className={isAnimated ? 'ms-ambient-twinkle' : ''}
                        style={
                          isAnimated
                            ? {
                                animationDelay: `${((idx * 0.35) % 2.4) / safeSpeed}s`,
                                animationDuration: `${(2.8 / safeSpeed).toFixed(2)}s`,
                              }
                            : undefined
                        }
                      >
                        {isAtmosphere && <circle cx={cx} cy={cy} r="5.5" fill={col} fillOpacity="0.25" />}
                        <circle cx={cx} cy={cy} r={isAtmosphere ? 2.2 : 2.6} fill={col} />
                      </g>
                    );
                  })}
                </svg>
              </div>
              <div data-hero="spark" className="relative mb-0.5">
                <svg width={isAtmosphere ? 52 : 46} height={isAtmosphere ? 68 : 62} viewBox="0 0 56 76" fill="none">
                  <circle cx="28" cy="52" r="16" fill={isAtmosphere ? (themeMode === 'dark' ? '#e2e8f0' : '#f8fafc') : 'var(--bg-surface)'} fillOpacity="0.9" stroke={isAtmosphere ? 'none' : 'var(--accent)'} strokeWidth="1.2" />
                  <circle cx="28" cy="29" r="11" fill={isAtmosphere ? (themeMode === 'dark' ? '#f1f5f9' : '#ffffff') : 'var(--bg-surface)'} fillOpacity="0.94" stroke={isAtmosphere ? 'none' : 'var(--accent)'} strokeWidth="1.2" />
                  <path d="M19 38 Q28 42 37 38" stroke="var(--accent)" strokeWidth="4" strokeLinecap="round" />
                  <path d="M34 39 L37 50" stroke="var(--accent)" strokeWidth="3.5" strokeLinecap="round" />
                  <rect x="19" y="16" width="18" height="3" rx="1.5" fill={isAtmosphere ? '#1e293b' : 'var(--accent)'} />
                  <rect x="22" y="7" width="12" height="10" rx="2" fill={isAtmosphere ? '#0f172a' : 'var(--accent)'} fillOpacity={isAtmosphere ? 1 : 0.72} />
                  <g className={isAnimated ? 'ms-ambient-eyes' : ''} style={isAnimated ? { animationDuration: `${(3.6 / safeSpeed).toFixed(2)}s` } : undefined}>
                    <circle cx="24" cy="27" r={isAtmosphere ? 4.6 : 3.6} fill="#fbbf24" fillOpacity="0.32" />
                    <circle cx="32" cy="27" r={isAtmosphere ? 4.6 : 3.6} fill="#fbbf24" fillOpacity="0.32" />
                    <circle cx="24" cy="27" r="1.9" fill="#fef08a" />
                    <circle cx="32" cy="27" r="1.9" fill="#fef08a" />
                  </g>
                  <polygon points="28,29.5 34,31 28,32.5" fill="#fb923c" />
                </svg>
                {sparkRingKey > 0 && isAnimated && (
                  <span key={sparkRingKey} className="ms-ambient-spark absolute inset-0 rounded-full border border-amber-300/70 pointer-events-none" />
                )}
              </div>
            </div>
          )}
        </div>
      )}

    </div>
  );
};

export default memo(AmbientDecorLayer);
