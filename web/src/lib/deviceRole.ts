// Роль этого устройства (взрослый или детский профиль) из подписанной политики узла: /api/roles/policy.
// Интерфейс только подсказывает и прячет недоступное; запреты действуют в узле (src/child_mode.rs).
import { useEffect, useState } from 'react';
import { nodeApi } from '../api';

export interface ChildRestrictions {
  blockedPaths: string[];
  allowNewDevices: boolean;
  allowFileDelete: boolean;
}

export interface DeviceRole {
  loaded: boolean;
  /** Детский профиль (неподтверждённая политика тоже считается детской). */
  child: boolean;
  restrictions: ChildRestrictions;
}

const ADULT: DeviceRole = {
  loaded: false,
  child: false,
  restrictions: { blockedPaths: [], allowNewDevices: true, allowFileDelete: true },
};

export function parseRole(r: any): DeviceRole {
  const policy = r?.policy || {};
  const res = policy.restrictions || {};
  const child = policy.role === 'child' || r?.state === 'policy_not_received';
  return {
    loaded: true,
    child,
    restrictions: {
      blockedPaths: Array.isArray(res.blocked_paths) ? res.blocked_paths.filter((p: unknown) => typeof p === 'string') : [],
      allowNewDevices: child ? res.allow_new_devices === true : true,
      allowFileDelete: child ? res.allow_file_delete === true : true,
    },
  };
}

let cached: DeviceRole = ADULT;
const listeners = new Set<(r: DeviceRole) => void>();
/** Первое чтение роли — одно на всех подписчиков: у локального API есть предел частоты запросов. */
let firstLoad: Promise<DeviceRole> | null = null;

/** Перечитать роль (после смены роли в «Родительском режиме»). */
export function reloadDeviceRole(): Promise<DeviceRole> {
  return nodeApi('/api/roles/policy')
    .then((r) => {
      cached = parseRole(r);
      listeners.forEach((l) => l(cached));
      return cached;
    })
    .catch(() => cached);
}

export function useDeviceRole(): DeviceRole {
  const [role, setRole] = useState<DeviceRole>(cached);
  useEffect(() => {
    listeners.add(setRole);
    if (!cached.loaded && !firstLoad) {
      firstLoad = reloadDeviceRole().finally(() => {
        firstLoad = null;
      });
    } else if (cached.loaded) {
      setRole(cached);
    }
    return () => {
      listeners.delete(setRole);
    };
  }, []);
  return role;
}
