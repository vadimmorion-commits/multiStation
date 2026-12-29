// Переключатель из нескольких положений в одну строку (из макета).
import React from 'react';

export const segment = (active: boolean) =>
  `px-2.5 py-1 min-h-[44px] sm:min-h-0 rounded-md text-xs font-medium cursor-pointer transition-colors border ${
    active
      ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)] shadow-sm'
      : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
  }`;

/** Кнопка выбора в сетке. */
export const choice = (active: boolean) =>
  `min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer transition-colors ${
    active
      ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
      : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
  }`;

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
  optionAttr,
}: {
  label: string;
  value: T;
  options: { id: T; text: string }[];
  onChange: (id: T) => void;
  optionAttr?: `data-${string}`;
}) {
  return (
    <div role="group" aria-label={label} className="inline-flex flex-wrap p-1 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          aria-pressed={value === o.id}
          {...(optionAttr ? { [optionAttr]: o.id } : {})}
          onClick={() => onChange(o.id)}
          className={segment(value === o.id)}
        >
          {o.text}
        </button>
      ))}
    </div>
  );
}
