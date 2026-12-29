import React, { useEffect, useRef, useState } from 'react';
import { AppSettings } from '../../types';
import { Icon } from '../Icons';
import { AMBIENT_THEMES, GARLAND_MODES, ambientConfig } from './meta';
import { AmbientPatch, FpsButtons, MotionButtons, StyleButtons, ambientSliders } from './AmbientControls';
import { useSceneControls } from './masterpiece/store';

const CHIP = 'px-2 py-1 rounded-md text-[11px] font-medium cursor-pointer transition-colors truncate border';
const CHIP_ON = 'bg-[var(--bg-active)] text-[var(--accent)] border-[var(--accent)]/40';
const CHIP_OFF = 'bg-[var(--bg-subtle)] text-[var(--text-secondary)] border-transparent hover:text-[var(--text-primary)]';
const CAPTION = 'text-[10px] font-medium uppercase tracking-wider text-[var(--text-muted)]';

/** Плавающая панель быстрого выбора декора: лист снизу на телефоне, карточка у бокового меню на компьютере. */
const AmbientPanel: React.FC<{
  settings: AppSettings;
  /** Внизу открыт мини-плеер. */
  hasBottomBar: boolean;
  /** На телефоне кнопка закрыла бы поле ввода сообщения. */
  hideOnPhone: boolean;
  onUpdate: (patch: AmbientPatch) => void;
}> = ({ settings, hasBottomBar, hideOnPhone, onUpdate }) => {
  const [open, setOpen] = useState(false);
  const toggleRef = useRef<HTMLButtonElement | null>(null);
  const closeRef = useRef<HTMLButtonElement | null>(null);
  const wasOpen = useRef(false);
  const ru = settings.lang === 'ru';
  const cfg = ambientConfig(settings);
  const isOff = cfg.style === 'off';
  // Настроения и действия есть только у открытой сцены «Шедевр».
  const scene = useSceneControls();

  useEffect(() => {
    if (open) closeRef.current?.focus();
    else if (wasOpen.current) toggleRef.current?.focus();
    wasOpen.current = open;
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open]);

  const desktopPlace = `lg:left-[17rem] ${
    hasBottomBar ? 'lg:bottom-[calc(5.75rem+var(--safe-bottom)+var(--dock-space))]' : 'lg:bottom-[calc(0.75rem+var(--safe-bottom)+var(--dock-space))]'
  }`;
  const phone = hideOnPhone ? 'max-lg:hidden' : '';

  if (!open) {
    return (
      <button
        ref={toggleRef}
        type="button"
        data-testid="ambient-panel-toggle"
        onClick={() => setOpen(true)}
        aria-label={ru ? 'Открыть панель декора' : 'Open decor panel'}
        className={`fixed left-3 ${
          hasBottomBar ? 'bottom-[calc(7.75rem+var(--safe-bottom))]' : 'bottom-[calc(4rem+var(--safe-bottom))]'
        } ${desktopPlace} ${phone} z-[38] ms-card px-2.5 py-1.5 shadow-lg text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--accent)] inline-flex items-center gap-1.5 cursor-pointer`}
      >
        <Icon name="sparkles" size={13} className="text-[var(--accent)]" />
        <span className="ms-decor-label hidden sm:inline">{ru ? 'Декор' : 'Decor'}</span>
      </button>
    );
  }

  return (
    <>
      <div className={`sm:hidden fixed inset-0 z-[37] bg-black/35 ${phone}`} onClick={() => setOpen(false)} aria-hidden="true" />
      <div
        role="region"
        aria-label={ru ? 'Декор фона' : 'Ambient decor'}
        data-testid="ambient-panel"
        className={`fixed inset-x-0 bottom-0 sm:inset-x-auto sm:left-3 ${
          hasBottomBar ? 'sm:bottom-[calc(7.75rem+var(--safe-bottom))]' : 'sm:bottom-[calc(4rem+var(--safe-bottom))]'
        } ${desktopPlace} ${phone} z-[38] ms-card rounded-b-none rounded-t-2xl sm:rounded-xl px-4 pt-2.5 pb-[calc(0.9rem+var(--safe-bottom))] sm:px-3.5 sm:py-2.5 shadow-2xl border-[var(--accent)]/35 sm:w-[456px] max-h-[76dvh] overflow-y-auto overscroll-contain space-y-2`}
      >
        {/* На телефоне заголовок прилипает: «Закрыть» остаётся под пальцем при прокрутке списка */}
        <div className="sticky -top-2.5 z-10 -mx-4 -mt-2.5 px-4 pt-2.5 pb-2 bg-[var(--bg-surface)] border-b border-[var(--border-hairline)] sm:static sm:mx-0 sm:mt-0 sm:px-0 sm:pt-0 sm:pb-0 sm:border-0 sm:bg-transparent space-y-1.5">
        <div className="sm:hidden w-10 h-1 rounded-full bg-[var(--border-strong)] mx-auto" aria-hidden="true" />
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11px] font-semibold text-[var(--text-primary)] inline-flex items-center gap-1.5">
            <Icon name="sparkles" size={13} className="text-[var(--accent)]" />
            <span>{ru ? 'Декор фона' : 'Ambient decor'}</span>
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => onUpdate({ ambientPanelEnabled: false })}
              title={
                ru
                  ? 'Убрать кнопку с экрана (вернуть: Настройки → Вид и темы)'
                  : 'Remove the button (restore it in Settings → Appearance)'
              }
              className="text-[10px] font-medium px-1.5 py-1 rounded text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer transition-colors"
            >
              {ru ? 'Убрать' : 'Hide'}
            </button>
            <button
              ref={closeRef}
              type="button"
              onClick={() => setOpen(false)}
              className="min-w-[36px] min-h-[36px] sm:min-w-0 sm:min-h-0 p-1.5 sm:p-1 flex items-center justify-center rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
              aria-label={ru ? 'Свернуть панель декора' : 'Collapse decor panel'}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        </div>
        </div>

        {(['everyday', 'seasonal'] as const).map((group) => (
          <div key={group} className="space-y-1.5">
            <div className={CAPTION}>
              {group === 'everyday' ? (ru ? 'На каждый день' : 'Everyday') : ru ? 'Сезонные и природа' : 'Seasonal & Nature'}
            </div>
            <div className="grid grid-cols-3 gap-1">
              {AMBIENT_THEMES.filter((t) => t.group === group).map((t) => {
                const selected = cfg.theme === t.id && !isOff;
                return (
                  <button
                    key={t.id}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => onUpdate({ ambientTheme: t.id, ambientStyle: isOff ? 'ornament' : cfg.style })}
                    className={`${CHIP} ${selected ? CHIP_ON : CHIP_OFF}`}
                  >
                    {ru ? t.labelRu : t.labelEn}
                  </button>
                );
              })}
            </div>
          </div>
        ))}

        <div className="grid grid-cols-3 sm:grid-cols-5 gap-1">
          <StyleButtons
            cfg={cfg}
            ru={ru}
            onUpdate={onUpdate}
            className="px-1 py-1 rounded-md text-[10px] sm:text-[11px] font-medium cursor-pointer transition-colors whitespace-nowrap"
            activeClass="bg-[var(--accent)] text-[var(--accent-ink)]"
            idleClass="bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
          />
        </div>
        <p className="text-[10px] leading-snug text-[var(--text-muted)]">
          {ru ? 'Движение нагружает компьютер: на слабом лучше выключить.' : 'Motion puts load on the computer: turn it off on a slow one.'}
        </p>

        {cfg.style === 'masterpiece' && scene && (
          <div className="space-y-1.5 pt-0.5 border-t border-[var(--border-hairline)]" data-testid="ambient-scene-controls">
            <div className={CAPTION}>{ru ? scene.titleRu : scene.titleEn}</div>
            <div className="grid grid-cols-3 gap-1">
              {scene.moods.map((m) => (
                <button key={m.id} type="button" aria-pressed={m.active} onClick={m.run} className={`${CHIP} ${m.active ? CHIP_ON : CHIP_OFF}`}>
                  {ru ? m.labelRu : m.labelEn}
                </button>
              ))}
            </div>
            <div className="grid grid-cols-3 gap-1">
              {scene.actions.map((a) => (
                <button key={a.labelEn} type="button" onClick={a.run} disabled={cfg.motion === 'static'} className={`${CHIP} ${CHIP_OFF} disabled:opacity-50`}>
                  {ru ? a.labelRu : a.labelEn}
                </button>
              ))}
            </div>
          </div>
        )}

        {!isOff && (
          <div className="space-y-1.5 pt-0.5">
            <div className="flex items-center gap-0.5 p-0.5 rounded-md bg-[var(--bg-subtle)]">
              <MotionButtons
                cfg={cfg}
                ru={ru}
                onUpdate={onUpdate}
                className="flex-1 py-1 rounded text-[11px] font-medium cursor-pointer"
                activeClass="bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm"
                idleClass="text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              />
            </div>
            {cfg.motion !== 'static' && (
              <div className="flex items-center gap-0.5 p-0.5 rounded-md bg-[var(--bg-subtle)]" role="group" aria-label={ru ? 'Плавность украшений' : 'Decoration smoothness'}>
                <FpsButtons
                  cfg={cfg}
                  ru={ru}
                  onUpdate={onUpdate}
                  className="flex-1 py-1 rounded text-[11px] font-medium cursor-pointer"
                  activeClass="bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm"
                  idleClass="text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                />
              </div>
            )}
            {ambientSliders(cfg, ru).map((s) => (
              <label key={s.key} className="flex items-center gap-2.5 text-[11px] text-[var(--text-secondary)] tabular-nums">
                <span className="w-[104px] shrink-0">{s.label}</span>
                <input
                  type="range"
                  min={s.min}
                  max={s.max}
                  step={s.step}
                  value={s.value}
                  onChange={(e) => onUpdate({ [s.key]: Number(e.target.value) })}
                  className="ms-range flex-1 min-w-0"
                />
                <span className="w-9 text-right font-medium text-[var(--text-primary)] shrink-0">{s.text}</span>
              </label>
            ))}
            {cfg.theme === 'christmas' && (
              <div className="space-y-1 pt-0.5">
                <div className={CAPTION}>{ru ? 'Режим гирлянды' : 'Garland mode'}</div>
                <div className="grid grid-cols-3 gap-1">
                  {GARLAND_MODES.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      aria-pressed={cfg.garland === m.id}
                      onClick={() => onUpdate({ christmasGarlandMode: m.id })}
                      className={`${CHIP} ${cfg.garland === m.id ? CHIP_ON : CHIP_OFF}`}
                    >
                      {ru ? m.shortRu : m.shortEn}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </>
  );
};

export default AmbientPanel;
