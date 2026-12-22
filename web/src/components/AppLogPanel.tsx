import React, { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { getTechLog, subscribeTechLog, techDetailsOn, uiLang } from '../lib/humanError';
import { tr } from '../i18n';

interface Entry {
  id: number;
  ts: number;
  level: string;
  category: string;
  message: string;
  details: string;
  important: boolean;
}

/** Журнал приложения: важные записи хранятся дольше, временные — часы. */
export const AppLogPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [entries, setEntries] = useState<Entry[]>([]);
  const [onlyImportant, setOnlyImportant] = useState(false);
  const [days, setDays] = useState(30);
  const [hours, setHours] = useState(6);

  const load = useCallback(() => {
    nodeApi(`/api/applog?limit=200${onlyImportant ? '&important=1' : ''}`)
      .then((r) => {
        setEntries(r.entries || []);
        if (r.settings) {
          setDays(r.settings.important_days);
          setHours(r.settings.temp_hours);
        }
      })
      .catch(() => {});
  }, [onlyImportant]);
  useEffect(load, [load]);

  const save = () =>
    nodeApi('/api/applog/settings', 'PUT', { important_days: days, temp_hours: hours })
      .then(() => {
        onNotify(ru ? 'Сроки хранения сохранены' : 'Retention saved');
        load();
      })
      .catch((e) => notifyError(e, 'save'));

  const techLog = useSyncExternalStore(subscribeTechLog, getTechLog, getTechLog);
  const showTech = techDetailsOn();

  const tone = (l: string) =>
    l === 'error' || l === 'warn' ? 'text-[var(--status-warn)]' : 'text-[var(--text-secondary)]';

  return (
    <section className="ms-card p-6 space-y-4" data-testid="app-log">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Журнал приложения' : 'Application log'}</h2>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Только на этом устройстве. Важные события хранятся дольше, обычные — несколько часов.'
          : 'This device only. Important events are kept longer; routine ones for a few hours.'}
      </p>
      <div className="flex flex-wrap items-end gap-3 text-xs text-[var(--text-primary)]">
        <label className="flex flex-col gap-1">
          {ru ? 'Важные, дней' : 'Important, days'}
          <input type="number" min={1} max={365} value={days} onChange={(e) => setDays(Number(e.target.value))} className="ms-input w-24" aria-label="important-days" />
        </label>
        <label className="flex flex-col gap-1">
          {ru ? 'Временные, часов' : 'Temporary, hours'}
          <input type="number" min={1} max={168} value={hours} onChange={(e) => setHours(Number(e.target.value))} className="ms-input w-24" aria-label="temp-hours" />
        </label>
        <button type="button" onClick={save} className="ms-btn-primary text-xs">{ru ? 'Сохранить' : 'Save'}</button>
        <label className="flex items-center gap-2 ml-auto">
          <input type="checkbox" checked={onlyImportant} onChange={(e) => setOnlyImportant(e.target.checked)} />
          {ru ? 'Только важные' : 'Important only'}
        </label>
        <button type="button" onClick={load} className="ms-btn-primary text-xs">{ru ? 'Обновить' : 'Refresh'}</button>
      </div>
      <ul className="max-h-80 overflow-y-auto divide-y divide-[var(--border-hairline)] text-xs" data-testid="app-log-list">
        {entries.length === 0 && <li className="py-2 text-[var(--text-secondary)]">{ru ? 'Записей нет' : 'No entries'}</li>}
        {entries.map((e) => (
          <li key={e.id} className="py-1.5 flex gap-2" data-important={e.important}>
            <span className="text-[var(--text-secondary)] shrink-0">{new Date(e.ts * 1000).toLocaleString()}</span>
            <span className={`shrink-0 font-semibold ${tone(e.level)}`}>{e.important ? '●' : '○'}</span>
            <span className="text-[var(--text-primary)]">
              {e.message}
              {e.details && <span className="text-[var(--text-secondary)]"> · {e.details}</span>}
            </span>
          </li>
        ))}
      </ul>
      {showTech && (
        <div className="space-y-1.5" data-testid="ui-failures">
          <h3 className="text-xs font-semibold text-[var(--text-primary)]">{tr(uiLang(), 'msg_tech_log_title')}</h3>
          <ul className="max-h-40 overflow-y-auto divide-y divide-[var(--border-hairline)] text-[11px] font-mono text-[var(--text-secondary)]">
            {techLog.length === 0 && <li className="py-1.5">{tr(uiLang(), 'msg_tech_log_empty')}</li>}
            {techLog.map((r) => (
              <li key={r.at + r.detail} className="py-1 break-words">
                {new Date(r.at).toLocaleTimeString()} {r.context && `[${r.context}] `}
                {r.detail}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
};

/** Баннер при запуске: сборка не официальная или файлы изменены. */
export const BuildWarning: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const [st, setSt] = useState<any>(null);
  useEffect(() => {
    nodeApi('/api/release/status').then(setSt).catch(() => {});
  }, []);
  if (!st || st.state === 'official') return null;
  const modified = st.state === 'modified';
  const text = modified
    ? ru ? 'Файлы программы изменены. Не вводите пароли и не используйте это устройство как детское.' : 'Program files were modified. Do not enter passwords here and do not use this device as a child device.'
    : ru ? 'Неофициальная сборка: подлинность не подтверждена подписью.' : 'Unofficial build: authenticity is not confirmed by a signature.';
  return (
    <div
      role="alert"
      data-testid="build-warning"
      data-state={st.state}
      className={`mb-4 rounded-lg border px-4 py-2 text-xs text-[var(--text-primary)] ${
        modified
          ? 'border-[var(--status-danger)]/60 bg-[var(--status-danger-soft)] font-semibold'
          : 'border-[var(--status-warn)]/40 bg-[var(--status-warn-soft)]'
      }`}
    >
      {text}
    </div>
  );
};
