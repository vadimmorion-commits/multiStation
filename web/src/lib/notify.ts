// Единый канал уведомлений: тосты (всплывающие подсказки) и центр уведомлений под колокольчиком.
// Компоненты вызывают notifyError(err, 'save') вместо показа сырого текста ошибки.
import { useSyncExternalStore } from 'react';
import { nodeApi } from '../api';
import { composeText, humanizeError, ErrorContext, HumanError } from './humanError';

export type ToastKind = 'success' | 'info' | 'warn' | 'error';

export interface ToastOptions {
  /** Фоновое уведомление: в режиме «Не беспокоить» не показывается всплывающим тостом (остаётся в колокольчике). */
  quiet?: boolean;
}

type ToastListener = (msg: string, kind: ToastKind, opts?: ToastOptions) => void;
const toastListeners = new Set<ToastListener>();

export function onToast(fn: ToastListener): () => void {
  toastListeners.add(fn);
  return () => toastListeners.delete(fn);
}

export function pushToast(msg: string, kind: ToastKind = 'info', opts?: ToastOptions): void {
  toastListeners.forEach((fn) => fn(msg, kind, opts));
}

/** Спокойное сообщение об ошибке: без кодов и английских серверных текстов. */
export function notifyHuman(h: HumanError): void {
  pushToast(composeText(h), h.kind);
}

export function notifyError(err: unknown, context?: ErrorContext): void {
  notifyHuman(humanizeError(err, context));
}

// ---------- центр уведомлений (колокольчик) ----------
// Источники: шина узла (/api/notifications: правила «тихо», тихие часы, типы) и локальные уведомления приложения
// на случай, когда узел не отвечает. В колокольчике они показываются одним списком.

export interface Notice {
  id: string;
  at: number;
  kind: 'info' | 'warn';
  text: string;
  hint?: string;
  /** Устройство, к которому относится уведомление. */
  deviceId?: string;
  /** Уведомление пришло с узла (его можно отметить прочитанным там). */
  server?: boolean;
  read?: boolean;
}

const NOTICES_KEY = 'ms_notices_v1';
const SEEN_KEY = 'ms_notices_seen_v1';
const CLEARED_KEY = 'ms_notices_cleared_v1';
const MAX_NOTICES = 30;

function loadNotices(): Notice[] {
  try {
    const raw = localStorage.getItem(NOTICES_KEY);
    const list = raw ? JSON.parse(raw) : [];
    return Array.isArray(list) ? list.slice(0, MAX_NOTICES) : [];
  } catch {
    return [];
  }
}

function loadNum(key: string): number {
  try {
    return Number(localStorage.getItem(key)) || 0;
  } catch {
    return 0;
  }
}

let localNotices: Notice[] = loadNotices();
let serverNotices: Notice[] = [];
let seenAt = loadNum(SEEN_KEY);
let clearedAt = loadNum(CLEARED_KEY);
let snapshot = build();
const noticeListeners = new Set<() => void>();

function build(): { notices: Notice[]; unread: number } {
  const all = [...localNotices, ...serverNotices]
    .filter((n) => n.at > clearedAt)
    .sort((a, b) => b.at - a.at)
    .slice(0, MAX_NOTICES);
  const unread = all.filter((n) => (n.server ? !n.read : n.at > seenAt)).length;
  return { notices: all, unread };
}

function commit() {
  snapshot = build();
  try {
    localStorage.setItem(NOTICES_KEY, JSON.stringify(localNotices));
    localStorage.setItem(SEEN_KEY, String(seenAt));
    localStorage.setItem(CLEARED_KEY, String(clearedAt));
  } catch {
    // хранилище недоступно: уведомления живут до перезагрузки страницы
  }
  noticeListeners.forEach((fn) => fn());
}

/** Локальное уведомление (запасной путь, если узел недоступен). */
export function addNotice(n: Omit<Notice, 'id' | 'at'> & { at?: number }): void {
  const at = n.at ?? Date.now();
  localNotices = [{ ...n, id: `${at}-${Math.random().toString(36).slice(2, 7)}`, at }, ...localNotices].slice(0, MAX_NOTICES);
  commit();
}

// Рекомендации по программе (выключены по умолчанию): отдельный список в колокольчике, без счётчика и всплываний.
let tips: string[] = [];
const tipListeners = new Set<() => void>();

function setTips(list: string[]) {
  if (list.join() === tips.join()) return;
  tips = list;
  tipListeners.forEach((fn) => fn());
}

export async function refreshTips(): Promise<void> {
  try {
    const r = await nodeApi('/api/tips');
    setTips(Array.isArray(r?.tips) ? r.tips : []);
  } catch {
    // узел недоступен или сессия закрыта
  }
}

export function dismissTip(id: string): void {
  setTips(tips.filter((t) => t !== id));
  void nodeApi('/api/tips', 'POST', { dismiss: id }).catch(() => {});
}

export function useTips(): string[] {
  return useSyncExternalStore(
    (fn) => {
      tipListeners.add(fn);
      return () => tipListeners.delete(fn);
    },
    () => tips,
    () => tips,
  );
}

/** Забирает список уведомлений с узла. Любой сбой (узел недоступен, сессия закрыта) молча игнорируется. */
export async function refreshServerNotices(): Promise<boolean> {
  try {
    const r = await nodeApi('/api/notifications');
    serverNotices = ((r && r.notifications) || r?.items || []).map((x: any): Notice => ({
      id: String(x.notification_id),
      at: Date.parse(x.created_at) || Date.now(),
      kind: x.kind === 'security' ? 'warn' : 'info',
      text: String(x.title || ''),
      hint: x.body ? String(x.body) : undefined,
      deviceId: x.kind === 'devices' && x.entity_id ? String(x.entity_id) : undefined,
      server: true,
      read: !!x.read_at,
    }));
    commit();
    return true;
  } catch {
    return false;
  }
}

/**
 * Отправляет событие в шину узла: правила «не беспокоить» и тихие часы действуют и на него.
 * Возвращает true, если уведомление нужно показать (доставлено или узел недоступен и сохранено локально).
 */
export async function emitNotice(
  kind: 'devices' | 'messages' | 'files' | 'backups' | 'security',
  text: string,
  hint: string | undefined,
  level: 'info' | 'warn',
  entityId?: string,
): Promise<boolean> {
  try {
    const r = await nodeApi('/api/notifications/emit', 'POST', { kind, title: text, body: hint || '', entity_id: entityId || null });
    if (r && r.delivered === false) return false;
    await refreshServerNotices();
    return true;
  } catch {
    addNotice({ kind: level, text, hint, deviceId: entityId });
    return true;
  }
}

/** Пользователь открыл колокольчик: всё текущее считается увиденным (на узле тоже). */
export function markNoticesSeen(): void {
  const newest = snapshot.notices[0]?.at ?? 0;
  if (newest > seenAt) seenAt = newest;
  const hadServerUnread = serverNotices.some((n) => !n.read);
  serverNotices = serverNotices.map((n) => ({ ...n, read: true }));
  commit();
  if (hadServerUnread) void nodeApi('/api/notifications/read-all', 'POST', {}).catch(() => {});
}

export function clearNotices(): void {
  clearedAt = Date.now();
  localNotices = [];
  commit();
  void nodeApi('/api/notifications/read-all', 'POST', {}).catch(() => {});
}

function subscribeNotices(fn: () => void): () => void {
  noticeListeners.add(fn);
  return () => noticeListeners.delete(fn);
}

export function useNotices(): { notices: Notice[]; unread: number } {
  return useSyncExternalStore(subscribeNotices, () => snapshot, () => snapshot);
}
