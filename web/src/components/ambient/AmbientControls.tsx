import React from 'react';
import { AppSettings } from '../../types';
import { AMBIENT_MOTIONS, AMBIENT_STYLES, AmbientConfig, hasFloatingObjects } from './meta';

/** Общие элементы управления декором для Настроек и панели быстрого выбора. */

export type AmbientPatch = Partial<AppSettings>;

interface Slider {
  key: 'ambientOpacity' | 'ambientSpeed' | 'ambientDensity';
  label: string;
  value: number;
  text: string;
  min: number;
  max: number;
  step: number;
}

/** Ползунки, у которых есть действие в текущем режиме. */
export function ambientSliders(cfg: AmbientConfig, ru: boolean): Slider[] {
  const list: Slider[] = [
    {
      key: 'ambientOpacity',
      label: ru ? 'Яркость рисунков' : 'Opacity',
      value: cfg.opacity,
      text: `${cfg.opacity}%`,
      min: 5,
      max: 100,
      step: 5,
    },
  ];
  if (cfg.motion !== 'static') {
    list.push({
      key: 'ambientSpeed',
      label: ru ? 'Скорость' : 'Speed',
      value: cfg.speed,
      text: `${cfg.speed.toFixed(1)}×`,
      min: 0.2,
      max: 2.5,
      step: 0.1,
    });
    if (hasFloatingObjects(cfg.theme, cfg.style)) {
      list.push({
        key: 'ambientDensity',
        label: ru ? 'Количество' : 'Density',
        value: cfg.density,
        text: `${Math.round(cfg.density * 100)}%`,
        min: 0,
        max: 2.5,
        step: 0.1,
      });
    }
  }
  return list;
}

export const StyleButtons: React.FC<{
  cfg: AmbientConfig;
  ru: boolean;
  onUpdate: (patch: AmbientPatch) => void;
  className: string;
  activeClass: string;
  idleClass: string;
}> = ({ cfg, ru, onUpdate, className, activeClass, idleClass }) => (
  <>
    {AMBIENT_STYLES.map((s) => (
      <button
        key={s.id}
        type="button"
        aria-pressed={cfg.style === s.id}
        data-ambient-style-option={s.id}
        onClick={() => onUpdate({ ambientStyle: s.id })}
        className={`${className} ${cfg.style === s.id ? activeClass : idleClass}`}
      >
        {ru ? s.ru : s.en}
      </button>
    ))}
  </>
);

export const MotionButtons: React.FC<{
  cfg: AmbientConfig;
  ru: boolean;
  onUpdate: (patch: AmbientPatch) => void;
  className: string;
  activeClass: string;
  idleClass: string;
}> = ({ cfg, ru, onUpdate, className, activeClass, idleClass }) => (
  <>
    {AMBIENT_MOTIONS.map((m) => (
      <button
        key={m.id}
        type="button"
        aria-pressed={cfg.motion === m.id}
        data-ambient-motion-option={m.id}
        onClick={() => onUpdate({ ambientMotion: m.id })}
        className={`${className} ${cfg.motion === m.id ? activeClass : idleClass}`}
      >
        {ru ? m.ru : m.en}
      </button>
    ))}
  </>
);

/** Плавность летящих украшений: 30 кадров вдвое реже перерисовывают экран. */
export const FpsButtons: React.FC<{
  cfg: AmbientConfig;
  ru: boolean;
  onUpdate: (patch: AmbientPatch) => void;
  className: string;
  activeClass: string;
  idleClass: string;
}> = ({ cfg, ru, onUpdate, className, activeClass, idleClass }) => (
  <>
    {([60, 30] as const).map((fps) => (
      <button
        key={fps}
        type="button"
        aria-pressed={cfg.fps === fps}
        data-ambient-fps-option={fps}
        onClick={() => onUpdate({ ambientFps: fps })}
        className={`${className} ${cfg.fps === fps ? activeClass : idleClass}`}
      >
        {fps} {ru ? 'кадров/с' : 'fps'}
      </button>
    ))}
  </>
);
