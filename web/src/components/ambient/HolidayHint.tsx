import React from 'react';
import { AppSettings, AmbientThemeId } from '../../types';
import { Icon } from '../Icons';
import { ambientConfig, currentHoliday } from './meta';
import { AmbientPatch } from './AmbientControls';

const TEXT: Partial<Record<AmbientThemeId, { ru: [string, string]; en: [string, string] }>> = {
  christmas: {
    ru: ['Украсить к Новому году?', 'Еловые ветки, игрушки и гирлянда по краю экрана.'],
    en: ['Decorate for the holidays?', 'Spruce boughs, baubles and a garland around the screen.'],
  },
  march8: {
    ru: ['Украсить к 8 Марта?', 'Тюльпаны, мимоза и лепестки.'],
    en: ['Decorate for spring?', 'Tulips, mimosa and blossom petals.'],
  },
  halloween: {
    ru: ['Украсить к Хэллоуину?', 'Тыква, паутина и летучие мыши.'],
    en: ['Decorate for Halloween?', 'A pumpkin, spiderwebs and bats.'],
  },
};

/** Предложение включить праздничный декор: одна строка в «Обзоре», один раз на праздник. */
export const HolidayHint: React.FC<{
  settings: AppSettings;
  onUpdate: (patch: AmbientPatch) => void;
  onNotify: (msg: string) => void;
}> = ({ settings, onUpdate, onNotify }) => {
  const holiday = currentHoliday(new Date());
  const text = holiday && TEXT[holiday.theme];
  if (!holiday || !text || !settings.ambientHolidayHints || settings.ambientHintSeen === holiday.key) return null;
  const cfg = ambientConfig(settings);
  if (cfg.style !== 'off' && cfg.theme === holiday.theme) return null;
  const ru = settings.lang === 'ru';
  const [title, desc] = ru ? text.ru : text.en;
  return (
    <div
      className="ms-card mb-5 px-4 py-3 flex flex-wrap items-center gap-x-4 gap-y-2"
      role="status"
      data-testid="holiday-hint"
      data-holiday={holiday.theme}
    >
      <Icon name="sparkles" size={16} className="text-[var(--accent)] shrink-0" />
      <div className="flex-1 min-w-[12rem]">
        <div className="text-sm font-semibold text-[var(--text-primary)]">{title}</div>
        <div className="text-xs text-[var(--text-secondary)]">{desc}</div>
      </div>
      <div className="flex gap-2">
        <button
          type="button"
          className="ms-btn-primary text-xs"
          onClick={() => {
            onUpdate({
              ambientTheme: holiday.theme,
              ambientStyle: cfg.style === 'off' ? 'ornament' : cfg.style,
              ambientHintSeen: holiday.key,
            });
            onNotify(ru ? 'Готово. Изменить или выключить: Настройки → Внешний вид' : 'Done. Change or turn off: Settings → Appearance');
          }}
        >
          {ru ? 'Украсить' : 'Decorate'}
        </button>
        <button type="button" className="ms-btn-ghost text-xs" onClick={() => onUpdate({ ambientHintSeen: holiday.key })}>
          {ru ? 'Не сейчас' : 'Not now'}
        </button>
      </div>
    </div>
  );
};
