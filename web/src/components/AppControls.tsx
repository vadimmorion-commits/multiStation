import React, { useEffect, useState } from 'react';
import { fetchAutostart, fetchBackground, fetchTrayInfo, fetchWindowOpen, quitApp, saveAutostart, saveBackground, saveWindowOpen } from '../api';
import { notifyError } from '../lib/notify';

/** Переключатель в стиле раздела «Сеть»: название, пояснение, кнопка role=switch. */
const SwitchRow: React.FC<{
  label: string;
  hint: string;
  checked: boolean;
  busy: boolean;
  onChange: (on: boolean) => void;
  testId: string;
  ariaLabel?: string;
}> = ({ label, hint, checked, busy, onChange, testId, ariaLabel }) => (
  <div className="flex items-start justify-between gap-3 p-3 rounded-xl border bg-[var(--bg-surface)] border-[var(--border-hairline)]" data-testid={testId}>
    <div className="min-w-0 space-y-0.5">
      <div className="text-sm font-medium text-[var(--text-primary)] break-words">{label}</div>
      <p className="text-xs text-[var(--text-secondary)]">{hint}</p>
    </div>
    {/* Нажимаемая область 44x44 px, сам переключатель остаётся компактным. */}
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel || label}
      disabled={busy}
      onClick={() => onChange(!checked)}
      className="shrink-0 min-h-11 min-w-11 inline-flex items-center justify-center cursor-pointer disabled:opacity-60 disabled:cursor-wait"
    >
      <span
        className={`relative block w-11 h-6 rounded-full transition-colors ${
          checked ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'
        }`}
      >
        <span className={`absolute top-0.5 w-5 h-5 rounded-full bg-white transition-all ${checked ? 'left-[22px]' : 'left-0.5'}`} />
      </span>
    </button>
  </div>
);

/** Подпись переключателя автозапуска: по платформе узла, если сервер её сообщил; иначе без названия системы. */
function autostartLabel(platform: string | undefined, ru: boolean): string {
  const p = (platform || '').toLowerCase();
  if (p.startsWith('win')) return ru ? 'Запускать вместе с Windows' : 'Start with Windows';
  if (p === 'macos' || p === 'darwin') return ru ? 'Запускать вместе с macOS' : 'Start with macOS';
  if (p === 'linux') return ru ? 'Запускать вместе с Linux' : 'Start with Linux';
  return ru ? 'Запускать при входе в систему' : 'Start when you sign in';
}

