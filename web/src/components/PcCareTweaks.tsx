import React, { useEffect, useMemo, useRef, useState } from 'react';
import { nodeApi, ApiError } from '../api';
import { techDetailsOn } from '../lib/humanError';
import { notifyError } from '../lib/notify';
import { tr } from '../i18n';
import type { Lang } from '../types';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';
import { dynamicTitle } from './PcCare';
import { PcSets } from './PcSets';

// Вкладка «Мой ПК»: твики Windows с обязательным предпросмотром, откатом отдельного твика и целой сессии.
// Состояние по умолчанию: «только показать». Ничего не меняется, пока пользователь сам не нажал «Применить»
// после предпросмотра. Тексты ошибок и отказов спокойные: без кодов, красного цвета и сырых серверных строк.

type Any = any;

const BATTERY_RE = /батаре|battery/i;

/** 409 с упоминанием батареи: сервер просит подтвердить работу от батареи. */
export const isBatteryConflict = (e: unknown): boolean =>
  e instanceof ApiError && e.status === 409 && BATTERY_RE.test(e.serverText);

const isProtectedTarget = (e: unknown): boolean => e instanceof ApiError && e.code === 'protected_target';

const pick = (lang: Lang, ru: string, en: string) => (lang === 'en' ? en : ru);

/** Поле сервера на языке интерфейса: `title` / `title_en`. */
const loc = (o: Any, key: string, lang: Lang): string => {
  if (!o) return '';
  const en = o[`${key}_en`];
  const ru = o[key];
  return lang === 'en' ? en || ru || '' : ru || en || '';
};

const fmtDate = (secs: number, lang: Lang) =>
  new Date(secs * 1000).toLocaleString(lang === 'en' ? 'en-GB' : 'ru-RU', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });

const riskLabel = (risk: string, lang: Lang) => {
  const ru: Record<string, string> = { low: 'низкий', medium: 'средний', high: 'высокий' };
  const en: Record<string, string> = { low: 'low', medium: 'medium', high: 'high' };
  return (lang === 'en' ? en : ru)[risk] || risk;
};

const riskTone = (risk: string): 'ok' | 'warn' | 'bad' =>
  risk === 'low' ? 'ok' : risk === 'high' ? 'bad' : 'warn';

const Pill: React.FC<{ tone?: 'ok' | 'warn' | 'bad' | 'muted'; children: React.ReactNode; testId?: string }> = ({
  tone = 'muted',
  children,
  testId,
}) => {
  const cls =
    tone === 'ok'
      ? 'bg-[var(--status-ok-soft)] text-[var(--status-ok)]'
      : tone === 'bad'
        ? 'bg-red-500/15 text-red-400 border border-red-500/30'
        : tone === 'warn'
          ? 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]'
          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]';
  return (
    <span data-testid={testId} className={`inline-flex items-center rounded-md px-2 py-0.5 text-[11px] font-medium whitespace-nowrap ${cls}`}>
      {children}
    </span>
  );
};

// ------------------------------------------------------------ полоска прав

/** Коды отказа по паспорту компьютера: сервер присылает готовую фразу. */
const isPassportRefusal = (e: unknown): e is ApiError =>
  e instanceof ApiError && (e.code === 'view_only' || e.code === 'not_suitable');

/**
 * Полоска в шапке вкладки: права администратора. Вместо совета перезапустить программу — кнопка, которая запускает
 * помощника (окно Windows с вопросом о правах появляется только по нажатию).
 */
export const ElevatedStrip: React.FC<{
  elevated: boolean | undefined;
  /** `status.helper`. */
  helper: Any;
  /** `status.helper_can_start`: `false` — запуск откажет, кнопку не показываем. */
  canStart: boolean | undefined;
  viewOnly: boolean;
  lang: Lang;
  onChanged: () => void;
}> = ({ elevated, helper, canStart, viewOnly, lang, onChanged }) => {
  const [waiting, setWaiting] = useState(false);
  const [message, setMessage] = useState('');
  if (elevated === undefined) return null;
  if (elevated)
    return (
      <div data-testid="pc-elevated-ok" className="inline-flex items-center gap-1.5 rounded-lg bg-[var(--status-ok-soft)] px-2.5 py-1 text-[11px] font-medium text-[var(--status-ok)]">
        <Icon name="check" className="w-3.5 h-3.5" />
        {pick(lang, 'Права администратора: доступны все настройки.', 'Administrator rights: all settings are available.')}
      </div>
    );

  const call = async (path: string) => {
    setWaiting(true);
    setMessage('');
    try {
      const r = await nodeApi(path, 'POST', {});
      if (r && !['running', 'already_running', 'stopped', 'elevated'].includes(r.status)) setMessage(loc(r, 'message', lang));
    } catch (e) {
      notifyError(e, 'generic');
    } finally {
      setWaiting(false);
      onChanged();
    }
  };

  if (helper?.running)
    return (
      <SoftNotice kind="info" testId="pc-helper-running">
        <b className="text-[var(--text-primary)]">{pick(lang, 'Изменения разрешены.', 'Changes are allowed.')}</b>{' '}
        {pick(
          lang,
          'Разрешение закончится само: после 15 минут без действий или через час.',
          'The permission ends by itself: after 15 idle minutes or in an hour.',
        )}{' '}
        <button type="button" data-testid="pc-helper-stop" className="ms-btn-secondary text-xs" disabled={waiting} onClick={() => call('/api/syshelp/helper/stop')}>
          {pick(lang, 'Запретить сейчас', 'Revoke now')}
        </button>
      </SoftNotice>
    );
  // Компьютеру «только показ» разрешать нечего.
  if (viewOnly) return null;
  return (
    <div className="space-y-2">
      <div
        data-testid="pc-elevated-strip"
        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[var(--status-warn)]/35 bg-[var(--status-warn-soft)] px-3 py-2 text-xs text-[var(--text-secondary)]"
      >
        <div className="min-w-0 flex-1">
          <b className="text-[var(--text-primary)]">
            {pick(lang, 'Обычные права: часть настроек недоступна.', 'Standard rights: some settings are unavailable.')}
          </b>{' '}
          {canStart === false
            ? pick(
                lang,
                'Разрешить изменения отсюда нельзя (нужна установка в Program Files для всех пользователей).',
                'Changes cannot be allowed from here (requires an all-users install in Program Files).',
              )
            : pick(
                lang,
                'Разрешение действует не дольше часа и только для настроек из списка.',
                'Permission lasts up to an hour and covers only listed settings.',
              )}
        </div>
        {canStart !== false && (
          <button type="button" data-testid="pc-helper-start" className="ms-btn-primary text-xs shrink-0" disabled={waiting} onClick={() => call('/api/syshelp/helper/start')}>
            {pick(lang, 'Разрешить изменения', 'Allow changes')}
          </button>
        )}
      </div>
      {waiting && (
        <div role="status" className="text-xs text-[var(--text-primary)]">
          {pick(lang, 'Ответьте в окне Windows…', 'Answer the Windows prompt…')}
        </div>
      )}
      {message && <SoftNotice testId="pc-helper-message">{message}</SoftNotice>}
    </div>
  );
};

