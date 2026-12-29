import type { ChristmasGarlandMode } from '../../types';

/**
 * Огоньки верхней гирлянды на canvas: мигание отдельных элементов SVG занимает заметную часть главного потока,
 * а те же фигуры, нарисованные заранее и выведенные на canvas, почти ничего не стоят.
 */

export interface GarlandBulb {
  x: number;
  y: number;
  idx: number;
  /** Радиус самой лампочки. */
  r: number;
}

export interface BulbLook {
  glowR: number;
  /** Прозрачность ореола в центре и на 38 % радиуса; `null` в `flatGlow` — ореол с переходом. */
  glow: [center: number, middle: number];
  /** Гравюра: ореол ровным кругом этой прозрачности вместо перехода. */
  flatGlow: number | null;
  bodyAlpha: number;
  coreAlpha: number;
}

/** Самая крупная лампочка в кадре. */
const MAX_SCALE = 1.08;

type Key = [at: number, opacity: number, scale: number];

const TWINKLE: Key[] = [[0, 0.48, 0.92], [0.5, 1, 1.06], [1, 0.48, 0.92]];
const CHASE: Key[] = [[0, 1, 1.08], [0.2, 1, 1.08], [0.45, 0.36, 0.9], [1, 0.36, 0.9]];
const ALT_A: Key[] = [[0, 1, 1.05], [0.44, 1, 1.05], [0.56, 0.34, 0.9], [0.94, 0.34, 0.9], [1, 1, 1.05]];
const ALT_B: Key[] = [[0, 0.34, 0.9], [0.44, 0.34, 0.9], [0.56, 1, 1.05], [0.94, 1, 1.05], [1, 0.34, 0.9]];
const PULSE: Key[] = [[0, 0.45, 0.94], [0.5, 0.96, 1.05], [1, 0.45, 0.94]];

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
      return sample(CHASE, false, at(3.4 / speed, ((idx % 8) * 0.42) / speed));
    case 'alternate':
      return sample(idx % 2 === 0 ? ALT_A : ALT_B, true, at(2.8 / speed, 0));
    case 'pulse':
      return sample(PULSE, true, at(4.8 / speed, 0));
    case 'warm':
      return sample(TWINKLE, true, at((3.4 + (idx % 4) * 0.6) / speed, (idx * 0.72) % 3.8));
    default:
      return sample(TWINKLE, true, at((2.8 + (idx % 5) * 0.55) / speed, (idx * 0.67) % 3.4));
  }
}

function drawSprite(color: string, r: number, look: BulbLook, half: number, resolution: number): HTMLCanvasElement {
  const sprite = document.createElement('canvas');
  sprite.width = Math.ceil(half * 2 * resolution);
  sprite.height = sprite.width;
  const ctx = sprite.getContext('2d');
  if (!ctx) return sprite;
  ctx.scale(resolution, resolution);
  ctx.translate(half, half);
  const circle = (radius: number, fill: string | CanvasGradient, alpha: number) => {
    ctx.globalAlpha = alpha;
    ctx.fillStyle = fill;
    ctx.beginPath();
    ctx.arc(0, 0, radius, 0, Math.PI * 2);
    ctx.fill();
  };
  if (look.flatGlow !== null) {
    circle(look.glowR, color, look.flatGlow);
  } else {
    // цвета палитры заданы как #rrggbb, прозрачность дописывается двумя знаками
    const stop = (alpha: number) => color + Math.round(alpha * 255).toString(16).padStart(2, '0');
    const gradient = ctx.createRadialGradient(0, 0, 0, 0, 0, look.glowR);
    gradient.addColorStop(0, stop(look.glow[0]));
    gradient.addColorStop(0.38, stop(look.glow[1]));
    gradient.addColorStop(1, stop(0));
    circle(look.glowR, gradient, 1);
  }
  circle(r, color, look.bodyAlpha);
  circle(Math.max(0.65, r * 0.46), '#ffffff', look.coreAlpha);
  return sprite;
}

/** Готовит холст и возвращает рисование кадра: `time` в секундах, `null` — все лампочки горят ровно. */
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
  const half = look.glowR + 1;
  const sprites = new Map<string, HTMLCanvasElement>();
  const spriteFor = (b: GarlandBulb) => {
    const color = colors[b.idx % colors.length];
    const key = `${color}/${b.r}`;
    let sprite = sprites.get(key);
    if (!sprite) sprites.set(key, (sprite = drawSprite(color, b.r, look, half, dpr * MAX_SCALE)));
    return sprite;
  };
  return (time, speed) => {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    for (const b of bulbs) {
      const [opacity, scale] = time === null ? [1, 1] : bulbState(mode, b.idx, time, speed);
      ctx.globalAlpha = opacity;
      ctx.drawImage(spriteFor(b), b.x - half * scale, b.y - half * scale, half * 2 * scale, half * 2 * scale);
    }
  };
}
