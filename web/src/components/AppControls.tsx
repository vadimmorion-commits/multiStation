import React, { useEffect, useState } from 'react';
import { quitApp } from '../api';

/** Окно приложения закрывается, а узел остаётся в фоне: об этом предупреждаем при закрытии окна. */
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
      e.returnValue = lang === 'ru' ? 'Закрыть окно? Узел продолжит работать в фоне.' : 'Close the window? The node keeps running in the background.';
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
          ? 'Закрытие окна не останавливает узел: он продолжает синхронизироваться с семьёй и отвечать контактам. Ярлык на рабочем столе снова откроет окно. Чтобы остановить узел совсем, нажмите «Выйти из приложения».'
          : 'Closing the window does not stop the node: it keeps syncing with your family and answering contacts. The desktop shortcut reopens the window. To stop the node completely, use “Quit the application”.'}
      </p>
      {done ? (
        <div className="text-xs text-[var(--text-secondary)]" data-testid="app-quit-done">{ru ? 'Приложение остановлено. Окно можно закрыть.' : 'The application has stopped. You can close this window.'}</div>
      ) : confirming ? (
        <div className="flex flex-wrap items-center gap-2" data-testid="app-quit-confirm">
          <span className="text-xs text-[var(--text-primary)]">
            {ru ? 'Остановить узел? Синхронизация и ответы контактам прекратятся, пока вы не запустите приложение снова.' : 'Stop the node? Sync and contact replies stop until you start the app again.'}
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