// ------------------------------------------------------------ подтверждение батареи

/** Спокойное подтверждение внутри приложения вместо window.confirm. */
export const BatteryConfirm: React.FC<{
  lang: Lang;
  onContinue: () => void;
  onCancel: () => void;
  busy?: boolean;
}> = ({ lang, onContinue, onCancel, busy }) => (
  <div
    data-testid="pc-battery-confirm"
    className="rounded-lg bg-[var(--status-warn-soft)] px-3 py-3 text-xs text-[var(--text-secondary)] space-y-2"
  >
    <div className="text-[var(--text-primary)] font-medium">
      {pick(lang, 'Компьютер работает от батареи', 'The computer is running on battery')}
    </div>
    <div>
      {pick(
        lang,
        'Действие может занять время и разрядить батарею. Лучше подключить зарядку. Продолжить сейчас?',
        'This may take a while and drain the battery. It is better to plug in the charger. Continue now?',
      )}
    </div>
    <div className="flex flex-wrap gap-2">
      <button type="button" data-testid="pc-battery-continue" className="ms-btn-primary" disabled={busy} onClick={onContinue}>
        {pick(lang, 'Продолжить', 'Continue')}
      </button>
      <button type="button" data-testid="pc-battery-cancel" className="ms-btn-secondary" onClick={onCancel}>
        {pick(lang, 'Отмена', 'Cancel')}
      </button>
    </div>
  </div>
);

// ------------------------------------------------------------ предпросмотр

const canApplyPreview = (p: Any) => !!p && p.can_apply === true && p.would_change === true && !p.already_applied;

const BeforeAfter: React.FC<{ p: Any; lang: Lang }> = ({ p, lang }) => (
  <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-xs">
    <div className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2 min-w-0">
      <div className="text-[11px] text-[var(--text-muted)]">{pick(lang, 'Было', 'Now')}</div>
      <div className="text-[var(--text-primary)] break-words font-mono text-[11px]">
        {p.before ?? (p.before_missing ? pick(lang, 'значения нет', 'no value') : '—')}
      </div>
    </div>
    <div className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2 min-w-0">
      <div className="text-[11px] text-[var(--text-muted)]">{pick(lang, 'Станет', 'Will become')}</div>
      <div className="text-[var(--text-primary)] break-words font-mono text-[11px]">{p.after ?? '—'}</div>
    </div>
  </div>
);

const NeedsAdminNote: React.FC<{ lang: Lang; testId?: string }> = ({ lang, testId }) => (
  <SoftNotice kind="warn" testId={testId}>
    <b className="text-[var(--text-primary)]">
      {pick(lang, 'Нужны права администратора.', 'Administrator rights are needed.')}
    </b>{' '}
    {pick(
      lang,
      'Это изменение пока недоступно, и в системе ничего не поменялось. Нажмите «Разрешить изменения» в начале раздела и повторите.',
      'This change is not available yet and nothing was changed. Press “Allow changes” at the top of this section and try again.',
    )}
  </SoftNotice>
);

