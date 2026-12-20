import React, { useEffect, useState } from 'react';
import { fetchBackground, quitApp, saveBackground } from '../api';

/** Закрытие окна приложения закрывает и сам узел (если не включена работа в фоне): спрашиваем подтверждение. */
export function CloseGuard({ lang }: { lang: string }) {
  useEffect(() => {
    // Только в окне приложения (режим «установленного» окна); в обычной вкладке браузера не мешаем.
    const isAppWindow =
      window.matchMedia?.('(display-mode: standalone)').matches ||
      window.matchMedia?.('(display-mode: minimal-ui)').matches ||
      window.matchMedia?.('(display-mode: window-controls-overlay)').matches;
    if (!isAppWindow) return;
    const handler = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = lang === 'ru' ? 'Закрыть приложение?' : 'Close the application?';
    };
    window.addEventListener('beforeunload', handler);
    return () => window.removeEventListener('beforeunload', handler);
  }, [lang]);
  return null;
}

export function AppControls({ lang }: { lang: string }) {
  const ru = lang === 'ru';
  const [confirming, setConfirming] = useState(false);
  const [done, setDone] = useState(false);
  const [background, setBackground] = useState(false);

  useEffect(() => {
    fetchBackground().then(setBackground).catch(() => {});
  }, []);

  const toggleBackground = (on: boolean) => {
    setBackground(on);
    saveBackground(on).then(setBackground).catch(() => setBackground(!on));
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
    <div className="p-4 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-2" data-testid="app-controls">
      <div className="text-sm font-medium text-[var(--text-primary)]">{ru ? 'Работа приложения' : 'Application'}</div>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Закрытие окна закрывает приложение целиком: синхронизация и ответы контактам останавливаются до следующего запуска.'
          : 'Closing the window closes the whole application: sync and contact replies stop until the next launch.'}
      </p>
      <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
        <input type="checkbox" checked={background} onChange={(e) => toggleBackground(e.target.checked)} aria-label="keep-background" />
        {ru
          ? 'Продолжать работать в фоне после закрытия окна (синхронизация с семьёй и ответы контактам без открытого окна)'
          : 'Keep running in the background after the window is closed (family sync and contact replies without an open window)'}
      </label>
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
