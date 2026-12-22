import React, { useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { techDetailsOn } from '../lib/humanError';

/** Самопроверка подлинности программы: официальная / неофициальная / файлы изменены. */
export const ReleaseBadge: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const [st, setSt] = useState<any>(null);
  useEffect(() => {
    nodeApi('/api/release/status').then(setSt).catch(() => {});
  }, []);
  if (!st) return null;
  const label: Record<string, string> = {
    official: ru ? 'Официальная сборка' : 'Official build',
    unofficial: ru ? 'Неофициальная сборка' : 'Unofficial build',
    modified: ru ? 'Файлы программы изменены' : 'Program files modified',
  };
  const tone =
    st.state === 'official' ? 'text-[var(--status-ok)]' : st.state === 'modified' ? 'text-[var(--status-danger)]' : 'text-[var(--status-warn)]';
  return (
    <div className="text-xs" data-testid="release-badge" data-state={st.state}>
      <span className={`font-semibold ${tone}`}>{label[st.state] || st.state}</span>
      {st.reason && techDetailsOn() && <span className="text-[var(--text-secondary)]"> · {st.reason}</span>}
    </div>
  );
};