const PreviewDetails: React.FC<{
  p: Any;
  tweak?: Any;
  lang: Lang;
  onBattery: boolean;
  onClose: () => void;
}> = ({ p, tweak, lang, onBattery, onClose }) => {
  const caveat = loc(p, 'caveat', lang);
  const riskNote = loc(p, 'risk_note', lang);
  const benefit = loc(tweak, 'benefit', lang);
  return (
    <div
      data-testid={`pc-preview-${p.tweak_id}`}
      data-status={p.status}
      className="rounded-lg border border-[var(--accent)]/35 bg-[var(--bg-surface)]/80 p-3 space-y-2"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-xs text-[var(--text-primary)] font-medium">
          {pick(lang, 'Предпросмотр: пока ничего не изменено', 'Preview: nothing has been changed yet')}
        </div>
        <button type="button" className="ms-btn-secondary text-xs" onClick={onClose}>
          {pick(lang, 'Скрыть', 'Hide')}
        </button>
      </div>
      {p.status === 'already_applied' && (
        <SoftNotice kind="info">{pick(lang, 'Это уже применено. Менять нечего.', 'Already applied. Nothing to change.')}</SoftNotice>
      )}
      {p.status === 'unreadable' && (
        <SoftNotice kind="warn">
          {pick(
            lang,
            'Не удалось прочитать текущее значение, поэтому применять не будем: в системе ничего не изменится.',
            'Could not read the current value, so nothing will be applied: the system stays as it is.',
          )}
          {techDetailsOn() && p.read_error ? ` (${p.read_error})` : ''}
        </SoftNotice>
      )}
      {(p.status === 'view_only' || p.status === 'not_suitable') && (
        <SoftNotice kind="warn">{loc(p, 'message', lang)}</SoftNotice>
      )}
      {p.status !== 'already_applied' && <BeforeAfter p={p} lang={lang} />}
      {p.status === 'preview' && p.would_change === false && (
        <div className="text-xs text-[var(--text-secondary)]">
          {pick(lang, 'Значение уже такое, менять нечего.', 'The value is already like this, nothing to change.')}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-1.5 text-xs text-[var(--text-secondary)]">
        <Pill tone={riskTone(p.risk)}>
          {pick(lang, 'риск', 'risk')}: {riskLabel(p.risk, lang)}
        </Pill>
        {p.needs_admin && <Pill>{pick(lang, 'нужны права администратора', 'needs administrator')}</Pill>}
      </div>
      {benefit && <div className="text-xs text-[var(--text-secondary)]">{benefit}</div>}
      {riskNote && <div className="text-xs text-[var(--text-secondary)]">{riskNote}</div>}
      {caveat && <SoftNotice kind="info">{caveat}</SoftNotice>}
      {p.needs_admin && !p.elevated && p.status === 'needs_admin' && <NeedsAdminNote lang={lang} testId={`pc-needs-admin-${p.tweak_id}`} />}
      {onBattery && canApplyPreview(p) && (
        <div className="text-xs text-[var(--text-secondary)]">
          {pick(
            lang,
            'Компьютер сейчас от батареи: перед применением приложение попросит подтвердить.',
            'The computer is on battery: the app will ask you to confirm before applying.',
          )}
        </div>
      )}
    </div>
  );
};

// ------------------------------------------------------------ главный блок

interface Props {
  lang: Lang;
  catalog: Any;
  status: Any;
  journal: Any[];
  reload: () => void;
  onNotify: (m: string) => void;
  /** `/api/syshelp/profile`: паспорт, набор и что здесь не подходит. `null` — ещё читается. */
  profile: Any;
  /** Применённое, что Windows или человек вернули обратно. */
  reverted: Any[];
  reloadProfile: (refresh?: boolean) => void;
  onOpenSection?: (testId: string) => void;
  hideViewOnlyNotice?: boolean;
  hidePassport?: boolean;
}

interface Notice {
  kind: 'info' | 'warn';
  text: string;
}

export const PcCareTweaks: React.FC<Props> = ({
  lang,
  catalog,
  status,
  journal,
  reload,
  onNotify,
  profile,
  reverted,
  reloadProfile,
  onOpenSection,
  hideViewOnlyNotice = false,
  hidePassport = false,
}) => {
  const [previews, setPreviews] = useState<Record<string, Any>>({});
  const [pkgPreview, setPkgPreview] = useState<Any>(null);
  /** Чей предпросмотр на экране: набора под компьютер или пакета. */
  const [pkgIsSet, setPkgIsSet] = useState(false);
  const pkgRef = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<Record<string, boolean>>({});
  const [pkgResult, setPkgResult] = useState<Any>(null);
  const [rbResult, setRbResult] = useState<Any>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [battery, setBattery] = useState<((confirm: boolean) => Promise<void>) | null>(null);
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState('');
  const [riskFilter, setRiskFilter] = useState<'all' | 'low' | 'medium' | 'high' | 'applied'>('all');
  /** Где сервер отказал как «системная настройка Windows»: id твика, 'package' или 'session'. */
  const [protectedAt, setProtectedAt] = useState<Record<string, boolean>>({});
  const protectedNote = (key: string) =>
    protectedAt[key] ? (
      <SoftNotice kind="warn" testId={`pc-protected-${key}`}>
        {tr(lang, 'msg_protected_target')}
      </SoftNotice>
    ) : null;

  const elevated: boolean = catalog?.elevated ?? status?.elevated ?? false;
  const helperUp = !!status?.helper?.running;
  const viewOnly = !!profile?.view_only;
  const unsuitable: Record<string, Any> = profile?.unsuitable || {};
  const revertedIds = new Set((reverted || []).map((r) => r.tweak_id as string));
  // Права появились или сняты: прежние предпросмотры («нужны права») больше не верны.
  useEffect(() => {
    setPreviews({});
    setPkgPreview(null);
  }, [helperUp]);
  const onBattery = status?.power?.source === 'battery';
  const tweaks: Any[] = catalog?.tweaks || [];
  const byId = useMemo(() => {
    const m: Record<string, Any> = {};
    tweaks.forEach((t) => (m[t.id] = t));
    return m;
  }, [tweaks]);
  const titleOf = (id: string) => loc(byId[id], 'title', lang) || dynamicTitle(id, lang) || id;

  const applied = useMemo(
    () => new Set(journal.filter((j) => j.action === 'apply' && !j.rolled_back).map((j) => j.tweak_id as string)),
    [journal],
  );

  const visibleTweaks = useMemo(() => {
    const q = query.trim().toLowerCase();
    return tweaks.filter((t) => {
      if (q) {
        const hay = `${loc(t, 'title', lang)} ${loc(t, 'description', lang)}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      if (riskFilter === 'applied') return applied.has(t.id);
      if (riskFilter !== 'all') return t.risk === riskFilter;
      return true;
    });
  }, [tweaks, query, riskFilter, applied, lang]);

  /** Выполнить действие; на просьбу подтвердить батарею спрашиваем внутри приложения, а не через window.confirm. */
  const guard = async (fn: (confirmBattery: boolean) => Promise<void>, confirmBattery = false, key = 'session') => {
    setBusy(true);
    setNotice(null);
    setProtectedAt({});
    try {
      await fn(confirmBattery);
      setBattery(null);
    } catch (e) {
      if (isPassportRefusal(e)) {
        setNotice({ kind: 'warn', text: e.serverText });
        setBattery(null);
      } else if (isProtectedTarget(e)) {
        setProtectedAt({ [key]: true });
        setBattery(null);
      } else if (!confirmBattery && isBatteryConflict(e)) {
        setBattery(() => (confirm: boolean) => guard(fn, confirm, key));
      } else if (e instanceof ApiError && e.status === 409) {
        setNotice({
          kind: 'info',
          text: pick(
            lang,
            'Это действие сейчас нельзя выполнить автоматически: прежнее состояние неизвестно или оно изменилось. В системе ничего не тронуто.',
            'This cannot be done automatically right now: the previous state is unknown or has changed. Nothing was touched.',
          ),
        });
        setBattery(null);
      } else {
        notifyError(e, 'generic');
        setBattery(null);
      }
    } finally {
      setBusy(false);
    }
  };

  const withConfirm = (body: Any, c: boolean) => (c ? { ...body, confirm_battery: true } : body);

  // ---- предпросмотр одного твика
  const previewOne = async (id: string) => {
    setBusy(true);
    setNotice(null);
    setProtectedAt({});
    try {
      const r = await nodeApi('/api/syshelp/tweaks/apply', 'POST', { id, dry_run: true });
      setPreviews((p) => ({ ...p, [id]: { ...r, tweak_id: r.tweak_id || id } }));
    } catch (e) {
      if (isProtectedTarget(e)) setProtectedAt({ [id]: true });
      else notifyError(e, 'load');
    } finally {
      setBusy(false);
    }
  };
  const closePreview = (id: string) =>
    setPreviews((p) => {
      const n = { ...p };
      delete n[id];
      return n;
    });

  // ---- применить один твик (только после предпросмотра)
  const applyOne = (id: string) =>
    guard(async (c) => {
      const r = await nodeApi('/api/syshelp/tweaks/apply', 'POST', withConfirm({ id }, c));
      if (r.status === 'needs_admin') {
        setNotice({ kind: 'warn', text: loc(r, 'message', lang) });
        return;
      }
      closePreview(id);
      onNotify(
        r.status === 'already_applied'
          ? pick(lang, 'Это уже было применено', 'Already applied')
          : pick(lang, 'Применено. Откатить можно в любой момент', 'Applied. You can roll it back at any time'),
      );
      reload();
    }, false, id);

  // ---- откат одного твика
  const rollbackOne = (id: string) =>
    guard(async (c) => {
      const r = await nodeApi('/api/syshelp/tweaks/rollback', 'POST', withConfirm({ id }, c));
      if (r.status === 'needs_admin' || r.rolled_back === false) {
        setNotice({ kind: 'warn', text: loc(r, 'message', lang) || pick(lang, 'Откат пока недоступен.', 'Rollback is not available yet.') });
        return;
      }
      onNotify(pick(lang, 'Откат выполнен', 'Rolled back'));
      reload();
    }, false, id);

  // ---- пакет и набор
  const previewPackage = async (set = false) => {
    setBusy(true);
    setNotice(null);
    setProtectedAt({});
    try {
      setPkgResult(null);
      setRbResult(null);
      setPicked({});
      const r = await nodeApi('/api/syshelp/tweaks/package/apply', 'POST', set ? { dry_run: true, set: true } : { dry_run: true });
      setPkgIsSet(set);
      setPkgPreview(r);
      if (set) requestAnimationFrame(() => pkgRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }));
    } catch (e) {
      if (isProtectedTarget(e)) setProtectedAt({ package: true });
      else notifyError(e, 'load');
    } finally {
      setBusy(false);
    }
  };
  const applyPackage = () =>
    guard(async (c) => {
      const r = await nodeApi('/api/syshelp/tweaks/package/apply', 'POST', withConfirm(pkgIsSet ? { ids: chosen, set: true } : { ids: chosen }, c));
      setPkgResult(r);
      setRbResult(null);
      setPkgPreview(null);
      if ((r.applied || []).length > 0) onNotify(pick(lang, 'Настройки применены', 'Settings applied'));
      reload();
    }, false, 'package');

  // ---- откат сессии
  const rollbackSession = (sessionId: string) =>
    guard(async (c) => {
      const r = await nodeApi('/api/syshelp/tweaks/session/rollback', 'POST', withConfirm({ session_id: sessionId }, c));
      setRbResult(r);
      if ((r.rolled_back || []).length > 0) onNotify(pick(lang, 'Откат сессии выполнен', 'Session rolled back'));
      reload();
    });

  // ---- история сессий из журнала
  const sessions = useMemo(() => {
    const map = new Map<string, { id: string; at: number; items: Any[]; active: number; rolled: number }>();
    for (const j of journal) {
      if (!j.session_id) continue;
      let s = map.get(j.session_id);
      if (!s) {
        s = { id: j.session_id, at: j.applied_at, items: [], active: 0, rolled: 0 };
        map.set(j.session_id, s);
      }
      if (j.action === 'apply') {
        s.items.push(j);
        s.at = Math.min(s.at, j.applied_at);
        if (j.rolled_back) s.rolled += 1;
        else s.active += 1;
      }
    }
    return [...map.values()].filter((s) => s.items.length > 0).sort((a, b) => b.at - a.at);
  }, [journal]);

  const pkgItems: Any[] = pkgPreview?.items || [];
  const pkgApplicable = pkgItems.filter(canApplyPreview).length;
  // Отмеченное: что пользователь выбрал сам, иначе только изменения с низким риском.
  const chosen: string[] = pkgItems
    .filter((it) => canApplyPreview(it) && (picked[it.tweak_id] ?? it.risk === 'low'))
    .map((it) => it.tweak_id);
  const setAll = (on: boolean) => setPicked(Object.fromEntries(pkgItems.map((it) => [it.tweak_id, on])));

  const renderFailed = (f: Any, action: 'apply' | 'rollback') => (
    <li key={f.tweak_id} className="text-xs text-[var(--text-secondary)]" data-reason={f.reason}>
      <span className="text-[var(--text-primary)]">{loc(f, 'title', lang)}</span>
      {' — '}
      {f.reason === 'needs_admin'
        ? pick(lang, 'пропущено: нужны права администратора', 'skipped: administrator rights needed')
        : f.reason === 'refused'
          ? loc(f, 'message', lang)
          : action === 'apply'
            ? pick(lang, 'не получилось применить, прежнее состояние сохранено', 'could not apply, the previous state is kept')
            : pick(lang, 'не получилось откатить, останется как есть', 'could not roll back, it stays as it is')}
      {techDetailsOn() && f.reason === 'error' && f.message ? ` (${f.message})` : ''}
    </li>
  );

  const pkgHeadline = (s: string) =>
    s === 'applied'
      ? pick(lang, 'Настройки применены', 'Settings applied')
      : s === 'partial'
        ? pick(lang, 'Применено частично', 'Partly applied')
        : s === 'needs_admin'
          ? pick(lang, 'Пока ничего не изменено: нужны права администратора', 'Nothing changed yet: administrator rights are needed')
          : pick(lang, 'Настройки не применились, система осталась как была', 'Nothing was applied, the system is unchanged');

  const rbHeadline = (s: string) =>
    s === 'rolled_back'
      ? pick(lang, 'Сессия откачена: всё вернулось как было', 'Session rolled back: everything is back as it was')
      : s === 'partial'
        ? pick(lang, 'Откат частичный', 'Partial rollback')
        : s === 'needs_admin'
          ? pick(lang, 'Откат пока недоступен: нужны права администратора', 'Rollback is not available yet: administrator rights are needed')
          : pick(lang, 'Откат не удался, всё осталось как было', 'Rollback did not work, everything stays as it was');

  return (
    <div className="space-y-4">
      <PcSets
        lang={lang}
        profile={profile}
        busy={busy}
        onReload={reloadProfile}
        onPreviewSet={() => void previewPackage(true)}
        onOpenSection={onOpenSection}
        hideViewOnlyNotice={hideViewOnlyNotice}
        hidePassport={hidePassport}
      />

      <section className="ms-card p-4 sm:p-5 space-y-3" data-testid="pc-tweaks">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="space-y-1 min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-sm font-semibold text-[var(--text-primary)]">{pick(lang, 'Оптимизация Windows', 'Windows tuning')}</h2>
              <span data-testid="pc-view-only">
                {applied.size === 0 && (pkgResult?.applied || []).length === 0 ? (
                  <Pill tone="ok">{pick(lang, 'сначала предпросмотр', 'preview first')}</Pill>
                ) : (
                  <Pill tone="muted">{pick(lang, 'предпросмотр обязателен', 'preview required')}</Pill>
                )}
              </span>
            </div>
            <p className="text-xs text-[var(--text-secondary)]">
              {pick(
                lang,
                'Порядок: сначала предпросмотр «было → станет», потом применить. Каждое изменение можно откатить.',
                'Order: preview “now → will become” first, then apply. Every change can be rolled back.',
              )}
            </p>
          </div>
          <button
            type="button"
            data-testid="pc-package-preview"
            className="ms-btn-secondary text-xs shrink-0"
            disabled={busy}
            onClick={() => void previewPackage()}
          >
            {pick(lang, 'Меньше рекламы и сбора данных', 'Fewer ads and less data collection')}
          </button>
        </div>

        {busy && (
          <div role="status" data-testid="pc-tweaks-working" className="sticky top-2 z-10 rounded-lg bg-[var(--status-warn-soft)] px-3 py-2 text-xs text-[var(--text-primary)]">
            {pick(lang, 'Выполняю… это может занять до минуты.', 'Working… this may take up to a minute.')}
          </div>
        )}
        {(reverted || []).length > 0 && (
          <SoftNotice kind="warn" testId="pc-reverted">
            <b className="text-[var(--text-primary)]">
              {pick(lang, 'Вернулось как было', 'Turned back')} ({reverted.length}).
            </b>{' '}
            {reverted.map((r) => loc(r, 'title', lang)).join(', ')}.{' '}
            {pick(
              lang,
              'Windows после обновления или кто-то вручную вернул прежнее значение. Применить снова можно через «Предпросмотр»: само ничего не меняется.',
              'Windows (after an update) or someone restored the old value. You can apply it again via Preview: nothing changes by itself.',
            )}
          </SoftNotice>
        )}
        {protectedNote('package')}
        {protectedNote('session')}
        {notice && (
          <SoftNotice kind={notice.kind} testId="pc-notice">
            {notice.text}
          </SoftNotice>
        )}
        {battery && (
          <BatteryConfirm
            lang={lang}
            busy={busy}
            onContinue={() => void battery(true)}
            onCancel={() => setBattery(null)}
          />
        )}

        {pkgPreview && (
          <div ref={pkgRef} data-testid="pc-package-preview-card" data-set={pkgIsSet} className="rounded-xl border border-[var(--accent)]/40 bg-[var(--bg-subtle)]/50 p-3.5 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-xs text-[var(--text-primary)] font-semibold">
                {pkgIsSet
                  ? pick(lang, 'Предпросмотр набора: пока ничего не изменено', 'Set preview: nothing has been changed yet')
                  : pick(lang, 'Предпросмотр пакета: пока ничего не изменено', 'Package preview: nothing has been changed yet')}
              </div>
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => setPkgPreview(null)}>
                {pick(lang, 'Скрыть', 'Hide')}
              </button>
            </div>
            <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-secondary)]">
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => setAll(true)}>
                {pick(lang, 'Выбрать всё', 'Select all')}
              </button>
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => setAll(false)}>
                {pick(lang, 'Ничего', 'None')}
              </button>
              <span>
                {pick(lang, 'Сразу отмечены только изменения с низким риском.', 'Only low-risk changes are ticked to begin with.')}
              </span>
            </div>
            <ul className="space-y-1.5">
              {pkgItems.map((it) => {
                const cav = loc(it, 'caveat', lang);
                const tone = canApplyPreview(it) ? 'ok' : 'muted';
                return (
                  <li key={it.tweak_id} className="rounded-lg bg-[var(--bg-surface)]/70 border border-[var(--border-hairline)] p-2.5 text-xs space-y-1" data-status={it.status}>
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <label className="flex items-center gap-2 cursor-pointer min-w-0 flex-1">
                        <input
                          type="checkbox"
                          data-testid={`pc-package-pick-${it.tweak_id}`}
                          className="accent-[var(--accent)] shrink-0"
                          disabled={!canApplyPreview(it)}
                          checked={chosen.includes(it.tweak_id)}
                          onChange={(e) => setPicked({ ...picked, [it.tweak_id]: e.target.checked })}
                        />
                        <span className="text-[var(--text-primary)] font-medium min-w-0 break-words">{loc(it, 'title', lang)}</span>
                      </label>
                      <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                        <Pill tone={riskTone(it.risk)}>{riskLabel(it.risk, lang)}</Pill>
                        <Pill tone={tone}>
                          {it.already_applied
                            ? pick(lang, 'уже применено', 'already applied')
                            : it.status === 'view_only'
                              ? pick(lang, 'только показ', 'view only')
                              : it.status === 'not_suitable'
                                ? pick(lang, 'не для этого ПК', 'not for this PC')
                                : it.status === 'needs_admin'
                                  ? pick(lang, 'нужны права', 'needs admin')
                                  : it.status === 'unreadable'
                                    ? pick(lang, 'не прочитать', 'unreadable')
                                    : it.would_change
                                      ? pick(lang, 'будет применено', 'will apply')
                                      : pick(lang, 'менять нечего', 'no change')}
                        </Pill>
                      </div>
                    </div>
                    {!it.already_applied && it.status !== 'unreadable' && (
                      <div className="text-[11px] font-mono text-[var(--text-secondary)] break-words pl-6">
                        {it.before ?? (it.before_missing ? pick(lang, 'значения нет', 'no value') : '—')} → {it.after ?? '—'}
                      </div>
                    )}
                    {cav && <div className="text-[11px] text-[var(--text-secondary)] pl-6">{cav}</div>}
                    {it.status === 'not_suitable' && <div className="text-[11px] text-[var(--text-secondary)] pl-6">{loc(it, 'message', lang)}</div>}
                  </li>
                );
              })}
            </ul>
            {pkgPreview.needs_admin && <NeedsAdminNote lang={lang} testId="pc-package-needs-admin" />}
            {pkgPreview.needs_admin && pkgApplicable > 0 && (
              <div className="text-xs text-[var(--text-secondary)]">
                {pick(
                  lang,
                  `Пакет применит только то, что доступно сейчас (${pkgApplicable}). Остальное будет пропущено без ошибок.`,
                  `The package will apply only what is available now (${pkgApplicable}). The rest is skipped without errors.`,
                )}
              </div>
            )}
            {onBattery && pkgApplicable > 0 && (
              <div className="text-xs text-[var(--text-secondary)]">
                {pick(
                  lang,
                  'Компьютер сейчас от батареи: перед применением приложение попросит подтвердить.',
                  'The computer is on battery: the app will ask you to confirm before applying.',
                )}
              </div>
            )}
            <div className="flex flex-wrap gap-2 items-center">
              <button
                type="button"
                data-testid="pc-package-apply"
                className="ms-btn-primary text-xs"
                disabled={busy || chosen.length === 0}
                onClick={applyPackage}
              >
                {pick(lang, `Применить выбранное (${chosen.length})`, `Apply selected (${chosen.length})`)}
              </button>
              {pkgApplicable === 0 && (
                <span className="text-xs text-[var(--text-secondary)]">
                  {pick(lang, 'Сейчас применять нечего', 'Nothing to apply right now')}
                </span>
              )}
            </div>
          </div>
        )}

        {pkgResult && (
          <div data-testid="pc-package-result" data-status={pkgResult.status} className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-2">
            <div className="text-xs text-[var(--text-primary)] font-medium">{pkgHeadline(pkgResult.status)}</div>
            {(pkgResult.applied || []).length > 0 && (
              <div className="space-y-1" data-testid="pc-package-applied">
                <div className="text-[11px] text-[var(--text-muted)]">{pick(lang, 'Применено', 'Applied')}</div>
                <ul className="space-y-0.5">
                  {pkgResult.applied.map((a: Any) => (
                    <li key={a.tweak_id} className="text-xs text-[var(--text-secondary)] break-words">
                      <span className="text-[var(--text-primary)]">{loc(a, 'title', lang)}</span>
                      {a.status === 'already_applied' ? ` — ${pick(lang, 'уже было', 'already was')}` : ` — ${a.before ?? pick(lang, 'значения не было', 'no value')} → ${a.after ?? '—'}`}
                    </li>
                  ))}
                </ul>
              </div>
            )}
            {(pkgResult.failed || []).some((f: Any) => f.reason === 'needs_admin') && (
              <div className="space-y-1" data-testid="pc-package-skipped">
                <div className="text-[11px] text-[var(--text-muted)]">
                  {pick(lang, 'Пропущено: нужны права администратора', 'Skipped: administrator rights needed')}
                </div>
                <ul className="space-y-0.5">
                  {pkgResult.failed.filter((f: Any) => f.reason === 'needs_admin').map((f: Any) => renderFailed(f, 'apply'))}
                </ul>
              </div>
            )}
            {(pkgResult.skipped || []).length > 0 && (
              <ul className="space-y-0.5" data-testid="pc-package-unsuitable">
                {pkgResult.skipped.map((f: Any) => (
                  <li key={f.tweak_id} className="text-xs text-[var(--text-secondary)] break-words">
                    <span className="text-[var(--text-primary)]">{loc(f, 'title', lang)}</span>
                    {' — '}
                    {loc(f, 'message', lang)}
                  </li>
                ))}
              </ul>
            )}
            {(pkgResult.failed || []).some((f: Any) => f.reason !== 'needs_admin') && (
              <div className="space-y-1" data-testid="pc-package-failed">
                <div className="text-[11px] text-[var(--text-muted)]">{pick(lang, 'Не применилось', 'Not applied')}</div>
                <ul className="space-y-0.5">
                  {pkgResult.failed.filter((f: Any) => f.reason !== 'needs_admin').map((f: Any) => renderFailed(f, 'apply'))}
                </ul>
              </div>
            )}
            {pkgResult.needs_admin && <NeedsAdminNote lang={lang} />}
            {pkgResult.warning && (
              <div className="text-xs text-[var(--text-secondary)]">
                {pick(lang, 'Компьютер работал от батареи.', 'The computer was running on battery.')}
              </div>
            )}
            {pkgResult.can_rollback && !rbResult && (
              <button
                type="button"
                data-testid="pc-session-rollback"
                className="ms-btn-secondary text-xs"
                disabled={busy}
                onClick={() => rollbackSession(pkgResult.session_id)}
              >
                {pick(lang, 'Откатить всю сессию', 'Roll back the whole session')}
              </button>
            )}
          </div>
        )}

        {rbResult && (
          <div data-testid="pc-rollback-result" data-status={rbResult.status} className="rounded-lg bg-[var(--bg-subtle)] p-3 space-y-2">
            <div className="text-xs text-[var(--text-primary)] font-medium">{rbHeadline(rbResult.status)}</div>
            {(rbResult.rolled_back || []).length > 0 && (
              <ul className="space-y-0.5">
                {rbResult.rolled_back.map((r: Any) => (
                  <li key={r.tweak_id} className="text-xs text-[var(--text-secondary)]">
                    {loc(r, 'title', lang)} — {pick(lang, 'возвращено', 'restored')}
                  </li>
                ))}
              </ul>
            )}
            {(rbResult.failed || []).length > 0 && (
              <ul className="space-y-0.5">{rbResult.failed.map((f: Any) => renderFailed(f, 'rollback'))}</ul>
            )}
            {rbResult.needs_admin && <NeedsAdminNote lang={lang} />}
          </div>
        )}

        {/* Фильтр по риску и поиск по списку твиков */}
        {tweaks.length > 4 && (
          <div className="flex flex-col sm:flex-row sm:items-center gap-2 pt-1">
            <div className="relative flex-1 min-w-0">
              <Icon name="search" className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={pick(lang, 'Поиск настройки…', 'Search setting…')}
                className="ms-input w-full pl-8 text-xs"
              />
            </div>
            <div className="flex flex-wrap gap-1">
              {(
                [
                  ['all', 'Все', 'All'],
                  ['low', 'Низкий риск', 'Low risk'],
                  ['medium', 'Средний', 'Medium'],
                  ['high', 'Высокий', 'High'],
                  ['applied', 'Применено', 'Applied'],
                ] as const
              ).map(([id, ru, en]) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={riskFilter === id}
                  onClick={() => setRiskFilter(id)}
                  className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors border ${
                    riskFilter === id
                      ? 'bg-[var(--accent)] text-[var(--accent-ink)] border-[var(--accent)]'
                      : 'bg-[var(--bg-hover)] text-[var(--text-secondary)] border-[var(--border-hairline)] hover:text-[var(--text-primary)]'
                  }`}
                >
                  {pick(lang, ru, en)}
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Компактные строки твиков: риск и кнопки видны сразу, описание свёрнуто под «Подробнее» */}
        <ul className="space-y-1.5">
          {visibleTweaks.map((t) => {
            const pv = previews[t.id];
            const isApplied = applied.has(t.id);
            const turnedBack = isApplied && revertedIds.has(t.id);
            const unfit = !isApplied ? unsuitable[t.id] : null;
            const adminLocked = t.needs_admin && !elevated && !(helperUp && t.helper_allowed);
            return (
              <li
                key={t.id}
                data-testid={`pc-tweak-${t.id}`}
                className={`rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/45 p-3 text-xs space-y-2 ${unfit ? 'opacity-65' : ''}`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0 flex-1 flex flex-wrap items-center gap-2">
                    <span className="text-[var(--text-primary)] font-medium break-words">{loc(t, 'title', lang)}</span>
                    <Pill tone={riskTone(t.risk)}>
                      {pick(lang, 'риск', 'risk')}: {riskLabel(t.risk, lang)}
                    </Pill>
                    {adminLocked && !isApplied && !unfit && !viewOnly && (
                      <Pill testId={`pc-admin-tag-${t.id}`}>{pick(lang, 'нужны права', 'needs admin')}</Pill>
                    )}
                    {isApplied && (turnedBack
                      ? <Pill tone="warn">{pick(lang, 'вернулось как было', 'turned back')}</Pill>
                      : <Pill tone="ok">{pick(lang, 'применено', 'applied')}</Pill>
                    )}
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    {isApplied && (
                      <button
                        type="button"
                        data-testid={`pc-rollback-${t.id}`}
                        className="ms-btn-secondary text-xs"
                        disabled={busy}
                        onClick={() => rollbackOne(t.id)}
                      >
                        {pick(lang, 'Откатить', 'Roll back')}
                      </button>
                    )}
                    {(!isApplied || turnedBack) && !unfit && (
                      <>
                        <button
                          type="button"
                          data-testid={`pc-preview-btn-${t.id}`}
                          className="ms-btn-secondary text-xs"
                          disabled={busy}
                          onClick={() => previewOne(t.id)}
                        >
                          {pick(lang, 'Предпросмотр', 'Preview')}
                        </button>
                        {!viewOnly && (
                          <button
                            type="button"
                            data-testid={`pc-apply-${t.id}`}
                            className="ms-btn-primary text-xs"
                            disabled={busy || !canApplyPreview(pv)}
                            title={pv ? undefined : pick(lang, 'Сначала посмотрите предпросмотр', 'Look at the preview first')}
                            onClick={() => applyOne(t.id)}
                          >
                            {pick(lang, 'Применить', 'Apply')}
                          </button>
                        )}
                      </>
                    )}
                  </div>
                </div>

                <details className="ms-details">
                  <summary className="inline-flex items-center gap-1 text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)]">
                    <Icon name="chevron-right" className="w-3 h-3 transition-transform ms-details-chevron" />
                    <span>{pick(lang, 'Подробнее о настройке', 'Setting details')}</span>
                  </summary>
                  <div className="pt-1.5 space-y-1 text-[var(--text-secondary)]">
                    <div>{loc(t, 'description', lang)}</div>
                    {unfit && (
                      <div className="text-[var(--text-primary)]" data-testid={`pc-unfit-${t.id}`}>
                        {loc(unfit, 'reason', lang)}
                      </div>
                    )}
                  </div>
                </details>

                {unfit && (
                  <div className="text-[11px] text-[var(--text-primary)]" data-testid={`pc-unfit-note-${t.id}`}>
                    {loc(unfit, 'reason', lang)}
                  </div>
                )}
                {protectedNote(t.id)}
                {pv && (!isApplied || turnedBack) && (
                  <PreviewDetails p={pv} tweak={t} lang={lang} onBattery={onBattery} onClose={() => closePreview(t.id)} />
                )}
              </li>
            );
          })}
        </ul>
      </section>

      {sessions.length > 0 && (
        <details className="ms-details ms-card overflow-hidden" data-testid="pc-history">
          <summary className="flex items-center justify-between gap-2 px-4 sm:px-5 py-3.5 text-sm font-semibold text-[var(--text-primary)] hover:bg-[var(--bg-hover)]">
            <span className="flex items-center gap-2">
              <Icon name="chevron-right" className="w-4 h-4 text-[var(--text-muted)] transition-transform ms-details-chevron" />
              <span>{pick(lang, 'Журнал изменений', 'Change history')}</span>
            </span>
            <span className="text-xs font-normal text-[var(--text-muted)] tabular-nums">{sessions.length}</span>
          </summary>
          <div className="px-4 sm:px-5 pb-4 pt-2 border-t border-[var(--border-hairline)] space-y-3">
            <p className="text-xs text-[var(--text-secondary)]">
              {pick(lang, 'Изменения сгруппированы по сессиям. Сессию можно откатить целиком.', 'Changes are grouped by session. A session can be rolled back as a whole.')}
            </p>
            <ul className="space-y-2">
              {sessions.slice(0, 8).map((s) => (
                <li key={s.id} data-testid={`pc-history-session-${s.id}`} className="rounded-lg bg-[var(--bg-subtle)]/50 p-3 text-xs space-y-1">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="text-[var(--text-primary)] font-medium tabular-nums">
                      {fmtDate(s.at, lang)} · {pick(lang, 'изменений', 'changes')}: {s.items.length}
                      {s.rolled > 0 && ` · ${pick(lang, 'откачено', 'rolled back')}: ${s.rolled}`}
                    </div>
                    {s.active > 0 ? (
                      <button
                        type="button"
                        data-testid={`pc-history-rollback-${s.id}`}
                        className="ms-btn-secondary text-xs"
                        disabled={busy}
                        onClick={() => rollbackSession(s.id)}
                      >
                        {pick(lang, 'Откатить сессию', 'Roll back session')}
                      </button>
                    ) : (
                      <Pill>{pick(lang, 'всё откачено', 'all rolled back')}</Pill>
                    )}
                  </div>
                  <div className="text-[var(--text-secondary)] break-words">
                    {s.items.map((j) => titleOf(j.tweak_id)).join(', ')}
                  </div>
                </li>
              ))}
            </ul>
          </div>
        </details>
      )}
    </div>
  );
};
