import React, { useEffect, useRef, useState } from 'react';
import { DiagStatus, Lang, NetDiagnosis, NetworkCondition } from '../types';
import { Icon, IconName } from './Icons';
import { fetchNetworkDiagnose } from '../api';
import { diagText } from '../i18n';
import { formatCheckTime, publishDetectedCondition } from '../lib/netcond';

interface NetworkCheckPanelProps {
  lang: Lang;
}

type Phase = 'idle' | 'running' | 'done' | 'unavailable' | 'retry';

const STATUS_VIEW: Record<
  DiagStatus,
  { icon: IconName; color: string; soft: string; ru: string; en: string; rank: number }
> = {
  ok: { icon: 'check', color: 'var(--status-ok)', soft: 'var(--status-ok-soft)', ru: 'В порядке', en: 'OK', rank: 3 },
  warn: { icon: 'alert', color: 'var(--status-warn)', soft: 'var(--status-warn-soft)', ru: 'Обратите внимание', en: 'Needs attention', rank: 1 },
  fail: { icon: 'x', color: 'var(--status-danger)', soft: 'var(--status-danger-soft)', ru: 'Нужно поправить', en: 'Needs fixing', rank: 0 },
  unknown: { icon: 'info', color: 'var(--text-secondary)', soft: 'var(--bg-subtle)', ru: 'Не проверено', en: 'Not checked', rank: 2 },
};

const SUMMARY: Record<DiagStatus, { ru: string; en: string }> = {
  ok: { ru: 'Сеть в порядке', en: 'The network looks fine' },
  warn: { ru: 'Есть что поправить, чтобы устройства подключались надёжнее', en: 'A few things can be fixed so that devices connect more reliably' },
  fail: { ru: 'Нужно поправить настройки сети', en: 'Some network settings need fixing' },
  unknown: { ru: 'Пока нельзя сказать, всё ли в порядке', en: 'Cannot say yet whether everything is fine' },
};

/** Итог «ok» при непроверенных пунктах не обещает «всё в порядке»: говорит только о том, что удалось проверить. */
const SUMMARY_OK_PARTIAL = { ru: 'Всё, что удалось проверить, в порядке', en: 'Everything that could be checked is fine' };

/** Причины проверки «Доступ из интернета», при которых доступ снаружи настроен (но снаружи его ещё никто не пробовал). */
const EXTERNAL_ON_REASONS = ['public_address', 'router_port', 'router_port_ipv6', 'ipv6', 'hub'];

const CONDITION_TEXT: Record<NetworkCondition, { ru: string; en: string }> = {
  normal: {
    ru: 'Связь: устройства доступны из своей сети.',
    en: 'Connection: devices are reachable from your own network.',
  },
  restricted: {
    ru: 'Связь: есть замечания по сети, часть подключений может не проходить.',
    en: 'Connection: there are network issues, some connections may not get through.',
  },
  lan_only: {
    ru: 'Связь: работает в своей сети; доступ из интернета не настроен.',
    en: 'Connection: works on your own network; access from the internet is not set up.',
  },
  offline: {
    ru: 'Связь: сейчас нет подключения к сети.',
    en: 'Connection: there is no network connection right now.',
  },
};

