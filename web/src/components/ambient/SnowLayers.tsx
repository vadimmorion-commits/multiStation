import React, { memo, useMemo } from 'react';
import { AmbientStyleMode } from '../../types';

/**
 * Падающий снег без перерисовок: три слоя с заранее нарисованным узором, двигается только transform.
 * Это делает видеокарта на каждом кадре экрана, даже когда страница занята. Canvas на весь экран
 * давал 30 кадров рывками, а на 60 вдвое сильнее грузил процессор.
 */
interface Layer {
  /** Сторона повторяющегося квадрата, px; разные у слоёв, чтобы повтор не бросался в глаза. */
  tile: number;
  /** Скорость падения, px/с. */
  fall: number;
  radius: [number, number];
  alpha: [number, number];
  sway: number;
}

const LAYERS: Layer[] = [
  { tile: 560, fall: 30, radius: [1, 2.1], alpha: [0.26, 0.5], sway: 9 },
  { tile: 720, fall: 55, radius: [1.6, 3.4], alpha: [0.38, 0.7], sway: 14 },
  { tile: 880, fall: 80, radius: [3.1, 5.6], alpha: [0.28, 0.54], sway: 20 },
];

/** Браузер рисует без видеокарты: движущиеся слои во весь экран для него дороже, чем canvas. */
export const softwareRendering = (() => {
  let known: boolean | undefined;
  return () => {
    if (known !== undefined) return known;
    const gl = document.createElement('canvas').getContext('webgl');
    const info = gl?.getExtension('WEBGL_debug_renderer_info');
    const name = gl && info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : '';
    known = !gl || /swiftshader|llvmpipe|software|basic render/i.test(name);
    gl?.getExtension('WEBGL_lose_context')?.loseContext();
    return known;
  };
})();

const between = ([a, b]: [number, number]) => a + Math.random() * (b - a);

function drawTile(layer: Layer, count: number, rgb: string, style: AmbientStyleMode): string {
  const scale = Math.min(window.devicePixelRatio || 1, 1.5);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = Math.round(layer.tile * scale);
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  ctx.scale(scale, scale);
  for (let i = 0; i < count; i += 1) {
    const r = style === 'engraving' ? between([1.1, 2.4]) : between(layer.radius);
    const alpha = between(layer.alpha);
    const crystal = style === 'ornament' && Math.random() < 0.3;
    const soft = style === 'atmosphere' && layer === LAYERS[2];
    const reach = r * 2.2;
    // Целиком внутри квадрата: на стыке повторов снежинка не разрезается.
    const x = reach + Math.random() * (layer.tile - reach * 2);
    const y = reach + Math.random() * (layer.tile - reach * 2);
    ctx.beginPath();
    if (crystal) {
      ctx.strokeStyle = `rgba(${rgb}, ${alpha})`;
      ctx.lineWidth = 0.85;
      const turn = Math.random() * Math.PI;
      for (let k = 0; k < 3; k += 1) {
        const a = turn + (k * Math.PI) / 3;
        ctx.moveTo(x - Math.cos(a) * r * 1.9, y - Math.sin(a) * r * 1.9);
        ctx.lineTo(x + Math.cos(a) * r * 1.9, y + Math.sin(a) * r * 1.9);
      }
      ctx.stroke();
    } else {
      if (soft) {
        const grad = ctx.createRadialGradient(x, y, 0, x, y, reach);
        grad.addColorStop(0, `rgba(${rgb}, ${alpha})`);
        grad.addColorStop(1, `rgba(${rgb}, 0)`);
        ctx.fillStyle = grad;
      } else {
        ctx.fillStyle = `rgba(${rgb}, ${alpha})`;
      }
      ctx.arc(x, y, soft ? reach : r, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  return canvas.toDataURL();
}

/**
 * Длительность и ход анимации. Для 30 кадров — steps(): ровно по шагу на два кадра экрана 60 Гц. Сдвиг на
 * полкадра уводит границы шагов от самих кадров, иначе они выпадают то раньше, то позже.
 */
function timing(seconds: number, fps: 30 | 60): React.CSSProperties {
  if (fps === 60) return { animationDuration: `${seconds.toFixed(3)}s` };
  const steps = Math.max(1, Math.round(seconds * 30));
  return { animationDuration: `${steps / 30}s`, animationTimingFunction: `steps(${steps})`, animationDelay: `${-1 / 120}s` };
}

export const SnowLayers = memo(function SnowLayers({
  styleMode,
  dark,
  count,
  speed,
  opacity,
  fps,
}: {
  styleMode: AmbientStyleMode;
  dark: boolean;
  /** Сколько снежинок должно быть видно на экране. */
  count: number;
  speed: number;
  /** 0..1 из настройки яркости. */
  opacity: number;
  /** 30 — движение ровными шагами через кадр экрана. */
  fps: 30 | 60;
}) {
  const tiles = useMemo(() => {
    const screen = window.innerWidth * window.innerHeight;
    const rgb = dark ? '226, 238, 255' : '64, 92, 134';
    return LAYERS.map((l) => (count > 0 ? drawTile(l, Math.max(1, Math.round((count / 3) * ((l.tile * l.tile) / screen))), rgb, styleMode) : ''));
  }, [styleMode, dark, count]);
  return (
    <div className="fixed inset-0 pointer-events-none overflow-hidden z-[18]" style={{ opacity }} aria-hidden="true" data-testid="ambient-snow">
      {LAYERS.map((l, i) => (
        <div
          key={l.tile}
          className={`ms-snow-sway-${i} absolute inset-y-0`}
          style={{ left: -l.sway, right: -l.sway, ...timing((5 + i * 2) / speed, fps) }}
        >
          <div
            className={`ms-snow-fall-${i} absolute inset-x-0`}
            style={{
              top: -l.tile,
              height: `calc(100% + ${l.tile}px)`,
              backgroundImage: `url(${tiles[i]})`,
              backgroundSize: `${l.tile}px ${l.tile}px`,
              ...timing(l.tile / (l.fall * speed), fps),
            }}
          />
        </div>
      ))}
    </div>
  );
});
