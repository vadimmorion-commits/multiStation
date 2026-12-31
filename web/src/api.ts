// Мост к API узла: гидрация реальных данных в состояние интерфейса.
// Ответы сервера читаются свободно (any) и приводятся к типам types.ts;
// при пустом ответе интерфейс продолжает показывать демо-данные seedData.

import { ApiError, uiLang } from './lib/humanError';
import { dateKeyOfIso } from './lib/dates';
import { tr } from './i18n';
import { attachmentLabel } from './lib/attachmentLabel';
import type {
  DiagStatus,
  NetDiagCheck,
  NetDiagnosis,
  NetTopology,
  NetworkCondition,
  NodeFeature,
  TopoEdge,
  TopoEdgeKind,
  TopoEdgeStatus,
  TopoNode,
  TopoNodeKind,
  TopoVia,
} from './types';

export type Lang = 'ru' | 'en';

export { ApiError };

/**
 * Единая обёртка запросов к узлу. Сбой сети и ответы не 2xx превращаются в ApiError (status, текст сервера);
 * показывать пользователю такую ошибку нужно через humanizeError/notifyError, а не сырой текст.
 */
async function request(path: string, init: RequestInit): Promise<any> {
  let res: Response;
  try {
    res = await fetch(path, init);
  } catch (e: any) {
    if (e && (e.name === 'AbortError' || e.name === 'TimeoutError')) throw e;
    throw new ApiError(0, String(e?.message || ''), path);
  }
  let data: any = null;
  try {
    data = await res.json();
  } catch {
    // пустой ответ
  }
  if (!res.ok) {
    throw new ApiError(
      res.status,
      (data && typeof data.error === 'string' && data.error) || '',
      path,
      (data && typeof data.code === 'string' && data.code) || '',
    );
  }
  return data;
}

async function fetchJson(path: string, method?: string, body?: unknown): Promise<any> {
  return request(path, {
    method: method || 'GET',
    headers: body !== undefined ? { 'Content-Type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
}

/** Прямой вызов API узла для новых экранов (положение, помощь с ОС, аналитика). */
export const nodeApi = fetchJson;

const pad = (n: number) => String(n).padStart(2, '0');

function timeOf(iso?: string): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fmtSize(bytes: number): string {
  if (!bytes && bytes !== 0) return '';
  const units = ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'];
  let v = bytes;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u += 1;
  }
  return `${v.toFixed(v >= 10 || u === 0 ? 0 : 1)} ${units[u]}`;
}

export interface Hydrated {
  myDeviceId: string | null;
  nodeName: string | null;
  networkName: string | null;
  demo: boolean;
  version: string | null;
  devices: any[];
  chats: any[];
  notes: any[];
  tasks: any[];
  library: any[];
  files: any[];
  backups: any[];
  events: any[];
}

function mapDevice(d: any, myId: string): any {
  return {
    id: d.device_id,
    name: d.name || d.device_id,
    alias: d.alias || d.name || d.device_id,
    role: d.device_id === myId ? 'owner' : 'family',
    online: d.status === 'active',
    activeTransport: d.transport === 'lan' ? 'lan_http' : 'https_direct',
    latencyMs: undefined,
    address: d.address || '',
    lastSync: timeOf(d.last_sync_at),
    lastSyncAt: d.last_sync_at || undefined,
    scopes: ['messenger', 'media', 'disks'],
    isCurrent: d.device_id === myId,
  };
}

export function mapChat(c: any): any {
  return {
    id: c.conversation_id,
    // Пустое название и «Я» подставляются при показе (lib/chatLabels.ts), чтобы они менялись вместе с языком.
    title: c.title || '',
    untitled: !c.title,
    kind: c.kind === 'group' ? ('group' as const) : ('direct' as const),
    deviceLabel: '',
    // Сервер не знает, кто из семьи сейчас в сети: ничего не выдумываем (ни зелёной точки, ни «в сети»).
    online: false,
    peerStatus: 'unknown' as const,
    pinned: false,
    pinnedMessageId: c.pinned_message_id || undefined,
    unread: Number(c.unread) || 0,
    lastTime: timeOf(c.last_at),
    members: c.member_names || [],
    messages: [],
    messageCount: c.message_count || 0,
    lastBody: c.last_body || '',
    lastSender: c.last_sender_name || '',
    lastDeleted: Boolean(c.last_deleted),
    canModerate: Boolean(c.can_moderate),
    canDelete: Boolean(c.can_delete),
    muted: c.muted === true,
    mutedUntil: c.muted === true && c.muted_until ? Date.parse(c.muted_until) || undefined : undefined,
    // Заглушка есть в узле, если он вообще отдаёт поле muted.
    muteSupported: typeof c.muted === 'boolean',
  };
}

export function mapMessage(m: any, myId: string | null, names?: Record<string, string>): any {
  // Статус берём у сервера: read -> прочитано, delivered -> доставлено, local -> только на этом устройстве, иначе в очереди.
  const status = m.read
    ? 'read'
    : m.delivery_status === 'delivered'
      ? 'delivered'
      : m.delivery_status === 'local'
        ? 'local'
        : 'queued';
  const mine = typeof m.mine === 'boolean' ? m.mine : m.sender_device_id === myId;
  const createdMs = Date.parse(m.created_at || '');
  return {
    id: m.message_id,
    senderId: m.sender_device_id,
    senderName: mine
      ? ''
      : names?.[m.sender_device_id] || m.sender_name || (m.sender_device_id || '').slice(0, 8),
    isMe: mine,
    text: m.deleted ? '' : m.body || '',
    time: timeOf(m.created_at),
    dateGroup: dateKeyOfIso(m.created_at),
    status: status as 'read' | 'delivered' | 'queued' | 'local',
    reactions: (Array.isArray(m.reactions) ? m.reactions : []).map((r: any) => ({
      label: String(r.emoji),
      count: Number(r.count) || 0,
      reacted: Boolean(r.mine),
    })),
    deleted: Boolean(m.deleted),
    edited: Boolean(m.edited_at) && !m.deleted,
    editedAt: m.edited_at || undefined,
    starred: Boolean(m.starred),
    forwardedFrom: m.forwarded_from || undefined,
    // Цитату (replyTo.senderName и preview) достраивает fetchMessages по списку сообщений.
    replyTo: m.reply_to ? { id: String(m.reply_to), senderName: '', preview: '' } : undefined,
    createdMs: Number.isNaN(createdMs) ? undefined : createdMs,
    hasAttachment: !m.deleted && Boolean(m.attachment_hash || m.attachment_kind),
    attachmentKind: m.deleted ? undefined : m.attachment_kind || undefined,
    attachment: attachmentOf(m),
  };
}

/** Вложение, которое можно показать; у старых сообщений без имени и размера остаётся серая заглушка. */
function attachmentOf(m: any) {
  const type = m.attachment_kind;
  if (m.deleted || !m.attachment_hash || !m.attachment_size) return undefined;
  if (type !== 'photo' && type !== 'file' && type !== 'voice') return undefined;
  const secs = Number(m.attachment_duration) || 0;
  return {
    type: type as 'photo' | 'file' | 'voice',
    title: String(m.attachment_name || (type === 'photo' ? 'photo.jpg' : 'file')),
    meta: fmtSize(m.attachment_size),
    hash: String(m.attachment_hash),
    size: Number(m.attachment_size),
    thumb: m.attachment_thumb || undefined,
    local: Boolean(m.attachment_local),
    duration: secs ? `${Math.floor(secs / 60)}:${pad(secs % 60)}` : undefined,
  };
}

export const attachmentUrl = (hash: string) => `/api/attachments/${encodeURIComponent(hash)}`;

/** Скачать вложение с другого устройства семьи; false — загрузка уже идёт. */
export async function fetchAttachment(hash: string): Promise<boolean> {
  const res = await fetchJson(`${attachmentUrl(hash)}/fetch`, 'POST');
  return Boolean(res?.complete);
}

/** Загрузить содержимое вложения на узел перед отправкой сообщения (с ходом загрузки). */
export function uploadAttachment(
  chatId: string,
  blob: Blob,
  info: { kind: string; name: string; duration?: number },
  onProgress: (part: number) => void,
  signal?: AbortSignal
): Promise<{ hash: string; name: string; size: number }> {
  const query = new URLSearchParams({ kind: info.kind, name: info.name });
  if (info.duration) query.set('duration', String(info.duration));
  const path = `/api/chats/${encodeURIComponent(chatId)}/attachments?${query}`;
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', path);
    xhr.upload.onprogress = (e) => e.lengthComputable && onProgress(e.loaded / e.total);
    xhr.onload = () => {
      let data: any = null;
      try {
        data = JSON.parse(xhr.responseText);
      } catch {
        // пустой ответ
      }
      if (xhr.status >= 200 && xhr.status < 300 && data?.hash) resolve(data);
      else reject(new ApiError(xhr.status, data?.error || '', path, data?.code || ''));
    };
    xhr.onerror = () => reject(new ApiError(0, '', path));
    xhr.onabort = () => reject(new ApiError(0, 'aborted', path));
    signal?.addEventListener('abort', () => xhr.abort());
    xhr.send(blob);
  });
}

