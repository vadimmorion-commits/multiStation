// Удалённое управление экраном: запросы к своему узлу (на управляемый компьютер окно напрямую не ходит),
// разбор пакета кадра и тексты отказов.
import { ApiError, nodeApi, type Lang } from '../api';
import { errorText } from './humanError';

export interface RemoteJournalItem {
  device_id: string;
  device_name: string;
  started_at: number;
  ended_at: number | null;
  seconds: number | null;
  reason: string | null;
  /** Сеанс шёл через интернет. */
  internet: boolean;
  /** Что открывали: экран или файлы (файлы — только через интернет). */
  kind: 'screen' | 'files';
}

/** Связь через интернет на этом устройстве: управление экраном и файлы. */
export interface RemoteInternetStatus {
  supported: boolean;
  enabled: boolean;
  /** Файлы (проводник) через интернет: отдельный выключатель. */
  files: boolean;
  /** Свой сервер-посредник; пусто — общие серверы. */
  relay: string;
  default_relays: string[];
  /** Принимает ли это устройство подключения из интернета. */
  accepting: boolean;
  running: boolean;
  /** С каким посредником есть связь. */
  connected_relay: string | null;
  problem: string | null;
}

/** Каким путём идёт сеанс: дома, через интернет напрямую или через посредника. */
export type RemotePath = 'home' | 'direct' | 'relay' | 'unknown';

export interface RemoteStatus {
  /** Умеет показывать свой экран (Windows и Android). */
  supported: boolean;
  /** Это телефон: чего не хватает, чтобы принять управление (`null` — всё есть). Отсутствует на компьютере. */
  phone?: { missing: string | null } | null;
  /** Умеет подключаться к чужому экрану (Windows и Android). */
  control: boolean;
  /** Можно запоминать пароль доступа (только Windows). */
  remember: boolean;
  enabled: boolean;
  has_password: boolean;
  session: { device_id: string; device_name: string; started_at: number; waiting?: boolean; internet: boolean } | null;
  journal: RemoteJournalItem[];
  /** Устройства, пароль которых сохранён на этом компьютере. */
  saved: string[];
  internet: RemoteInternetStatus;
}

export interface RemoteMonitor {
  w: number;
  h: number;
  primary: boolean;
}

export interface RemoteView {
  view: string;
  device_name: string;
  monitors: RemoteMonitor[];
  monitor: number;
  /** Подключились через интернет, а не в домашней сети. */
  internet: boolean;
  /** Управляемый — телефон. */
  phone?: boolean;
  /** На телефоне ещё должны подтвердить. */
  confirm?: boolean;
}

export type RemoteConnectReply =
  | ({ ok: true; remembered: boolean } & RemoteView)
  | { ok: false; error: string; retry_after: number };

export type RemoteInput =
  | { t: 'move'; x: number; y: number }
  | { t: 'button'; b: 'left' | 'right' | 'middle' | 'back' | 'forward'; down: boolean; x: number; y: number }
  | { t: 'wheel'; dx: number; dy: number }
  | { t: 'key'; code: string; down: boolean }
  | { t: 'text'; text: string }
  | { t: 'release' };

export interface RemoteFrame {
  w: number;
  h: number;
  monitor: number;
  full: boolean;
  /** `false` — экран управляемого сейчас не снять (блокировка, запрос прав администратора). */
  available: boolean;
  /** На телефоне ещё не подтвердили. */
  waiting: boolean;
  tiles: { x: number; y: number; w: number; h: number; data: Uint8Array<ArrayBuffer> }[];
}

/** По такому коду сеанса на той стороне больше нет. */
export const sessionOver = (error: unknown): boolean =>
  error instanceof ApiError && ['remote_ended', 'remote_declined', 'remote_idle'].includes(error.code);

export const fetchRemoteStatus = (): Promise<RemoteStatus> => nodeApi('/api/remote/status');

