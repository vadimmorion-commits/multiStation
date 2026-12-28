// Корзина телефона (Android 11+): удаление подтверждает сама система.

interface TrashBridge {
  trashInfo?: () => string;
  trashResolvable?: (json: string) => string;
  trashMedia?: (json: string) => void;
  setTrashDays?: (days: number) => void;
  emptyTrash?: () => void;
}

const bridge = (): TrashBridge | undefined => (window as unknown as { __dppMedia?: TrashBridge }).__dppMedia;

export interface TrashInfo {
  supported: boolean;
  days: number;
  count: number;
}

export function trashInfo(): TrashInfo | null {
  try {
    const v = bridge()?.trashInfo?.();
    return v ? (JSON.parse(v) as TrashInfo) : null;
  } catch {
    return null;
  }
}

/** Какие из этих файлов лежат в медиатеке телефона и могут уйти в системную корзину. */
export function phoneTrashable(ids: string[]): string[] {
  try {
    return JSON.parse(bridge()?.trashResolvable?.(JSON.stringify(ids)) || '[]') as string[];
  } catch {
    return [];
  }
}

export const trashOnPhone = (ids: string[]) => bridge()?.trashMedia?.(JSON.stringify(ids));
export const setTrashDays = (days: number) => bridge()?.setTrashDays?.(days);
export const emptyPhoneTrash = () => bridge()?.emptyTrash?.();
