/** Мост к разрешениям Android-оболочки; в обычном браузере и на ПК его нет. */
export interface AccessState {
  /** Есть доступ хотя бы к одному виду медиа. */
  media: boolean;
  photos: boolean;
  video: boolean;
  audio: boolean;
  /** «Доступ ко всем файлам» — нужен для документов и книг. */
  files: boolean;
}

interface NativeBridge {
  accessState?: () => string;
  prepareScan?: (what: string) => void;
  openAppSettings?: () => void;
  openFile?: (id: string) => void;
}

const bridge = () => (window as unknown as { __dppMedia?: NativeBridge }).__dppMedia;

export const ACCESS_EVENT = 'dpp:access';

export const isPhone = () => typeof bridge()?.prepareScan === 'function';

export function accessState(): AccessState | null {
  try {
    const raw = bridge()?.accessState?.();
    return raw ? (JSON.parse(raw) as AccessState) : null;
  } catch {
    return null;
  }
}

/** Спрашивает разрешение (если его нет), обновляет список медиа в узле и отдаёт итог. */
export function prepareScan(what: 'media' | 'media-ask' | 'files'): Promise<AccessState | null> {
  if (!isPhone()) return Promise.resolve(null);
  return new Promise((resolve) => {
    const done = (e?: Event) => {
      window.removeEventListener(ACCESS_EVENT, done);
      window.clearTimeout(timer);
      resolve(((e as CustomEvent)?.detail as AccessState) || accessState());
    };
    // Если пользователь ушёл из системного окна и ответ не пришёл, не висим вечно.
    const timer = window.setTimeout(done, 180_000);
    window.addEventListener(ACCESS_EVENT, done);
    bridge()!.prepareScan!(what);
  });
}

export const openAppSettings = () => bridge()?.openAppSettings?.();

export const openNativeFile = (id: string) => bridge()?.openFile?.(id);
