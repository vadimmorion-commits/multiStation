import React from 'react';
import { Icon } from './Icons';

interface SoftNoticeProps {
  kind?: 'info' | 'warn' | 'error';
  children: React.ReactNode;
  className?: string;
  testId?: string;
}

/** Спокойная плашка вместо красной ошибки: мягкий фон из токенов темы, без кодов и тревожных цветов. */
export const SoftNotice: React.FC<SoftNoticeProps> = ({ kind = 'warn', children, className = '', testId }) => {
  const info = kind === 'info';
  return (
    <div
      role="status"
      data-testid={testId}
      data-kind={kind}
      className={`flex items-start gap-2 rounded-lg px-3 py-2 text-xs break-words ${
        info ? 'bg-[var(--bg-subtle)]' : 'bg-[var(--status-warn-soft)]'
      } text-[var(--text-secondary)] ${className}`}
    >
      <Icon
        name={info ? 'info' : 'alert'}
        size={13}
        className={`mt-0.5 shrink-0 ${info ? 'text-[var(--text-muted)]' : 'text-[var(--status-warn)]'}`}
      />
      <span className="min-w-0">{children}</span>
    </div>
  );
};