/** Сообщения чата с признаком «чат удалён у всех». Цитаты ответов достраиваются по загруженному списку. */
export async function fetchMessagesFull(
  chatId: string,
  myId: string | null,
  names?: Record<string, string>
): Promise<{ messages: any[]; chatDeleted: boolean }> {
  const res = await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/messages`);
  const list: any[] = (res?.messages || []).map((m: any) => mapMessage(m, myId, names));
  const byId = new Map<string, any>(list.map((m) => [m.id, m]));
  for (const m of list) {
    if (!m.replyTo) continue;
    const src = byId.get(m.replyTo.id);
    m.replyTo = {
      id: m.replyTo.id,
      senderName: src && !src.isMe ? src.senderName : '',
      senderMine: src ? Boolean(src.isMe) : undefined,
      preview: src
        ? src.deleted
          ? ''
          : String(src.text || (src.attachment ? attachmentLabel(src.attachment.type, src.attachment.title, uiLang()) : '')).slice(0, 65)
        : '',
    };
  }
  return { messages: list, chatDeleted: Boolean(res?.chat_deleted) };
}

export async function fetchMessages(
  chatId: string,
  myId: string | null,
  names?: Record<string, string>
): Promise<any[]> {
  return (await fetchMessagesFull(chatId, myId, names)).messages;
}

/** Список чатов с непрочитанными, закреплённым сообщением и правами (без сообщений). */
export async function fetchChatList(): Promise<any[]> {
  const res = await fetchJson('/api/chats');
  return (res?.chats || []).map(mapChat);
}

export async function hydrate(): Promise<Hydrated> {
  const out: Hydrated = {
    myDeviceId: null,
    nodeName: null,
    networkName: null,
    demo: false,
    version: null,
    devices: [],
    chats: [],
    notes: [],
    tasks: [],
    library: [],
    files: [],
    backups: [],
    events: [],
  };
  const [status, chats, notes, tasks, library, files, backups, calendar] = await Promise.all([
    fetchJson('/api/status'),
    fetchJson('/api/chats'),
    fetchJson('/api/notes'),
    fetchJson('/api/tasks'),
    fetchJson('/api/library'),
    fetchJson('/api/files'),
    fetchJson('/api/backups'),
    fetchJson('/api/calendar'),
  ]);
  out.myDeviceId = status?.identity?.device_id ?? null;
  out.nodeName = status?.identity?.name ?? null;
  out.networkName = status?.network ? status.network[1] : null;
  out.demo = Boolean(status?.node?.demo);
  out.version = status?.node?.version ?? null;
  // Отключённые от семьи в список не входят: они раздували «на связи 3 из 3» на домашнем экране.
  out.devices = (status?.devices || []).filter((d: any) => d.status !== 'revoked').map((d: any) => mapDevice(d, out.myDeviceId || ''));
  // Этот компьютер показывается на карте сети всегда, даже пока семейная сеть не создана и список устройств пуст.
  if (out.myDeviceId && !out.devices.some((d: any) => d.id === out.myDeviceId)) {
    out.devices.unshift(
      mapDevice(
        { device_id: out.myDeviceId, name: out.nodeName, status: 'active', transport: 'lan', address: status?.node?.advertise_url || '' },
        out.myDeviceId,
      ),
    );
  }
  out.chats = (chats?.chats || []).map(mapChat);
  out.notes = (notes?.notes || []).map((n: any) => ({
    id: n.note_id,
    title: n.title || '',
    body: n.body || '',
    updatedAt: n.updated_at || '',
    authorDevice: n.updated_by || '',
  }));
  out.tasks = (tasks?.tasks || []).map((t: any) => ({
    id: t.task_id,
    title: t.title || '',
    dueDate: t.due_date ? String(t.due_date).slice(0, 10) : '',
    priority: t.priority === 'high' || t.priority === 'low' ? t.priority : ('normal' as const),
    done: Boolean(t.done),
    note: t.notes || '',
  }));
  out.library = (library?.items || []).map((i: any) => ({
    id: i.item_id,
    title: i.title || '',
    kind: i.kind || 'book',
    status: i.status || 'want',
    rating: Number(i.rating) || 0,
    note: i.notes || '',
  }));
  out.files = (files?.files || []).map((f: any) => ({
    id: f.file_id,
    name: f.name || f.file_name || 'файл',
    category: String(f.tags || '').split(',').map((t: string) => t.trim()).includes('document') ? ('document' as const) : ('other' as const),
    sizeBytes: Number(f.size) || 0,
    sizeLabel: fmtSize(Number(f.size) || 0),
    // Узел хранит у файла только дату добавления
    updatedAt: f.updated_at || f.created_at || '',
    ownerDevice: f.owner_device_id || '',
    storagePolicy: f.storage === 'on_demand' ? ('on_demand' as const) : ('keep' as const),
    sharedScope: f.share_mode === 'network_read' ? ('network_read' as const) : ('private' as const),
    chunksTotal: Number(f.chunks_total ?? f.chunks) || 0,
    chunksSynced: Number(f.chunks_synced ?? f.local_chunks) || 0,
    sha256: f.sha256 || f.hash || '',
  }));
  out.backups = (backups?.backups || []).map((b: any) => ({
    id: b.backup_id,
    createdAt: b.created_at || '',
    size: fmtSize(Number(b.size) || 0),
    encrypted: Boolean(b.encrypted),
    eventsCount: Number(b.events_count) || 0,
    verified: Boolean(b.verified_at),
    kind: 'snapshot' as const,
  }));
  out.events = (calendar?.events || []).map((e: any) => {
    const d = new Date(String(e.starts_at || ''));
    const valid = !Number.isNaN(d.getTime());
    return {
      id: e.event_id,
      title: e.title || '',
      day: valid ? d.getDate() : 1,
      month: valid ? d.getMonth() + 1 : undefined,
      year: valid ? d.getFullYear() : undefined,
      time: valid ? `${pad(d.getHours())}:${pad(d.getMinutes())}` : '',
      reminderMin: Number(e.remind_minutes) || 0,
      note: e.notes || '',
      done: Boolean(e.done),
    };
  });
  return out;
}

export async function createEvent(
  title: string,
  day: number,
  time: string,
  note: string,
  year?: number,
  month?: number
): Promise<void> {
  const now = new Date();
  const y = year ?? now.getFullYear();
  const m = month ?? now.getMonth() + 1;
  const [hh, mm] = (time || '12:00').split(':');
  const dt = new Date(y, m - 1, day, Number(hh) || 12, Number(mm) || 0);
  await fetchJson('/api/calendar', 'POST', {
    title,
    starts_at: dt.toISOString(),
    remind_minutes: 15,
    notes: note,
  });
}

export async function toggleEvent(id: string, done: boolean): Promise<void> {
  if (id.startsWith('ev-')) return;
  await fetchJson(`/api/calendar/${encodeURIComponent(id)}`, 'PATCH', { done });
}

export async function deleteEvent(id: string): Promise<void> {
  if (id.startsWith('ev-')) return;
  await fetchJson(`/api/calendar/${encodeURIComponent(id)}`, 'DELETE');
}

export async function sendMessage(
  chatId: string,
  text: string,
  opts?: {
    replyTo?: string | null;
    forwardedFrom?: string | null;
    attachment?: { hash?: string; type: string; thumb?: string } | null;
  }
): Promise<{ message_id?: string }> {
  const att = opts?.attachment?.hash ? opts.attachment : null;
  return fetchJson(`/api/chats/${encodeURIComponent(chatId)}/messages`, 'POST', {
    body: text,
    reply_to: opts?.replyTo || null,
    forwarded_from: opts?.forwardedFrom || null,
    attachment_hash: att?.hash || null,
    attachment_kind: att?.type || null,
    attachment_thumb: att?.thumb || null,
  });
}

/** Обменяться с семьёй сейчас (приложение вернулось на экран). */
export async function syncNudge(): Promise<void> {
  await fetchJson('/api/sync/nudge', 'POST');
}

export async function createChat(title: string, members: string[] = []): Promise<string> {
  const kind = members.length === 1 ? 'direct' : 'group';
  const res = await fetchJson('/api/chats', 'POST', { title, members, kind });
  return String(res?.conversation_id || '');
}

// ---------- Действия над сообщениями и чатами ----------
// Все ошибки приходят как ApiError с `code` (см. docs/chat-api.md); показывать их нужно через notifyError.

export type ChatScope = 'me' | 'all';

export async function editMessage(messageId: string, body: string): Promise<{ edited_at?: string }> {
  return fetchJson(`/api/messages/${encodeURIComponent(messageId)}`, 'PATCH', { body });
}

export async function deleteMessage(messageId: string, scope: ChatScope): Promise<void> {
  await fetchJson(`/api/messages/${encodeURIComponent(messageId)}?scope=${scope}`, 'DELETE');
}

export async function clearChat(chatId: string, scope: ChatScope): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/clear`, 'POST', { scope });
}

