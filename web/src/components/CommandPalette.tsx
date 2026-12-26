import React, { useEffect, useState } from 'react';
import { Lang, MediaTab, SectionId } from '../types';
import { Icon, IconName } from './Icons';
import { tr } from '../i18n';

export interface PaletteItem {
  id: string;
  label: string;
  sub: string;
  icon: IconName;
  action: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  lang: Lang;
  items: PaletteItem[];
  onClose: () => void;
  onNavigate: (sec: SectionId, mediaTab?: MediaTab) => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  open,
  lang,
  items,
  onClose,
}) => {
  const [query, setQuery] = useState('');

  useEffect(() => {
    if (!open) setQuery('');
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  const q = query.trim().toLowerCase();
  const filtered = q
    ? items.filter(
        (it) =>
          it.label.toLowerCase().includes(q) || it.sub.toLowerCase().includes(q)
      )
    : items.slice(0, 10);

  return (
    <div
      role="dialog"
      aria-label={tr(lang, 'searchPlaceholder')}
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/60 backdrop-blur-xs flex items-start justify-center pt-[12vh] px-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-xl overflow-hidden shadow-2xl"
      >
        <div className="px-4 py-3 border-b border-[var(--border-hairline)] flex items-center gap-3">
          <Icon name="search" size={17} className="text-[var(--text-muted)]" />
          <input
            type="search"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && filtered[0]) {
                filtered[0].action();
                onClose();
              }
            }}
            placeholder={
              // На узком экране длинная подсказка обрезается.
              window.matchMedia('(max-width: 639px)').matches
                ? lang === 'ru' ? 'Поиск по всему…' : 'Search everything…'
                : lang === 'ru'
                  ? 'Поиск по разделам, чатам, файлам, медиа и заметкам...'
                  : 'Search sections, chats, files, media, and notes...'
            }
            className="flex-1 min-w-0 bg-transparent border-none outline-none text-sm text-[var(--text-primary)] placeholder:text-[var(--text-muted)]"
          />
          <button
            type="button"
            onClick={onClose}
            aria-label={lang === 'ru' ? 'Закрыть поиск' : 'Close search'}
            className="shrink-0 min-h-[32px] min-w-[32px] text-xs text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <span className="hidden sm:inline">Esc</span>
            <span className="sm:hidden" aria-hidden="true">✕</span>
          </button>
        </div>

        <div className="max-h-80 overflow-y-auto divide-y divide-[var(--border-hairline)]">
          {filtered.length === 0 ? (
            <div className="p-6 text-center text-xs text-[var(--text-muted)]">
              {lang === 'ru' ? 'Ничего не найдено' : 'No matching results'}
            </div>
          ) : (
            filtered.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => {
                  item.action();
                  onClose();
                }}
                className="w-full text-left px-4 py-3 hover:bg-[var(--bg-hover)] flex items-center justify-between gap-3 cursor-pointer transition-colors"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <Icon name={item.icon} size={16} className="text-[var(--accent)]" />
                  <div className="min-w-0">
                    <div className="text-sm font-medium text-[var(--text-primary)] truncate">
                      {item.label}
                    </div>
                    <div className="text-xs text-[var(--text-muted)] truncate">
                      {item.sub}
                    </div>
                  </div>
                </div>
                <Icon name="chevron-right" size={14} className="text-[var(--text-muted)]" />
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
