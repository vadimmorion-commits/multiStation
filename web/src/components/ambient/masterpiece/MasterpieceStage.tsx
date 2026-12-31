// Сцены «Шедевр»: движок из макета (AmbientDecorLayer). Грузится, только когда выбран этот уровень;
// рисунки каждой темы лежат в scenes/ и тоже грузятся по одной. Отличия от макета описаны в
// docs/plans/design-port-log.md.
import React, { useEffect, useRef, useState } from 'react';
import { AmbientMotionMode, AmbientStyleMode, AmbientThemeId, ChristmasGarlandMode, Lang } from '../../../types';
import { isWeakDevice } from '../meta';
import { onDecorFrame, onSmoothFrame } from '../ticker';
import { CHRISTMAS_LED_COLORS } from '../christmasArt';
import {
  BROADLEAF_PATH,
  BROAD_VEIN_PATHS,
  MAPLE_LEAF_PATH,
  MAPLE_VEIN_PATHS,
  OAK_LEAF_PATH,
  OAK_VEIN_PATHS,
} from '../seasonalArt';
import { publishControls } from './store';
import { BUSY_TARGET } from './busy';
import './masterpiece.css';
import type { HalloweenMood } from './scenes/halloween';
import type { ChristmasMood } from './scenes/christmas';
import type { WinterMood } from './scenes/winter';
import type { AutumnMood } from './scenes/autumn';
import type { March8Mood } from './scenes/march8';
import type { SeaMood } from './scenes/sea';
import type { TechMood } from './scenes/tech';
import type { BotanicalMood } from './scenes/botanical';
import type { RuneMood } from './scenes/runes';
import type { SlavicMood } from './scenes/slavic';
import type { CelticMood } from './scenes/celtic';

/** Рисунки выбранной темы. Движок обращается только к именам своей темы (все ветки закрыты её признаком). */
export type MasterpieceScene = Record<string, unknown>;
type AllScenes = typeof import('./scenes/halloween') &
  typeof import('./scenes/christmas') &
  typeof import('./scenes/winter') &
  typeof import('./scenes/autumn') &
  typeof import('./scenes/march8') &
  typeof import('./scenes/sea') &
  typeof import('./scenes/tech') &
  typeof import('./scenes/botanical') &
  typeof import('./scenes/runes') &
  typeof import('./scenes/slavic') &
  typeof import('./scenes/celtic');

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
  kind: 'dot' | 'crystal' | 'firefly' | 'petal' | 'maple' | 'oak' | 'broadleaf' | 'ghost' | 'bat' | 'gull' | 'ember' | 'pollen' | 'bubble' | 'hex';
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
  isBubble?: boolean;
}

const LIGHT_PALETTES = [
  ['#f5c451', '#ffe8a3', '#f0a63a', '#ffd27d'], // warm gold
  ['#5ec7ff', '#a98bff', '#6ee7b7', '#f8fafc'], // aurora / cool
  ['#fb7185', '#fbbf24', '#34d399', '#60a5fa'], // festive triad
];

export interface MasterpieceStageProps {
  scene: MasterpieceScene;
  theme: AmbientThemeId;
  motion: AmbientMotionMode;
  opacity: number;
  speed: number;
  density: number;
  fps: 30 | 60;
  themeMode: 'light' | 'dark';
  lang: Lang;
  paused: boolean;
  raised: 'player' | 'chat' | null;
  hasSidebar: boolean;
  sidebarCollapsed: boolean;
  garlandMode: ChristmasGarlandMode;
  prefersReducedMotion: boolean;
}

