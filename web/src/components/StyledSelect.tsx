import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from './Icons';

export interface StyledSelectOption {
  value: string;
  label: string;
  sublabel?: string;
  badge?: string;
  disabled?: boolean;
}

export interface StyledSelectProps {
  value: string;
  onChange: (value: string) => void;
  options: StyledSelectOption[];
  placeholder?: string;
  ariaLabel?: string;
  testId?: string;
  className?: string;
  disabled?: boolean;
  /** Optional search input inside the dropdown when there are many options (e.g. playlists/groups). */
  searchable?: boolean;
  searchPlaceholder?: string;
  /** Compact height for dense toolbars. */
  compact?: boolean;
}

/**
 * Custom theme-styled select dropdown that replaces native OS <select>.
 * Works in all 12 dark/light themes, respects glass/elevation CSS tokens,
 * supports keyboard & TV remote navigation (ArrowUp/Down/Enter/Space/Escape),
 * and renders via portal so parent overflow-hidden never clips it.
 */
export function StyledSelect({
  value,
  onChange,
  options,
  placeholder = 'Выбрать…',
  ariaLabel,
  testId,
  className = '',
  disabled = false,
  searchable,
  searchPlaceholder = 'Поиск…',
  compact = false,
}: StyledSelectProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const listboxId = useId();
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({
    position: 'fixed',
    visibility: 'hidden',
  });

  const selected = useMemo(() => options.find((o) => o.value === value), [options, value]);
  const showSearch = searchable ?? options.length >= 10;

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return options;
    return options.filter(
      (o) =>
        o.label.toLowerCase().includes(q) ||
        (o.sublabel && o.sublabel.toLowerCase().includes(q)) ||
        (o.badge && o.badge.toLowerCase().includes(q)),
    );
  }, [options, query]);

  const place = () => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const margin = 8;
    const spaceBelow = vh - rect.bottom - margin;
    const spaceAbove = rect.top - margin;
    const maxMenuH = Math.min(340, Math.max(180, Math.max(spaceBelow, spaceAbove) - 8));
    const openUp = spaceBelow < 220 && spaceAbove > spaceBelow;
    const width = Math.min(vw - margin * 2, Math.max(rect.width, 200));
    let left = rect.left;
    if (left + width > vw - margin) left = Math.max(margin, vw - width - margin);
    if (left < margin) left = margin;

    setMenuStyle({
      position: 'fixed',
      left,
      width,
      maxHeight: maxMenuH,
      top: openUp ? undefined : rect.bottom + 6,
      bottom: openUp ? vh - rect.top + 6 : undefined,
      zIndex: 1200,
    });
  };

  useLayoutEffect(() => {
    if (!open) return;
    place();
    const idx = Math.max(
      0,
      filtered.findIndex((o) => o.value === value),
    );
    setActiveIndex(idx);
    const onScrollOrResize = () => place();
    window.addEventListener('resize', onScrollOrResize);
    window.addEventListener('scroll', onScrollOrResize, true);
    return () => {
      window.removeEventListener('resize', onScrollOrResize);
      window.removeEventListener('scroll', onScrollOrResize, true);
    };
  }, [open, value]);

  useEffect(() => {
    if (!open) {
      setQuery('');
      return;
    }
    if (showSearch) {
      requestAnimationFrame(() => searchRef.current?.focus());
    }
    const onDocDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (triggerRef.current?.contains(target) || menuRef.current?.contains(target)) return;
      setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    document.addEventListener('mousedown', onDocDown);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('mousedown', onDocDown);
      document.removeEventListener('keydown', onKey, true);
    };
  }, [open, showSearch]);

  useEffect(() => {
    if (!open) return;
    const item = menuRef.current?.querySelector<HTMLElement>(`[data-opt-index="${activeIndex}"]`);
    item?.scrollIntoView({ block: 'nearest' });
  }, [activeIndex, open]);

  const commit = (opt: StyledSelectOption) => {
    if (opt.disabled) return;
    onChange(opt.value);
    setOpen(false);
    triggerRef.current?.focus();
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (disabled) return;
    if (!open) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        setOpen(true);
      }
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex((i) => Math.min(filtered.length - 1, i + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex((i) => Math.max(0, i - 1));
    } else if (e.key === 'Home') {
      e.preventDefault();
      setActiveIndex(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      setActiveIndex(Math.max(0, filtered.length - 1));
    } else if (e.key === 'Enter') {
      const opt = filtered[activeIndex];
      if (opt) {
        e.preventDefault();
        commit(opt);
      }
    }
  };

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        data-testid={testId}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        onClick={() => !disabled && setOpen((v) => !v)}
        onKeyDown={handleKeyDown}
        className={`inline-flex items-center justify-between gap-2 rounded-lg border text-left transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)] disabled:opacity-50 disabled:cursor-not-allowed ${
          open
            ? 'border-[var(--accent)] bg-[var(--bg-surface)]'
            : 'border-[var(--border-hairline)] bg-[var(--bg-hover)] hover:border-[var(--border-strong)]'
        } ${compact ? 'px-2.5 py-1.5 text-xs min-h-[34px]' : 'px-3 py-2 text-sm min-h-[40px]'} ${className}`}
      >
        <span className="min-w-0 flex-1 flex items-center gap-2">
          <span className="truncate font-medium text-[var(--text-primary)]">
            {selected ? selected.label : placeholder}
          </span>
          {selected?.badge && (
            <span className="shrink-0 rounded-md bg-[var(--bg-surface)] border border-[var(--border-hairline)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--text-secondary)]">
              {selected.badge}
            </span>
          )}
        </span>
        <span
          className={`shrink-0 text-[var(--text-muted)] transition-transform duration-150 ${
            open ? 'rotate-180 text-[var(--accent)]' : ''
          }`}
          aria-hidden="true"
        >
          <Icon name="chevron-right" className="w-4 h-4 rotate-90" />
        </span>
      </button>

      {open &&
        typeof document !== 'undefined' &&
        createPortal(
          <div
            ref={menuRef}
            style={menuStyle}
            onKeyDown={handleKeyDown}
            className="flex flex-col rounded-xl border border-[var(--border-strong)] bg-[var(--bg-surface)] shadow-2xl overflow-hidden"
          >
            {showSearch && (
              <div className="p-2 border-b border-[var(--border-hairline)] bg-[var(--bg-canvas)]/40">
                <div className="relative">
                  <Icon
                    name="search"
                    className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none"
                  />
                  <input
                    ref={searchRef}
                    value={query}
                    onChange={(e) => {
                      setQuery(e.target.value);
                      setActiveIndex(0);
                    }}
                    placeholder={searchPlaceholder}
                    className="w-full rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] pl-8 pr-2.5 py-1.5 text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none focus:border-[var(--accent)]"
                  />
                </div>
              </div>
            )}
            <div
              id={listboxId}
              role="listbox"
              aria-label={ariaLabel}
              className="overflow-y-auto p-1 space-y-0.5"
            >
              {filtered.length === 0 ? (
                <div className="px-3 py-4 text-center text-xs text-[var(--text-muted)]">
                  Ничего не найдено
                </div>
              ) : (
                filtered.map((opt, idx) => {
                  const isSelected = opt.value === value;
                  const isActive = idx === activeIndex;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      role="option"
                      data-opt-index={idx}
                      aria-selected={isSelected}
                      disabled={opt.disabled}
                      onMouseEnter={() => setActiveIndex(idx)}
                      onClick={() => commit(opt)}
                      className={`w-full flex items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition-colors focus:outline-none disabled:opacity-45 disabled:cursor-not-allowed ${
                        isSelected
                          ? 'bg-[var(--accent)]/15 text-[var(--accent)] font-semibold'
                          : isActive
                            ? 'bg-[var(--bg-hover)] text-[var(--text-primary)]'
                            : 'text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
                      }`}
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-sm leading-snug">{opt.label}</span>
                        {opt.sublabel && (
                          <span className="block truncate text-[11px] font-normal text-[var(--text-muted)] leading-snug">
                            {opt.sublabel}
                          </span>
                        )}
                      </span>
                      <span className="shrink-0 flex items-center gap-1.5">
                        {opt.badge && (
                          <span className="rounded-md bg-[var(--bg-canvas)]/70 border border-[var(--border-hairline)] px-1.5 py-0.5 text-[11px] font-normal text-[var(--text-secondary)]">
                            {opt.badge}
                          </span>
                        )}
                        {isSelected && <Icon name="check" className="w-4 h-4 text-[var(--accent)]" />}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
