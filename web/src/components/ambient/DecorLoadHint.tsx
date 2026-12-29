import React, { useEffect, useState } from 'react';
import { AppSettings } from '../../types';
import { Icon } from '../Icons';
import { AmbientPatch } from './AmbientControls';
import { ambientConfig } from './meta';

/** Отметка «уже предлагали и получили ответ» на этом устройстве. */
const ANSWERED_KEY = 'ms_decor_load_hint';
const MIN_FPS = 40;

/** Мало ядер или памяти. */
const slowHardware = () => {
  const memory = (navigator as Navigator & { deviceMemory?: number }).deviceMemory;
  return (navigator.hardwareConcurrency || 8) <= 4 || (memory !== undefined && memory <= 4);
};

/** Кадров в секунду за три секунды; null — окно скрывали, замер не годится. */
function measureFps(done: (fps: number | null) => void): () => void {
  let id = 0;
  let frames = 0;
  let start = 0;
  let hidden = document.hidden;
  const tick = (now: number) => {
    hidden = hidden || document.hidden;
    if (!start) start = now;
    else frames += 1;
    if (now - start < 3000) id = window.requestAnimationFrame(tick);
    else done(hidden ? null : (frames * 1000) / (now - start));
  };
  // Первые секунды после включения страница ещё загружает рисунки.
  const timer = window.setTimeout(() => (id = window.requestAnimationFrame(tick)), 3000);
  return () => {
    window.clearTimeout(timer);
    window.cancelAnimationFrame(id);
  };
}

/**
 * Разовое предложение на слабом или не успевающем рисовать устройстве. Сам декор не выключается:
 * решает человек.
 */
export const DecorLoadHint: React.FC<{
  settings: AppSettings;
  onUpdate: (patch: AmbientPatch) => void;
}> = ({ settings, onUpdate }) => {
  const cfg = ambientConfig(settings);
  const moving = cfg.style !== 'off' && cfg.motion !== 'static';
  const [answered, setAnswered] = useState(() => localStorage.getItem(ANSWERED_KEY) === '1');
  const [slow, setSlow] = useState(slowHardware);

  useEffect(() => {
    if (!moving || answered || slow) return;
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    return measureFps((fps) => fps !== null && fps < MIN_FPS && setSlow(true));
  }, [moving, answered, slow, cfg.style, cfg.theme]);

  if (!moving || answered || !slow) return null;
  const ru = settings.lang === 'ru';
  const answer = (patch?: AmbientPatch) => {
    localStorage.setItem(ANSWERED_KEY, '1');
    setAnswered(true);
    if (patch) onUpdate(patch);
  };
  return (
    <div className="ms-card mb-5 px-4 py-3 flex flex-wrap items-center gap-x-4 gap-y-2" role="status" data-testid="decor-load-hint">
      <Icon name="info" size={16} className="text-[var(--accent)] shrink-0" />
      <div className="flex-1 min-w-[12rem] text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Похоже, движущиеся украшения нагружают это устройство: интерфейс может подтормаживать.'
          : 'Moving decorations seem to strain this device: the interface may stutter.'}
      </div>
      <div className="flex flex-wrap gap-2">
        {cfg.fps === 60 && (
          <button type="button" className="ms-btn-primary text-xs" onClick={() => answer({ ambientFps: 30 })}>
            {ru ? '30 кадров в секунду' : '30 frames per second'}
          </button>
        )}
        <button type="button" className="ms-btn-secondary text-xs" onClick={() => answer({ ambientMotion: 'static' })}>
          {ru ? 'Остановить движение' : 'Stop motion'}
        </button>
        <button type="button" className="ms-btn-secondary text-xs" onClick={() => answer({ ambientStyle: 'off' })}>
          {ru ? 'Выключить украшения' : 'Turn off'}
        </button>
        <button type="button" className="ms-btn-ghost text-xs" onClick={() => answer()}>
          {ru ? 'Оставить как есть' : 'Keep'}
        </button>
      </div>
    </div>
  );
};