export async function deleteChat(chatId: string, scope: ChatScope): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}?scope=${scope}`, 'DELETE');
}

export async function pinMessage(chatId: string, messageId: string | null): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/pin`, 'PUT', { message_id: messageId });
}

export async function starMessage(messageId: string, starred: boolean): Promise<void> {
  await fetchJson(`/api/messages/${encodeURIComponent(messageId)}/star`, 'PUT', { starred });
}

export async function setReaction(messageId: string, emoji: string | null): Promise<void> {
  await fetchJson(`/api/messages/${encodeURIComponent(messageId)}/reaction`, 'PUT', { emoji });
}

export async function markChatRead(chatId: string): Promise<{ marked?: number }> {
  return fetchJson(`/api/chats/${encodeURIComponent(chatId)}/read`, 'POST', {});
}

/** Заглушить чат на этом устройстве (until — ISO-время окончания; без него до ручного включения). */
export async function setChatMute(chatId: string, muted: boolean, until?: string): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/mute`, 'PUT', muted ? (until ? { muted, until } : { muted }) : { muted });
}

export interface StarredMessage {
  id: string;
  chatId: string;
  chatTitle: string;
  senderName: string;
  body: string;
  createdAt: string;
  editedAt?: string;
  starredAt: string;
  /** Есть вложение (в избранном показывается серая заглушка «Вложение»). */
  hasAttachment?: boolean;
  attachmentKind?: string;
}

export async function listStarred(): Promise<StarredMessage[]> {
  const res = await fetchJson('/api/starred');
  return (res?.messages || []).map((m: any) => ({
    id: m.message_id,
    chatId: m.conversation_id,
    chatTitle: m.conversation_title || '',
    senderName: m.sender_name || '',
    body: m.body || '',
    createdAt: m.created_at || '',
    editedAt: m.edited_at || undefined,
    starredAt: m.starred_at || '',
    hasAttachment: Boolean(m.attachment_hash || m.attachment_kind),
    attachmentKind: m.attachment_kind || undefined,
  }));
}

// ---------- Заметки ----------

export async function saveNote(id: string | null, title: string, body: string): Promise<string | null> {
  if (id && !id.startsWith('n-')) {
    const res = await fetchJson(`/api/notes/${encodeURIComponent(id)}`, 'PATCH', { title, body });
    return res?.note_id || id;
  }
  const res = await fetchJson('/api/notes', 'POST', { title, body });
  return res?.note_id || null;
}

export async function deleteNote(id: string): Promise<void> {
  if (id.startsWith('n-')) return;
  await fetchJson(`/api/notes/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Задачи ----------

export async function saveTask(
  id: string | null,
  task: { title: string; done: boolean; dueDate: string; note: string; priority: 'high' | 'normal' | 'low' }
): Promise<string | null> {
  const payload = {
    title: task.title,
    done: task.done,
    due_date: task.dueDate || null,
    priority: task.priority,
    notes: task.note,
  };
  if (id && !id.startsWith('t-')) {
    const res = await fetchJson(`/api/tasks/${encodeURIComponent(id)}`, 'PATCH', payload);
    return res?.task_id || id;
  }
  if (!id) {
    const res = await fetchJson('/api/tasks', 'POST', payload);
    return res?.task_id || null;
  }
  return null;
}

export async function toggleTask(
  id: string,
  task: { title: string; done: boolean; dueDate: string; note: string; priority: 'high' | 'normal' | 'low' }
): Promise<void> {
  if (id.startsWith('t-')) return;
  await fetchJson(`/api/tasks/${encodeURIComponent(id)}`, 'PATCH', {
    title: task.title,
    done: !task.done,
    due_date: task.dueDate || null,
    priority: task.priority,
    notes: task.note,
  });
}

