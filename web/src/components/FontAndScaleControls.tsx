import React from 'react';
import { AppSettings, Lang, SimpleViewOverride, UiScalePercent } from '../types';
import {
  FONT_OPTIONS,
  UI_SCALE_OPTIONS,
  normalizeFontFamily,
  resolveUiScalePercent,
} from '../data/fontCatalog';
import { Icon } from './Icons';

interface FontAndScaleControlsProps {
  settings: AppSettings;
  isPhone: boolean;
  effectiveSimpleView: boolean;
  onUpdate: (patch: Partial<AppSettings>) => void;
  showFontPicker?: boolean;
  showScalePicker?: boolean;
}

export const FontAndScaleControls: React.FC<FontAndScaleControlsProps> = ({
  settings,
  isPhone,
  effectiveSimpleView,
  onUpdate,
  showFontPicker = true,
  showScalePicker = true,
}) => {
  const { lang } = settings;
  const ru = lang === 'ru';
  const activeFontId = normalizeFontFamily(settings.fontFamily);
  const activeScale = resolveUiScalePercent(settings.uiScale, settings.scale);
  const override: SimpleViewOverride = settings.simpleViewOverride ?? 'auto';
  const autoSimple = isPhone && activeScale >= 150;
  const compact = settings.uiScale === undefined && settings.scale === 'compact';

  const handleSelectScale = (pct: UiScalePercent) => {
    onUpdate({
      uiScale: pct,
      scale: pct >= 125 ? 'large' : 'normal',
      simpleViewOverride: 'auto',
    });
  };

  const handleToggleSimpleView = (checked: boolean) => {
    onUpdate({ simpleViewOverride: checked ? 'on' : 'off' });
  };

  return (
    <div className="space-y-5">
      {showScalePicker && (
        <section className="ms-card p-5 space-y-4" data-testid="ui-scale-section">
          <div className="space-y-0.5">
            <div className="text-sm font-semibold text-[var(--text-primary)] flex items-center gap-2">
              <Icon name="zoom-in" size={16} className="text-[var(--accent)]" />
              <span>{ru ? 'Размер интерфейса' : 'Interface size'}</span>
            </div>
            <p className="text-xs text-[var(--text-muted)]">
              {ru
                ? 'Увеличивает текст, мелкие подписи, значки, кнопки, поля и отступы. При 125 %+ повышается контраст, а кнопки становятся не меньше 48 точек.'
                : 'Scales text, small captions, icons, buttons, fields, and spacing. 125%+ boosts contrast and enforces 48px+ buttons.'}
            </p>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
            {UI_SCALE_OPTIONS.map((opt) => {
              const selected = activeScale === opt.id && !compact;
              return (
                <button
                  key={opt.id}
                  type="button"
                  data-testid={`ui-scale-${opt.id}`}
                  aria-pressed={selected}
                  onClick={() => handleSelectScale(opt.id)}
                  className={`min-h-[48px] p-3.5 rounded-xl border text-left transition-colors cursor-pointer flex flex-col justify-between gap-1 ${
                    selected
                      ? 'border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-ink)] font-semibold'
                      : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-primary)] hover:border-[var(--border-strong)]'
                  }`}
                >
                  <span className="flex items-center justify-between gap-2 w-full">
                    <span className="text-sm font-bold tabular-nums">{opt.id} %</span>
                    {selected && <Icon name="check" size={16} />}
                  </span>
                  <span className={`text-xs leading-snug ${selected ? 'opacity-95' : 'text-[var(--text-secondary)]'}`}>
                    {ru ? opt.labelRu.replace(/\s*\(\d+\s*%\)/, '') : opt.labelEn.replace(/\s*\(\d+%\)/, '')}
                  </span>
                  <span className={`text-[11px] leading-snug ${selected ? 'opacity-85' : 'text-[var(--text-muted)]'}`}>
                    {ru ? opt.hintRu : opt.hintEn}
                  </span>
                </button>
              );
            })}
          </div>

          {/* Прежний масштаб «Компактный» остаётся доступен: в четыре крупных размера он не входит. */}
          <button
            type="button"
            data-testid="ui-scale-compact"
            aria-pressed={compact}
            onClick={() => onUpdate({ uiScale: undefined, scale: compact ? 'normal' : 'compact', simpleViewOverride: 'auto' })}
            className={`text-xs px-3 py-2 rounded-lg border cursor-pointer ${
              compact
                ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)] font-semibold'
                : 'border-[var(--border-hairline)] text-[var(--text-secondary)] hover:border-[var(--border-strong)]'
            }`}
          >
            {ru ? 'Уменьшенный (90 %)' : 'Smaller (90%)'}
          </button>

          <label className="flex items-start sm:items-center justify-between gap-3 p-3.5 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] cursor-pointer min-h-[48px]">
            <div className="min-w-0 space-y-0.5">
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {ru ? 'Простой вид' : 'Simple view'}
              </div>
              <div className="text-xs text-[var(--text-muted)] leading-snug">
                {ru
                  ? `Плитки только со значком и названием, главные строки в списках, второстепенные кнопки убраны в «Ещё».${
                      override === 'auto'
                        ? autoSimple
                          ? ' Сейчас включён автоматически для 150 %+ на телефоне.'
                          : ' Включается автоматически на телефоне при 150 % и 175 %.'
                        : ''
                    }`
                  : `Tiles with icon and title only, simplified lists, secondary buttons tucked into More.${
                      override === 'auto'
                        ? autoSimple
                          ? ' Enabled automatically for 150%+ on phone.'
                          : ' Enables automatically on phone at 150% and 175%.'
                        : ''
                    }`}
              </div>
            </div>
            <input
              type="checkbox"
              data-testid="simple-view-toggle"
              checked={effectiveSimpleView}
              onChange={(e) => handleToggleSimpleView(e.target.checked)}
              className="accent-[var(--accent)] w-6 h-6 shrink-0 mt-0.5 sm:mt-0"
            />
          </label>
        </section>
      )}

      {showFontPicker && (
        <section className="ms-card p-5 space-y-4" data-testid="font-picker-section">
          <div className="space-y-0.5">
            <div className="text-sm font-semibold text-[var(--text-primary)] flex items-center gap-2">
              <Icon name="book" size={16} className="text-[var(--accent)]" />
              <span>{ru ? 'Шрифт приложения' : 'App font'}</span>
            </div>
            <p className="text-xs text-[var(--text-muted)]">
              {ru
                ? '11 встроенных открытых шрифтов (woff2, латиница + кириллица с українською і, ї, є, ґ) и системный вариант. Работают полностью без интернета — подгружается только выбранный шрифт.'
                : '11 self-hosted open-source fonts (woff2, Latin + Cyrillic incl. Ukrainian і, ї, є, ґ) plus system default. 100% offline — only the selected font is loaded on other screens.'}
            </p>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {FONT_OPTIONS.map((font) => {
              const selected = activeFontId === font.id;
              return (
                <button
                  key={font.id}
                  type="button"
                  data-testid={`font-option-${font.id}`}
                  aria-pressed={selected}
                  onClick={() => onUpdate({ fontFamily: font.id })}
                  className={`min-h-[48px] p-3.5 rounded-xl border text-left transition-colors cursor-pointer flex flex-col justify-between gap-2 ${
                    selected
                      ? 'border-[var(--accent)] bg-[var(--bg-active)] ring-1 ring-[var(--accent)]'
                      : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)]'
                  }`}
                >
                  <div className="flex items-start justify-between gap-2 w-full">
                    <div className="min-w-0">
                      <div
                        className="text-sm font-bold text-[var(--text-primary)] leading-snug"
                        style={{ fontFamily: font.cssFamily }}
                      >
                        {ru ? font.nameRu : font.nameEn}
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)] leading-snug">
                        {ru ? font.categoryRu : font.categoryEn} · {font.license}
                      </div>
                    </div>
                    {selected && (
                      <Icon name="check" size={16} className="text-[var(--accent)] shrink-0 mt-0.5" />
                    )}
                  </div>
                  <div
                    className="text-xs text-[var(--text-secondary)] leading-snug break-words"
                    style={{ fontFamily: font.cssFamily }}
                  >
                    {ru ? font.sampleRu : font.sampleEn}
                  </div>
                </button>
              );
            })}
          </div>
        </section>
      )}
    </div>
  );
};

