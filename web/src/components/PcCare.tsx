import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { notifyError } from '../lib/notify';
import { composeText, humanizeError } from '../lib/humanError';
import type { Lang } from '../types';
import { Icon } from './Icons';
import { BatteryConfirm, isBatteryConflict } from './PcCareTweaks';
import { SoftNotice } from './SoftNotice';

// «Мой ПК»: здоровье системы, безопасная очистка, автозагрузка и службы. Ничего не читается, пока не нажата кнопка,
// и ничего не меняется без выбора пунктов и отдельного подтверждения.

type Any = any;
type T = (ru: string, en: string) => string;

const translator = (lang: Lang): T => (ru, en) => (lang === 'en' ? en : ru);
const loc = (o: Any, key: string, lang: Lang): string => (lang === 'en' ? o[`${key}_en`] : o[key]) || '';

const size = (b: number, lang: Lang) => {
  const units = lang === 'en' ? ['B', 'KB', 'MB', 'GB', 'TB'] : ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'];
  let i = 0;
  while (b >= 1024 && i < units.length - 1) {
    b /= 1024;
    i++;
  }
  return `${b.toFixed(i > 2 ? 1 : 0)} ${units[i]}`;
};

/** Название пункта автозагрузки или службы по идентификатору (для журнала). */
export const dynamicTitle = (id: string, lang: Lang): string => {
  const service = /^service\.(.+)$/.exec(id);
  if (service) return `${lang === 'en' ? 'Service' : 'Служба'}: ${service[1]}`;
  const startup = /^startup\.[a-z0-9_]+\.(.+)$/.exec(id);
  return startup ? `${lang === 'en' ? 'Startup' : 'Автозагрузка'}: ${startup[1]}` : '';
};

/** Отказ «только показ»: сервер присылает готовую фразу, общая про 403 здесь не подошла бы. */
const failureText = (e: unknown): string =>
  e instanceof ApiError && e.code === 'view_only' ? e.serverText : composeText(humanizeError(e, 'generic'));

const open = (target: string, id?: string) =>
  nodeApi('/api/syshelp/open', 'POST', { target, id }).catch((e) => notifyError(e, 'generic'));

export const OpenButton: React.FC<{ target: string; id?: string; children: React.ReactNode }> = ({ target, id, children }) => (
  <button type="button" className="ms-btn-secondary text-xs" onClick={() => open(target, id)}>
    {children}
  </button>
);

const Card: React.FC<{
  testId: string;
  title: string;
  intro: string;
  actions?: React.ReactNode;
  children: React.ReactNode;
}> = ({ testId, title, intro, actions, children }) => (
  <section className="ms-card p-4 sm:p-5 space-y-3 text-xs min-w-0" data-testid={testId}>
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div className="min-w-0 flex-1 space-y-0.5">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h2>
        <p className="text-[var(--text-secondary)]">{intro}</p>
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2 shrink-0">{actions}</div>}
    </div>
    {children}
  </section>
);

const windowsOnly = (t: T) => <SoftNotice kind="info">{t('Это доступно только на Windows.', 'This is available on Windows only.')}</SoftNotice>;

function useLoad(path: string) {
  const [data, setData] = useState<Any>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const load = async (query = '') => {
    setBusy(true);
    setError('');
    try {
      setData(await nodeApi(path + query));
    } catch (e) {
      setError(failureText(e));
      notifyError(e, 'load');
    } finally {
      setBusy(false);
    }
  };
  return { data, busy, setBusy, error, load };
}

// ------------------------------------------------------------ здоровье

