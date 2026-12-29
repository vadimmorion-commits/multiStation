import React from 'react';
import { AppSettings } from '../../types';
import { Icon } from '../Icons';
import { AccordionCard } from '../settings/AccordionCard';
import { AMBIENT_STYLES, AMBIENT_THEMES, GARLAND_MODES, ambientConfig, isWeakDevice } from './meta';
import { DecorLoadHint } from './DecorLoadHint';
import { AmbientPatch, FpsButtons, MotionButtons, StyleButtons, ambientSliders } from './AmbientControls';

const CHOSEN = 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]';
const IDLE =
  'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]';

/** Свёрнутый блок «Декор фона» в «Настройки → Вид и темы»: в заголовке тема, стиль и яркость. */
export const AmbientSettings: React.FC<{
  settings: AppSettings;
  onUpdate: (patch: AmbientPatch) => void;
  open: boolean;
  onToggle: () => void;
}> = ({ settings, onUpdate, open, onToggle }) => {
  const ru = settings.lang === 'ru';
  const cfg = ambientConfig(settings);
  const isOff = cfg.style === 'off';
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  const theme = AMBIENT_THEMES.find((t) => t.id === cfg.theme);
  const style = AMBIENT_STYLES.find((s) => s.id === cfg.style);
  // «3. Атмосфера» → «Атмосфера»
  const styleName = ((ru ? style?.ru : style?.en) ?? '').replace(/^\d\. /, '');
  const status = isOff
    ? ru ? 'Выключен' : 'Off'
    : `${(ru ? theme?.labelRu : theme?.labelEn) ?? cfg.theme} · ${styleName} · ${cfg.opacity}%`;

  const check = (key: 'ambientPanelEnabled' | 'accentFromDecor' | 'garlandEdgeClicks' | 'ambientHolidayHints', label: string) => (
    <label className="inline-flex items-center gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
      <input
        type="checkbox"
        checked={settings[key]}
        onChange={(e) => onUpdate({ [key]: e.target.checked })}
        className="accent-[var(--accent)] shrink-0"
      />
      <span>{label}</span>
    </label>
  );

  return (
    <AccordionCard
      testId="decor-accordion"
      icon="sparkles"
      title={ru ? 'Декор фона' : 'Ambient decor'}
      status={status}
      statusColor={isOff ? 'var(--text-muted)' : 'var(--accent)'}
      open={open}
      onToggle={onToggle}
    >
    <div className="space-y-4" data-testid="ambient-settings">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs text-[var(--text-muted)] max-w-2xl">
          {ru
            ? '11 тем: 5 повседневных и 6 сезонных. У каждой есть уровень «4. Шедевр» с живой сценой. Во время видео, звонка и показа фото движение останавливается.'
            : '11 themes: 5 everyday and 6 seasonal. Each has a “4. Masterpiece” living scene. Motion stops during videos, calls and photo slideshows.'}
        </p>
        {check('ambientPanelEnabled', ru ? 'Кнопка быстрого выбора на экране' : 'Quick panel button on screen')}
      </div>

      <div className="grid grid-cols-2 sm:grid-cols-5 gap-2" role="group" aria-label={ru ? 'Стиль декора' : 'Decor style'}>
        <StyleButtons
          cfg={cfg}
          ru={ru}
          onUpdate={onUpdate}
          className="py-2 px-3 rounded-lg text-xs font-medium border cursor-pointer transition-colors"
          activeClass="border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-ink)]"
          idleClass={IDLE}
        />
      </div>
      <p className="text-[11px] text-[var(--text-muted)]" data-testid="decor-load-note">
        {ru
          ? 'Движущиеся украшения нагружают компьютер. Если он слабый, выберите «Выключено» или неподвижные рисунки.'
          : 'Moving decorations put load on the computer. On a slow one, choose “Off” or still pictures.'}
      </p>
      {!isOff && cfg.motion !== 'static' && (
        <div className="flex flex-wrap items-center gap-2" role="group" aria-label={ru ? 'Плавность украшений' : 'Decoration smoothness'}>
          <span className="text-xs text-[var(--text-secondary)]">{ru ? 'Плавность (30 — для слабых компьютеров):' : 'Smoothness (30 for slow computers):'}</span>
          <FpsButtons
            cfg={cfg}
            ru={ru}
            onUpdate={onUpdate}
            className="px-3 py-1.5 rounded-lg text-xs border cursor-pointer transition-colors"
            activeClass={`${CHOSEN} font-semibold`}
            idleClass={IDLE}
          />
        </div>
      )}
      <DecorLoadHint settings={settings} onUpdate={onUpdate} />

      <div className="space-y-3">
        {(['everyday', 'seasonal'] as const).map((group) => (
          <div key={group} className="space-y-1.5">
            <div className="text-[11px] font-medium uppercase tracking-wider text-[var(--text-muted)]">
              {group === 'everyday' ? (ru ? 'На каждый день' : 'Everyday') : ru ? 'Сезонные и природа' : 'Seasonal & Nature'}
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
              {AMBIENT_THEMES.filter((t) => t.group === group).map((t) => {
                const selected = cfg.theme === t.id && !isOff;
                return (
                  <button
                    key={t.id}
                    type="button"
                    aria-pressed={selected}
                    data-ambient-theme-option={t.id}
                    onClick={() => onUpdate({ ambientTheme: t.id, ambientStyle: isOff ? 'ornament' : cfg.style })}
                    className={`p-2.5 rounded-xl border text-left cursor-pointer transition-colors space-y-0.5 ${
                      selected ? CHOSEN : `${IDLE} hover:border-[var(--border-strong)]`
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 text-xs font-semibold">
                      <span className="truncate">{ru ? t.labelRu : t.labelEn}</span>
                      {selected && <Icon name="check" size={13} className="text-[var(--accent)] shrink-0" />}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] leading-snug">{ru ? t.descRu : t.descEn}</div>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>

      {!isOff && cfg.theme === 'christmas' && (
        <div className="space-y-2 pt-2 border-t border-[var(--border-hairline)]">
          <div className="text-xs font-medium text-[var(--text-secondary)]">{ru ? 'Режим деликатной гирлянды сверху:' : 'Top fairy-light mode:'}</div>
          <div className="flex flex-wrap gap-2">
            {GARLAND_MODES.map((m) => (
              <button
                key={m.id}
                type="button"
                aria-pressed={cfg.garland === m.id}
                onClick={() => onUpdate({ christmasGarlandMode: m.id })}
                className={`px-3 py-1.5 rounded-lg text-xs border cursor-pointer transition-colors ${
                  cfg.garland === m.id ? `${CHOSEN} font-semibold` : IDLE
                }`}
              >
                {ru ? m.labelRu : m.labelEn}
              </button>
            ))}
          </div>
          {check('garlandEdgeClicks', ru ? 'Менять режим нажатием по краю экрана' : 'Change the mode by clicking the screen edge')}
        </div>
      )}

      {!isOff && (
        <div className="space-y-3 pt-2 border-t border-[var(--border-hairline)]">
          <div className="grid grid-cols-3 gap-1.5 max-w-sm" role="group" aria-label={ru ? 'Движение' : 'Motion'}>
            <MotionButtons
              cfg={cfg}
              ru={ru}
              onUpdate={onUpdate}
              className="py-1.5 px-2 rounded-lg text-xs font-medium border cursor-pointer"
              activeClass={CHOSEN}
              idleClass={IDLE}
            />
          </div>
          {(reducedMotion || isWeakDevice) && (
            <p className="text-[11px] text-[var(--text-muted)]">
              {reducedMotion
                ? ru
                  ? 'В системе включено «меньше движения», поэтому рисунки неподвижны.'
                  : 'Your system asks for reduced motion, so the artwork stays still.'
                : ru
                  ? 'Движение расходует заряд, поэтому на этом устройстве сначала выбрана «Статика».'
                  : 'Motion uses battery power, so “Static” is the default on this device.'}
            </p>
          )}
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
            {ambientSliders(cfg, ru).map((s) => (
              <label key={s.key} className="space-y-1">
                <div className="flex justify-between text-[var(--text-secondary)]">
                  <span>{s.label}</span>
                  <span className="tabular-nums">{s.text}</span>
                </div>
                <input
                  type="range"
                  min={s.min}
                  max={s.max}
                  step={s.step}
                  value={s.value}
                  onChange={(e) => onUpdate({ [s.key]: Number(e.target.value) })}
                  className="ms-range w-full"
                />
              </label>
            ))}
          </div>
        </div>
      )}

      <div className="flex flex-wrap gap-x-5 gap-y-2 pt-3 border-t border-[var(--border-hairline)]">
        {check('accentFromDecor', ru ? 'Акцент кнопок в тон декора' : 'Match button accent to decor')}
        {check('ambientHolidayHints', ru ? 'Подсказывать перед праздниками' : 'Suggest a theme before holidays')}
      </div>
    </div>
    </AccordionCard>
  );
};
