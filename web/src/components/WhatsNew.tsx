// «Что нового»: три последних выпуска на виду, прежние — под кнопкой «Архив».
import React from 'react';
import type { Lang } from '../api';
import { tr } from '../i18n';
import { CHANGELOG_ENTRIES, ChangelogEntry } from '../data/changelog';

const SHOWN = 3;

export const WhatsNew: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const entry = (e: ChangelogEntry) => (
    <div key={e.version} className="space-y-2" data-testid="whats-new-entry">
      <div className="text-xs font-semibold text-[var(--accent)] tabular-nums">
        v{e.version} — {e.date} · {ru ? e.titleRu : e.titleEn}
      </div>
      <ul className="space-y-1.5 text-xs text-[var(--text-secondary)] list-disc pl-5 leading-relaxed">
        {(ru ? e.itemsRu : e.itemsEn).map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </div>
  );
  const old = CHANGELOG_ENTRIES.slice(SHOWN);
  return (
    <div className="pt-4 border-t border-[var(--border-hairline)] space-y-4" data-testid="whats-new">
      <div className="text-sm font-semibold text-[var(--text-primary)]">{tr(lang, 'whatsNew')}</div>
      {CHANGELOG_ENTRIES.slice(0, SHOWN).map(entry)}
      {old.length > 0 && (
        <details data-testid="whats-new-archive">
          <summary className="cursor-pointer text-xs font-semibold text-[var(--text-secondary)] py-1">
            {ru ? 'Архив' : 'Archive'} ({old.length})
          </summary>
          <div className="space-y-4 pt-3">{old.map(entry)}</div>
        </details>
      )}
    </div>
  );
};