export function AppControls({ lang }: { lang: string }) {
  const ru = lang === 'ru';
  const [confirming, setConfirming] = useState(false);
  const [done, setDone] = useState(false);
  const [background, setBackground] = useState(false);
  const [backgroundKnown, setBackgroundKnown] = useState(false);
  const [backgroundBusy, setBackgroundBusy] = useState(false);
  // Автозапуск: показываем, только если система его поддерживает (на Windows) и вошёл взрослый.
  const [autostart, setAutostart] = useState<{ supported: boolean; enabled: boolean; platform?: string } | null>(null);
  const [autostartBusy, setAutostartBusy] = useState(false);
  // Кнопки шапки («Свернуть в трей», «Выключить полностью») есть только на Windows: подсказки о них — тоже.
  const [headerButtons, setHeaderButtons] = useState(false);

  // Как показывать папки и окна Windows, открытые из программы. null — не Windows или нет ответа.
  const [minimized, setMinimized] = useState<boolean | null>(null);
  const [minimizedBusy, setMinimizedBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    // 403 (ребёнок) и сбой связи: переключатели просто не показываются.
    fetchBackground()
      .then((v) => {
        if (!alive) return;
        setBackground(v);
        setBackgroundKnown(true);
      })
      .catch(() => {});
    fetchAutostart()
      .then((v) => alive && setAutostart(v))
      .catch(() => {});
    fetchWindowOpen()
      .then((v) => alive && v.supported && setMinimized(v.minimized))
      .catch(() => {});
    fetchTrayInfo()
      .then((v) => alive && setHeaderButtons(v.supported))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const toggleBackground = (on: boolean) => {
    setBackground(on);
    setBackgroundBusy(true);
    saveBackground(on)
      .then(setBackground)
      .catch((err) => {
        setBackground(!on);
        notifyError(err, 'save');
      })
      .finally(() => setBackgroundBusy(false));
  };

  const toggleAutostart = (on: boolean) => {
    setAutostart((a) => (a ? { ...a, enabled: on } : a));
    setAutostartBusy(true);
    saveAutostart(on)
      .then((v) => setAutostart(v))
      .catch((err) => {
        setAutostart((a) => (a ? { ...a, enabled: !on } : a));
        notifyError(err, 'save');
      })
      .finally(() => setAutostartBusy(false));
  };

  const toggleMinimized = (on: boolean) => {
    setMinimized(on);
    setMinimizedBusy(true);
    saveWindowOpen(on)
      .then((v) => setMinimized(v.minimized))
      .catch((err) => {
        setMinimized(!on);
        notifyError(err, 'save');
      })
      .finally(() => setMinimizedBusy(false));
  };

  const quit = async () => {
    try {
      await quitApp();
    } catch {
      // узел мог закрыться раньше, чем ответил
    }
    setDone(true);
  };

  return (
    <div className="p-4 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-3" data-testid="app-controls">
      <div className="text-sm font-medium text-[var(--text-primary)]">{ru ? 'Работа приложения' : 'Application'}</div>
      {/* Пояснение про фон — только после успешной загрузки настройки (у ребёнка узел отвечает 403, и его нет). */}
      {backgroundKnown && (
      <p className="text-xs text-[var(--text-secondary)]" data-testid="app-controls-note">
        {background
          ? headerButtons
            ? ru
              ? 'Закрытие окна оставляет приложение работать в фоне: оно продолжает синхронизацию с семьёй и ответы контактам. Полностью остановить его можно кнопкой со значком питания в шапке («Выключить полностью»).'
              : 'Closing the window keeps the app running in the background: it keeps syncing with the family and answering contacts. To stop it completely use the power button in the header (“Shut down completely”).'
            : ru
              ? 'Закрытие окна не останавливает приложение: оно продолжает синхронизацию с семьёй и ответы контактам. Полностью остановить его можно кнопкой «Выйти из приложения».'
              : 'Closing the window does not stop the app: it keeps syncing with the family and answering contacts. To stop it completely use “Quit the application”.'
          : headerButtons
            ? ru
              ? 'Закрытие окна остановит приложение: синхронизация и ответы контактам прекратятся, пока вы не откроете его снова. Свернуть в трей можно кнопкой в шапке («Свернуть в трей»).'
              : 'Closing the window will stop the app: sync and contact replies pause until you open it again. To keep it running instead, use the header button “Minimize to tray”.'
            : ru
              ? 'Закрытие окна остановит приложение: синхронизация и ответы контактам прекратятся, пока вы не откроете его снова.'
              : 'Closing the window will stop the app: sync and contact replies pause until you open it again.'}
      </p>
      )}
      {autostart?.supported && (
        <SwitchRow
          testId="setting-autostart"
          label={autostartLabel(autostart.platform, ru)}
          hint={
            ru
              ? 'Приложение само запустится в фоне после входа в систему, и связь с другими устройствами будет работать без ваших действий.'
              : 'The app starts by itself in the background after you sign in, so other devices can reach this one without any action from you.'
          }
          checked={autostart.enabled}
          busy={autostartBusy}
          onChange={toggleAutostart}
        />
      )}
      {backgroundKnown && (
        <SwitchRow
          testId="setting-keep-running"
          label={ru ? 'Продолжать работу в фоне при закрытии окна' : 'Keep running in the background when the window is closed'}
          hint={
            ru
              ? 'Если выключить, закрытие окна остановит связь с другими устройствами, пока вы не откроете приложение снова.'
              : 'If turned off, closing the window stops contact with other devices until you open the app again.'
          }
          checked={background}
          busy={backgroundBusy}
          onChange={toggleBackground}
        />
      )}
      {minimized !== null && (
        <SwitchRow
          testId="setting-open-minimized"
          label={ru ? 'Открывать папки и окна Windows свёрнутыми' : 'Open folders and Windows tools minimized'}
          hint={
            ru
              ? 'Выключено: папка, диспетчер или «Параметры», открытые из программы, появляются сразу на экране. Включено: остаются в панели задач.'
              : 'Off: a folder, a system tool or Settings opened from the app appears on screen right away. On: it stays on the taskbar.'
          }
          checked={minimized}
          busy={minimizedBusy}
          onChange={toggleMinimized}
        />
      )}
      {done ? (
        <div className="text-xs text-[var(--text-secondary)]" data-testid="app-quit-done">{ru ? 'Приложение остановлено. Окно можно закрыть.' : 'The application has stopped. You can close this window.'}</div>
      ) : confirming ? (
        <div className="flex flex-wrap items-center gap-2" data-testid="app-quit-confirm">
          <span className="text-xs text-[var(--text-primary)]">
            {ru ? 'Закрыть приложение полностью?' : 'Quit the application completely?'}
          </span>
          <button type="button" className="ms-btn-primary text-xs" onClick={quit}>{ru ? 'Да, выйти' : 'Yes, quit'}</button>
          <button type="button" className="ms-btn-secondary text-xs" onClick={() => setConfirming(false)}>{ru ? 'Отмена' : 'Cancel'}</button>
        </div>
      ) : (
        <button type="button" className="ms-btn-secondary text-xs" onClick={() => setConfirming(true)}>{ru ? 'Выйти из приложения' : 'Quit the application'}</button>
      )}
    </div>
  );
}
