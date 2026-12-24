import React, { useCallback, useEffect, useState } from 'react';
import { useDeviceRole } from '../lib/deviceRole';
import { nodeApi, Lang } from '../api';
import { errorText } from '../lib/humanError';
import { notifyError } from '../lib/notify';
import { SoftNotice } from './SoftNotice';

interface AnalyticsStatus {
  enabled: boolean;
  notice_required: boolean;
  notice_text: string;
  what_is_sent: string[];
  month: string;
  last_sent_month?: string | null;
  endpoint_configured: boolean;
}

function useAnalytics() {
  const [status, setStatus] = useState<AnalyticsStatus | null>(null);
  const [error, setError] = useState('');
  const load = useCallback(() => {
    nodeApi('/api/analytics/telemetry')
      .then((s) => {
        setStatus(s);
        setError('');
      })
      .catch((e) => setError(errorText(e, 'load')));
  }, []);
  useEffect(load, [load]);
  return { status, error, reload: load };
}

/** Одноразовое уведомление: аналитика включена по умолчанию, её можно выключить. */
export const AnalyticsNotice: React.FC<{ lang: Lang }> = ({ lang }) => {
  const { status, reload } = useAnalytics();
  const [busy, setBusy] = useState(false);
  /** Отправку выключает только взрослый: ребёнку кнопку не предлагаем. */
  const childProfile = useDeviceRole().child;
  if (!status || !status.notice_required) return null;
  const done = (turnOff: boolean) => {
    setBusy(true);
    const chain = turnOff
      ? nodeApi('/api/analytics/telemetry', 'POST', { enabled: false })
      : Promise.resolve();
    chain
      .then(() => nodeApi('/api/analytics/telemetry/notice', 'POST', {}))
      .finally(() => {
        setBusy(false);
        reload();
      });
  };
  return (
    <div className="ms-card p-4 mb-5 space-y-3" role="status">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {lang === 'ru' ? 'Обезличенная статистика' : 'Anonymous statistics'}
      </h2>
      <p className="text-xs text-[var(--text-secondary)] leading-relaxed">{status.notice_text}</p>
      <div className="flex flex-wrap gap-2">
        <button type="button" className="ms-btn-primary" disabled={busy} onClick={() => done(false)}>
          {lang === 'ru' ? 'Понятно' : 'Got it'}
        </button>
        {!childProfile && (
          <button type="button" className="ms-btn-secondary" disabled={busy} onClick={() => done(true)}>
            {lang === 'ru' ? 'Отключить отправку' : 'Turn off'}
          </button>
        )}
      </div>
    </div>
  );
};

/** Переключатель аналитики в настройках безопасности. */
export const AnalyticsPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const { status, error, reload } = useAnalytics();
  const ru = lang === 'ru';
  const toggle = (enabled: boolean) =>
    nodeApi('/api/analytics/telemetry', 'POST', { enabled })
      .then(() => {
        onNotify(enabled ? (ru ? 'Статистика включена' : 'Statistics on') : ru ? 'Статистика отключена' : 'Statistics off');
        reload();
      })
      .catch((e) => notifyError(e, 'save'));
  return (
    <section className="ms-card p-6 space-y-3">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {ru ? 'Обезличенная статистика' : 'Anonymous statistics'}
      </h2>
      {error && <SoftNotice>{error}</SoftNotice>}
      {status && (
        <>
          <label className="flex items-center gap-2 text-sm text-[var(--text-primary)]">
            <input type="checkbox" checked={status.enabled} onChange={(e) => toggle(e.target.checked)} />
            {ru ? 'Отправлять статистику раз в месяц' : 'Send statistics once a month'}
          </label>
          <p className="text-xs text-[var(--text-secondary)]">{ru ? 'Что отправляется:' : 'What is sent:'}</p>
          <ul className="text-xs text-[var(--text-secondary)] list-disc ps-5 space-y-0.5">
            {status.what_is_sent.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Последняя отправка: ' : 'Last sent: '}
            {status.last_sent_month || (ru ? 'ещё не было' : 'never')}
            {!status.endpoint_configured &&
              (ru ? ' · адрес приёма не задан, отправка не идёт' : ' · no endpoint set, nothing is sent')}
          </p>
        </>
      )}
    </section>
  );
};
