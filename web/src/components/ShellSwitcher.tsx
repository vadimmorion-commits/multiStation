import React from 'react';
import { createPortal } from 'react-dom';
import { Lang, UiShell } from '../types';
import { useModal } from '../lib/useModal';
import { Icon } from './Icons';

export const SHELL_OPTIONS: {
  id: UiShell;
  labelRu: string;
  labelEn: string;
  descRu: string;
  descEn: string;
  badgeRu?: string;
  badgeEn?: string;
}[] = [
  {
    id: 'classic',
    labelRu: 'Классика',
    labelEn: 'Classic',
    descRu: 'Левая панель с разделами и привычное меню',
    descEn: 'Left navigation sidebar with full section groups',
  },
  {
    id: 'dock',
    labelRu: 'Воздушная',
    labelEn: 'Airy Dock',
    descRu: 'Без боковой панели: верхняя шапка + нижний док и максимум фона',
    descEn: 'No sidebar: top bar + floating bottom dock & full decor canvas',
    badgeRu: 'ПК / Планшет',
    badgeEn: 'Desktop / Tab',
  },
  {
    id: 'launcher',
    labelRu: 'Домашний экран',
    labelEn: 'Tile Home',
    descRu: 'Лёгкий плиточный экран с крупными кнопками разделов',
    descEn: 'Lightweight tile launcher with large touch-friendly cards',
    badgeRu: 'Для телефона',
    badgeEn: 'Phone-ready',
  },
];

/** Миниатюра-набросок оболочки. */
export const ShellPreviewThumb: React.FC<{ mode: UiShell; active?: boolean }> = ({ mode, active = false }) => {
  const accent = active ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]';
  const line = 'bg-[var(--border-strong)]/60';
  const card = 'bg-[var(--bg-elevated)] border border-[var(--border-hairline)]';
  const frame = 'w-full h-14 rounded-lg bg-[var(--bg-canvas)] border border-[var(--border-hairline)] p-1 flex gap-1 overflow-hidden';

  if (mode === 'classic') {
    return (
      <div aria-hidden="true" className={frame}>
        <div className={`w-6 rounded ${card} p-1 flex flex-col gap-1`}>
          <div className={`h-1.5 w-3 rounded-sm ${accent}`} />
          <div className={`h-1 w-full rounded-sm ${line}`} />
          <div className={`h-1 w-4/5 rounded-sm ${line}`} />
          <div className={`h-1 w-full rounded-sm ${line}`} />
        </div>
        <div className="flex-1 flex flex-col gap-1">
          <div className={`h-2 rounded-sm ${card}`} />
          <div className="flex-1 grid grid-cols-2 gap-1">
            <div className={`rounded ${card}`} />
            <div className={`rounded ${card}`} />
          </div>
        </div>
      </div>
    );
  }

  if (mode === 'dock') {
    return (
      <div aria-hidden="true" className={`${frame} flex-col relative`}>
        <div className={`h-2 rounded-sm ${card} flex items-center px-1 gap-0.5`}>
          <div className={`h-1 w-3 rounded-sm ${accent}`} />
          <div className={`h-1 w-4 rounded-sm ${line} ml-auto`} />
        </div>
        <div className="flex-1 grid grid-cols-3 gap-1 pb-2.5">
          <div className={`rounded ${card}`} />
          <div className={`rounded ${card}`} />
          <div className={`rounded ${card}`} />
        </div>
        <div className="absolute bottom-1 left-1/2 -translate-x-1/2 h-2.5 w-16 rounded-full border border-[var(--border-strong)] bg-[var(--bg-surface)]/95 flex items-center justify-center gap-1 px-1">
          <span className={`w-1.5 h-1.5 rounded-full ${accent}`} />
          <span className={`w-1 h-1 rounded-full ${line}`} />
          <span className={`w-1 h-1 rounded-full ${line}`} />
          <span className={`w-1 h-1 rounded-full ${line}`} />
        </div>
      </div>
    );
  }

  return (
    <div aria-hidden="true" className={`${frame} flex-col`}>
      <div className={`h-2 rounded-sm ${card} flex items-center px-1`}>
        <div className={`h-1 w-5 rounded-sm ${accent}`} />
      </div>
      <div className="flex-1 grid grid-cols-4 gap-1">
        {[0, 1, 2, 3, 4, 5, 6, 7].map((i) => (
          <div
            key={i}
            className={`rounded-sm border ${
              i === 0 ? 'bg-[var(--accent)]/25 border-[var(--accent)]/40' : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)]'
            }`}
          />
        ))}
      </div>
    </div>
  );
};

interface PickerProps {
  lang: Lang;
  activeShell: UiShell;
  isPhone: boolean;
  /** Для телефона выбран свой вид (не «как на ПК»). */
  hasPhoneOverride: boolean;
  onClose: () => void;
  onSelectShell: (shell: UiShell) => void;
  onResetPhoneOverride: () => void;
}

