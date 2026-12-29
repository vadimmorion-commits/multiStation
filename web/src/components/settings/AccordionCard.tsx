// Сворачиваемый блок настроек (из макета): заголовок с состоянием, содержимое по нажатию.
import React from 'react';
import { Icon, IconName } from '../Icons';

export const AccordionCard: React.FC<{
  title: string;
  subtitle?: string;
  status?: string;
  statusColor?: string;
  icon?: IconName;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
  testId?: string;
  bodyClassName?: string;
  /** Внутри стоит готовая панель: её рамка убирается, а повторяющий название заголовок прячется. */
  panel?: 'keep-title' | 'hide-title';
}> = ({ title, subtitle, status, statusColor, icon, open, onToggle, children, testId, bodyClassName = 'space-y-4', panel }) => (
  <section className="ms-card overflow-hidden" data-testid={testId}>
    <button
      type="button"
      aria-expanded={open}
      onClick={onToggle}
      className="w-full px-5 py-3.5 flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-[var(--bg-elevated)]/60 transition-colors"
    >
      <span className="flex items-center gap-2.5 min-w-0">
        {icon && <Icon name={icon} size={15} className="text-[var(--accent)] shrink-0" />}
        <span className="block min-w-0">
          <span className="block text-sm font-semibold text-[var(--text-primary)] break-words">{title}</span>
          {subtitle && <span className="block text-[11px] text-[var(--text-muted)] break-words">{subtitle}</span>}
        </span>
      </span>
      <span className="flex items-center gap-2.5 shrink-0">
        {status && (
          <span
            className="text-xs font-medium truncate max-w-[130px] sm:max-w-[260px]"
            style={{ color: statusColor ?? 'var(--text-secondary)' }}
          >
            {status}
          </span>
        )}
        <Icon
          name="chevron-down"
          size={15}
          className={`text-[var(--text-muted)] transition-transform duration-150 ${open ? 'rotate-180' : ''}`}
        />
      </span>
    </button>
    {open && (
      <div
        className={`px-5 pb-5 pt-4 border-t border-[var(--border-hairline)] ${bodyClassName} ${
          panel ? `ms-accordion-panel ${panel === 'hide-title' ? 'ms-accordion-untitled' : ''}` : ''
        }`}
      >
        {children}
      </div>
    )}
  </section>
);