/** Пакет кадра: 4 байта длины заголовка (LE), заголовок JSON, затем плитки JPEG подряд. */
export function parseFrame(buffer: ArrayBuffer): RemoteFrame {
  const head = new DataView(buffer).getUint32(0, true);
  const json = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, head)));
  let offset = 4 + head;
  const tiles = (json.tiles as number[][]).map(([x, y, w, h, length]) => {
    const data = new Uint8Array(buffer, offset, length);
    offset += length;
    return { x, y, w, h, data };
  });
  return { w: json.w, h: json.h, monitor: json.monitor, full: !!json.full, available: !!json.available, waiting: !!json.waiting, tiles };
}

export async function fetchFrame(view: string, full: boolean, monitor: number, eco: boolean, signal: AbortSignal): Promise<RemoteFrame> {
  const path = `/api/remote/view/${view}/frame`;
  let res: Response;
  try {
    res = await fetch(path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ full, monitor, eco }),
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

/** Что показать человеку по коду отказа. */
export function remoteErrorText(code: string, retryAfter: number, lang: Lang): string {
  const ru = lang === 'ru';
  const wait = retryAfter > 90 ? `${Math.ceil(retryAfter / 60)} ${ru ? 'мин' : 'min'}` : `${retryAfter} ${ru ? 'с' : 's'}`;
  const texts: Record<string, [string, string]> = {
    remote_off: ['На том компьютере управление не разрешено.', 'Remote control is not allowed on that computer.'],
    remote_password_wrong: [`Неверный пароль. Следующая попытка через ${wait}.`, `Wrong password. Try again in ${wait}.`],
    remote_wait: [`Подождите ${wait} перед следующей попыткой.`, `Wait ${wait} before trying again.`],
    remote_locked: [
      `Слишком много неверных паролей. Вход закрыт, попробуйте через ${wait}.`,
      `Too many wrong passwords. Sign-in is closed, try again in ${wait}.`,
    ],
    remote_password_needed: ['Введите пароль доступа.', 'Enter the access password.'],
    remote_child: ['Из детского профиля управлять другими компьютерами нельзя.', 'A child profile cannot control other computers.'],
    remote_blocked: ['Тот компьютер заблокировал это устройство.', 'That computer has blocked this device.'],
    remote_not_home: [
      'Это устройство не в домашней сети. Чтобы управлять им отсюда, включите на обоих устройствах управление экраном через интернет: «Настройки» → «Безопасность».',
      'That device is not on the home network. To control it from here, turn on screen control over the internet on both devices: Settings → Security.',
    ],
    remote_internet_unreachable: [
      'Не удалось связаться через интернет. Проверьте, что то устройство включено, программа на нём запущена, и там разрешены и управление этим устройством, и управление экраном через интернет.',
      'Could not connect over the internet. Check that the device is on with the app running, and that both remote control and screen control over the internet are allowed there.',
    ],
    remote_internet_off: ['Управление экраном через интернет на этом устройстве выключено.', 'Screen control over the internet is off on this device.'],
    remote_internet_off_there: ['На том устройстве управление экраном через интернет выключено.', 'Screen control over the internet is off on that device.'],
    remote_internet_failed: ['Не удалось запустить связь через интернет на этом устройстве.', 'The internet link could not start on this device.'],
    remote_internet_unsupported: ['На этом устройстве управление через интернет не работает.', 'Control over the internet does not work on this device.'],
    remote_relay_bad: ['Нужен адрес вида https://имя-сервера, без пути и пароля.', 'Enter an address like https://server-name, without a path or password.'],
    remote_needs_ip: [
      'У того устройства в семье записано имя, а не адрес. Для управления нужен его IP-адрес в домашней сети.',
      'That device is known by a name, not an address. Remote control needs its home network IP address.',
    ],
    remote_unreachable: ['Компьютер не отвечает. Проверьте, что он включён и в той же сети. Не из дома — включите на обоих устройствах управление экраном через интернет.', 'The computer does not respond. Check it is on and in the same network. Away from home, turn on screen control over the internet on both devices.'],
    remote_unsupported: [
      'То устройство этого не умеет: нужны Windows или Android и свежая версия программы.',
      'That device cannot do this: it needs Windows or Android and an up to date version.',
    ],
    remote_unsupported_here: ['Пока только Windows.', 'Windows only for now.'],
    remote_busy: ['Тем компьютером уже управляют.', 'Someone is already controlling that computer.'],
    remote_banner: [
      'Тот компьютер не смог показать предупреждение на экране, поэтому сеанс не начат. Возможно, там никто не вошёл в систему.',
      'That computer could not show the on-screen warning, so the session was not started. Perhaps nobody is signed in there.',
    ],
    remote_screen: ['Экран того компьютера сейчас недоступен.', 'The screen of that computer is not available now.'],
    remote_refused: ['Тот компьютер отклонил подключение. Проверьте, что оба устройства в семье.', 'That computer refused the connection. Check both devices are in the family.'],
    remote_handshake: ['Не удалось договориться о защищённом соединении. Попробуйте ещё раз.', 'Could not set up a secure connection. Try again.'],
    remote_ended: ['Сеанс завершён.', 'The session has ended.'],
    remote_declined: [
      'На телефоне не разрешили: отклонили или не ответили.',
      'It was not allowed on the phone: declined or not answered.',
    ],
    remote_idle: [
      'Сеанс завершён: 10 минут не было ни одного действия, и телефон закрыл его сам. Подключитесь снова.',
      'The session has ended: there were no actions for 10 minutes, so the phone closed it. Connect again.',
    ],
    remote_declined_wait: [
      `На телефоне дважды не разрешили. Новый запрос — через ${wait}.`,
      `The phone refused twice. A new request is possible in ${wait}.`,
    ],
    remote_input_off: [
      'На том телефоне не включена служба ввода MultiStation («Специальные возможности»). Включить её можно только на самом телефоне.',
      'The MultiStation accessibility service is off on that phone. It can only be turned on at the phone itself.',
    ],
    remote_notify_off: [
      'На том телефоне выключены уведомления MultiStation: спросить разрешения и показать «Отключить» нечем.',
      'MultiStation notifications are off on that phone: there is no way to ask and to show “Disconnect”.',
    ],
    remote_password_short: ['Пароль доступа — не короче 8 символов.', 'The access password needs at least 8 characters.'],
    remote_password_reused: [
      'Придумайте отдельный пароль: не такой, как пароль программы или родителя.',
      'Choose a separate password, not the app or parent password.',
    ],
  };
  const text = texts[code];
  return text ? text[ru ? 0 : 1] : '';
}

export function remoteFailure(error: unknown, lang: Lang): string {
  const code = error instanceof ApiError ? error.code : '';
  return (code && remoteErrorText(code, 0, lang)) || errorText(error);
}

/** Причина конца сеанса для журнала. */
export function endReasonText(reason: string | null, lang: Lang, kind: 'screen' | 'files' = 'screen'): string {
  const texts: Record<string, [string, string]> = {
    controller: ['отключился сам', 'disconnected by the controller'],
    local: ['отключили на этом компьютере', 'disconnected on this computer'],
    disabled: ['управление выключили', 'remote control was turned off'],
    password: ['сменили пароль доступа', 'the access password was changed'],
    blocked: ['устройство заблокировано или отключено от семьи', 'the device was blocked or removed from the family'],
    internet: ['управление через интернет выключили', 'control over the internet was turned off'],
    lost: ['пропала связь', 'connection lost'],
    banner: ['не удалось показать предупреждение на экране', 'the on-screen warning could not be shown'],
    shutdown: ['программа закрылась', 'the app was closed'],
    replaced: ['переподключение', 'reconnected'],
    interrupted: ['прерван: программа была остановлена', 'interrupted: the app was stopped'],
    capture: ['телефон прекратил передачу экрана', 'the phone stopped sharing the screen'],
    declined: ['отклонили на телефоне', 'declined on the phone'],
    unanswered: ['не подтвердили на телефоне', 'not confirmed on the phone'],
    idle: ['10 минут не было действий', 'no actions for 10 minutes'],
  };
  if (kind === 'files') {
    texts.idle = ['15 минут не обращались к файлам', 'files were not used for 15 minutes'];
    texts.internet = ['файлы через интернет выключили', 'files over the internet were turned off'];
    if (!reason) return lang === 'ru' ? 'доступ открыт' : 'access is open';
  }
  if (!reason) return lang === 'ru' ? 'идёт' : 'in progress';
  const text = texts[reason];
  return text ? text[lang === 'ru' ? 0 : 1] : reason;
}
