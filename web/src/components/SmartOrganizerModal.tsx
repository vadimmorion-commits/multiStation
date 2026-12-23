import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';
import { tr } from '../i18n';
import { errorText, techDetailsOn } from '../lib/humanError';
import { useModal } from '../lib/useModal';
import {
  ApiError,
  organizerApi,
  Lang,
  OrgProfile,
  OrgSummary,
  OrgBatch,
  OrgOpsPage,
  OrgOpFilter,
  OrgRollbackResult,
  OrgJournalBatch,
  OrgQuarantineItem,
  isRunAccepted,
} from '../api';

interface SmartOrganizerModalProps {
  open: boolean;
  initialDomain: 'media' | 'documents';
  lang: Lang;
  onClose: () => void;
}

type Step = 1 | 2 | 3 | 4;
type Tab = 'wizard' | 'history';
type Domain = 'media' | 'documents';

/** Ход применения или отката: данные из ответа узла или из опроса `GET /api/organizer/batches/{id}`. */
interface RunView {
  batch_id: string;
  state: string;
  total: number;
  done: number;
  skipped: number;
  failed: number;
  pending: number;
  busy: number;
  bytes_done: number;
  bytes_total: number;
  error: string;
  /** Для пакета сейчас выполняется задача узла. */
  running: boolean;
  job: 'apply' | 'rollback' | null;
  pause_requested: boolean;
  current_path: string;
  rolled_back: number;
  rollback_skipped: number;
}

/** За каким пакетом и какой работой следим опросом. */
interface Watch {
  id: string;
  job: 'apply' | 'rollback';
  fromHistory: boolean;
}

const ROLLBACK_STATES = ['applied', 'failed', 'paused', 'rollback_partial', 'rollback_interrupted'];
const RUNNING_STATES = ['applying'];
const FINAL_STATES = ['applied', 'rolled_back', 'rollback_partial', 'cancelled'];
const POLL_MS = 1500;

function canRollback(state: string): boolean {
  return ROLLBACK_STATES.includes(state);
}

