// «Устройство давно не синхронизировалось / синхронизируется снова»: одно спокойное уведомление на каждое изменение состояния.
// Состояние хранится в памяти и в localStorage, поэтому после перезагрузки страницы уведомления не повторяются.
import { useEffect } from 'react';
import { displayName, FamilyDevice, ONLINE_WINDOW_MS, reachOf, useFamily } from './family';
import { emitNotice, pushToast } from './notify';
import { tr } from '../i18n';
import type { Lang } from '../types';

/** Тот же порог, что в карточках семьи (family.ts): дольше без успешной синхронизации — «давно не синхронизировалось». */
export const OFFLINE_AFTER_MS = ONLINE_WINDOW_MS;
/** Не чаще одного уведомления по одному устройству за это время (защита от «дребезга» на границе порога). */
export const MIN_GAP_MS = 5 * 60 * 1000;

const STORE_KEY = 'ms_device_presence_v1';

type PresenceState = 'online' | 'offline';
interface Stored {
  state: PresenceState;
  /** Когда по этому устройству в последний раз показывали уведомление. */
  notifiedAt: number;
}
export type PresenceStore = Record<string, Stored>;

export interface PresenceEvent {
  id: string;
  name: string;
  state: PresenceState;
}

export function loadPresence(): PresenceStore {
  try {
    const raw = localStorage.getItem(STORE_KEY);
    const v = raw ? JSON.parse(raw) : {};
    return v && typeof v === 'object' ? v : {};
  } catch {
    return {};
  }
}

function savePresence(s: PresenceStore) {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(s));
  } catch {
    // хранилище недоступно
  }
}

/** Состояние устройства по времени последней синхронизации; null, если сказать нечего (синхронизаций ещё не было). */
export function presenceOf(d: FamilyDevice, now = Date.now()): PresenceState | null {
  // Та же логика, что в карточках семьи: ошибка последней синхронизации тоже считается «нет связи».
  const r = reachOf(d, now);
  if (r === 'online') return 'online';
  if (r === 'error' || r === 'stale') return 'offline';
  return null;
}

/**
 * Сравнивает текущее состояние устройств с сохранённым и возвращает события (не больше одного на устройство).
 * Чистая функция: хранилище передаётся и обновляется снаружи.
 */
export function diffPresence(
  devices: FamilyDevice[],
  store: PresenceStore,
  now = Date.now(),
): { events: PresenceEvent[]; store: PresenceStore } {
  const next: PresenceStore = { ...store };
  const events: PresenceEvent[] = [];
  for (const d of devices) {
    if (d.isMe || d.status !== 'active') continue;
    const cur = presenceOf(d, now);
    if (!cur) continue;
    const prev = next[d.id];
    if (!prev) {
      // Первое наблюдение: запоминаем без уведомления.
      next[d.id] = { state: cur, notifiedAt: 0 };
      continue;
    }
    if (prev.state === cur) continue;
    // Слишком рано после прошлого уведомления: оставляем прежнее состояние, проверим на следующем опросе.
    if (now - prev.notifiedAt < MIN_GAP_MS) continue;
    next[d.id] = { state: cur, notifiedAt: now };
    events.push({ id: d.id, name: displayName(d), state: cur });
  }
  return { events, store: next };
}

export function presenceMessage(ev: PresenceEvent, lang: Lang): { text: string; hint?: string } {
  const name = ev.name;
  if (ev.state === 'offline') {
    return {
      text: tr(lang, 'msg_device_offline').replace('{name}', name),
      hint: tr(lang, 'msg_device_offline_hint'),
    };
  }
  return { text: tr(lang, 'msg_device_online').replace('{name}', name) };
}

/** Следит за устройствами семьи в фоне и сообщает о выходе из сети и возвращении. Ошибки опроса молча пропускаются. */
export function useDevicePresence(lang: Lang, pollMs = 30000): void {
  const { state } = useFamily(pollMs);
  useEffect(() => {
    if (!state.loaded || state.failed) return;
    const { events, store } = diffPresence(state.devices, loadPresence());
    savePresence(store);
    for (const ev of events) {
      const m = presenceMessage(ev, lang);
      const kind = ev.state === 'offline' ? 'warn' : 'info';
      // Событие идёт через шину узла: режим «тихо», тихие часы и типы уведомлений действуют и на него.
      void emitNotice('devices', m.text, m.hint, kind, ev.id).then((show) => {
        if (show) pushToast(m.hint ? `${m.text}. ${m.hint}` : m.text, kind, { quiet: true });
      });
    }
  }, [state, lang]);
}
