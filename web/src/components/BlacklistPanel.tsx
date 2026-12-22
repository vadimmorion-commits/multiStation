import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { Icon } from './Icons';

interface BlockedItem {
  source: string;
  reason: string;
  created_at: number;
}
interface KnockItem {
  source: string;
  action: string;
  created_at: number;
}

const REASON_RU: Record<string, string> = {
  manual: 'Добавлено вручную',
  knock_limit: 'Превышен лимит попыток входа',
  auto: 'Заблокировано автоматически',
};
const ACTION_RU: Record<string, string> = {
  auth_failure: 'неудачная попытка входа',
  rate_limited: 'слишком частые запросы',
  blocked: 'отклонено: источник заблокирован',
};

function when(unixSecs: number, lang: Lang): string {
  if (!unixSecs) return '';
  return new Date(unixSecs * 1000).toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-GB', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

/**
 * Защита узла от навязчивых подключений: лимит попыток, чёрный список и последние попытки.
 * Работает с настоящим API узла (/api/security/blacklist, /knocks, /knock-limit).
 */
export const BlacklistPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [blocked, setBlocked] = useState<BlockedItem[]>([]);
  const [knocks, setKnocks] = useState<KnockItem[]>([]);
  const [limit, setLimit] = useState(5);
  const [savedLimit, setSavedLimit] = useState(5);
  const [source, setSource] = useState('');
  const [loaded, setLoaded] = useState(false);

  const load = useCallback(() => {
    nodeApi('/api/security/blacklist')
      .then((r) => {
        setBlocked(r.items || []);
        if (typeof r.max_knock_attempts === 'number') {
          setLimit(r.max_knock_attempts);
          setSavedLimit(r.max_knock_attempts);
        }
        setLoaded(true);
      })
      .catch(() => setLoaded(true));
    nodeApi('/api/security/knocks')
      .then((r) => setKnocks(r.items || []))
      .catch(() => {});
  }, []);
  useEffect(load, [load]);

  const act = (p: Promise<unknown>, okText: string) =>
    p
      .then(() => {
        onNotify(okText);
        load();
      })
      .catch((e) => notifyError(e, 'save'));

  const saveLimit = () => {
    const value = Math.min(100, Math.max(1, Math.round(limit) || 1));
    setLimit(value);
    act(
      nodeApi('/api/security/knock-limit', 'PUT', { max_knock_attempts: value }),
      ru ? 'Лимит попыток сохранён' : 'Attempt limit saved'
    );
  };

  return (
    <div className="space-y-5" data-testid="blacklist-panel">
      <section className="ms-card p-4 sm:p-5 space-y-4">
        <div className="flex items-start gap-3">
          <div className="w-9 h-9 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
            <Icon name="shield" size={18} />
          </div>
          <div className="space-y-1 min-w-0">
            <h2 className="text-base font-semibold text-[var(--text-primary)]">
              {ru ? 'Защита от навязчивых подключений' : 'Protection from repeated connection attempts'}
            </h2>
            <p className="text-xs text-[var(--text-secondary)]">
              {ru
                ? 'Если чужой адрес много раз подряд пытается войти на ваш узел и получает отказ, узел блокирует его автоматически. Здесь задаётся лимит попыток и видно, кто заблокирован.'
                : 'When an outside address keeps trying to get into your node and is refused, the node blocks it automatically. Set the attempt limit here and see who is blocked.'}
            </p>
          </div>
        </div>
        <div className="flex flex-wrap items-end gap-3 p-3.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
          <label className="space-y-1 text-xs text-[var(--text-secondary)]">
            <span className="block">
              {ru ? 'Блокировать источник после попыток входа' : 'Block a source after attempts'}
            </span>
            <input
              type="number"
              min={1}
              max={100}
              value={limit}
              onChange={(e) => setLimit(Number(e.target.value))}
              onKeyDown={(e) => e.key === 'Enter' && saveLimit()}
              className="ms-input w-28 text-sm"
              aria-label={ru ? 'Лимит попыток' : 'Attempt limit'}
            />
          </label>
          <button
            type="button"
            onClick={saveLimit}
            disabled={limit === savedLimit}
            className="ms-btn-secondary text-xs disabled:opacity-50 disabled:cursor-not-allowed"
          >
            {ru ? 'Сохранить лимит' : 'Save limit'}
          </button>
        </div>
      </section>

      <section className="ms-card p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold text-[var(--text-primary)]">
            {ru ? `Чёрный список (${blocked.length})` : `Blocklist (${blocked.length})`}
          </h3>
          <span className="text-[11px] text-[var(--text-muted)]">
            {ru ? 'Блокировка на уровне узла' : 'Node-level block'}
          </span>
        </div>

        {loaded && blocked.length === 0 ? (
          <div className="py-6 text-center text-xs text-[var(--text-muted)]">
            {ru ? 'Чёрный список пуст.' : 'The blocklist is empty.'}
          </div>
        ) : (
          <div className="divide-y divide-[var(--border-hairline)] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] overflow-hidden">
            {blocked.map((b) => (
              <div key={b.source} data-testid="blocked-item" data-source={b.source} className="p-3.5 flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-xs font-mono font-semibold text-[var(--text-primary)] break-all">{b.source}</div>
                  <div className="text-[11px] text-[var(--text-secondary)]">
                    {(ru ? REASON_RU[b.reason] : undefined) || b.reason}
                    {b.created_at ? ` · ${when(b.created_at, lang)}` : ''}
                  </div>
                </div>
                <button
                  type="button"
                  className="ms-btn-secondary text-xs py-1 px-2.5"
                  onClick={() =>
                    act(
                      nodeApi(`/api/security/blacklist/${encodeURIComponent(b.source)}`, 'DELETE'),
                      ru ? 'Разблокировано' : 'Unblocked'
                    )
                  }
                >
                  {ru ? 'Разблокировать' : 'Unblock'}
                </button>
              </div>
            ))}
          </div>
        )}

        <form
          className="pt-3 border-t border-[var(--border-hairline)] space-y-2"
          onSubmit={(e) => {
            e.preventDefault();
            const value = source.trim();
            if (!value) return;
            act(
              nodeApi('/api/security/blacklist', 'POST', { source: value, reason: 'manual' }),
              ru ? 'Добавлено в чёрный список' : 'Added to the blocklist'
            );
            setSource('');
          }}
        >
          <div className="text-xs font-semibold text-[var(--text-primary)]">
            {ru ? 'Заблокировать вручную' : 'Block manually'}
          </div>
          <div className="flex flex-wrap gap-2">
            <input
              className="ms-input flex-1 min-w-[180px] text-sm"
              placeholder={ru ? 'IP-адрес или идентификатор устройства' : 'IP address or device id'}
              value={source}
              onChange={(e) => setSource(e.target.value)}
              aria-label={ru ? 'Кого заблокировать' : 'Who to block'}
            />
            <button type="submit" className="ms-btn-secondary text-xs" disabled={!source.trim()}>
              {ru ? 'Заблокировать' : 'Block'}
            </button>
          </div>
        </form>
      </section>

      {knocks.length > 0 && (
        <section className="ms-card p-4 sm:p-5 space-y-2.5">
          <h3 className="text-sm font-semibold text-[var(--text-primary)]">
            {ru ? 'Последние попытки входа' : 'Recent attempts'}
          </h3>
          <div className="divide-y divide-[var(--border-hairline)]">
            {knocks.slice(0, 8).map((k, i) => (
              <div key={i} className="py-2 flex flex-wrap items-baseline gap-x-3 gap-y-0.5 text-xs">
                <span className="text-[var(--text-muted)] tabular-nums">{when(k.created_at, lang)}</span>
                <span className="font-mono text-[var(--text-primary)] break-all">{k.source}</span>
                <span className="text-[var(--text-secondary)]">{(ru ? ACTION_RU[k.action] : undefined) || k.action}</span>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
};