/** Окно «Вид оболочки»: на телефоне лист снизу, на широком экране карточка под шапкой. */
const ShellPicker: React.FC<PickerProps> = (p) => {
  const ru = p.lang === 'ru';
  const title = ru ? 'Вид оболочки' : 'UI shell';
  const modal = useModal(p.onClose, title);
  return createPortal(
    <>
      <div data-testid="shell-picker-scrim" className="fixed inset-0 z-[60] bg-black/45 sm:bg-transparent" onClick={p.onClose} />
      <div
        {...modal}
        data-testid="shell-picker"
        className="fixed inset-x-0 bottom-0 sm:inset-x-auto sm:bottom-auto sm:right-4 sm:top-14 sm:w-[320px] max-h-[82dvh] sm:max-h-[calc(100dvh-5rem)] overflow-y-auto z-[70] ms-card rounded-b-none rounded-t-2xl sm:rounded-xl p-4 pb-[calc(1rem+var(--safe-bottom))] sm:p-3 shadow-2xl space-y-2.5 outline-none"
      >
        <div aria-hidden="true" className="sm:hidden w-10 h-1 rounded-full bg-[var(--border-strong)] mx-auto -mt-1 mb-1" />
        <div className="flex items-center justify-between gap-2 pb-1.5 border-b border-[var(--border-hairline)]">
          <div className="min-w-0">
            <div className="text-xs font-semibold text-[var(--text-primary)]">{title}</div>
            <div className="text-[10px] text-[var(--text-muted)]">
              {p.isPhone
                ? ru ? 'Переключает мгновенно для этого телефона' : 'Switches immediately on this phone'
                : ru ? 'Переключает сразу · сохраняется на этом ПК' : 'Switches instantly · saved on this device'}
            </div>
          </div>
          <button
            type="button"
            onClick={p.onClose}
            className="ms-btn-ghost p-2 min-h-[44px] min-w-[44px] sm:min-h-0 sm:min-w-0"
            aria-label={ru ? 'Закрыть' : 'Close'}
          >
            <Icon name="x" size={14} />
          </button>
        </div>

        <div className="space-y-1.5">
          {SHELL_OPTIONS.map((opt) => {
            const selected = p.activeShell === opt.id;
            return (
              <button
                key={opt.id}
                type="button"
                data-testid={`shell-pick-${opt.id}`}
                aria-pressed={selected}
                data-autofocus={selected || undefined}
                onClick={() => p.onSelectShell(opt.id)}
                className={`w-full p-2 rounded-xl border text-left transition-colors cursor-pointer flex items-center gap-2.5 ${
                  selected
                    ? 'border-[var(--accent)] bg-[var(--bg-active)]'
                    : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)]'
                }`}
              >
                <div className="w-[74px] shrink-0">
                  <ShellPreviewThumb mode={opt.id} active={selected} />
                </div>
                <div className="min-w-0 flex-1 space-y-0.5">
                  <div className="flex items-center justify-between gap-1.5">
                    <span className="text-xs font-semibold text-[var(--text-primary)] truncate">{ru ? opt.labelRu : opt.labelEn}</span>
                    {selected && <Icon name="check" size={13} className="text-[var(--accent)] shrink-0" />}
                  </div>
                  <p className="text-[10.5px] text-[var(--text-muted)] leading-snug">{ru ? opt.descRu : opt.descEn}</p>
                </div>
              </button>
            );
          })}
        </div>

        {p.isPhone && p.hasPhoneOverride && (
          <button
            type="button"
            onClick={p.onResetPhoneOverride}
            className="w-full py-1.5 min-h-[44px] sm:min-h-0 rounded-lg bg-[var(--bg-subtle)] text-[11px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            {ru ? 'Сбросить отдельный вид телефона' : 'Reset phone shell override'}
          </button>
        )}
      </div>
    </>,
    document.body,
  );
};

/** Кнопка «слои» в шапке и окно выбора оболочки. Открыто ли окно, решает App: его закрывает и «Назад». */
export const ShellSwitcher: React.FC<PickerProps & { open: boolean; onOpen: () => void }> = ({ open, onOpen, ...p }) => {
  const ru = p.lang === 'ru';
  const current = SHELL_OPTIONS.find((o) => o.id === p.activeShell) ?? SHELL_OPTIONS[0];
  return (
    <>
      <button
        type="button"
        onClick={open ? p.onClose : onOpen}
        aria-expanded={open}
        data-testid="header-shell-toggle"
        title={ru ? `Оболочка: ${current.labelRu} (нажмите для смены)` : `Shell: ${current.labelEn} (click to switch)`}
        aria-label={ru ? 'Сменить оболочку' : 'Switch UI shell'}
        className={`ms-btn-secondary ms-header-btn ms-header-icon-btn ${
          open ? '!border-[var(--accent)] !text-[var(--accent)]' : ''
        }`}
      >
        <Icon name="layers" size={17} />
      </button>
      {open && <ShellPicker {...p} />}
    </>
  );
};
