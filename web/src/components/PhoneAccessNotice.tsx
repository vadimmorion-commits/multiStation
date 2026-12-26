import React, { useEffect, useRef, useState } from 'react';
import { ACCESS_EVENT, accessState, isPhone, openAppSettings, prepareScan, type AccessState } from '../lib/nativeAccess';
import { Icon } from './Icons';

let scannedThisSession = false;

/**
 * На телефоне: при первом открытии «Медиа» поиск запускается сам, если доступ уже есть;
 * без доступа — объяснение и кнопки, а не пустой список.
 */
export const PhoneAccessNotice: React.FC<{ lang: string; onScan: () => void }> = ({ lang, onScan }) => {
  const ru = lang === 'ru';
  const [state, setState] = useState<AccessState | null>(accessState);
  const [asked, setAsked] = useState(false);
  const scan = useRef(onScan);
  scan.current = onScan;

  useEffect(() => {
    if (!isPhone()) return;
    const update = (e: Event) => setState((e as CustomEvent).detail as AccessState);
    window.addEventListener(ACCESS_EVENT, update);
    if (!scannedThisSession && accessState()?.media) {
      scannedThisSession = true;
      scan.current();
    }
    return () => window.removeEventListener(ACCESS_EVENT, update);
  }, []);

  if (!isPhone() || !state || (state.photos && state.video && state.audio)) return null;

  const missing = [
    !state.photos && (ru ? 'фото' : 'photos'),
    !state.video && (ru ? 'видео' : 'video'),
    !state.audio && (ru ? 'музыку' : 'music'),
  ].filter(Boolean).join(', ');

  return (
    <div className="ms-card p-4 space-y-2" data-testid="phone-access">
      <p className="text-sm font-semibold text-[var(--text-primary)]">
        {ru ? `Нет доступа: ${missing}` : `No access to: ${missing}`}
      </p>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Разрешите доступ, и всё, что есть на телефоне, появится здесь само. Файлы никуда не отправляются.'
          : 'Allow access and everything on the phone appears here. Files are not sent anywhere.'}
      </p>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className="ms-btn-primary text-xs"
          onClick={async () => {
            setAsked(true);
            const next = await prepareScan('media-ask');
            if (next?.media) scan.current();
          }}
        >
          <Icon name="sync" size={14} />
          <span>{ru ? 'Разрешить и найти' : 'Allow and search'}</span>
        </button>
        {asked && (
          <button type="button" className="ms-btn-secondary text-xs" onClick={openAppSettings}>
            {ru ? 'Открыть настройки телефона' : 'Open phone settings'}
          </button>
        )}
      </div>
      {asked && (
        <p className="text-[11px] text-[var(--text-muted)]">
          {ru
            ? 'Если окно с вопросом не появилось, включите доступ в настройках: «Разрешения» → «Фото и видео», «Музыка и аудио».'
            : 'If no prompt appeared, enable access in settings: Permissions → Photos and videos, Music and audio.'}
        </p>
      )}
    </div>
  );
};
