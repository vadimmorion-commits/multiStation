// Данные семьи (сети) и её устройств из настоящего API узла: /api/status, /api/aliases.
// Статус и время последней синхронизации берутся из таблицы peer_sync, а не придумываются на клиенте.
import { useCallback, useEffect, useRef, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { NetworkDevice } from '../types';

export type DeviceStatus = 'active' | 'pending' | 'revoked';
export type Reachability = 'self' | 'online' | 'error' | 'stale' | 'never';

export interface FamilyDevice {
  id: string;
  name: string;
  alias: string;
  status: DeviceStatus;
  address: string;
  joinedAt: string;
  lastSyncAt: string | null;
  lastSyncError: string | null;
  transport: string;
  capabilities: string[];
  isMe: boolean;
  isOwner: boolean;
  reach: Reachability;
}

export interface FamilyState {
  loaded: boolean;
  /** Узел не ответил: данные могли устареть. */
  failed: boolean;
  myId: string;
  myName: string;
  network: { id: string; name: string; ownerId: string } | null;
  isOwner: boolean;
  devices: FamilyDevice[];
}

/** Сколько без успешной синхронизации устройство ещё считается «на связи» (фоновая синхронизация идёт раз в 1–5 минут). */
export const ONLINE_WINDOW_MS = 15 * 60 * 1000;

const EMPTY: FamilyState = {
  loaded: false,
  failed: false,
  myId: '',
  myName: '',
  network: null,
  isOwner: false,
  devices: [],
};

export function reachOf(d: { isMe: boolean; lastSyncAt: string | null; lastSyncError: string | null }, now = Date.now()): Reachability {
  if (d.isMe) return 'self';
  if (d.lastSyncError) return 'error';
  if (!d.lastSyncAt) return 'never';
  const t = new Date(d.lastSyncAt).getTime();
  if (Number.isNaN(t)) return 'never';
  return now - t <= ONLINE_WINDOW_MS ? 'online' : 'stale';
}

export function parseFamily(status: any, aliases: any[]): FamilyState {
  const myId: string = status?.identity?.device_id || '';
  const myName: string = status?.identity?.name || '';
  const net = status?.network; // [network_id, name, owner_device_id] либо null
  const network = Array.isArray(net) && net.length >= 3 ? { id: String(net[0]), name: String(net[1]), ownerId: String(net[2]) } : null;
  const aliasOf = new Map<string, string>(aliases.map((a: any) => [String(a.device_id), String(a.alias || '')]));
  const devices: FamilyDevice[] = (status?.devices || []).map((d: any) => {
    const base = {
      isMe: d.device_id === myId,
      lastSyncAt: (d.last_sync_at as string) || null,
      lastSyncError: (d.last_sync_error as string) || null,
    };
    return {
      id: String(d.device_id),
      name: String(d.name || d.device_id),
      alias: aliasOf.get(String(d.device_id)) || '',
      status: (d.status as DeviceStatus) || 'active',
      address: String(d.address || ''),
      joinedAt: String(d.joined_at || ''),
      transport: String(d.transport || ''),
      capabilities: Array.isArray(d.capabilities) ? d.capabilities.map(String) : [],
      isOwner: !!network && d.device_id === network.ownerId,
      reach: reachOf(base),
      ...base,
    };
  });
  // Этот компьютер показывается всегда, даже пока сеть не создана и таблица устройств пуста.
  if (myId && !devices.some((d) => d.id === myId)) {
    devices.unshift({
      id: myId,
      name: myName || myId,
      alias: aliasOf.get(myId) || '',
      status: 'active',
      address: String(status?.node?.peer_url || ''),
      joinedAt: '',
      lastSyncAt: null,
      lastSyncError: null,
      transport: 'lan',
      capabilities: [],
      isMe: true,
      isOwner: !!network && myId === network.ownerId,
      reach: 'self',
    });
  }
  return { loaded: true, failed: false, myId, myName, network, isOwner: !!network && network.ownerId === myId, devices };
}

/** Загружает и периодически обновляет данные семьи. Пока вкладка скрыта, опрос не идёт. */
export function useFamily(pollMs = 10000): { state: FamilyState; reload: () => Promise<void> } {
  const [state, setState] = useState<FamilyState>(EMPTY);
  const alive = useRef(true);

  const reload = useCallback(async () => {
    try {
      const [status, al] = await Promise.all([nodeApi('/api/status'), nodeApi('/api/aliases').catch(() => ({ aliases: [] }))]);
      if (alive.current) setState(parseFamily(status, al?.aliases || []));
    } catch {
      if (alive.current) setState((s) => ({ ...s, loaded: true, failed: true }));
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    void reload();
    const timer = window.setInterval(() => {
      if (document.visibilityState !== 'hidden') void reload();
    }, pollMs);
    return () => {
      alive.current = false;
      window.clearInterval(timer);
    };
  }, [reload, pollMs]);

  return { state, reload };
}

export function displayName(d: Pick<FamilyDevice, 'alias' | 'name'>): string {
  return d.alias || d.name;
}

/**
 * Прежняя запись того же устройства: после переустановки программы оно приходит в семью с новым ключом, а старая
 * запись остаётся. Признак: то же имя и тот же адрес, но есть действующая запись, присоединённая позже.
 */
export function replacedBy(d: FamilyDevice, devices: FamilyDevice[]): FamilyDevice | null {
  if (d.status !== 'active' || d.isMe || !d.address || !d.joinedAt) return null;
  return (
    devices.find(
      (o) => o.id !== d.id && o.status === 'active' && !o.isMe && o.name === d.name && o.address === d.address && o.joinedAt > d.joinedAt
    ) || null
  );
}

/** «25 декабря, 17:09» — когда устройство присоединили. */
export function joinedDate(iso: string, lang: Lang): string {
  const t = new Date(iso);
  if (Number.isNaN(t.getTime())) return '';
  return t.toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-GB', { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' });
}