export async function deleteTask(id: string): Promise<void> {
  if (id.startsWith('t-')) return;
  await fetchJson(`/api/tasks/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Библиотека ----------

export async function saveLibraryEntry(
  id: string | null,
  entry: { title: string; kind: string; status: string; rating: number | null; note: string }
): Promise<void> {
  const payload = { ...entry, priority: 'normal' };
  if (id && !id.startsWith('lib-')) await fetchJson(`/api/library/${encodeURIComponent(id)}`, 'PATCH', payload);
  else if (!id) await fetchJson('/api/library', 'POST', payload);
}

export async function deleteLibraryEntry(id: string): Promise<void> {
  if (id.startsWith('lib-')) return;
  await fetchJson(`/api/library/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Файлы ----------

export async function uploadFile(file: File, share: boolean): Promise<any> {
  return request(`/api/files?name=${encodeURIComponent(file.name)}&share=${share}`, {
    method: 'POST',
    body: file,
  });
}

export async function setFileShare(id: string, shareMode: string): Promise<void> {
  if (id.startsWith('f-')) return;
  await fetchJson(`/api/files/${encodeURIComponent(id)}/share`, 'POST', { share_mode: shareMode });
}

export async function setFilePolicy(
  id: string,
  storage: 'keep' | 'on_demand'
): Promise<{ dropped_chunks?: number }> {
  if (id.startsWith('f-')) return {};
  return fetchJson(`/api/files/${encodeURIComponent(id)}/policy`, 'POST', { storage });
}

export async function boostFileSwarm(id: string): Promise<{
  fetched?: number;
  have_chunks?: number;
  total_chunks?: number;
  complete?: boolean;
} | null> {
  if (id.startsWith('f-')) return null;
  return fetchJson(`/api/files/${encodeURIComponent(id)}/swarm`, 'POST', {});
}

export async function deleteFile(id: string): Promise<void> {
  if (id.startsWith('f-')) return;
  await fetchJson(`/api/files/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Резервные копии ----------

export async function createBackup(passphrase?: string): Promise<any> {
  return fetchJson('/api/backups', 'POST', passphrase ? { passphrase } : {});
}

export async function verifyBackup(id: string, passphrase?: string): Promise<any> {
  if (id.startsWith('bk-') || id.startsWith('bundle-') || id.startsWith('snapshot-')) {
    return { sha256: '' };
  }
  return fetchJson(`/api/backups/${encodeURIComponent(id)}/verify`, 'POST', passphrase ? { passphrase } : {});
}

export async function restoreBackup(id: string, passphrase?: string): Promise<void> {
  await fetchJson(`/api/backups/${encodeURIComponent(id)}/restore`, 'POST', passphrase ? { passphrase } : {});
}

export async function exportBundle(): Promise<{ format?: string; exported_at?: string; events?: any[] }> {
  return fetchJson('/api/bundle/export');
}

export async function importBundle(events: unknown[]): Promise<{
  accepted?: number;
  duplicates?: number;
  errors?: string[];
}> {
  return fetchJson('/api/bundle/import', 'POST', { events });
}

export async function fetchBackupSchedule(): Promise<number> {
  const data = await fetchJson('/api/backups/schedule');
  return Number(data?.interval_hours) || 0;
}

export async function saveBackupSchedule(hours: number): Promise<number> {
  const data = await fetchJson('/api/backups/schedule', 'POST', { interval_hours: hours });
  return Number(data?.interval_hours) || 0;
}

// ---------- Устройства и синхронизация ----------

export async function runSync(): Promise<void> {
  await fetchJson('/api/sync/run', 'POST', {});
}

// ---------- Разрешённые транспорты ----------

export async function fetchTransportSettings(): Promise<{ transport: string; enabled: boolean; ready?: boolean }[]> {
  const data = await fetchJson('/api/transport/settings');
  return (data && data.transports) || [];
}

export async function saveTransportSettings(enabled: string[]): Promise<{ transport: string; enabled: boolean }[]> {
  const data = await fetchJson('/api/transport/settings', 'POST', { enabled });
  return (data && data.transports) || [];
}

// ---------- Фоторамка ----------

export async function fetchPhotoFolders(): Promise<string[]> {
  const data = await fetchJson('/api/photos/folders');
  return (data && data.folders) || [];
}

export async function savePhotoFolders(folders: string[]): Promise<string[]> {
  const data = await fetchJson('/api/photos/folders', 'POST', { folders });
  return (data && data.folders) || [];
}

/** Сначала отдаёт `onFirst` первую страницу большого списка, потом дочитывает остальное страницами. */
const FIRST_PAGE = 300;
const NEXT_PAGE = 1000;
async function fetchPaged(url: string, key: 'items' | 'photos', onFirst?: (part: any[]) => void): Promise<any> {
  const all: any[] = [];
  let meta: any = {};
  let total = 0;
  let offset = 0;
  let first = true;
  for (;;) {
    const limit = first ? FIRST_PAGE : NEXT_PAGE;
    const res = await fetchJson(`${url}?offset=${offset}&limit=${limit}`);
    if (first) {
      meta = res || {};
      total = Number(res?.total) || 0;
      const head: any[] = (res && res[key]) || [];
      all.push(...head);
      if (!(total > all.length)) break;
      if (onFirst) onFirst(all.slice());
      first = false;
    } else {
      const part: any[] = (res && res[key]) || [];
      if (res && res.tags_pending !== undefined) meta = { ...meta, tags_pending: res.tags_pending };
      if (res && res.total !== undefined) total = Number(res.total) || total;
      all.push(...part);
      if (!part.length || all.length >= total) break;
    }
    // Смещение — сумма размеров страниц: у медиатеки оно считается по каждому виду отдельно.
    offset += limit;
  }
  return { ...meta, [key]: all };
}

type FramePhoto = { path: string; name: string; folder?: string; size?: number; mtime?: number; document?: boolean };

export async function fetchFramePhotos(onFirst?: (part: FramePhoto[]) => void): Promise<FramePhoto[]> {
  const data = await fetchPaged('/api/photos/frame', 'photos', onFirst);
  return (data && data.photos) || [];
}

export interface ScanCandidate {
  path: string;
  count: number;
  videos?: number;
  audio?: number;
  total?: number;
}

export async function fetchScanSuggestions(): Promise<ScanCandidate[]> {
  const data = await fetchJson('/api/photos/scan-suggest');
  return (data && data.candidates) || [];
}

export interface LocalMediaItem {
  id: string;
  title: string;
  kind: string;
  size: number;
  created_at: string;
  stream_url: string;
  download_url: string;
  /** Папка файла на этом компьютере (пусто на Android). */
  folder?: string;
  /** Теги и длительность (заполняются узлом в фоне). */
  tag_title?: string;
  artist?: string;
  album?: string;
  year?: number | null;
  track?: number | null;
  duration?: number;
  cover_url?: string | null;
  mtime?: number;
}

export interface LocalMediaScanStatus {
  running: boolean;
  phase: 'idle' | 'scanning' | 'indexing' | 'done' | 'cancelled' | 'error';
  found: number;
  indexed: number;
  total: number;
  in_library: number;
  truncated: boolean;
  cancelled: boolean;
  cancelling: boolean;
  error: string | null;
}

export interface LocalMediaCleanupResult {
  checked: number;
  removed: number;
}

export async function fetchLocalMedia(): Promise<LocalMediaItem[]> {
  const data = await fetchJson('/api/media/local');
  return (data && data.items) || [];
}

/** Список с признаком «теги ещё разбираются»: пока он больше нуля, список стоит обновить позже. */
export async function fetchLocalMediaFull(onFirst?: (part: LocalMediaItem[]) => void): Promise<{ items: LocalMediaItem[]; tags_pending: number }> {
  const data = await fetchPaged('/api/media/local', 'items', onFirst);
  return { items: (data && data.items) || [], tags_pending: (data && data.tags_pending) || 0 };
}

export interface NativeAudioInfo {
  supported: boolean;
  devices: { id: string; name: string; default: boolean }[];
  ffmpeg: boolean;
}

export interface NativeAudioStatus {
  state: 'idle' | 'playing' | 'ended' | 'error';
  session: number;
  media_id: string;
  position: number;
  source: { codec: string; rate: number; bits: number; channels: number; duration: number } | null;
  output: { device: string; exclusive: boolean; rate: number; bits: number; channels: number; fallback: '' | 'busy' | 'format' } | null;
  bit_perfect: boolean;
  error: string;
}

export const fetchAudioInfo = (): Promise<NativeAudioInfo> => fetchJson('/api/audio/info');
export const fetchAudioStatus = (wait = false): Promise<NativeAudioStatus> => fetchJson(`/api/audio/status${wait ? '?wait=true' : ''}`);
export const playNativeAudio = (body: { media_id: string; device_id: string; exclusive: boolean; position: number; volume: number }): Promise<NativeAudioStatus> =>
  fetchJson('/api/audio/play', 'POST', body);
export const stopNativeAudio = (): Promise<NativeAudioStatus> => fetchJson('/api/audio/stop', 'POST', {});
export const setNativeAudioVolume = (volume: number): Promise<unknown> => fetchJson('/api/audio/volume', 'POST', { volume });

export async function saveMediaPosition(id: string, position: number): Promise<void> {
  await fetchJson(`/api/media/${encodeURIComponent(id)}/position`, 'POST', { position });
}

export async function fetchMediaPosition(id: string): Promise<number> {
  const data = await fetchJson(`/api/media/${encodeURIComponent(id)}/position`);
  return (data && Number(data.position)) || 0;
}

export async function scanLocalMedia(): Promise<{ started: boolean; running: boolean }> {
  return fetchJson('/api/media/local/scan', 'POST', {});
}

export async function fetchLocalMediaScanStatus(): Promise<LocalMediaScanStatus> {
  return fetchJson('/api/media/local/scan/status');
}

export async function cancelLocalMediaScan(): Promise<LocalMediaScanStatus> {
  return fetchJson('/api/media/local/scan/cancel', 'POST', {});
}

export async function cleanupLocalMedia(): Promise<LocalMediaCleanupResult> {
  return fetchJson('/api/media/local/cleanup', 'POST', {});
}

export interface TrashResult {
  trashed: number;
  results: { id: string; status: 'trashed' | 'failed' | 'unsupported' }[];
}

export async function trashLocalMedia(ids: string[]): Promise<TrashResult> {
  return fetchJson('/api/media/local/trash', 'POST', { ids });
}

export async function importLocalMedia(id: string, share: boolean): Promise<{ file_id: string; hash: string; name: string; size: number }> {
  // Фото берутся из папок фоторамки и называются по пути: идентификатор вида `photo:<путь>`.
  if (id.startsWith('photo:')) return fetchJson('/api/photos/import', 'POST', { path: id.slice(6), share });
  return fetchJson(`/api/media/local/${id}/import`, 'POST', { share });
}

/** Отправить фото в «Документы» (копия в файлы с меткой) или вернуть обратно. Оригинал остаётся на месте. */
export async function markPhotoDocuments(paths: string[], on: boolean): Promise<{ done: number; failed: { path: string; error: string }[] }> {
  return fetchJson('/api/photos/documents', 'POST', { paths, on });
}

export async function trashPhotos(paths: string[]): Promise<TrashResult> {
  return fetchJson('/api/photos/trash', 'POST', { paths });
}

/** Исключённые из медиатеки папки (локальный список узла, семье не передаётся). */
export async function fetchExcludedFolders(): Promise<string[]> {
  const data = await fetchJson('/api/media/excluded');
  return Array.isArray(data?.folders) ? data.folders.map(String) : [];
}

/** Убрать папку (с вложенными) из медиатеки: файлы на диске остаются. */
export async function excludeMediaFolder(folder: string): Promise<{ folders: string[]; removed: number }> {
  const data = await fetchJson('/api/media/excluded', 'POST', { folder });
  return {
    folders: Array.isArray(data?.folders) ? data.folders.map(String) : [],
    removed: Number(data?.removed) || 0,
  };
}

/** Вернуть папку в медиатеку (файлы снова появятся после поиска). */
export async function restoreMediaFolder(folder: string): Promise<string[]> {
  const data = await fetchJson('/api/media/excluded/restore', 'POST', { folder });
  return Array.isArray(data?.folders) ? data.folders.map(String) : [];
}

/** Раздел, который просит открыть ярлык (забирается один раз) или null. */
export async function takeOpenSection(): Promise<string | null> {
  try {
    const data = await fetchJson('/api/app/open-section');
    return typeof data?.section === 'string' ? data.section : null;
  } catch {
    return null;
  }
}

export async function revealLocalMedia(id: string): Promise<void> {
  await fetchJson(`/api/media/local/${id}/reveal`, 'POST', {});
}

/** Продолжает ли узел работать после закрытия окна (только взрослый: у ребёнка 403). */
export async function fetchBackground(): Promise<boolean> {
  return !!(await fetchJson('/api/app/keep-running')).keep_running_on_close;
}

export async function saveBackground(keepRunning: boolean): Promise<boolean> {
  return !!(await fetchJson('/api/app/keep-running', 'POST', { keep_running_on_close: keepRunning })).keep_running_on_close;
}

export interface AutostartInfo {
  supported: boolean;
  enabled: boolean;
  /** Платформа узла (windows, macos, linux), если сервер её отдаёт: от неё зависит подпись переключателя. */
  platform?: string;
}

/** Автозапуск узла при входе в систему: {supported, enabled}; только взрослый (у ребёнка 403). */
export async function fetchWindowOpen(): Promise<{ supported: boolean; minimized: boolean }> {
  const r = await fetchJson('/api/app/window-open');
  return { supported: !!r?.supported, minimized: !!r?.minimized };
}

export async function saveWindowOpen(minimized: boolean): Promise<{ supported: boolean; minimized: boolean }> {
  const r = await fetchJson('/api/app/window-open', 'PUT', { minimized });
  return { supported: !!r?.supported, minimized: !!r?.minimized };
}

export async function fetchAutostart(): Promise<AutostartInfo> {
  const r = await fetchJson('/api/autostart');
  return { supported: !!r?.supported, enabled: !!r?.enabled, platform: typeof r?.platform === 'string' ? r.platform : undefined };
}

export async function saveAutostart(enabled: boolean): Promise<AutostartInfo> {
  const r = await fetchJson('/api/autostart', 'POST', { enabled });
  return { supported: !!r?.supported, enabled: !!r?.enabled, platform: typeof r?.platform === 'string' ? r.platform : undefined };
}

export async function quitApp(): Promise<void> {
  await fetchJson('/api/app/quit', 'POST', {});
}

/** Значок узла в трее (Windows): поддерживается ли он и открыт ли в этой сессии. */
export interface TrayInfo {
  supported: boolean;
  in_tray: boolean;
  keep_running_on_close: boolean;
}

export async function fetchTrayInfo(): Promise<TrayInfo> {
  const r = await fetchJson('/api/app/tray');
  return {
    supported: !!r?.supported,
    in_tray: !!r?.in_tray,
    keep_running_on_close: !!r?.keep_running_on_close,
  };
}

/** Закрыть окно и оставить узел работать со значком в трее (на эту сессию, настройка не меняется). */
export async function minimizeToTray(): Promise<void> {
  await fetchJson('/api/app/minimize-to-tray', 'POST', {});
}

/** Выключить узел полностью: серверы останавливаются, окно можно закрыть. */
export async function shutdownNode(): Promise<void> {
  await fetchJson('/api/app/shutdown', 'POST', {});
}

export async function deleteLocalMedia(id: string): Promise<void> {
  await fetchJson(`/api/media/local/${id}`, 'DELETE');
}

export interface LanInfo {
  lan_ip: string | null;
  advertise_url: string;
  advertised_on_lan: boolean;
  peer_port: number;
  discovery_port: number;
  peers: {
    device_id: string;
    name: string;
    peer_url: string;
    network_id: string;
    same_network: boolean;
    last_seen_secs_ago: number;
  }[];
  /** Команда PowerShell для брандмауэра Windows. На других системах узел может её не присылать. */
  firewall_command?: string | null;
  /** Правило для доступа из интернета (любые адреса). null, если «Доступ снаружи» выключен или система не Windows. */
  firewall_command_external?: string | null;
  /** Команда, которая убирает внешнее правило. null, если система не Windows. */
  firewall_command_remove_external?: string | null;
  /** Узел работает на Windows (если узел присылает признак). */
  is_windows?: boolean;
  /** Сторонние брандмауэры (например, ESET): правила Windows на них не действуют. Пустой список — нет или не прочитаны. */
  third_party_firewall?: string[];
}

export async function fetchLanInfo(): Promise<LanInfo> {
  return fetchJson('/api/network/lan-info');
}

/**
 * Правило брандмауэра Windows через UAC-помощника: узел сам создаёт правило (или убирает внешнее).
 * Если помощник ещё не запущен, узел запускает его — одно окно UAC.
 */
export interface FirewallHelperResult {
  changed?: boolean;
  rules?: string[];
  /** Помощник не запустился (окна UAC не было): `ok: false` и настоящая причина в `message` / `message_en`. */
  ok?: boolean;
  helper_started?: boolean;
  /** `unavailable` — не удалось запустить (например, `install_not_protected`), `cancelled` — отклонили в окне UAC. */
  status?: string;
  /** `install_not_protected` — программа лежит в папке, доступной на запись без прав администратора. */
  reason?: string;
  message?: string;
  message_en?: string;
}

export async function applyFirewallRuleViaHelper(
  rule: 'lan' | 'external',
  enabled = true
): Promise<FirewallHelperResult> {
  return nodeApi('/api/network/firewall/helper', 'POST', { rule, enabled });
}

export interface FirewallElevatedInfo {
  is_windows: boolean;
  /** Помощник администратора можно запустить (программа установлена для всех пользователей). */
  helper_available: boolean;
  /** Windows считает сеть общедоступной; null — неизвестно. */
  network_public: boolean | null;
}

export async function fetchFirewallElevatedInfo(): Promise<FirewallElevatedInfo> {
  return fetchJson('/api/network/firewall/elevated');
}

/** Правило брандмауэра без помощника: узел показывает запрос Windows (UAC) и отвечает, чем кончился запуск. */
export async function applyFirewallRuleElevated(
  rule: 'lan' | 'external',
  enabled = true
): Promise<{ ok: boolean; status: string; exit_code: number | null; message: string; message_en: string }> {
  return nodeApi('/api/network/firewall/elevated', 'POST', { rule, enabled });
}

// ---------- Проверка сети и карта связи ----------

const DIAG_STATUSES: DiagStatus[] = ['ok', 'warn', 'fail', 'unknown'];
const CONDITIONS: NetworkCondition[] = ['normal', 'restricted', 'lan_only', 'offline'];
const TOPO_VIA: TopoVia[] = ['same_computer', 'lan', 'ipv6', 'internet', 'ygg', 'onion', 'relay', 'none'];
const TOPO_EDGE_STATUS: TopoEdgeStatus[] = ['ok', 'stale', 'failing', 'never', 'unknown'];
const TOPO_EDGE_KIND: TopoEdgeKind[] = ['family', 'contact', 'hub_link', 'nearby'];
const TOPO_NODE_KIND: TopoNodeKind[] = ['this', 'family', 'contact', 'nearby'];

/** Старый узел не знает новых маршрутов: 404/405/501 — это «недоступно на этом узле», а не сбой. */
const isMissingRoute = (e: unknown) => e instanceof ApiError && (e.status === 404 || e.status === 405 || e.status === 501);

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const oneOf = <T extends string>(v: unknown, list: T[], fallback: T): T => (list.includes(v as T) ? (v as T) : fallback);

export function parseNetDiagnosis(d: any): NetDiagnosis {
  const checks: NetDiagCheck[] = (Array.isArray(d?.checks) ? d.checks : []).map((c: any) => ({
    code: str(c?.code),
    status: oneOf(c?.status, DIAG_STATUSES, 'unknown'),
    reason: str(c?.reason),
    title: str(c?.title),
    detail: str(c?.detail),
    fix_hint: str(c?.fix_hint) || null,
  }));
  return {
    condition: oneOf(d?.condition, DIAG_STATUSES, 'unknown'),
    network_condition: CONDITIONS.includes(d?.network_condition) ? d.network_condition : null,
    checked_at: num(d?.checked_at) ?? Math.floor(Date.now() / 1000),
    checks,
  };
}

export function parseNetTopology(d: any): NetTopology {
  const nodes: TopoNode[] = (Array.isArray(d?.nodes) ? d.nodes : []).map((n: any) => ({
    id: str(n?.id),
    kind: oneOf(n?.kind, TOPO_NODE_KIND, 'other'),
    name: str(n?.name),
    short_id: str(n?.short_id) || null,
    roles: Array.isArray(n?.roles) ? n.roles.filter((r: unknown) => typeof r === 'string') : [],
    online: typeof n?.online === 'boolean' ? n.online : null,
    address_kind: str(n?.address_kind),
    relation: str(n?.relation) || null,
  }));
  const edges: TopoEdge[] = (Array.isArray(d?.edges) ? d.edges : []).map((e: any) => ({
    from: str(e?.from),
    to: str(e?.to),
    kind: oneOf(e?.kind, TOPO_EDGE_KIND, 'family'),
    via: oneOf(e?.via, TOPO_VIA, 'none'),
    status: oneOf(e?.status, TOPO_EDGE_STATUS, 'unknown'),
    last_contact_ago: num(e?.last_contact_ago),
    last_sync_ago: num(e?.last_sync_ago),
    last_inbound_ago: num(e?.last_inbound_ago),
    seen_nearby: !!e?.seen_nearby,
    routes: (Array.isArray(e?.routes) ? e.routes : []).filter((r: unknown) => TOPO_VIA.includes(r as TopoVia)),
    queued: num(e?.queued) ?? 0,
  }));
  const t = d?.truncated || {};
  return {
    checked_at: num(d?.checked_at) ?? Math.floor(Date.now() / 1000),
    this: d?.this && typeof d.this === 'object' ? d.this : {},
    nodes,
    edges,
    truncated: { family: num(t.family) ?? 0, contacts: num(t.contacts) ?? 0, nearby: num(t.nearby) ?? 0 },
  };
}

/** Проверка сети (до ~3,5 с). Старый узел без маршрута даёт `unavailable`; прочие сбои — ApiError. */
/**
 * Проверка сети. `fresh` — человек сам нажал «Проверить ещё раз»: узел читает профиль сети и сторонние
 * брандмауэры заново, а не отдаёт сохранённый за последнюю минуту ответ.
 */
export async function fetchNetworkDiagnose(fresh = false): Promise<NodeFeature<NetDiagnosis>> {
  try {
    return {
      state: 'ok',
      data: parseNetDiagnosis(await fetchJson(fresh ? '/api/network/diagnose?fresh=1' : '/api/network/diagnose')),
    };
  } catch (e) {
    if (isMissingRoute(e)) return { state: 'unavailable' };
    throw e;
  }
}

/** Карта связи семьи, контактов и соседей. Старый узел без маршрута даёт `unavailable`. */
export async function fetchNetworkTopology(): Promise<NodeFeature<NetTopology>> {
  try {
    return { state: 'ok', data: parseNetTopology(await fetchJson('/api/network/topology')) };
  } catch (e) {
    if (isMissingRoute(e)) return { state: 'unavailable' };
    throw e;
  }
}

export function photoRawUrl(path: string): string {
  return `/api/photos/raw?path=${encodeURIComponent(path)}`;
}

// ---------- Внешние потоки и плагины ----------

export interface MediaSource {
  source_id: string;
  title: string;
  url: string;
  kind: string;
  created_at: string;
}

export async function fetchMediaSources(): Promise<MediaSource[]> {
  const data = await fetchJson('/api/media');
  return (data && data.sources) || [];
}

export async function addMediaSource(title: string, url: string): Promise<MediaSource> {
  return fetchJson('/api/media', 'POST', { title, url });
}

export async function deleteMediaSource(id: string): Promise<void> {
  await fetchJson(`/api/media/${encodeURIComponent(id)}`, 'DELETE');
}

export interface PluginCatalogItem {
  id: string;
  title: string;
  kind: string;
  description: string;
  exts: string[];
  codecs: string[];
  os: string[];
  version: string;
  size: string;
  status: 'installed' | 'available' | 'planned';
  installed: any | null;
}

export async function fetchPlugins(): Promise<PluginCatalogItem[]> {
  const data = await fetchJson('/api/plugins');
  return (data && data.plugins) || [];
}

export async function installPlugin(id: string): Promise<void> {
  await fetchJson('/api/plugins/install', 'POST', { id });
}

export async function removePlugin(id: string): Promise<void> {
  await fetchJson(`/api/plugins/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Обновление приложения ----------

export interface UpdateInfo {
  current: string;
  latest: string;
  available: boolean;
  notes: string;
  asset_url: string | null;
  asset_name: string | null;
  sha256: string | null;
  /** Установленная в Program Files программа: обновление ставится установщиком (окно UAC). */
  via_installer?: boolean;
}

export async function checkUpdate(): Promise<UpdateInfo> {
  return fetchJson('/api/update/check');
}

/** Загрузка одного файла офлайн-обновления (программа, манифест или подпись) в промежуточную папку узла. */
export async function stageUpdateFile(kind: string, file: File): Promise<void> {
  await request(`/api/update/stage?kind=${encodeURIComponent(kind)}`, { method: 'POST', body: file });
}

/** Ответ на установку обновления: `installer` — запущен подписанный установщик (программа в Program Files, окно UAC). */
export interface ApplyUpdateResult {
  ok: boolean;
  restarting?: boolean;
  installing?: boolean;
  installer?: boolean;
  version?: string;
}

export async function applyUpdate(): Promise<ApplyUpdateResult> {
  return fetchJson('/api/update/apply', 'POST', {});
}

// ---------- Режим установки (блок 28) ----------

export interface InstallInfo {
  mode: 'installed' | 'legacy' | 'portable' | 'other';
  windows: boolean;
  notice: boolean;
  message: string;
  message_en: string;
  can_install: boolean;
  update_via_installer: boolean;
  exe_dir: string | null;
  data_dir: string;
}

export interface InstallerRun {
  state: 'none' | 'waiting' | 'installing' | 'cancelled' | 'failed' | 'finished';
  version?: string;
  silent?: boolean;
  exit_code?: number | null;
}

export async function fetchInstallInfo(): Promise<InstallInfo> {
  return fetchJson('/api/app/install');
}

export async function installNoticeSeen(): Promise<InstallInfo> {
  return fetchJson('/api/app/install/notice-seen', 'POST', {});
}

/** Скачать последний подписанный установщик и запустить мастер установки (portable и прежняя установка). */
export async function installApp(): Promise<void> {
  await fetchJson('/api/app/install', 'POST', {});
}

export async function fetchInstallerRun(): Promise<InstallerRun> {
  return fetchJson('/api/update/installer');
}

// ---------- Сеть ----------

// ---------- Звонки ----------

export async function sendCallSignal(
  toDevice: string,
  kind: 'ring' | 'offer' | 'answer' | 'ice' | 'hangup' | 'decline' | 'busy',
  callId?: string,
  data: unknown = {}
): Promise<void> {
  if (!toDevice) return;
  await fetchJson('/api/calls/signal', 'POST', {
    to_device: toDevice,
    call_id: callId || null,
    kind,
    data,
  });
}

// ---------- Безопасность узла ----------

export interface NodeSecurityStatus {
  password_enabled: boolean;
  totp_enabled: boolean;
  recovery_codes_left: number;
  min_password_len: number;
  confirm_dangerous?: boolean;
  locked?: boolean;
}

export async function fetchSecurityStatus(): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/status');
}

// ---------- Упорядочивание медиатеки (организатор) ----------

export interface OrgExcludes {
  masks: string[];
  min_size: number;
  max_size: number;
  min_age_days: number;
  max_age_days: number;
}

export interface OrgProfile {
  profile_id?: string;
  builtin?: boolean;
  created_at?: number;
  updated_at?: number;
  name: string;
  principle: string;
  template: string;
  sources: string[];
  dest_root: string;
  exclude: OrgExcludes;
  types: string[];
  mode: 'copy' | 'move' | string;
  conflict_policy: 'rename' | 'skip' | 'keep_newer' | 'keep_both' | string;
  duplicate_policy: 'skip' | 'quarantine' | 'keep' | string;
  project: string;
  max_depth: number;
  max_files: number;
}

export interface OrgSummary {
  total: number;
  move: number;
  copy: number;
  skip: number;
  quarantine: number;
  conflicts: number;
  duplicates: number;
  warnings: number;
  bytes: number;
  excluded: number;
  unreadable_dirs: number;
  skipped_links: number;
  truncated: boolean;
  depth_limited: boolean;
  free_bytes: number;
  needed_bytes: number;
  enough_space: boolean;
  notes: string[];
}

export interface OrgWarning {
  code: string;
  text: string;
}

export interface OrgOp {
  seq: number;
  kind: 'copy' | 'move' | 'skip' | 'quarantine' | string;
  src: string;
  dst: string;
  state: string;
  size: number;
  mtime: number;
  conflict: string;
  conflict_text: string;
  reason: string;
  reason_text: string;
  dup_of: string;
  warnings: OrgWarning[];
  date: string;
  date_source: string;
}

export interface OrgOpsPage {
  batch_id: string;
  state: string;
  filter: string;
  page: number;
  page_size: number;
  total: number;
  pages: number;
  ops: OrgOp[];
}

/** Живые счётчики операций пакета (из журнала, обновляются после каждой операции). */
export interface OrgProgress {
  total: number;
  done: number;
  skipped: number;
  busy: number;
  failed: number;
  pending: number;
  in_progress: number;
  rolled_back: number;
  rollback_skipped: number;
  bytes_done: number;
}

export interface OrgBatch {
  batch_id: string;
  state: string;
  mode: string;
  sources: string[];
  ops_total: number;
  bytes_total: number;
  profile: OrgProfile;
  summary: OrgSummary;
  created_at: number;
  /** Причина остановки: interrupted (обрыв процесса), busy и т. п. */
  error: string;
  /** Файл, над которым идёт работа (может отставать на доли секунды). */
  current_path: string;
  ops_done: number;
  bytes_done: number;
  /** Для пакета сейчас выполняется задача узла. */
  running: boolean;
  job: 'apply' | 'rollback' | null;
  pause_requested: boolean;
  progress: OrgProgress;
}

export interface OrgApplyResult {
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
}

export interface OrgRollbackSkip {
  op_id: number;
  kind: string;
  src: string;
  dst: string;
  error: string;
}

export interface OrgRollbackResult {
  batch_id: string;
  state: string;
  rolled_back: number;
  rollback_skipped: number;
  /** Список пропусков приходит только в синхронном ответе; при откате в фоне его нет. */
  skipped: OrgRollbackSkip[];
  replaced_restored?: number;
  /** Первая причина пропуска (код), если список пропусков недоступен. */
  error?: string;
}

/** Ответ 202: работа запущена в фоне, ход и итог смотреть через GET пакета. */
export interface OrgRunAccepted {
  batch_id: string;
  state: string;
  background: true;
  job: 'apply' | 'rollback';
  total: number | null;
}

export interface OrgRunOptions {
  /** Число операций из предпросмотра: не совпало с пакетом на узле — 409. */
  confirm_ops?: number;
  background?: boolean;
}

export function isRunAccepted(res: unknown): res is OrgRunAccepted {
  return !!res && typeof res === 'object' && (res as { background?: unknown }).background === true;
}

export interface OrgJournalBatch {
  batch_id: string;
  profile_id: string | null;
  state: string;
  mode: string;
  ops_total: number;
  ops_done: number;
  ops_skipped: number;
  ops_failed: number;
  bytes_total: number;
  bytes_done: number;
  error: string;
  created_at: number;
  confirmed_at: number | null;
  started_at: number | null;
  finished_at: number | null;
  rolled_back_at: number | null;
}

export interface OrgQuarantineItem {
  quarantine_id: number;
  batch_id: string;
  op_id: number | null;
  original_path: string;
  quarantine_path: string;
  size: number;
  sha256: string;
  state: 'held' | 'restored' | 'purged' | string;
  created_at: number;
  expires_at: number;
  restored_at: number | null;
  restored_path: string;
  purged_at: number | null;
  error: string;
}

export type OrgOpFilter = 'all' | 'conflicts' | 'warnings' | 'duplicates' | 'skipped';

/** Поля профиля без служебных (profile_id, builtin, даты) — их принимают PUT и preview. */
function profilePayload(p: OrgProfile): Record<string, unknown> {
  const { profile_id: _id, builtin: _b, created_at: _c, updated_at: _u, ...rest } = p;
  return rest;
}

export const organizerApi = {
  profiles: (): Promise<{ profiles: OrgProfile[] }> => fetchJson('/api/organizer/profiles'),

  updateProfile: async (p: OrgProfile): Promise<OrgProfile> => {
    const id = encodeURIComponent(p.profile_id || '');
    return fetchJson(`/api/organizer/profiles/${id}`, 'PUT', profilePayload(p));
  },

  preview: (profileId: string): Promise<{ batch_id: string; summary: OrgSummary }> =>
    fetchJson('/api/organizer/preview', 'POST', { profile_id: profileId }),

  batch: (id: string): Promise<OrgBatch> => fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}`),

  ops: (id: string, page = 1, filter: OrgOpFilter = 'all'): Promise<OrgOpsPage> =>
    fetchJson(
      `/api/organizer/batches/${encodeURIComponent(id)}/ops?page=${page}&filter=${encodeURIComponent(filter)}`
    ),

  discard: (id: string): Promise<{ ok: boolean }> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}`, 'DELETE'),

  apply: (id: string, opts: OrgRunOptions = {}): Promise<OrgApplyResult | OrgRunAccepted> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}/apply`, 'POST', opts),

  /** Продолжить после паузы, сбоя или обрыва процесса (тот же обработчик, что и apply). */
  resume: (id: string, opts: OrgRunOptions = {}): Promise<OrgApplyResult | OrgRunAccepted> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}/resume`, 'POST', opts),

  /** Остановить применение после текущей операции (пакет перейдёт в paused). */
  pause: (id: string): Promise<{ paused: boolean }> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}/pause`, 'POST', {}),

  /** Отменить ещё не начатый план (состояние planned). */
  cancel: (id: string): Promise<{ ok: boolean; state: string }> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}/cancel`, 'POST', {}),

  /** Остановить построение плана. */
  previewCancel: (): Promise<{ cancelled: boolean }> => fetchJson('/api/organizer/preview/cancel', 'POST', {}),

  rollback: (id: string, opts: Pick<OrgRunOptions, 'background'> = {}): Promise<OrgRollbackResult | OrgRunAccepted> =>
    fetchJson(`/api/organizer/batches/${encodeURIComponent(id)}/rollback`, 'POST', opts),

  journal: (limit = 50): Promise<{ batches: OrgJournalBatch[] }> =>
    fetchJson(`/api/organizer/journal?limit=${limit}`),

  quarantine: (): Promise<{ items: OrgQuarantineItem[] }> => fetchJson('/api/organizer/quarantine'),

  restore: (id: number): Promise<{ restored_path: string }> =>
    fetchJson(`/api/organizer/quarantine/${id}/restore`, 'POST', {}),

  purge: (): Promise<{ purged: number; bytes: number; failed: unknown[] }> =>
    fetchJson('/api/organizer/quarantine/purge', 'POST', {}),
};

