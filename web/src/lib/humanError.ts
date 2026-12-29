// Мягкие сообщения об ошибках: пользователь не видит кодов, исключений и серверных англоязычных текстов.
// Технические подробности (код и текст сервера) идут только в console.debug и в журнал сбоев интерфейса,
// который показывается при включённых «Технических подробностях».
import { tr } from '../i18n';
import type { Lang } from '../types';

export type ErrorKind = 'info' | 'warn' | 'error';

export interface HumanError {
  title: string;
  hint?: string;
  kind: ErrorKind;
  retryable: boolean;
  /** Код и текст сервера для журнала; пользователю по умолчанию не показывается. */
  tech?: string;
}

/** Действие, во время которого случилась ошибка: определяет первую фразу («Не получилось сохранить»). */
export type ErrorContext =
  | 'save'
  | 'delete'
  | 'load'
  | 'send'
  | 'upload'
  | 'sync'
  | 'scan'
  | 'connect'
  | 'update'
  | 'share'
  | 'add'
  | 'install'
  | 'restore'
  | 'password'
  | 'join'
  | 'code'
  | 'generic';

const SETTINGS_KEY = 'multistation_dpp_settings_v1';

function readSettings(): { lang: Lang; tech: boolean } {
  try {
    const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(SETTINGS_KEY) : null;
    const s = raw ? JSON.parse(raw) : {};
    return { lang: s.lang === 'en' ? 'en' : 'ru', tech: !!s.showTechDetails };
  } catch {
    return { lang: 'ru', tech: false };
  }
}

/** Язык интерфейса и признак «показывать технические подробности» из сохранённых настроек. */
export const uiLang = (): Lang => readSettings().lang;
export const techDetailsOn = (): boolean => readSettings().tech;

/** Ошибка запроса к узлу. message всегда спокойная фраза на языке интерфейса, а не сырой текст сервера. */
export class ApiError extends Error {
  status: number;
  serverText: string;
  path: string;
  /** Машинный код ответа сервера (например not_author), если он есть. */
  code: string;
  constructor(status: number, serverText = '', path = '', code = '') {
    super(titleForStatus(status, uiLang()));
    this.name = 'ApiError';
    this.status = status;
    this.serverText = serverText;
    this.path = path;
    this.code = code;
  }
}

function titleForStatus(status: number, lang: Lang): string {
  if (status === 0) return tr(lang, 'msg_net_down');
  if (status === 401) return tr(lang, 'msg_login_again');
  if (status === 403) return tr(lang, 'msg_owner_only');
  if (status === 404) return tr(lang, 'msg_not_found');
  if (status === 409) return tr(lang, 'msg_conflict');
  if (status === 413) return tr(lang, 'msg_too_big');
  if (status === 429) return tr(lang, 'msg_too_often');
  if (status === 400 || status === 422) return tr(lang, 'msg_check_input');
  if (status >= 500) return tr(lang, 'msg_server');
  return tr(lang, 'msg_unknown');
}

/** Текст сервера можно показать только если он короткий, русский и не похож на технический. */
export function safeServerHint(text: string, lang: Lang): string | undefined {
  const t = (text || '').trim();
  if (!t || t.length > 140 || lang !== 'ru') return undefined;
  if (!/[а-яё]/i.test(t)) return undefined;
  if (/[{}<>\\]|::|0x[0-9a-f]+|https?:|exception|error|panic|sqlite|rusqlite|\bat \w+\./i.test(t)) return undefined;
  return t;
}

function isNetworkFailure(e: any): boolean {
  const name = String(e?.name || '');
  const msg = String(e?.message || '');
  return (
    name === 'TypeError' &&
    /failed to fetch|networkerror|load failed|network request failed|fetch failed|ERR_/i.test(msg)
  );
}

function isTimeout(e: any): boolean {
  const name = String(e?.name || '');
  return name === 'AbortError' || name === 'TimeoutError' || /timed? ?out/i.test(String(e?.message || ''));
}

function statusOf(e: any): number | null {
  if (e && typeof e === 'object') {
    if (typeof e.status === 'number') return e.status;
    if (e instanceof ApiError) return e.status;
  }
  return null;
}

function serverTextOf(e: any): string {
  if (!e) return '';
  if (e instanceof ApiError) return e.serverText;
  if (typeof e === 'string') return e;
  if (typeof e.serverText === 'string') return e.serverText;
  return String(e.message || '');
}

/** Ответ «действие только для владельца семьи / только взрослого» по коду или тексту сервера. */
function isOwnerOnly(e: any, raw: string): boolean {
  const code = codeOf(e);
  if (code === 'not_owner' || code === 'child_forbidden' || code === 'owner_only' || code === 'adult_only') return true;
  return /owner|only (an )?adult|child|только владел|только взросл|только для взросл/i.test(raw);
}

