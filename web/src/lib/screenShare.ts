// Демонстрация экрана: состояние своего узла (общее для кнопки, плашки и приглашения), кадры и тексты.
import { useSyncExternalStore } from 'react';
import { ApiError, nodeApi, type Lang } from '../api';
import { errorText } from './humanError';
import { parseFrame, type RemoteFrame, type RemoteMonitor } from './remote';

export interface ShareStatus {
  /** Можно показывать свой экран: Windows и не детский профиль. */
  supported: boolean;
  monitors: RemoteMonitor[];
  sharing: { id: string; device_id: string; device_name: string; started_at: number; delivered: boolean; watching: boolean } | null;
  ended: { id: string; device_name: string; reason: string } | null;
  invites: { id: string; device_id: string; device_name: string }[];
}

const EMPTY: ShareStatus = { supported: false, monitors: [], sharing: null, ended: null, invites: [] };
const POLL_MS = 2500;

let current = EMPTY;
let text = JSON.stringify(EMPTY);
const listeners = new Set<() => void>();
let timer: number | null = null;
let asked = 0;

export async function refreshShareStatus(): Promise<void> {
  const mine = (asked += 1);
  try {
    const next: ShareStatus = await nodeApi('/api/screen-share/status');
    const json = JSON.stringify(next);
    // Ответ на более ранний вопрос не перетирает более поздний.
    if (mine !== asked || json === text) return;
    text = json;
    current = next;
    listeners.forEach((l) => l());
  } catch {
    // Узел недоступен или нужен вход: прежнее состояние остаётся до следующего опроса.
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (timer === null) {
    void refreshShareStatus();
    timer = window.setInterval(() => void refreshShareStatus(), POLL_MS);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && timer !== null) {
      window.clearInterval(timer);
      timer = null;
    }
  };
}

export const useShareStatus = (): ShareStatus => useSyncExternalStore(subscribe, () => current);

export async function fetchShareFrame(view: string, full: boolean, eco: boolean, signal: AbortSignal): Promise<RemoteFrame> {
  const path = `/api/screen-share/view/${view}/frame`;
  let res: Response;
  try {
    res = await fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ full, eco }),
      signal,
    });
  } catch (e: any) {
    if (e && e.name === 'AbortError') throw e;
    throw new ApiError(0, String(e?.message || ''), path);
  }
  if (!res.ok) {
    const data = await res.json().catch(() => null);
    throw new ApiError(res.status, data?.error || '', path, data?.code || '');
  }
  return parseFrame(await res.arrayBuffer());
}

export function shareErrorText(code: string, lang: Lang): string {
  const texts: Record<string, [string, string]> = {
    share_unsupported: ['Показывать свой экран пока можно только с компьютера на Windows.', 'Showing your screen works on Windows computers only for now.'],
    share_busy: ['Экран уже показывается. Сначала остановите тот показ.', 'The screen is already being shown. Stop that first.'],
    share_blocked: ['Это устройство отключено от семьи или заблокировано.', 'This device was removed from the family or is blocked.'],
    share_unreachable: ['Устройство не отвечает. Проверьте, что оно включено и в той же сети.', 'The device does not respond. Check it is on and in the same network.'],
    share_needs_ip: [
      'У того устройства в семье записано имя, а не адрес. Нужен его IP-адрес в домашней сети.',
      'That device is known by a name, not an address. Its home network IP address is needed.',
    ],
    share_not_home: ['Показ экрана работает только внутри домашней сети.', 'Screen showing only works inside the home network.'],
    share_screen: ['Экран этого компьютера сейчас недоступен.', 'This computer’s screen is not available now.'],
    share_banner: [
      'Не удалось показать предупреждение на этом экране, поэтому показ не начат.',
      'The on-screen warning could not be shown, so nothing was shared.',
    ],
    share_ended: ['Показ экрана закончен.', 'The screen showing has ended.'],
    share_refused: ['То устройство отклонило подключение. Проверьте, что оба в семье.', 'That device refused the connection. Check both are in the family.'],
  };
  const found = texts[code];
  return found ? found[lang === 'ru' ? 0 : 1] : '';
}

export function shareFailure(error: unknown, lang: Lang): string {
  const code = error instanceof ApiError ? error.code : '';
  return (code && shareErrorText(code, lang)) || errorText(error);
}

/** Что сказать показывающему, когда показ прекратился не по его кнопке. */
export function shareEndedText(reason: string, name: string, lang: Lang): string {
  const ru = lang === 'ru';
  const texts: Record<string, [string, string]> = {
    viewer: [`«${name}» закрыл просмотр. Показ закончен.`, `"${name}" closed the view. Showing has ended.`],
    declined: [`«${name}» сейчас не смотрит: приглашение отклонено.`, `"${name}" declined the invitation.`],
    no_answer: [`«${name}» не принял приглашение. Показ отменён.`, `"${name}" did not accept the invitation.`],
    lost: [`Связь с «${name}» пропала. Показ закончен.`, `The connection to "${name}" was lost.`],
    banner: ['Предупреждение на экране пропало, поэтому показ остановлен.', 'The on-screen warning disappeared, so showing was stopped.'],
    blocked: [`«${name}» отключён от семьи или заблокирован. Показ остановлен.`, `"${name}" was removed or blocked. Showing was stopped.`],
    child: ['Включён детский профиль: показ остановлен.', 'The child profile was turned on: showing was stopped.'],
    refused: [`«${name}» не принял приглашение: проверьте, что оба устройства в семье.`, `"${name}" refused the invitation: check both devices are in the family.`],
    unsupported: [`На «${name}» старая версия программы: обновите её.`, `"${name}" runs an older version: update it.`],
  };
  const found = texts[reason];
  return found ? found[ru ? 0 : 1] : '';
}