// Документы и книги, найденные на этом устройстве.
export interface DeviceDoc {
  id: string;
  name: string;
  ext: string;
  size: number;
  mtime: number;
  kind: 'book' | 'document';
  folder: string;
}

export async function fetchDeviceDocs(): Promise<{ items: DeviceDoc[]; scanned: boolean }> {
  const data = await fetchJson('/api/docs');
  return { items: data?.items || [], scanned: !!data?.scanned };
}

export async function startDeviceDocsScan(): Promise<void> {
  await fetchJson('/api/docs/scan', 'POST', {});
}

export async function fetchDeviceDocsScanStatus(): Promise<{ running: boolean; found: number; error?: string | null }> {
  return fetchJson('/api/docs/scan/status');
}

export async function setDeviceDocKind(id: string, kind: 'book' | 'document'): Promise<void> {
  await fetchJson(`/api/docs/${encodeURIComponent(id)}/kind`, 'POST', { kind });
}

export async function openDeviceDoc(id: string): Promise<void> {
  await fetchJson(`/api/docs/${encodeURIComponent(id)}/open`, 'POST', {});
}

export async function revealDeviceDoc(id: string): Promise<void> {
  await fetchJson(`/api/docs/${encodeURIComponent(id)}/reveal`, 'POST', {});
}