export const PcHealth: React.FC<{
  lang: Lang;
  onSummary?: (s: { findings: number; bad: number; totalEvents: number }) => void;
}> = ({ lang, onSummary }) => {
  const t = translator(lang);
  const { data, busy, error, load } = useLoad('/api/syshelp/health');
  const when = (s: number) => new Date(s * 1000).toLocaleString(lang === 'en' ? 'en-GB' : 'ru-RU');
  const OPEN: Record<string, string> = {
    events: t('Открыть «Просмотр событий»', 'Open Event Viewer'),
    update: t('Открыть Центр обновления', 'Open Windows Update'),
  };
  const findings: Any[] = data?.findings || [];
  const [shown, setShown] = useState<Record<string, boolean>>({});

  useEffect(() => {
    if (!data?.supported || !onSummary) return;
    const bad = findings.filter((f) => f.severity === 'bad').length;
    const totalEvents = findings.reduce((n, f) => n + (Number(f.count) || 0), 0);
    onSummary({ findings: findings.length, bad, totalEvents });
  }, [data, onSummary]);

  const eventLine = (f: Any, e: Any, i: number) => (
    <li key={i} className="space-y-0.5 border-t border-[var(--border-hairline)] pt-1.5">
      <div className="text-[var(--text-primary)] tabular-nums">
        {when(e.at)} · {t('событие', 'event')} {e.event_id}
        {e.disk != null && ` · ${t('диск', 'disk')} ${e.disk}`}
      </div>
      {e.code && (
        <div className="break-all">
          {f.id === 'unexpected_shutdown' && e.code === '0x0'
            ? t('Кода остановки нет: пропало питание, зависание или долгое нажатие кнопки.', 'No stop code: power loss, a hang or the power button held down.')
            : `${t('Код остановки', 'Stop code')}: ${e.code}${e.code_name ? ` (${e.code_name})` : ''}`}
        </div>
      )}
      {e.dump && (
        <div className="break-all flex flex-wrap items-center gap-2">
          <span>
            {t('Файл дампа', 'Dump file')}: {e.dump}
            {e.dump_gone ? ` — ${t('файла уже нет', 'the file is gone')}` : ''}
          </span>
          {!e.dump_gone && (
            <OpenButton target="dump" id={e.dump.split('\\').pop()}>
              {t('Показать в папке', 'Show in folder')}
            </OpenButton>
          )}
        </div>
      )}
    </li>
  );

  return (
    <Card
      testId="pc-health"
      title={t('Здоровье системы', 'System health')}
      intro={t(
        'Читает журнал Windows за 30 дней (без текстов сообщений). Ничего не меняет.',
        'Reads the Windows log for 30 days (no message texts). Changes nothing.',
      )}
      actions={
        <button type="button" data-testid="pc-health-check" className="ms-btn-primary text-xs" disabled={busy} onClick={() => load(data ? '?refresh=1' : '')}>
          {busy ? t('Проверяю…', 'Checking…') : data ? t('Проверить снова', 'Check again') : t('Проверить', 'Check')}
        </button>
      }
    >
      {error && !data && <SoftNotice kind="warn">{error}</SoftNotice>}
      {!data && !busy && !error && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)]">
          {t('Ещё не проверяли. Нажмите «Проверить», чтобы найти синие экраны, внезапные выключения и ошибки диска.', 'Not checked yet. Press “Check” to look for blue screens, unexpected shutdowns and disk errors.')}
        </div>
      )}
      {busy && !data && (
        <div role="status" className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)] flex items-center gap-2">
          <span className="inline-block w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" aria-hidden="true" />
          {t('Читаю журнал Windows за 30 дней…', 'Reading the Windows log for 30 days…')}
        </div>
      )}
      {data?.supported === false && windowsOnly(t)}
      {data?.supported && (
        <div className="space-y-2.5 text-[var(--text-secondary)]">
          {data.failed && <SoftNotice kind="warn">{t('Журнал прочитать не удалось.', 'The log could not be read.')}</SoftNotice>}
          {data.incomplete && <SoftNotice kind="info">{t('Часть журнала прочитать не удалось: список может быть неполным.', 'Part of the log could not be read: the list may be incomplete.')}</SoftNotice>}

          <div className="flex flex-wrap items-center gap-2">
            {!data.failed && !findings.length && !data.incomplete && (
              <div data-testid="pc-health-ok" className="inline-flex items-center gap-1.5 rounded-lg bg-[var(--status-ok-soft)] px-3 py-1.5 text-[var(--status-ok)] font-medium">
                <Icon name="check" className="w-3.5 h-3.5" />
                {t('За 30 дней серьёзных событий не найдено.', 'No serious events in the last 30 days.')}
              </div>
            )}
            {data.uptime_secs != null && (
              <div className="rounded-lg bg-[var(--bg-subtle)] px-3 py-1.5 text-[var(--text-secondary)] tabular-nums">
                {t('Без перезагрузки', 'Uptime')}: <b className="text-[var(--text-primary)]">{Math.floor(data.uptime_secs / 86400)} {t('дн', 'd')}</b>
              </div>
            )}
          </div>

          <div className="space-y-2">
            {findings.map((f) => (
              <div key={f.id} data-testid={`pc-health-${f.id}`} className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/60 p-3 space-y-2 break-words">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2 min-w-0">
                    <span
                      className={`inline-flex items-center rounded-md px-2 py-0.5 text-[11px] font-semibold tabular-nums ${
                        f.severity === 'bad'
                          ? 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]'
                          : 'bg-[var(--bg-surface)] text-[var(--text-primary)]'
                      }`}
                    >
                      {f.count}
                    </span>
                    <span className="font-semibold text-[var(--text-primary)]">{loc(f, 'title', lang)}</span>
                    <span className="text-[var(--text-muted)] text-[11px] tabular-nums">
                      · {t('последний раз', 'last')}: {when(f.last)}
                    </span>
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    {f.events?.length > 0 && (
                      <button
                        type="button"
                        data-testid={`pc-health-details-${f.id}`}
                        className="ms-btn-secondary text-xs"
                        aria-expanded={!!shown[f.id]}
                        onClick={() => setShown({ ...shown, [f.id]: !shown[f.id] })}
                      >
                        {shown[f.id] ? t('Скрыть', 'Hide') : t('События', 'Events')}
                      </button>
                    )}
                    {f.open === 'update' && <OpenButton target="update">{OPEN.update}</OpenButton>}
                    <OpenButton target="events">{OPEN.events}</OpenButton>
                  </div>
                </div>
                <div className="text-[var(--text-secondary)]">
                  {loc(f, 'what', lang)} <span className="text-[var(--text-primary)]">{loc(f, 'advice', lang)}</span>
                </div>
                {shown[f.id] && (
                  <div className="space-y-1.5 pt-1" data-testid={`pc-health-events-${f.id}`}>
                    <ul className="space-y-1.5">{f.events.map((e: Any, i: number) => eventLine(f, e, i))}</ul>
                    {f.id === 'unexpected_shutdown' && (
                      <div className="text-[11px] text-[var(--text-muted)]">
                        {t('Время — это следующее включение: тогда Windows и записывает такое событие.', 'The time is the next start: that is when Windows records such an event.')}
                      </div>
                    )}
                    <div className="text-[11px] text-[var(--text-muted)]">
                      {t(
                        `Показаны последние (не больше 10). В «Просмотре событий» их находят так: «Журналы Windows» → «Система» → «Фильтр текущего журнала» → в поле кодов событий впишите ${f.event_ids?.join(',')}.`,
                        `The latest ones (up to 10). In Event Viewer: Windows Logs → System → Filter Current Log → type ${f.event_ids?.join(',')} into the event ID field.`,
                      )}
                    </div>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      )}
    </Card>
  );
};

// ------------------------------------------------------------ очистка

export const PcCleanup: React.FC<{
  lang: Lang;
  viewOnly?: string;
  hideViewOnlyNotice?: boolean;
  onSummary?: (s: { bytes: number; items: number }) => void;
}> = ({ lang, viewOnly, hideViewOnlyNotice = false, onSummary }) => {
  const t = translator(lang);
  const { data, busy, setBusy, error, load } = useLoad('/api/syshelp/cleanup');
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const [confirming, setConfirming] = useState(false);
  const [result, setResult] = useState<Any[] | null>(null);
  const [progress, setProgress] = useState<Any>(null);
  const [running, setRunning] = useState(false);
  const [failure, setFailure] = useState('');
  const resultRef = useRef<HTMLDivElement>(null);
  const items: Any[] = data?.items || [];
  const chosen = items.filter((i) => picked[i.id] && i.files > 0);
  const total = chosen.reduce((n, i) => n + i.bytes, 0);
  const totalAvailable = items.reduce((n, i) => n + (Number(i.bytes) || 0), 0);

  useEffect(() => {
    if (!data?.supported || !onSummary) return;
    const nonEmpty = items.filter((i) => i.files > 0).length;
    onSummary({ bytes: totalAvailable, items: nonEmpty });
  }, [data, onSummary]);

  const look = () => {
    setPicked({});
    setConfirming(false);
    setFailure('');
    load();
  };
  const poll = async () => {
    try {
      const p = await nodeApi('/api/syshelp/cleanup/progress');
      setProgress(p);
      return p;
    } catch {
      return null;
    }
  };
  // Очистка могла идти или закончиться, пока был открыт другой экран.
  useEffect(() => {
    poll().then((p) => {
      if (p?.running) setRunning(true);
      else if (Array.isArray(p?.results)) setResult(p.results);
    });
  }, []);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(async () => {
      const p = await poll();
      // Запрос на удаление мог быть отправлен не этой страницей: конец виден только по ходу.
      if (p && !p.running && Array.isArray(p.results)) {
        setResult(p.results);
        setRunning(false);
        setConfirming(false);
      }
    }, 700);
    return () => clearInterval(timer);
  }, [running]);
  useEffect(() => {
    if (result && !running) resultRef.current?.scrollIntoView({ block: 'nearest' });
  }, [result, running]);

  const run = async () => {
    setBusy(true);
    setRunning(true);
    setProgress(null);
    setResult(null);
    setFailure('');
    try {
      const r = await nodeApi('/api/syshelp/cleanup/run', 'POST', { ids: chosen.map((i) => i.id), confirm: true });
      setResult(r.results);
      setRunning(false);
      setPicked({});
      setConfirming(false);
      await load();
    } catch (e) {
      setRunning(false);
      setFailure(failureText(e));
      setBusy(false);
    }
  };
  const freed = (result || []).reduce((n, r) => n + r.bytes, 0);
  const deleted = (result || []).reduce((n, r) => n + r.deleted, 0);
  const skipped = (result || []).reduce((n, r) => n + r.skipped, 0);
  const percent = progress?.total_bytes ? Math.min(100, Math.round((progress.bytes / progress.total_bytes) * 100)) : 0;

  return (
    <Card
      testId="pc-cleanup"
      title={t('Безопасная очистка', 'Safe cleanup')}
      intro={t(
        'Только временные файлы и кэши вашей учётной записи. Документы, фото, папки Windows и программ не затрагиваются.',
        'Only temporary files and caches of your account. Documents, photos, Windows and program folders are untouched.',
      )}
      actions={
        <button type="button" data-testid="pc-cleanup-scan" className="ms-btn-primary text-xs" disabled={busy || running} onClick={look}>
          {busy && !running ? t('Считаю…', 'Counting…') : data ? t('Пересчитать', 'Count again') : t('Посмотреть, что можно освободить', 'See what can be freed')}
        </button>
      }
    >
      {error && !data && <SoftNotice kind="warn">{error}</SoftNotice>}
      {!data && !busy && !running && !error && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)]">
          {t('Сначала показывается список и размеры; удаляется только отмеченное после подтверждения.', 'First a list with sizes is shown; only ticked items are deleted after you confirm.')}
        </div>
      )}
      {data?.supported === false && windowsOnly(t)}
      {viewOnly && !hideViewOnlyNotice && <SoftNotice testId="pc-cleanup-view-only">{viewOnly}</SoftNotice>}

      {items.length > 0 && (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2 text-[var(--text-secondary)]">
            <div>
              {t('Можно освободить всего', 'Can be freed in total')}:{' '}
              <b className="text-[var(--text-primary)] tabular-nums">{size(totalAvailable, lang)}</b>
            </div>
            <div className="flex flex-wrap gap-1.5">
              <button
                type="button"
                className="ms-btn-secondary text-xs"
                onClick={() => {
                  const next: Record<string, boolean> = {};
                  items.forEach((it) => {
                    if (it.files > 0) next[it.id] = true;
                  });
                  setPicked(next);
                  setConfirming(false);
                }}
              >
                {t('Выбрать всё', 'Select all')}
              </button>
              <button
                type="button"
                className="ms-btn-secondary text-xs"
                onClick={() => {
                  setPicked({});
                  setConfirming(false);
                }}
              >
                {t('Снять выбор', 'Clear')}
              </button>
            </div>
          </div>

          <div className="space-y-1.5">
            {items.map((i) => (
              <div
                key={i.id}
                data-testid={`pc-cleanup-item-${i.id}`}
                className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/50 overflow-hidden"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
                  <label className="flex items-center gap-2.5 min-w-0 flex-1 cursor-pointer">
                    <input
                      type="checkbox"
                      className="accent-[var(--accent)] shrink-0"
                      disabled={busy || !i.files}
                      checked={!!picked[i.id] && i.files > 0}
                      onChange={(e) => {
                        setPicked({ ...picked, [i.id]: e.target.checked });
                        setConfirming(false);
                      }}
                    />
                    <span className="min-w-0 flex-1 font-medium text-[var(--text-primary)] truncate" title={loc(i, 'title', lang)}>
                      {loc(i, 'title', lang)}
                    </span>
                  </label>
                  <div className="flex items-center gap-2.5 shrink-0">
                    <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
                      {i.files} {t('ф.', 'files')}
                      {i.truncated ? '+' : ''}
                    </span>
                    <span className={`font-semibold tabular-nums min-w-[68px] text-right ${i.bytes > 0 ? 'text-[var(--text-primary)]' : 'text-[var(--text-muted)]'}`}>
                      {size(i.bytes, lang)}
                    </span>
                  </div>
                </div>
                <details className="ms-details">
                <summary className="px-3 pb-2 pt-0 flex items-center gap-1 text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] transition-colors">
                  <Icon name="chevron-right" className="w-3 h-3 transition-transform ms-details-chevron" />
                  <span>{t('Подробнее: что удаляется, не трогается и пути', 'Details: deleted, untouched and paths')}</span>
                </summary>
                <div className="px-3 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-1 text-[var(--text-secondary)]">
                  <div className="break-words">
                    <b className="text-[var(--text-primary)]">{t('Удаляется', 'Deleted')}:</b> {loc(i, 'what', lang)}
                  </div>
                  {loc(i, 'keeps', lang) && (
                    <div className="break-words">
                      <b className="text-[var(--text-primary)]">{t('Не трогается', 'Not touched')}:</b> {loc(i, 'keeps', lang)}
                    </div>
                  )}
                  {loc(i, 'risk', lang) && (
                    <div className="break-words">
                      <b className="text-[var(--text-primary)]">{t('Чем грозит', 'Risk')}:</b> {loc(i, 'risk', lang)}
                    </div>
                  )}
                  <div className="break-all text-[11px] text-[var(--text-muted)]">{i.paths.join(' · ')}</div>
                  <div className="pt-1">
                    <OpenButton target="cleanup_folder" id={i.id}>
                      {t('Открыть папку', 'Open folder')}
                    </OpenButton>
                  </div>
                </div>
                </details>
              </div>
            ))}
          </div>
        </>
      )}

      {items.length > 0 && !confirming && !running && (
        <div className="flex flex-wrap items-center gap-3">
          <button type="button" data-testid="pc-cleanup-delete" className="ms-btn-primary" disabled={busy || !chosen.length || !!viewOnly} onClick={() => setConfirming(true)}>
            {t('Удалить отмеченное', 'Delete ticked')} ({size(total, lang)})
          </button>
          {viewOnly && (
            <span className="text-[11px] text-[var(--text-muted)]">
              {t('Недоступно в режиме «только показ».', 'Unavailable in view-only mode.')}
            </span>
          )}
        </div>
      )}

      {running && (
        <div data-testid="pc-cleanup-progress" role="status" className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-2 text-[var(--text-secondary)]">
          <div className="flex items-center justify-between gap-2">
            <span className="font-medium text-[var(--text-primary)]">{t('Удаляю…', 'Deleting…')}</span>
            <span className="tabular-nums font-semibold text-[var(--text-primary)]">{percent}%</span>
          </div>
          <progress className="block w-full accent-[var(--accent)]" max={100} value={percent} />
          {progress?.running && (
            <div className="break-words tabular-nums">
              {loc(progress, 'title', lang)}: {t('удалено файлов', 'files deleted')} {progress.files} {t('из примерно', 'of about')} {progress.total_files},{' '}
              {size(progress.bytes, lang)} {t('из', 'of')} {size(progress.total_bytes, lang)}
              {progress.skipped > 0 && `, ${t('пропущено', 'skipped')}: ${progress.skipped}`}
            </div>
          )}
          <div className="text-[11px] text-[var(--text-muted)]">
            {t('Это может занять несколько минут. Можно перейти на другой экран — очистка продолжится.', 'This may take minutes. You can leave this screen; cleanup goes on.')}
          </div>
        </div>
      )}

      {failure && (
        <SoftNotice testId="pc-cleanup-error">
          {t('Очистка не выполнена.', 'Cleanup did not run.')} {failure}
        </SoftNotice>
      )}

      {result && !running && (
        <div ref={resultRef} data-testid="pc-cleanup-result" role="status" className="rounded-lg bg-[var(--status-ok-soft)] p-3 space-y-1 text-[var(--text-secondary)]">
          <div className="text-lg font-semibold text-[var(--text-primary)] tabular-nums">
            {t('Освобождено', 'Freed')} {size(freed, lang)}
          </div>
          <div className="text-[var(--text-primary)] tabular-nums">
            {t('Удалено файлов', 'Files deleted')}: {deleted}
            {skipped > 0 && ` · ${t('пропущено занятых или недоступных', 'skipped (in use or no access)')}: ${skipped}`}
          </div>
          {result.map((r) => (
            <div key={r.id} className="break-words">
              {loc(r, 'title', lang)}: {t('удалено файлов', 'files deleted')} {r.deleted} ({size(r.bytes, lang)})
              {r.skipped > 0 && `, ${t('пропущено', 'skipped')}: ${r.skipped}`}
              {r.truncated && (
                <div className="text-[var(--status-warn)]">
                  {t(
                    'Очищено не всё: файлов слишком много для одного прохода. Посмотрите список ещё раз и повторите.',
                    'Not everything was cleaned: too many files for one pass. Look at the list again and repeat.',
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
      )}

      {confirming && !running && chosen.length > 0 && (
        <div data-testid="pc-cleanup-confirm" className="rounded-lg bg-[var(--status-warn-soft)] p-3 space-y-2 text-[var(--text-secondary)]">
          <div className="text-[var(--text-primary)] font-medium">{t('Удалить без возможности восстановления?', 'Delete with no way to restore?')}</div>
          <div className="break-words">
            {chosen.map((i) => loc(i, 'title', lang)).join(', ')} — <b className="tabular-nums">{size(total, lang)}</b>
          </div>
          <div className="flex flex-wrap gap-2">
            <button type="button" data-testid="pc-cleanup-yes" className="ms-btn-primary" disabled={busy} onClick={run}>
              {t('Да, удалить', 'Yes, delete')}
            </button>
            <button type="button" className="ms-btn-secondary" onClick={() => setConfirming(false)}>
              {t('Отмена', 'Cancel')}
            </button>
          </div>
        </div>
      )}

      {(data?.manual || []).length > 0 && (
        <details className="ms-details rounded-lg border border-[var(--border-hairline)]">
          <summary className="flex items-center gap-1.5 px-3 py-2 text-[var(--text-secondary)] font-medium hover:text-[var(--text-primary)]">
            <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
            {t('Что можно проверить вручную', 'Manual checks')} ({data.manual.length})
          </summary>
          <div className="px-3 pb-3 pt-2 border-t border-[var(--border-hairline)] space-y-2">
            {data.manual.map((m: Any) => (
              <div key={m.id} className="flex flex-wrap items-center justify-between gap-2 text-[var(--text-secondary)] break-words">
                <span className="min-w-0 flex-1">
                  <b className="text-[var(--text-primary)]">{loc(m, 'title', lang)}.</b> {loc(m, 'advice', lang)}
                </span>
                <OpenButton target={m.open}>{t('Открыть', 'Open')}</OpenButton>
              </div>
            ))}
          </div>
        </details>
      )}
    </Card>
  );
};

// ------------------------------------------------------------ автозагрузка и службы

const REASON: Record<string, [string, string]> = {
  self: ['Это сама MultiStation: управляется в её настройках.', 'This is MultiStation itself: managed in its settings.'],
  security: ['Похоже на защиту компьютера: не отключаем.', 'Looks like security software: not disabled here.'],
  protected: ['Системная часть Windows: не отключаем.', 'A system part of Windows: not disabled here.'],
  system: ['Служба Windows: не отключаем.', 'A Windows service: not disabled here.'],
  task: ['Задание планировщика: отключается в «Планировщике заданий».', 'A scheduled task: disable it in Task Scheduler.'],
  unsupported: ['Отсюда отключить нельзя.', 'Cannot be disabled from here.'],
};

type StartupFilter = 'all' | 'editable' | 'enabled' | 'disabled' | 'protected';

export const PcStartup: React.FC<{
  lang: Lang;
  journal: Any[];
  reload: () => void;
  viewOnly?: string;
  hideViewOnlyNotice?: boolean;
  onSummary?: (s: { total: number; canDisable: number }) => void;
}> = ({ lang, journal, reload, viewOnly, hideViewOnlyNotice = false, onSummary }) => {
  const t = translator(lang);
  const { data, busy, setBusy, error, load } = useLoad('/api/syshelp/startup');
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const [confirming, setConfirming] = useState(false);
  const [battery, setBattery] = useState<(() => void) | null>(null);
  const [note, setNote] = useState('');
  const [working, setWorking] = useState('');
  const [summary, setSummary] = useState('');
  const [failure, setFailure] = useState('');
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<StartupFilter>('all');

  const applied = new Set<string>(
    journal.filter((j) => j.action === 'apply' && !j.rolled_back && dynamicTitle(j.tweak_id, lang)).map((j) => j.tweak_id),
  );
  const items: Any[] = data?.items || [];
  // «Отключено здесь» — только пока пункт и правда выключен: включённый обратно вне программы отключается снова.
  const offHere = (i: Any) => applied.has(i.id) && !i.enabled;
  const can = (i: Any) => !viewOnly && !!i.id && i.enabled && !i.needs_admin;
  const chosen = items.filter((i) => can(i) && picked[i.id]);

  useEffect(() => {
    if (!data?.supported || !onSummary) return;
    const canDisable = items.filter((i) => !!i.id && i.enabled && !i.needs_admin).length;
    onSummary({ total: items.length, canDisable });
  }, [data, onSummary]);

  const matchesFilter = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (i: Any) => {
      if (q) {
        const hay = `${i.name || ''} ${i.command || ''}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      if (filter === 'editable') return can(i);
      if (filter === 'enabled') return !!i.enabled;
      if (filter === 'disabled') return !i.enabled;
      if (filter === 'protected') return !!i.reason;
      return true;
    };
  }, [query, filter, viewOnly]);

  const disable = async (queue: Any[], session: string | undefined, confirmed: boolean) => {
    setBusy(true);
    setBattery(null);
    setNote('');
    setSummary('');
    setFailure('');
    let done = 0;
    try {
      for (; done < queue.length; done++) {
        setWorking(`${t('Отключаю', 'Disabling')} ${done + 1} ${t('из', 'of')} ${queue.length}: ${queue[done].name}…`);
        const r = await nodeApi('/api/syshelp/tweaks/apply', 'POST', {
          id: queue[done].id,
          session_id: session,
          confirm_battery: confirmed,
        });
        if (r.status === 'needs_admin') {
          setNote(loc(r, 'message', lang));
          break;
        }
        session = r.session_id;
      }
      setPicked({});
      setConfirming(false);
      if (done > 0) setSummary(`${t('Отключено пунктов', 'Items disabled')}: ${done}`);
    } catch (e) {
      if (!confirmed && isBatteryConflict(e)) {
        const rest = queue.slice(done);
        setBattery(() => () => disable(rest, session, true));
      } else {
        setFailure(`${t('Отключено', 'Disabled')} ${done} ${t('из', 'of')} ${queue.length}. ${failureText(e)}`);
        setConfirming(false);
      }
    }
    setWorking('');
    reload();
    await load();
  };

  const rollback = async (id: string, confirmed = false) => {
    setBusy(true);
    setBattery(null);
    setNote('');
    setSummary('');
    setFailure('');
    setWorking(t('Возвращаю…', 'Restoring…'));
    try {
      const r = await nodeApi('/api/syshelp/tweaks/rollback', 'POST', { id, confirm_battery: confirmed });
      if (r.status === 'needs_admin') setNote(loc(r, 'message', lang));
      else setSummary(`${dynamicTitle(id, lang)} — ${t('возвращено', 'restored')}`);
    } catch (e) {
      if (!confirmed && isBatteryConflict(e)) setBattery(() => () => rollback(id, true));
      else setFailure(composeText(humanizeError(e, 'generic')));
    }
    setWorking('');
    reload();
    if (data) await load();
    else setBusy(false);
  };

  const rollbackButton = (id: string) => (
    <button type="button" data-testid={`pc-startup-rollback-${id}`} className="ms-btn-secondary text-xs" disabled={busy} onClick={() => rollback(id)}>
      {t('Вернуть', 'Restore')}
    </button>
  );

  const filteredTotal = items.filter(matchesFilter).length;

  const group = (kinds: string, title: string, settings: React.ReactNode) => {
    const rawList = items.filter((i) => i.kind === kinds);
    const list = rawList.filter(matchesFilter);
    if (!rawList.length) return null;
    if (!list.length && (query.trim() || filter !== 'all')) return null;
    const isFiltering = Boolean(query.trim() || filter !== 'all');
    return (
      <details
        key={kinds}
        open={kinds === 'startup' || isFiltering}
        className="ms-details rounded-lg border border-[var(--border-hairline)] overflow-hidden"
      >
        <summary className="flex items-center justify-between gap-2 px-3 py-2.5 bg-[var(--bg-subtle)]/50 text-[var(--text-primary)] font-medium hover:bg-[var(--bg-hover)] transition-colors">
          <span className="flex items-center gap-1.5 min-w-0">
            <Icon name="chevron-right" className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)] transition-transform ms-details-chevron" />
            <span className="truncate">{title}</span>
          </span>
          <span className="shrink-0 rounded-md bg-[var(--bg-surface)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] tabular-nums">
            {isFiltering ? `${list.length} / ${rawList.length}` : rawList.length}
          </span>
        </summary>
        <div className="p-2 sm:p-3 space-y-2 border-t border-[var(--border-hairline)]">
          <div className="flex flex-wrap items-center justify-between gap-2 pb-1">{settings}</div>
          <div className="space-y-1">
            {list.map((i) => {
              const statusBadge = offHere(i)
                ? { text: t('отключено здесь', 'disabled here'), cls: 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]' }
                : !i.enabled
                  ? { text: t('выключено', 'off'), cls: 'bg-[var(--bg-hover)] text-[var(--text-muted)]' }
                  : applied.has(i.id)
                    ? { text: t('включено вне программы', 're-enabled'), cls: 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]' }
                    : i.reason
                      ? { text: t('защищено', 'protected'), cls: 'bg-[var(--bg-hover)] text-[var(--text-secondary)]' }
                      : i.needs_admin
                        ? { text: t('нужны права', 'needs admin'), cls: 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]' }
                        : { text: t('включено', 'on'), cls: 'bg-[var(--status-ok-soft)] text-[var(--status-ok)]' };

              return (
                <div
                  key={i.key}
                  data-testid={`pc-startup-item-${i.key}`}
                  className="rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)]/40 overflow-hidden"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5">
                    <label className="flex items-center gap-2 min-w-0 flex-1 cursor-pointer">
                      <input
                        type="checkbox"
                        className="accent-[var(--accent)] shrink-0"
                        disabled={busy || !can(i)}
                        checked={can(i) && !!picked[i.id]}
                        onChange={(e) => {
                          setPicked({ ...picked, [i.id]: e.target.checked });
                          setConfirming(false);
                        }}
                      />
                      <span className="min-w-0 flex-1 font-medium text-[var(--text-primary)] truncate" title={i.name}>
                        {i.name}
                      </span>
                    </label>
                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      <span className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${statusBadge.cls}`}>
                        {statusBadge.text}
                      </span>
                      {offHere(i) && rollbackButton(i.id)}
                    </div>
                  </div>
                  <details className="ms-details">
                      <summary className="px-1.5 py-0.5 rounded-md text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] flex items-center gap-0.5 mx-2.5 mb-1.5 w-fit">
                        <Icon name="chevron-right" className="w-3 h-3 transition-transform ms-details-chevron" />
                        <span>{t('Инфо', 'Info')}</span>
                      </summary>
                  <div className="px-3 pb-2.5 pt-2 border-t border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 space-y-1.5 text-[var(--text-secondary)]">
                    {i.command && (
                      <div className="break-all text-[11px] text-[var(--text-muted)] font-mono">
                        {i.command}
                      </div>
                    )}
                    {i.reason && <div>{REASON[i.reason]?.[lang === 'en' ? 1 : 0]}</div>}
                    {i.id && i.needs_admin && (
                      <div>
                        {t(
                          'Отсюда без прав администратора не отключить: выключите в окне Windows (кнопка выше).',
                          'Cannot be disabled from here without administrator rights: turn it off in the Windows window (button above).',
                        )}
                      </div>
                    )}
                    {i.has_folder && (
                      <div>
                        <OpenButton target="startup_folder" id={i.key}>
                          {t('Показать в папке', 'Show in folder')}
                        </OpenButton>
                      </div>
                    )}
                  </div>
                  </details>
                </div>
              );
            })}
          </div>
        </div>
      </details>
    );
  };

  // Отключённые службы пропадают из списка автозапуска: возврат для них остаётся здесь.
  const gone = [...applied].filter((id) => !items.some((i) => i.id === id));

  const filterOptions: [StartupFilter, string, string][] = [
    ['all', 'Все', 'All'],
    ['editable', 'Можно отключить', 'Editable'],
    ['enabled', 'Включённые', 'Enabled'],
    ['disabled', 'Отключённые', 'Disabled'],
    ['protected', 'Защищённые', 'Protected'],
  ];

  return (
    <Card
      testId="pc-startup"
      title={t('Автозагрузка и службы', 'Startup and services')}
      intro={t(
        'Что запускается вместе с Windows. Команды запуска и причины скрыты под «Инфо».',
        'What starts with Windows. Launch commands and reasons are tucked under “Info”.',
      )}
      actions={
        <button
          type="button"
          data-testid="pc-startup-load"
          className="ms-btn-primary text-xs"
          disabled={busy}
          onClick={() => {
            setPicked({});
            setConfirming(false);
            load();
          }}
        >
          {busy ? t('Читаю…', 'Reading…') : data ? t('Обновить список', 'Refresh list') : t('Показать список', 'Show the list')}
        </button>
      }
    >
      {error && !data && <SoftNotice kind="warn">{error}</SoftNotice>}
      {!data && !busy && !error && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-3 text-[var(--text-secondary)]">
          {t('Нажмите «Показать список», чтобы загрузить программы автозагрузки, службы и задания планировщика.', 'Press “Show the list” to load startup programs, services and scheduled tasks.')}
        </div>
      )}
      {data?.supported === false && windowsOnly(t)}
      {viewOnly && !hideViewOnlyNotice && <SoftNotice testId="pc-startup-view-only">{viewOnly}</SoftNotice>}
      {data?.failed && <SoftNotice kind="warn">{t('Список прочитать не удалось.', 'The list could not be read.')}</SoftNotice>}
      {data?.incomplete && <SoftNotice kind="info">{t('Часть списка прочитать не удалось.', 'Part of the list could not be read.')}</SoftNotice>}
      {note && <SoftNotice testId="pc-startup-note">{note}</SoftNotice>}
      {battery && <BatteryConfirm lang={lang} busy={busy} onContinue={battery} onCancel={() => setBattery(null)} />}

      {items.length > 0 && (
        <div className="flex flex-col sm:flex-row sm:items-center gap-2 pt-1">
          <div className="relative flex-1 min-w-0">
            <Icon name="search" className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
            <input
              type="search"
              data-testid="pc-startup-search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t('Поиск по названию или команде…', 'Search by name or command…')}
              className="ms-input w-full pl-8 text-xs"
            />
          </div>
          <div className="flex flex-wrap gap-1">
            {filterOptions.map(([id, ru, en]) => (
              <button
                key={id}
                type="button"
                aria-pressed={filter === id}
                onClick={() => setFilter(id)}
                className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors border ${
                  filter === id
                    ? 'bg-[var(--accent)] text-[var(--accent-ink)] border-[var(--accent)]'
                    : 'bg-[var(--bg-hover)] text-[var(--text-secondary)] border-[var(--border-hairline)] hover:text-[var(--text-primary)]'
                }`}
              >
                {t(ru, en)}
              </button>
            ))}
          </div>
        </div>
      )}

      {items.length > 0 && filteredTotal === 0 && (
        <div className="rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-4 text-center text-[var(--text-muted)]">
          {t('По этому фильтру ничего не найдено.', 'Nothing matches this filter.')}
        </div>
      )}

      <div className="space-y-2">
        {group('startup', t('Программы при входе', 'Programs at sign-in'), <OpenButton target="startup_apps">{t('Открыть настройки автозагрузки Windows', 'Open Windows startup settings')}</OpenButton>)}
        {group('service', t('Службы с автозапуском', 'Automatic services'), <OpenButton target="services">{t('Открыть «Службы»', 'Open Services')}</OpenButton>)}
        {group('task', t('Задания планировщика', 'Scheduled tasks'), <OpenButton target="tasks">{t('Открыть «Планировщик заданий»', 'Open Task Scheduler')}</OpenButton>)}
      </div>

      {working && (
        <div role="status" className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2 text-[var(--text-primary)]">
          {working}
        </div>
      )}
      {summary && !working && (
        <div role="status" data-testid="pc-startup-summary" className="rounded-lg bg-[var(--status-ok-soft)] p-3 text-[var(--text-primary)] break-words">
          {summary}
        </div>
      )}
      {failure && <SoftNotice testId="pc-startup-error">{failure}</SoftNotice>}
      {gone.map((id) => (
        <div key={id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-[var(--bg-subtle)]/60 px-3 py-2 text-[var(--text-secondary)]">
          <span className="min-w-0 break-words">
            {dynamicTitle(id, lang)} — {t('отключено здесь', 'disabled here')}
          </span>
          {rollbackButton(id)}
        </div>
      ))}
      {items.length > 0 && !confirming && (
        <button type="button" data-testid="pc-startup-disable" className="ms-btn-primary" disabled={busy || !chosen.length} onClick={() => setConfirming(true)}>
          {t('Отключить отмеченное', 'Disable ticked')} ({chosen.length})
        </button>
      )}
      {confirming && chosen.length > 0 && (
        <div data-testid="pc-startup-confirm" className="rounded-lg bg-[var(--status-warn-soft)] p-3 space-y-2 text-[var(--text-secondary)]">
          <div className="text-[var(--text-primary)] font-medium">{t('Отключить эти пункты?', 'Disable these items?')}</div>
          {chosen.map((i) => (
            <div key={i.key} className="break-words">
              <b className="text-[var(--text-primary)]">{i.name}</b> —{' '}
              {i.kind === 'service'
                ? t('служба остановится; её программа может перестать обновляться или работать', 'the service stops; its program may stop updating or working')
                : t('не будет запускаться сама', 'will no longer start by itself')}
            </div>
          ))}
          <div className="flex flex-wrap gap-2">
            <button type="button" data-testid="pc-startup-yes" className="ms-btn-primary" disabled={busy} onClick={() => disable(chosen, undefined, false)}>
              {t('Да, отключить', 'Yes, disable')}
            </button>
            <button type="button" className="ms-btn-secondary" onClick={() => setConfirming(false)}>
              {t('Отмена', 'Cancel')}
            </button>
          </div>
        </div>
      )}
    </Card>
  );
};
