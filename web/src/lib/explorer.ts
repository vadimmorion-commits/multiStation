// Проводник по локальной сети и, если разрешили, через интернет: запросы к своему узлу и тексты отказов. Все запреты действуют в узле
// (src/explorer/), окно только показывает.
import { nodeApi } from '../api';
import { ApiError } from './humanError';

export interface ExplorerDevice {
  device_id: string;
  name: string;
  has_address?: boolean;
}

/** Как идёт связь с устройством; `unknown` — через интернет, путь ещё выясняется. */
export type Link = 'local' | 'home' | 'direct' | 'relay' | 'unknown';

export interface Root {
  id: string;
  name: string;
  kind: 'drive' | 'photos' | 'camera' | 'documents' | 'downloads' | 'desktop' | 'home' | 'folder' | 'share';
  write: boolean;
  replace: boolean;
  trash: boolean;
}

export interface Entry {
  name: string;
  dir: boolean;
  size: number;
  mtime: number;
  link?: boolean;
}

export interface Listing {
  entries: Entry[];
  truncated: boolean;
  free: number | null;
}

export interface Place {
  device: string;
  root: string;
  parts: string[];
}

export interface Transfer {
  from: Place;
  to: Place;
  names: string[];
  move: boolean;
  conflicts?: 'skip' | 'overwrite' | 'rename';
}

export interface Plan {
  files: number;
  folders: number;
  bytes: number;
  conflicts: string[];
  conflicts_total: number;
  free: number | null;
  links: number;
  can_replace: boolean;
  link: Link;
}

export interface Problem {
  path: string;
  code: string;
}

export interface Job {
  id: string;
  move: boolean;
  from: string;
  to: string;
  state: 'running' | 'done' | 'failed' | 'cancelled';
  files_total: number;
  files_done: number;
  bytes_total: number;
  bytes_done: number;
  current: string;
  link: Link | '';
  /** Байт в секунду. */
  speed: number;
  /** Связь через интернет пропала, программа ждёт её. */
  waiting: boolean;
  skipped: number;
  problems: Problem[];
  problems_total: number;
  error: string | null;
}

export interface AccessDevice {
  device_id: string;
  name: string;
  child: boolean;
  own: boolean;
}

export interface Share {
  id: string;
  name: string;
  path: string;
  everyone: boolean;
  devices: string[];
  write: boolean;
  available: boolean;
}

export interface AccessConfig {
  devices: AccessDevice[];
  shares: Share[];
}

export type ShareChange = Pick<Share, 'everyone' | 'devices' | 'write'> & {
  id?: string;
  place?: { root: string; parts: string[] };
};

export const fetchDevices = (): Promise<{ me: ExplorerDevice; devices: ExplorerDevice[] }> =>
  nodeApi('/api/explorer/devices');
export const fetchRoots = (device: string): Promise<{ access: 'full' | 'shares' | 'none'; roots: Root[]; link: Link }> =>
  nodeApi('/api/explorer/roots', 'POST', { device });
export const fetchListing = (place: Place): Promise<Listing> => nodeApi('/api/explorer/list', 'POST', place);
/** Картинка файла для значка: байты миниатюры или самого файла. */
export async function fetchThumb(place: Place, signal?: AbortSignal): Promise<Blob> {
  const res = await fetch('/api/explorer/thumb', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(place),
    signal,
  });
  if (!res.ok) throw new ApiError(res.status, '', '/api/explorer/thumb');
  return res.blob();
}
/** Ввести пароль доступа другого устройства (нужен только через интернет). */
export const unlockDevice = (device: string, password: string, remember: boolean): Promise<{ ok: boolean; error: string; retry_after: number }> =>
  nodeApi('/api/explorer/unlock', 'POST', { device, password, remember });
export const makeFolder = (place: Place) => nodeApi('/api/explorer/mkdir', 'POST', place);
export const fetchPlan = (t: Transfer): Promise<Plan> => nodeApi('/api/explorer/plan', 'POST', t);
export const startCopy = (t: Transfer): Promise<{ id: string }> => nodeApi('/api/explorer/copy', 'POST', t);
export const fetchJobs = (): Promise<{ jobs: Job[] }> => nodeApi('/api/explorer/jobs');
export const cancelJob = (id: string) => nodeApi(`/api/explorer/jobs/${encodeURIComponent(id)}/cancel`, 'POST', {});
export const trashItems = (place: Place, names: string[]): Promise<{ removed: number; problems: Problem[] }> =>
  nodeApi('/api/explorer/trash', 'POST', { ...place, names });
export const fetchAccess = (): Promise<AccessConfig> => nodeApi('/api/explorer/access');
export const saveAccess = (body: {
  own: string[];
  shares: ShareChange[];
  password?: string;
  totp_code?: string;
  recovery_code?: string;
}): Promise<AccessConfig> => nodeApi('/api/explorer/access', 'PUT', body);