function fmtBytes(n: number, lang: Lang): string {
  const units = lang === 'ru' ? ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = Number(n) || 0;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${Math.round(v)} ${units[i]}` : `${v.toFixed(1)} ${units[i]}`;
}

function fmtTime(value: number | string | null | undefined, lang: Lang): string {
  if (value === null || value === undefined || value === '') return '—';
  let d: Date;
  if (typeof value === 'number') d = new Date(value * 1000);
  else if (/^\d+$/.test(value)) d = new Date(Number(value) * 1000);
  else d = new Date(value);
  if (Number.isNaN(d.getTime())) return String(value);
  return d.toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-US', { dateStyle: 'short', timeStyle: 'short' });
}

function filesWord(n: number, lang: Lang): string {
  if (lang === 'en') return n === 1 ? 'file' : 'files';
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return 'файл';
  if (m10 >= 2 && m10 <= 4 && (m100 < 10 || m100 >= 20)) return 'файла';
  return 'файлов';
}

/** Подпись по префиксу ключа; незнакомое значение не показывается «сырым». */
function label(lang: Lang, prefix: string, value: string | null | undefined): string {
  const v = String(value ?? '');
  const key = `${prefix}${v}`;
  const t = tr(lang, key);
  return v && t !== key ? t : tr(lang, 'orgUnknownValue');
}

/** Код сбоя пакета или операции -> спокойная фраза; сам код только при включённых технических подробностях. */
function opErrorText(raw: string, lang: Lang): string {
  const code = (raw || '').trim();
  if (!code) return '';
  const key = `orgErr_${code}`;
  const known = tr(lang, key);
  if (known !== key) return known;
  const base = tr(lang, 'orgErrGeneric');
  return techDetailsOn() ? `${base} (${code})` : base;
}

function stateBadge(state: string, lang: Lang): { label: string; color: string; bg: string } {
  const text = label(lang, 'orgState_', state);
  if (state === 'applied') return { label: text, color: 'var(--status-ok)', bg: 'var(--status-ok-soft)' };
  if (state === 'failed' || state === 'rollback_partial')
    return { label: text, color: 'var(--status-danger)', bg: 'var(--status-danger-soft)' };
  if (['paused', 'applying', 'planned', 'confirmed', 'rolling_back', 'rollback_interrupted'].includes(state))
    return { label: text, color: 'var(--status-warn)', bg: 'var(--status-warn-soft)' };
  return { label: text, color: 'var(--text-secondary)', bg: 'var(--bg-subtle)' };
}

function kindStyle(kind: string): React.CSSProperties {
  if (kind === 'move') return { color: 'var(--status-ok)', background: 'var(--status-ok-soft)' };
  if (kind === 'copy') return { color: 'var(--accent)', background: 'var(--accent-soft)' };
  if (kind === 'quarantine') return { color: 'var(--status-warn)', background: 'var(--status-warn-soft)' };
  return { color: 'var(--text-muted)', background: 'var(--bg-elevated)' };
}

function pickDefaultProfile(list: OrgProfile[], domain: Domain): OrgProfile | null {
  if (list.length === 0) return null;
  const id = (p: OrgProfile) => p.profile_id || '';
  if (domain === 'documents') {
    return (
      list.find((p) => id(p) === 'builtin-documents-by-type') ||
      list.find((p) => id(p).includes('document')) ||
      list[0]
    );
  }
  return (
    list.find((p) => id(p) === 'builtin-photo-year-month') ||
    list.find((p) => id(p).includes('photo')) ||
    list.find((p) => id(p).includes('video')) ||
    list[0]
  );
}

function isNetworkFailure(e: unknown): boolean {
  if (e instanceof ApiError) return e.status === 0;
  const name = String((e as { name?: string } | null)?.name || '');
  return name === 'AbortError' || name === 'TimeoutError';
}

/** 409 «уже идёт построение, применение или откат»: не ошибка, нужно просто подождать. */
function isOtherOpBusy(e: unknown): boolean {
  return (
    e instanceof ApiError &&
    e.status === 409 &&
    (e.code === 'organizer_busy' ||
      /уже (идёт|идет|строится|выполняется)|Идёт упорядочивание|Дождитесь|Откат уже/i.test(e.serverText || ''))
  );
}

/** 409 «этот пакет уже применён, выполняется или откатывается»: состояние подтянет опрос. */
function isBatchInWork(e: unknown): boolean {
  return (
    e instanceof ApiError &&
    e.status === 409 &&
    (e.code === 'batch_in_work' ||
      /Пакет (уже|ещё) (выполняется|применён|применяется|откатывается|откачен)|Откат уже идёт|Пакет уже откачен|уже подтверждён/i.test(
        e.serverText || '',
      ))
  );
}

/** Спокойная фраза для 409 ядра (по `code`, если он есть, иначе по тексту) или null, если это не «занято». */
function conflictSoftKey(e: unknown, quarantineOp = false): string | null {
  if (isBatchInWork(e)) return 'orgBatchInWork';
  if (isOtherOpBusy(e)) return quarantineOp ? 'orgQuarantineBusy' : 'orgOtherOpBusy';
  return null;
}

function emptyView(id: string, state: string, bytesTotal: number): RunView {
  return {
    batch_id: id,
    state,
    total: 0,
    done: 0,
    skipped: 0,
    failed: 0,
    pending: 0,
    busy: 0,
    bytes_done: 0,
    bytes_total: bytesTotal,
    error: '',
    running: false,
    job: null,
    pause_requested: false,
    current_path: '',
    rolled_back: 0,
    rollback_skipped: 0,
  };
}

/** Живой прогресс пакета: счётчики берутся из `progress` (журнал операций), а не считаются по списку операций. */
function fromBatch(b: OrgBatch): RunView {
  const p = b.progress;
  return {
    batch_id: b.batch_id,
    state: b.state,
    total: p?.total || b.ops_total || 0,
    done: p?.done ?? b.ops_done ?? 0,
    skipped: p?.skipped ?? 0,
    failed: p?.failed ?? 0,
    pending: (p?.pending ?? 0) + (p?.in_progress ?? 0),
    busy: p?.busy ?? 0,
    bytes_done: p?.bytes_done ?? b.bytes_done ?? 0,
    bytes_total: b.bytes_total || b.summary?.bytes || 0,
    error: b.error || '',
    running: !!b.running,
    job: b.job ?? null,
    pause_requested: !!b.pause_requested,
    current_path: b.current_path || '',
    rolled_back: p?.rolled_back ?? 0,
    rollback_skipped: p?.rollback_skipped ?? 0,
  };
}

/** Короткая подпись файла: последние две части пути, без домашней папки и дисков. */
function shortPath(raw: string): string {
  const parts = (raw || '').split(/[\\/]+/).filter(Boolean);
  if (parts.length === 0) return '';
  const tail = parts.slice(-2).join('/');
  const cut = tail.length > 60 ? `…${tail.slice(-59)}` : tail;
  return parts.length > 2 ? `…/${cut}` : cut;
}

function fillTpl(text: string, vars: Record<string, string | number>): string {
  return Object.keys(vars).reduce((acc, k) => acc.split(`{${k}}`).join(String(vars[k])), text);
}

/** 409 «План изменился»: число операций в пакете не совпало с подтверждённым в предпросмотре. */
function isPlanChanged(e: unknown): boolean {
  return e instanceof ApiError && e.status === 409 && /Число операций изменилось/i.test(e.serverText || '');
}

/** Подпись под состоянием пакета: прерывания объясняются отдельно, остальное — по коду причины. */
function stateHint(state: string, error: string, lang: Lang): string {
  if (state === 'rollback_interrupted') return tr(lang, 'orgHintRollbackInterrupted');
  if (state === 'paused' && (error || '').trim() === 'interrupted') return tr(lang, 'orgHintInterrupted');
  return opErrorText(error, lang);
}

const TOUCH = 'min-h-11 sm:min-h-0';

/** Внешняя оболочка: тело мастера монтируется только в открытом состоянии, чтобы фокус, Esc и ловушка Tab работали. */
export const SmartOrganizerModal: React.FC<SmartOrganizerModalProps> = ({ open, initialDomain, lang, onClose }) => {
  if (!open) return null;
  return <SmartOrganizerDialog key={initialDomain} initialDomain={initialDomain} lang={lang} onClose={onClose} />;
};

interface DialogProps {
  initialDomain: Domain;
  lang: Lang;
  onClose: () => void;
}

const SmartOrganizerDialog: React.FC<DialogProps> = ({ initialDomain, lang, onClose }) => {
  const [tab, setTab] = useState<Tab>('wizard');
  const [step, setStep] = useState<Step>(1);

  const [profiles, setProfiles] = useState<OrgProfile[]>([]);
  const [profilesLoading, setProfilesLoading] = useState(true);
  const [draft, setDraft] = useState<OrgProfile | null>(null);
  const [sourcesText, setSourcesText] = useState('');
  const [destRoot, setDestRoot] = useState('');
  const [mode, setMode] = useState('copy');
  const [conflict, setConflict] = useState('rename');
  const [dup, setDup] = useState('skip');
  const [template, setTemplate] = useState('');

  const [busy, setBusy] = useState(false);
  const [busyLabel, setBusyLabel] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [soft, setSoft] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirmClose, setConfirmClose] = useState(false);
  const [confirmCancel, setConfirmCancel] = useState(false);

  const [preview, setPreview] = useState<{ batch_id: string; summary: OrgSummary; mode: string } | null>(null);
  const [opsPage, setOpsPage] = useState<OrgOpsPage | null>(null);
  const [opsLoading, setOpsLoading] = useState(false);
  const [filter, setFilter] = useState<OrgOpFilter>('all');
  const [page, setPage] = useState(1);
  const [runView, setRunView] = useState<RunView | null>(null);
  const [applyReq, setApplyReq] = useState(false);
  const [pausing, setPausing] = useState(false);
  const [linkLost, setLinkLost] = useState(false);
  const [rollbackResult, setRollbackResult] = useState<OrgRollbackResult | null>(null);
  const [watch, setWatch] = useState<Watch | null>(null);
  // Ход отката, запущенного из «Истории»: отдельно от хода пакета в мастере.
  const [histView, setHistView] = useState<RunView | null>(null);

  const [journal, setJournal] = useState<OrgJournalBatch[]>([]);
  const [quarantine, setQuarantine] = useState<OrgQuarantineItem[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [histBusy, setHistBusy] = useState<string | null>(null);
  const [qBusy, setQBusy] = useState<number | 'purge' | null>(null);

  // Счётчики запросов: поздний ответ устаревшего запроса не должен менять состояние.
  const aliveRef = useRef(true);
  const previewSeq = useRef(0);
  const opsSeq = useRef(0);
  const histSeq = useRef(0);
  const actionSeq = useRef(0);
  const applySeq = useRef(0);
  const planRef = useRef<string | null>(null);
  const previewingRef = useRef(false);
  const cancelAfterPause = useRef(false);
  const backdropDown = useRef(false);
  const watchDoneRef = useRef<(v: RunView, w: Watch) => void>(() => undefined);

  const batchId = preview?.batch_id || null;
  // Ход пакета мастера; ход отката из «Истории» (runView другого пакета) сюда не попадает.
  const wizView = runView && runView.batch_id === batchId ? runView : null;
  const st = wizView?.state || '';
  const running = applyReq || RUNNING_STATES.includes(st) || (!!wizView?.running && wizView.job === 'apply');
  const rolling =
    st === 'rolling_back' || (!!wizView?.running && wizView.job === 'rollback') || (busy && busyLabel === 'rollback');
  const actionBusy = busy || running || rolling || histBusy !== null || qBusy !== null;

  const selectProfile = (p: OrgProfile) => {
    setDraft(p);
    setSourcesText((p.sources || []).join('\n'));
    setDestRoot(p.dest_root || '');
    setMode(p.mode || 'copy');
    setConflict(p.conflict_policy || 'rename');
    setDup(p.duplicate_policy || 'skip');
    setTemplate(p.template || '');
  };

  // Несохранённые правки правил на шаге 2 (отличаются от сохранённого профиля).
  const dirty =
    !!draft &&
    tab === 'wizard' &&
    step === 2 &&
    (sourcesText.trim() !== (draft.sources || []).join('\n').trim() ||
      destRoot.trim() !== (draft.dest_root || '').trim() ||
      mode !== (draft.mode || 'copy') ||
      conflict !== (draft.conflict_policy || 'rename') ||
      dup !== (draft.duplicate_policy || 'skip') ||
      template !== (draft.template || ''));

  const fail = (e: unknown, quarantineOp = false) => {
    const key = conflictSoftKey(e, quarantineOp);
    if (key) {
      setSoft(tr(lang, key));
      return;
    }
    setError(errorText(e));
  };

  const clearMessages = () => {
    setError(null);
    setSoft(null);
    setNotice(null);
  };

  // Загрузка профилей при открытии и тихая уборка при закрытии (незавершённый план, построение).
  useEffect(() => {
    aliveRef.current = true;
    organizerApi
      .profiles()
      .then((res) => {
        if (!aliveRef.current) return;
        const list = res.profiles || [];
        setProfiles(list);
        const picked = pickDefaultProfile(list, initialDomain);
        if (picked) selectProfile(picked);
      })
      .catch((e) => {
        if (aliveRef.current) setError(errorText(e));
      })
      .finally(() => {
        if (aliveRef.current) setProfilesLoading(false);
      });
    return () => {
      aliveRef.current = false;
      if (previewingRef.current) void organizerApi.previewCancel().catch(() => undefined);
      if (planRef.current) void organizerApi.discard(planRef.current).catch(() => undefined);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const loadHistory = useCallback(async () => {
    const seq = ++histSeq.current;
    setHistoryLoading(true);
    try {
      const [j, q] = await Promise.all([organizerApi.journal(50), organizerApi.quarantine()]);
      if (!aliveRef.current || seq !== histSeq.current) return;
      setJournal(j.batches || []);
      setQuarantine(q.items || []);
    } catch (e) {
      if (!aliveRef.current || seq !== histSeq.current) return;
      const key = conflictSoftKey(e);
      if (key) setSoft(tr(lang, key));
      else setError(errorText(e));
    } finally {
      if (aliveRef.current && seq === histSeq.current) setHistoryLoading(false);
    }
  }, [lang]);

  const loadOps = async (id: string, p: number, f: OrgOpFilter) => {
    const seq = ++opsSeq.current;
    setOpsLoading(true);
    try {
      const res = await organizerApi.ops(id, p, f);
      if (!aliveRef.current || seq !== opsSeq.current) return;
      setOpsPage(res);
    } catch (e) {
      if (!aliveRef.current || seq !== opsSeq.current) return;
      fail(e);
    } finally {
      if (aliveRef.current && seq === opsSeq.current) setOpsLoading(false);
    }
  };

  const buildPreview = async () => {
    clearMessages();
    if (!draft || !draft.profile_id) {
      setError(tr(lang, 'orgNoProfiles'));
      return;
    }
    const sources = sourcesText
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean);
    const dest = destRoot.trim();
    if (sources.length === 0 || !dest) {
      setError(tr(lang, 'orgNeedSourcesDest'));
      return;
    }
    const seq = ++previewSeq.current;
    setBusy(true);
    setBusyLabel('preview');
    previewingRef.current = true;
    // Прежний неподтверждённый план заменяется новым: старый убираем, чтобы не копились «планы-сироты».
    const old = planRef.current;
    if (old) {
      planRef.current = null;
      void organizerApi.discard(old).catch(() => undefined);
    }
    try {
      const saved = await organizerApi.updateProfile({
        ...draft,
        sources,
        dest_root: dest,
        mode,
        conflict_policy: conflict,
        duplicate_policy: dup,
        template,
      });
      if (!aliveRef.current || seq !== previewSeq.current) return;
      setDraft(saved);
      const pv = await organizerApi.preview(saved.profile_id || draft.profile_id);
      if (!aliveRef.current || seq !== previewSeq.current) {
        // Мастер закрыт, пока план строился: созданный план убираем тихо.
        void organizerApi.discard(pv.batch_id).catch(() => undefined);
        return;
      }
      planRef.current = pv.batch_id;
      setPreview({ batch_id: pv.batch_id, summary: pv.summary, mode });
      setRunView(null);
      setRollbackResult(null);
      setFilter('all');
      setPage(1);
      setOpsPage(null);
      setStep(3);
      await loadOps(pv.batch_id, 1, 'all');
    } catch (e) {
      if (!aliveRef.current || seq !== previewSeq.current) return;
      fail(e);
    } finally {
      if (aliveRef.current && seq === previewSeq.current) {
        previewingRef.current = false;
        setBusy(false);
        setBusyLabel(null);
      }
    }
  };

  const discardPlan = async () => {
    if (!preview) {
      setStep(2);
      return;
    }
    const seq = ++actionSeq.current;
    setBusy(true);
    clearMessages();
    try {
      await organizerApi.discard(preview.batch_id);
      if (!aliveRef.current || seq !== actionSeq.current) return;
      planRef.current = null;
      setPreview(null);
      setOpsPage(null);
      setStep(2);
    } catch (e) {
      if (!aliveRef.current || seq !== actionSeq.current) return;
      fail(e);
    } finally {
      if (aliveRef.current && seq === actionSeq.current) setBusy(false);
    }
  };

  // Ответ 200 (узел выполнил всё в одном запросе): итоговые счётчики сразу.
  const applyRun = (res: {
    batch_id: string;
    state: string;
    total: number;
    done: number;
    skipped: number;
    busy: number;
    failed: number;
    pending: number;
    bytes_done: number;
    error: string;
  }) => {
    setRunView((prev) => ({
      ...emptyView(res.batch_id, res.state, prev?.bytes_total || preview?.summary.bytes || 0),
      ...res,
      bytes_total: prev?.bytes_total || preview?.summary.bytes || 0,
    }));
  };

  // «План изменился»: подтягиваем свежую сводку и список операций, пакет остаётся неподтверждённым.
  const refreshPreview = async (id: string) => {
    try {
      const b = await organizerApi.batch(id);
      if (!aliveRef.current) return;
      setPreview((prev) => (prev && prev.batch_id === id ? { ...prev, summary: b.summary || prev.summary } : prev));
      setFilter('all');
      setPage(1);
      await loadOps(id, 1, 'all');
    } catch {
      // сводка останется прежней: владелец может обновить предпросмотр вручную
    }
  };

  // Применение идёт на узле в фоне (202): ход виден по опросу, обрыв связи не считается сбоем.
  const doApply = () => {
    if (!preview) return;
    const id = preview.batch_id;
    const gen = ++applySeq.current;
    const resuming = st === 'paused' || st === 'failed';
    planRef.current = null;
    clearMessages();
    setApplyReq(true);
    setPausing(false);
    setConfirmCancel(false);
    setLinkLost(false);
    const opts = { confirm_ops: preview.summary.total, background: true };
    (resuming ? organizerApi.resume(id, opts) : organizerApi.apply(id, opts))
      .then((res) => {
        if (!aliveRef.current || gen !== applySeq.current) return;
        if (isRunAccepted(res)) {
          setRunView((prev) => ({
            ...(prev && prev.batch_id === id ? prev : emptyView(id, 'applying', preview.summary.bytes || 0)),
            state: 'applying',
            running: true,
            job: 'apply',
            pause_requested: false,
            error: '',
          }));
          setWatch({ id, job: 'apply', fromHistory: false });
        } else {
          applyRun(res);
        }
      })
      .catch((e) => {
        if (!aliveRef.current || gen !== applySeq.current) return;
        if (isNetworkFailure(e)) {
          // Узел мог продолжать работу: просто следим за ходом по опросу.
          setLinkLost(true);
          setWatch({ id, job: 'apply', fromHistory: false });
          return;
        }
        if (isPlanChanged(e)) {
          planRef.current = id;
          setSoft(tr(lang, 'orgPlanChanged'));
          if (!wizView) setStep(3);
          void refreshPreview(id);
          return;
        }
        const busyKey = conflictSoftKey(e);
        if (busyKey) setSoft(tr(lang, busyKey));
        else if (!(e instanceof ApiError && e.status === 409)) {
          setError(errorText(e));
          return;
        }
        // 409 «пакет уже применён или выполняется»: актуальное состояние подтянет опрос.
        setWatch({ id, job: 'apply', fromHistory: false });
      })
      .finally(() => {
        if (aliveRef.current && gen === applySeq.current) setApplyReq(false);
      });
  };

  const startApply = () => {
    setRunView(null);
    setRollbackResult(null);
    setStep(4);
    doApply();
  };

  const doPause = async () => {
    if (!preview) return;
    setPausing(true);
    try {
      const res = await organizerApi.pause(preview.batch_id);
      if (!aliveRef.current) return;
      if (!res.paused) setPausing(false);
    } catch (e) {
      if (!aliveRef.current) return;
      setPausing(false);
      if (!isNetworkFailure(e)) fail(e);
    }
  };

  const doRollback = async (id: string, fromHistory: boolean) => {
    clearMessages();
    const seq = ++actionSeq.current;
    let watching = false;
    if (fromHistory) setHistBusy(id);
    else {
      setBusy(true);
      setBusyLabel('rollback');
    }
    try {
      const res = await organizerApi.rollback(id, { background: true });
      if (!aliveRef.current || seq !== actionSeq.current) return;
      if (isRunAccepted(res)) {
        // Откат идёт на узле: ход и итог берём из GET пакета.
        watching = true;
        setRollbackResult(null);
        setLinkLost(false);
        const rolling0 = (prev: RunView | null): RunView => ({
          ...(prev && prev.batch_id === id ? prev : emptyView(id, 'rolling_back', 0)),
          state: 'rolling_back',
          running: true,
          job: 'rollback',
          pause_requested: false,
          error: '',
        });
        if (fromHistory) setHistView(rolling0);
        else setRunView(rolling0);
        setWatch({ id, job: 'rollback', fromHistory });
        return;
      }
      setRollbackResult({ ...res, batch_id: res.batch_id || id });
      setRunView((prev) =>
        prev && prev.batch_id === id ? { ...prev, state: res.state || 'rolled_back', pending: 0, running: false, job: null } : prev
      );
      if (fromHistory) await loadHistory();
    } catch (e) {
      if (!aliveRef.current || seq !== actionSeq.current) return;
      if (isNetworkFailure(e)) setSoft(tr(lang, 'orgLinkInterrupted'));
      else fail(e);
    } finally {
      if (aliveRef.current && seq === actionSeq.current && !watching) {
        setBusy(false);
        setBusyLabel(null);
        if (fromHistory) setHistBusy(null);
      }
    }
  };

  // «Отменить» на шаге выполнения: останавливаем, потом возвращаем сделанное; ещё не начатый план просто отменяем.
  const doCancelRun = async () => {
    if (!preview) return;
    setConfirmCancel(false);
    const id = preview.batch_id;
    if (running) {
      cancelAfterPause.current = true;
      await doPause();
      return;
    }
    if (!wizView || st === 'planned') {
      const seq = ++actionSeq.current;
      setBusy(true);
      try {
        await organizerApi.cancel(id);
        if (!aliveRef.current || seq !== actionSeq.current) return;
        planRef.current = null;
        setPreview(null);
        setOpsPage(null);
        setRunView(null);
        setStep(2);
      } catch (e) {
        if (!aliveRef.current || seq !== actionSeq.current) return;
        fail(e);
      } finally {
        if (aliveRef.current && seq === actionSeq.current) setBusy(false);
      }
      return;
    }
    await doRollback(id, false);
  };

  // Когда после «Отменить» применение остановилось, откатываем сделанное.
  useEffect(() => {
    if (!cancelAfterPause.current || running || !preview) return;
    if (st === 'paused' || st === 'failed' || st === 'applied') {
      cancelAfterPause.current = false;
      void doRollback(preview.batch_id, false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [running, st]);

  useEffect(() => {
    if (!running) setPausing(false);
  }, [running]);

  // Итог фоновой работы: применение просто останавливает опрос, откат собирает итоговые счётчики из пакета.
  watchDoneRef.current = (v, w) => {
    setWatch(null);
    if (w.job !== 'rollback') return;
    if (w.fromHistory) setRunView((prev) => (prev && prev.batch_id === v.batch_id ? v : prev));
    setRollbackResult({
      batch_id: v.batch_id,
      state: v.state,
      rolled_back: v.rolled_back,
      rollback_skipped: v.rollback_skipped,
      skipped: [],
      error: v.rollback_skipped > 0 ? v.error : '',
    });
    setBusy(false);
    setBusyLabel(null);
    setHistBusy(null);
    if (w.fromHistory || tab === 'history') void loadHistory();
  };

  // Опрос живого прогресса пакета раз в 1,5 с; заканчивается, когда задача узла не идёт и пакет не applying/rolling_back.
  useEffect(() => {
    if (!watch) return;
    const w = watch;
    let stop = false;
    let lost = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      try {
        const b = await organizerApi.batch(w.id);
        if (stop || !aliveRef.current) return;
        lost = 0;
        setLinkLost(false);
        const v = fromBatch(b);
        if (w.fromHistory) setHistView(v);
        else setRunView(v);
        if (!v.running && v.state !== 'applying' && v.state !== 'rolling_back') {
          watchDoneRef.current(v, w);
          return;
        }
      } catch (e) {
        if (stop || !aliveRef.current) return;
        if (e instanceof ApiError && e.status === 404) {
          setWatch(null);
          setBusy(false);
          setBusyLabel(null);
          setHistBusy(null);
          fail(e);
          return;
        }
        lost++;
        if (lost >= 3) setLinkLost(true);
      }
      if (!stop) timer = setTimeout(() => void tick(), POLL_MS);
    };
    void tick();
    return () => {
      stop = true;
      if (timer) clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [watch]);

  const restoreItem = async (id: number) => {
    clearMessages();
    setQBusy(id);
    try {
      const res = await organizerApi.restore(id);
      if (!aliveRef.current) return;
      setNotice(`${tr(lang, 'orgRestored')}: ${res.restored_path || ''}`);
      await loadHistory();
    } catch (e) {
      if (aliveRef.current) fail(e, true);
    } finally {
      if (aliveRef.current) setQBusy(null);
    }
  };

  const purgeQuarantine = async () => {
    clearMessages();
    setQBusy('purge');
    try {
      const res = await organizerApi.purge();
      if (!aliveRef.current) return;
      setNotice(`${tr(lang, 'orgPurged')}: ${res.purged} (${fmtBytes(res.bytes, lang)})`);
      await loadHistory();
    } catch (e) {
      if (aliveRef.current) fail(e, true);
    } finally {
      if (aliveRef.current) setQBusy(null);
    }
  };

  // Пока в карантине есть записи «возвращается»/«удаляется», на вкладке истории тихо обновляем список.
  const quarantineTransient = quarantine.some((q) => q.state === 'restoring' || q.state === 'purging');
  useEffect(() => {
    if (tab !== 'history' || !quarantineTransient) return;
    const t = window.setInterval(() => void loadHistory(), 3000);
    return () => window.clearInterval(t);
  }, [tab, quarantineTransient, loadHistory]);

  const switchTab = (t: Tab) => {
    if (t === tab) return;
    setTab(t);
    setRollbackResult(null);
    setConfirmCancel(false);
    clearMessages();
    if (t === 'history') void loadHistory();
  };

  // Закрытие: Esc и крестик — когда ничего не выполняется; подложка — только если нет работы и правок.
  const requestClose = (source: 'esc' | 'button' | 'backdrop') => {
    if (source === 'backdrop') {
      if (actionBusy || dirty || confirmClose) return;
      onClose();
      return;
    }
    if (confirmClose) {
      setConfirmClose(false);
      return;
    }
    if (busy && busyLabel === 'preview') {
      onClose();
      return;
    }
    if (actionBusy) {
      setSoft(tr(lang, 'orgCloseBlocked'));
      return;
    }
    if (dirty) {
      setConfirmClose(true);
      return;
    }
    onClose();
  };

  const modal = useModal(() => requestClose('esc'), tr(lang, 'orgTitle'));

  const steps: Array<{ n: Step; key: string }> = [
    { n: 1, key: 'orgStepPrinciple' },
    { n: 2, key: 'orgStepRules' },
    { n: 3, key: 'orgStepPreview' },
    { n: 4, key: 'orgStepRun' },
  ];

  const renderRollback = (forBatch: string | null) =>
    rollbackResult && forBatch && rollbackResult.batch_id === forBatch ? (
      <div
        data-testid="org-rollback-result"
        className="rounded-lg p-3 border text-xs space-y-1"
        style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
      >
        <div className="font-medium" style={{ color: 'var(--text-primary)' }}>
          {tr(lang, 'orgRollbackResult')}
        </div>
        <div style={{ color: 'var(--text-secondary)' }}>
          {tr(lang, 'orgRolledBackCount')}: {rollbackResult.rolled_back} · {tr(lang, 'orgRollbackSkippedCount')}:{' '}
          {rollbackResult.rollback_skipped}
        </div>
        {rollbackResult.replaced_restored ? (
          <div style={{ color: 'var(--text-secondary)' }}>
            {tr(lang, 'orgReplacedRestored')}: {rollbackResult.replaced_restored}
          </div>
        ) : null}
        {(!rollbackResult.skipped || rollbackResult.skipped.length === 0) &&
          rollbackResult.rollback_skipped > 0 &&
          rollbackResult.error && (
            <div data-testid="org-rollback-reason" className="break-words" style={{ color: 'var(--status-warn)' }}>
              {opErrorText(rollbackResult.error, lang)}
            </div>
          )}
        {rollbackResult.skipped && rollbackResult.skipped.length > 0 && (
          <div className="space-y-1">
            {rollbackResult.skipped.map((s, i) => (
              <div key={`${s.op_id}-${i}`} className="break-all" style={{ color: 'var(--status-warn)' }}>
                <span className="font-mono">{s.src || s.dst}</span> — {opErrorText(s.error, lang)}
              </div>
            ))}
          </div>
        )}
      </div>
    ) : null;

  const loadingLine = (
    <div className="flex items-center gap-2 text-xs" style={{ color: 'var(--text-secondary)' }}>
      <Icon name="sync" size={16} className="animate-spin" />
      <span>{tr(lang, 'orgLoading')}</span>
    </div>
  );

  const renderWizard = () => {
    if (step === 1) {
      return (
        <div className="space-y-4">
          <div className="text-sm font-medium" style={{ color: 'var(--text-primary)' }}>
            {tr(lang, 'orgSelectProfile')}
          </div>
          {profilesLoading ? (
            loadingLine
          ) : profiles.length === 0 ? (
            <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {tr(lang, 'orgNoProfiles')}
            </div>
          ) : (
            <div className="grid gap-2 sm:grid-cols-2">
              {profiles.map((p) => {
                const active = draft?.profile_id === p.profile_id;
                return (
                  <button
                    key={p.profile_id}
                    type="button"
                    data-testid="org-profile-card"
                    data-profile-id={p.profile_id}
                    aria-pressed={active}
                    onClick={() => selectProfile(p)}
                    className="text-left rounded-xl p-3 border transition-colors min-h-11"
                    style={{
                      background: active ? 'var(--bg-active)' : 'var(--bg-subtle)',
                      borderColor: active ? 'var(--accent)' : 'var(--border-hairline)',
                    }}
                  >
                    <div className="text-sm font-medium" style={{ color: 'var(--text-primary)' }}>
                      {p.name}
                    </div>
                    {p.principle && (
                      <div className="text-xs mt-1" style={{ color: 'var(--text-secondary)' }}>
                        {p.principle}
                      </div>
                    )}
                    <div className="text-[11px] mt-1.5 font-mono break-all" style={{ color: 'var(--text-muted)' }}>
                      {p.template}
                    </div>
                  </button>
                );
              })}
            </div>
          )}
          <div className="flex justify-end">
            <button
              type="button"
              className={`ms-btn-primary ${TOUCH}`}
              data-testid="org-next-btn"
              disabled={!draft}
              onClick={() => setStep(2)}
            >
              {tr(lang, 'orgNext')}
            </button>
          </div>
        </div>
      );
    }

    if (step === 2) {
      return (
        <div className="space-y-4">
          <label className="block">
            <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
              {tr(lang, 'orgSources')}
            </span>
            <textarea
              data-testid="org-sources"
              className="ms-textarea w-full font-mono text-xs"
              rows={3}
              value={sourcesText}
              onChange={(e) => setSourcesText(e.target.value)}
            />
          </label>
          <label className="block">
            <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
              {tr(lang, 'orgDest')}
            </span>
            <input
              data-testid="org-dest"
              className="ms-input w-full font-mono text-xs"
              value={destRoot}
              onChange={(e) => setDestRoot(e.target.value)}
            />
          </label>
          <div className="grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
                {tr(lang, 'orgMode')}
              </span>
              <select
                data-testid="org-mode"
                className="ms-select w-full text-xs"
                value={mode}
                onChange={(e) => setMode(e.target.value)}
              >
                <option value="copy">{tr(lang, 'orgModeCopy')}</option>
                <option value="move">{tr(lang, 'orgModeMove')}</option>
              </select>
            </label>
            <label className="block">
              <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
                {tr(lang, 'orgConflict')}
              </span>
              <select
                data-testid="org-conflict"
                className="ms-select w-full text-xs"
                value={conflict}
                onChange={(e) => setConflict(e.target.value)}
              >
                <option value="rename">{tr(lang, 'orgConflictRename')}</option>
                <option value="skip">{tr(lang, 'orgConflictSkip')}</option>
                <option value="keep_newer">{tr(lang, 'orgConflictKeepNewer')}</option>
                <option value="keep_both">{tr(lang, 'orgConflictKeepBoth')}</option>
              </select>
            </label>
            <label className="block">
              <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
                {tr(lang, 'orgDuplicates')}
              </span>
              <select
                data-testid="org-dup"
                className="ms-select w-full text-xs"
                value={dup}
                onChange={(e) => setDup(e.target.value)}
              >
                <option value="skip">{tr(lang, 'orgDuplicatesSkip')}</option>
                <option value="quarantine">{tr(lang, 'orgDuplicatesQuarantine')}</option>
                <option value="keep">{tr(lang, 'orgDuplicatesKeep')}</option>
              </select>
            </label>
            <label className="block">
              <span className="block text-xs mb-1" style={{ color: 'var(--text-secondary)' }}>
                {tr(lang, 'orgTemplate')}
              </span>
              <input
                data-testid="org-template"
                className="ms-input w-full font-mono text-xs"
                value={template}
                onChange={(e) => setTemplate(e.target.value)}
              />
            </label>
          </div>
          {mode === 'move' && (
            <SoftNotice kind="warn" testId="org-move-hint">
              {tr(lang, 'orgMoveWarnShort')}
            </SoftNotice>
          )}
          {draft && draft.types && draft.types.length > 0 && (
            <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
              {tr(lang, 'orgTypes')}: {draft.types.join(', ')}
            </div>
          )}
          <div className="flex flex-wrap justify-end gap-2">
            <button
              type="button"
              className={`ms-btn-ghost ${TOUCH}`}
              data-testid="org-back-btn"
              onClick={() => setStep(1)}
            >
              {tr(lang, 'orgBack')}
            </button>
            <button
              type="button"
              className={`ms-btn-primary ${TOUCH}`}
              data-testid="org-preview-btn"
              disabled={busy}
              onClick={() => void buildPreview()}
            >
              <Icon name={busy && busyLabel === 'preview' ? 'sync' : 'sparkles'} size={15} className={busy && busyLabel === 'preview' ? 'animate-spin' : ''} />
              <span>{busy && busyLabel === 'preview' ? tr(lang, 'orgBuilding') : tr(lang, 'orgBuildPreview')}</span>
            </button>
          </div>
        </div>
      );
    }

    if (step === 3 && preview) {
      const s = preview.summary;
      const cells: Array<{ label: string; value: string }> = [
        { label: tr(lang, 'orgSummaryFiles'), value: String(s.total) },
        { label: tr(lang, 'orgSummaryCopy'), value: String(s.copy) },
        { label: tr(lang, 'orgSummaryMove'), value: String(s.move) },
        { label: tr(lang, 'orgSummarySkip'), value: String(s.skip) },
        { label: tr(lang, 'orgSummaryQuarantine'), value: String(s.quarantine) },
        { label: tr(lang, 'orgSummaryConflicts'), value: String(s.conflicts) },
        { label: tr(lang, 'orgSummaryDuplicates'), value: String(s.duplicates) },
        { label: tr(lang, 'orgSummaryWarnings'), value: String(s.warnings) },
        { label: tr(lang, 'orgSummaryBytes'), value: fmtBytes(s.bytes, lang) },
      ];
      const moving = s.move > 0 || preview.mode === 'move';
      const parts: string[] = [];
      const part = (key: string, n: number) =>
        tr(lang, key).replace('{n}', String(n)).replace('{files}', filesWord(n, lang));
      if (s.copy > 0) parts.push(part('orgFinalCopy', s.copy));
      if (s.move > 0) parts.push(part('orgFinalMove', s.move));
      if (s.quarantine > 0) parts.push(part('orgFinalQuarantine', s.quarantine));
      const finalLine = parts.length
        ? `${tr(lang, 'orgFinalIntro')} ${parts.join(', ')} (${fmtBytes(s.bytes, lang)}).`
        : tr(lang, 'orgFinalNothing');
      const blocked = s.enough_space === false || s.truncated;
      return (
        <div className="space-y-4">
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2" data-testid="org-summary">
            {cells.map((c) => (
              <div
                key={c.label}
                className="rounded-lg px-2.5 py-2 border"
                style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
              >
                <div className="text-[10px] uppercase tracking-wide" style={{ color: 'var(--text-muted)' }}>
                  {c.label}
                </div>
                <div className="text-base font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {c.value}
                </div>
              </div>
            ))}
          </div>
          <div className="text-sm font-medium" data-testid="org-final-summary" style={{ color: 'var(--text-primary)' }}>
            {finalLine}
          </div>
          {moving && (
            <div
              role="status"
              data-testid="org-move-warning"
              className="rounded-lg px-3 py-2.5 text-xs border"
              style={{
                background: 'var(--status-warn-soft)',
                color: 'var(--text-primary)',
                borderColor: 'var(--status-warn)',
              }}
            >
              <div className="font-semibold" style={{ color: 'var(--status-warn)' }}>
                {tr(lang, 'orgMoveWarnTitle')}
              </div>
              <div className="mt-0.5">{tr(lang, 'orgMoveWarnBody')}</div>
            </div>
          )}
          {s.truncated && (
            <div
              className="rounded-lg px-3 py-2 text-xs"
              style={{ background: 'var(--status-warn-soft)', color: 'var(--status-warn)' }}
            >
              {tr(lang, 'orgTruncated')}
            </div>
          )}
          {s.enough_space === false && (
            <div
              className="rounded-lg px-3 py-2 text-xs"
              style={{ background: 'var(--status-danger-soft)', color: 'var(--status-danger)' }}
            >
              {tr(lang, 'orgNoSpace')}
            </div>
          )}
          {blocked && (
            <div data-testid="org-apply-blocked" className="text-xs" style={{ color: 'var(--text-secondary)' }}>
              {tr(lang, 'orgApplyBlocked')}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-2 text-xs" style={{ color: 'var(--text-secondary)' }}>
              {tr(lang, 'orgFilter')}
              <select
                data-testid="org-filter"
                className="ms-select text-xs"
                value={filter}
                onChange={(e) => {
                  const f = e.target.value as OrgOpFilter;
                  setFilter(f);
                  setPage(1);
                  void loadOps(preview.batch_id, 1, f);
                }}
              >
                <option value="all">{tr(lang, 'orgFilterAll')}</option>
                <option value="conflicts">{tr(lang, 'orgFilterConflicts')}</option>
                <option value="warnings">{tr(lang, 'orgFilterWarnings')}</option>
                <option value="duplicates">{tr(lang, 'orgFilterDuplicates')}</option>
                <option value="skipped">{tr(lang, 'orgFilterSkipped')}</option>
              </select>
            </label>
            {opsPage && opsPage.pages > 1 && (
              <div className="flex items-center gap-1 ml-auto text-xs" style={{ color: 'var(--text-secondary)' }}>
                <button
                  type="button"
                  className="ms-btn-ghost p-1 min-h-11 min-w-11 sm:min-h-0 sm:min-w-0"
                  data-testid="org-page-prev"
                  aria-label={tr(lang, 'orgPagePrev')}
                  disabled={page <= 1 || opsLoading}
                  onClick={() => {
                    const np = Math.max(1, page - 1);
                    setPage(np);
                    void loadOps(preview.batch_id, np, filter);
                  }}
                >
                  <Icon name="chevron-left" size={14} />
                </button>
                <span>
                  {tr(lang, 'orgPage')} {page} {tr(lang, 'orgOf')} {opsPage.pages}
                </span>
                <button
                  type="button"
                  className="ms-btn-ghost p-1 min-h-11 min-w-11 sm:min-h-0 sm:min-w-0"
                  data-testid="org-page-next"
                  aria-label={tr(lang, 'orgPageNext')}
                  disabled={page >= opsPage.pages || opsLoading}
                  onClick={() => {
                    const np = Math.min(opsPage.pages, page + 1);
                    setPage(np);
                    void loadOps(preview.batch_id, np, filter);
                  }}
                >
                  <Icon name="chevron-right" size={14} />
                </button>
              </div>
            )}
          </div>
          {opsLoading ? (
            loadingLine
          ) : !opsPage || opsPage.ops.length === 0 ? (
            <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {tr(lang, 'orgNoOps')}
            </div>
          ) : (
            <div className="space-y-1.5">
              {opsPage.ops.map((op) => (
                <div
                  key={op.seq}
                  data-testid="org-op-row"
                  data-kind={op.kind}
                  className="rounded-lg p-2.5 border text-xs"
                  style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
                >
                  <div className="flex items-center gap-2 flex-wrap">
                    <span
                      className="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase"
                      style={kindStyle(op.kind)}
                    >
                      {label(lang, 'orgKind_', op.kind)}
                    </span>
                    <span style={{ color: 'var(--text-muted)' }}>{fmtBytes(op.size, lang)}</span>
                    {op.conflict_text && <span style={{ color: 'var(--status-warn)' }}>{op.conflict_text}</span>}
                    {op.reason_text && <span style={{ color: 'var(--text-muted)' }}>{op.reason_text}</span>}
                  </div>
                  <div className="mt-1.5 break-all font-mono" style={{ color: 'var(--text-primary)' }}>
                    <span style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgOpSource')}: </span>
                    {op.src}
                  </div>
                  {op.dst && op.dst !== op.src && (
                    <div className="mt-0.5 break-all font-mono" style={{ color: 'var(--text-secondary)' }}>
                      <span style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgOpTarget')}: </span>
                      {op.dst}
                    </div>
                  )}
                  {op.warnings && op.warnings.length > 0 && (
                    <div className="mt-1 space-y-0.5" style={{ color: 'var(--status-warn)' }}>
                      {op.warnings.map((w, i) => (
                        <div key={i}>{w.text || w.code}</div>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
          <div className="flex flex-wrap justify-end gap-2">
            <button
              type="button"
              className={`ms-btn-ghost ${TOUCH}`}
              data-testid="org-back-btn"
              disabled={busy}
              onClick={() => setStep(2)}
            >
              {tr(lang, 'orgBack')}
            </button>
            <button
              type="button"
              className={`ms-btn-secondary ${TOUCH}`}
              data-testid="org-discard-btn"
              disabled={busy}
              onClick={() => void discardPlan()}
            >
              {tr(lang, 'orgCancelPlan')}
            </button>
            <button
              type="button"
              className={`ms-btn-primary ${TOUCH}`}
              data-testid="org-apply-btn"
              disabled={busy || blocked}
              onClick={startApply}
            >
              <Icon name="check" size={15} />
              <span>{tr(lang, 'orgConfirmApply')}</span>
            </button>
          </div>
        </div>
      );
    }

    // step === 4
    const view = wizView;
    const badge = view && st ? stateBadge(st, lang) : null;
    const isFinal = FINAL_STATES.includes(st);
    const rolledBack = st === 'rolled_back' || rollbackResult?.state === 'rolled_back';
    const canResume =
      !running &&
      !rolling &&
      !pausing &&
      !view?.pause_requested &&
      !isFinal &&
      (!view || st === 'paused' || st === 'failed' || st === 'planned' || st === 'confirmed');
    const resumeLabel = st === 'paused' || st === 'failed' ? 'orgResume' : 'orgConfirmApply';
    const canCancel = !rolling && !isFinal && st !== 'rollback_interrupted' && !!preview;
    const pausingNow = pausing || !!view?.pause_requested;
    // Применение: обработано всё, что уже не ждёт очереди. Откат: сколько операций возвращено из числа сделанных.
    const handled = view ? Math.max(0, view.total - view.pending) : 0;
    const rbHandled = view ? view.rolled_back + view.rollback_skipped : 0;
    const rbTotal = view ? rbHandled + view.done : 0;
    const barDone = rolling ? rbHandled : handled;
    const barTotal = rolling ? rbTotal : view?.total || 0;
    const pct = barTotal > 0 ? (barDone >= barTotal ? 100 : Math.min(99, Math.floor((barDone / barTotal) * 100))) : 0;
    const progressText =
      view && barTotal > 0
        ? rolling
          ? fillTpl(tr(lang, 'orgRollbackProgressLine'), { done: barDone, total: barTotal })
          : fillTpl(tr(lang, view.bytes_total > 0 ? 'orgProgressLine' : 'orgProgressLineNoBytes'), {
              done: barDone,
              total: barTotal,
              bytes: fmtBytes(view.bytes_done, lang),
              bytesTotal: fmtBytes(view.bytes_total, lang),
            })
        : '';
    const currentFile = (running || rolling) && view ? shortPath(view.current_path) : '';
    const copyMode = preview?.mode === 'copy';
    return (
      <div className="space-y-4">
        {(running || rolling) && (
          <div className="space-y-2" data-testid="org-progress">
            <div className="flex items-center gap-2 text-sm" style={{ color: 'var(--text-secondary)' }}>
              <Icon name="sync" size={18} className="animate-spin" />
              <span>
                {rolling ? tr(lang, 'orgRollingBack') : pausingNow ? tr(lang, 'orgPausing') : tr(lang, 'orgApplying')}
              </span>
            </div>
            {view && barTotal > 0 && (
              <div className="space-y-1">
                <div
                  role="progressbar"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={pct}
                  aria-label={tr(lang, rolling ? 'orgRollingBack' : 'orgApplying')}
                  className="h-2 rounded-full overflow-hidden"
                  style={{ background: 'var(--bg-subtle)' }}
                >
                  <div
                    className="h-full rounded-full transition-[width] duration-500"
                    style={{ width: `${pct}%`, background: 'var(--accent)' }}
                  />
                </div>
                <div className="flex flex-wrap items-baseline gap-x-2 text-xs" style={{ color: 'var(--text-muted)' }}>
                  <span data-testid="org-progress-pct" className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                    {pct}%
                  </span>
                  <span data-testid="org-progress-text">{progressText}</span>
                </div>
              </div>
            )}
            {currentFile && (
              <div data-testid="org-current-file" className="text-[11px] font-mono break-all" style={{ color: 'var(--text-muted)' }}>
                {tr(lang, 'orgCurrentFile')}: {currentFile}
              </div>
            )}
          </div>
        )}
        {linkLost && (running || rolling || !view) && (
          <SoftNotice kind="info" testId="org-link-note">
            {tr(lang, 'orgFollowing')}
          </SoftNotice>
        )}
        {view && (
          <div
            data-testid="org-apply-result"
            data-state={view.state}
            className="rounded-lg p-3 border text-xs space-y-2"
            style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
          >
            <div className="flex items-center gap-2 flex-wrap">
              <span className="font-medium" style={{ color: 'var(--text-primary)' }}>
                {tr(lang, 'orgApplyResult')}
              </span>
              {badge && (
                <span
                  className="rounded px-1.5 py-0.5 text-[10px] font-semibold"
                  style={{ color: badge.color, background: badge.bg }}
                >
                  {badge.label}
                </span>
              )}
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <div>
                <div style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgDone')}</div>
                <div className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {view.done} / {view.total}
                </div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgSkipped')}</div>
                <div className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {view.skipped}
                </div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgFailed')}</div>
                <div className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {view.failed}
                </div>
              </div>
              <div>
                <div style={{ color: 'var(--text-muted)' }}>{tr(lang, 'orgPending')}</div>
                <div className="font-semibold" style={{ color: 'var(--text-primary)' }}>
                  {view.pending}
                </div>
              </div>
            </div>
            {view.busy > 0 && (
              <div style={{ color: 'var(--text-muted)' }}>
                {tr(lang, 'orgBusy')}: {view.busy}
              </div>
            )}
            <div style={{ color: 'var(--text-muted)' }}>{fmtBytes(view.bytes_done, lang)}</div>
            {!running && !rolling && (view.error || st === 'rollback_interrupted') && (
              <div data-testid="org-state-hint" className="break-words" style={{ color: 'var(--status-warn)' }}>
                {stateHint(st, view.error, lang)}
              </div>
            )}
          </div>
        )}
        {renderRollback(batchId)}
        {confirmCancel && (
          <div
            role="group"
            aria-label={tr(lang, 'orgCancelRun')}
            data-testid="org-cancel-confirm"
            className="rounded-lg p-3 border text-xs space-y-2"
            style={{ background: 'var(--status-warn-soft)', borderColor: 'var(--status-warn)' }}
          >
            <div style={{ color: 'var(--text-primary)' }}>{tr(lang, 'orgCancelRunAsk')}</div>
            {copyMode && (
              <div data-testid="org-cancel-quarantine-note" style={{ color: 'var(--text-secondary)' }}>
                {tr(lang, 'orgRollbackQuarantineNote')}
              </div>
            )}
            <div className="flex flex-wrap gap-2 justify-end">
              <button
                type="button"
                className={`ms-btn-ghost ${TOUCH}`}
                data-testid="org-cancel-keep"
                onClick={() => setConfirmCancel(false)}
              >
                {tr(lang, 'orgCancelKeep')}
              </button>
              <button
                type="button"
                className={`ms-btn-secondary ${TOUCH}`}
                data-testid="org-cancel-yes"
                onClick={() => void doCancelRun()}
              >
                {tr(lang, 'orgCancelYes')}
              </button>
            </div>
          </div>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          {running && (
            <button
              type="button"
              className={`ms-btn-secondary ${TOUCH}`}
              data-testid="org-pause-btn"
              disabled={pausingNow || !preview}
              onClick={() => void doPause()}
            >
              <Icon name="pause" size={15} />
              <span>{tr(lang, 'orgPause')}</span>
            </button>
          )}
          {canResume && (
            <button
              type="button"
              className={`ms-btn-primary ${TOUCH}`}
              data-testid="org-apply-retry-btn"
              disabled={busy}
              onClick={() => doApply()}
            >
              <Icon name="play" size={15} />
              <span>{tr(lang, resumeLabel)}</span>
            </button>
          )}
          {canCancel && !confirmCancel && (
            <button
              type="button"
              className={`ms-btn-secondary ${TOUCH}`}
              data-testid="org-cancel-btn"
              disabled={busy || pausingNow}
              onClick={() => setConfirmCancel(true)}
            >
              <Icon name="x" size={15} />
              <span>{tr(lang, 'orgCancelRun')}</span>
            </button>
          )}
          {view && (st === 'applied' || st === 'rollback_partial' || st === 'rollback_interrupted') && !rolledBack && (
            <button
              type="button"
              className={`ms-btn-secondary ${TOUCH}`}
              data-testid="org-rollback-btn"
              disabled={busy || !preview}
              onClick={() => preview && void doRollback(preview.batch_id, false)}
            >
              <Icon
                name={busy && busyLabel === 'rollback' ? 'sync' : 'rotate'}
                size={15}
                className={busy && busyLabel === 'rollback' ? 'animate-spin' : ''}
              />
              <span>
                {busy && busyLabel === 'rollback'
                  ? tr(lang, 'orgRollingBack')
                  : tr(lang, st === 'rollback_interrupted' ? 'orgRollbackResume' : 'orgRollback')}
              </span>
            </button>
          )}
          <button
            type="button"
            className={`ms-btn-secondary ${TOUCH}`}
            data-testid="org-go-history-btn"
            disabled={busy || running}
            onClick={() => switchTab('history')}
          >
            <Icon name="clock" size={15} />
            <span>{tr(lang, 'orgTabHistory')}</span>
          </button>
        </div>
        {copyMode && view && !rolling && !rolledBack && canRollback(st) && st !== 'paused' && st !== 'failed' && (
          <div data-testid="org-rollback-note" className="text-[11px] text-right" style={{ color: 'var(--text-muted)' }}>
            {tr(lang, 'orgRollbackQuarantineNote')}
          </div>
        )}
      </div>
    );
  };

  const renderHistory = () => (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs" style={{ color: 'var(--text-secondary)' }}>
          {tr(lang, 'orgHistoryTabHint')}
        </p>
        <button
          type="button"
          className={`ms-btn-secondary text-xs ${TOUCH}`}
          data-testid="org-refresh-btn"
          disabled={historyLoading}
          onClick={() => void loadHistory()}
        >
          <Icon name="sync" size={14} className={historyLoading ? 'animate-spin' : ''} />
          <span>{tr(lang, 'orgRefresh')}</span>
        </button>
      </div>
      <section>
        <h3 className="text-sm font-semibold mb-2" style={{ color: 'var(--text-primary)' }}>
          {tr(lang, 'orgHistoryTitle')}
        </h3>
        {journal.length === 0 ? (
          historyLoading ? (
            loadingLine
          ) : (
            <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {tr(lang, 'orgHistoryEmpty')}
            </div>
          )
        ) : (
          <div className="space-y-1.5">
            {journal.some((b) => canRollback(b.state) && b.mode === 'copy') && (
              <div data-testid="org-history-rollback-note" className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                {tr(lang, 'orgRollbackQuarantineNote')}
              </div>
            )}
            {journal.map((b) => {
              const sb = stateBadge(b.state, lang);
              const can = canRollback(b.state);
              const rb = renderRollback(b.batch_id);
              const live = histBusy === b.batch_id && histView && histView.batch_id === b.batch_id ? histView : null;
              const liveDone = live ? live.rolled_back + live.rollback_skipped : 0;
              const liveTotal = live ? liveDone + live.done : 0;
              return (
                <div
                  key={b.batch_id}
                  data-testid="org-journal-row"
                  data-state={b.state}
                  className="rounded-lg p-2.5 border text-xs"
                  style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
                >
                  <div className="flex items-center gap-2 flex-wrap">
                    <span
                      className="rounded px-1.5 py-0.5 text-[10px] font-semibold"
                      style={{ color: sb.color, background: sb.bg }}
                    >
                      {sb.label}
                    </span>
                    <span style={{ color: 'var(--text-muted)' }}>{label(lang, 'orgMode_', b.mode)}</span>
                    <span style={{ color: 'var(--text-secondary)' }}>
                      {tr(lang, 'orgJournalOps')}: {b.ops_done}/{b.ops_total}
                    </span>
                    <span style={{ color: 'var(--text-muted)' }}>
                      {fmtBytes(b.bytes_done, lang)} / {fmtBytes(b.bytes_total, lang)}
                    </span>
                    <span className="ml-auto" style={{ color: 'var(--text-muted)' }}>
                      {fmtTime(b.created_at, lang)}
                    </span>
                  </div>
                  {techDetailsOn() && (
                    <div className="mt-1 font-mono break-all" style={{ color: 'var(--text-muted)' }}>
                      {b.batch_id}
                    </div>
                  )}
                  {(b.error || b.state === 'rollback_interrupted') && !live && (
                    <div className="mt-1 break-words" style={{ color: 'var(--status-warn)' }}>
                      {stateHint(b.state, b.error, lang)}
                    </div>
                  )}
                  {live && liveTotal > 0 && (
                    <div data-testid="org-history-progress" className="mt-1" style={{ color: 'var(--text-secondary)' }}>
                      {fillTpl(tr(lang, 'orgRollbackProgressLine'), { done: liveDone, total: liveTotal })}
                      {live.current_path ? ` · ${shortPath(live.current_path)}` : ''}
                    </div>
                  )}
                  {rb && <div className="mt-2">{rb}</div>}
                  {can && (
                    <div className="mt-2 flex justify-end">
                      <button
                        type="button"
                        className={`ms-btn-secondary text-xs ${TOUCH}`}
                        data-testid="org-history-rollback-btn"
                        disabled={histBusy !== null || busy || running}
                        onClick={() => void doRollback(b.batch_id, true)}
                      >
                        <Icon
                          name={histBusy === b.batch_id ? 'sync' : 'rotate'}
                          size={14}
                          className={histBusy === b.batch_id ? 'animate-spin' : ''}
                        />
                        <span>
                          {histBusy === b.batch_id
                            ? tr(lang, 'orgRollingBack')
                            : tr(lang, b.state === 'rollback_interrupted' ? 'orgRollbackResume' : 'orgRollback')}
                        </span>
                      </button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>
      <section>
        <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
          <h3 className="text-sm font-semibold" style={{ color: 'var(--text-primary)' }}>
            {tr(lang, 'orgQuarantineTitle')}
          </h3>
          <button
            type="button"
            className={`ms-btn-secondary text-xs ${TOUCH}`}
            data-testid="org-purge-btn"
            disabled={qBusy !== null}
            onClick={() => void purgeQuarantine()}
          >
            <Icon name="trash" size={14} />
            <span>{tr(lang, 'orgPurgeExpired')}</span>
          </button>
        </div>
        {quarantine.length === 0 ? (
          historyLoading ? (
            loadingLine
          ) : (
            <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
              {tr(lang, 'orgQuarantineEmpty')}
            </div>
          )
        ) : (
          <div className="space-y-1.5">
            {quarantine.map((q) => (
              <div
                key={q.quarantine_id}
                data-testid="org-quarantine-row"
                data-state={q.state}
                className="rounded-lg p-2.5 border text-xs"
                style={{ background: 'var(--bg-subtle)', borderColor: 'var(--border-hairline)' }}
              >
                <div className="flex items-center gap-2 flex-wrap">
                  <span
                    className="rounded px-1.5 py-0.5 text-[10px] font-semibold"
                    data-testid="org-quarantine-state"
                    style={
                      q.state === 'restoring' || q.state === 'purging'
                        ? { color: 'var(--text-secondary)', background: 'var(--bg-elevated)' }
                        : { color: 'var(--status-warn)', background: 'var(--status-warn-soft)' }
                    }
                  >
                    {label(lang, 'orgQState_', q.state)}
                  </span>
                  <span style={{ color: 'var(--text-muted)' }}>{fmtBytes(q.size, lang)}</span>
                  {q.expires_at ? (
                    <span className="ml-auto" style={{ color: 'var(--text-muted)' }}>
                      {tr(lang, 'orgExpiresAt')} {fmtTime(q.expires_at, lang)}
                    </span>
                  ) : null}
                </div>
                <div className="mt-1 break-all font-mono" style={{ color: 'var(--text-primary)' }}>
                  {q.original_path}
                </div>
                {q.state === 'restored' && q.restored_path && (
                  <div className="mt-0.5 break-all font-mono" style={{ color: 'var(--text-secondary)' }}>
                    {q.restored_path}
                  </div>
                )}
                {q.state === 'held' && (
                  <div className="mt-2 flex justify-end">
                    <button
                      type="button"
                      className={`ms-btn-secondary text-xs ${TOUCH}`}
                      data-testid="org-restore-btn"
                      disabled={qBusy !== null}
                      onClick={() => void restoreItem(q.quarantine_id)}
                    >
                      <Icon
                        name={qBusy === q.quarantine_id ? 'sync' : 'rotate'}
                        size={14}
                        className={qBusy === q.quarantine_id ? 'animate-spin' : ''}
                      />
                      <span>{qBusy === q.quarantine_id ? tr(lang, 'orgRestore') + '…' : tr(lang, 'orgRestore')}</span>
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );

  const tabBtn = (t: Tab, testId: string, text: string, autofocus?: boolean) => {
    const selected = tab === t;
    return (
      <button
        type="button"
        role="tab"
        id={`org-tab-${t}`}
        aria-selected={selected}
        aria-controls="org-tabpanel"
        tabIndex={selected ? 0 : -1}
        data-testid={testId}
        data-autofocus={autofocus ? '' : undefined}
        className={`px-3 py-2 text-sm min-h-11 sm:min-h-0 ${selected ? 'font-semibold' : ''}`}
        style={{
          color: selected ? 'var(--accent)' : 'var(--text-secondary)',
          borderBottom: selected ? '2px solid var(--accent)' : '2px solid transparent',
        }}
        onClick={() => switchTab(t)}
      >
        {text}
      </button>
    );
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-3 sm:p-5"
      data-testid="org-backdrop"
      onMouseDown={(e) => {
        backdropDown.current = e.target === e.currentTarget;
      }}
      onMouseUp={(e) => {
        // Закрываем, только если и нажали, и отпустили на подложке (выделение текста не должно закрывать окно).
        const ok = backdropDown.current && e.target === e.currentTarget;
        backdropDown.current = false;
        if (ok) requestClose('backdrop');
      }}
    >
      <div
        {...modal}
        data-testid="org-modal"
        className="ms-card w-full max-w-4xl max-h-[90dvh] flex flex-col overflow-hidden shadow-2xl outline-none"
        onMouseDown={(e) => e.stopPropagation()}
        onMouseUp={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-3 px-4 sm:px-6 pt-4 sm:pt-5">
          <div className="min-w-0">
            <h2 className="text-lg font-semibold" style={{ color: 'var(--text-primary)' }}>
              {tr(lang, 'orgTitle')}
            </h2>
            <p className="text-xs mt-1" style={{ color: 'var(--text-secondary)' }}>
              {tr(lang, 'orgSubtitle')}
            </p>
          </div>
          <button
            type="button"
            className="ms-btn-ghost p-1.5 shrink-0 min-h-11 min-w-11 sm:min-h-0 sm:min-w-0"
            data-testid="org-close"
            aria-label={tr(lang, 'orgClose')}
            onClick={() => requestClose('button')}
          >
            <Icon name="x" size={18} />
          </button>
        </div>
        {confirmClose && (
          <div
            role="group"
            aria-label={tr(lang, 'orgCloseAsk')}
            data-testid="org-close-confirm"
            className="mx-4 sm:mx-6 mt-3 rounded-lg p-3 border text-xs space-y-2"
            style={{ background: 'var(--status-warn-soft)', borderColor: 'var(--status-warn)' }}
          >
            <div style={{ color: 'var(--text-primary)' }}>{tr(lang, 'orgCloseAsk')}</div>
            <div className="flex flex-wrap gap-2 justify-end">
              <button
                type="button"
                className={`ms-btn-ghost ${TOUCH}`}
                data-testid="org-close-stay"
                onClick={() => setConfirmClose(false)}
              >
                {tr(lang, 'orgCloseStay')}
              </button>
              <button
                type="button"
                className={`ms-btn-secondary ${TOUCH}`}
                data-testid="org-close-discard"
                onClick={onClose}
              >
                {tr(lang, 'orgCloseDiscard')}
              </button>
            </div>
          </div>
        )}
        <div
          role="tablist"
          aria-label={tr(lang, 'orgTitle')}
          className="flex gap-1 px-4 sm:px-6 mt-3 border-b"
          style={{ borderColor: 'var(--border-hairline)' }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
              e.preventDefault();
              const next: Tab = tab === 'wizard' ? 'history' : 'wizard';
              switchTab(next);
              document.getElementById(`org-tab-${next}`)?.focus();
            }
          }}
        >
          {tabBtn('wizard', 'org-tab-wizard', tr(lang, 'orgTabWizard'), true)}
          {tabBtn('history', 'org-tab-history', tr(lang, 'orgTabHistory'))}
        </div>
        <div
          id="org-tabpanel"
          role="tabpanel"
          aria-labelledby={`org-tab-${tab}`}
          className="flex-1 overflow-y-auto p-4 sm:p-6 space-y-4"
        >
          {tab === 'wizard' && (
            <ol className="flex flex-wrap gap-1.5" aria-label={tr(lang, 'orgSteps')}>
              {steps.map(({ n, key }) => (
                <li
                  key={n}
                  aria-current={step === n ? 'step' : undefined}
                  className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px]"
                  style={{
                    background: step === n ? 'var(--bg-active)' : 'var(--bg-subtle)',
                    color: step === n ? 'var(--accent)' : 'var(--text-muted)',
                  }}
                >
                  <span className="font-semibold">{n}</span>
                  {tr(lang, key)}
                </li>
              ))}
            </ol>
          )}
          {error && (
            <div
              role="alert"
              data-testid="org-error"
              className="rounded-lg px-3 py-2 text-xs break-words"
              style={{ background: 'var(--status-danger-soft)', color: 'var(--status-danger)' }}
            >
              {error}
            </div>
          )}
          {soft && (
            <SoftNotice kind="info" testId="org-soft">
              {soft}
            </SoftNotice>
          )}
          {notice && (
            <div
              data-testid="org-notice"
              className="rounded-lg px-3 py-2 text-xs break-words"
              style={{ background: 'var(--status-ok-soft)', color: 'var(--status-ok)' }}
            >
              {notice}
            </div>
          )}
          {tab === 'wizard' ? renderWizard() : renderHistory()}
        </div>
      </div>
    </div>
  );
};