interface FirstRunScalePromptProps {
  lang: Lang;
  currentScale: UiScalePercent;
  onSelectScale: (pct: UiScalePercent) => void;
  onDone: () => void;
}

export const FirstRunScalePrompt: React.FC<FirstRunScalePromptProps> = ({
  lang,
  currentScale,
  onSelectScale,
  onDone,
}) => {
  const ru = lang === 'ru';
  return (
    <section
      data-testid="first-run-scale-prompt"
      className="ms-card p-4 sm:p-5 border-2 border-[var(--accent)] bg-[var(--bg-surface)] space-y-3"
    >
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
        <div className="space-y-0.5 min-w-0">
          <h2 className="text-base font-bold text-[var(--text-primary)] flex items-center gap-2">
            <Icon name="zoom-in" size={18} className="text-[var(--accent)] shrink-0" />
            <span>{ru ? 'Выберите удобный размер интерфейса' : 'Choose your interface size'}</span>
          </h2>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru
              ? 'Крупные размеры включают повышенный контраст и простой вид на телефоне. Изменить можно в любое время в Настройках.'
              : 'Larger sizes boost contrast and turn on simple view on phones. You can change this anytime in Settings.'}
          </p>
        </div>
        <button
          type="button"
          onClick={onDone}
          data-testid="first-run-scale-done"
          className="ms-btn-primary min-h-[48px] px-5 text-sm self-start sm:self-center"
        >
          <Icon name="check" size={16} />
          <span>{ru ? 'Готово' : 'Done'}</span>
        </button>
      </div>

      <div className="grid grid-cols-2 lg:grid-cols-4 gap-2">
        {UI_SCALE_OPTIONS.map((opt) => {
          const selected = currentScale === opt.id;
          return (
            <button
              key={opt.id}
              type="button"
              onClick={() => onSelectScale(opt.id)}
              className={`min-h-[54px] px-3 py-2.5 rounded-xl border text-center font-semibold cursor-pointer transition-colors flex flex-col items-center justify-center gap-0.5 ${
                selected
                  ? 'border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-ink)]'
                  : 'border-[var(--border-strong)] bg-[var(--bg-elevated)] text-[var(--text-primary)] hover:border-[var(--accent)]'
              }`}
            >
              <span className="text-base font-bold tabular-nums">{opt.id} %</span>
              <span className="text-[11px] opacity-90 leading-tight">
                {ru ? opt.labelRu.replace(/\s*\(\d+\s*%\)/, '') : opt.labelEn.replace(/\s*\(\d+%\)/, '')}
              </span>
            </button>
          );
        })}
      </div>
    </section>
  );
};