export default function MasterpieceStage({
  scene,
  theme,
  motion,
  opacity,
  speed,
  density,
  fps,
  themeMode,
  lang,
  paused,
  raised,
  hasSidebar,
  sidebarCollapsed,
  garlandMode: activeGarlandMode,
  prefersReducedMotion,
}: MasterpieceStageProps) {
  const styleMode = 'masterpiece' as 'masterpiece' | 'off' | 'atmosphere' | 'engraving' | 'ornament';
  const {
    HALLOWEEN_MOODS,
    HALLOWEEN_MOOD_ORDER,
    HalloweenMasterpieceBackdrop,
    HalloweenInteractiveMargins,
    HalloweenMasterpieceDiorama,
    CHRISTMAS_MOODS,
    CHRISTMAS_MOOD_ORDER,
    ChristmasMasterpieceBackdrop,
    ChristmasInteractiveMargins,
    ChristmasMasterpieceDiorama,
    WINTER_MOODS,
    WINTER_MOOD_ORDER,
    WinterMasterpieceBackdrop,
    WinterInteractiveMargins,
    WinterMasterpieceDiorama,
    AUTUMN_MOODS,
    AUTUMN_MOOD_ORDER,
    AutumnMasterpieceBackdrop,
    AutumnInteractiveMargins,
    AutumnMasterpieceDiorama,
    MARCH8_MOODS,
    MARCH8_MOOD_ORDER,
    March8MasterpieceBackdrop,
    March8InteractiveMargins,
    March8MasterpieceDiorama,
    SEA_MOODS,
    SEA_MOOD_ORDER,
    SeaMasterpieceBackdrop,
    SeaInteractiveMargins,
    SeaMasterpieceDiorama,
    TECH_MOODS,
    TECH_MOOD_ORDER,
    TechMasterpieceBackdrop,
    TechInteractiveMargins,
    TechMasterpieceDiorama,
    BOTANICAL_MOODS,
    BOTANICAL_MOOD_ORDER,
    BotanicalMasterpieceBackdrop,
    BotanicalInteractiveMargins,
    BotanicalMasterpieceDiorama,
    RUNE_MOODS,
    RUNE_MOOD_ORDER,
    ELDER_FUTHARK,
    RunesMasterpieceBackdrop,
    RunesInteractiveMargins,
    RunesMasterpieceDiorama,
    SLAVIC_MOODS,
    SLAVIC_MOOD_ORDER,
    SlavicMasterpieceBackdrop,
    SlavicInteractiveMargins,
    SlavicMasterpieceDiorama,
    CELTIC_MOODS,
    CELTIC_MOOD_ORDER,
    CelticMasterpieceBackdrop,
    CelticInteractiveMargins,
    CelticMasterpieceDiorama,
  } = scene as unknown as AllScenes;
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const bgCanvasRef = useRef<HTMLCanvasElement | null>(null);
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
  const [lightPaletteIdx] = useState(0);
  const [, setSparkRingKey] = useState(0);
  const [hwMood, setHwMood] = useState<HalloweenMood>('amber');
  const [hwBellKey, setHwBellKey] = useState(0);
  const [hwParallax, setHwParallax] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const hwMoodRef = useRef<HalloweenMood>(hwMood);
  hwMoodRef.current = hwMood;
  const [xmMood, setXmMood] = useState<ChristmasMood>('hearth');
  const [xmChimeKey, setXmChimeKey] = useState(0);
  const xmMoodRef = useRef<ChristmasMood>(xmMood);
  xmMoodRef.current = xmMood;
  const sleighRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    vx: number;
    phase: number;
    cooldown: number;
  }>({ active: false, x: -200, y: 120, vx: 2.6, phase: 0, cooldown: 260 });
  const [wtMood, setWtMood] = useState<WinterMood>('glacial');
  const [wtRippleKey, setWtRippleKey] = useState(0);
  const wtMoodRef = useRef<WinterMood>(wtMood);
  wtMoodRef.current = wtMood;
  const owlRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    vx: number;
    phase: number;
    cooldown: number;
  }>({ active: false, x: -120, y: 180, vx: 2.1, phase: 0, cooldown: 220 });
  const [auMood, setAuMood] = useState<AutumnMood>('amber');
  const [auRippleKey, setAuRippleKey] = useState(0);
  const auMoodRef = useRef<AutumnMood>(auMood);
  auMoodRef.current = auMood;
  const auGustRef = useRef(0); // 0..1 interactive swirling leaf gust strength
  const flockRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    vx: number;
    phase: number;
    cooldown: number;
  }>({ active: false, x: -140, y: 170, vx: 2.15, phase: 0, cooldown: 240 });
  const [m8Mood, setM8Mood] = useState<March8Mood>('sakura');
  const [m8RippleKey, setM8RippleKey] = useState(0);
  const m8MoodRef = useRef<March8Mood>(m8Mood);
  m8MoodRef.current = m8Mood;
  const m8GustRef = useRef(0); // 0..1 interactive petal shower breeze strength
  const swallowRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    vx: number;
    phase: number;
    cooldown: number;
  }>({ active: false, x: -130, y: 165, vx: 2.4, phase: 0, cooldown: 220 });
  const [seaMood, setSeaMood] = useState<SeaMood>('azure');
  const [seaRippleKey, setSeaRippleKey] = useState(0);
  const seaMoodRef = useRef<SeaMood>(seaMood);
  seaMoodRef.current = seaMood;
  const seaSurgeRef = useRef(0); // 0..1 interactive ocean breeze & wave surge strength
  const dolphinRef = useRef<{
    active: boolean;
    progress: number; // 0..1.35 across full pod leap arc
    startX: number;
    spanX: number;
    baseY: number;
    arcH: number;
    cooldown: number;
    splashedIn: boolean;
    splashedOut: boolean;
    splashedIn2: boolean;
    splashedOut2: boolean;
  }>({
    active: false,
    progress: 0,
    startX: 520,
    spanX: 280,
    baseY: 826,
    arcH: 132,
    cooldown: 160,
    splashedIn: false,
    splashedOut: false,
    splashedIn2: false,
    splashedOut2: false,
  });
  const shipRef = useRef<{
    x: number;
    y: number;
    gust: number; // 0..1 extra wind gust boost on the sailboat
    initialized: boolean;
    sprayTimer: number;
    scale: number;
  }>({ x: 460, y: 820, gust: 0, initialized: false, sprayTimer: 0, scale: 0.94 });
  const [techMood, setTechMood] = useState<TechMood>('cyber');
  const [techPingKey, setTechPingKey] = useState(0);
  const techMoodRef = useRef<TechMood>(techMood);
  techMoodRef.current = techMood;
  const techSurgeRef = useRef(0); // 0..1 interactive energy surge accelerating PCB pulses, mesh & ribbons
  const techPulseRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    radius: number;
    maxRadius: number;
    alpha: number;
  }>({ active: false, x: 960, y: 620, radius: 0, maxRadius: 1200, alpha: 0 });
  const techSatRef = useRef<{
    active: boolean;
    progress: number;
    startX: number;
    startY: number;
    endX: number;
    endY: number;
    cooldown: number;
  }>({
    active: false,
    progress: 0,
    startX: -140,
    startY: 220,
    endX: 1520,
    endY: 82,
    cooldown: 110,
  });
  const [botMood, setBotMood] = useState<BotanicalMood>('fern');
  const [botRippleKey, setBotRippleKey] = useState(0);
  const botMoodRef = useRef<BotanicalMood>(botMood);
  botMoodRef.current = botMood;
  const botSurgeRef = useRef(0); // 0..1 interactive mist & glow boost
  const botMistTimerRef = useRef(0); // 0..1 falling dew mist shower intensity
  const botDewDropsRef = useRef<{ x: number; y: number; len: number; vy: number; vx: number; a: number }[]>([]);
  const hummingbirdRef = useRef<{
    active: boolean;
    progress: number;
    startX: number;
    startY: number;
    hoverX: number;
    hoverY: number;
    endX: number;
    endY: number;
    cooldown: number;
    wingPhase: number;
    fromRight: boolean;
  }>({
    active: false,
    progress: 0,
    startX: -80,
    startY: 220,
    hoverX: 780,
    hoverY: 240,
    endX: 1480,
    endY: 120,
    cooldown: 140,
    wingPhase: 0,
    fromRight: false,
  });
  const [runeMood, setRuneMood] = useState<RuneMood>('amber');
  const [runeRippleKey, setRuneRippleKey] = useState(0);
  const runeMoodRef = useRef<RuneMood>(runeMood);
  runeMoodRef.current = runeMood;
  const runeSurgeRef = useRef(0); // 0..1 cast illumination boost
  const runePulseRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    radius: number;
    maxRadius: number;
    alpha: number;
  }>({ active: false, x: 960, y: 620, radius: 0, maxRadius: 900, alpha: 0 });
  const ravensRef = useRef<{
    active: boolean;
    progress: number;
    startX: number;
    startY: number;
    endX: number;
    endY: number;
    cooldown: number;
    wingPhase: number;
    fromRight: boolean;
  }>({
    active: false,
    progress: 0,
    startX: -120,
    startY: 210,
    endX: 1520,
    endY: 110,
    cooldown: 140,
    wingPhase: 0,
    fromRight: false,
  });
  const [slavicMood, setSlavicMood] = useState<SlavicMood>('crimson');
  const [slavicRippleKey, setSlavicRippleKey] = useState(0);
  const slavicMoodRef = useRef<SlavicMood>(slavicMood);
  slavicMoodRef.current = slavicMood;
  const slavicSurgeRef = useRef(0);
  const slavicPulseRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    radius: number;
    maxRadius: number;
    alpha: number;
  }>({ active: false, x: 960, y: 620, radius: 0, maxRadius: 900, alpha: 0 });
  const slavicWreathsRef = useRef<{
    x: number;
    vx: number;
    bobPhase: number;
    scale: number;
  }[]>([
    { x: 180, vx: 0.42, bobPhase: 0.4, scale: 0.92 },
    { x: 640, vx: 0.36, bobPhase: 2.3, scale: 0.78 },
  ]);
  const firebirdRef = useRef<{
    active: boolean;
    progress: number;
    startX: number;
    startY: number;
    endX: number;
    endY: number;
    cooldown: number;
    wingPhase: number;
    fromRight: boolean;
  }>({
    active: false,
    progress: 0,
    startX: -140,
    startY: 220,
    endX: 1560,
    endY: 110,
    cooldown: 160,
    wingPhase: 0,
    fromRight: false,
  });
  const safeSpeed = Math.max(0.2, Math.min(2.5, speed || 1));
  const safeDensity = Math.max(0, Math.min(2.5, Number.isFinite(density) ? density : 1));
  const isOff = styleMode === 'off';
  const isMasterpiece = styleMode === 'masterpiece';
  const isHalloweenMasterpiece = isMasterpiece && theme === 'halloween';
  const isChristmasMasterpiece = isMasterpiece && theme === 'christmas';
  const isWinterMasterpiece = isMasterpiece && theme === 'winter';
  const isAutumnMasterpiece = isMasterpiece && theme === 'autumn';
  const isMarch8Masterpiece = isMasterpiece && theme === 'march8';
  const isSeaMasterpiece = isMasterpiece && theme === 'sea';
  const isTechMasterpiece = isMasterpiece && theme === 'tech';
  const isBotanicalMasterpiece = isMasterpiece && theme === 'botanical';
  const isRunesMasterpiece = isMasterpiece && theme === 'runes';
  const [celticMood, setCelticMood] = useState<CelticMood>('emerald');
  const [celticRippleKey, setCelticRippleKey] = useState(0);
  const celticMoodRef = useRef<CelticMood>(celticMood);
  celticMoodRef.current = celticMood;
  const celticSurgeRef = useRef(0);
  const celticPulseRef = useRef<{
    active: boolean;
    x: number;
    y: number;
    radius: number;
    maxRadius: number;
    alpha: number;
  }>({ active: false, x: 960, y: 620, radius: 0, maxRadius: 900, alpha: 0 });
  const celticWispsRef = useRef<{
    x: number;
    vx: number;
    bobPhase: number;
    yOff: number;
    scale: number;
  }[]>([
    { x: 320, vx: 0.34, bobPhase: 0.5, yOff: 92, scale: 0.96 },
    { x: 640, vx: 0.28, bobPhase: 2.1, yOff: 124, scale: 0.80 },
    { x: 910, vx: 0.38, bobPhase: 4.0, yOff: 78, scale: 0.88 },
  ]);
  const celticOwlRef = useRef<{
    active: boolean;
    progress: number;
    startX: number;
    startY: number;
    endX: number;
    endY: number;
    cooldown: number;
    wingPhase: number;
    fromRight: boolean;
  }>({
    active: false,
    progress: 0,
    startX: -140,
    startY: 185,
    endX: 1580,
    endY: 120,
    cooldown: 180,
    wingPhase: 0,
    fromRight: false,
  });

  const isSlavicMasterpiece = isMasterpiece && theme === 'slavic';
  const isCelticMasterpiece = isMasterpiece && theme === 'celtic';
  const hasTier4Scene =
    isHalloweenMasterpiece ||
    isChristmasMasterpiece ||
    isWinterMasterpiece ||
    isAutumnMasterpiece ||
    isMarch8Masterpiece ||
    isSeaMasterpiece ||
    isTechMasterpiece ||
    isBotanicalMasterpiece ||
    isRunesMasterpiece ||
    isSlavicMasterpiece ||
    isCelticMasterpiece;
  // For themes without a custom Tier 4 scene yet, render their richest Tier 3 ('atmosphere') visuals seamlessly.
  const effectiveStyleMode: Exclude<AmbientStyleMode, 'off' | 'masterpiece'> =
    isOff ? 'ornament' : isMasterpiece ? 'atmosphere' : styleMode;
  const activeStyle = effectiveStyleMode as Exclude<AmbientStyleMode, 'off'>;
  const isStaticMode = motion === 'static';
  const effectiveStatic = isStaticMode || paused || prefersReducedMotion;
  const isAnimated = !effectiveStatic;
  const isInteractive = motion === 'interactive' && !paused && !prefersReducedMotion;
  const isAtmosphere = styleMode === 'atmosphere' || (isMasterpiece && !hasTier4Scene);
  const hasFloatingObjects =
    theme === 'winter' ||
    theme === 'christmas' ||
    theme === 'botanical' ||
    theme === 'march8' ||
    theme === 'autumn' ||
    theme === 'halloween' ||
    (theme === 'sea' && (isAtmosphere || isSeaMasterpiece)) ||
    isTechMasterpiece ||
    isRunesMasterpiece ||
    isSlavicMasterpiece ||
    isCelticMasterpiece;
  const usesCanvasParticles = hasFloatingObjects || theme === 'sea';
  const opacityScale = Math.max(0.05, Math.min(1, (opacity ?? 55) / 100));
  const palette = theme === 'christmas' ? CHRISTMAS_LED_COLORS : LIGHT_PALETTES[lightPaletteIdx % LIGHT_PALETTES.length];

  const launchWitch = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    witchRef.current = {
      active: true,
      x: -110,
      y: Math.max(88, h * (0.14 + Math.random() * 0.24)),
      vx: isHalloweenMasterpiece ? 3.2 + Math.random() * 0.8 : 3.1 + Math.random() * 0.9,
      phase: 0,
      cooldown: 600,
    };
  };

  const triggerColorBurstAt = (cx: number, cy: number, color: string, count = 20, bubble = false) => {
    setSparkRingKey((k) => k + 1);
    if (!isAnimated || !usesCanvasParticles) return;
    const newSparks: SparkParticle[] = Array.from({ length: count }, (_, i) => {
      if (bubble) {
        return {
          x: cx + (Math.random() - 0.5) * 28,
          y: cy - Math.random() * 8,
          vx: (Math.random() - 0.5) * 0.85,
          vy: -(0.9 + Math.random() * 1.45),
          life: 0,
          maxLife: 78 + Math.random() * 44,
          r: 2.6 + Math.random() * 4.4,
          color: theme !== 'halloween' ? color : HALLOWEEN_MOODS[hwMoodRef.current][i % 2 === 0 ? 'potionA' : 'potionB'],
          isBubble: true,
        };
      }
      const ang = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.45;
      const spd = 1.1 + Math.random() * 2.8;
      return {
        x: cx,
        y: cy,
        vx: Math.cos(ang) * spd,
        vy: Math.sin(ang) * spd - 0.8,
        life: 0,
        maxLife: 38 + Math.random() * 24,
        r: 1.5 + Math.random() * 2.7,
        color,
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-70), ...newSparks];
  };

  const triggerElementBurst = (e: React.MouseEvent<HTMLElement>, color: string, bubble = false) => {
    const rect = e.currentTarget.getBoundingClientRect();
    triggerColorBurstAt(rect.left + rect.width * 0.5, rect.top + rect.height * 0.4, color, bubble ? 16 : 22, bubble);
  };

  const cycleHwMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (HALLOWEEN_MOOD_ORDER.indexOf(hwMood) + 1) % HALLOWEEN_MOOD_ORDER.length;
    const nextMood = HALLOWEEN_MOOD_ORDER[nextIdx];
    setHwMood(nextMood);
    triggerElementBurst(e, HALLOWEEN_MOODS[nextMood].mid);
  };

  const ringHwBell = (e: React.MouseEvent<HTMLElement>) => {
    setHwBellKey((k) => k + 1);
    triggerElementBurst(e, HALLOWEEN_MOODS[hwMood].core);
    if (isAnimated) launchWitch();
  };

  const launchSleigh = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    const startX = hasSidebar ? (sidebarCollapsed ? 20 : 190) : -120;
    sleighRef.current = {
      active: true,
      x: startX,
      y: Math.max(96, h * (0.22 + Math.random() * 0.14)),
      vx: 2.75 + Math.random() * 0.55,
      phase: 0,
      cooldown: 680,
    };
  };

  const launchFireworks = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = CHRISTMAS_MOODS[xmMoodRef.current].fireworkColors;
    const bursts: SparkParticle[] = [];
    const centers = [
      { cx: w * (0.28 + Math.random() * 0.2), cy: h * (0.16 + Math.random() * 0.14) },
      { cx: w * (0.58 + Math.random() * 0.22), cy: h * (0.14 + Math.random() * 0.18) },
    ];
    centers.forEach(({ cx, cy }, bIdx) => {
      const count = 28;
      for (let i = 0; i < count; i += 1) {
        const ang = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.22;
        const spd = 1.4 + Math.random() * 2.9;
        bursts.push({
          x: cx,
          y: cy,
          vx: Math.cos(ang) * spd,
          vy: Math.sin(ang) * spd - 0.55,
          life: -bIdx * 10,
          maxLife: 48 + Math.random() * 26,
          r: 1.6 + Math.random() * 2.4,
          color: pal[(i + bIdx) % pal.length],
        });
      }
    });
    sparksRef.current = [...sparksRef.current.slice(-60), ...bursts];
  };

  const cycleXmMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (CHRISTMAS_MOOD_ORDER.indexOf(xmMood) + 1) % CHRISTMAS_MOOD_ORDER.length;
    const nextMood = CHRISTMAS_MOOD_ORDER[nextIdx];
    setXmMood(nextMood);
    triggerElementBurst(e, CHRISTMAS_MOODS[nextMood].mid);
  };

  const ringXmChime = (e: React.MouseEvent<HTMLElement>) => {
    setXmChimeKey((k) => k + 1);
    triggerElementBurst(e, CHRISTMAS_MOODS[xmMood].core);
    if (isAnimated) launchSleigh();
  };

  const launchOwl = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    const startX = hasSidebar ? (sidebarCollapsed ? 24 : 196) : -90;
    owlRef.current = {
      active: true,
      x: startX,
      y: Math.max(96, h * (0.22 + Math.random() * 0.14)),
      vx: 2.3 + Math.random() * 0.5,
      phase: 0,
      cooldown: 620,
    };
  };

  const launchFrostFlurry = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = WINTER_MOODS[wtMoodRef.current].flurryColors;
    const flakes: SparkParticle[] = Array.from({ length: 42 }, (_, i) => {
      const ang = (Math.PI * 2 * i) / 42 + (Math.random() - 0.5) * 0.35;
      const spd = 1.0 + Math.random() * 2.4;
      const cx = i < 22 ? w * (0.32 + Math.random() * 0.18) : w * (0.6 + Math.random() * 0.22);
      const cy = h * (0.28 + Math.random() * 0.18);
      return {
        x: cx,
        y: cy,
        vx: Math.cos(ang) * spd + 0.55,
        vy: Math.sin(ang) * spd - 0.35,
        life: i < 22 ? 0 : -12,
        maxLife: 56 + Math.random() * 28,
        r: 1.5 + Math.random() * 2.6,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-55), ...flakes];
  };

  const cycleWtMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (WINTER_MOOD_ORDER.indexOf(wtMood) + 1) % WINTER_MOOD_ORDER.length;
    const nextMood = WINTER_MOOD_ORDER[nextIdx];
    setWtMood(nextMood);
    triggerElementBurst(e, WINTER_MOODS[nextMood].mid);
  };

  const summonOwlWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setWtRippleKey((k) => k + 1);
    triggerElementBurst(e, WINTER_MOODS[wtMood].core);
    if (isAnimated) launchOwl();
  };

  const launchBirdFlock = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    const startX = hasSidebar ? (sidebarCollapsed ? 18 : 188) : -120;
    flockRef.current = {
      active: true,
      x: startX,
      y: Math.max(92, h * (0.20 + Math.random() * 0.14)),
      vx: 2.15 + Math.random() * 0.45,
      phase: 0,
      cooldown: 640,
    };
  };

  const launchLeafGust = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    auGustRef.current = 1;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = AUTUMN_MOODS[auMoodRef.current].gustColors;
    const swirls: SparkParticle[] = Array.from({ length: 38 }, (_, i) => {
      const band = i < 20 ? 0 : 1;
      return {
        x: w * (band === 0 ? 0.18 + Math.random() * 0.25 : 0.48 + Math.random() * 0.28),
        y: h * (0.24 + Math.random() * 0.44),
        vx: 1.9 + Math.random() * 2.2,
        vy: -0.9 + (Math.random() - 0.5) * 1.4,
        life: band === 0 ? 0 : -10,
        maxLife: 54 + Math.random() * 26,
        r: 1.5 + Math.random() * 2.5,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-55), ...swirls];
  };

  const cycleAuMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (AUTUMN_MOOD_ORDER.indexOf(auMood) + 1) % AUTUMN_MOOD_ORDER.length;
    const nextMood = AUTUMN_MOOD_ORDER[nextIdx];
    setAuMood(nextMood);
    triggerElementBurst(e, AUTUMN_MOODS[nextMood].mid);
  };

  const summonFlockWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setAuRippleKey((k) => k + 1);
    triggerElementBurst(e, AUTUMN_MOODS[auMood].core);
    if (isAnimated) launchBirdFlock();
  };

  const launchSwallows = () => {
    const h = typeof window !== 'undefined' ? window.innerHeight : 720;
    const startX = hasSidebar ? (sidebarCollapsed ? 18 : 188) : -120;
    swallowRef.current = {
      active: true,
      x: startX,
      y: Math.max(88, h * (0.18 + Math.random() * 0.14)),
      vx: 2.45 + Math.random() * 0.45,
      phase: 0,
      cooldown: 620,
    };
  };

  const launchPetalShower = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    m8GustRef.current = 1;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = MARCH8_MOODS[m8MoodRef.current].showerColors;
    const swirls: SparkParticle[] = Array.from({ length: 44 }, (_, i) => {
      const band = i < 24 ? 0 : 1;
      return {
        x: w * (band === 0 ? 0.12 + Math.random() * 0.34 : 0.46 + Math.random() * 0.36),
        y: h * (0.18 + Math.random() * 0.50),
        vx: 1.55 + Math.random() * 2.1,
        vy: -0.65 + (Math.random() - 0.5) * 1.45,
        life: band === 0 ? 0 : -11,
        maxLife: 58 + Math.random() * 28,
        r: 1.6 + Math.random() * 2.8,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-55), ...swirls];
  };

  const cycleM8Mood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (MARCH8_MOOD_ORDER.indexOf(m8Mood) + 1) % MARCH8_MOOD_ORDER.length;
    const nextMood = MARCH8_MOOD_ORDER[nextIdx];
    setM8Mood(nextMood);
    triggerElementBurst(e, MARCH8_MOODS[nextMood].mid);
  };

  const summonSwallowsWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setM8RippleKey((k) => k + 1);
    triggerElementBurst(e, MARCH8_MOODS[m8Mood].core);
    if (isAnimated) launchSwallows();
  };

  const computeDolphinLeapBounds = (w: number, h: number, randomize = false) => {
    const isMobile = w < 640;
    const isTablet = w >= 640 && w < 1024;
    if (isMobile) {
      // Keep clear of the compact bottom-right lighthouse/shell/star diorama (~162px from right edge)
      const safeLeft = 18;
      const safeRight = Math.max(138, w - 162);
      const bayW = Math.max(105, safeRight - safeLeft);
      const spanX = Math.min(142, Math.max(102, bayW * 0.84));
      const maxStart = Math.max(safeLeft, safeRight - spanX);
      const startX = randomize ? safeLeft + Math.random() * (maxStart - safeLeft) : safeLeft + (maxStart - safeLeft) * 0.35;
      return {
        startX,
        spanX,
        baseY: h - 84,
        arcH: Math.min(92, Math.max(66, h * 0.12)),
      };
    }
    if (isTablet) {
      const safeLeft = 56;
      const safeRight = Math.max(safeLeft + 180, w - 330);
      const bayW = Math.max(160, safeRight - safeLeft);
      const spanX = Math.min(220, Math.max(145, bayW * 0.65));
      const maxStart = Math.max(safeLeft, safeRight - spanX);
      const startX = randomize ? safeLeft + Math.random() * (maxStart - safeLeft) : safeLeft + (maxStart - safeLeft) * 0.4;
      return {
        startX,
        spanX,
        baseY: h - 72,
        arcH: Math.min(116, Math.max(82, h * 0.14)),
      };
    }
    // Desktop: leap strictly inside the open water bay away from sidebar and bottom-right diorama props
    const leftMargin = hasSidebar ? (sidebarCollapsed ? 96 : 268) : 32;
    const rightSafe = 355; // clears message bottle + lighthouse + pearl shell + star + generous safety cushion
    const avail = Math.max(260, w - leftMargin - rightSafe);
    const safeLeft = leftMargin + Math.max(54, avail * 0.10);
    const safeRight = w - rightSafe;
    const bayW = Math.max(180, safeRight - safeLeft);
    const spanX = Math.min(290, Math.max(170, bayW * 0.50));
    const maxStart = Math.max(safeLeft, safeRight - spanX);
    const startX = randomize ? safeLeft + Math.random() * (maxStart - safeLeft) : safeLeft + (maxStart - safeLeft) * 0.42;
    return {
      startX,
      spanX,
      baseY: h - 74,
      arcH: Math.min(134, Math.max(88, h * 0.155)),
    };
  };

  const gustSailboat = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const s = shipRef.current;
    s.gust = 1;
    seaSurgeRef.current = Math.max(seaSurgeRef.current, 0.78);
    if (!s.initialized || s.x > w + 40 || s.x < -40) {
      const leftMargin = w >= 1024 && hasSidebar ? (sidebarCollapsed ? 68 : 248) : 0;
      s.x = leftMargin - 48;
      s.initialized = true;
    }
    const pal = SEA_MOODS[seaMoodRef.current].sprayColors;
    const spray: SparkParticle[] = Array.from({ length: 14 }, (_, i) => ({
      x: s.x + 28 * s.scale + (Math.random() - 0.5) * 14,
      y: s.y - 6,
      vx: 1.0 + Math.random() * 1.8,
      vy: -(1.2 + Math.random() * 1.6),
      life: 0,
      maxLife: 32 + Math.random() * 18,
      r: 1.8 + Math.random() * 2.4,
      color: pal[i % pal.length],
      isBubble: true,
    }));
    sparksRef.current = [...sparksRef.current.slice(-65), ...spray];
  };

  const launchDolphins = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const b = computeDolphinLeapBounds(w, h, true);
    dolphinRef.current = {
      active: true,
      progress: 0,
      startX: b.startX,
      spanX: b.spanX,
      baseY: b.baseY,
      arcH: b.arcH,
      cooldown: 560,
      splashedIn: false,
      splashedOut: false,
      splashedIn2: false,
      splashedOut2: false,
    };
  };

  const launchSeaBreeze = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    seaSurgeRef.current = 1;
    shipRef.current.gust = Math.max(shipRef.current.gust, 0.92);
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = SEA_MOODS[seaMoodRef.current].sprayColors;
    const bubbles: SparkParticle[] = Array.from({ length: 38 }, (_, i) => ({
      x: w * (0.14 + Math.random() * 0.74),
      y: h * (0.58 + Math.random() * 0.34),
      vx: 0.75 + Math.random() * 1.4,
      vy: -(1.25 + Math.random() * 1.75),
      life: i < 20 ? 0 : -10,
      maxLife: 56 + Math.random() * 28,
      r: 2.2 + Math.random() * 3.8,
      color: pal[i % pal.length],
      isBubble: true,
    }));
    sparksRef.current = [...sparksRef.current.slice(-55), ...bubbles];
  };

  // Allow clicking directly on the sailing ship over the waves to puff its sails with a wind gust
  useEffect(() => {
    if (!isSeaMasterpiece || isOff || !isAnimated) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && target.closest(BUSY_TARGET)) return;
      const s = shipRef.current;
      if (!s.initialized) return;
      const dx = Math.abs(e.clientX - s.x);
      const dy = s.y - e.clientY;
      if (dx <= 52 * s.scale && dy >= -18 && dy <= 76 * s.scale) {
        gustSailboat();
      }
    };
    window.addEventListener('pointerdown', onPointerDown, { passive: true });
    return () => window.removeEventListener('pointerdown', onPointerDown);
  }, [isSeaMasterpiece, isOff, isAnimated, hasSidebar, sidebarCollapsed]);

  const cycleSeaMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (SEA_MOOD_ORDER.indexOf(seaMood) + 1) % SEA_MOOD_ORDER.length;
    const nextMood = SEA_MOOD_ORDER[nextIdx];
    setSeaMood(nextMood);
    triggerElementBurst(e, SEA_MOODS[nextMood].mid, true);
  };

  const summonDolphinsWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setSeaRippleKey((k) => k + 1);
    triggerElementBurst(e, SEA_MOODS[seaMood].core, true);
    if (isAnimated) launchDolphins();
  };

  const getStarlinkDishAnchor = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const isMob = w < 640;
    return {
      x: w - (isMob ? 88 : 106),
      y: h - (isMob ? 132 : 148),
    };
  };

  const launchTechPing = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const dish = getStarlinkDishAnchor();
    techPulseRef.current = {
      active: true,
      x: dish.x,
      y: dish.y,
      radius: 14,
      maxRadius: Math.hypot(w, h) * 0.92,
      alpha: 0.92,
    };
    techSurgeRef.current = Math.max(techSurgeRef.current, 0.55);
    setTechPingKey((k) => k + 1);
  };

  const launchStarlinkTrain = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    techSatRef.current = {
      active: true,
      progress: 0,
      startX: -220,
      startY: Math.max(150, h * 0.28),
      endX: w + 260,
      endY: Math.max(58, h * 0.085),
      cooldown: 620,
    };
    techSurgeRef.current = Math.max(techSurgeRef.current, 0.45);
  };

  const launchTechTraffic = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    techSurgeRef.current = 1;
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = TECH_MOODS[techMoodRef.current].sparkColors;
    const rackX = w - (w < 640 ? 96 : 205);
    const rackY = h - (w < 640 ? 115 : 155);
    const burst: SparkParticle[] = Array.from({ length: 20 }, (_, i) => ({
      x: rackX + (Math.random() - 0.5) * 42,
      y: rackY - Math.random() * 24,
      vx: (Math.random() - 0.5) * 1.1,
      vy: -(0.8 + Math.random() * 1.4),
      life: 0,
      maxLife: 36 + Math.random() * 18,
      r: 1.4 + Math.random() * 1.6,
      color: pal[i % pal.length],
    }));
    sparksRef.current = [...sparksRef.current.slice(-45), ...burst];
  };

  const cycleTechMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (TECH_MOOD_ORDER.indexOf(techMood) + 1) % TECH_MOOD_ORDER.length;
    const nextMood = TECH_MOOD_ORDER[nextIdx];
    setTechMood(nextMood);
    triggerElementBurst(e, TECH_MOODS[nextMood].mid);
    if (isAnimated) launchTechPing();
  };

  const summonSatellitesWithPing = (e: React.MouseEvent<HTMLElement>) => {
    setTechPingKey((k) => k + 1);
    triggerElementBurst(e, TECH_MOODS[techMood].core);
    if (isAnimated) launchStarlinkTrain();
  };

  const launchBotanicalMist = () => {
    if (!isAnimated || !usesCanvasParticles) return;
    botMistTimerRef.current = 1;
    botSurgeRef.current = Math.max(botSurgeRef.current, 0.85);
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const dropCount = w < 640 ? 20 : 36;
    botDewDropsRef.current = Array.from({ length: dropCount }, () => ({
      x: Math.random() * (w + 80) - 40,
      y: -Math.random() * h * 0.45,
      len: 10 + Math.random() * 14,
      vy: 3.4 + Math.random() * 2.4,
      vx: -0.65 - Math.random() * 0.45,
      a: 0.42 + Math.random() * 0.42,
    }));
    const pal = BOTANICAL_MOODS[botMoodRef.current].sparkColors;
    const canX = w - (w < 640 ? 90 : 210);
    const canY = h - (w < 640 ? 112 : 148);
    const burst: SparkParticle[] = Array.from({ length: 18 }, (_, i) => ({
      x: canX + (Math.random() - 0.5) * 44,
      y: canY - Math.random() * 22,
      vx: (Math.random() - 0.5) * 1.4,
      vy: -(0.7 + Math.random() * 1.4),
      life: 0,
      maxLife: 40 + Math.random() * 22,
      r: 1.5 + Math.random() * 1.8,
      color: pal[i % pal.length],
      isBubble: true,
    }));
    sparksRef.current = [...sparksRef.current.slice(-45), ...burst];
  };

  const launchFireflyBloom = (e?: React.MouseEvent<HTMLElement>) => {
    botSurgeRef.current = Math.max(botSurgeRef.current, 0.92);
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const pal = BOTANICAL_MOODS[botMoodRef.current].sparkColors;
    const cx = e ? e.clientX : w - (w < 640 ? 64 : 88);
    const cy = e ? e.clientY : h - (w < 640 ? 116 : 148);
    const burst: SparkParticle[] = Array.from({ length: 26 }, (_, i) => {
      const ang = (Math.PI * 2 * i) / 26 + (Math.random() - 0.5) * 0.35;
      const spdMag = 0.8 + Math.random() * 2.2;
      return {
        x: cx + (Math.random() - 0.5) * 18,
        y: cy + (Math.random() - 0.5) * 14,
        vx: Math.cos(ang) * spdMag,
        vy: Math.sin(ang) * spdMag - 1.15,
        life: i > 16 ? -8 : 0,
        maxLife: 48 + Math.random() * 28,
        r: 1.6 + Math.random() * 2.4,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-50), ...burst];
  };

  const launchHummingbird = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const fromRight = Math.random() < 0.32;
    const hoverX = Math.max(120, Math.min(w - 110, w * (w < 640 ? 0.54 : 0.68 + Math.random() * 0.14)));
    const hoverY = Math.max(120, Math.min(h - 190, h * (0.24 + Math.random() * 0.18)));
    hummingbirdRef.current = {
      active: true,
      progress: 0,
      startX: fromRight ? w + 70 : -70,
      startY: hoverY + (Math.random() - 0.5) * 90,
      hoverX,
      hoverY,
      endX: fromRight ? -80 : w + 80,
      endY: Math.max(96, hoverY - 60 - Math.random() * 55),
      cooldown: 620,
      wingPhase: 0,
      fromRight,
    };
    botSurgeRef.current = Math.max(botSurgeRef.current, 0.55);
  };

  const cycleBotMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (BOTANICAL_MOOD_ORDER.indexOf(botMood) + 1) % BOTANICAL_MOOD_ORDER.length;
    const nextMood = BOTANICAL_MOOD_ORDER[nextIdx];
    setBotMood(nextMood);
    triggerElementBurst(e, BOTANICAL_MOODS[nextMood].mid);
    if (isAnimated) botSurgeRef.current = Math.max(botSurgeRef.current, 0.65);
  };

  const summonHummingbirdWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setBotRippleKey((k) => k + 1);
    triggerElementBurst(e, BOTANICAL_MOODS[botMood].accent);
    if (isAnimated) launchHummingbird();
  };

  const launchRuneCast = (e?: React.MouseEvent<HTMLElement>) => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const originX = e ? e.clientX : w - (w < 640 ? 96 : 148);
    const originY = e ? e.clientY : h - (w < 640 ? 118 : 158);
    runePulseRef.current = {
      active: true,
      x: originX,
      y: originY,
      radius: 18,
      maxRadius: Math.hypot(w, h) * 0.85,
      alpha: 0.92,
    };
    runeSurgeRef.current = 1;
    setRuneRippleKey((k) => k + 1);
    const pal = RUNE_MOODS[runeMoodRef.current].sparkColors;
    const burst: SparkParticle[] = Array.from({ length: 24 }, (_, i) => {
      const ang = (Math.PI * 2 * i) / 24 + (Math.random() - 0.5) * 0.28;
      const spdMag = 0.7 + Math.random() * 2.1;
      return {
        x: originX + (Math.random() - 0.5) * 20,
        y: originY + (Math.random() - 0.5) * 18,
        vx: Math.cos(ang) * spdMag,
        vy: Math.sin(ang) * spdMag - 0.9,
        life: i > 16 ? -8 : 0,
        maxLife: 48 + Math.random() * 26,
        r: 1.5 + Math.random() * 2.1,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-50), ...burst];
  };

  const launchBrazierBurst = (e?: React.MouseEvent<HTMLElement>) => {
    if (!isAnimated || !usesCanvasParticles) return;
    runeSurgeRef.current = Math.max(runeSurgeRef.current, 0.75);
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const bx = e ? e.clientX : w - (w < 640 ? 110 : 214);
    const by = e ? e.clientY : h - (w < 640 ? 120 : 162);
    const pal = RUNE_MOODS[runeMoodRef.current].sparkColors;
    const burst: SparkParticle[] = Array.from({ length: 22 }, (_, i) => ({
      x: bx + (Math.random() - 0.5) * 26,
      y: by - Math.random() * 14,
      vx: (Math.random() - 0.5) * 1.6,
      vy: -(1.2 + Math.random() * 2.2),
      life: i > 14 ? -6 : 0,
      maxLife: 42 + Math.random() * 28,
      r: 1.4 + Math.random() * 2.2,
      color: pal[i % pal.length],
    }));
    sparksRef.current = [...sparksRef.current.slice(-50), ...burst];
  };

  const launchRavens = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const fromRight = Math.random() < 0.35;
    const startY = Math.max(105, h * (0.20 + Math.random() * 0.16));
    ravensRef.current = {
      active: true,
      progress: 0,
      startX: fromRight ? w + 120 : -120,
      startY,
      endX: fromRight ? -130 : w + 130,
      endY: Math.max(82, startY - 40 - Math.random() * 48),
      cooldown: 620,
      wingPhase: 0,
      fromRight,
    };
    runeSurgeRef.current = Math.max(runeSurgeRef.current, 0.45);
  };

  const cycleRuneMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (RUNE_MOOD_ORDER.indexOf(runeMood) + 1) % RUNE_MOOD_ORDER.length;
    const nextMood = RUNE_MOOD_ORDER[nextIdx];
    setRuneMood(nextMood);
    triggerElementBurst(e, RUNE_MOODS[nextMood].mid);
    if (isAnimated) launchRuneCast(e);
  };

  const summonRavensWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setRuneRippleKey((k) => k + 1);
    triggerElementBurst(e, RUNE_MOODS[runeMood].accent);
    if (isAnimated) launchRavens();
  };

  const launchSlavicSparks = (e?: React.MouseEvent<HTMLElement>) => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const originX = e ? e.clientX : w - (w < 640 ? 96 : 168);
    const originY = e ? e.clientY : h - (w < 640 ? 118 : 158);
    slavicPulseRef.current = {
      active: true,
      x: originX,
      y: originY,
      radius: 18,
      maxRadius: Math.hypot(w, h) * 0.85,
      alpha: 0.92,
    };
    slavicSurgeRef.current = 1;
    setSlavicRippleKey((k) => k + 1);
    const pal = SLAVIC_MOODS[slavicMoodRef.current].sparkColors;
    const burst: SparkParticle[] = Array.from({ length: 24 }, (_, i) => {
      const ang = (Math.PI * 2 * i) / 24 + (Math.random() - 0.5) * 0.3;
      const spdMag = 0.7 + Math.random() * 2.1;
      return {
        x: originX + (Math.random() - 0.5) * 20,
        y: originY + (Math.random() - 0.5) * 16,
        vx: Math.cos(ang) * spdMag,
        vy: Math.sin(ang) * spdMag - 1.0,
        life: i > 16 ? -8 : 0,
        maxLife: 48 + Math.random() * 26,
        r: 1.5 + Math.random() * 2.1,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-50), ...burst];
  };

  const launchKupalaWreath = (e?: React.MouseEvent<HTMLElement>) => {
    slavicSurgeRef.current = Math.max(slavicSurgeRef.current, 0.72);
    setSlavicRippleKey((k) => k + 1);
    const next = [...slavicWreathsRef.current];
    if (next.length >= 4) next.shift();
    next.push({
      x: -24,
      vx: 0.52 + Math.random() * 0.28,
      bobPhase: Math.random() * Math.PI * 2,
      scale: 0.82 + Math.random() * 0.26,
    });
    slavicWreathsRef.current = next;
    if (e) triggerElementBurst(e, SLAVIC_MOODS[slavicMoodRef.current].accent);
  };

  const launchFirebird = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const fromRight = Math.random() < 0.32;
    const startY = Math.max(108, h * (0.20 + Math.random() * 0.16));
    firebirdRef.current = {
      active: true,
      progress: 0,
      startX: fromRight ? w + 140 : -140,
      startY,
      endX: fromRight ? -160 : w + 160,
      endY: Math.max(82, startY - 46 - Math.random() * 44),
      cooldown: 660,
      wingPhase: 0,
      fromRight,
    };
    slavicSurgeRef.current = Math.max(slavicSurgeRef.current, 0.58);
  };

  const cycleSlavicMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (SLAVIC_MOOD_ORDER.indexOf(slavicMood) + 1) % SLAVIC_MOOD_ORDER.length;
    const nextMood = SLAVIC_MOOD_ORDER[nextIdx];
    setSlavicMood(nextMood);
    triggerElementBurst(e, SLAVIC_MOODS[nextMood].accent);
    if (isAnimated) launchSlavicSparks(e);
  };

  const summonFirebirdWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setSlavicRippleKey((k) => k + 1);
    triggerElementBurst(e, SLAVIC_MOODS[slavicMood].accent);
    if (isAnimated) launchFirebird();
  };

  const launchCelticPollen = (e?: React.MouseEvent<HTMLElement>) => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const originX = e ? e.clientX : w - (w < 640 ? 96 : 168);
    const originY = e ? e.clientY : h - (w < 640 ? 118 : 158);
    celticPulseRef.current = {
      active: true,
      x: originX,
      y: originY,
      radius: 18,
      maxRadius: Math.hypot(w, h) * 0.85,
      alpha: 0.92,
    };
    celticSurgeRef.current = 1;
    setCelticRippleKey((k) => k + 1);
    const pal = CELTIC_MOODS[celticMoodRef.current].sparkColors;
    const burst: SparkParticle[] = Array.from({ length: 24 }, (_, i) => {
      const ang = (Math.PI * 2 * i) / 24 + (Math.random() - 0.5) * 0.3;
      const spdMag = 0.65 + Math.random() * 1.95;
      return {
        x: originX + (Math.random() - 0.5) * 20,
        y: originY + (Math.random() - 0.5) * 16,
        vx: Math.cos(ang) * spdMag,
        vy: Math.sin(ang) * spdMag - 0.9,
        life: i > 16 ? -8 : 0,
        maxLife: 48 + Math.random() * 26,
        r: 1.5 + Math.random() * 2.1,
        color: pal[i % pal.length],
      };
    });
    sparksRef.current = [...sparksRef.current.slice(-50), ...burst];
  };

  const launchCelticWisps = (e?: React.MouseEvent<HTMLElement>) => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const startX = hasSidebar && w >= 1024 ? (sidebarCollapsed ? 80 : 262) : 16;
    celticSurgeRef.current = Math.max(celticSurgeRef.current, 0.78);
    setCelticRippleKey((k) => k + 1);
    const next = [...celticWispsRef.current];
    if (next.length >= 6) next.shift();
    next.push({
      x: startX + Math.random() * 140,
      vx: 0.34 + Math.random() * 0.28,
      bobPhase: Math.random() * Math.PI * 2,
      yOff: 72 + Math.random() * 78,
      scale: 0.78 + Math.random() * 0.28,
    });
    celticWispsRef.current = next;
    if (e) triggerElementBurst(e, CELTIC_MOODS[celticMoodRef.current].knotDark);
  };

  const launchCelticOwl = () => {
    const w = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const h = typeof window !== 'undefined' ? window.innerHeight : 800;
    const fromRight = Math.random() < 0.38;
    const startY = Math.max(112, h * (0.19 + Math.random() * 0.16));
    celticOwlRef.current = {
      active: true,
      progress: 0,
      startX: fromRight ? w + 140 : -140,
      startY,
      endX: fromRight ? -160 : w + 160,
      endY: Math.max(84, startY - 36 - Math.random() * 34),
      cooldown: 690,
      wingPhase: 0,
      fromRight,
    };
    celticSurgeRef.current = Math.max(celticSurgeRef.current, 0.56);
  };

  const cycleCelticMood = (e: React.MouseEvent<HTMLElement>) => {
    const nextIdx = (CELTIC_MOOD_ORDER.indexOf(celticMood) + 1) % CELTIC_MOOD_ORDER.length;
    const nextMood = CELTIC_MOOD_ORDER[nextIdx];
    setCelticMood(nextMood);
    triggerElementBurst(e, CELTIC_MOODS[nextMood].accent);
    if (isAnimated) launchCelticPollen(e);
  };

  const summonCelticOwlWithRipple = (e: React.MouseEvent<HTMLElement>) => {
    setCelticRippleKey((k) => k + 1);
    triggerElementBurst(e, CELTIC_MOODS[celticMood].knotDark);
    if (isAnimated) launchCelticOwl();
  };

  // Track cursor softly for interactive particle repulsion & subtle Tier 4 parallax
  useEffect(() => {
    if (!isInteractive || isOff) return;
    let rafId = 0;
    let pendingX = 0;
    let pendingY = 0;
    const onMove = (e: PointerEvent) => {
      pointerRef.current = { x: e.clientX, y: e.clientY, active: true };
      if (hasTier4Scene) {
        pendingX = (e.clientX / Math.max(1, window.innerWidth) - 0.5) * 2;
        pendingY = (e.clientY / Math.max(1, window.innerHeight) - 0.5) * 2;
        if (!rafId) {
          rafId = window.requestAnimationFrame(() => {
            rafId = 0;
            setHwParallax({ x: pendingX, y: pendingY });
          });
        }
      }
    };
    const onLeave = () => {
      pointerRef.current.active = false;
      if (hasTier4Scene) setHwParallax({ x: 0, y: 0 });
    };
    window.addEventListener('pointermove', onMove, { passive: true });
    window.addEventListener('pointerleave', onLeave, { passive: true });
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerleave', onLeave);
    };
  }, [isInteractive, isOff, hasTier4Scene]);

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
    if (!canvas || isOff || effectiveStatic || !usesCanvasParticles || safeDensity <= 0) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const bgCanvas = hasTier4Scene ? bgCanvasRef.current : null;
    const bgCtx = bgCanvas ? bgCanvas.getContext('2d') : null;

    let width = window.innerWidth;
    let height = window.innerHeight;
    let lastTs = performance.now();
    let elapsedSim = 0;
    const getDpr = () =>
      Math.min(window.devicePixelRatio || 1, isWeakDevice ? 1 : 1.5);

    let currentDpr = getDpr();
    const resize = () => {
      currentDpr = getDpr();
      width = window.innerWidth;
      height = window.innerHeight;
      canvas.width = Math.max(1, Math.floor(width * currentDpr));
      canvas.height = Math.max(1, Math.floor(height * currentDpr));
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(currentDpr, 0, 0, currentDpr, 0, 0);
      if (bgCanvas && bgCtx) {
        bgCanvas.width = Math.max(1, width);
        bgCanvas.height = Math.max(1, height);
        bgCanvas.style.width = `${width}px`;
        bgCanvas.style.height = `${height}px`;
        bgCtx.setTransform(1, 0, 0, 1, 0, 0);
      }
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
    const isTech = isTechMasterpiece;

    const baseCount = isTech
      ? width < 640
        ? 16
        : 26
      : isSea
        ? isSeaMasterpiece
          ? width < 640
            ? 16
            : 28
          : isAtmosphere
            ? width < 640
              ? 4
              : 7
            : 0
      : isHalloween
        ? isHalloweenMasterpiece
          ? width < 640
            ? 14
            : 26
          : styleMode === 'engraving'
            ? 5
            : styleMode === 'ornament'
              ? 8
              : 12
        : isAutumn
          ? isAutumnMasterpiece
            ? width < 640
              ? 22
              : 42
            : styleMode === 'engraving'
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
            ? isMarch8Masterpiece
              ? width < 640
                ? 24
                : 44
              : styleMode === 'engraving'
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
              ? isBotanicalMasterpiece
                ? width < 640
                  ? 18
                  : 34
                : styleMode === 'engraving'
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
      safeDensity <= 0 || isRunesMasterpiece || isSlavicMasterpiece || isCelticMasterpiece
        ? 0
        : Math.max(
            isSea && !isAtmosphere && !isSeaMasterpiece ? 0 : 1,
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
      if (isTech) {
        kind = idx % 2 === 0 ? 'hex' : 'dot';
      } else if (isSea) {
        if (isSeaMasterpiece && idx >= Math.round(targetCount * 0.30)) {
          kind = 'bubble';
        } else {
          kind = 'gull';
        }
      }
      else if (isFireflies) {
        if (isBotanicalMasterpiece && idx >= Math.round(targetCount * 0.72)) {
          kind = 'pollen';
        } else {
          kind = 'firefly';
        }
      }
      else if (isMarch8) {
        if (isMarch8Masterpiece && idx >= Math.round(targetCount * 0.76)) {
          kind = 'pollen';
        } else {
          kind = 'petal';
        }
      }
      else if (isAutumn) {
        if (isAutumnMasterpiece && idx >= Math.round(targetCount * 0.72)) {
          kind = 'pollen';
        } else {
          const mod = idx % 3;
          kind = mod === 0 ? 'maple' : mod === 1 ? 'oak' : 'broadleaf';
        }
      } else if (isHalloween) {
        if (isHalloweenMasterpiece) {
          kind = idx < Math.max(4, Math.round(targetCount * 0.38)) ? 'ember' : idx % 2 === 0 ? 'ghost' : 'bat';
        } else {
          kind = idx % 2 === 0 ? 'ghost' : 'bat';
        }
      } else if (isWinterMasterpiece && Math.random() < 0.45) {
        kind = 'crystal';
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
              : kind === 'ember'
                ? 1.6 + Math.random() * 2.4
                : kind === 'pollen'
                  ? 1.3 + Math.random() * 1.9
                  : kind === 'bubble'
                    ? 2.4 + Math.random() * 3.6
                  : kind === 'hex'
                    ? 3.8 + Math.random() * 3.6
                  : isTech
                    ? 1.9 + Math.random() * 1.9
                  : kind === 'maple' || kind === 'oak' || kind === 'broadleaf'
                    ? 0.65 + Math.random() * 0.55
                  : kind === 'petal'
                    ? isMarch8Masterpiece
                      ? 4.6 + Math.random() * 4.2
                      : 3.8 + Math.random() * 3.4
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
              : kind === 'ember'
                ? 0.38 + Math.random() * 0.52
                : kind === 'pollen'
                  ? 0.22 + Math.random() * 0.36
                  : kind === 'bubble'
                    ? 0.34 + Math.random() * 0.42
                  : isTech
                    ? 0.28 + Math.random() * 0.34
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
                : isTech
                  ? (Math.random() - 0.5) * 0.72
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

    const drawCrystal = (x: number, y: number, r: number, rot: number, alpha: number, rgb = snowRgb) => {
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(rot);
      ctx.strokeStyle = `rgba(${rgb}, ${alpha})`;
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

    const hexToRgbTuple = (hex: string): string => {
      const h = hex.replace('#', '');
      const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
      const num = parseInt(full, 16);
      if (Number.isNaN(num)) return fireflyGlowRgb;
      return `${(num >> 16) & 255}, ${(num >> 8) & 255}, ${num & 255}`;
    };

    const drawFirefly = (x: number, y: number, r: number, alpha: number, coreRgb = fireflyCoreRgb, glowRgb = fireflyGlowRgb) => {
      const haloR = r * 5.2;
      const grad = ctx.createRadialGradient(x, y, 0, x, y, haloR);
      grad.addColorStop(0, `rgba(${coreRgb}, ${Math.min(1, alpha)})`);
      grad.addColorStop(0.28, `rgba(${glowRgb}, ${(alpha * 0.58).toFixed(3)})`);
      grad.addColorStop(1, `rgba(${glowRgb}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(x, y, haloR, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = `rgba(${coreRgb}, ${Math.min(1, alpha * 1.15)})`;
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

      // Soft depth shadow beneath foreground/midground leaves (warmer sunlit rim on Tier 4)
      if (p.layer === 2) {
        ctx.shadowColor = isAutumnMasterpiece
          ? themeMode === 'dark'
            ? 'rgba(251, 191, 36, 0.28)'
            : 'rgba(120, 53, 15, 0.22)'
          : themeMode === 'dark'
            ? 'rgba(0,0,0,0.34)'
            : 'rgba(69,26,3,0.18)';
        ctx.shadowBlur = isAutumnMasterpiece ? 6 : 4;
        ctx.shadowOffsetX = 1;
        ctx.shadowOffsetY = 2;
      }

      // Dynamic mood-synced leaf blade colors for Tier 4 Autumn
      let leafBase = p.color;
      let leafTip = p.color2 ?? p.color;
      let leafVein = p.veinColor ?? (themeMode === 'dark' ? '#fef3c7' : '#fde68a');
      if (isAutumnMasterpiece) {
        const swatches =
          themeMode === 'dark'
            ? AUTUMN_MOODS[auMoodRef.current].leafPalettesDark
            : AUTUMN_MOODS[auMoodRef.current].leafPalettesLight;
        const swatchIdx = Math.abs(Math.round(p.driftPhase * 10)) % swatches.length;
        leafBase = swatches[swatchIdx].base;
        leafTip = swatches[swatchIdx].tip;
        leafVein = swatches[swatchIdx].vein;
      }

      // Organic multi-tone leaf blade gradient (darker base -> sunlit outer edge)
      const grad = ctx.createLinearGradient(-4, 12, 5, -13);
      grad.addColorStop(0, leafBase);
      grad.addColorStop(0.62, leafTip);
      grad.addColorStop(1, themeMode === 'dark' ? '#fde68a' : leafTip);
      ctx.fillStyle = grad;
      ctx.fill(path);

      ctx.shadowColor = 'transparent';
      ctx.shadowBlur = 0;

      // Delicate edge outline so translucent leaves read naturally
      ctx.strokeStyle = themeMode === 'dark' ? 'rgba(254, 243, 199, 0.36)' : 'rgba(69, 26, 3, 0.4)';
      ctx.lineWidth = 0.42;
      ctx.stroke(path);

      // Authentic botanical branching venation (midrib slightly stronger)
      ctx.strokeStyle = leafVein;
      for (let v = 0; v < veins.length; v += 1) {
        ctx.globalAlpha = alpha * (v === 0 ? 0.66 : 0.44);
        ctx.lineWidth = v === 0 ? 0.52 : 0.34;
        ctx.stroke(veins[v]);
      }

      ctx.restore();
    };

    const drawBlossomPetal = (p: Particle, alpha: number, idx: number, time: number) => {
      if (isMarch8Masterpiece) {
        const palSet =
          themeMode === 'dark'
            ? MARCH8_MOODS[m8MoodRef.current].petalPalettesDark
            : MARCH8_MOODS[m8MoodRef.current].petalPalettesLight;
        const sw = palSet[idx % palSet.length];
        const tumble = Math.cos(time * (p.tumbleSpeed ?? 0.022) + (p.tumblePhase ?? p.driftPhase));
        const scaleX = 0.28 + Math.abs(tumble) * 0.72;
        const r = p.r;
        ctx.save();
        ctx.translate(p.x, p.y);
        ctx.rotate(p.rot);
        ctx.scale(scaleX, 1);
        ctx.globalAlpha = alpha;
        if (p.layer === 2) {
          ctx.shadowColor = sw.tip;
          ctx.shadowBlur = themeMode === 'dark' ? 7 : 4;
        }
        const grad = ctx.createLinearGradient(0, r, 0, -r);
        grad.addColorStop(0, sw.base);
        grad.addColorStop(0.62, sw.tip);
        grad.addColorStop(1, sw.edge);
        ctx.fillStyle = grad;
        // Delicate notched sakura petal silhouette
        ctx.beginPath();
        ctx.moveTo(0, r);
        ctx.bezierCurveTo(r * 0.92, r * 0.48, r * 0.85, -r * 0.78, r * 0.24, -r);
        ctx.lineTo(0, -r * 0.68);
        ctx.lineTo(-r * 0.24, -r);
        ctx.bezierCurveTo(-r * 0.85, -r * 0.78, -r * 0.92, r * 0.48, 0, r);
        ctx.closePath();
        ctx.fill();
        ctx.restore();
        return;
      }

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

      if (isHalloweenMasterpiece) {
        const moodPal = HALLOWEEN_MOODS[hwMoodRef.current];
        const drift = Math.sin(time * 0.032 + p.driftPhase) * (s * 0.24);
        // Ethereal outer luminous halo
        const halo = ctx.createRadialGradient(0, -s * 0.1, s * 0.1, 0, -s * 0.1, s * 1.45);
        halo.addColorStop(0, `${moodPal.core}38`);
        halo.addColorStop(0.55, `${moodPal.mid}1a`);
        halo.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = halo;
        ctx.beginPath();
        ctx.arc(0, -s * 0.1, s * 1.45, 0, Math.PI * 2);
        ctx.fill();

        // Translucent vertical gradient phantom cloak fading softly into mist
        const bodyGrad = ctx.createLinearGradient(0, -s * 0.95, drift, s * 1.35);
        bodyGrad.addColorStop(0, themeMode === 'dark' ? 'rgba(241,245,249,0.76)' : 'rgba(71,85,105,0.52)');
        bodyGrad.addColorStop(0.55, `${moodPal.core}${themeMode === 'dark' ? '5c' : '38'}`);
        bodyGrad.addColorStop(1, 'rgba(255,255,255,0)');
        ctx.fillStyle = bodyGrad;
        ctx.beginPath();
        ctx.moveTo(0, -s * 0.92);
        ctx.bezierCurveTo(s * 0.72, -s * 0.85, s * 0.65, s * 0.15, s * 0.42 + drift * 0.6, s * 0.95);
        ctx.quadraticCurveTo(s * 0.12 + drift, s * 1.42, -s * 0.08 + drift * 0.8, s * 0.82);
        ctx.quadraticCurveTo(-s * 0.25 + drift * 0.5, s * 1.25, -s * 0.46 + drift * 0.3, s * 0.76);
        ctx.bezierCurveTo(-s * 0.68, s * 0.08, -s * 0.72, -s * 0.85, 0, -s * 0.92);
        ctx.closePath();
        ctx.fill();

        // Tiny glowing spirit eyes
        ctx.fillStyle = moodPal.core;
        ctx.shadowColor = moodPal.mid;
        ctx.shadowBlur = 5;
        ctx.beginPath();
        ctx.ellipse(-s * 0.2, -s * 0.26, Math.max(1.1, s * 0.09), Math.max(1.4, s * 0.13), -0.1, 0, Math.PI * 2);
        ctx.ellipse(s * 0.2, -s * 0.26, Math.max(1.1, s * 0.09), Math.max(1.4, s * 0.13), 0.1, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
        return;
      }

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
      ctx.strokeStyle = isSeaMasterpiece
        ? themeMode === 'dark'
          ? SEA_MOODS[seaMoodRef.current].core
          : p.layer === 2
            ? '#0f172a'
            : '#334155'
        : themeMode === 'dark'
          ? p.layer === 2
            ? '#f1f5f9'
            : '#cbd5e1'
          : p.layer === 2
            ? '#1e293b'
            : '#475569';
      ctx.lineWidth = p.layer === 2 ? 2.2 : p.layer === 1 ? 1.65 : 1.15;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';

      if (isSeaMasterpiece && themeMode === 'dark' && p.layer >= 1) {
        ctx.shadowColor = SEA_MOODS[seaMoodRef.current].mid;
        ctx.shadowBlur = 5;
      }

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

      if (isHalloweenMasterpiece) {
        const moodPal = HALLOWEEN_MOODS[hwMoodRef.current];
        ctx.fillStyle = themeMode === 'dark' ? '#0c0918' : '#1e293b';
        ctx.strokeStyle = moodPal.mid;
        ctx.lineWidth = 0.55;
        ctx.beginPath();
        // Head & pointed ears
        ctx.moveTo(0, -w * 0.34);
        ctx.lineTo(w * 0.1, -w * 0.52);
        ctx.lineTo(w * 0.18, -w * 0.26);
        // Sweeping right wing with scalloped membrane
        ctx.quadraticCurveTo(w * 0.78, -w * (1.05 + flap * 0.85), w * 1.62, -w * (0.28 - flap));
        ctx.quadraticCurveTo(w * 1.2, -w * (0.05 - flap * 0.45), w * 1.02, w * (0.18 + flap * 0.2));
        ctx.quadraticCurveTo(w * 0.72, -w * 0.02, w * 0.54, w * 0.24);
        ctx.quadraticCurveTo(w * 0.28, w * 0.04, 0, w * 0.32);
        // Left mirror wing
        ctx.quadraticCurveTo(-w * 0.28, w * 0.04, -w * 0.54, w * 0.24);
        ctx.quadraticCurveTo(-w * 0.72, -w * 0.02, -w * 1.02, w * (0.18 + flap * 0.2));
        ctx.quadraticCurveTo(-w * 1.2, -w * (0.05 - flap * 0.45), -w * 1.62, -w * (0.28 - flap));
        ctx.quadraticCurveTo(-w * 0.78, -w * (1.05 + flap * 0.85), -w * 0.18, -w * 0.26);
        ctx.lineTo(-w * 0.1, -w * 0.52);
        ctx.closePath();
        ctx.fill();
        ctx.globalAlpha = alpha * 0.45;
        ctx.stroke();
        ctx.restore();
        return;
      }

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
      const moodPal = HALLOWEEN_MOODS[hwMoodRef.current];
      if (Math.random() < (isHalloweenMasterpiece ? 0.65 : 0.35)) {
        sparksRef.current.push({
          x: w.x - 28,
          y: wy + 8 + (Math.random() - 0.5) * 8,
          vx: -0.45 - Math.random() * 0.6,
          vy: (Math.random() - 0.5) * 0.55,
          life: 0,
          maxLife: isHalloweenMasterpiece ? 36 + Math.random() * 18 : 24 + Math.random() * 14,
          r: isHalloweenMasterpiece ? 1.8 + Math.random() * 2.0 : 1.5 + Math.random() * 1.6,
          color: isHalloweenMasterpiece ? (Math.random() < 0.5 ? moodPal.core : moodPal.mid) : '#fde047',
        });
      }

      ctx.save();
      ctx.translate(w.x, wy);
      ctx.scale(isHalloweenMasterpiece ? 1.25 : 1, isHalloweenMasterpiece ? 1.25 : 1);
      ctx.globalAlpha = Math.min(0.94, (isHalloweenMasterpiece ? 0.9 : 0.78) * Math.max(0.45, opFactor));

      // Moonlight halo behind the witch in Tier 4
      if (isHalloweenMasterpiece) {
        const halo = ctx.createRadialGradient(-4, -2, 4, -4, -2, 42);
        halo.addColorStop(0, `${moodPal.mid}36`);
        halo.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = halo;
        ctx.beginPath();
        ctx.arc(-4, -2, 42, 0, Math.PI * 2);
        ctx.fill();
      }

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

      // Tiny perched black cat silhouette behind the witch in Tier 4
      if (isHalloweenMasterpiece) {
        ctx.fillStyle = themeMode === 'dark' ? '#0b0914' : '#0f172a';
        ctx.beginPath();
        ctx.ellipse(-20, 1, 5.2, 4, -0.15, 0, Math.PI * 2);
        ctx.fill();
        ctx.beginPath();
        ctx.arc(-16, -3.5, 3, 0, Math.PI * 2);
        ctx.fill();
        // Cat ears & curling tail
        ctx.beginPath();
        ctx.moveTo(-18, -5.5); ctx.lineTo(-17, -9); ctx.lineTo(-15.5, -6);
        ctx.moveTo(-15, -5.5); ctx.lineTo(-13.8, -9); ctx.lineTo(-13, -5);
        ctx.fill();
        ctx.strokeStyle = themeMode === 'dark' ? '#0b0914' : '#0f172a';
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(-24, 1);
        ctx.quadraticCurveTo(-30, -6 + Math.sin(time * 0.16) * 2, -26, -12);
        ctx.stroke();
        // Tiny glowing cat eye
        ctx.fillStyle = moodPal.core;
        ctx.beginPath();
        ctx.arc(-14.6, -3.8, 0.8, 0, Math.PI * 2);
        ctx.fill();
      }

      // Silhouette rider, flowing cape & pointed hat
      ctx.fillStyle = isHalloweenMasterpiece ? (themeMode === 'dark' ? '#0f0c1d' : '#1e293b') : (themeMode === 'dark' ? '#cbd5e1' : '#1e293b');
      ctx.strokeStyle = moodPal.mid;
      ctx.lineWidth = isHalloweenMasterpiece ? 0.85 : 0;
      ctx.beginPath();
      // Cape trailing back
      ctx.moveTo(-4, -10);
      ctx.quadraticCurveTo(-22, -6 + Math.sin(time * 0.14) * 3.5, -31, 4);
      ctx.lineTo(-10, 6);
      // Torso sitting on broom
      ctx.lineTo(6, 5);
      ctx.lineTo(8, -10);
      ctx.closePath();
      ctx.fill();
      if (isHalloweenMasterpiece) ctx.stroke();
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
      if (isHalloweenMasterpiece) ctx.stroke();
      ctx.restore();
    };

    const drawSleigh = (time: number, dt: number, spd: number, opFactor: number) => {
      const s = sleighRef.current;
      if (!s.active) {
        s.cooldown -= dt * spd;
        if (s.cooldown <= 0) {
          s.active = true;
          s.x = -210;
          s.y = Math.max(82, height * (0.14 + Math.random() * 0.16));
          s.vx = 2.4 + Math.random() * 0.6;
          s.phase = 0;
        }
        return;
      }

      s.phase += 0.036 * dt * spd;
      s.x += s.vx * dt * spd;
      const sy = s.y + Math.sin(s.phase) * 11;
      if (s.x > width + 220) {
        s.active = false;
        s.cooldown = 540 + Math.random() * 480;
        return;
      }

      const pal = CHRISTMAS_MOODS[xmMoodRef.current];
      // Golden stardust ribbon trail behind sleigh runners
      if (Math.random() < 0.72) {
        sparksRef.current.push({
          x: s.x - 42,
          y: sy + 9 + (Math.random() - 0.5) * 8,
          vx: -0.5 - Math.random() * 0.6,
          vy: (Math.random() - 0.5) * 0.45,
          life: 0,
          maxLife: 38 + Math.random() * 20,
          r: 1.4 + Math.random() * 1.9,
          color: pal.fireworkColors[Math.floor(Math.random() * pal.fireworkColors.length)],
        });
      }

      ctx.save();
      ctx.translate(s.x, sy);
      ctx.globalAlpha = Math.min(0.92, 0.86 * Math.max(0.45, opFactor));
      const sil = themeMode === 'dark' ? '#0c1324' : '#1e293b';

      // Soft celestial aura
      const aura = ctx.createRadialGradient(8, 0, 6, 8, 0, 72);
      aura.addColorStop(0, `${pal.mid}2e`);
      aura.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = aura;
      ctx.beginPath();
      ctx.arc(8, 0, 72, 0, Math.PI * 2);
      ctx.fill();

      // Reins between sleigh and reindeer
      ctx.strokeStyle = pal.mid;
      ctx.lineWidth = 0.9;
      ctx.globalAlpha = Math.min(0.68, 0.58 * opFactor);
      ctx.beginPath();
      ctx.moveTo(-10, -2);
      ctx.quadraticCurveTo(18, 6, 48, -2);
      ctx.lineTo(78, -4);
      ctx.stroke();

      ctx.globalAlpha = Math.min(0.94, 0.88 * Math.max(0.45, opFactor));
      ctx.fillStyle = sil;
      ctx.strokeStyle = pal.core;
      ctx.lineWidth = 0.7;

      // Sleigh runners & body
      ctx.beginPath();
      ctx.moveTo(-46, 12);
      ctx.quadraticCurveTo(-24, 15, -4, 12);
      ctx.quadraticCurveTo(4, 10, 6, 4);
      ctx.stroke();

      ctx.beginPath();
      ctx.moveTo(-42, 8);
      ctx.lineTo(-10, 8);
      ctx.quadraticCurveTo(-4, 2, -2, -6);
      ctx.lineTo(-18, -6);
      ctx.lineTo(-22, -1);
      ctx.lineTo(-40, -1);
      ctx.quadraticCurveTo(-46, 2, -42, 8);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Driver silhouette & hat
      ctx.beginPath();
      ctx.arc(-26, -11, 4.2, 0, Math.PI * 2);
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(-30, -13);
      ctx.lineTo(-22, -13);
      ctx.lineTo(-27, -21);
      ctx.closePath();
      ctx.fill();

      // Two leaping reindeer silhouettes
      [
        { rx: 32, ry: -2, bob: Math.sin(time * 0.16) * 2.5 },
        { rx: 66, ry: -5, bob: Math.sin(time * 0.16 + 1.1) * 2.8 },
      ].forEach((r, idx) => {
        ctx.save();
        ctx.translate(r.rx, r.ry + r.bob);
        ctx.fillStyle = sil;
        // Body
        ctx.beginPath();
        ctx.ellipse(0, 2, 10, 4.5, -0.08, 0, Math.PI * 2);
        ctx.fill();
        // Neck & head
        ctx.beginPath();
        ctx.moveTo(6, 0);
        ctx.lineTo(13, -8);
        ctx.lineTo(18, -6);
        ctx.lineTo(12, 2);
        ctx.closePath();
        ctx.fill();
        // Antlers
        ctx.strokeStyle = pal.core;
        ctx.lineWidth = 0.85;
        ctx.beginPath();
        ctx.moveTo(13, -8); ctx.lineTo(11, -15); ctx.moveTo(12, -12); ctx.lineTo(8, -14);
        ctx.moveTo(14, -8); ctx.lineTo(17, -15); ctx.moveTo(15, -12); ctx.lineTo(19, -13);
        ctx.stroke();
        // Leaping legs
        ctx.strokeStyle = sil;
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(-6, 5); ctx.lineTo(-12, 11);
        ctx.moveTo(6, 4); ctx.lineTo(12, 9);
        ctx.stroke();
        // Glowing Rudolph nose on front reindeer
        if (idx === 1) {
          const noseColor = xmMoodRef.current === 'crystal' ? '#7dd3fc' : xmMoodRef.current === 'aurora' ? '#34d399' : '#ff4d5a';
          ctx.fillStyle = noseColor;
          ctx.shadowColor = noseColor;
          ctx.shadowBlur = 7;
          ctx.beginPath();
          ctx.arc(18.5, -6, 1.8, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      });
      ctx.restore();
    };

    const drawSnowyOwl = (time: number, dt: number, spd: number, opFactor: number) => {
      const o = owlRef.current;
      if (!o.active) {
        o.cooldown -= dt * spd;
        if (o.cooldown <= 0) {
          o.active = true;
          o.x = -120;
          o.y = Math.max(92, height * (0.2 + Math.random() * 0.16));
          o.vx = 2.0 + Math.random() * 0.55;
          o.phase = 0;
        }
        return;
      }

      o.phase += 0.032 * dt * spd;
      o.x += o.vx * dt * spd;
      const oy = o.y + Math.sin(o.phase) * 9;
      if (o.x > width + 140) {
        o.active = false;
        o.cooldown = 520 + Math.random() * 460;
        return;
      }

      const pal = WINTER_MOODS[wtMoodRef.current];
      // Trailing fine diamond dust sparkles behind gliding wings
      if (Math.random() < 0.58) {
        sparksRef.current.push({
          x: o.x - 16,
          y: oy + (Math.random() - 0.5) * 10,
          vx: -0.35 - Math.random() * 0.45,
          vy: (Math.random() - 0.5) * 0.35,
          life: 0,
          maxLife: 34 + Math.random() * 18,
          r: 1.2 + Math.random() * 1.6,
          color: pal.flurryColors[Math.floor(Math.random() * pal.flurryColors.length)],
        });
      }

      // Alternating graceful wingbeats & silent gliding
      const glideGate = Math.max(0, Math.sin(time * 0.016));
      const flapAmp = 0.25 + glideGate * 0.75;
      const flap = Math.sin(time * 0.13) * flapAmp;

      ctx.save();
      ctx.translate(o.x, oy);
      ctx.globalAlpha = Math.min(0.92, 0.88 * Math.max(0.45, opFactor));

      // Soft frosty halo behind owl
      const halo = ctx.createRadialGradient(0, 0, 4, 0, 0, 46);
      halo.addColorStop(0, `${pal.core}33`);
      halo.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(0, 0, 46, 0, Math.PI * 2);
      ctx.fill();

      const bodyFill = themeMode === 'dark' ? '#f8fafc' : '#334155';
      const tipFill = themeMode === 'dark' ? '#94a3b8' : '#1e293b';
      const strokeEdge = pal.mid;

      // Sweeping wide snowy owl wings
      ctx.fillStyle = bodyFill;
      ctx.strokeStyle = strokeEdge;
      ctx.lineWidth = 0.8;
      // Upper far wing
      ctx.beginPath();
      ctx.moveTo(2, -2);
      ctx.quadraticCurveTo(-14, -24 - flap * 16, -34, -10 - flap * 12);
      ctx.quadraticCurveTo(-20, 2 - flap * 5, -6, 3);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Sleek body + feathered tail
      ctx.beginPath();
      ctx.moveTo(-24, 4);
      ctx.lineTo(-8, -2);
      ctx.ellipse(2, 0, 14, 6.2, -0.06, Math.PI * 0.8, Math.PI * 2.2);
      ctx.lineTo(-22, 8);
      ctx.closePath();
      ctx.fill();

      // Foreground wide sweeping wing
      ctx.beginPath();
      ctx.moveTo(6, -1);
      ctx.quadraticCurveTo(-6, -26 - flap * 18, -28, -14 - flap * 14);
      ctx.quadraticCurveTo(-16, 4 - flap * 4, 2, 5);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Soft snowy-owl slate bars along wingtips
      ctx.strokeStyle = tipFill;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(-14, -10 - flap * 9); ctx.lineTo(-20, -6 - flap * 6);
      ctx.moveTo(-19, -13 - flap * 11); ctx.lineTo(-25, -9 - flap * 8);
      ctx.stroke();

      // Round snowy head, tiny beak & luminous amber eye
      ctx.fillStyle = bodyFill;
      ctx.beginPath();
      ctx.arc(14, -3, 5.2, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#0f172a';
      ctx.beginPath();
      ctx.moveTo(19, -3); ctx.lineTo(22.5, -1.5); ctx.lineTo(18.5, 0);
      ctx.closePath();
      ctx.fill();
      ctx.fillStyle = '#fde047';
      ctx.beginPath();
      ctx.arc(16.2, -4, 1.15, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    };

    const drawBirdFlock = (time: number, dt: number, spd: number, opFactor: number) => {
      const f = flockRef.current;
      if (!f.active) {
        f.cooldown -= dt * spd;
        if (f.cooldown <= 0) {
          f.active = true;
          f.x = -140;
          f.y = Math.max(92, height * (0.18 + Math.random() * 0.16));
          f.vx = 1.85 + Math.random() * 0.5;
          f.phase = 0;
        }
        return;
      }

      f.phase += 0.028 * dt * spd;
      f.x += f.vx * dt * spd;
      const fy = f.y + Math.sin(f.phase) * 8;
      if (f.x > width + 180) {
        f.active = false;
        f.cooldown = 520 + Math.random() * 480;
        return;
      }

      const pal = AUTUMN_MOODS[auMoodRef.current];
      const strokeCol = themeMode === 'dark' ? pal.core : '#3e2723';
      const rimCol = pal.mid;

      // Graceful V-formation of 7 migrating autumn cranes/geese
      const offsets = [
        { dx: 0, dy: 0, s: 1.05, p: 0 },
        { dx: -26, dy: -15, s: 0.92, p: 0.9 },
        { dx: -28, dy: 16, s: 0.9, p: 1.7 },
        { dx: -54, dy: -29, s: 0.82, p: 2.5 },
        { dx: -56, dy: 30, s: 0.8, p: 3.1 },
        { dx: -82, dy: -42, s: 0.72, p: 4.0 },
        { dx: -84, dy: 43, s: 0.7, p: 4.8 },
      ];

      ctx.save();
      ctx.globalAlpha = Math.min(0.88, 0.78 * Math.max(0.45, opFactor));
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';

      offsets.forEach((b) => {
        const bx = f.x + b.dx;
        const by = fy + b.dy + Math.sin(time * 0.045 + b.p) * 2.2;
        const flap = Math.sin(time * 0.11 + b.p) * 7.5 * b.s;
        // Soft sunlit rim behind lead birds
        if (b.s > 0.85) {
          ctx.strokeStyle = rimCol;
          ctx.lineWidth = 3.2 * b.s;
          ctx.globalAlpha = Math.min(0.24, 0.2 * opFactor);
          ctx.beginPath();
          ctx.moveTo(bx - 13 * b.s, by - flap);
          ctx.quadraticCurveTo(bx - 4 * b.s, by - 5 * b.s, bx, by);
          ctx.quadraticCurveTo(bx + 4 * b.s, by - 5 * b.s, bx + 11 * b.s, by - flap * 0.85);
          ctx.stroke();
        }
        ctx.strokeStyle = strokeCol;
        ctx.lineWidth = 2.1 * b.s;
        ctx.globalAlpha = Math.min(0.9, 0.82 * Math.max(0.45, opFactor));
        ctx.beginPath();
        ctx.moveTo(bx - 13 * b.s, by - flap);
        ctx.quadraticCurveTo(bx - 5 * b.s, by - 5.5 * b.s - flap * 0.2, bx, by);
        ctx.quadraticCurveTo(bx + 5 * b.s, by - 5 * b.s - flap * 0.18, bx + 11 * b.s, by - flap * 0.82);
        ctx.stroke();
      });
      ctx.restore();
    };

    const drawWindRibbons = (time: number, strength: number, opFactor: number) => {
      if (strength < 0.08) return;
      const pal = AUTUMN_MOODS[auMoodRef.current];
      const rgb = themeMode === 'dark' ? pal.ribbonRgbDark : pal.ribbonRgbLight;
      ctx.save();
      ctx.lineCap = 'round';
      for (let r = 0; r < 3; r += 1) {
        const progress = ((time * (0.011 + r * 0.0025) + r * 0.37) % 1.45) - 0.25;
        const rx = progress * width;
        const ry = height * (0.24 + r * 0.22) + Math.sin(time * 0.02 + r * 2.1) * 18;
        const len = Math.min(240, width * 0.22);
        const alpha = Math.min(0.42, strength * (themeMode === 'dark' ? 0.34 : 0.22) * Math.max(0.5, opFactor));
        const grad = ctx.createLinearGradient(rx - len, ry, rx + len * 0.6, ry);
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(0.5, `rgba(${rgb}, ${alpha.toFixed(3)})`);
        grad.addColorStop(1, `rgba(${rgb}, 0)`);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.6 + (r === 1 ? 0.8 : 0);
        ctx.beginPath();
        ctx.moveTo(rx - len, ry + 8);
        ctx.bezierCurveTo(rx - len * 0.35, ry - 20, rx + len * 0.15, ry + 20, rx + len * 0.6, ry - 6);
        ctx.stroke();
      }
      ctx.restore();
    };

    // Autonomous fluttering spring butterflies for Tier 4 March 8 (drawn on z-[21] above cards)
    const butterflies = Array.from({ length: width < 640 ? 3 : 4 }, (_, i) => ({
      bx: (i + 0.5) / (width < 640 ? 3 : 4),
      by: 0.24 + (i % 2) * 0.26 + Math.random() * 0.14,
      ax: 0.12 + (i % 3) * 0.04,
      ay: 0.08 + (i % 2) * 0.04,
      fx: 0.0022 + i * 0.00045,
      fy: 0.0031 + (i % 2) * 0.0007,
      phase: i * 1.9 + 0.4,
      size: 7.5 + (i % 3) * 1.8,
      flapSpd: 0.22 + (i % 2) * 0.05,
    }));

    const drawButterflies = (time: number, boost: number, opFactor: number) => {
      const mPal = MARCH8_MOODS[m8MoodRef.current];
      const baseAlpha = Math.min(0.95, (themeMode === 'dark' ? 0.9 : 0.82) * Math.max(0.55, opFactor));
      butterflies.forEach((bf, i) => {
        const palSet = mPal.butterflyPalettes[i % mPal.butterflyPalettes.length];
        const t = time * (1 + boost * 0.45);
        const x = width * (bf.bx + Math.sin(t * bf.fx + bf.phase) * bf.ax);
        const y = height * (bf.by + Math.sin(t * bf.fy + bf.phase * 1.4) * bf.ay);
        const dx = Math.cos(t * bf.fx + bf.phase) * bf.ax * bf.fx;
        const dy = Math.cos(t * bf.fy + bf.phase * 1.4) * bf.ay * bf.fy;
        const angle = Math.atan2(dy, dx) * 0.28;
        const flap = 0.28 + Math.abs(Math.sin(t * bf.flapSpd + bf.phase)) * 0.72;
        const s = bf.size;

        // Subtle luminous dust trail behind gliding butterflies
        if (isAnimated && Math.random() < (boost > 0.2 ? 0.42 : 0.14)) {
          sparksRef.current.push({
            x,
            y,
            vx: (Math.random() - 0.5) * 0.35,
            vy: 0.15 + Math.random() * 0.3,
            life: 0,
            maxLife: 28 + Math.random() * 18,
            r: 1.0 + Math.random() * 1.2,
            color: palSet[2],
          });
          if (sparksRef.current.length > 90) sparksRef.current.shift();
        }

        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(angle);
        ctx.globalAlpha = baseAlpha;

        // Soft glowing aura so butterflies stay crisp over dark & light frosted tiles
        const aura = ctx.createRadialGradient(0, 0, s * 0.15, 0, 0, s * 2.0);
        aura.addColorStop(0, `${palSet[0]}55`);
        aura.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = aura;
        ctx.beginPath();
        ctx.arc(0, 0, s * 2.0, 0, Math.PI * 2);
        ctx.fill();

        // Wings with smooth sinusoidal flap
        ctx.save();
        ctx.scale(flap, 1);
        // Left upper & lower
        ctx.fillStyle = palSet[0];
        ctx.strokeStyle = themeMode === 'dark' ? palSet[1] : '#4a2630';
        ctx.lineWidth = 0.75;
        ctx.beginPath();
        ctx.moveTo(-1, 0);
        ctx.bezierCurveTo(-s * 1.45, -s * 1.45, -s * 2.1, -s * 0.35, -s * 1.2, s * 0.35);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        ctx.fillStyle = palSet[1];
        ctx.beginPath();
        ctx.moveTo(-1, 1);
        ctx.bezierCurveTo(-s * 1.15, s * 0.4, -s * 1.15, s * 1.35, -s * 0.25, s * 1.15);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Right upper & lower
        ctx.fillStyle = palSet[0];
        ctx.beginPath();
        ctx.moveTo(1, 0);
        ctx.bezierCurveTo(s * 1.45, -s * 1.45, s * 2.1, -s * 0.35, s * 1.2, s * 0.35);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        ctx.fillStyle = palSet[1];
        ctx.beginPath();
        ctx.moveTo(1, 1);
        ctx.bezierCurveTo(s * 1.15, s * 0.4, s * 1.15, s * 1.35, s * 0.25, s * 1.15);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Tiny shimmer wing dots
        ctx.fillStyle = palSet[2];
        ctx.beginPath();
        ctx.arc(-s * 0.95, -s * 0.38, s * 0.17, 0, Math.PI * 2);
        ctx.arc(s * 0.95, -s * 0.38, s * 0.17, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();

        // Delicate body
        ctx.fillStyle = themeMode === 'dark' ? '#fef3c7' : '#3f222a';
        ctx.beginPath();
        ctx.ellipse(0, 1.5, Math.max(1.0, s * 0.14), s * 0.56, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      });
    };

    const drawSwallows = (time: number, dt: number, spd: number, opFactor: number) => {
      const f = swallowRef.current;
      if (!f.active) {
        f.cooldown -= dt * spd;
        if (f.cooldown <= 0) {
          f.active = true;
          f.x = -130;
          f.y = Math.max(88, height * (0.18 + Math.random() * 0.16));
          f.vx = 2.25 + Math.random() * 0.5;
          f.phase = 0;
        }
        return;
      }
      f.phase += 0.036 * dt * spd;
      f.x += f.vx * dt * spd;
      const fy = f.y + Math.sin(f.phase) * 14;
      if (f.x > width + 180) {
        f.active = false;
        f.cooldown = 520 + Math.random() * 460;
        return;
      }

      const pal = MARCH8_MOODS[m8MoodRef.current];
      const strokeCol = themeMode === 'dark' ? pal.core : '#312e81';
      const rimCol = pal.mid;
      const flock = [
        { dx: 0, dy: 0, s: 1.08, p: 0 },
        { dx: -30, dy: -16, s: 0.92, p: 1.1 },
        { dx: -34, dy: 18, s: 0.90, p: 2.0 },
        { dx: -64, dy: -8, s: 0.78, p: 2.9 },
        { dx: -68, dy: 28, s: 0.72, p: 3.8 },
      ];

      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      flock.forEach((b) => {
        const bx = f.x + b.dx;
        const by = fy + b.dy + Math.sin(time * 0.06 + b.p) * 3.5;
        const flap = Math.sin(time * 0.15 + b.p) * 9 * b.s;

        // Luminous pastel halo behind soaring swallows
        ctx.strokeStyle = rimCol;
        ctx.lineWidth = 3.8 * b.s;
        ctx.globalAlpha = Math.min(0.28, 0.24 * opFactor);
        ctx.beginPath();
        ctx.moveTo(bx - 13 * b.s, by - flap);
        ctx.quadraticCurveTo(bx - 3 * b.s, by - 4 * b.s, bx + 2 * b.s, by);
        ctx.quadraticCurveTo(bx + 6 * b.s, by - 4 * b.s, bx + 14 * b.s, by - flap * 0.88);
        ctx.stroke();

        // Crisp swept swallow wings & tiny forked tail
        ctx.strokeStyle = strokeCol;
        ctx.lineWidth = 2.1 * b.s;
        ctx.globalAlpha = Math.min(0.92, 0.86 * Math.max(0.48, opFactor));
        ctx.beginPath();
        ctx.moveTo(bx - 13 * b.s, by - flap);
        ctx.quadraticCurveTo(bx - 4 * b.s, by - 5.5 * b.s - flap * 0.18, bx + 1 * b.s, by);
        ctx.quadraticCurveTo(bx + 6 * b.s, by - 5.2 * b.s - flap * 0.16, bx + 13.5 * b.s, by - flap * 0.86);
        ctx.stroke();

        // Forked tail lines
        ctx.lineWidth = 1.45 * b.s;
        ctx.beginPath();
        ctx.moveTo(bx - 1 * b.s, by + 1);
        ctx.lineTo(bx - 8 * b.s, by + 5.5 * b.s);
        ctx.moveTo(bx - 1 * b.s, by + 1);
        ctx.lineTo(bx - 9 * b.s, by + 2 * b.s);
        ctx.stroke();
      });
      ctx.restore();
    };

    const drawSpringRibbons = (time: number, strength: number, opFactor: number) => {
      if (strength < 0.08) return;
      const pal = MARCH8_MOODS[m8MoodRef.current];
      const rgb = themeMode === 'dark' ? pal.ribbonRgbDark : pal.ribbonRgbLight;
      ctx.save();
      ctx.lineCap = 'round';
      for (let r = 0; r < 3; r += 1) {
        const progress = ((time * (0.01 + r * 0.0022) + r * 0.35) % 1.45) - 0.25;
        const rx = progress * width;
        const ry = height * (0.22 + r * 0.23) + Math.sin(time * 0.02 + r * 2.2) * 20;
        const len = Math.min(250, width * 0.24);
        const alpha = Math.min(0.42, strength * (themeMode === 'dark' ? 0.34 : 0.22) * Math.max(0.5, opFactor));
        const grad = ctx.createLinearGradient(rx - len, ry, rx + len * 0.6, ry);
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(0.5, `rgba(${rgb}, ${alpha.toFixed(3)})`);
        grad.addColorStop(1, `rgba(${rgb}, 0)`);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.65 + (r === 1 ? 0.85 : 0);
        ctx.beginPath();
        ctx.moveTo(rx - len, ry + 8);
        ctx.bezierCurveTo(rx - len * 0.35, ry - 22, rx + len * 0.15, ry + 22, rx + len * 0.6, ry - 6);
        ctx.stroke();
      }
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
          ctx.roundRect(sunX - halfW, ry, halfW * 2, 2.2, 1.1);
          ctx.fill();
        }
      }
    };

    const drawSeaMasterpieceWaves = (
      targetCtx: CanvasRenderingContext2D,
      time: number,
      surge: number,
      opFactor: number
    ) => {
      const mPal = SEA_MOODS[seaMoodRef.current];
      const t = time * (0.025 + surge * 0.018);
      const baseAlpha = Math.max(0.18, Math.min(0.92, opFactor));
      const rgbs = themeMode === 'dark' ? mPal.waveRgbDark : mPal.waveRgbLight;
      const foamRgb = themeMode === 'dark' ? mPal.foamRgbDark : mPal.foamRgbLight;
      const isBiolum = seaMoodRef.current === 'biolum';
      const layers = [
        { yOff: 122, amp: 10 + surge * 6, freq: 0.0052, spd: 0.56, a: themeMode === 'dark' ? 0.22 : 0.13, foam: false },
        { yOff: 92, amp: 12 + surge * 8, freq: 0.0068, spd: 0.82, a: themeMode === 'dark' ? 0.28 : 0.16, foam: isBiolum },
        { yOff: 64, amp: 14 + surge * 9, freq: 0.0082, spd: 1.08, a: themeMode === 'dark' ? 0.34 : 0.20, foam: true },
        { yOff: 38, amp: 12 + surge * 8, freq: 0.0102, spd: 1.32, a: themeMode === 'dark' ? 0.36 : 0.24, foam: true },
      ];
      const tideLap = Math.sin(t * 0.52) * (9 + surge * 8);

      layers.forEach((wc, idx) => {
        const yBase = height - wc.yOff + tideLap * (0.35 + idx * 0.28);
        const pts: { x: number; y: number }[] = [];
        for (let x = 0; x <= width + 24; x += 18) {
          const y =
            yBase +
            Math.sin(x * wc.freq + t * wc.spd + idx * 2.1) * wc.amp +
            Math.cos(x * wc.freq * 2.0 - t * wc.spd * 0.65) * (wc.amp * 0.34);
          pts.push({ x, y });
        }

        targetCtx.save();
        targetCtx.beginPath();
        targetCtx.moveTo(0, height);
        pts.forEach((pt) => targetCtx.lineTo(pt.x, pt.y));
        targetCtx.lineTo(width, height);
        targetCtx.closePath();

        const grad = targetCtx.createLinearGradient(0, yBase - wc.amp, 0, height);
        grad.addColorStop(0, `rgba(${rgbs[idx]}, ${(wc.a * baseAlpha).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${rgbs[idx]}, ${(wc.a * 1.48 * baseAlpha).toFixed(3)})`);
        targetCtx.fillStyle = grad;
        targetCtx.fill();

        if (wc.foam) {
          targetCtx.beginPath();
          pts.forEach((pt, i) => {
            if (i === 0) targetCtx.moveTo(pt.x, pt.y);
            else targetCtx.lineTo(pt.x, pt.y);
          });
          if (isBiolum) {
            targetCtx.shadowColor = '#22d3ee';
            targetCtx.shadowBlur = 10;
          }
          targetCtx.strokeStyle = `rgba(${foamRgb}, ${((isBiolum ? 0.72 : 0.56) * baseAlpha).toFixed(3)})`;
          targetCtx.lineWidth = idx === 3 ? 2.5 : 1.7;
          targetCtx.stroke();
        }
        targetCtx.restore();
      });
    };

    const spawnWaterSplash = (x: number, y: number, count: number) => {
      const cols = SEA_MOODS[seaMoodRef.current].sprayColors;
      const drops: SparkParticle[] = Array.from({ length: count }, (_, i) => {
        const ang = -Math.PI * (0.2 + Math.random() * 0.6);
        const spd = 1.6 + Math.random() * 2.6;
        return {
          x,
          y,
          vx: Math.cos(ang) * spd,
          vy: Math.sin(ang) * spd - 0.8,
          life: 0,
          maxLife: 34 + Math.random() * 22,
          r: 1.8 + Math.random() * 2.8,
          color: cols[i % cols.length],
          isBubble: i % 2 === 0,
        };
      });
      sparksRef.current = [...sparksRef.current.slice(-65), ...drops];
    };

    const getSeaWaveY = (wx: number, time: number) => {
      const seaT = time * (0.025 + seaSurgeRef.current * 0.018);
      const seaTideLap = Math.sin(seaT * 0.52) * (9 + seaSurgeRef.current * 8);
      const waterBaseY = height - (width < 640 ? 84 : 74) + seaTideLap * 0.85;
      return (
        waterBaseY +
        Math.sin(wx * 0.0082 + seaT * 1.08 + 4.2) * (10 + seaSurgeRef.current * 6) +
        Math.cos(wx * 0.0164 - seaT * 0.7) * 3.5
      );
    };

    const drawSailboat = (time: number, dt: number, spd: number, opFactor: number) => {
      const s = shipRef.current;
      const isMobile = width < 640;
      const leftMargin = !isMobile && hasSidebar ? (sidebarCollapsed ? 68 : 248) : 0;
      s.scale = isMobile ? 0.68 : 0.96;
      const sc = s.scale;

      if (!s.initialized) {
        s.x = isMobile ? width * 0.28 : leftMargin + Math.max(150, (width - leftMargin - 350) * 0.34);
        s.initialized = true;
      }

      s.gust = Math.max(0, s.gust - 0.0052 * dt * spd);
      const wind = Math.min(1, Math.max(seaSurgeRef.current, s.gust));
      if (isAnimated) {
        s.x += (0.42 + wind * 2.05) * dt * spd;
        if (s.x > width + 95) {
          s.x = leftMargin - 85;
        }
      }

      const waterY = getSeaWaveY(s.x, time);
      const yL = getSeaWaveY(s.x - 24 * sc, time);
      const yR = getSeaWaveY(s.x + 24 * sc, time);
      const slope = Math.atan2(yR - yL, 48 * sc) * 0.62;
      const heel = wind * 0.075 + Math.sin(time * 0.032) * 0.025;
      s.y = waterY;

      // Occasional bow spray droplets when surging under a wind gust
      if (isAnimated && wind > 0.22 && s.x > leftMargin && s.x < width - 20) {
        s.sprayTimer -= dt * spd;
        if (s.sprayTimer <= 0) {
          s.sprayTimer = 7 + Math.random() * 8;
          spawnWaterSplash(s.x + 34 * sc, waterY, 3);
        }
      }

      const mPal = SEA_MOODS[seaMoodRef.current];
      const foamRgb = themeMode === 'dark' ? mPal.foamRgbDark : mPal.foamRgbLight;
      const billow = 1 + wind * 0.58 + Math.sin(time * 0.055) * 0.08;
      const flutter = Math.sin(time * (0.14 + wind * 0.22)) * (2.6 + wind * 3.8);

      // Trailing foamy wake gliding along the actual rolling wave surface behind the stern
      ctx.save();
      ctx.lineCap = 'round';
      for (let i = 0; i < 4; i += 1) {
        const segX = s.x - (34 + i * 24) * sc;
        if (segX < leftMargin - 40) continue;
        const segY = getSeaWaveY(segX, time);
        const alpha = (0.58 - i * 0.13) * (0.7 + wind * 0.4) * Math.max(0.5, opFactor);
        ctx.strokeStyle = `rgba(${foamRgb}, ${Math.max(0, alpha).toFixed(3)})`;
        ctx.lineWidth = Math.max(0.8, (2.6 - i * 0.5) * sc);
        ctx.beginPath();
        ctx.moveTo(segX + 16 * sc, segY + 1);
        ctx.quadraticCurveTo(segX + 6 * sc, segY - (2 + wind * 2), segX - 8 * sc, getSeaWaveY(segX - 8 * sc, time) + 1.5);
        ctx.stroke();
      }
      ctx.restore();

      // Clip gently at the wave surface so hull sits snugly IN the water, never floating above or sunk below
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, width, waterY + 6 * sc);
      ctx.clip();

      ctx.translate(s.x, waterY + 1 * sc);
      ctx.rotate(slope + heel);
      ctx.globalAlpha = Math.min(0.98, 0.94 * Math.max(0.6, opFactor));

      // Subtle dark/light contact glow for crisp visibility over waves
      ctx.shadowColor = themeMode === 'dark' ? mPal.mid : 'rgba(15, 23, 42, 0.18)';
      ctx.shadowBlur = themeMode === 'dark' ? 8 : 3;

      // Tapered rigging stays (forestay & backstay)
      ctx.strokeStyle = themeMode === 'dark' ? 'rgba(226, 232, 240, 0.55)' : 'rgba(51, 65, 85, 0.45)';
      ctx.lineWidth = 0.9 * sc;
      ctx.beginPath();
      ctx.moveTo(-2 * sc, -62 * sc);
      ctx.lineTo(50 * sc, -13 * sc); // forestay to bowsprit tip
      ctx.moveTo(-2 * sc, -58 * sc);
      ctx.lineTo(-32 * sc, -12 * sc); // backstay to stern
      ctx.stroke();

      // Mast & boom + bowsprit
      ctx.strokeStyle = themeMode === 'dark' ? '#cbd5e1' : '#475569';
      ctx.lineWidth = 2.6 * sc;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(-2 * sc, -8 * sc);
      ctx.lineTo(-2 * sc, -65 * sc); // main mast
      ctx.moveTo(-2 * sc, -13 * sc);
      ctx.lineTo(-31 * sc, -12 * sc); // boom
      ctx.moveTo(28 * sc, -11 * sc);
      ctx.lineTo(52 * sc, -15 * sc); // bowsprit
      ctx.stroke();

      // Billowing main sail (swells dramatically with wind gusts!)
      ctx.fillStyle = mPal.sailColor;
      ctx.strokeStyle = themeMode === 'dark' ? 'rgba(255,255,255,0.65)' : 'rgba(100,116,139,0.38)';
      ctx.lineWidth = 0.9 * sc;
      ctx.beginPath();
      ctx.moveTo(-4 * sc, -60 * sc);
      ctx.bezierCurveTo(
        (18 * billow) * sc, -44 * sc,
        (22 * billow) * sc, -24 * sc,
        -4 * sc, -14 * sc
      );
      ctx.quadraticCurveTo(-18 * sc, -14 * sc, -29 * sc, -13 * sc);
      ctx.bezierCurveTo(
        (-20 + 6 * billow) * sc, -30 * sc,
        (-13 + 5 * billow) * sc, -47 * sc,
        -4 * sc, -60 * sc
      );
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Forward billowing triangular jib sail
      ctx.fillStyle = mPal.core;
      ctx.beginPath();
      ctx.moveTo(0 * sc, -56 * sc);
      ctx.quadraticCurveTo((28 * billow) * sc, -33 * sc, 46 * sc, -15 * sc);
      ctx.quadraticCurveTo((20 * billow) * sc, -16 * sc, 4 * sc, -13 * sc);
      ctx.quadraticCurveTo((10 * billow) * sc, -34 * sc, 0 * sc, -56 * sc);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Fluttering pennant flag at the masthead (snaps rapidly under gusts!)
      ctx.shadowBlur = 0;
      ctx.fillStyle = mPal.lighthouseStripe;
      ctx.beginPath();
      ctx.moveTo(-2 * sc, -65 * sc);
      ctx.quadraticCurveTo(
        10 * sc, (-65 + flutter * 0.5) * sc,
        (18 + wind * 6) * sc, (-63 + flutter) * sc
      );
      ctx.quadraticCurveTo(
        8 * sc, (-59 + flutter * 0.4) * sc,
        -2 * sc, -58 * sc
      );
      ctx.closePath();
      ctx.fill();

      // Graceful curved hull with raised stern & sharp bow
      ctx.fillStyle = themeMode === 'dark' ? '#f1f5f9' : '#1e293b';
      ctx.strokeStyle = themeMode === 'dark' ? mPal.core : '#0f172a';
      ctx.lineWidth = 1.1 * sc;
      ctx.beginPath();
      ctx.moveTo(-34 * sc, -11 * sc); // stern rail
      ctx.lineTo(36 * sc, -9 * sc); // bow deck
      ctx.quadraticCurveTo(34 * sc, 2 * sc, 24 * sc, 7 * sc); // sweeping bow
      ctx.lineTo(-26 * sc, 7 * sc); // keel line
      ctx.quadraticCurveTo(-34 * sc, 3 * sc, -34 * sc, -11 * sc);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Classic colored hull stripe
      ctx.strokeStyle = mPal.lighthouseStripe;
      ctx.lineWidth = 2.6 * sc;
      ctx.beginPath();
      ctx.moveTo(-33 * sc, -5.5 * sc);
      ctx.quadraticCurveTo(0, -3.5 * sc, 34 * sc, -4.5 * sc);
      ctx.stroke();

      // Tiny glowing brass portholes on hull
      ctx.fillStyle = mPal.beaconColor;
      [-14, 0, 14].forEach((px) => {
        ctx.beginPath();
        ctx.arc(px * sc, -1 * sc, 1.8 * sc, 0, Math.PI * 2);
        ctx.fill();
      });

      ctx.restore();

      // Crisp white bow-wave foam right where the prow cuts the water
      ctx.save();
      ctx.fillStyle = `rgba(${foamRgb}, ${(Math.min(0.9, 0.56 + wind * 0.34) * Math.max(0.55, opFactor)).toFixed(3)})`;
      ctx.beginPath();
      ctx.ellipse(s.x + 27 * sc, waterY + 2 * sc, (14 + wind * 6) * sc, (3.2 + wind * 1.4) * sc, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    };

    const drawDolphins = (time: number, dt: number, spd: number, opFactor: number) => {
      const d = dolphinRef.current;
      if (!d.active) {
        d.cooldown -= dt * spd;
        if (d.cooldown <= 0) {
          const b = computeDolphinLeapBounds(width, height, true);
          d.active = true;
          d.progress = 0;
          d.startX = b.startX;
          d.spanX = b.spanX;
          d.baseY = b.baseY;
          d.arcH = b.arcH;
          d.splashedIn = false;
          d.splashedOut = false;
          d.splashedIn2 = false;
          d.splashedOut2 = false;
        }
        return;
      }

      d.progress += 0.0105 * dt * spd;
      if (d.progress > 1.42) {
        d.active = false;
        d.cooldown = 420 + Math.random() * 380;
        return;
      }

      // Sample the exact same rolling ocean wave surface as the sailboat
      const getWaveY = (wx: number) => getSeaWaveY(wx, time);

      const mPal = SEA_MOODS[seaMoodRef.current];
      const fillCol = themeMode === 'dark' ? mPal.dolphinFillDark : mPal.dolphinFillLight;
      const bellyCol = themeMode === 'dark' ? mPal.dolphinBellyDark : mPal.dolphinBellyLight;
      const rimCol = mPal.dolphinRim;
      const foamRgb = themeMode === 'dark' ? mPal.foamRgbDark : mPal.foamRgbLight;
      const pod = width < 640
        ? [{ lag: 0, dxOff: 0, s: 0.88 }]
        : [
            { lag: 0, dxOff: 0, s: 1.08 },
            { lag: 0.2, dxOff: 22, s: 0.86 },
          ];

      const drawSurfaceRing = (rx: number, ry: number, age: number, maxAge: number, baseW: number) => {
        if (age < 0 || age > maxAge) return;
        const k = age / maxAge;
        const alpha = (1 - k) * Math.max(0.45, opFactor) * 0.78;
        ctx.save();
        ctx.strokeStyle = `rgba(${foamRgb}, ${alpha.toFixed(3)})`;
        ctx.lineWidth = Math.max(0.8, 2.2 * (1 - k * 0.6));
        ctx.beginPath();
        ctx.ellipse(rx, ry, baseW * (0.35 + k * 1.45), Math.max(2.5, baseW * 0.16 * (0.5 + k * 0.9)), 0, 0, Math.PI * 2);
        ctx.stroke();
        if (k > 0.14) {
          const k2 = (k - 0.14) / 0.86;
          ctx.globalAlpha = 0.55;
          ctx.lineWidth = Math.max(0.6, 1.4 * (1 - k2 * 0.5));
          ctx.beginPath();
          ctx.ellipse(rx, ry, baseW * (0.2 + k2 * 1.05), Math.max(1.8, baseW * 0.12 * (0.4 + k2 * 0.8)), 0, 0, Math.PI * 2);
          ctx.stroke();
        }
        ctx.restore();
      };

      pod.forEach((p, idx) => {
        const u = d.progress - p.lag;
        const s = p.s;
        const pStartX = d.startX + p.dxOff;
        const pEndX = pStartX + d.spanX;
        const exitY = getWaveY(pStartX);
        const entryY = getWaveY(pEndX);

        // Expanding water-surface ripples right where the dolphin breaks out and plunges back in
        drawSurfaceRing(pStartX + d.spanX * 0.05, exitY, u - 0.03, 0.34, 30 * s);
        drawSurfaceRing(pEndX - d.spanX * 0.05, entryY, u - 0.86, 0.34, 32 * s);

        if (u < 0 || u > 1) return;

        const submerge = 34 * s;
        const x = pStartX + u * d.spanX;
        const localWaterY = getWaveY(x);
        const y = (localWaterY + submerge) - Math.sin(u * Math.PI) * (d.arcH + submerge);
        const dx = d.spanX;
        const dy = -Math.cos(u * Math.PI) * Math.PI * (d.arcH + submerge);
        const angle = Math.atan2(dy, dx);

        // Trigger real water-surface splash droplets right when breaking out and splashing back under
        const exitTriggered = idx === 0 ? d.splashedOut : d.splashedOut2;
        const entryTriggered = idx === 0 ? d.splashedIn : d.splashedIn2;
        if (!exitTriggered && u >= 0.05) {
          if (idx === 0) d.splashedOut = true;
          else d.splashedOut2 = true;
          spawnWaterSplash(x, localWaterY, idx === 0 ? 12 : 9);
        }
        if (!entryTriggered && u >= 0.88) {
          if (idx === 0) d.splashedIn = true;
          else d.splashedIn2 = true;
          spawnWaterSplash(x, localWaterY, idx === 0 ? 15 : 11);
        }

        // Trailing droplets falling gracefully off the wet body while airborne
        if (isAnimated && y < localWaterY - 6 && Math.random() < 0.45) {
          sparksRef.current.push({
            x: x - Math.cos(angle) * 18 * s,
            y: y - Math.sin(angle) * 18 * s,
            vx: (Math.random() - 0.5) * 0.55,
            vy: 0.75 + Math.random() * 0.75,
            life: 0,
            maxLife: 24 + Math.random() * 14,
            r: 1.4 + Math.random() * 1.7,
            color: rimCol,
            isBubble: true,
          });
        }

        // Clip cleanly at the animated wave surface so the dolphin genuinely emerges from & plunges into water
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, 0, width, localWaterY + 3);
        ctx.clip();

        ctx.translate(x, y);
        ctx.rotate(angle);
        ctx.globalAlpha = Math.min(0.96, 0.92 * Math.max(0.55, opFactor));

        ctx.shadowColor = mPal.mid;
        ctx.shadowBlur = themeMode === 'dark' ? 10 : 4;
        ctx.fillStyle = fillCol;
        ctx.strokeStyle = rimCol;
        ctx.lineWidth = 1.15 * s;

        // Anatomically clear bottlenose dolphin silhouette:
        // slender beak (rostrum), rounded melon forehead, sickle-curved falcate dorsal fin,
        // long tapering tail stock, and sweeping crescent tail flukes
        ctx.beginPath();
        // Upper beak tip -> concave crease -> rounded melon forehead
        ctx.moveTo(39 * s, 2.2 * s);
        ctx.quadraticCurveTo(33 * s, -1.2 * s, 27.5 * s, -0.5 * s);
        ctx.bezierCurveTo(25 * s, -7.2 * s, 18 * s, -10.5 * s, 8 * s, -10.5 * s);
        // Back -> curved sickle-shaped (falcate) dorsal fin
        ctx.lineTo(2 * s, -10 * s);
        ctx.bezierCurveTo(-1 * s, -15 * s, -4.5 * s, -19.5 * s, -7.5 * s, -20.5 * s);
        ctx.bezierCurveTo(-6.2 * s, -16 * s, -6.5 * s, -12 * s, -9.5 * s, -8.5 * s);
        // Arched tail peduncle sweeping gracefully down to tail notch
        ctx.bezierCurveTo(-17 * s, -6.5 * s, -25 * s, -2.5 * s, -30.5 * s, 1.5 * s);
        // Sweeping horizontal-ish crescent tail flukes (3/4 leaping angle)
        ctx.bezierCurveTo(-34 * s, -3 * s, -39 * s, -6.5 * s, -41 * s, -6.2 * s);
        ctx.quadraticCurveTo(-37 * s, -0.5 * s, -33.5 * s, 2.2 * s); // fluke notch
        ctx.quadraticCurveTo(-37 * s, 5.2 * s, -40.5 * s, 10.2 * s);
        ctx.bezierCurveTo(-37 * s, 10.2 * s, -32.5 * s, 6.2 * s, -29.5 * s, 4.2 * s);
        // Smooth curved underside sweeping up to the lower jaw & beak tip
        ctx.bezierCurveTo(-22 * s, 6 * s, -11 * s, 8 * s, 3 * s, 8.2 * s);
        ctx.bezierCurveTo(13 * s, 8.2 * s, 22 * s, 6.8 * s, 28 * s, 3.6 * s);
        ctx.quadraticCurveTo(33.5 * s, 4.8 * s, 39 * s, 2.2 * s);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Turn off glow for crisp internal details
        ctx.shadowBlur = 0;

        // Classic countershaded pale cream/silver-blue underbelly
        ctx.save();
        ctx.clip();
        ctx.fillStyle = bellyCol;
        ctx.globalAlpha *= 0.86;
        ctx.beginPath();
        ctx.moveTo(39 * s, 2.6 * s);
        ctx.quadraticCurveTo(30 * s, 1.4 * s, 21 * s, 1.6 * s);
        ctx.bezierCurveTo(12 * s, 1.8 * s, 1 * s, 3.2 * s, -12 * s, 4.6 * s);
        ctx.quadraticCurveTo(-22 * s, 5.5 * s, -30 * s, 4.5 * s);
        ctx.lineTo(-30 * s, 12 * s);
        ctx.lineTo(40 * s, 12 * s);
        ctx.closePath();
        ctx.fill();
        ctx.restore();

        // Swept curved pectoral flipper (drawn over flank so silhouette reads immediately as dolphin)
        ctx.fillStyle = fillCol;
        ctx.strokeStyle = rimCol;
        ctx.lineWidth = 0.9 * s;
        ctx.beginPath();
        ctx.moveTo(13 * s, 3.6 * s);
        ctx.bezierCurveTo(9 * s, 8.5 * s, 4 * s, 13.8 * s, -1 * s, 14.8 * s);
        ctx.bezierCurveTo(1 * s, 10.6 * s, 3.5 * s, 6.8 * s, 6.5 * s, 4.2 * s);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Glossy sunlit arc highlight along upper back & forehead
        ctx.strokeStyle = '#ffffff';
        ctx.globalAlpha *= 0.62;
        ctx.lineWidth = 1.45 * s;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(22 * s, -5.8 * s);
        ctx.quadraticCurveTo(8 * s, -9.2 * s, -10 * s, -6.2 * s);
        ctx.stroke();

        // Tiny gentle eye & subtle dolphin smile line
        ctx.globalAlpha = Math.min(0.95, 0.92 * Math.max(0.55, opFactor));
        ctx.fillStyle = themeMode === 'dark' ? '#0f172a' : '#0b1220';
        ctx.beginPath();
        ctx.arc(21.5 * s, -1.6 * s, 1.35 * s, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = '#ffffff';
        ctx.beginPath();
        ctx.arc(21.9 * s, -2.0 * s, 0.45 * s, 0, Math.PI * 2);
        ctx.fill();

        ctx.strokeStyle = themeMode === 'dark' ? '#0f172a' : '#0b1220';
        ctx.globalAlpha *= 0.55;
        ctx.lineWidth = 0.75 * s;
        ctx.beginPath();
        ctx.moveTo(37.5 * s, 2.2 * s);
        ctx.quadraticCurveTo(31 * s, 2.8 * s, 26.5 * s, 1.4 * s);
        ctx.stroke();
        ctx.restore();

        // Tactile white foam collar right where the dolphin breaks the wave crest
        if (Math.abs(y - localWaterY) < 22 * s) {
          const proximity = 1 - Math.abs(y - localWaterY) / (22 * s);
          ctx.save();
          ctx.fillStyle = `rgba(${foamRgb}, ${(proximity * 0.72 * Math.max(0.5, opFactor)).toFixed(3)})`;
          ctx.beginPath();
          ctx.ellipse(x, localWaterY + 1, 18 * s * (0.6 + proximity * 0.5), 4.2 * s * proximity, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      });
    };

    const drawSeaRibbons = (time: number, strength: number, opFactor: number) => {
      if (strength < 0.08) return;
      const mPal = SEA_MOODS[seaMoodRef.current];
      const rgb = themeMode === 'dark' ? mPal.ribbonRgbDark : mPal.ribbonRgbLight;
      ctx.save();
      ctx.lineCap = 'round';
      for (let r = 0; r < 3; r += 1) {
        const progress = ((time * (0.011 + r * 0.0024) + r * 0.36) % 1.45) - 0.25;
        const rx = progress * width;
        const ry = height * (0.28 + r * 0.22) + Math.sin(time * 0.022 + r * 2.1) * 18;
        const len = Math.min(250, width * 0.24);
        const alpha = Math.min(0.42, strength * (themeMode === 'dark' ? 0.36 : 0.22) * Math.max(0.5, opFactor));
        const grad = ctx.createLinearGradient(rx - len, ry, rx + len * 0.6, ry);
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(0.5, `rgba(${rgb}, ${alpha.toFixed(3)})`);
        grad.addColorStop(1, `rgba(${rgb}, 0)`);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.7 + (r === 1 ? 0.8 : 0);
        ctx.beginPath();
        ctx.moveTo(rx - len, ry + 8);
        ctx.bezierCurveTo(rx - len * 0.35, ry - 20, rx + len * 0.15, ry + 20, rx + len * 0.6, ry - 6);
        ctx.stroke();
      }
      ctx.restore();
    };

    // ─── Tech Tier 4 («Серверная и Starlink») Canvas Sub-Engine ───
    const techTraces = isTechMasterpiece
      ? [
          // Orthogonal / 45° motherboard & Ethernet feeder buses originating from the bottom-right rack
          { pts: [[0.92, 0.90], [0.76, 0.90], [0.72, 0.84], [0.54, 0.84], [0.48, 0.78]], spd: 0.24, off: 0.0, bi: true },
          { pts: [[0.92, 1.0], [0.92, 0.76], [0.86, 0.70], [0.86, 0.46], [0.92, 0.40]], spd: 0.21, off: 0.34, bi: true },
          { pts: [[1.0, 0.74], [0.88, 0.74], [0.82, 0.68], [0.64, 0.68]], spd: 0.18, off: 0.62, bi: false },
          // Top-left PCB bus
          { pts: [[0.0, 0.22], [0.10, 0.22], [0.15, 0.27], [0.30, 0.27]], spd: 0.20, off: 0.15, bi: true },
          { pts: [[0.20, 0.0], [0.20, 0.12], [0.25, 0.17], [0.44, 0.17]], spd: 0.16, off: 0.48, bi: false },
          // Bottom-left balancing trace
          { pts: [[0.0, 0.82], [0.14, 0.82], [0.19, 0.77], [0.38, 0.77]], spd: 0.19, off: 0.74, bi: true },
          // Upper-right telemetry bus into signal gauge
          { pts: [[1.0, 0.22], [0.86, 0.22], [0.81, 0.27], [0.68, 0.27]], spd: 0.22, off: 0.40, bi: false },
        ]
      : [];

    const drawTechCircuitTraces = (targetCtx: CanvasRenderingContext2D, time: number, surge: number, opFactor: number) => {
      const tPal = TECH_MOODS[techMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? tPal.traceRgbDark : tPal.traceRgbLight;
      const baseAlpha = (isDark ? 0.17 : 0.14) * Math.max(0.45, opFactor) + surge * 0.11;
      targetCtx.save();
      targetCtx.lineCap = 'square';
      targetCtx.lineJoin = 'miter';

      const sampleTrace = (pts: [number, number][], segLens: number[], total: number, frac: number): [number, number] | null => {
        if (frac < 0 || frac > 1) return null;
        let rem = frac * total;
        for (let i = 0; i < segLens.length; i += 1) {
          if (rem <= segLens[i] || i === segLens.length - 1) {
            const t = segLens[i] > 0 ? Math.min(1, Math.max(0, rem / segLens[i])) : 0;
            return [
              pts[i][0] + (pts[i + 1][0] - pts[i][0]) * t,
              pts[i][1] + (pts[i + 1][1] - pts[i][1]) * t,
            ];
          }
          rem -= segLens[i];
        }
        return null;
      };

      const drawPacketDot = (
        pts: [number, number][],
        segLens: number[],
        total: number,
        frac: number,
        dir: 1 | -1,
        color: string
      ) => {
        const head = sampleTrace(pts, segLens, total, Math.min(1, Math.max(0, frac)));
        const tail = sampleTrace(pts, segLens, total, Math.min(1, Math.max(0, frac - dir * 0.085)));
        if (!head || !tail) return;
        const grad = targetCtx.createLinearGradient(tail[0], tail[1], head[0], head[1]);
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(1, color);
        targetCtx.strokeStyle = grad;
        targetCtx.lineWidth = 2.1 + surge * 0.8;
        targetCtx.beginPath();
        targetCtx.moveTo(tail[0], tail[1]);
        targetCtx.lineTo(head[0], head[1]);
        targetCtx.stroke();

        // Crisp rectangular digital packet bit at leading edge
        targetCtx.fillStyle = isDark ? '#ffffff' : tPal.glow;
        const s = 3.6 + surge * 1.4;
        targetCtx.fillRect(head[0] - s * 0.5, head[1] - s * 0.5, s, s);
      };

      techTraces.forEach((tr) => {
        const pts = tr.pts.map(([fx, fy]) => [fx * width, fy * height] as [number, number]);
        targetCtx.strokeStyle = `rgba(${rgb}, ${Math.min(0.42, baseAlpha).toFixed(3)})`;
        targetCtx.lineWidth = 1.15;
        targetCtx.beginPath();
        targetCtx.moveTo(pts[0][0], pts[0][1]);
        for (let i = 1; i < pts.length; i += 1) {
          targetCtx.lineTo(pts[i][0], pts[i][1]);
        }
        targetCtx.stroke();

        // PCB vias / solder pads (ringed endpoint pads)
        for (let i = 1; i < pts.length; i += 1) {
          const isEnd = i === pts.length - 1;
          if (isEnd) {
            targetCtx.fillStyle = isDark ? '#0f172a' : '#f8fafc';
            targetCtx.strokeStyle = `rgba(${rgb}, ${Math.min(0.75, baseAlpha * 2.4).toFixed(3)})`;
            targetCtx.lineWidth = 1.3;
            targetCtx.beginPath();
            targetCtx.arc(pts[i][0], pts[i][1], 3.1, 0, Math.PI * 2);
            targetCtx.fill();
            targetCtx.stroke();
          } else {
            targetCtx.fillStyle = `rgba(${rgb}, ${Math.min(0.55, baseAlpha * 1.8).toFixed(3)})`;
            targetCtx.beginPath();
            targetCtx.arc(pts[i][0], pts[i][1], 1.7, 0, Math.PI * 2);
            targetCtx.fill();
          }
        }

        let total = 0;
        const segLens: number[] = [];
        for (let i = 1; i < pts.length; i += 1) {
          const d = Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
          segLens.push(d);
          total += d;
        }
        if (total < 12) return;
        const txFrac = ((time * tr.spd * 0.0085 * (1 + surge * 1.65) + tr.off) % 1.2) - 0.1;
        if (txFrac >= 0 && txFrac <= 1) {
          drawPacketDot(pts, segLens, total, txFrac, 1, tPal.core);
        }
        if (tr.bi) {
          const rxFrac = 1 - (((time * tr.spd * 0.0072 * (1 + surge * 1.55) + tr.off + 0.52) % 1.2) - 0.1);
          if (rxFrac >= 0 && rxFrac <= 1) {
            drawPacketDot(pts, segLens, total, rxFrac, -1, tPal.accent);
          }
        }
      });

      targetCtx.restore();
    };

    const drawTechMeshLinks = (surge: number, opFactor: number) => {
      const tPal = TECH_MOODS[techMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? tPal.meshRgbDark : tPal.meshRgbLight;
      const maxDist = width < 640 ? 96 : 138;
      const maxDistSq = maxDist * maxDist;
      const ptr = pointerRef.current;

      ctx.save();
      ctx.lineWidth = 0.85;
      for (let i = 0; i < particles.length; i += 1) {
        const a = particles[i];
        if (a.kind !== 'hex' && a.kind !== 'dot') continue;
        for (let j = i + 1; j < particles.length; j += 1) {
          const b = particles[j];
          if (b.kind !== 'hex' && b.kind !== 'dot') continue;
          const dx = a.x - b.x;
          const dy = a.y - b.y;
          const dSq = dx * dx + dy * dy;
          if (dSq > maxDistSq) continue;
          const ratio = 1 - Math.sqrt(dSq) / maxDist;
          const alpha = ratio * ((isDark ? 0.20 : 0.14) * Math.max(0.42, opFactor) + surge * 0.16);
          if (alpha < 0.015) continue;
          ctx.strokeStyle = `rgba(${rgb}, ${Math.min(0.42, alpha).toFixed(3)})`;
          ctx.beginPath();
          ctx.moveTo(a.x, a.y);
          ctx.lineTo(b.x, b.y);
          ctx.stroke();
        }
        if (isInteractive && ptr.active) {
          const pDist = Math.hypot(a.x - ptr.x, a.y - ptr.y);
          if (pDist < 155) {
            const pAlpha = (1 - pDist / 155) * (isDark ? 0.36 : 0.26) * Math.max(0.45, opFactor);
            ctx.strokeStyle = `rgba(${rgb}, ${pAlpha.toFixed(3)})`;
            ctx.beginPath();
            ctx.moveTo(a.x, a.y);
            ctx.lineTo(ptr.x, ptr.y);
            ctx.stroke();
          }
        }
      }
      ctx.restore();
    };

    // Crisp straight orthogonal packet bursts during traffic surges (zero wavy wind ribbons!)
    const drawTechBusPulses = (time: number, strength: number, opFactor: number) => {
      if (strength < 0.06) return;
      const tPal = TECH_MOODS[techMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? tPal.traceRgbDark : tPal.traceRgbLight;
      ctx.save();
      ctx.lineCap = 'square';
      const lanes = [
        { y: height * 0.20, dir: 1, spd: 0.022, off: 0.05 },
        { y: height * 0.56, dir: -1, spd: 0.026, off: 0.42 },
        { y: height * 0.80, dir: -1, spd: 0.030, off: 0.72 },
      ];
      lanes.forEach((ln) => {
        const raw = (time * ln.spd + ln.off) % 1.35;
        const p = ln.dir === 1 ? raw - 0.15 : 1.15 - raw;
        const xHead = p * width;
        const len = Math.min(180, width * 0.17) * ln.dir;
        const alpha = Math.min(0.62, strength * (isDark ? 0.52 : 0.36) * Math.max(0.45, opFactor));
        const grad = ctx.createLinearGradient(xHead - len, ln.y, xHead, ln.y);
        grad.addColorStop(0, `rgba(${rgb}, 0)`);
        grad.addColorStop(0.7, `rgba(${rgb}, ${alpha.toFixed(3)})`);
        grad.addColorStop(1, isDark ? '#ffffff' : tPal.glow);
        ctx.strokeStyle = grad;
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(xHead - len, ln.y);
        ctx.lineTo(xHead, ln.y);
        ctx.stroke();

        // Crisp segmented packet head ticks
        ctx.fillStyle = isDark ? tPal.core : tPal.glow;
        ctx.fillRect(xHead - 3, ln.y - 2, 6, 4);
        ctx.fillStyle = tPal.accent;
        ctx.fillRect(xHead - len * 0.18 - 2, ln.y - 1.5, 4, 3);
      });
      ctx.restore();
    };

    const drawTechPingWave = (dt: number, spd: number, opFactor: number) => {
      const pw = techPulseRef.current;
      if (!pw.active) return;
      const tPal = TECH_MOODS[techMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? tPal.traceRgbDark : tPal.traceRgbLight;
      pw.radius += (13.5 + (pw.maxRadius - pw.radius) * 0.016) * dt * spd;
      const t = pw.radius / pw.maxRadius;
      pw.alpha = Math.max(0, 1 - t);
      if (pw.radius >= pw.maxRadius || pw.alpha <= 0.01) {
        pw.active = false;
        return;
      }

      ctx.save();
      const ringAlpha = pw.alpha * (isDark ? 0.56 : 0.44) * Math.max(0.45, opFactor);
      ctx.strokeStyle = `rgba(${rgb}, ${ringAlpha.toFixed(3)})`;
      ctx.lineWidth = 1.75;
      ctx.setLineDash([10, 8]);
      ctx.beginPath();
      ctx.arc(pw.x, pw.y, pw.radius, 0, Math.PI * 2);
      ctx.stroke();
      ctx.setLineDash([]);
      if (pw.radius > 48) {
        ctx.strokeStyle = `rgba(${rgb}, ${(ringAlpha * 0.42).toFixed(3)})`;
        ctx.lineWidth = 1.05;
        ctx.beginPath();
        ctx.arc(pw.x, pw.y, pw.radius - 36, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    };

    // Real Starlink LEO Satellite Train crossing overhead + active laser/RF uplink lock to the dish!
    const drawStarlinkTrain = (time: number, dt: number, spd: number, opFactor: number) => {
      const sat = techSatRef.current;
      if (!sat.active) {
        sat.cooldown -= dt * spd;
        if (sat.cooldown <= 0) {
          launchStarlinkTrain();
          sat.cooldown = 440 + Math.random() * 320;
        }
        return;
      }

      sat.progress += 0.0020 * dt * spd;
      if (sat.progress >= 1.28) {
        sat.active = false;
        sat.cooldown = 420 + Math.random() * 300;
        return;
      }

      const tPal = TECH_MOODS[techMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? tPal.traceRgbDark : tPal.traceRgbLight;
      const dish = {
        x: width - (width < 640 ? 88 : 106),
        y: height - (width < 640 ? 132 : 148),
      };

      const count = width < 640 ? 7 : 9;
      const spacing = width < 640 ? 0.068 : 0.048;
      const satPositions: { x: number; y: number }[] = [];

      ctx.save();
      // Subtle dotted LEO orbital ground-track guide line
      ctx.strokeStyle = `rgba(${rgb}, ${((isDark ? 0.14 : 0.11) * Math.max(0.5, opFactor)).toFixed(3)})`;
      ctx.lineWidth = 0.85;
      ctx.setLineDash([4, 7]);
      ctx.beginPath();
      ctx.moveTo(sat.startX, sat.startY);
      ctx.lineTo(sat.endX, sat.endY);
      ctx.stroke();
      ctx.setLineDash([]);

      for (let i = 0; i < count; i += 1) {
        const p = sat.progress - i * spacing;
        if (p < -0.02 || p > 1.02) continue;
        const sx = sat.startX + (sat.endX - sat.startX) * p;
        const sy = sat.startY + (sat.endY - sat.startY) * p;
        satPositions.push({ x: sx, y: sy });

        const fade = Math.min(1, Math.min(p + 0.02, 1.02 - p) * 6);
        const alpha = Math.max(0, fade * (isDark ? 0.94 : 0.82) * Math.max(0.55, opFactor));

        // Tiny authentic flat-panel Starlink solar wing gleam
        ctx.save();
        ctx.translate(sx, sy);
        ctx.rotate(Math.atan2(sat.endY - sat.startY, sat.endX - sat.startX));
        ctx.globalAlpha = alpha * (isDark ? 0.56 : 0.78);
        ctx.fillStyle = isDark ? tPal.mid : tPal.glow;
        ctx.fillRect(-7, -1.0, 14, 2.0);
        ctx.globalAlpha = alpha;
        // Soft sunlit specular glint (dark) or crisp tracking halo (light)
        ctx.fillStyle = isDark ? `rgba(${rgb}, 0.28)` : `rgba(${rgb}, 0.18)`;
        ctx.beginPath();
        ctx.arc(0, 0, isDark ? 5.2 : 4.8, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = isDark ? '#ffffff' : '#0f172a';
        ctx.beginPath();
        ctx.arc(0, 0, i === 0 ? 2.7 : 2.1, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }

      // Active uplink/downlink lock between the flat Starlink dish & nearest overhead satellite!
      if (satPositions.length > 0) {
        const visible = satPositions
          .filter((pt) => pt.x > 40 && pt.x < width - 20 && pt.y > 20 && pt.y < height * 0.55)
          .sort((a, b) => Math.hypot(a.x - dish.x, a.y - dish.y) - Math.hypot(b.x - dish.x, b.y - dish.y));

        visible.slice(0, 2).forEach((target, rank) => {
          const isPrimary = rank === 0;
          const beamAlpha = (isPrimary ? (isDark ? 0.46 : 0.58) : (isDark ? 0.16 : 0.22)) * Math.max(0.55, opFactor);
          const grad = ctx.createLinearGradient(dish.x, dish.y, target.x, target.y);
          grad.addColorStop(0, `rgba(${rgb}, ${beamAlpha.toFixed(3)})`);
          grad.addColorStop(0.5, `rgba(${rgb}, ${(beamAlpha * 0.55).toFixed(3)})`);
          grad.addColorStop(1, `rgba(${rgb}, ${(beamAlpha * 0.9).toFixed(3)})`);
          ctx.strokeStyle = grad;
          ctx.lineWidth = isPrimary ? 1.45 : 0.9;
          ctx.setLineDash(isPrimary ? [6, 5] : [3, 6]);
          ctx.beginPath();
          ctx.moveTo(dish.x, dish.y);
          ctx.lineTo(target.x, target.y);
          ctx.stroke();
          ctx.setLineDash([]);

          if (isPrimary) {
            // Crisp TX packet flying UP from dish -> satellite, and RX ack flying DOWN!
            const txT = (time * 0.032) % 1;
            const rxT = 1 - ((time * 0.028 + 0.5) % 1);
            const txx = dish.x + (target.x - dish.x) * txT;
            const txy = dish.y + (target.y - dish.y) * txT;
            const rxx = dish.x + (target.x - dish.x) * rxT;
            const rxy = dish.y + (target.y - dish.y) * rxT;

            ctx.fillStyle = isDark ? '#ffffff' : tPal.glow;
            ctx.beginPath();
            ctx.arc(txx, txy, 2.5, 0, Math.PI * 2);
            ctx.fill();

            ctx.fillStyle = tPal.accent;
            ctx.beginPath();
            ctx.arc(rxx, rxy, 2.1, 0, Math.PI * 2);
            ctx.fill();

            // Subtle target lock bracket around active satellite
            ctx.strokeStyle = `rgba(${rgb}, ${(beamAlpha * 1.1).toFixed(3)})`;
            ctx.lineWidth = 1;
            ctx.beginPath();
            ctx.arc(target.x, target.y, 7.5 + Math.sin(time * 0.14) * 1.5, 0, Math.PI * 2);
            ctx.stroke();
          }
        });
      }

      ctx.restore();
    };

    const drawBotanicalMist = (targetCtx: CanvasRenderingContext2D, time: number, surge: number, opFactor: number) => {
      const pal = BOTANICAL_MOODS[botMoodRef.current];
      const mistRgb = themeMode === 'dark' ? pal.mistRgbDark : pal.mistRgbLight;
      const tMist = time * 0.008;
      const boost = 1 + surge * 0.45;
      [
        { yOff: 92, amp: 13, freq: 0.0041, spd: 0.42, a: themeMode === 'dark' ? 0.12 : 0.07 },
        { yOff: 46, amp: 9, freq: 0.0064, spd: -0.34, a: themeMode === 'dark' ? 0.16 : 0.09 },
      ].forEach((band, bIdx) => {
        const topY = height - band.yOff - band.amp * 2;
        const grad = targetCtx.createLinearGradient(0, topY, 0, height);
        grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
        grad.addColorStop(0.58, `rgba(${mistRgb}, ${Math.min(0.42, band.a * boost * opFactor).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${mistRgb}, ${Math.min(0.52, band.a * 1.38 * boost * opFactor).toFixed(3)})`);
        targetCtx.fillStyle = grad;
        targetCtx.beginPath();
        targetCtx.moveTo(0, height);
        for (let x = 0; x <= width + 40; x += 40) {
          const y =
            height -
            band.yOff +
            Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.8) * band.amp +
            Math.cos(x * band.freq * 0.55 - tMist * band.spd * 0.65) * band.amp * 0.42;
          targetCtx.lineTo(x, y);
        }
        targetCtx.lineTo(width, height);
        targetCtx.closePath();
        targetCtx.fill();
      });
    };

    const drawBotanicalDewMist = (dt: number, spd: number, opFactor: number) => {
      if (botMistTimerRef.current <= 0) return;
      botMistTimerRef.current = Math.max(0, botMistTimerRef.current - 0.0068 * dt * spd);
      const isDark = themeMode === 'dark';
      const pal = BOTANICAL_MOODS[botMoodRef.current];
      const dropColor = isDark ? pal.core : pal.glow;
      const fade = Math.min(1, botMistTimerRef.current * 2.2) * Math.max(0.42, opFactor);
      ctx.save();
      ctx.strokeStyle = dropColor;
      ctx.lineCap = 'round';
      botDewDropsRef.current.forEach((d) => {
        d.x += d.vx * dt * spd;
        d.y += d.vy * dt * spd;
        if (d.y > height + 20) {
          d.y = -20 - Math.random() * 80;
          d.x = Math.random() * (width + 60);
        }
        ctx.globalAlpha = d.a * fade * (isDark ? 0.72 : 0.48);
        ctx.lineWidth = isDark ? 1.2 : 1.0;
        ctx.beginPath();
        ctx.moveTo(d.x, d.y);
        ctx.lineTo(d.x + d.vx * 3.1, d.y + d.len);
        ctx.stroke();

        // tiny dewdrop head glint
        ctx.globalAlpha = d.a * fade * (isDark ? 0.92 : 0.65);
        ctx.fillStyle = isDark ? '#ffffff' : pal.mid;
        ctx.beginPath();
        ctx.arc(d.x + d.vx * 3.1, d.y + d.len, 1.35, 0, Math.PI * 2);
        ctx.fill();
      });
      ctx.restore();
    };

    const drawHummingbird = (time: number, dt: number, spd: number, opFactor: number) => {
      const hb = hummingbirdRef.current;
      if (!hb.active) {
        if (!isAnimated) return;
        hb.cooldown -= dt * spd;
        if (hb.cooldown <= 0) {
          const fromRight = Math.random() < 0.3;
          const hoverX = Math.max(120, Math.min(width - 110, width * (width < 640 ? 0.56 : 0.68 + Math.random() * 0.14)));
          const hoverY = Math.max(120, Math.min(height - 190, height * (0.24 + Math.random() * 0.18)));
          hb.active = true;
          hb.progress = 0;
          hb.fromRight = fromRight;
          hb.startX = fromRight ? width + 70 : -70;
          hb.startY = hoverY + (Math.random() - 0.5) * 90;
          hb.hoverX = hoverX;
          hb.hoverY = hoverY;
          hb.endX = fromRight ? -80 : width + 80;
          hb.endY = Math.max(96, hoverY - 60 - Math.random() * 55);
          hb.cooldown = 460 + Math.random() * 360;
        }
        return;
      }

      hb.progress += 0.0029 * dt * spd;
      hb.wingPhase += 1.15 * dt * spd;
      if (hb.progress >= 1) {
        hb.active = false;
        return;
      }

      const t = hb.progress;
      let bx = hb.hoverX;
      let by = hb.hoverY;
      let tilt = -0.18;
      if (t < 0.36) {
        // Swift curved dart in to hover point (ease-out cubic)
        const u = 1 - Math.pow(1 - t / 0.36, 3);
        bx = hb.startX + (hb.hoverX - hb.startX) * u;
        by = hb.startY + (hb.hoverY - hb.startY) * u - Math.sin(u * Math.PI) * 28;
        tilt = (1 - u) * -0.05 + u * -0.34;
      } else if (t <= 0.68) {
        // Delicate shimmering hover with gentle vertical figure-eight bob
        const u = (t - 0.36) / 0.32;
        bx = hb.hoverX + Math.sin(u * Math.PI * 2) * 8;
        by = hb.hoverY + Math.sin(u * Math.PI * 4) * 5;
        tilt = -0.34 + Math.sin(time * 0.08) * 0.06;
      } else {
        // Rapid upward zip away (ease-in cubic)
        const u = Math.pow((t - 0.68) / 0.32, 2.2);
        bx = hb.hoverX + (hb.endX - hb.hoverX) * u;
        by = hb.hoverY + (hb.endY - hb.hoverY) * u - Math.sin(u * Math.PI) * 18;
        tilt = -0.34 * (1 - u) + -0.08 * u;
      }

      // Tiny iridescent sparkle dust behind hovering hummingbird
      if (isAnimated && Math.random() < (t >= 0.36 && t <= 0.68 ? 0.45 : 0.65)) {
        const pal = BOTANICAL_MOODS[botMoodRef.current].sparkColors;
        sparksRef.current.push({
          x: bx + (Math.random() - 0.5) * 10,
          y: by + (Math.random() - 0.5) * 8,
          vx: (hb.fromRight ? 0.35 : -0.35) + (Math.random() - 0.5) * 0.3,
          vy: 0.1 + Math.random() * 0.25,
          life: 0,
          maxLife: 24 + Math.random() * 18,
          r: 1.0 + Math.random() * 1.4,
          color: pal[Math.floor(Math.random() * pal.length)],
        });
      }

      const pal = BOTANICAL_MOODS[botMoodRef.current];
      const isDark = themeMode === 'dark';
      const facing = hb.fromRight ? -1 : 1;
      const scale = width < 640 ? 0.92 : 1.18;
      const alpha = Math.min(1, Math.max(0.55, opFactor * 1.1));
      const flap = Math.sin(hb.wingPhase);
      const wingY = -20 + Math.abs(flap) * 14;
      const wingY2 = -13 + Math.abs(Math.sin(hb.wingPhase + 0.9)) * 12;

      ctx.save();
      ctx.translate(bx, by);
      ctx.scale(facing * scale, scale);
      ctx.rotate(tilt);
      ctx.globalAlpha = alpha;

      // Soft ambient glow behind jewel bird
      const glow = ctx.createRadialGradient(0, 0, 2, 0, 0, 34);
      glow.addColorStop(0, isDark ? `${pal.mid}55` : `${pal.mid}26`);
      glow.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(0, 0, 34, 0, Math.PI * 2);
      ctx.fill();

      // Shimmering blurred rapid wingbeat arcs (back & front wing)
      ctx.fillStyle = isDark ? 'rgba(236, 254, 255, 0.34)' : 'rgba(15, 118, 110, 0.24)';
      ctx.strokeStyle = isDark ? pal.core : pal.glow;
      ctx.lineWidth = 0.7;
      ctx.beginPath();
      ctx.moveTo(-2, -3);
      ctx.quadraticCurveTo(-18, wingY2 - 6, -24, wingY2 + 2);
      ctx.quadraticCurveTo(-12, wingY2 + 12, -1, 1);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      ctx.fillStyle = isDark ? 'rgba(255, 255, 255, 0.44)' : 'rgba(16, 185, 129, 0.30)';
      ctx.beginPath();
      ctx.moveTo(0, -3);
      ctx.quadraticCurveTo(-12, wingY - 8, -22, wingY + 4);
      ctx.quadraticCurveTo(-8, wingY + 14, 2, 2);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Forked iridescent tail fan (subtle flick during hover)
      const tailFlick = Math.sin(time * 0.14) * 2.5;
      ctx.fillStyle = isDark ? pal.leafDark : '#064e3b';
      ctx.beginPath();
      ctx.moveTo(-8, 2);
      ctx.lineTo(-22, 6 + tailFlick);
      ctx.lineTo(-19, 12 + tailFlick);
      ctx.lineTo(-6, 5);
      ctx.closePath();
      ctx.fill();

      // Streamlined emerald body
      ctx.fillStyle = isDark ? pal.birdBody : '#047857';
      ctx.beginPath();
      ctx.ellipse(-1, 0, 11.5, 5.8, -0.1, 0, Math.PI * 2);
      ctx.fill();

      // Pale underbelly sheen
      ctx.fillStyle = isDark ? 'rgba(236, 254, 255, 0.52)' : 'rgba(209, 250, 229, 0.72)';
      ctx.beginPath();
      ctx.ellipse(0, 3.0, 8.2, 2.5, -0.05, 0, Math.PI * 2);
      ctx.fill();

      // Jewel-toned head
      ctx.fillStyle = isDark ? pal.birdBody : '#065f46';
      ctx.beginPath();
      ctx.arc(9.5, -3.5, 4.6, 0, Math.PI * 2);
      ctx.fill();

      // Iridescent gorget throat patch
      ctx.fillStyle = pal.birdThroat;
      ctx.beginPath();
      ctx.ellipse(9.6, -0.2, 3.8, 2.6, 0.2, 0, Math.PI * 2);
      ctx.fill();

      // Slender needle beak
      ctx.strokeStyle = isDark ? '#e2e8f0' : '#0f172a';
      ctx.lineWidth = 1.45;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(13.5, -3.8);
      ctx.lineTo(27, -5.2);
      ctx.stroke();

      // Tiny bright dark eye with specular dot
      ctx.fillStyle = '#0f172a';
      ctx.beginPath();
      ctx.arc(10.8, -4.4, 1.05, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#ffffff';
      ctx.beginPath();
      ctx.arc(11.1, -4.7, 0.38, 0, Math.PI * 2);
      ctx.fill();

      ctx.restore();
    };

    const runeGlyphCount = isRunesMasterpiece ? Math.round((width < 640 ? 11 : 20) * safeDensity) : 0;
    const runeGlyphs = Array.from({ length: runeGlyphCount }, (_, i) => ({
      char: ELDER_FUTHARK[(i * 3) % ELDER_FUTHARK.length],
      x: Math.random() * width,
      y: Math.random() * height,
      vy: 0.24 + Math.random() * 0.34,
      vx: (Math.random() - 0.5) * 0.14,
      size: (width < 640 ? 14 : 18) + Math.random() * (width < 640 ? 9 : 13),
      phase: Math.random() * Math.PI * 2,
      driftPhase: Math.random() * Math.PI * 2,
      alpha: 0.36 + Math.random() * 0.44,
    }));
    const runeEmberCount = isRunesMasterpiece ? Math.round((width < 640 ? 12 : 24) * safeDensity) : 0;
    const runeEmbers = Array.from({ length: runeEmberCount }, () => ({
      x: Math.random() * width,
      y: Math.random() * height,
      vy: 0.45 + Math.random() * 0.72,
      r: 1.1 + Math.random() * 2.0,
      phase: Math.random() * Math.PI * 2,
      alpha: 0.38 + Math.random() * 0.52,
    }));

    const drawRuneCircleMist = (targetCtx: CanvasRenderingContext2D, time: number, surge: number, opFactor: number) => {
      const pal = RUNE_MOODS[runeMoodRef.current];
      const mistRgb = themeMode === 'dark' ? pal.mistRgbDark : pal.mistRgbLight;
      const tMist = time * 0.008;
      const boost = 1 + surge * 0.5;
      const isDark = themeMode === 'dark';

      // Subtle slowly rotating carved Elder Futhark ring peeking behind lower cards
      if (width >= 640) {
        const cx = width * 0.54;
        const cy = height - 42;
        const ringR = Math.min(310, width * 0.26);
        targetCtx.save();
        targetCtx.translate(cx, cy);
        targetCtx.rotate(time * 0.0016);
        targetCtx.strokeStyle = `rgba(${isDark ? pal.runeRgbDark : pal.runeRgbLight}, ${(Math.min(0.28, (isDark ? 0.14 : 0.11) * boost * opFactor)).toFixed(3)})`;
        targetCtx.lineWidth = 1.25;
        targetCtx.setLineDash([7, 7]);
        targetCtx.beginPath();
        targetCtx.arc(0, 0, ringR, 0, Math.PI * 2);
        targetCtx.stroke();
        targetCtx.setLineDash([]);
        targetCtx.lineWidth = 0.8;
        targetCtx.beginPath();
        targetCtx.arc(0, 0, ringR * 0.82, 0, Math.PI * 2);
        targetCtx.stroke();
        targetCtx.restore();
      }

      // Low rolling basalt stone mist along bottom edge
      [
        { yOff: 90, amp: 12, freq: 0.0040, spd: 0.38, a: isDark ? 0.12 : 0.07 },
        { yOff: 44, amp: 8, freq: 0.0062, spd: -0.32, a: isDark ? 0.16 : 0.09 },
      ].forEach((band, bIdx) => {
        const topY = height - band.yOff - band.amp * 2;
        const grad = targetCtx.createLinearGradient(0, topY, 0, height);
        grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
        grad.addColorStop(0.58, `rgba(${mistRgb}, ${Math.min(0.40, band.a * boost * opFactor).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${mistRgb}, ${Math.min(0.50, band.a * 1.38 * boost * opFactor).toFixed(3)})`);
        targetCtx.fillStyle = grad;
        targetCtx.beginPath();
        targetCtx.moveTo(0, height);
        for (let x = 0; x <= width + 40; x += 40) {
          const y =
            height -
            band.yOff +
            Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.7) * band.amp +
            Math.cos(x * band.freq * 0.55 - tMist * band.spd * 0.65) * band.amp * 0.4;
          targetCtx.lineTo(x, y);
        }
        targetCtx.lineTo(width, height);
        targetCtx.closePath();
        targetCtx.fill();
      });
    };

    const drawFloatingRunes = (time: number, dt: number, spd: number, surge: number, opFactor: number) => {
      const pal = RUNE_MOODS[runeMoodRef.current];
      const isDark = themeMode === 'dark';
      const runeRgb = isDark ? pal.runeRgbDark : pal.runeRgbLight;
      const boost = 1 + surge * 0.65;
      const ptr = pointerRef.current;

      ctx.save();
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';

      runeGlyphs.forEach((g) => {
        g.y -= g.vy * (1 + surge * 0.6) * dt * spd;
        g.x += (g.vx + Math.sin(time * 0.014 + g.driftPhase) * 0.22) * dt * spd;

        if (isInteractive && ptr.active) {
          const dx = g.x - ptr.x;
          const dy = g.y - ptr.y;
          const distSq = dx * dx + dy * dy;
          if (distSq < 115 * 115 && distSq > 1) {
            const d = Math.sqrt(distSq);
            const push = ((115 - d) / 115) * 0.85;
            g.x += (dx / d) * push;
            g.y += (dy / d) * push * 0.6;
          }
        }

        if (g.y < -36) {
          g.y = height + 30;
          g.x = Math.random() * width;
          g.char = ELDER_FUTHARK[Math.floor(Math.random() * ELDER_FUTHARK.length)];
        }
        if (g.x < -30) g.x = width + 24;
        if (g.x > width + 30) g.x = -24;

        const twinkle = 0.48 + 0.52 * Math.sin(time * 0.028 + g.phase);
        const alpha = Math.min(0.95, g.alpha * twinkle * boost * Math.max(0.45, opFactor));
        ctx.font = `600 ${g.size.toFixed(0)}px ui-serif, Georgia, serif`;

        // Soft carved aura halo behind each floating glyph
        ctx.fillStyle = `rgba(${runeRgb}, ${(alpha * (isDark ? 0.26 : 0.12)).toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(g.x, g.y, g.size * 0.82, 0, Math.PI * 2);
        ctx.fill();

        // Crisp carved rune symbol
        ctx.fillStyle = isDark ? `rgba(${runeRgb}, ${alpha.toFixed(3)})` : `rgba(${runeRgb}, ${Math.min(0.88, alpha * 1.1).toFixed(3)})`;
        ctx.fillText(g.char, g.x, g.y);
      });

      // Rising warm brazier ember motes
      runeEmbers.forEach((em) => {
        em.y -= em.vy * (1 + surge * 0.75) * dt * spd;
        em.x += Math.sin(time * 0.026 + em.phase) * 0.36 * dt * spd;
        if (em.y < -16) {
          em.y = height + 12;
          em.x = Math.random() * width;
        }
        const flicker = 0.42 + 0.58 * Math.sin(time * 0.08 + em.phase);
        const a = Math.min(0.92, em.alpha * flicker * boost * Math.max(0.42, opFactor));
        ctx.fillStyle = `rgba(${runeRgb}, ${(a * 0.34).toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(em.x, em.y, em.r * 3.1, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = isDark ? pal.core : pal.glow;
        ctx.globalAlpha = a;
        ctx.beginPath();
        ctx.arc(em.x, em.y, em.r * 0.82, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      });

      ctx.restore();
    };

    const drawRunePulseWave = (dt: number, spd: number, opFactor: number) => {
      const pulse = runePulseRef.current;
      if (!pulse.active) return;
      pulse.radius += 11.5 * dt * spd;
      pulse.alpha = Math.max(0, 1 - pulse.radius / pulse.maxRadius);
      if (pulse.alpha <= 0.01) {
        pulse.active = false;
        return;
      }
      const pal = RUNE_MOODS[runeMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? pal.runeRgbDark : pal.runeRgbLight;
      ctx.save();
      ctx.setLineDash([12, 8]);
      ctx.strokeStyle = `rgba(${rgb}, ${(pulse.alpha * (isDark ? 0.55 : 0.42) * Math.max(0.45, opFactor)).toFixed(3)})`;
      ctx.lineWidth = 2.0;
      ctx.beginPath();
      ctx.arc(pulse.x, pulse.y, pulse.radius, 0, Math.PI * 2);
      ctx.stroke();

      if (pulse.radius > 44) {
        ctx.setLineDash([]);
        ctx.strokeStyle = `rgba(${rgb}, ${(pulse.alpha * 0.24 * opFactor).toFixed(3)})`;
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        ctx.arc(pulse.x, pulse.y, pulse.radius - 38, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    };

    const drawNordicRavens = (time: number, dt: number, spd: number, opFactor: number) => {
      const rv = ravensRef.current;
      if (!rv.active) {
        if (!isAnimated) return;
        rv.cooldown -= dt * spd;
        if (rv.cooldown <= 0) {
          const fromRight = Math.random() < 0.35;
          const startY = Math.max(105, height * (0.20 + Math.random() * 0.16));
          rv.active = true;
          rv.progress = 0;
          rv.fromRight = fromRight;
          rv.startX = fromRight ? width + 120 : -120;
          rv.startY = startY;
          rv.endX = fromRight ? -130 : width + 130;
          rv.endY = Math.max(82, startY - 40 - Math.random() * 48);
          rv.cooldown = 480 + Math.random() * 380;
        }
        return;
      }

      rv.progress += 0.0024 * dt * spd;
      rv.wingPhase += 0.16 * dt * spd;
      if (rv.progress >= 1) {
        rv.active = false;
        return;
      }

      const pal = RUNE_MOODS[runeMoodRef.current];
      const isDark = themeMode === 'dark';
      const facing = rv.fromRight ? -1 : 1;
      const baseScale = width < 640 ? 0.78 : 1.04;

      // Huginn (lead) & Muninn (trailing slightly behind & lower)
      const pair = [
        { lag: 0, dy: 0, sc: baseScale, phaseOff: 0 },
        { lag: -0.055, dy: 26, sc: baseScale * 0.84, phaseOff: 1.9 },
      ];

      pair.forEach((b) => {
        const t = rv.progress + b.lag;
        if (t < -0.05 || t > 1.06) return;
        const bx = rv.startX + (rv.endX - rv.startX) * t;
        const by = rv.startY + (rv.endY - rv.startY) * t + Math.sin(t * Math.PI * 2 + b.phaseOff) * 18 + b.dy;
        const flap = Math.sin(rv.wingPhase + b.phaseOff);
        const wingLift = flap * 16;

        // Subtle glowing rune-mote wake behind lead raven
        if (isAnimated && b.lag === 0 && Math.random() < 0.35) {
          sparksRef.current.push({
            x: bx - facing * 14,
            y: by + (Math.random() - 0.5) * 8,
            vx: -facing * 0.25,
            vy: 0.12 + Math.random() * 0.18,
            life: 0,
            maxLife: 28 + Math.random() * 16,
            r: 1.0 + Math.random() * 1.4,
            color: pal.sparkColors[Math.floor(Math.random() * pal.sparkColors.length)],
          });
        }

        ctx.save();
        ctx.translate(bx, by);
        ctx.scale(facing * b.sc, b.sc);
        ctx.globalAlpha = Math.min(1, Math.max(0.55, opFactor * 1.1));

        // Soft mood aura behind dark raven in dark mode for crisp separation
        if (isDark) {
          const glow = ctx.createRadialGradient(0, 0, 2, 0, 0, 32);
          glow.addColorStop(0, `${pal.mid}36`);
          glow.addColorStop(1, 'rgba(0,0,0,0)');
          ctx.fillStyle = glow;
          ctx.beginPath();
          ctx.arc(0, 0, 32, 0, Math.PI * 2);
          ctx.fill();
        }

        const bodyFill = isDark ? '#0b0f19' : '#0f172a';
        const rimStroke = isDark ? pal.accent : '#334155';

        // Back wing
        ctx.fillStyle = bodyFill;
        ctx.strokeStyle = rimStroke;
        ctx.lineWidth = isDark ? 0.9 : 0.6;
        ctx.beginPath();
        ctx.moveTo(-2, -1);
        ctx.quadraticCurveTo(-12, -18 - wingLift * 0.75, -24, -10 - wingLift * 0.9);
        ctx.quadraticCurveTo(-14, -4 - wingLift * 0.4, -8, 2);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Streamlined raven body & wedged tail
        ctx.beginPath();
        ctx.moveTo(-20, 4);
        ctx.lineTo(-10, -2);
        ctx.quadraticCurveTo(4, -5, 13, -1);
        ctx.lineTo(22, -2); // stout beak
        ctx.lineTo(13, 2);
        ctx.quadraticCurveTo(2, 6, -10, 4);
        ctx.lineTo(-22, 8);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Swept front wing with feathered contour
        ctx.beginPath();
        ctx.moveTo(-1, -1);
        ctx.quadraticCurveTo(-10, -20 + wingLift, -26, -8 + wingLift * 1.15);
        ctx.quadraticCurveTo(-14, -2 + wingLift * 0.55, -7, 3);
        ctx.closePath();
        ctx.fill();
        ctx.stroke();

        // Subtle glowing eye speck
        ctx.fillStyle = pal.core;
        ctx.beginPath();
        ctx.arc(11.5, -1.2, 0.95, 0, Math.PI * 2);
        ctx.fill();

        ctx.restore();
      });
    };

    const slavicSparkCount = isSlavicMasterpiece ? Math.round((width < 640 ? 18 : 34) * safeDensity) : 0;
    const slavicMotes = Array.from({ length: slavicSparkCount }, (_, i) => ({
      x: Math.random() * width,
      y: Math.random() * height,
      vy: 0.28 + Math.random() * 0.48,
      vx: (Math.random() - 0.5) * 0.16,
      r: (width < 640 ? 2.2 : 2.8) + Math.random() * 3.0,
      phase: Math.random() * Math.PI * 2,
      driftPhase: Math.random() * Math.PI * 2,
      isDiamond: i % 3 === 0,
      alpha: 0.40 + Math.random() * 0.48,
    }));

    const drawSlavicMist = (targetCtx: CanvasRenderingContext2D, time: number, surge: number, opFactor: number) => {
      const pal = SLAVIC_MOODS[slavicMoodRef.current];
      const mistRgb = themeMode === 'dark' ? pal.mistRgbDark : pal.mistRgbLight;
      const sparkRgb = themeMode === 'dark' ? pal.sparkRgbDark : pal.sparkRgbLight;
      const isDark = themeMode === 'dark';
      const boost = 1 + surge * 0.5;
      const tMist = time * 0.008;

      // Subtle slowly rotating octagonal Alatyr star behind lower cards
      if (width >= 640) {
        const cx = width * 0.55;
        const cy = height - 48;
        const half = Math.min(185, width * 0.16);
        targetCtx.save();
        targetCtx.translate(cx, cy);
        targetCtx.rotate(time * 0.0014);
        targetCtx.strokeStyle = `rgba(${sparkRgb}, ${(Math.min(0.24, (isDark ? 0.12 : 0.09) * boost * opFactor)).toFixed(3)})`;
        targetCtx.lineWidth = 1.2;
        targetCtx.strokeRect(-half, -half, half * 2, half * 2);
        targetCtx.rotate(Math.PI / 4);
        targetCtx.strokeRect(-half, -half, half * 2, half * 2);
        targetCtx.restore();
      }

      // Soft rolling meadow-river mist bands along bottom edge
      [
        { yOff: 90, amp: 12, freq: 0.0041, spd: 0.38, a: isDark ? 0.12 : 0.07 },
        { yOff: 44, amp: 8, freq: 0.0063, spd: -0.32, a: isDark ? 0.16 : 0.09 },
      ].forEach((band, bIdx) => {
        const topY = height - band.yOff - band.amp * 2;
        const grad = targetCtx.createLinearGradient(0, topY, 0, height);
        grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
        grad.addColorStop(0.58, `rgba(${mistRgb}, ${Math.min(0.40, band.a * boost * opFactor).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${mistRgb}, ${Math.min(0.50, band.a * 1.38 * boost * opFactor).toFixed(3)})`);
        targetCtx.fillStyle = grad;
        targetCtx.beginPath();
        targetCtx.moveTo(0, height);
        for (let x = 0; x <= width + 40; x += 40) {
          const y =
            height -
            band.yOff +
            Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.7) * band.amp +
            Math.cos(x * band.freq * 0.55 - tMist * band.spd * 0.65) * band.amp * 0.4;
          targetCtx.lineTo(x, y);
        }
        targetCtx.lineTo(width, height);
        targetCtx.closePath();
        targetCtx.fill();
      });
    };

    const drawSlavicParticles = (time: number, dt: number, spd: number, surge: number, opFactor: number) => {
      const pal = SLAVIC_MOODS[slavicMoodRef.current];
      const isDark = themeMode === 'dark';
      const sparkRgb = isDark ? pal.sparkRgbDark : pal.sparkRgbLight;
      const boost = 1 + surge * 0.62;
      const ptr = pointerRef.current;

      ctx.save();
      slavicMotes.forEach((m) => {
        m.y -= m.vy * (1 + surge * 0.6) * dt * spd;
        m.x += (m.vx + Math.sin(time * 0.015 + m.driftPhase) * 0.28) * dt * spd;

        if (isInteractive && ptr.active) {
          const dx = m.x - ptr.x;
          const dy = m.y - ptr.y;
          const distSq = dx * dx + dy * dy;
          if (distSq < 110 * 110 && distSq > 1) {
            const d = Math.sqrt(distSq);
            const push = ((110 - d) / 110) * 0.85;
            m.x += (dx / d) * push;
            m.y += (dy / d) * push * 0.6;
          }
        }

        if (m.y < -20) {
          m.y = height + 16;
          m.x = Math.random() * width;
        }
        if (m.x < -20) m.x = width + 16;
        if (m.x > width + 20) m.x = -16;

        const twinkle = 0.44 + 0.56 * Math.sin(time * 0.036 + m.phase);
        const a = Math.min(0.95, m.alpha * twinkle * boost * Math.max(0.45, opFactor));

        if (m.isDiamond) {
          ctx.save();
          ctx.translate(m.x, m.y);
          ctx.fillStyle = `rgba(${sparkRgb}, ${(a * 0.26).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(0, 0, m.r * 2.7, 0, Math.PI * 2);
          ctx.fill();

          ctx.fillStyle = isDark ? pal.accent : pal.stitchLight;
          ctx.globalAlpha = a * 0.92;
          ctx.beginPath();
          ctx.moveTo(0, -m.r * 1.45);
          ctx.lineTo(m.r * 1.15, 0);
          ctx.lineTo(0, m.r * 1.45);
          ctx.lineTo(-m.r * 1.15, 0);
          ctx.closePath();
          ctx.fill();
          ctx.fillStyle = isDark ? pal.core : '#ffffff';
          ctx.beginPath();
          ctx.arc(0, 0, m.r * 0.36, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        } else {
          ctx.fillStyle = `rgba(${sparkRgb}, ${(a * 0.32).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(m.x, m.y, m.r * 2.9, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillStyle = isDark ? pal.core : pal.glow;
          ctx.globalAlpha = a;
          ctx.beginPath();
          ctx.arc(m.x, m.y, m.r * 0.72, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
      });
      ctx.restore();
    };

    const drawSlavicWreaths = (time: number, dt: number, spd: number, opFactor: number) => {
      const pal = SLAVIC_MOODS[slavicMoodRef.current];
      const isDark = themeMode === 'dark';
      const baseWaterY = height - (width < 640 ? 78 : 70);
      const minX = hasSidebar && width >= 1024 ? (sidebarCollapsed ? 76 : 256) : 12;
      const maxX = width - (width < 640 ? 150 : 300);

      slavicWreathsRef.current.forEach((wr) => {
        wr.x += wr.vx * dt * spd;
        if (wr.x < minX - 24) wr.x = minX + ((wr.bobPhase * 47) % Math.max(80, maxX - minX - 80));
        if (wr.x > maxX + 12) wr.x = minX - 20;
        if (wr.x <= minX - 18 || wr.x >= maxX) return;
        const bob = Math.sin(time * 0.032 + wr.bobPhase) * 2.4;
        const wy = baseWaterY + bob;
        const sc = wr.scale * (width < 640 ? 0.78 : 1);
        const fadeLeft = wr.x < minX + 42 ? Math.max(0, (wr.x - minX) / 42) : 1;
        const fadeRight = wr.x > maxX - 55 ? Math.max(0, (maxX - wr.x) / 55) : 1;
        const alpha = Math.min(1, opFactor * 1.1) * fadeLeft * fadeRight;
        if (alpha <= 0.04) return;

        ctx.save();
        ctx.translate(wr.x, wy);
        ctx.scale(sc, sc);
        ctx.globalAlpha = alpha;

        const refGrad = ctx.createRadialGradient(0, 7, 1, 0, 7, 26);
        refGrad.addColorStop(0, isDark ? `${pal.accent}55` : `${pal.accent}35`);
        refGrad.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = refGrad;
        ctx.beginPath();
        ctx.ellipse(0, 7, 26, 7, 0, 0, Math.PI * 2);
        ctx.fill();

        ctx.strokeStyle = '#15803d';
        ctx.lineWidth = 4.5;
        ctx.beginPath();
        ctx.ellipse(0, 2, 13, 4.5, 0, 0, Math.PI * 2);
        ctx.stroke();

        [[-10, 2, '#ef4444'], [-4, 6, '#facc15'], [5, 6, '#fb7185'], [10, 2, '#fde047']].forEach(([bx, by, c]) => {
          ctx.fillStyle = c as string;
          ctx.beginPath();
          ctx.arc(bx as number, by as number, 2.2, 0, Math.PI * 2);
          ctx.fill();
        });

        ctx.fillStyle = '#fef3c7';
        ctx.fillRect(-2, -10, 4, 11);
        const flick = Math.sin(time * 0.22 + wr.bobPhase) * 1.2;
        ctx.fillStyle = '#f97316';
        ctx.beginPath();
        ctx.moveTo(0, -18 + flick);
        ctx.quadraticCurveTo(3.5, -13, 0, -9);
        ctx.quadraticCurveTo(-3.5, -13, 0, -18 + flick);
        ctx.fill();
        ctx.fillStyle = '#fef9c3';
        ctx.beginPath();
        ctx.arc(0, -12, 1.5, 0, Math.PI * 2);
        ctx.fill();

        ctx.restore();
      });
    };

    const drawSlavicPulseWave = (dt: number, spd: number, opFactor: number) => {
      const pulse = slavicPulseRef.current;
      if (!pulse.active) return;
      pulse.radius += 11.5 * dt * spd;
      pulse.alpha = Math.max(0, 1 - pulse.radius / pulse.maxRadius);
      if (pulse.alpha <= 0.01) {
        pulse.active = false;
        return;
      }
      const pal = SLAVIC_MOODS[slavicMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? pal.sparkRgbDark : pal.sparkRgbLight;
      ctx.save();
      ctx.setLineDash([10, 7]);
      ctx.strokeStyle = `rgba(${rgb}, ${(pulse.alpha * (isDark ? 0.56 : 0.42) * Math.max(0.45, opFactor)).toFixed(3)})`;
      ctx.lineWidth = 2.0;
      ctx.beginPath();
      ctx.arc(pulse.x, pulse.y, pulse.radius, 0, Math.PI * 2);
      ctx.stroke();

      if (pulse.radius > 44) {
        ctx.setLineDash([]);
        ctx.strokeStyle = `rgba(${rgb}, ${(pulse.alpha * 0.26 * opFactor).toFixed(3)})`;
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        ctx.arc(pulse.x, pulse.y, pulse.radius - 38, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    };

    const drawFirebird = (time: number, dt: number, spd: number, opFactor: number) => {
      const fb = firebirdRef.current;
      if (!fb.active) {
        if (!isAnimated) return;
        fb.cooldown -= dt * spd;
        if (fb.cooldown <= 0) {
          const fromRight = Math.random() < 0.32;
          const startY = Math.max(108, height * (0.20 + Math.random() * 0.16));
          fb.active = true;
          fb.progress = 0;
          fb.fromRight = fromRight;
          fb.startX = fromRight ? width + 140 : -140;
          fb.startY = startY;
          fb.endX = fromRight ? -160 : width + 160;
          fb.endY = Math.max(82, startY - 46 - Math.random() * 44);
          fb.cooldown = 500 + Math.random() * 380;
        }
        return;
      }

      fb.progress += 0.0023 * dt * spd;
      fb.wingPhase += 0.18 * dt * spd;
      if (fb.progress >= 1) {
        fb.active = false;
        return;
      }

      const t = fb.progress;
      const bx = fb.startX + (fb.endX - fb.startX) * t;
      const by = fb.startY + (fb.endY - fb.startY) * t + Math.sin(t * Math.PI * 2.2) * 20;
      const pal = SLAVIC_MOODS[slavicMoodRef.current];
      const isDark = themeMode === 'dark';
      const facing = fb.fromRight ? -1 : 1;
      const scale = width < 640 ? 0.78 : 1.08;
      const flap = Math.sin(fb.wingPhase);
      const wingLift = flap * 16;

      if (isAnimated && Math.random() < 0.65) {
        sparksRef.current.push({
          x: bx - facing * (28 + Math.random() * 18) * scale,
          y: by + (Math.random() - 0.5) * 14,
          vx: -facing * (0.3 + Math.random() * 0.4),
          vy: 0.15 + Math.random() * 0.25,
          life: 0,
          maxLife: 34 + Math.random() * 20,
          r: 1.2 + Math.random() * 1.8,
          color: pal.sparkColors[Math.floor(Math.random() * pal.sparkColors.length)],
        });
      }

      ctx.save();
      ctx.translate(bx, by);
      ctx.scale(facing * scale, scale);
      ctx.globalAlpha = Math.min(1, Math.max(0.62, opFactor * 1.12));

      const aura = ctx.createRadialGradient(0, 0, 2, 0, 0, 44);
      aura.addColorStop(0, isDark ? `${pal.accent}55` : `${pal.birdBody}30`);
      aura.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = aura;
      ctx.beginPath();
      ctx.arc(0, 0, 44, 0, Math.PI * 2);
      ctx.fill();

      const tailWave = Math.sin(time * 0.14);
      [
        { dy: -5, amp: 8, col: isDark ? pal.birdTailB : '#b45309', w: 2.2 },
        { dy: 1, amp: -7, col: pal.birdTailA, w: 2.8 },
        { dy: 7, amp: 10, col: isDark ? pal.birdBody : '#991b1b', w: 2.1 },
      ].forEach((tf, idx) => {
        ctx.strokeStyle = tf.col;
        ctx.lineWidth = tf.w;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(-12, tf.dy * 0.4);
        ctx.bezierCurveTo(
          -34, tf.dy + tailWave * tf.amp,
          -52, tf.dy - tailWave * tf.amp * 0.8,
          -68 + idx * 4, tf.dy + tailWave * tf.amp * 1.1
        );
        ctx.stroke();

        ctx.fillStyle = isDark ? pal.core : pal.accent;
        ctx.beginPath();
        ctx.arc(-68 + idx * 4, tf.dy + tailWave * tf.amp * 1.1, 2.5, 0, Math.PI * 2);
        ctx.fill();
      });

      ctx.fillStyle = pal.birdTailA;
      ctx.beginPath();
      ctx.moveTo(-2, -2);
      ctx.quadraticCurveTo(-12, -22 - wingLift * 0.75, -28, -12 - wingLift * 0.9);
      ctx.quadraticCurveTo(-14, -4 - wingLift * 0.4, -8, 2);
      ctx.closePath();
      ctx.fill();

      ctx.fillStyle = isDark ? pal.birdBody : '#b45309';
      ctx.beginPath();
      ctx.ellipse(-2, 0, 14, 6, -0.08, 0, Math.PI * 2);
      ctx.fill();
      ctx.beginPath();
      ctx.arc(13, -4, 4.8, 0, Math.PI * 2);
      ctx.fill();

      ctx.fillStyle = isDark ? pal.birdTailB : pal.birdBody;
      ctx.strokeStyle = pal.birdTailA;
      ctx.lineWidth = 0.85;
      ctx.beginPath();
      ctx.moveTo(-1, -1);
      ctx.quadraticCurveTo(-10, -24 + wingLift, -28, -10 + wingLift * 1.15);
      ctx.quadraticCurveTo(-14, -2 + wingLift * 0.55, -7, 3);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      ctx.strokeStyle = isDark ? pal.core : '#b91c1c';
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      ctx.moveTo(12, -8);
      ctx.lineTo(5, -16);
      ctx.moveTo(14, -8);
      ctx.lineTo(10, -18);
      ctx.stroke();

      ctx.fillStyle = isDark ? '#fef08a' : '#78350f';
      ctx.beginPath();
      ctx.moveTo(17, -5);
      ctx.lineTo(24, -3);
      ctx.lineTo(17, -1);
      ctx.closePath();
      ctx.fill();
      ctx.fillStyle = '#0f172a';
      ctx.beginPath();
      ctx.arc(14.2, -4.6, 1.0, 0, Math.PI * 2);
      ctx.fill();

      ctx.restore();
    };

    const celticMoteCount = isCelticMasterpiece ? Math.round((width < 640 ? 18 : 34) * safeDensity) : 0;
    const celticMotes = Array.from({ length: celticMoteCount }, (_, idx) => ({
      x: Math.random() * width,
      y: Math.random() * height,
      vx: (Math.random() - 0.48) * 0.28,
      vy: -0.14 - Math.random() * 0.28,
      size: 1.8 + Math.random() * 2.4,
      phase: Math.random() * Math.PI * 2,
      kind: idx % 3, // 0: glowing moss spore, 1: 4-point Celtic glint, 2: soft gilded mote
    }));

    const drawCelticMist = (
      targetCtx: CanvasRenderingContext2D,
      time: number,
      surge: number,
      opFactor: number
    ) => {
      const pal = CELTIC_MOODS[celticMoodRef.current];
      const isDark = themeMode === 'dark';
      const mistRgb = isDark ? pal.mistRgbDark : pal.mistRgbLight;
      const knotColor = isDark ? pal.knotDark : pal.knotLight;
      const cx = width * (width < 640 ? 0.50 : 0.56);
      const cy = height - (width < 640 ? 140 : 120);
      const rad = Math.min(width, height) * (width < 640 ? 0.34 : 0.29);

      // Slow rotating interlaced Triquetra circle halo behind lower cards
      targetCtx.save();
      targetCtx.translate(cx, cy);
      targetCtx.rotate(time * 0.0020);
      const ringAlpha = (isDark ? 0.14 : 0.10) * (1 + surge * 0.55) * Math.max(0.45, opFactor);
      targetCtx.strokeStyle = knotColor;
      targetCtx.globalAlpha = ringAlpha;
      targetCtx.lineWidth = 1.4;
      targetCtx.beginPath();
      targetCtx.arc(0, 0, rad, 0, Math.PI * 2);
      targetCtx.stroke();
      targetCtx.setLineDash([7, 6]);
      targetCtx.beginPath();
      targetCtx.arc(0, 0, rad * 0.84, 0, Math.PI * 2);
      targetCtx.stroke();
      targetCtx.setLineDash([]);
      // 3 sweeping interlaced arcs forming subtle Celtic knotwork
      for (let i = 0; i < 3; i++) {
        targetCtx.save();
        targetCtx.rotate((i * Math.PI * 2) / 3);
        targetCtx.beginPath();
        targetCtx.arc(0, -rad * 0.34, rad * 0.42, 0, Math.PI * 2);
        targetCtx.stroke();
        targetCtx.restore();
      }
      targetCtx.restore();

      // 2 slow rolling Highland mist bands
      const tFog = time * 0.0085;
      [
        { yOff: 92, amp: 14, freq: 0.0038, spd: 0.42, a: isDark ? 0.10 : 0.06 },
        { yOff: 42, amp: 10, freq: 0.0062, spd: -0.34, a: isDark ? 0.14 : 0.08 },
      ].forEach((band, bIdx) => {
        const grad = targetCtx.createLinearGradient(0, height - band.yOff - band.amp * 2, 0, height);
        grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
        grad.addColorStop(0.55, `rgba(${mistRgb}, ${(band.a * (1 + surge * 0.3) * opFactor).toFixed(3)})`);
        grad.addColorStop(1, `rgba(${mistRgb}, ${(band.a * 1.25 * opFactor).toFixed(3)})`);
        targetCtx.fillStyle = grad;
        targetCtx.beginPath();
        targetCtx.moveTo(0, height);
        for (let x = 0; x <= width; x += 28) {
          const y = height - band.yOff + Math.sin(x * band.freq + tFog * band.spd + bIdx * 1.9) * band.amp;
          targetCtx.lineTo(x, y);
        }
        targetCtx.lineTo(width, height);
        targetCtx.closePath();
        targetCtx.fill();
      });
    };

    const drawCelticParticles = (time: number, dt: number, spd: number, surge: number, opFactor: number) => {
      const pal = CELTIC_MOODS[celticMoodRef.current];
      const isDark = themeMode === 'dark';
      const ptr = pointerRef.current;

      ctx.save();
      celticMotes.forEach((m) => {
        const boost = 1 + surge * 0.6;
        m.x += (m.vx + Math.sin(time * 0.016 + m.phase) * 0.14) * dt * spd * boost;
        m.y += m.vy * dt * spd * boost;
        if (ptr.active && isInteractive) {
          const dx = m.x - ptr.x;
          const dy = m.y - ptr.y;
          const dist = Math.hypot(dx, dy);
          if (dist < 110 && dist > 1) {
            const push = (1 - dist / 110) * 1.05;
            m.x += (dx / dist) * push * dt;
            m.y += (dy / dist) * push * dt;
          }
        }
        if (m.y < -18) {
          m.y = height + 14;
          m.x = Math.random() * width;
        }
        if (m.x < -18) m.x = width + 14;
        if (m.x > width + 18) m.x = -14;

        const twinkle = 0.45 + 0.55 * (0.5 + 0.5 * Math.sin(time * 0.044 + m.phase));
        const alpha = twinkle * (isDark ? 0.78 : 0.68) * Math.min(1, opFactor * 1.15);
        if (m.kind === 1) {
          // Tiny crisp 4-point illuminated-manuscript glint
          ctx.save();
          ctx.translate(m.x, m.y);
          ctx.globalAlpha = alpha;
          ctx.fillStyle = isDark ? pal.accent : pal.knotLight;
          const s = m.size * 1.55;
          ctx.beginPath();
          ctx.moveTo(0, -s);
          ctx.quadraticCurveTo(0, 0, s, 0);
          ctx.quadraticCurveTo(0, 0, 0, s);
          ctx.quadraticCurveTo(0, 0, -s, 0);
          ctx.quadraticCurveTo(0, 0, 0, -s);
          ctx.closePath();
          ctx.fill();
          ctx.restore();
        } else {
          // Soft moss spore / gilded mote
          const col = m.kind === 0 ? (isDark ? pal.knotDark : pal.knotLight) : (isDark ? pal.accent : pal.glow);
          const g = ctx.createRadialGradient(m.x, m.y, 0.5, m.x, m.y, m.size * 4.2);
          g.addColorStop(0, isDark ? pal.core : col);
          g.addColorStop(0.32, col);
          g.addColorStop(1, 'rgba(0,0,0,0)');
          ctx.globalAlpha = alpha * 0.62;
          ctx.fillStyle = g;
          ctx.beginPath();
          ctx.arc(m.x, m.y, m.size * 4.2, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = alpha;
          ctx.fillStyle = isDark ? pal.core : col;
          ctx.beginPath();
          ctx.arc(m.x, m.y, m.size * 0.62, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = 1;
        }
      });
      ctx.restore();
    };

    const drawCelticWisps = (time: number, dt: number, spd: number, opFactor: number) => {
      const pal = CELTIC_MOODS[celticMoodRef.current];
      const isDark = themeMode === 'dark';
      const minX = hasSidebar && width >= 1024 ? (sidebarCollapsed ? 76 : 256) : 14;
      const maxX = width - (width < 640 ? 150 : 300);

      celticWispsRef.current.forEach((wp) => {
        wp.x += wp.vx * dt * spd;
        if (wp.x < minX - 24) wp.x = minX + ((wp.bobPhase * 59) % Math.max(80, maxX - minX - 80));
        if (wp.x > maxX + 12) wp.x = minX - 18;
        if (wp.x <= minX - 14 || wp.x >= maxX) return;
        const bob = Math.sin(time * 0.036 + wp.bobPhase) * 9.5;
        const wy = height - (width < 640 ? Math.min(118, wp.yOff) : wp.yOff) + bob;
        const fadeLeft = wp.x < minX + 42 ? Math.max(0, (wp.x - minX) / 42) : 1;
        const fadeRight = wp.x > maxX - 55 ? Math.max(0, (maxX - wp.x) / 55) : 1;
        const pulse = 0.78 + 0.22 * Math.sin(time * 0.09 + wp.bobPhase);
        const alpha = Math.min(1, opFactor * 1.1) * fadeLeft * fadeRight * pulse;
        if (alpha <= 0.04) return;

        const r = 18 * wp.scale * (width < 640 ? 0.8 : 1);
        ctx.save();
        ctx.translate(wp.x, wy);
        ctx.globalAlpha = alpha;
        // Soft trailing spirit whisper tail
        const tGrad = ctx.createLinearGradient(-r * 1.7, 0, 0, 0);
        tGrad.addColorStop(0, 'rgba(0,0,0,0)');
        tGrad.addColorStop(1, isDark ? `${pal.knotDark}66` : `${pal.knotLight}44`);
        ctx.strokeStyle = tGrad;
        ctx.lineWidth = 2.6 * wp.scale;
        ctx.lineCap = 'round';
        ctx.beginPath();
        ctx.moveTo(-r * 1.7, Math.sin(time * 0.08 + wp.bobPhase) * 3.5);
        ctx.quadraticCurveTo(-r * 0.8, Math.cos(time * 0.08 + wp.bobPhase) * 2.5, 0, 0);
        ctx.stroke();

        // Luminous spirit halo
        const glow = ctx.createRadialGradient(0, 0, 1, 0, 0, r);
        glow.addColorStop(0, isDark ? pal.core : pal.knotLight);
        glow.addColorStop(0.32, isDark ? pal.knotDark : pal.mid);
        glow.addColorStop(1, 'rgba(0,0,0,0)');
        ctx.fillStyle = glow;
        ctx.beginPath();
        ctx.arc(0, 0, r, 0, Math.PI * 2);
        ctx.fill();

        // Crisp core orb
        ctx.fillStyle = isDark ? pal.core : '#ffffff';
        ctx.beginPath();
        ctx.arc(0, 0, 3.6 * wp.scale, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = pal.accent;
        ctx.beginPath();
        ctx.arc(0, 0, 1.8 * wp.scale, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      });
    };

    const drawCelticPulseWave = (dt: number, spd: number, opFactor: number) => {
      const pulse = celticPulseRef.current;
      if (!pulse.active) return;
      pulse.radius += 11.2 * dt * spd;
      pulse.alpha = Math.max(0, 1 - pulse.radius / pulse.maxRadius);
      if (pulse.alpha <= 0.01) {
        pulse.active = false;
        return;
      }
      const pal = CELTIC_MOODS[celticMoodRef.current];
      const isDark = themeMode === 'dark';
      const rgb = isDark ? pal.sparkRgbDark : pal.sparkRgbLight;
      ctx.save();
      ctx.setLineDash([12, 6, 3, 6]);
      ctx.strokeStyle = `rgba(${rgb}, ${(pulse.alpha * (isDark ? 0.56 : 0.42) * Math.max(0.45, opFactor)).toFixed(3)})`;
      ctx.lineWidth = 2.0;
      ctx.beginPath();
      ctx.arc(pulse.x, pulse.y, pulse.radius, 0, Math.PI * 2);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();
    };

    const drawCelticOwl = (time: number, dt: number, spd: number, opFactor: number) => {
      const owl = celticOwlRef.current;
      if (!owl.active) {
        owl.cooldown -= dt * spd;
        if (owl.cooldown <= 0) {
          const fromRight = Math.random() < 0.38;
          const startY = Math.max(112, height * (0.18 + Math.random() * 0.16));
          owl.active = true;
          owl.progress = 0;
          owl.startX = fromRight ? width + 140 : -140;
          owl.startY = startY;
          owl.endX = fromRight ? -160 : width + 160;
          owl.endY = Math.max(82, startY - 34 - Math.random() * 34);
          owl.cooldown = 520 + Math.random() * 380;
          owl.wingPhase = Math.random() * Math.PI * 2;
          owl.fromRight = fromRight;
        }
        return;
      }
      owl.progress += 0.0040 * dt * spd;
      owl.wingPhase += 0.145 * dt * spd;
      if (owl.progress >= 1) {
        owl.active = false;
        return;
      }
      const pal = CELTIC_MOODS[celticMoodRef.current];
      const isDark = themeMode === 'dark';
      const t = owl.progress;
      const x = owl.startX + (owl.endX - owl.startX) * t;
      const arc = Math.sin(t * Math.PI) * -32 + Math.sin(t * Math.PI * 3) * 8;
      const y = owl.startY + (owl.endY - owl.startY) * t + arc;
      const dir = owl.fromRight ? -1 : 1;
      const sc = width < 640 ? 0.78 : 1.04;
      const wingLift = Math.sin(owl.wingPhase) * 16;

      // Soft drifting starlight dust behind owl
      if (Math.random() < 0.45 && sparksRef.current.length < 70) {
        sparksRef.current.push({
          x: x - dir * 20 + (Math.random() - 0.5) * 8,
          y: y + (Math.random() - 0.5) * 8,
          vx: -dir * (0.25 + Math.random() * 0.45),
          vy: (Math.random() - 0.5) * 0.35 + 0.15,
          life: 0,
          maxLife: 28 + Math.random() * 20,
          r: 1.2 + Math.random() * 1.4,
          color: Math.random() < 0.5 ? pal.core : pal.accent,
        });
      }

      ctx.save();
      ctx.translate(x, y);
      ctx.scale(dir * sc, sc);
      ctx.globalAlpha = Math.min(1, opFactor * 1.15) * (isDark ? 0.94 : 0.90);

      // Soft ambient halo
      const halo = ctx.createRadialGradient(0, 0, 2, 0, 0, 42);
      halo.addColorStop(0, isDark ? `${pal.knotDark}36` : `${pal.mid}22`);
      halo.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = halo;
      ctx.beginPath();
      ctx.arc(0, 0, 42, 0, Math.PI * 2);
      ctx.fill();

      const bodyColor = isDark ? pal.owlWingDark : pal.owlWingLight;
      // Far wing (softly behind body)
      ctx.fillStyle = isDark ? '#cbd5e1' : '#475569';
      ctx.beginPath();
      ctx.moveTo(2, -2);
      ctx.quadraticCurveTo(-8, -22 + wingLift * 0.85, -24, -14 + wingLift * 0.95);
      ctx.quadraticCurveTo(-12, -2 + wingLift * 0.4, -4, 3);
      ctx.closePath();
      ctx.fill();

      // Fanned tail feathers
      ctx.fillStyle = bodyColor;
      ctx.strokeStyle = pal.owlTrim;
      ctx.lineWidth = 0.8;
      ctx.beginPath();
      ctx.moveTo(-11, 2);
      ctx.lineTo(-27, -2);
      ctx.lineTo(-28, 6);
      ctx.lineTo(-24, 10);
      ctx.lineTo(-10, 6);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();

      // Streamlined owl torso
      ctx.fillStyle = bodyColor;
      ctx.beginPath();
      ctx.ellipse(0, 1, 14, 7.2, -0.05, 0, Math.PI * 2);
      ctx.fill();

      // Broad near feathered wing with gilded trim edge
      ctx.fillStyle = bodyColor;
      ctx.strokeStyle = pal.owlTrim;
      ctx.lineWidth = 1.05;
      ctx.beginPath();
      ctx.moveTo(4, 0);
      ctx.quadraticCurveTo(-6, -28 + wingLift, -32, -16 + wingLift * 1.15);
      ctx.quadraticCurveTo(-18, -2 + wingLift * 0.55, -8, 5);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      // Subtle wing feather markings
      ctx.strokeStyle = isDark ? 'rgba(15, 23, 42, 0.25)' : 'rgba(255, 255, 255, 0.28)';
      ctx.lineWidth = 0.9;
      ctx.beginPath();
      ctx.moveTo(-10, -8 + wingLift * 0.5);
      ctx.lineTo(-22, -10 + wingLift * 0.85);
      ctx.moveTo(-8, -3 + wingLift * 0.35);
      ctx.lineTo(-20, -4 + wingLift * 0.65);
      ctx.stroke();

      // Rounded owl head & tiny ear tufts
      ctx.fillStyle = bodyColor;
      ctx.beginPath();
      ctx.arc(13, -3.5, 6.2, 0, Math.PI * 2);
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(10, -8.5);
      ctx.lineTo(7, -13);
      ctx.lineTo(13, -9);
      ctx.closePath();
      ctx.fill();

      // Subtle facial disc + glowing eye + hooked golden beak
      ctx.fillStyle = isDark ? '#ffffff' : '#e2e8f0';
      ctx.beginPath();
      ctx.arc(15.2, -3.5, 3.0, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = pal.accent;
      ctx.beginPath();
      ctx.arc(15.8, -3.8, 1.3, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#0f172a';
      ctx.beginPath();
      ctx.arc(16.1, -3.8, 0.65, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = '#f59e0b';
      ctx.beginPath();
      ctx.moveTo(18.5, -3.6);
      ctx.lineTo(22.2, -1.8);
      ctx.lineTo(18.3, -1.0);
      ctx.closePath();
      ctx.fill();

      ctx.restore();
    };

    const drawFrame = (ts: number) => {
      const dt = Math.min(3, Math.max(0.2, (ts - lastTs) / 16.67));
      lastTs = ts;
      const spd = Math.max(0.2, Math.min(2.5, speedRef.current || 1));
      const opFactor = Math.max(0.05, Math.min(1, (opacityRef.current ?? 55) / 100));
      elapsedSim += dt * spd;

      if (window.innerWidth !== width || window.innerHeight !== height) {
        resize();
      }
      ctx.setTransform(currentDpr, 0, 0, currentDpr, 0, 0);
      ctx.clearRect(0, 0, width, height);
      if (bgCtx) {
        bgCtx.setTransform(1, 0, 0, 1, 0, 0);
        bgCtx.clearRect(0, 0, width, height);
      }
      const mistCtx = bgCtx ?? ctx;
      const ptr = pointerRef.current;

      if (seaSurgeRef.current > 0) {
        seaSurgeRef.current = Math.max(0, seaSurgeRef.current - 0.0062 * dt * spd);
      }
      if (techSurgeRef.current > 0) {
        techSurgeRef.current = Math.max(0, techSurgeRef.current - 0.0075 * dt * spd);
      }
      if (botSurgeRef.current > 0) {
        botSurgeRef.current = Math.max(0, botSurgeRef.current - 0.0065 * dt * spd);
      }
      if (runeSurgeRef.current > 0) {
        runeSurgeRef.current = Math.max(0, runeSurgeRef.current - 0.0068 * dt * spd);
      }
      if (slavicSurgeRef.current > 0) {
        slavicSurgeRef.current = Math.max(0, slavicSurgeRef.current - 0.0066 * dt * spd);
      }
      if (celticSurgeRef.current > 0) {
        celticSurgeRef.current = Math.max(0, celticSurgeRef.current - 0.0064 * dt * spd);
      }

      if (isTechMasterpiece) {
        drawTechCircuitTraces(mistCtx, elapsedSim, techSurgeRef.current, opFactor);
      } else if (isBotanicalMasterpiece) {
        drawBotanicalMist(mistCtx, elapsedSim, botSurgeRef.current, opFactor);
      } else if (isRunesMasterpiece) {
        drawRuneCircleMist(mistCtx, elapsedSim, runeSurgeRef.current, opFactor);
      } else if (isSlavicMasterpiece) {
        drawSlavicMist(mistCtx, elapsedSim, slavicSurgeRef.current, opFactor);
      } else if (isCelticMasterpiece) {
        drawCelticMist(mistCtx, elapsedSim, celticSurgeRef.current, opFactor);
      } else if (isSeaMasterpiece) {
        drawSeaMasterpieceWaves(mistCtx, elapsedSim, seaSurgeRef.current, opFactor);
      } else if (isSea) {
        drawSeaWaves(elapsedSim, opFactor);
      }

      // Volumetric low-lying rolling mist for Tier 4 Halloween (drawn on background z-[2] canvas behind cards)
      if (isHalloweenMasterpiece) {
        const moodPal = HALLOWEEN_MOODS[hwMoodRef.current];
        const fogRgb = themeMode === 'dark' ? moodPal.fogRgbDark : moodPal.fogRgbLight;
        const tFog = elapsedSim * 0.012;
        [
          { yOff: 98, amp: 14, freq: 0.0042, spd: 0.6, a: themeMode === 'dark' ? 0.14 : 0.08 },
          { yOff: 62, amp: 11, freq: 0.0061, spd: -0.48, a: themeMode === 'dark' ? 0.18 : 0.1 },
          { yOff: 34, amp: 8, freq: 0.0082, spd: 0.78, a: themeMode === 'dark' ? 0.22 : 0.12 },
        ].forEach((band, bIdx) => {
          const grad = mistCtx.createLinearGradient(0, height - band.yOff - band.amp * 2, 0, height);
          grad.addColorStop(0, `rgba(${fogRgb}, 0)`);
          grad.addColorStop(0.55, `rgba(${fogRgb}, ${(band.a * opFactor).toFixed(3)})`);
          grad.addColorStop(1, `rgba(${fogRgb}, ${(band.a * 1.45 * opFactor).toFixed(3)})`);
          mistCtx.fillStyle = grad;
          mistCtx.beginPath();
          mistCtx.moveTo(0, height);
          for (let x = 0; x <= width + 32; x += 28) {
            const y =
              height -
              band.yOff +
              Math.sin(x * band.freq + tFog * band.spd + bIdx * 1.9) * band.amp +
              Math.cos(x * band.freq * 1.9 - tFog * 0.4) * (band.amp * 0.42);
            mistCtx.lineTo(x, y);
          }
          mistCtx.lineTo(width, height);
          mistCtx.closePath();
          mistCtx.fill();
        });
      }

      // Soft icy horizon mist veil for Tier 4 Winter (drawn on background z-[2] canvas behind cards)
      if (isWinterMasterpiece) {
        const wPal = WINTER_MOODS[wtMoodRef.current];
        const mistRgb = themeMode === 'dark' ? wPal.mistRgbDark : wPal.mistRgbLight;
        const tMist = elapsedSim * 0.01;
        [
          { yOff: 84, amp: 10, freq: 0.0046, spd: 0.48, a: themeMode === 'dark' ? 0.13 : 0.07 },
          { yOff: 42, amp: 7, freq: 0.0072, spd: -0.38, a: themeMode === 'dark' ? 0.17 : 0.09 },
        ].forEach((band, bIdx) => {
          const grad = mistCtx.createLinearGradient(0, height - band.yOff - band.amp * 2, 0, height);
          grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
          grad.addColorStop(0.55, `rgba(${mistRgb}, ${(band.a * opFactor).toFixed(3)})`);
          grad.addColorStop(1, `rgba(${mistRgb}, ${(band.a * 1.4 * opFactor).toFixed(3)})`);
          mistCtx.fillStyle = grad;
          mistCtx.beginPath();
          mistCtx.moveTo(0, height);
          for (let x = 0; x <= width + 32; x += 28) {
            const y =
              height -
              band.yOff +
              Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.7) * band.amp +
              Math.cos(x * band.freq * 1.8 - tMist * 0.35) * (band.amp * 0.4);
            mistCtx.lineTo(x, y);
          }
          mistCtx.lineTo(width, height);
          mistCtx.closePath();
          mistCtx.fill();
        });
      }

      // Soft golden-hour valley mist for Tier 4 Autumn (drawn on background z-[2] canvas behind cards)
      if (isAutumnMasterpiece) {
        const aPal = AUTUMN_MOODS[auMoodRef.current];
        const mistRgb = themeMode === 'dark' ? aPal.mistRgbDark : aPal.mistRgbLight;
        const tMist = elapsedSim * 0.011;
        [
          { yOff: 90, amp: 12, freq: 0.0044, spd: 0.52, a: themeMode === 'dark' ? 0.13 : 0.07 },
          { yOff: 44, amp: 8, freq: 0.0068, spd: -0.42, a: themeMode === 'dark' ? 0.17 : 0.09 },
        ].forEach((band, bIdx) => {
          const grad = mistCtx.createLinearGradient(0, height - band.yOff - band.amp * 2, 0, height);
          grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
          grad.addColorStop(0.55, `rgba(${mistRgb}, ${(band.a * opFactor).toFixed(3)})`);
          grad.addColorStop(1, `rgba(${mistRgb}, ${(band.a * 1.42 * opFactor).toFixed(3)})`);
          mistCtx.fillStyle = grad;
          mistCtx.beginPath();
          mistCtx.moveTo(0, height);
          for (let x = 0; x <= width + 32; x += 28) {
            const y =
              height -
              band.yOff +
              Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.8) * band.amp +
              Math.cos(x * band.freq * 1.8 - tMist * 0.35) * (band.amp * 0.4);
            mistCtx.lineTo(x, y);
          }
          mistCtx.lineTo(width, height);
          mistCtx.closePath();
          mistCtx.fill();
        });
      }

      // Soft pastel dawn mist for Tier 4 March 8 (drawn on background z-[2] canvas behind cards)
      if (isMarch8Masterpiece) {
        const mPal = MARCH8_MOODS[m8MoodRef.current];
        const mistRgb = themeMode === 'dark' ? mPal.mistRgbDark : mPal.mistRgbLight;
        const tMist = elapsedSim * 0.01;
        [
          { yOff: 92, amp: 12, freq: 0.0042, spd: 0.48, a: themeMode === 'dark' ? 0.13 : 0.07 },
          { yOff: 44, amp: 8, freq: 0.0066, spd: -0.38, a: themeMode === 'dark' ? 0.16 : 0.09 },
        ].forEach((band, bIdx) => {
          const grad = mistCtx.createLinearGradient(0, height - band.yOff - band.amp * 2, 0, height);
          grad.addColorStop(0, `rgba(${mistRgb}, 0)`);
          grad.addColorStop(0.55, `rgba(${mistRgb}, ${(band.a * opFactor).toFixed(3)})`);
          grad.addColorStop(1, `rgba(${mistRgb}, ${(band.a * 1.42 * opFactor).toFixed(3)})`);
          mistCtx.fillStyle = grad;
          mistCtx.beginPath();
          mistCtx.moveTo(0, height);
          for (let x = 0; x <= width + 32; x += 28) {
            const y =
              height -
              band.yOff +
              Math.sin(x * band.freq + tMist * band.spd + bIdx * 1.8) * band.amp +
              Math.cos(x * band.freq * 1.8 - tMist * 0.35) * (band.amp * 0.4);
            mistCtx.lineTo(x, y);
          }
          mistCtx.lineTo(width, height);
          mistCtx.closePath();
          mistCtx.fill();
        });
      }

      // Alternating calm vs smooth autumn wind gust (boosted smoothly by interactive hedgehog/gust button)
      if (auGustRef.current > 0) {
        auGustRef.current = Math.max(0, auGustRef.current - 0.0065 * dt * spd);
      }
      if (m8GustRef.current > 0) {
        m8GustRef.current = Math.max(0, m8GustRef.current - 0.0062 * dt * spd);
      }
      const springGust = isMarch8Masterpiece
        ? Math.min(2.0, Math.max(0, Math.sin(elapsedSim * 0.004) * 0.42) + m8GustRef.current * 1.65)
        : 0;
      const windGust = isAutumn
        ? Math.min(
            2.2,
            Math.max(0, Math.sin(elapsedSim * 0.0042) * 0.65 + Math.sin(elapsedSim * 0.0097) * 0.35) +
              auGustRef.current * 1.55
          )
        : 0;

      for (let i = 0; i < particles.length; i += 1) {
        const p = particles[i];

        if (isTechMasterpiece && (p.kind === 'hex' || p.kind === 'dot')) {
          const tPal = TECH_MOODS[techMoodRef.current];
          const isDark = themeMode === 'dark';
          p.x += (p.vx + Math.sin(elapsedSim * 0.012 + p.driftPhase) * 0.10) * dt * spd;
          p.y += (Math.cos(elapsedSim * 0.012 + p.driftPhase) * 0.12 - p.vy * 0.14) * dt * spd;
          if (isInteractive && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const dSq = dx * dx + dy * dy;
            if (dSq < 110 * 110 && dSq > 4) {
              const d = Math.sqrt(dSq);
              p.x += (dx / d) * ((110 - d) / 110) * 0.75;
              p.y += (dy / d) * ((110 - d) / 110) * 0.75;
            }
          }
          if (p.x < -16) p.x = width + 14;
          if (p.x > width + 16) p.x = -14;
          if (p.y < -16) p.y = height + 14;
          if (p.y > height + 16) p.y = -14;
          const pulse = 0.58 + 0.42 * Math.sin(elapsedSim * 0.05 + p.blinkPhase);
          const a = Math.min(0.86, p.alpha * pulse * Math.max(0.45, opFactor) + techSurgeRef.current * 0.16);
          ctx.save();
          ctx.translate(p.x, p.y);
          ctx.globalAlpha = a;
          if (p.kind === 'hex') {
            // Crisp upright micro-packet square node (replaces fantasy hex crystal!)
            const sz = Math.max(3.6, p.r * 1.15);
            ctx.fillStyle = isDark ? tPal.chassisDark : '#f8fafc';
            ctx.strokeStyle = isDark ? tPal.mid : tPal.glow;
            ctx.lineWidth = 1.05;
            ctx.fillRect(-sz * 0.5, -sz * 0.5, sz, sz);
            ctx.strokeRect(-sz * 0.5, -sz * 0.5, sz, sz);
            ctx.fillStyle = isDark ? tPal.core : tPal.glow;
            ctx.fillRect(-1, -1, 2, 2);
          } else {
            // Tiny round telemetry via / node
            ctx.fillStyle = isDark ? tPal.mid : tPal.glow;
            ctx.beginPath();
            ctx.arc(0, 0, Math.min(2.6, p.r * 0.85), 0, Math.PI * 2);
            ctx.fill();
            ctx.fillStyle = isDark ? tPal.core : '#ffffff';
            ctx.beginPath();
            ctx.arc(0, 0, Math.max(0.8, p.r * 0.32), 0, Math.PI * 2);
            ctx.fill();
          }
          ctx.restore();
          continue;
        }

        if (p.kind === 'ember') {
          const moodPal = HALLOWEEN_MOODS[hwMoodRef.current];
          p.y -= p.vy * dt * spd * 0.9;
          p.x += Math.sin(elapsedSim * 0.025 + p.driftPhase) * 0.45 * dt * spd;
          if (p.y < -16) {
            p.y = height + 10;
            p.x = Math.random() * width;
          }
          if (isInteractive && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const distSq = dx * dx + dy * dy;
            if (distSq < 120 * 120 && distSq > 1) {
              const d = Math.sqrt(distSq);
              p.x += (dx / d) * ((120 - d) / 120) * 1.6;
              p.y += (dy / d) * ((120 - d) / 120) * 1.1;
            }
          }
          const twinkle = 0.45 + 0.55 * Math.sin(elapsedSim * 0.085 + p.blinkPhase);
          const a = Math.min(0.95, p.alpha * twinkle * Math.max(0.4, opFactor));
          ctx.save();
          ctx.globalAlpha = a * 0.42;
          ctx.fillStyle = moodPal.glow;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 3.1, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = a;
          ctx.fillStyle = i % 2 === 0 ? moodPal.core : moodPal.ember;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
          continue;
        }

        if (p.kind === 'pollen') {
          const midCol = isBotanicalMasterpiece
            ? themeMode === 'dark'
              ? BOTANICAL_MOODS[botMoodRef.current].mid
              : BOTANICAL_MOODS[botMoodRef.current].glow
            : isMarch8Masterpiece
              ? MARCH8_MOODS[m8MoodRef.current].mid
              : AUTUMN_MOODS[auMoodRef.current].mid;
          const coreCol = isBotanicalMasterpiece
            ? themeMode === 'dark'
              ? BOTANICAL_MOODS[botMoodRef.current].core
              : BOTANICAL_MOODS[botMoodRef.current].leafDark
            : isMarch8Masterpiece
              ? MARCH8_MOODS[m8MoodRef.current].core
              : AUTUMN_MOODS[auMoodRef.current].core;
          const activeGust = isBotanicalMasterpiece ? botSurgeRef.current * 0.45 : isMarch8Masterpiece ? springGust : windGust;
          p.x += (Math.sin(elapsedSim * 0.018 + p.driftPhase) * 0.38 + activeGust * 1.05) * dt * spd;
          p.y -= (p.vy * 0.45 - Math.cos(elapsedSim * 0.015 + p.driftPhase) * 0.25) * dt * spd;
          if (p.y < -12) {
            p.y = height + 10;
            p.x = Math.random() * width;
          }
          if (p.x > width + 14) p.x = -12;
          if (p.x < -14) p.x = width + 12;
          const shimmer = 0.36 + 0.64 * Math.sin(elapsedSim * 0.075 + p.blinkPhase);
          const a = Math.min(0.76, p.alpha * shimmer * Math.max(0.38, opFactor));
          ctx.save();
          ctx.globalAlpha = a * 0.32;
          ctx.fillStyle = midCol;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 2.8, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = a * 0.92;
          ctx.fillStyle = coreCol;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 0.82, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
          continue;
        }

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
              const push = ((110 - dist) / 110) * 0.9;
              p.x += (dx / dist) * push;
              p.y += (dy / dist) * push;
            }
          }

          const rawBlink = Math.sin(elapsedSim * p.blinkSpeed + p.blinkPhase);
          const blink = Math.pow(Math.max(0, (rawBlink + 1) * 0.5), 2.1);
          const botBoost = isBotanicalMasterpiece ? 1 + botSurgeRef.current * 0.4 : 1;
          if (isBotanicalMasterpiece) {
            const bPal = BOTANICAL_MOODS[botMoodRef.current];
            const bCore = themeMode === 'dark' ? hexToRgbTuple(bPal.fireflyCore) : hexToRgbTuple(bPal.leafMid);
            const bGlow = themeMode === 'dark' ? hexToRgbTuple(bPal.fireflyGlow) : hexToRgbTuple(bPal.glow);
            drawFirefly(p.x, p.y, p.r, Math.min(1, (0.12 + blink * 0.88) * p.alpha * opFactor * botBoost), bCore, bGlow);
          } else {
            drawFirefly(p.x, p.y, p.r, (0.08 + blink * 0.88) * p.alpha * opFactor);
          }
          continue;
        }

        if (p.kind === 'ghost') {
          p.x += p.vx * dt * spd;
          p.y += Math.sin(elapsedSim * 0.022 + p.driftPhase) * 0.45 * dt * spd;
          if (isInteractive && isHalloweenMasterpiece && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const distSq = dx * dx + dy * dy;
            if (distSq < 135 * 135 && distSq > 1) {
              const d = Math.sqrt(distSq);
              const push = ((135 - d) / 135) * 1.45;
              p.x += (dx / d) * push;
              p.y += (dy / d) * push * 0.9;
            }
          }
          if (p.x < -40) p.x = width + 36;
          if (p.x > width + 40) p.x = -36;
          drawGhost(p, Math.min(isHalloweenMasterpiece ? 0.62 : 0.84, p.alpha * opFactor), elapsedSim);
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

        if (p.kind === 'bubble') {
          const mPal = SEA_MOODS[seaMoodRef.current];
          p.y -= (p.vy * 0.85 + seaSurgeRef.current * 0.9) * dt * spd;
          p.x += (Math.sin(elapsedSim * 0.028 + p.driftPhase) * 0.55 + seaSurgeRef.current * 0.95) * dt * spd;
          if (p.y < -18) {
            p.y = height + 10;
            p.x = Math.random() * width;
          }
          if (p.x > width + 18) p.x = -14;
          if (p.x < -18) p.x = width + 14;
          const a = Math.min(0.78, p.alpha * 1.1 * Math.max(0.42, opFactor));
          ctx.save();
          ctx.globalAlpha = a * 0.34;
          ctx.fillStyle = mPal.mid;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fill();
          ctx.globalAlpha = a;
          ctx.strokeStyle = themeMode === 'dark' ? mPal.core : mPal.glow;
          ctx.lineWidth = 0.95;
          ctx.stroke();
          // Curved tiny specular highlight dot
          ctx.fillStyle = '#ffffff';
          ctx.beginPath();
          ctx.arc(p.x - p.r * 0.32, p.y - p.r * 0.32, Math.max(0.7, p.r * 0.24), 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
          continue;
        }

        if (p.kind === 'bat') {
          p.x += p.vx * dt * spd;
          p.y += Math.sin(elapsedSim * 0.036 + p.driftPhase) * 0.72 * dt * spd;
          if (isInteractive && isHalloweenMasterpiece && ptr.active) {
            const dx = p.x - ptr.x;
            const dy = p.y - ptr.y;
            const distSq = dx * dx + dy * dy;
            if (distSq < 140 * 140 && distSq > 1) {
              const d = Math.sqrt(distSq);
              const scatter = ((140 - d) / 140) * 2.6;
              p.x += (dx / d) * scatter;
              p.y += (dy / d) * scatter;
            }
          }
          if (p.x < -36) p.x = width + 32;
          if (p.x > width + 36) p.x = -32;
          if (p.y < 32) p.y = 32;
          if (p.y > height * 0.78) p.y = height * 0.78;
          drawBat(p, Math.min(isHalloweenMasterpiece ? 0.78 : 0.88, p.alpha * opFactor), elapsedSim);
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
              const force = ((120 - dist) / 120) * 1.9;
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
          const sway = Math.sin(elapsedSim * 0.02 + p.driftPhase) * (isMarch8Masterpiece ? 0.78 : 0.58);
          p.y += p.vy * dt * spd;
          p.x += (p.vx + sway + springGust * 1.25) * dt * spd;
          p.rot += (p.vrot + springGust * 0.012) * dt * spd;
          if (p.y > height + 16) {
            p.y = -14;
            p.x = Math.random() * width;
          }
          if (p.x > width + 16) p.x = -12;
          if (p.x < -16) p.x = width + 12;
          drawBlossomPetal(p, Math.min(isMarch8Masterpiece ? 0.92 : 0.86, p.alpha * opFactor), i, elapsedSim);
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
            const force = ((radius - dist) / radius) * 1.4;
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
        const activeSnowRgb = isChristmasMasterpiece
          ? themeMode === 'dark'
            ? CHRISTMAS_MOODS[xmMoodRef.current].snowTintDark
            : CHRISTMAS_MOODS[xmMoodRef.current].snowTintLight
          : isWinterMasterpiece
            ? themeMode === 'dark'
              ? WINTER_MOODS[wtMoodRef.current].snowTintDark
              : WINTER_MOODS[wtMoodRef.current].snowTintLight
            : snowRgb;
        if (p.kind === 'crystal') {
          drawCrystal(p.x, p.y, p.r, p.rot, effectiveAlpha, activeSnowRgb);
        } else if (isAtmosphere && p.layer === 2) {
          const grad = ctx.createRadialGradient(p.x, p.y, 0, p.x, p.y, p.r * 2.2);
          grad.addColorStop(0, `rgba(${activeSnowRgb}, ${effectiveAlpha})`);
          grad.addColorStop(1, `rgba(${activeSnowRgb}, 0)`);
          ctx.fillStyle = grad;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 2.2, 0, Math.PI * 2);
          ctx.fill();
        } else {
          ctx.fillStyle = `rgba(${activeSnowRgb}, ${effectiveAlpha})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      if (isHalloween) {
        drawWitch(elapsedSim, dt, spd, opFactor);
      }

      if (isChristmasMasterpiece) {
        drawSleigh(elapsedSim, dt, spd, opFactor);
      }

      if (isWinterMasterpiece) {
        drawSnowyOwl(elapsedSim, dt, spd, opFactor);
      }

      if (isAutumnMasterpiece) {
        drawWindRibbons(elapsedSim, windGust, opFactor);
        drawBirdFlock(elapsedSim, dt, spd, opFactor);
      }

      if (isMarch8Masterpiece) {
        drawSpringRibbons(elapsedSim, springGust, opFactor);
        drawButterflies(elapsedSim, m8GustRef.current, opFactor);
        drawSwallows(elapsedSim, dt, spd, opFactor);
      }

      if (isSeaMasterpiece) {
        drawSeaRibbons(elapsedSim, Math.max(0.16, seaSurgeRef.current), opFactor);
        drawSailboat(elapsedSim, dt, spd, opFactor);
        drawDolphins(elapsedSim, dt, spd, opFactor);
      }

      if (isTechMasterpiece) {
        drawTechMeshLinks(techSurgeRef.current, opFactor);
        drawTechBusPulses(elapsedSim, techSurgeRef.current, opFactor);
        drawTechPingWave(dt, spd, opFactor);
        drawStarlinkTrain(elapsedSim, dt, spd, opFactor);
      }

      if (isBotanicalMasterpiece) {
        drawBotanicalDewMist(dt, spd, opFactor);
        drawHummingbird(elapsedSim, dt, spd, opFactor);
      }

      if (isRunesMasterpiece) {
        drawFloatingRunes(elapsedSim, dt, spd, runeSurgeRef.current, opFactor);
        drawRunePulseWave(dt, spd, opFactor);
        drawNordicRavens(elapsedSim, dt, spd, opFactor);
      }

      if (isSlavicMasterpiece) {
        drawSlavicParticles(elapsedSim, dt, spd, slavicSurgeRef.current, opFactor);
        drawSlavicWreaths(elapsedSim, dt, spd, opFactor);
        drawSlavicPulseWave(dt, spd, opFactor);
        drawFirebird(elapsedSim, dt, spd, opFactor);
      }

      if (isCelticMasterpiece) {
        drawCelticParticles(elapsedSim, dt, spd, celticSurgeRef.current, opFactor);
        drawCelticWisps(elapsedSim, dt, spd, opFactor);
        drawCelticPulseWave(dt, spd, opFactor);
        drawCelticOwl(elapsedSim, dt, spd, opFactor);
      }

      if (sparksRef.current.length > 0) {
        sparksRef.current = sparksRef.current.filter((sp) => {
          sp.life += dt * spd;
          if (sp.life < 0) return true;
          if (sp.life > sp.maxLife) return false;
          if (sp.isBubble) {
            sp.x += (sp.vx + Math.sin(elapsedSim * 0.06 + sp.maxLife) * 0.35) * dt * spd;
            sp.y += sp.vy * dt * spd;
            const a = Math.max(0, 1 - sp.life / sp.maxLife);
            ctx.save();
            ctx.globalAlpha = a * Math.max(0.45, opFactor);
            ctx.fillStyle = sp.color;
            ctx.strokeStyle = '#ffffff';
            ctx.lineWidth = 0.85;
            ctx.beginPath();
            ctx.arc(sp.x, sp.y, sp.r * (0.75 + 0.45 * (1 - a)), 0, Math.PI * 2);
            ctx.fill();
            ctx.globalAlpha = a * 0.75;
            ctx.stroke();
            ctx.restore();
            return true;
          }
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
  }, [theme, styleMode, isOff, isAtmosphere, isHalloweenMasterpiece, isChristmasMasterpiece, isWinterMasterpiece, isAutumnMasterpiece, isMarch8Masterpiece, isSeaMasterpiece, isTechMasterpiece, isBotanicalMasterpiece, isRunesMasterpiece, isSlavicMasterpiece, isCelticMasterpiece, usesCanvasParticles, effectiveStatic, isAnimated, isInteractive, themeMode, safeDensity, hasSidebar, sidebarCollapsed, fps]);


  // ─── Настроения и действия сцены для панели быстрого выбора ───
  function usePanelControls() {
    const controls = useRef<() => ReturnType<typeof buildControls>>(buildControls);
    controls.current = buildControls;
    const current = [hwMood, xmMood, wtMood, auMood, m8Mood, seaMood, techMood, botMood, runeMood, slavicMood, celticMood].join();
    useEffect(() => publishControls(() => controls.current()), [current, theme]);
  }

  /** Настроение открытой сцены: для разметки (и проверок). */
  const sceneMoods: Partial<Record<AmbientThemeId, string>> = {
    halloween: hwMood, christmas: xmMood, winter: wtMood, autumn: auMood, march8: m8Mood, sea: seaMood,
    tech: techMood, botanical: botMood, runes: runeMood, slavic: slavicMood, celtic: celticMood,
  };

  function buildControls() {
    /** Выбор настроения с залпом искр у правого нижнего угла. */
    function moods<T extends string>(
      order: T[],
      specs: Record<T, { labelRu: string; labelEn: string }>,
      value: T,
      set: (m: T) => void,
      burst: (m: T) => void,
    ) {
      return order.map((id) => ({
        id: id as string,
        labelRu: specs[id].labelRu,
        labelEn: specs[id].labelEn,
        active: value === id,
        run: () => {
          set(id);
          burst(id);
        },
      }));
    }
    const spark = (color: string, count: number, dx = 90, dy = 120) =>
      triggerColorBurstAt(window.innerWidth - dx, window.innerHeight - dy, color, count);
    const act = (labelRu: string, labelEn: string, fn: () => void) => ({
      labelRu,
      labelEn,
      run: () => {
        if (isAnimated && safeDensity > 0) fn();
      },
    });

    switch (theme) {
      case 'halloween':
        return {
          titleRu: 'Огонь и туман («Ночь Самайна»)',
          titleEn: 'Flame & mist mood',
          moods: moods(HALLOWEEN_MOOD_ORDER, HALLOWEEN_MOODS, hwMood, setHwMood, (m) => spark(HALLOWEEN_MOODS[m].mid, 18, 90, 110)),
          actions: [
            act('Запустить ведьму', 'Launch witch', launchWitch),
            act('Пузырьки зелья', 'Brew bubbles', () =>
              triggerColorBurstAt(window.innerWidth - 150, window.innerHeight - 90, HALLOWEEN_MOODS[hwMood].potionA, 18, true)),
          ],
        };
      case 'christmas':
        return {
          titleRu: 'Свет и сияние («Зимняя сказка»)',
          titleEn: 'Sky & aurora mood',
          moods: moods(CHRISTMAS_MOOD_ORDER, CHRISTMAS_MOODS, xmMood, setXmMood, (m) => spark(CHRISTMAS_MOODS[m].mid, 20)),
          actions: [act('Сани с оленем', 'Launch sleigh', launchSleigh), act('Салют', 'Fireworks', launchFireworks)],
        };
      case 'winter':
        return {
          titleRu: 'Свет и мороз («Ледяное царство»)',
          titleEn: 'Frost & light mood',
          moods: moods(WINTER_MOOD_ORDER, WINTER_MOODS, wtMood, setWtMood, (m) => spark(WINTER_MOODS[m].mid, 20)),
          actions: [act('Полярная сова', 'Snowy owl', launchOwl), act('Метель искр', 'Frost flurry', launchFrostFlurry)],
        };
      case 'autumn':
        return {
          titleRu: 'Листва и свет («Золотой листопад»)',
          titleEn: 'Foliage & golden hour mood',
          moods: moods(AUTUMN_MOOD_ORDER, AUTUMN_MOODS, auMood, setAuMood, (m) => spark(AUTUMN_MOODS[m].mid, 20)),
          actions: [act('Вихрь листьев', 'Leaf whirlwind', launchLeafGust), act('Клин птиц', 'Bird flock', launchBirdFlock)],
        };
      case 'march8':
        return {
          titleRu: 'Цветы и свет («Весенний сад»)',
          titleEn: 'Blossoms & dawn mood',
          moods: moods(MARCH8_MOOD_ORDER, MARCH8_MOODS, m8Mood, setM8Mood, (m) => spark(MARCH8_MOODS[m].mid, 22)),
          actions: [act('Салют лепестков', 'Petal shower', launchPetalShower), act('Ласточки', 'Swallows', launchSwallows)],
        };
      case 'sea':
        return {
          titleRu: 'Горизонт и волны («Лазурный горизонт»)',
          titleEn: 'Horizon & ocean mood',
          moods: moods(SEA_MOOD_ORDER, SEA_MOODS, seaMood, setSeaMood, (m) => spark(SEA_MOODS[m].mid, 20)),
          actions: [
            act('Бриз', 'Breeze', launchSeaBreeze),
            act('Парусник', 'Sailboat', gustSailboat),
            act('Дельфины', 'Dolphins', launchDolphins),
          ],
        };
      case 'tech':
        return {
          titleRu: 'Сеть и спутники («Серверная и Starlink»)',
          titleEn: 'NetLab & Starlink mood',
          moods: moods(TECH_MOOD_ORDER, TECH_MOODS, techMood, setTechMood, (m) => spark(TECH_MOODS[m].mid, 14, 135, 130)),
          actions: [
            act('Трафик', 'Traffic', launchTechTraffic),
            act('Спутники', 'Starlink', launchStarlinkTrain),
            act('Пинг', 'Ping', launchTechPing),
          ],
        };
      case 'botanical':
        return {
          titleRu: 'Свет и оранжерея («Стеклянный сад»)',
          titleEn: 'Glasshouse Conservatory mood',
          moods: moods(BOTANICAL_MOOD_ORDER, BOTANICAL_MOODS, botMood, setBotMood, (m) => {
            botSurgeRef.current = Math.max(botSurgeRef.current, 0.65);
            spark(BOTANICAL_MOODS[m].mid, 14, 135, 130);
          }),
          actions: [
            act('Роса', 'Mist', launchBotanicalMist),
            act('Светлячки', 'Fireflies', () => launchFireflyBloom()),
            act('Колибри', 'Bird', launchHummingbird),
          ],
        };
      case 'runes':
        return {
          titleRu: 'Огонь и камни («Каменный круг»)',
          titleEn: 'Elder Futhark Sanctuary mood',
          moods: moods(RUNE_MOOD_ORDER, RUNE_MOODS, runeMood, setRuneMood, (m) => {
            runeSurgeRef.current = Math.max(runeSurgeRef.current, 0.72);
            spark(RUNE_MOODS[m].mid, 14, 135, 130);
          }),
          actions: [
            act('Заклинание', 'Cast', () => launchRuneCast()),
            act('Вороны', 'Ravens', launchRavens),
            act('Очаг', 'Brazier', () => launchBrazierBurst()),
          ],
        };
      case 'slavic':
        return {
          titleRu: 'Узоры и ночь («Купальская ночь»)',
          titleEn: 'Slavic Solstice mood',
          moods: moods(SLAVIC_MOOD_ORDER, SLAVIC_MOODS, slavicMood, setSlavicMood, (m) => {
            slavicSurgeRef.current = Math.max(slavicSurgeRef.current, 0.72);
            spark(SLAVIC_MOODS[m].accent, 14, 135, 130);
          }),
          actions: [
            act('Жар-птица', 'Firebird', launchFirebird),
            act('Венки', 'Wreaths', () => launchKupalaWreath()),
            act('Искры', 'Sparks', () => launchSlavicSparks()),
          ],
        };
      default:
        return {
          titleRu: 'Нагорье и узоры («Роща Друидов»)',
          titleEn: 'Celtic Grove mood',
          moods: moods(CELTIC_MOOD_ORDER, CELTIC_MOODS, celticMood, setCelticMood, (m) => {
            celticSurgeRef.current = Math.max(celticSurgeRef.current, 0.72);
            spark(CELTIC_MOODS[m].accent, 14, 135, 130);
          }),
          actions: [
            act('Сова', 'Owl', launchCelticOwl),
            act('Огоньки', 'Wisps', () => launchCelticWisps()),
            act('Пыльца', 'Pollen', () => launchCelticPollen()),
          ],
        };
    }
  }

  // Анимации CSS внутри SVG рисует главный поток: как и в остальном декоре, двигаем их сами, ~16 раз в секунду.
  const rootRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!isAnimated) return;
    let last = performance.now();
    let found = 0;
    let list: Animation[] = [];
    return onDecorFrame((now) => {
      if (now - found > 600) {
        found = now;
        list = (rootRef.current?.getAnimations?.({ subtree: true }) ?? []).filter((a) => {
          const target = (a.effect as KeyframeEffect | null)?.target;
          return target instanceof SVGElement && Boolean(target.ownerSVGElement);
        });
        list.forEach((a) => a.pause());
      }
      const dt = now - last;
      if (dt < 60) return;
      last = now;
      for (const a of list) a.currentTime = Number(a.currentTime) + Math.min(dt, 200);
    });
  }, [isAnimated]);

  usePanelControls();

  const bottomOffsetClass = raised
    ? `${raised === 'chat' ? 'bottom-[calc(9.75rem+var(--safe-bottom))]' : 'bottom-[calc(7rem+var(--safe-bottom))]'} lg:bottom-[calc(5rem+var(--safe-bottom)+var(--dock-space))]`
    : 'bottom-[calc(4rem+var(--safe-bottom))] lg:bottom-[calc(0.75rem+var(--safe-bottom)+var(--dock-space))]';

  return (
    <div ref={rootRef} className="contents ms-masterpiece" data-testid="ambient-masterpiece" data-scene={theme} data-mood={sceneMoods[theme]}>
      <div data-ambient-layer="true" className="fixed inset-0 overflow-hidden z-[-1] select-none" style={{ opacity: opacityScale }}>
          {/* ===== STYLE 4: «Шедевр» (Halloween Samhain Nocturne / New Year Winter Solstice) ===== */}
          {isHalloweenMasterpiece && (
            <HalloweenMasterpieceBackdrop
              mood={hwMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              bellKey={hwBellKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isChristmasMasterpiece && (
            <ChristmasMasterpieceBackdrop
              mood={xmMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              chimeKey={xmChimeKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isWinterMasterpiece && (
            <WinterMasterpieceBackdrop
              mood={wtMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={wtRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isAutumnMasterpiece && (
            <AutumnMasterpieceBackdrop
              mood={auMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={auRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isMarch8Masterpiece && (
            <March8MasterpieceBackdrop
              mood={m8Mood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={m8RippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isSeaMasterpiece && (
            <SeaMasterpieceBackdrop
              mood={seaMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={seaRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isTechMasterpiece && (
            <TechMasterpieceBackdrop
              mood={techMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              pingKey={techPingKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isBotanicalMasterpiece && (
            <BotanicalMasterpieceBackdrop
              mood={botMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={botRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isRunesMasterpiece && (
            <RunesMasterpieceBackdrop
              mood={runeMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={runeRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isSlavicMasterpiece && (
            <SlavicMasterpieceBackdrop
              mood={slavicMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={slavicRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}
          {isCelticMasterpiece && (
            <CelticMasterpieceBackdrop
              mood={celticMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              parallax={hwParallax}
              rippleKey={celticRippleKey}
              hasSidebar={hasSidebar}
              sidebarCollapsed={sidebarCollapsed}
            />
          )}

      </div>

      {!effectiveStatic && usesCanvasParticles && safeDensity > 0 && (
        <>
          {/* туман за карточками */}
          <canvas ref={bgCanvasRef} className="fixed inset-0 z-[-1]" />
          {/* летающее: на компьютере поверх карточек, на телефоне за ними */}
          <canvas ref={canvasRef} className="fixed inset-0 z-[-1] lg:z-[21]" data-ambient-layer="true" />
        </>
      )}

      {/* ─── Interactive Tier 4 Halloween / New Year Hanging Margins ─── */}
      {!isOff && isHalloweenMasterpiece && (
        <HalloweenInteractiveMargins
          mood={hwMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onLanternBurst={(e, color) => triggerElementBurst(e, color)}
          onRingBell={ringHwBell}
        />
      )}
      {!isOff && isChristmasMasterpiece && (
        <ChristmasInteractiveMargins
          mood={xmMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onBaubleChime={(e, color) => triggerElementBurst(e, color)}
          onLaunchSleigh={ringXmChime}
        />
      )}
      {!isOff && isWinterMasterpiece && (
        <WinterInteractiveMargins
          mood={wtMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onIcicleChime={(e, color) => triggerElementBurst(e, color)}
          onSummonOwl={summonOwlWithRipple}
        />
      )}
      {!isOff && isAutumnMasterpiece && (
        <AutumnInteractiveMargins
          mood={auMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onLeafBurst={(e, color) => {
            triggerElementBurst(e, color);
            if (isAnimated) auGustRef.current = Math.max(auGustRef.current, 0.55);
          }}
          onSummonFlock={summonFlockWithRipple}
        />
      )}
      {!isOff && isMarch8Masterpiece && (
        <March8InteractiveMargins
          mood={m8Mood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onPetalCharmBurst={(e, color) => {
            triggerElementBurst(e, color);
            if (isAnimated) m8GustRef.current = Math.max(m8GustRef.current, 0.55);
          }}
          onSummonSwallows={summonSwallowsWithRipple}
        />
      )}
      {!isOff && isSeaMasterpiece && (
        <SeaInteractiveMargins
          mood={seaMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSeaCharmBurst={(e, color) => {
            triggerElementBurst(e, color, true);
            if (isAnimated) seaSurgeRef.current = Math.max(seaSurgeRef.current, 0.52);
          }}
          onSummonDolphins={summonDolphinsWithRipple}
        />
      )}
      {!isOff && isTechMasterpiece && (
        <TechInteractiveMargins
          mood={techMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSummonSatellites={summonSatellitesWithPing}
        />
      )}
      {!isOff && isBotanicalMasterpiece && (
        <BotanicalInteractiveMargins
          mood={botMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSummonHummingbird={summonHummingbirdWithRipple}
        />
      )}
      {!isOff && isRunesMasterpiece && (
        <RunesInteractiveMargins
          mood={runeMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSummonRavens={summonRavensWithRipple}
        />
      )}
      {!isOff && isSlavicMasterpiece && (
        <SlavicInteractiveMargins
          mood={slavicMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSummonWreath={launchKupalaWreath}
        />
      )}
      {!isOff && isCelticMasterpiece && (
        <CelticInteractiveMargins
          mood={celticMood}
          themeMode={themeMode}
          isAnimated={isAnimated}
          safeSpeed={safeSpeed}
          opacityScale={opacityScale}
          parallax={hwParallax}
          hasSidebar={hasSidebar}
          sidebarCollapsed={sidebarCollapsed}
          lang={lang}
          onSummonWisps={launchCelticWisps}
        />
      )}

      <div
        data-ambient-layer="true"
        className={`fixed right-3 sm:right-5 ${bottomOffsetClass} mb-9 sm:mb-10 z-[-1] lg:z-[22] select-none`}
        style={{ opacity: opacityScale }}
      >
          {isHalloweenMasterpiece ? (
            <HalloweenMasterpieceDiorama
              mood={hwMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleHwMood}
              onBrewPotion={(e) => triggerElementBurst(e, HALLOWEEN_MOODS[hwMood].potionA, true)}
              onLaunchWitch={(e) => {
                triggerElementBurst(e, HALLOWEEN_MOODS[hwMood].core);
                if (isAnimated) launchWitch();
              }}
            />
          ) : isChristmasMasterpiece ? (
            <ChristmasMasterpieceDiorama
              mood={xmMood}
              garlandMode={activeGarlandMode}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleXmMood}
              onOpenGift={(e) => triggerElementBurst(e, CHRISTMAS_MOODS[xmMood].mid)}
              onFireworks={() => {
                if (isAnimated) launchFireworks();
              }}
            />
          ) : isWinterMasterpiece ? (
            <WinterMasterpieceDiorama
              mood={wtMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleWtMood}
              onPulseCrystals={(e) => triggerElementBurst(e, WINTER_MOODS[wtMood].core)}
              onFlurry={() => {
                if (isAnimated) launchFrostFlurry();
              }}
              onSummonOwl={summonOwlWithRipple}
            />
          ) : isAutumnMasterpiece ? (
            <AutumnMasterpieceDiorama
              mood={auMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleAuMood}
              onWarmSteam={(e) => triggerElementBurst(e, AUTUMN_MOODS[auMood].accent)}
              onGust={() => {
                if (isAnimated) launchLeafGust();
              }}
              onSummonFlock={summonFlockWithRipple}
            />
          ) : isMarch8Masterpiece ? (
            <March8MasterpieceDiorama
              mood={m8Mood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleM8Mood}
              onSipTea={(e) => triggerElementBurst(e, MARCH8_MOODS[m8Mood].accent)}
              onPetalShower={() => {
                if (isAnimated) launchPetalShower();
              }}
              onSummonSwallows={summonSwallowsWithRipple}
            />
          ) : isSeaMasterpiece ? (
            <SeaMasterpieceDiorama
              mood={seaMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleSeaMood}
              onPopBottle={(e) => triggerElementBurst(e, SEA_MOODS[seaMood].mid, true)}
              onSeaBreeze={() => {
                if (isAnimated) launchSeaBreeze();
              }}
              onSummonDolphins={summonDolphinsWithRipple}
            />
          ) : isTechMasterpiece ? (
            <TechMasterpieceDiorama
              mood={techMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleTechMood}
              onRackBurst={(e) => {
                triggerElementBurst(e, TECH_MOODS[techMood].ledOk);
                if (isAnimated) launchTechTraffic();
              }}
              onPing={() => {
                if (isAnimated) launchTechPing();
              }}
              onLaunchSatellites={summonSatellitesWithPing}
            />
          ) : isBotanicalMasterpiece ? (
            <BotanicalMasterpieceDiorama
              mood={botMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleBotMood}
              onMistShower={(e) => {
                triggerElementBurst(e, BOTANICAL_MOODS[botMood].accent, true);
                if (isAnimated) launchBotanicalMist();
              }}
              onFireflyBloom={(e) => launchFireflyBloom(e)}
              onSummonHummingbird={summonHummingbirdWithRipple}
            />
          ) : isRunesMasterpiece ? (
            <RunesMasterpieceDiorama
              mood={runeMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleRuneMood}
              onStokeBrazier={(e) => launchBrazierBurst(e)}
              onCastRunes={(e) => launchRuneCast(e)}
              onSummonRavens={summonRavensWithRipple}
            />
          ) : isSlavicMasterpiece ? (
            <SlavicMasterpieceDiorama
              mood={slavicMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleSlavicMood}
              onShakeWheat={(e) => launchSlavicSparks(e)}
              onLaunchWreath={(e) => launchKupalaWreath(e)}
              onSummonFirebird={summonFirebirdWithRipple}
            />
          ) : isCelticMasterpiece ? (
            <CelticMasterpieceDiorama
              mood={celticMood}
              themeMode={themeMode}
              isAnimated={isAnimated}
              safeSpeed={safeSpeed}
              lang={lang}
              onCycleMood={cycleCelticMood}
              onShakeClover={(e) => launchCelticPollen(e)}
              onSummonWisps={(e) => launchCelticWisps(e)}
              onSummonOwl={summonCelticOwlWithRipple}
            />
          ) : null}
      </div>
    </div>
  );
}
