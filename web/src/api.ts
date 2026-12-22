// Мост к API узла: гидрация реальных данных в состояние интерфейса.
// Ответы сервера читаются свободно (any) и приводятся к типам types.ts;
// при пустом ответе интерфейс продолжает показывать демо-данные seedData.

export type Lang = 'ru' | 'en';

async function fetchJson(path: string, method?: string, body?: unknown): Promise<any> {
  const res = await fetch(path, {
    method: method || 'GET',
    headers: body !== undefined ? { 'Content-Type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  let data: any = null;
  try {
    data = await res.json();
  } catch {
    // пустой ответ
  }
  if (!res.ok) {
    throw new Error((data && data.error) || `HTTP ${res.status}`);
  }
  return data;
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

function mapChat(c: any): any {
  return {
    id: c.conversation_id,
    title: c.title || 'Чат',
    kind: 'direct' as const,
    deviceLabel: '',
    online: true,
    peerStatus: 'online' as const,
    pinned: false,
    unread: 0,
    lastTime: timeOf(c.last_at),
    members: [],
    messages: [],
    messageCount: c.message_count || 0,
    lastBody: c.last_body || '',
  };
}

export function mapMessage(m: any, myId: string | null, names?: Record<string, string>): any {
  // Статус берём у сервера: read -> прочитано, delivery_status=delivered -> доставлено, иначе в очереди.
  const status = m.read ? 'read' : m.delivery_status === 'delivered' ? 'delivered' : 'queued';
  return {
    id: m.message_id,
    senderId: m.sender_device_id,
    senderName:
      m.sender_device_id === myId
        ? 'Я'
        : names?.[m.sender_device_id] || m.sender_name || (m.sender_device_id || '').slice(0, 8),
    isMe: m.sender_device_id === myId,
    text: m.body || '',
    time: timeOf(m.created_at),
    dateGroup: (m.created_at || '').slice(0, 10),
    status: status as 'read' | 'delivered' | 'queued',
    reactions: [],
  };
}

export async function fetchMessages(
  chatId: string,
  myId: string | null,
  names?: Record<string, string>
): Promise<any[]> {
  const res = await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/messages`);
  return (res.messages || []).map((m: any) => mapMessage(m, myId, names));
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
  out.devices = (status?.devices || []).map((d: any) => mapDevice(d, out.myDeviceId || ''));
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
    priority: 'normal' as const,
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
    updatedAt: f.updated_at || '',
    ownerDevice: f.owner_device_id || '',
    storagePolicy: 'keep' as const,
    sharedScope: 'private' as const,
    chunksTotal: Number(f.chunks_total) || 0,
    chunksSynced: Number(f.chunks_synced) || 0,
    sha256: f.sha256 || '',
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
    return {
      id: e.event_id,
      title: e.title || '',
      day: Number.isNaN(d.getTime()) ? 1 : d.getDate(),
      time: Number.isNaN(d.getTime()) ? '' : `${pad(d.getHours())}:${pad(d.getMinutes())}`,
      reminderMin: Number(e.remind_minutes) || 0,
      note: e.notes || '',
      done: Boolean(e.done),
    };
  });
  return out;
}

export async function createEvent(title: string, day: number, time: string, note: string): Promise<void> {
  const now = new Date();
  const [hh, mm] = (time || '12:00').split(':');
  const dt = new Date(now.getFullYear(), now.getMonth(), day, Number(hh) || 12, Number(mm) || 0);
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

export async function sendMessage(chatId: string, text: string): Promise<void> {
  await fetchJson(`/api/chats/${encodeURIComponent(chatId)}/messages`, 'POST', { body: text });
}

export async function createChat(title: string): Promise<void> {
  await fetchJson('/api/chats', 'POST', { title });
}

// ---------- Заметки ----------

export async function saveNote(id: string | null, title: string, body: string): Promise<void> {
  if (id && !id.startsWith('n-')) await fetchJson(`/api/notes/${encodeURIComponent(id)}`, 'PATCH', { title, body });
  else await fetchJson('/api/notes', 'POST', { title, body });
}

export async function deleteNote(id: string): Promise<void> {
  if (id.startsWith('n-')) return;
  await fetchJson(`/api/notes/${encodeURIComponent(id)}`, 'DELETE');
}

// ---------- Задачи ----------

export async function saveTask(
  id: string | null,
  task: { title: string; done: boolean; dueDate: string; note: string }
): Promise<void> {
  const payload = { title: task.title, done: task.done, due_date: task.dueDate || null, notes: task.note };
  if (id && !id.startsWith('t-')) await fetchJson(`/api/tasks/${encodeURIComponent(id)}`, 'PATCH', payload);
  else if (!id) await fetchJson('/api/tasks', 'POST', payload);
}

export async function toggleTask(
  id: string,
  task: { title: string; done: boolean; dueDate: string; note: string }
): Promise<void> {
  if (id.startsWith('t-')) return;
  await fetchJson(`/api/tasks/${encodeURIComponent(id)}`, 'PATCH', {
    title: task.title,
    done: !task.done,
    due_date: task.dueDate || null,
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
  const res = await fetch(`/api/files?name=${encodeURIComponent(file.name)}&share=${share}`, {
    method: 'POST',
    body: file,
  });
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error((data && data.error) || `HTTP ${res.status}`);
  return data;
}

export async function setFileShare(id: string, shareMode: string): Promise<void> {
  if (id.startsWith('f-')) return;
  await fetchJson(`/api/files/${encodeURIComponent(id)}/share`, 'POST', { share_mode: shareMode });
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

// ---------- Устройства и синхронизация ----------

export async function renameDeviceAlias(id: string, alias: string): Promise<void> {
  await fetchJson('/api/aliases', 'POST', { device_id: id, alias });
}

export async function runSync(): Promise<void> {
  await fetchJson('/api/sync/run', 'POST', {});
}

// ---------- Разрешённые транспорты ----------

export async function fetchTransportSettings(): Promise<{ transport: string; enabled: boolean }[]> {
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

export async function fetchFramePhotos(): Promise<{ path: string; name: string; size?: number; mtime?: number; document?: boolean }[]> {
  const data = await fetchJson('/api/photos/frame');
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
export async function fetchLocalMediaFull(): Promise<{ items: LocalMediaItem[]; tags_pending: number }> {
  const data = await fetchJson('/api/media/local');
  return { items: (data && data.items) || [], tags_pending: (data && data.tags_pending) || 0 };
}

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

export async function revealLocalMedia(id: string): Promise<void> {
  await fetchJson(`/api/media/local/${id}/reveal`, 'POST', {});
}

export async function fetchBackground(): Promise<boolean> {
  return !!(await fetchJson('/api/app/background')).background;
}

export async function saveBackground(background: boolean): Promise<boolean> {
  return !!(await fetchJson('/api/app/background', 'PUT', { background })).background;
}

export async function quitApp(): Promise<void> {
  await fetchJson('/api/app/quit', 'POST', {});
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
  firewall_command: string;
}

export async function fetchLanInfo(): Promise<LanInfo> {
  return fetchJson('/api/network/lan-info');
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
}

export async function checkUpdate(): Promise<UpdateInfo> {
  return fetchJson('/api/update/check');
}

export async function applyUpdate(): Promise<void> {
  await fetchJson('/api/update/apply', 'POST', {});
}

// ---------- Сеть ----------

export async function joinNetwork(inviteCode: string): Promise<any> {
  return fetchJson('/api/network/join', 'POST', { invite_code: inviteCode });
}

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
}

export async function fetchSecurityStatus(): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/status');
}

export async function setNodePassword(currentPassword: string, newPassword: string): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/password', 'POST', {
    current_password: currentPassword || null,
    new_password: newPassword,
  });
}

export async function disableNodePassword(password: string): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/password/disable', 'POST', { password: password || null });
}

export async function setupTotp(password: string): Promise<any> {
  return fetchJson('/api/security/totp/setup', 'POST', { password: password || null });
}

export async function enableTotp(code: string): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/totp/enable', 'POST', { code });
}

export async function disableTotp(password: string): Promise<NodeSecurityStatus> {
  return fetchJson('/api/security/totp/disable', 'POST', { password: password || null });
}
