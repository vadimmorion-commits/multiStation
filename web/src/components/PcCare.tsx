import React, { useEffect, useRef, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { notifyError } from '../lib/notify';
import { composeText, humanizeError } from '../lib/humanError';
import type { Lang } from '../types';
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

const Card: React.FC<{ testId: string; title: string; intro: string; children: React.ReactNode }> = ({ testId, title, intro, children }) => (
  <section className="ms-card p-5 space-y-3 text-xs min-w-0" data-testid={testId}>
    <h2 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h2>
    <p className="text-[var(--text-secondary)]">{intro}</p>
    {children}
  </section>
);

const windowsOnly = (t: T) => <SoftNotice kind="info">{t('Это доступно только на Windows.', 'This is available on Windows only.')}</SoftNotice>;

function useLoad(path: string) {
  const [data, setData] = useState<Any>(null);
  const [busy, setBusy] = useState(false);
  const load = async (query = '') => {
    setBusy(true);
    try {
      setData(await nodeApi(path + query));
    } catch (e) {
      notifyError(e, 'load');
    } finally {
      setBusy(false);
    }
  };
  return { data, busy, setBusy, load };
}

// ------------------------------------------------------------ здоровье

export const PcHealth: React.FC<{ lang: Lang }> = ({ lang }) => {
  const t = translator(lang);
  const { data, busy, load } = useLoad('/api/syshelp/health');
  const when = (s: number) => new Date(s * 1000).toLocaleString(lang === 'en' ? 'en-GB' : 'ru-RU');
  const OPEN: Record<string, string> = {
    events: t('Открыть «Просмотр событий»', 'Open Event Viewer'),
    update: t('Открыть Центр обновления', 'Open Windows Update'),
  };
  const findings: Any[] = data?.findings || [];
  const [shown, setShown] = useState<Record<string, boolean>>({});
  const eventLine = (f: Any, e: Any, i: number) => (
    <li key={i} className="space-y-0.5 border-t border-[var(--border-hairline)] pt-1">
      <div className="text-[var(--text-primary)]">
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
        <div className="break-all">
          {t('Файл дампа', 'Dump file')}: {e.dump}
          {e.dump_gone ? (
            ` — ${t('файла уже нет', 'the file is gone')}`
          ) : (
            <>
              {' '}
              <OpenButton target="dump" id={e.dump.split('\\').pop()}>
                {t('Показать в папке', 'Show in folder')}
              </OpenButton>
            </>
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
        'Читает журнал Windows за 30 дней: номера и время событий, код остановки, путь системного дампа и номер диска — без текстов сообщений. Ничего не меняет.',
        'Reads the Windows log for 30 days: event numbers and times, stop code, system dump path and disk number — no message texts. Changes nothing.',
      )}
    >
      <button type="button" data-testid="pc-health-check" className="ms-btn-secondary" disabled={busy} onClick={() => load(data ? '?refresh=1' : '')}>
        {busy ? t('Проверяю…', 'Checking…') : data ? t('Проверить снова', 'Check again') : t('Проверить', 'Check')}
      </button>
      {data?.supported === false && windowsOnly(t)}
      {data?.supported && (
        <div className="space-y-3 text-[var(--text-secondary)]">
          {data.failed && <SoftNotice>{t('Журнал прочитать не удалось.', 'The log could not be read.')}</SoftNotice>}
          {data.incomplete && <SoftNotice>{t('Часть журнала прочитать не удалось: список может быть неполным.', 'Part of the log could not be read: the list may be incomplete.')}</SoftNotice>}
          {!data.failed && !findings.length && !data.incomplete && (
            <div data-testid="pc-health-ok">{t('За 30 дней серьёзных событий не найдено.', 'No serious events in the last 30 days.')}</div>
          )}
          {findings.map((f) => (
            <div key={f.id} data-testid={`pc-health-${f.id}`} className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-1 break-words">
              <div className={`font-medium ${f.severity === 'bad' ? 'text-[var(--status-warn)]' : 'text-[var(--text-primary)]'}`}>
                {loc(f, 'title', lang)}: {f.count}
              </div>
              <div>
                {t('Последний раз', 'Last time')}: {when(f.last)}
              </div>
              <div>{loc(f, 'what', lang)}</div>
              <div className="text-[var(--text-primary)]">{loc(f, 'advice', lang)}</div>
              <div className="flex flex-wrap gap-2">
                {f.events?.length > 0 && (
                  <button
                    type="button"
                    data-testid={`pc-health-details-${f.id}`}
                    className="ms-btn-secondary text-xs"
                    aria-expanded={!!shown[f.id]}
                    onClick={() => setShown({ ...shown, [f.id]: !shown[f.id] })}
                  >
                    {shown[f.id] ? t('Скрыть подробности', 'Hide details') : t('Показать эти события', 'Show these events')}
                  </button>
                )}
                {f.open === 'update' && <OpenButton target="update">{OPEN.update}</OpenButton>}
                <OpenButton target="events">{OPEN.events}</OpenButton>
              </div>
              {shown[f.id] && (
                <div className="space-y-1" data-testid={`pc-health-events-${f.id}`}>
                  <ul className="space-y-1">{f.events.map((e: Any, i: number) => eventLine(f, e, i))}</ul>
                  {f.id === 'unexpected_shutdown' && (
                    <div>{t('Время — это следующее включение: тогда Windows и записывает такое событие.', 'The time is the next start: that is when Windows records such an event.')}</div>
                  )}
                  <div>
                    {t(
                      `Показаны последние (не больше 10). В «Просмотре событий» их находят так: «Журналы Windows» → «Система» → «Фильтр текущего журнала» → в поле кодов событий впишите ${f.event_ids?.join(',')}.`,
                      `The latest ones (up to 10). In Event Viewer: Windows Logs → System → Filter Current Log → type ${f.event_ids?.join(',')} into the event ID field.`,
                    )}
                  </div>
                </div>
              )}
            </div>
          ))}
          {data.uptime_secs != null && (
            <div>
              {t('Компьютер работает без перезагрузки, дней', 'Days since the last restart')}: {Math.floor(data.uptime_secs / 86400)}
            </div>
          )}
        </div>
      )}
    </Card>
  );
};

// ------------------------------------------------------------ очистка

export const PcCleanup: React.FC<{ lang: Lang; viewOnly?: string }> = ({ lang, viewOnly }) => {
  const t = translator(lang);
  const { data, busy, setBusy, load } = useLoad('/api/syshelp/cleanup');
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
        'Только временные файлы и кэши вашей учётной записи из папок, указанных у каждого пункта. Папки Windows и программ, документы и фото сюда не входят. Сначала список, удаляется лишь отмеченное и после подтверждения.',
        'Only temporary files and caches of your account, from the folders listed under each item. Windows and program folders, documents and photos are not included. First a list; only what you tick is deleted, after you confirm.',
      )}
    >
      <button type="button" data-testid="pc-cleanup-scan" className="ms-btn-secondary" disabled={busy || running} onClick={look}>
        {busy && !running ? t('Считаю…', 'Counting…') : t('Посмотреть, что можно освободить', 'See what can be freed')}
      </button>
      {data?.supported === false && windowsOnly(t)}
      {viewOnly && <SoftNotice testId="pc-cleanup-view-only">{viewOnly}</SoftNotice>}
      {items.map((i) => (
        <div key={i.id} data-testid={`pc-cleanup-item-${i.id}`} className="space-y-0.5 text-[var(--text-secondary)]">
          <label className="flex items-start gap-2 cursor-pointer">
            <input
              type="checkbox"
              className="accent-[var(--accent)] mt-0.5"
              disabled={busy || !i.files}
              checked={!!picked[i.id] && i.files > 0}
              onChange={(e) => {
                setPicked({ ...picked, [i.id]: e.target.checked });
                setConfirming(false);
              }}
            />
            <span className="min-w-0 break-words">
              <b className="text-[var(--text-primary)]">{loc(i, 'title', lang)}</b> — {size(i.bytes, lang)}, {t('файлов', 'files')}: {i.files}
              {i.truncated && ` (${t('посчитано не всё', 'not everything was counted')})`}
            </span>
          </label>
          <div className="break-words">
            <b>{t('Удаляется', 'Deleted')}:</b> {loc(i, 'what', lang)}
          </div>
          {loc(i, 'keeps', lang) && (
            <div className="break-words">
              <b>{t('Не трогается', 'Not touched')}:</b> {loc(i, 'keeps', lang)}
            </div>
          )}
          {loc(i, 'risk', lang) && (
            <div className="break-words">
              <b>{t('Чем грозит', 'Risk')}:</b> {loc(i, 'risk', lang)}
            </div>
          )}
          <div className="break-all text-[var(--text-muted)]">{i.paths.join(' · ')}</div>
          <OpenButton target="cleanup_folder" id={i.id}>
            {t('Открыть папку', 'Open folder')}
          </OpenButton>
        </div>
      ))}
      {items.length > 0 && !confirming && !running && (
        <button type="button" data-testid="pc-cleanup-delete" className="ms-btn-primary" disabled={busy || !chosen.length || !!viewOnly} onClick={() => setConfirming(true)}>
          {t('Удалить отмеченное', 'Delete ticked')} ({size(total, lang)})
        </button>
      )}
      {running && (
        <div data-testid="pc-cleanup-progress" role="status" className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-2 text-[var(--text-secondary)]">
          <button type="button" className="ms-btn-primary" disabled>
            {t('Удаляю…', 'Deleting…')}
          </button>
          <progress className="block w-full accent-[var(--accent)]" max={100} value={percent} />
          {progress?.running && (
            <div className="break-words">
              {loc(progress, 'title', lang)}: {t('удалено файлов', 'files deleted')} {progress.files} {t('из примерно', 'of about')} {progress.total_files},{' '}
              {size(progress.bytes, lang)} {t('из', 'of')} {size(progress.total_bytes, lang)}
              {progress.skipped > 0 && `, ${t('пропущено', 'skipped')}: ${progress.skipped}`}
            </div>
          )}
          <div>{t('Это может занять несколько минут. Можно перейти на другой экран — очистка продолжится.', 'This may take minutes. You can leave this screen; cleanup goes on.')}</div>
        </div>
      )}
      {failure && (
        <SoftNotice testId="pc-cleanup-error">
          {t('Очистка не выполнена.', 'Cleanup did not run.')} {failure}
        </SoftNotice>
      )}
      {result && !running && (
        <div ref={resultRef} data-testid="pc-cleanup-result" role="status" className="rounded-lg bg-[var(--status-ok-soft)] p-3 space-y-1 text-[var(--text-secondary)]">
          <div className="text-lg font-semibold text-[var(--text-primary)]">
            {t('Освобождено', 'Freed')} {size(freed, lang)}
          </div>
          <div className="text-[var(--text-primary)]">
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
            {chosen.map((i) => loc(i, 'title', lang)).join(', ')} — {size(total, lang)}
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
      {(data?.manual || []).map((m: Any) => (
        <div key={m.id} className="text-[var(--text-secondary)] break-words">
          <b className="text-[var(--text-primary)]">{loc(m, 'title', lang)}.</b> {loc(m, 'advice', lang)}{' '}
          <OpenButton target={m.open}>{t('Открыть', 'Open')}</OpenButton>
        </div>
      ))}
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

export const PcStartup: React.FC<{ lang: Lang; journal: Any[]; reload: () => void; viewOnly?: string }> = ({ lang, journal, reload, viewOnly }) => {
  const t = translator(lang);
  const { data, busy, setBusy, load } = useLoad('/api/syshelp/startup');
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const [confirming, setConfirming] = useState(false);
  const [battery, setBattery] = useState<(() => void) | null>(null);
  const [note, setNote] = useState('');
  const [working, setWorking] = useState('');
  const [summary, setSummary] = useState('');
  const [failure, setFailure] = useState('');

  const applied = new Set<string>(
    journal.filter((j) => j.action === 'apply' && !j.rolled_back && dynamicTitle(j.tweak_id, lang)).map((j) => j.tweak_id),
  );
  const items: Any[] = data?.items || [];
  // «Отключено здесь» — только пока пункт и правда выключен: включённый обратно вне программы отключается снова.
  const offHere = (i: Any) => applied.has(i.id) && !i.enabled;
  const can = (i: Any) => !viewOnly && !!i.id && i.enabled && !i.needs_admin;
  const chosen = items.filter((i) => can(i) && picked[i.id]);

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

  const group = (kinds: string, title: string, settings: React.ReactNode) => {
    const list = items.filter((i) => i.kind === kinds);
    if (!list.length) return null;
    return (
      <details open={kinds === 'startup'}>
        <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
          {title}: {list.length}
        </summary>
        <div className="space-y-2 pt-2">
          {settings}
          {list.map((i) => (
            <div key={i.key} data-testid={`pc-startup-item-${i.key}`} className="space-y-0.5 text-[var(--text-secondary)]">
              <label className="flex items-start gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  className="accent-[var(--accent)] mt-0.5"
                  disabled={busy || !can(i)}
                  checked={can(i) && !!picked[i.id]}
                  onChange={(e) => {
                    setPicked({ ...picked, [i.id]: e.target.checked });
                    setConfirming(false);
                  }}
                />
                <span className="min-w-0 break-words">
                  <b className="text-[var(--text-primary)]">{i.name}</b>
                  {offHere(i)
                    ? ` — ${t('отключено здесь', 'disabled here')}`
                    : !i.enabled
                      ? ` — ${t('уже выключено', 'already off')}`
                      : applied.has(i.id)
                        ? ` — ${t('снова включено вне программы', 'turned on again outside the program')}`
                        : ''}
                </span>
              </label>
              <div className="break-all text-[var(--text-muted)]">{i.command}</div>
              {i.reason && <div>{REASON[i.reason]?.[lang === 'en' ? 1 : 0]}</div>}
              {i.id && i.needs_admin && (
                <div>
                  {t(
                    'Отсюда без прав администратора не отключить: выключите в окне Windows (кнопка выше).',
                    'Cannot be disabled from here without administrator rights: turn it off in the Windows window (button above).',
                  )}
                </div>
              )}
              <div className="flex flex-wrap gap-2">
                {offHere(i) && rollbackButton(i.id)}
                {i.has_folder && (
                  <OpenButton target="startup_folder" id={i.key}>
                    {t('Показать в папке', 'Show in folder')}
                  </OpenButton>
                )}
              </div>
            </div>
          ))}
        </div>
      </details>
    );
  };

  // Отключённые службы пропадают из списка автозапуска: возврат для них остаётся здесь.
  const gone = [...applied].filter((id) => !items.some((i) => i.id === id));

  return (
    <Card
      testId="pc-startup"
      title={t('Автозагрузка и службы', 'Startup and services')}
      intro={t(
        'Что запускается вместе с Windows. Отмеченное отключается после подтверждения, каждое отключение можно вернуть.',
        'What starts with Windows. Ticked items are disabled after you confirm; each can be restored.',
      )}
    >
      <button
        type="button"
        data-testid="pc-startup-load"
        className="ms-btn-secondary"
        disabled={busy}
        onClick={() => {
          setPicked({});
          setConfirming(false);
          load();
        }}
      >
        {busy ? t('Читаю…', 'Reading…') : t('Показать список', 'Show the list')}
      </button>
      {data?.supported === false && windowsOnly(t)}
      {viewOnly && <SoftNotice testId="pc-startup-view-only">{viewOnly}</SoftNotice>}
      {data?.failed && <SoftNotice>{t('Список прочитать не удалось.', 'The list could not be read.')}</SoftNotice>}
      {data?.incomplete && <SoftNotice>{t('Часть списка прочитать не удалось.', 'Part of the list could not be read.')}</SoftNotice>}
      {note && <SoftNotice testId="pc-startup-note">{note}</SoftNotice>}
      {battery && <BatteryConfirm lang={lang} busy={busy} onContinue={battery} onCancel={() => setBattery(null)} />}
      {group('startup', t('Программы при входе', 'Programs at sign-in'), <OpenButton target="startup_apps">{t('Открыть настройки автозагрузки Windows', 'Open Windows startup settings')}</OpenButton>)}
      {group('service', t('Службы с автозапуском', 'Automatic services'), <OpenButton target="services">{t('Открыть «Службы»', 'Open Services')}</OpenButton>)}
      {group('task', t('Задания планировщика', 'Scheduled tasks'), <OpenButton target="tasks">{t('Открыть «Планировщик заданий»', 'Open Task Scheduler')}</OpenButton>)}
      {working && (
        <div role="status" className="text-[var(--text-primary)]">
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
        <div key={id} className="flex flex-wrap items-center justify-between gap-2 text-[var(--text-secondary)]">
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
              {i.name} —{' '}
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