/** «только что», «5 мин назад», «вчера в 14:05» и т. п. */
export function ago(iso: string | null, lang: Lang, now = Date.now()): string {
  const ru = lang === 'ru';
  if (!iso) return ru ? 'ещё не было' : 'never';
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return iso;
  const diff = Math.max(0, now - t);
  const min = Math.floor(diff / 60000);
  if (min < 1) return ru ? 'только что' : 'just now';
  if (min < 60) return ru ? `${min} мин назад` : `${min} min ago`;
  const h = Math.floor(min / 60);
  if (h < 24) return ru ? `${h} ч назад` : `${h} h ago`;
  return new Date(t).toLocaleString(ru ? 'ru-RU' : 'en-GB', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

/** Адрес узла-владельца из кода приглашения (`dpp://invite/<base64url JSON>[.ключ]`), либо null, если код не разобрать. */
export function inviteAddress(code: string): string | null {
  try {
    const m = /^dpp:\/\/invite\/([A-Za-z0-9_-]+)/.exec(code.trim());
    if (!m) return null;
    const b64 = m[1].replace(/-/g, '+').replace(/_/g, '/');
    const bin = atob(b64 + '='.repeat((4 - (b64.length % 4)) % 4));
    const json = new TextDecoder().decode(Uint8Array.from(bin, (c) => c.charCodeAt(0)));
    const url = JSON.parse(json)?.url;
    return typeof url === 'string' && url ? url : null;
  } catch {
    return null;
  }
}

/** Адрес виден только внутри домашней сети: 192.168.x.x, 10.x, 172.16-31.x, 169.254.x.x, localhost, имя .local. IPv6 и публичные адреса сюда не относятся. */
export function isPrivateAddress(url: string): boolean {
  let host = '';
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    return false;
  }
  if (host === 'localhost' || host.endsWith('.local')) return true;
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(host);
  if (!m) return false;
  const a = Number(m[1]);
  const b = Number(m[2]);
  return a === 10 || a === 127 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 169 && b === 254);
}

/** Адрес этого же компьютера (localhost, 127.x.x.x, ::1): для другого устройства он бесполезен, а подсказка про сеть была бы лишней. */
export function isLoopbackAddress(url: string): boolean {
  let host = '';
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    return false;
  }
  return host === 'localhost' || host === '[::1]' || host === '::1' || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host);
}

/** Устройства семьи в формате карты сети (только действующие). */
export function toMapDevices(devices: FamilyDevice[], lang: Lang): NetworkDevice[] {
  return devices
    .filter((d) => d.status === 'active')
    .map((d) => ({
      id: d.id,
      name: displayName(d),
      alias: d.alias || d.name,
      role: d.isMe ? ('owner' as const) : ('family' as const),
      online: d.reach === 'self' || d.reach === 'online',
      activeTransport: d.transport === 'lan' ? ('lan_http' as const) : ('https_direct' as const),
      address: d.address,
      lastSync: d.isMe ? (lang === 'ru' ? 'это устройство' : 'this device') : ago(d.lastSyncAt, lang),
      scopes: [
        ...(d.capabilities.includes('messaging') ? (['messenger'] as const) : []),
        ...(d.capabilities.includes('streaming') ? (['media'] as const) : []),
        ...(d.capabilities.includes('file_transfer') ? (['disks'] as const) : []),
      ],
      isCurrent: d.isMe,
    }));
}