/** Блок «Проверка сети»: запускает проверку на узле и показывает спокойные, понятные результаты. */
export const NetworkCheckPanel: React.FC<NetworkCheckPanelProps> = ({ lang }) => {
  const ru = lang === 'ru';
  const [phase, setPhase] = useState<Phase>('idle');
  const [result, setResult] = useState<NetDiagnosis | null>(null);
  const alive = useRef(true);
  const runId = useRef(0);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const run = async () => {
    if (phase === 'running') return;
    const id = ++runId.current;
    setPhase('running');
    try {
      // Кнопка нажата человеком: явная проверка, узел читает профиль сети заново (без минуты кэша).
      const res = await fetchNetworkDiagnose(true);
      if (!alive.current || id !== runId.current) return;
      if (res.state === 'unavailable') {
        setPhase('unavailable');
        return;
      }
      setResult(res.data);
      setPhase('done');
      publishDetectedCondition(res.data.network_condition, Date.now());
    } catch {
      // Любой сбой (нет связи с узлом, внутренний сбой) показываем одной спокойной фразой, без кодов.
      if (!alive.current || id !== runId.current) return;
      setPhase('retry');
    }
  };

  const running = phase === 'running';
  const sorted = result
    ? result.checks
        .map((c, i) => ({ c, i }))
        .sort((a, b) => STATUS_VIEW[a.c.status].rank - STATUS_VIEW[b.c.status].rank || a.i - b.i)
        .map((x) => x.c)
    : [];
  const count = (s: DiagStatus) => (result ? result.checks.filter((c) => c.status === s).length : 0);
  const partialOk = !!result && result.condition === 'ok' && count('unknown') > 0;
  const summary = result ? (partialOk ? SUMMARY_OK_PARTIAL : SUMMARY[result.condition]) : null;
  const summaryView = result ? STATUS_VIEW[result.condition] : null;
  const checkedAt = result ? formatCheckTime(result.checked_at * 1000, lang) : '';
  const externalOn =
    !!result && result.checks.some((c) => c.code === 'external_access' && c.status === 'ok' && EXTERNAL_ON_REASONS.includes(c.reason));
  // Результат показывается и пока идёт повторная проверка (приглушённым), чтобы страница не прыгала.
  const showResult = !!result && (phase === 'done' || phase === 'running');

  return (
    <section className="ms-card p-4 sm:p-5 space-y-4" data-testid="netdiag" aria-labelledby="netdiag-title">
      <div className="flex flex-col sm:flex-row sm:items-start justify-between gap-3">
        <div className="space-y-1 min-w-0">
          <div className="flex items-center gap-2">
            <Icon name="shield" size={18} className="text-[var(--accent)]" />
            <h2 id="netdiag-title" className="text-base font-semibold text-[var(--text-primary)]">
              {ru ? 'Проверка сети' : 'Network check'}
            </h2>
          </div>
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
            {ru
              ? 'Узел посмотрит, как устройство подключено к сети, пропускает ли его брандмауэр и видны ли другие устройства. Ничего не меняется, это только чтение.'
              : 'The node looks at how this device is connected, whether the firewall lets it through and whether other devices are visible. Nothing is changed: it only reads.'}
          </p>
        </div>
        <button
          type="button"
          data-testid="netdiag-run"
          onClick={() => void run()}
          aria-disabled={running}
          aria-busy={running}
          className={`ms-btn-primary text-xs min-h-[44px] w-full sm:w-auto sm:min-w-[11.5rem] shrink-0 ${running ? 'opacity-70 cursor-wait' : ''}`}
        >
          <Icon name="sync" size={14} className={running ? 'animate-spin motion-reduce:animate-none' : ''} />
          <span>
            {running
              ? ru ? 'Проверяем…' : 'Checking…'
              : phase === 'idle'
                ? ru ? 'Проверить' : 'Check'
                : ru ? 'Проверить ещё раз' : 'Check again'}
          </span>
        </button>
      </div>

      <div id="netdiag-result" data-testid="netdiag-result" role="status" aria-live="polite" aria-atomic="true" className="space-y-3">
        {phase === 'unavailable' && (
          <p
            data-testid="netdiag-unavailable"
            className="flex items-start gap-2 text-xs text-[var(--text-secondary)] px-3 py-2.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] leading-relaxed"
          >
            <Icon name="info" size={15} className="mt-0.5 shrink-0 text-[var(--text-muted)]" />
            <span>
              {ru
                ? 'Проверка сети недоступна на этом узле. Она появится после обновления приложения на этом устройстве.'
                : 'The network check is not available on this node. It will appear after the app on this device is updated.'}
            </span>
          </p>
        )}

        {phase === 'retry' && (
          <p
            data-testid="netdiag-retry"
            className="flex items-start gap-2 text-xs text-[var(--text-secondary)] px-3 py-2.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] leading-relaxed"
          >
            <Icon name="info" size={15} className="mt-0.5 shrink-0 text-[var(--text-muted)]" />
            <span>
              {ru
                ? 'Сейчас проверить не получилось. Нажмите «Проверить ещё раз» через минуту.'
                : 'The check could not be done right now. Press "Check again" in a minute.'}
            </span>
          </p>
        )}

        {showResult && result && summary && summaryView && (
            <div
              data-testid="netdiag-summary"
              data-status={result.condition}
              data-stale={running ? 'true' : 'false'}
              className={`flex items-start gap-3 p-3.5 rounded-xl border border-[var(--border-hairline)] ${running ? 'opacity-60' : ''}`}
              style={{ backgroundColor: summaryView.soft }}
            >
              <span
                className="w-8 h-8 rounded-full flex items-center justify-center shrink-0 bg-[var(--bg-surface)]"
                style={{ color: summaryView.color }}
                aria-hidden="true"
              >
                <Icon name={summaryView.icon} size={17} />
              </span>
              <div className="min-w-0 space-y-0.5">
                <div className="text-sm font-semibold text-[var(--text-primary)]" data-testid="netdiag-summary-title">
                  {ru ? summary.ru : summary.en}
                </div>
                {result.network_condition && (
                  <div className="text-xs text-[var(--text-secondary)]" data-testid="netdiag-condition" data-condition={result.network_condition}>
                    {ru ? CONDITION_TEXT[result.network_condition].ru : CONDITION_TEXT[result.network_condition].en}
                    {result.network_condition === 'normal' && externalOn && (
                      <span data-testid="netdiag-external">
                        {ru
                          ? ' Доступ из интернета настроен, но снаружи его пока никто не проверял.'
                          : ' Access from the internet is set up, but nobody has tried it from outside yet.'}
                      </span>
                    )}
                  </div>
                )}
                <div className="text-[11px] text-[var(--text-muted)] tabular-nums" data-testid="netdiag-counts">
                  {ru
                    ? `В порядке: ${count('ok')} · внимание: ${count('warn') + count('fail')} · не проверено: ${count('unknown')}`
                    : `OK: ${count('ok')} · attention: ${count('warn') + count('fail')} · not checked: ${count('unknown')}`}
                </div>
              </div>
            </div>
        )}

        {/* Идёт проверка: строка занимает место строки «Проверено в …», чтобы страница не прыгала. */}
        {running && (
          <p className="flex items-center gap-2 pt-1 text-xs leading-4 text-[var(--text-secondary)]" data-testid="netdiag-running">
            <Icon name="clock" size={14} className="text-[var(--text-muted)]" />
            <span>
              {ru
                ? 'Проверяем сеть. Обычно это занимает несколько секунд, подождите.'
                : 'Checking the network. This usually takes a few seconds, please wait.'}
            </span>
          </p>
        )}
      </div>

      {showResult && !running && (
        <p className="text-xs leading-4 text-[var(--text-muted)] tabular-nums" data-testid="netdiag-checked-at">
          {ru ? `Проверено в ${checkedAt}` : `Checked at ${checkedAt}`}
        </p>
      )}

      {showResult && result && (
            <ul
              className={`space-y-2 ${running ? 'opacity-60' : ''}`}
              data-testid="netdiag-list"
              aria-busy={running}
              aria-label={ru ? 'Результаты проверки сети' : 'Network check results'}
            >
              {sorted.map((c) => {
                const v = STATUS_VIEW[c.status];
                const t = diagText(lang, c);
                return (
                  <li
                    key={c.code}
                    data-testid="netdiag-check"
                    data-code={c.code}
                    data-status={c.status}
                    className="flex items-start gap-3 p-3 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)]"
                  >
                    <span
                      className="w-7 h-7 rounded-full flex items-center justify-center shrink-0 mt-0.5"
                      style={{ backgroundColor: v.soft, color: v.color }}
                      aria-hidden="true"
                    >
                      <Icon name={v.icon} size={15} />
                    </span>
                    <div className="min-w-0 space-y-1">
                      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                        <span className="text-sm font-semibold text-[var(--text-primary)] break-words">{t.title}</span>
                        <span className="text-xs font-medium" style={{ color: v.color }} data-testid="netdiag-check-status">
                          {ru ? v.ru : v.en}
                        </span>
                      </div>
                      <p className="text-xs text-[var(--text-secondary)] leading-relaxed break-words" data-testid="netdiag-check-detail">
                        {t.detail}
                      </p>
                      {t.fix && (
                        <p className="text-xs text-[var(--text-primary)] leading-relaxed break-words" data-testid="netdiag-fix">
                          <span className="font-semibold">{ru ? 'Что сделать: ' : 'What to do: '}</span>
                          {t.fix}
                        </p>
                      )}
                    </div>
                  </li>
                );
              })}
            </ul>
      )}
    </section>
  );
};