function codeOf(e: any): string {
  return e && typeof e === 'object' && typeof e.code === 'string' ? e.code : '';
}

/** Коды ошибок чатов: у каждого своя спокойная фраза (ключи chat_err_<код>) и тон. */
const CHAT_ERROR_CODES: Record<string, { kind: ErrorKind; retryable: boolean }> = {
  not_author: { kind: 'warn', retryable: false },
  not_owner: { kind: 'warn', retryable: false },
  child_forbidden: { kind: 'warn', retryable: false },
  adult_unconfirmed: { kind: 'warn', retryable: false },
  message_not_found: { kind: 'info', retryable: false },
  chat_not_found: { kind: 'info', retryable: false },
  message_deleted: { kind: 'info', retryable: false },
  chat_deleted: { kind: 'info', retryable: false },
  too_long: { kind: 'warn', retryable: false },
  empty: { kind: 'info', retryable: false },
  bad_attachment: { kind: 'warn', retryable: false },
  attachment_empty: { kind: 'warn', retryable: false },
  attachment_too_large: { kind: 'warn', retryable: false },
  attachment_not_found: { kind: 'warn', retryable: false },
  attachment_unavailable: { kind: 'info', retryable: true },
};

/** Коды путей до контактов (Tor, Yggdrasil, маршрут): фразы `route_err_<код>` и подсказки. */
const ROUTE_ERROR_CODES = new Set([
  'tor_disabled', 'tor_not_running', 'tor_bad_proxy', 'tor_unreachable', 'tor_onion_required', 'tor_file_too_big',
  'tor_bad_socks', 'tor_bad_dir', 'tor_bad_port', 'route_needs_tor', 'route_no_onion', 'route_no_ygg',
  'route_no_direct', 'route_no_hub', 'route_no_address', 'route_unknown', 'route_bad_address', 'ygg_not_found',
  'ygg_no_ipv6',
]);

function contextTitle(ctx: ErrorContext | undefined, lang: Lang): string | undefined {
  return ctx ? tr(lang, `msg_ctx_${ctx}`) : undefined;
}

/**
 * Превращает любую ошибку (ApiError, «Failed to fetch», таймаут, неизвестное) в спокойное сообщение.
 * Код и серверный текст пишутся только в console.debug.
 */
