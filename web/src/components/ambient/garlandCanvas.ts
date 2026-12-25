import type { ChristmasGarlandMode } from '../../types';

/**
 * Лампочки гирлянды на canvas. Их полторы сотни, и мигание отдельных элементов SVG занимало больше половины
 * времени главного потока; те же фигуры, нарисованные заранее и выведенные на canvas, почти ничего не стоят.
 */

export interface GarlandBulb {
  id: string;
  x: number;
  y: number;
  rot: number; // angle of bulb socket pointing inward toward screen center
  idx: number;
  side: 'top' | 'right' | 'bottom' | 'left';
}

export interface BulbLook {
  haloR: number;
  coreR: number;
  haloAlpha: number;
  bodyAlpha: number;
}

/** Расстояние от провода до центра лампочки. */
const BULB_Y = 6.2;
/** Самая крупная лампочка в кадре (режим «Бегущие огни»). */
const MAX_SCALE = 1.22;

type Key = [at: number, opacity: number, scale: number];

const TWINKLE: Key[] = [[0, 0.32, 0.84], [0.5, 1, 1.16], [1, 0.32, 0.84]];
const CHASE: Key[] = [[0, 1, 1.22], [0.18, 1, 1.22], [0.36, 0.22, 0.8], [1, 0.22, 0.8]];
const ALT_A: Key[] = [[0, 1, 1.14], [0.46, 1, 1.14], [0.54, 0.18, 0.78], [0.96, 0.18, 0.78], [1, 1, 1.14]];
const ALT_B: Key[] = [[0, 0.18, 0.78], [0.46, 0.18, 0.78], [0.54, 1, 1.14], [0.96, 1, 1.14], [1, 0.18, 0.78]];
const PULSE: Key[] = [[0, 0.36, 0.88], [0.5, 1, 1.12], [1, 0.36, 0.88]];

/** cubic-bezier(.42, 0, .58, 1), то есть ease-in-out из CSS. */
const EASE = Array.from({ length: 65 }, (_, i) => {
  const x = i / 64;
  let lo = 0;
  let hi = 1;
  for (let k = 0; k < 24; k += 1) {
    const t = (lo + hi) / 2;
    if (3 * 0.42 * t * (1 - t) ** 2 + 3 * 0.58 * t * t * (1 - t) + t ** 3 < x) lo = t;
    else hi = t;
  }
  return 3 * lo * lo * (1 - lo) + lo ** 3;
});

function sample(keys: Key[], eased: boolean, phase: number): [opacity: number, scale: number] {
  let i = 1;
  while (keys[i][0] < phase) i += 1;
  const [t0, o0, s0] = keys[i - 1];
  const [t1, o1, s1] = keys[i];
  const x = (phase - t0) / (t1 - t0);
  const k = eased ? EASE[Math.round(x * 64)] : x;
  return [o0 + (o1 - o0) * k, s0 + (s1 - s0) * k];
}

/** Яркость и размер лампочки; время в секундах. */
function bulbState(mode: ChristmasGarlandMode, idx: number, time: number, speed: number): [number, number] {
  const at = (duration: number, shift: number) => ((time + shift) / duration) % 1;
  switch (mode) {
    case 'steady':
      return [1, 1];
    case 'chase':
      return sample(CHASE, false, at(2.1 / speed, ((idx % 6) * 0.35) / speed));
    case 'alternate':
      return sample(idx % 2 === 0 ? ALT_A : ALT_B, true, at(1.7 / speed, 0));
    case 'pulse':
      return sample(PULSE, true, at(3.2 / speed, 0));
    case 'warm':
      return sample(TWINKLE, true, at((2.4 + (idx % 4) * 0.42) / speed, (idx * 0.55) % 2.8));
    default:
      return sample(TWINKLE, true, at((1.6 + (idx % 5) * 0.34) / speed, (idx * 0.43) % 2.4));
  }
}

function drawSprite(color: string, look: BulbLook, half: number, resolution: number): HTMLCanvasElement {
  const sprite = document.createElement('canvas');
  sprite.width = Math.ceil(half * 2 * resolution);
  sprite.height = sprite.width;
  const ctx = sprite.getContext('2d');
  if (!ctx) return sprite;
  ctx.scale(resolution, resolution);
  ctx.translate(half, half - BULB_Y);
  const circle = (y: number, r: number, fill: string, alpha: number) => {
    ctx.globalAlpha = alpha;
    ctx.fillStyle = fill;
    ctx.beginPath();
    ctx.arc(0, y, r, 0, Math.PI * 2);
    ctx.fill();
  };
  circle(BULB_Y, look.haloR, color, look.haloAlpha);
  // Teardrop LED diode
  const r = look.coreR;
  ctx.globalAlpha = look.bodyAlpha;
  ctx.beginPath();
  ctx.moveTo(0, 2.8);
  ctx.bezierCurveTo(r * 1.1, 3.8, r, 7.6, 0, BULB_Y + r * 1.25);
  ctx.bezierCurveTo(-r, 7.6, -r * 1.1, 3.8, 0, 2.8);
  ctx.fill();
  // Specular white diode filament core
  circle(6, Math.max(1, r * 0.44), '#ffffff', 0.9);
  return sprite;
}

/** Готовит холст под размер окна и возвращает рисование кадра: `time` в секундах, `null` — все лампочки горят ровно. */
export function createGarlandPainter(
  canvas: HTMLCanvasElement,
  bulbs: GarlandBulb[],
  size: { w: number; h: number },
  colors: string[],
  look: BulbLook,
  mode: ChristmasGarlandMode,
): (time: number | null, speed: number) => void {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.floor(size.w * dpr);
  canvas.height = Math.floor(size.h * dpr);
  const ctx = canvas.getContext('2d');
  if (!ctx) return () => {};
  const half = look.haloR + 1;
  const sprites = colors.map((c) => drawSprite(c, look, half, dpr * MAX_SCALE));
  return (time, speed) => {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (const b of bulbs) {
      const [opacity, scale] = time === null ? [1, 1] : bulbState(mode, b.idx, time, speed);
      const rad = (b.rot * Math.PI) / 180;
      const cos = Math.cos(rad) * dpr;
      const sin = Math.sin(rad) * dpr;
      ctx.setTransform(cos, sin, -sin, cos, b.x * dpr, b.y * dpr);
      ctx.globalAlpha = opacity;
      ctx.drawImage(sprites[b.idx % sprites.length], -half * scale, BULB_Y - half * scale, half * 2 * scale, half * 2 * scale);
    }
  };
}
