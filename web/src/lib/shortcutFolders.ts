// Ярлыки «Фото» и «Видео»: какую папку открывать (настройка этого устройства) и отдельные значки на телефоне.

export type ShortcutSection = 'photos' | 'videos';
export type ShortcutFolders = Partial<Record<ShortcutSection, string>>;

const KEY = 'multistation_shortcut_folders_v1';

export function loadShortcutFolders(): ShortcutFolders {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || '{}') as ShortcutFolders;
    return { photos: typeof v.photos === 'string' ? v.photos : undefined, videos: typeof v.videos === 'string' ? v.videos : undefined };
  } catch {
    return {};
  }
}

export function saveShortcutFolder(section: ShortcutSection, folder: string): ShortcutFolders {
  const next = { ...loadShortcutFolders(), [section]: folder || undefined };
  localStorage.setItem(KEY, JSON.stringify(next));
  return next;
}

/** Мост Android: значки «Фото» и «Видео» на домашнем экране. */
export interface IconBridge {
  shortcutIcons?: () => string;
  setShortcutIcon?: (section: string, on: boolean) => void;
}

export const iconBridge = (): IconBridge | undefined => (window as unknown as { __dppMedia?: IconBridge }).__dppMedia;

export function readShortcutIcons(): Record<ShortcutSection, boolean> | null {
  const b = iconBridge();
  if (!b?.shortcutIcons || !b.setShortcutIcon) return null;
  try {
    const v = JSON.parse(b.shortcutIcons()) as Partial<Record<ShortcutSection, boolean>>;
    return { photos: !!v.photos, videos: !!v.videos };
  } catch {
    return null;
  }
}