export function humanizeError(err: unknown, context?: ErrorContext, langOverride?: Lang): HumanError {
  const lang = langOverride || uiLang();
  const status = statusOf(err);
  const raw = serverTextOf(err);
  const ctxTitle = contextTitle(context, lang);

  let out: HumanError;
  if (isTimeout(err)) {
    out = { title: tr(lang, 'msg_timeout'), hint: tr(lang, 'msg_timeout_hint'), kind: 'warn', retryable: true };
  } else if (status === 0 || (status === null && isNetworkFailure(err))) {
    out = { title: tr(lang, 'msg_net_down'), hint: tr(lang, 'msg_net_down_hint'), kind: 'warn', retryable: true };
  } else if (codeOf(err) === 'protected_target') {
    // Защищённая системная цель: спокойный отказ без повтора, ничего не менялось.
    out = { title: tr(lang, 'msg_protected_target'), kind: 'warn', retryable: false };
  } else if (ROUTE_ERROR_CODES.has(codeOf(err))) {
    const code = codeOf(err);
    out = { title: tr(lang, `route_err_${code}`), hint: tr(lang, `route_err_${code}_hint`), kind: 'warn', retryable: false };
  } else if (CHAT_ERROR_CODES[codeOf(err)]) {
    const code = codeOf(err);
    // «Можно удалить только у себя» уместно лишь при удалении в чате: код child_forbidden приходит и от
    // настроек, копий, сети и файлов.
    const chatDelete = context === 'delete' && /^\/api\/(chats|messages)\//.test(String((err as any)?.path || ''));
    out = {
      title: tr(lang, `chat_err_${code}`),
      // «Для чужого сообщения доступно «Удалить у меня»» уместно только при ошибке удаления, но не правки.
      hint:
        tr(lang, `chat_err_${code}_hint`) === `chat_err_${code}_hint` ||
        (code === 'not_author' && context !== 'delete') ||
        (code === 'child_forbidden' && !chatDelete)
          ? undefined
          : tr(lang, `chat_err_${code}_hint`),
      kind: CHAT_ERROR_CODES[code].kind,
      retryable: CHAT_ERROR_CODES[code].retryable,
    };
  } else if ((status === 401 || status === 403) && isOwnerOnly(err, raw)) {
    // 403 «только владелец» не про пароль: говорим, что действие доступно владельцу семьи.
    out = { title: tr(lang, 'msg_owner_only'), hint: tr(lang, 'msg_owner_only_hint'), kind: 'warn', retryable: false };
  } else if ((context === 'password' || context === 'code') && (status === 401 || status === 403)) {
    out = {
      title: tr(lang, context === 'password' ? 'msg_wrong_password' : 'msg_wrong_code'),
      hint: tr(lang, context === 'password' ? 'msg_wrong_password_hint' : 'msg_wrong_code_hint'),
      kind: 'warn',
      retryable: false,
    };
  } else if (context === 'join' && (status === 400 || status === 403 || status === 404 || status === 409)) {
    out = { title: tr(lang, 'msg_join_bad'), hint: tr(lang, 'msg_join_bad_hint'), kind: 'warn', retryable: false };
  } else if (status === 400 || status === 422) {
    const hint = safeServerHint(raw, lang);
    out = {
      title: ctxTitle || tr(lang, 'msg_check_input'),
      hint: ctxTitle ? hint || tr(lang, 'msg_check_input') : hint,
      kind: 'warn',
      retryable: false,
    };
  } else if (status === 401) {
    out = { title: tr(lang, 'msg_login_again'), hint: tr(lang, 'msg_login_again_hint'), kind: 'warn', retryable: false };
  } else if (status === 403) {
    out = { title: tr(lang, 'msg_owner_only'), hint: tr(lang, 'msg_owner_only_hint'), kind: 'warn', retryable: false };
  } else if (status === 404) {
    out = { title: tr(lang, 'msg_not_found'), hint: tr(lang, 'msg_not_found_hint'), kind: 'info', retryable: false };
  } else if (status === 409) {
    out = { title: tr(lang, 'msg_conflict'), hint: tr(lang, 'msg_conflict_hint'), kind: 'info', retryable: false };
  } else if (status === 413) {
    out = { title: tr(lang, 'msg_too_big'), hint: tr(lang, 'msg_too_big_hint'), kind: 'warn', retryable: false };
  } else if (status === 429) {
    out = { title: tr(lang, 'msg_too_often'), hint: tr(lang, 'msg_too_often_hint'), kind: 'warn', retryable: true };
  } else if (status !== null && status >= 500) {
    out = {
      title: ctxTitle || tr(lang, 'msg_server'),
      hint: ctxTitle ? tr(lang, 'msg_server') + '. ' + tr(lang, 'msg_server_hint') : tr(lang, 'msg_server_hint'),
      kind: 'error',
      retryable: true,
    };
  } else {
    // Неизвестная ошибка без кода: показываем только действие, без текста исключения.
    out = {
      title: ctxTitle || tr(lang, 'msg_unknown'),
      hint: tr(lang, 'msg_unknown_hint'),
      kind: 'warn',
      retryable: true,
    };
  }

  const tech = [status !== null ? `HTTP ${status}` : '', codeOf(err), raw && raw !== out.title ? raw : ''].filter(Boolean).join(': ');
  if (tech) out.tech = tech;
  recordTech(context, tech || String((err as any)?.name || 'error'));
  return out;
}

/** Одна строка для тоста или локального сообщения: заголовок и подсказка. */
export function errorText(err: unknown, context?: ErrorContext): string {
  const h = humanizeError(err, context);
  return composeText(h);
}

export function composeText(h: HumanError): string {
  const base = h.hint ? `${h.title}. ${h.hint}` : h.title;
  // Подробности показываются только если пользователь сам включил технические детали.
  return techDetailsOn() && h.tech ? `${base} (${h.tech})` : base;
}

// ---------- журнал сбоев интерфейса (для «Помощи/журнала» при showTechDetails) ----------

export interface TechRecord {
  at: number;
  context: string;
  detail: string;
}

let TECH_LOG: TechRecord[] = [];
const TECH_LOG_MAX = 50;
const techListeners = new Set<() => void>();

function recordTech(context: string | undefined, detail: string) {
  // Новый массив при каждой записи: так на него можно подписаться через useSyncExternalStore.
  TECH_LOG = [{ at: Date.now(), context: context || '', detail }, ...TECH_LOG].slice(0, TECH_LOG_MAX);
  try {
    console.debug('[multistation]', context || 'error', detail);
  } catch {
    // консоль недоступна
  }
  techListeners.forEach((fn) => fn());
}

export function getTechLog(): TechRecord[] {
  return TECH_LOG;
}

export function subscribeTechLog(fn: () => void): () => void {
  techListeners.add(fn);
  return () => techListeners.delete(fn);
}
