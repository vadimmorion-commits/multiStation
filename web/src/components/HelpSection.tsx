import React, { useState } from 'react';
import { AppSettings } from '../types';
import { tr } from '../i18n';
import { HELP_CHAPTERS } from '../data/seedData';

interface HelpSectionProps {
  settings: AppSettings;
}

export const HelpSection: React.FC<HelpSectionProps> = ({ settings }) => {
  const { lang } = settings;
  const [chapterId, setChapterId] = useState(HELP_CHAPTERS[0].id);
  const current =
    HELP_CHAPTERS.find((c) => c.id === chapterId) ?? HELP_CHAPTERS[0];

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">
          {tr(lang, 'helpTitle')}
        </h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {tr(lang, 'helpDesc')}
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
        <aside className="lg:col-span-4 ms-card p-2 space-y-1">
          {HELP_CHAPTERS.map((ch, idx) => {
            const active = ch.id === current.id;
            return (
              <button
                key={ch.id}
                type="button"
                onClick={() => setChapterId(ch.id)}
                className={`w-full text-left px-3.5 py-2.5 rounded-lg text-sm transition-colors cursor-pointer flex items-center gap-2.5 ${
                  active
                    ? 'bg-[var(--bg-active)] text-[var(--accent)] font-semibold'
                    : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
                }`}
              >
                <span className="text-xs font-mono tabular-nums opacity-60">
                  {String(idx + 1).padStart(2, '0')}
                </span>
                <span className="truncate">
                  {lang === 'ru' ? ch.titleRu : ch.titleEn}
                </span>
              </button>
            );
          })}
        </aside>

        <article className="lg:col-span-8 ms-card p-6 space-y-4">
          <h2 className="text-lg font-semibold text-[var(--text-primary)]">
            {lang === 'ru' ? current.titleRu : current.titleEn}
          </h2>
          <div className="space-y-3 text-sm text-[var(--text-secondary)] leading-relaxed">
            {(lang === 'ru' ? current.bodyRu : current.bodyEn).map((para) => (
              para.startsWith('## ') ? (
                <h3 key={para} className="pt-2 text-sm font-semibold text-[var(--text-primary)]">{para.slice(3)}</h3>
              ) : (
                <p key={para}>{para}</p>
              )
            ))}
          </div>
        </article>
      </div>
    </div>
  );
};
