import React from 'react';
import { createPortal } from 'react-dom';
import { Lang, SectionId } from '../types';
import { tr } from '../i18n';
import { Icon, IconName } from './Icons';

export interface DockItem {
  id: SectionId;
  icon: IconName;
  badge?: number;
}

/** Разделы прямо в доке; остальные — под «Ещё». */
const PRIMARY: SectionId[] = ['overview', 'chats', 'media', 'files', 'network'];

interface AirDockProps {
  lang: Lang;
  /** Те же разделы и счётчики, что в меню; скрытые уже убраны. */
  items: DockItem[];
  section: SectionId;
  moreOpen: boolean;
  onToggleMore: (open: boolean) => void;
  onNavigate: (section: SectionId) => void;
  syncing: boolean;
  onSync: () => void;
  onToggleLang: () => void;
  dark: boolean;
  onToggleTheme: () => void;
  /** Крупный размер интерфейса: в доке только значки, названия — подписи для чтения с экрана. */
  iconOnly: boolean;
}

/** Нижний док оболочки «Воздушная» (только на широком экране: на телефоне есть нижнее меню). */
export const AirDock: React.FC<AirDockProps> = (p) => {
  const ru = p.lang === 'ru';
  const primary = p.items.filter((i) => PRIMARY.includes(i.id));
  const overflow = p.items.filter((i) => !PRIMARY.includes(i.id));
  const moreActive = p.moreOpen || overflow.some((i) => i.id === p.section);
  const tone = (active: boolean) =>
    active
      ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
      : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]';

  return (
    <nav
      aria-label="Dock Navigation"
      data-testid="air-dock"
      className="hidden lg:flex fixed bottom-3 left-1/2 -translate-x-1/2 z-30 items-center gap-1 px-2 py-1.5 rounded-2xl bg-[var(--bg-sidebar)]/92 backdrop-blur-xl border border-[var(--border-strong)] shadow-2xl"
    >
      {primary.map((item) => (
        <button
          key={item.id}
          type="button"
          onClick={() => p.onNavigate(item.id)}
          aria-current={p.section === item.id ? 'page' : undefined}
          className={`px-3 py-2 rounded-xl text-xs font-medium inline-flex items-center gap-2 transition-colors cursor-pointer whitespace-nowrap ${tone(p.section === item.id)}`}
        >
          <Icon name={item.icon} size={16} />
          <span className={p.iconOnly ? 'sr-only' : ''}>{tr(p.lang, `nav_${item.id}`)}</span>
          {item.badge ? (
            <span className="min-w-[18px] h-[18px] px-1 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
              {item.badge}
            </span>
          ) : null}
        </button>
      ))}

      <div className="w-px h-6 bg-[var(--border-hairline)] mx-1" aria-hidden="true" />

      <div className="relative">
        <button
          type="button"
          onClick={() => p.onToggleMore(!p.moreOpen)}
          aria-expanded={p.moreOpen}
          className={`px-3 py-2 rounded-xl text-xs font-medium inline-flex items-center gap-1.5 transition-colors cursor-pointer whitespace-nowrap ${tone(moreActive)}`}
        >
          <Icon name="more" size={16} />
          <span className={p.iconOnly ? 'sr-only' : ''}>{ru ? 'Ещё' : 'More'}</span>
        </button>

        {p.moreOpen && (
          <>
            {createPortal(
              <div data-testid="dock-more-scrim" className="fixed inset-0 z-[29]" onClick={() => p.onToggleMore(false)} />,
              document.body,
            )}
            <div data-testid="dock-more" className="absolute right-0 bottom-12 w-64 ms-card p-2 shadow-2xl space-y-1">
              {overflow.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => p.onNavigate(item.id)}
                  aria-current={p.section === item.id ? 'page' : undefined}
                  className={`w-full px-3 py-2 rounded-lg text-xs font-medium flex items-center gap-2.5 cursor-pointer transition-colors ${tone(p.section === item.id)}`}
                >
                  <Icon name={item.icon} size={15} />
                  <span className="truncate">{tr(p.lang, `nav_${item.id}`)}</span>
                </button>
              ))}
              <div className="border-t border-[var(--border-hairline)] pt-2 px-1 flex items-center gap-1.5">
                <button type="button" onClick={p.onSync} disabled={p.syncing} className="ms-btn-primary flex-1 min-w-0 py-1.5 text-[11px]">
                  <Icon name="sync" size={13} className={p.syncing ? 'animate-spin' : ''} />
                  <span className="truncate">{p.syncing ? tr(p.lang, 'syncing') : tr(p.lang, 'syncNow')}</span>
                </button>
                <button
                  type="button"
                  onClick={p.onToggleLang}
                  data-testid="dock-lang"
                  className="ms-btn-secondary px-2 py-1.5 text-[11px] font-semibold uppercase"
                >
                  {p.lang}
                </button>
                <button
                  type="button"
                  onClick={p.onToggleTheme}
                  data-testid="dock-theme"
                  className="ms-btn-secondary p-1.5"
                  aria-label={p.dark ? (ru ? 'Светлая тема' : 'Light theme') : ru ? 'Тёмная тема' : 'Dark theme'}
                >
                  <Icon name={p.dark ? 'sun' : 'moon'} size={13} />
                </button>
              </div>
            </div>
          </>
        )}
      </div>
    </nav>
  );
};