const REASONS: Record<string, [string, string]> = {
  explorer_bad_name: ['Такое имя использовать нельзя', 'This name cannot be used'],
  explorer_busy: ['Файл или устройство заняты, попробуйте ещё раз', 'The file or device is busy, try again'],
  explorer_changed: ['Файл изменился во время копирования', 'The file changed while being copied'],
  explorer_child: ['Детскому устройству файлы не открываются', 'Files are not opened to a child device'],
  explorer_denied: ['Это место закрыто', 'This place is closed'],
  explorer_exists: ['Такое имя уже есть', 'This name already exists'],
  explorer_internet_closed: [
    'Связь закрыло то устройство: там закрыли программу, выключили файлы через интернет или больше не допускают это устройство',
    'That device closed the connection: the app was closed, files over the internet were turned off, or this device is no longer allowed there',
  ],
  explorer_internet_failed: ['Не удалось запустить связь через интернет на этом устройстве', 'The internet link could not start on this device'],
  explorer_internet_off: ['Файлы через интернет на этом устройстве выключены', 'Files over the internet are off on this device'],
  explorer_internet_off_there: ['На том устройстве файлы через интернет выключены', 'Files over the internet are off on that device'],
  explorer_internet_unreachable: [
    'Не удалось связаться ни дома, ни через интернет. Проверьте, что то устройство включено, программа на нём запущена и там тоже включены файлы через интернет',
    'Could not connect at home or over the internet. Check that the device is on with the app running and that files over the internet are on there too',
  ],
  explorer_password: [
    'Нужен пароль доступа того устройства: обновите панель и введите его',
    'The access password of that device is needed: refresh the panel and enter it',
  ],
  explorer_no_password_there: [
    'На том устройстве не задан пароль доступа, поэтому через интернет его файлы закрыты. Задайте его там: «Настройки» → «Безопасность» → «Управление этим устройством»',
    'No access password is set on that device, so its files are closed over the internet. Set it there: Settings → Security → Control of this device',
  ],
  explorer_into_itself: ['Нельзя скопировать папку в саму себя', 'A folder cannot be copied into itself'],
  explorer_io: ['Не получилось прочитать или записать файл', 'Could not read or write the file'],
  explorer_is_folder: ['Здесь уже есть папка с таким именем', 'There is a folder with this name'],
  explorer_link: ['Ссылка на папку не копируется', 'A folder link is not copied'],
  explorer_no_access: ['Система не даёт доступ к этому месту', 'The system does not allow access here'],
  explorer_no_space: ['Не хватает места на диске', 'Not enough disk space'],
  explorer_no_tls: ['Не получилось установить защищённое соединение', 'Could not establish a secure connection'],
  explorer_no_trash: [
    'Здесь нельзя удалить в корзину, поэтому ничего не удалено',
    'This cannot go to the recycle bin, so nothing was deleted',
  ],
  explorer_not_found: ['Файла или папки уже нет', 'The file or folder is gone'],
  explorer_not_home: [
    'Устройство не в домашней сети. Чтобы открывать файлы не из дома, включите на обоих устройствах «Файлы через интернет»: «Настройки» → «Безопасность»',
    'The device is not on the home network. To open files away from home, turn on “Files over the internet” on both devices: Settings → Security',
  ],
  explorer_old: ['На том устройстве старая версия программы: обновите её', 'Update the program on that device'],
  explorer_read_only: ['Сюда можно только смотреть и копировать отсюда', 'This place is read only'],
  explorer_refused: ['Устройство отклонило запрос', 'The device refused the request'],
  explorer_same_place: ['Это та же самая папка', 'This is the same folder'],
  explorer_too_many: ['Слишком много файлов за один раз', 'Too many files at once'],
  explorer_unreachable: ['Устройство не отвечает: проверьте, что оно включено', 'The device does not answer'],
  explorer_upload: ['Передача прервалась', 'The transfer was interrupted'],
  explorer_whole_drive: [
    'Диск целиком открыть нельзя: откройте папку на нём',
    'A whole drive cannot be opened: choose a folder',
  ],
};

export const errorCode = (e: unknown): string => (e instanceof ApiError ? e.code : '');
/** Отказ, для которого здесь есть свой текст. */
export const knownCode = (e: unknown): boolean => errorCode(e) in REASONS;

export function reasonText(code: string, ru: boolean): string {
  const found = REASONS[code];
  return found ? found[ru ? 0 : 1] : ru ? 'Не получилось' : 'Something went wrong';
}

/** Текст отказа: по коду узла, иначе общий по статусу ответа. */
export function errorText(e: unknown, ru: boolean): string {
  if (e instanceof ApiError) return REASONS[e.code] ? reasonText(e.code, ru) : e.message;
  return ru ? 'Не получилось' : 'Something went wrong';
}

/** Подпись, когда связь идёт через интернет; дома — ничего. */
export function linkText(link: Link | '', ru: boolean): string {
  switch (link) {
    case 'direct':
      return ru ? 'через интернет, напрямую' : 'over the internet, directly';
    case 'relay':
      return ru ? 'через интернет, через посредника — медленно' : 'over the internet through a relay — slow';
    case 'unknown':
      return ru ? 'через интернет' : 'over the internet';
    default:
      return '';
  }
}

export function sizeText(bytes: number, ru: boolean): string {
  const units = ru ? ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${unit === 0 || value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`;
}

export function rootName(root: Root, ru: boolean): string {
  switch (root.kind) {
    case 'drive':
      return ru ? `Диск ${root.name}` : `Drive ${root.name}`;
    case 'photos':
      return ru ? 'Фото' : 'Photos';
    case 'camera':
      return ru ? 'Камера' : 'Camera';
    case 'documents':
      return ru ? 'Документы' : 'Documents';
    case 'downloads':
      return ru ? 'Загрузки' : 'Downloads';
    case 'desktop':
      return ru ? 'Рабочий стол' : 'Desktop';
    case 'home':
      return ru ? 'Домашняя папка' : 'Home folder';
    default:
      return root.name;
  }
}