export function deviceDocUrl(id: string): string {
  return `/api/docs/${encodeURIComponent(id)}/content`;
}

export interface TrashedChat {
  conversation_id: string;
  title: string;
  deleted_at: string;
  purge_at: string | null;
}

export async function fetchTrashedChats(): Promise<TrashedChat[]> {
  return (await fetchJson('/api/chats/trash')).chats ?? [];
}

export async function restoreChat(chatId: string): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/restore`, 'POST', {});
}

export interface FamilyOwnership {
  me: string;
  voters: string[];
  /** Бывшие детские устройства, которые главное ещё не подтвердило как взрослые. */
  unconfirmed: string[];
  votes_needed: number | null;
  votes: { by: string; to: string }[];
  owner_device_id: string;
  backup_device_id: string | null;
  has_recovery_code: boolean;
  outdated: string[];
}

export async function fetchOwnership(): Promise<FamilyOwnership> {
  return fetchJson('/api/family/ownership');
}

export async function setBackupDevice(deviceId: string | null, proof: Record<string, string> = {}): Promise<void> {
  await fetchJson('/api/family/backup', 'POST', { ...proof, device_id: deviceId });
}

export async function transferOwnership(deviceId: string, proof: Record<string, string> = {}): Promise<void> {
  await fetchJson('/api/family/transfer', 'POST', { ...proof, device_id: deviceId });
}

export async function newRecoveryCode(proof: Record<string, string> = {}): Promise<string> {
  return (await fetchJson('/api/family/recovery-code', 'POST', proof)).code;
}

export async function voteMainDevice(deviceId: string | null, proof: Record<string, string>): Promise<void> {
  await fetchJson('/api/family/vote', 'POST', { ...proof, device_id: deviceId });
}

export interface FamilyPassport {
  has_recovery_code: boolean;
  made_at: number | null;
  exported_at: number | null;
}

export async function fetchPassport(): Promise<FamilyPassport> {
  return fetchJson('/api/family/passport');
}

export async function exportPassport(): Promise<{ file_name: string; data: string }> {
  return fetchJson('/api/family/passport/export', 'POST', {});
}

export interface PassportRestored {
  contacts: number;
  contacts_skipped: boolean;
  notes: number;
  tasks: number;
  calendar: number;
  devices: string[];
}

export async function restorePassport(data: string, code: string, proof: Record<string, string>): Promise<PassportRestored> {
  return fetchJson('/api/family/passport/restore', 'POST', { ...proof, data, code });
}

export async function confirmAdultDevice(deviceId: string, proof: Record<string, string> = {}): Promise<void> {
  await fetchJson('/api/family/confirm-adult', 'POST', { ...proof, device_id: deviceId });
}

export async function takeoverFamily(code: string, proof: Record<string, string> = {}): Promise<void> {
  await fetchJson('/api/family/takeover', 'POST', { ...proof, code });
}

export async function reportDevice(deviceId: string): Promise<void> {
  await fetchJson('/api/family/report', 'POST', { device_id: deviceId });
}
