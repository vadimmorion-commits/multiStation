import React, { useEffect, useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { ApiError, fetchTrayInfo, minimizeToTray, shutdownNode } from '../api';
import { notifyError, pushToast } from '../lib/notify';
import { SHUTDOWN_WARNING_EN, SHUTDOWN_WARNING_RU } from '../lib/shutdownText';
import { useModal } from '../lib/useModal';
import { disarmCloseGuard } from './AppControls';
import { Icon } from './Icons';

export { SHUTDOWN_WARNING_RU, SHUTDOWN_WARNING_EN };

/** Паузы между повторами запроса состояния трея, если узел ещё не ответил (после первой попытки). */
const TRAY_RETRY_DELAYS_MS = [1500, 4000, 10000];

/** Повторять имеет смысл при сбое связи и ошибках узла; 403/404/405 (ребёнок, старый узел) повтор не изменит. */
function shouldRetry(err: unknown): boolean {
  return !(err instanceof ApiError) || err.status === 0 || err.status >= 500;
}

/** Окно подтверждения: поверх всего экрана, с управлением фокусом (Escape, ловушка Tab, возврат фокуса). */
function ShutdownConfirm({
  ru,
  busy,
  onCancel,
  onConfirm,
}: {
  ru: boolean;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const uid = useId();
  const titleId = `${uid}-title`;
  const textId = `${uid}-text`;
  const title = ru ? 'Выключить узел?' : 'Shut down the node?';
  const modal = useModal(() => {
    if (!busy) onCancel();
  }, title);
  return createPortal(
    <div
      {...modal}
      aria-labelledby={titleId}
      aria-describedby={textId}
      data-testid="shutdown-warning"
      onClick={() => {
        if (!busy) onCancel();
      }}
      className="fixed inset-0 z-[60] bg-black/65 backdrop-blur-sm flex items-end sm:items-center justify-center p-3 sm:p-4 outline-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        data-testid="shutdown-warning-card"
        className="ms-card w-full max-w-md p-4 sm:p-5 space-y-3 shadow-2xl"
      >
        <h3 id={titleId} className="text-sm font-semibold text-[var(--text-primary)]">
          {title}
        </h3>
        <p id={textId} className="text-xs text-[var(--text-secondary)]" data-testid="shutdown-warning-text">
          {ru ? SHUTDOWN_WARNING_RU : SHUTDOWN_WARNING_EN}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <button
            type="button"
            data-autofocus
            className="ms-btn-secondary text-xs min-h-[44px] sm:min-h-0"
            onClick={onCancel}
            disabled={busy}
            data-testid="shutdown-cancel"
          >
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button
            type="button"
            className="px-3.5 py-2 min-h-[44px] sm:min-h-0 rounded-lg bg-[var(--status-danger-soft)] border border-[var(--status-danger)]/40 text-[var(--status-danger)] text-xs font-semibold cursor-pointer hover:bg-[var(--status-danger)]/20 disabled:opacity-60 disabled:cursor-wait"
            onClick={onConfirm}
            disabled={busy}
            data-testid="shutdown-confirm"
          >
            {ru ? 'Выключить' : 'Shut down'}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

/** Полноэкранное сообщение после выключения узла: дальше интерфейс работать не может. */
function ShutdownDone({ ru }: { ru: boolean }) {
  const uid = useId();
  const titleId = `${uid}-title`;
  const textId = `${uid}-text`;
  const modal = useModal(() => {}, ru ? 'Узел выключен' : 'The node is shut down');
  return createPortal(
    <div
      {...modal}
      role="alertdialog"
      aria-labelledby={titleId}
      aria-describedby={textId}
      data-testid="shutdown-done"
      className="fixed inset-0 z-[100] bg-[var(--bg-canvas)] flex items-center justify-center p-4 outline-none"
    >
      <div className="ms-card w-full max-w-sm p-5 space-y-2 shadow-2xl text-center">
        <h3 id={titleId} className="text-base font-semibold text-[var(--text-primary)]">
          {ru ? 'Узел выключен' : 'The node is shut down'}
        </h3>
        <p id={textId} className="text-sm text-[var(--text-secondary)]">
          {ru ? 'Окно можно закрыть. Включить узел снова можно запуском приложения.' : 'You can close this window. To turn the node on again, start the application.'}
        </p>
      </div>
    </div>,
    document.body,
  );
}

/** Кнопки шапки настольной версии (Windows): «Свернуть в трей» и «Выключить полностью» с предупреждением. */
export function DesktopHeaderActions({ lang }: { lang: string }) {
  const ru = lang === 'ru';
  const [supported, setSupported] = useState(false);
  const [ask, setAsk] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);

  // Узел мог ещё не ответить при открытии страницы: повторяем с нарастающей паузой, а не прячем кнопки навсегда.
  useEffect(() => {
    let alive = true;
    let timer = 0;
    const attempt = (n: number) => {
      fetchTrayInfo()
        .then((v) => {
          if (alive) setSupported(v.supported);
        })
        .catch((err) => {
          if (!alive || !shouldRetry(err) || n >= TRAY_RETRY_DELAYS_MS.length) return;
          timer = window.setTimeout(() => attempt(n + 1), TRAY_RETRY_DELAYS_MS[n]);
        });
    };
    attempt(0);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, []);

  if (!supported) return null;

  const minimize = async () => {
    setBusy(true);
    try {
      await minimizeToTray();
      // В обычной вкладке браузера окно само не закрывается: результат нужно показать явно.
      pushToast(
        ru ? 'Узел работает в фоне, значок — в трее.' : 'The node keeps running in the background; its icon is in the tray.',
        'info',
      );
    } catch (err) {
      notifyError(err, 'generic');
    } finally {
      setBusy(false);
    }
  };

  const finishShutdown = () => {
    disarmCloseGuard();
    setAsk(false);
    setDone(true);
  };

  const shutdown = async () => {
    setBusy(true);
    try {
      await shutdownNode();
      finishShutdown();
    } catch (err) {
      if (err instanceof ApiError && err.status === 0) {
        // Узел успел выключиться раньше, чем ответил: для пользователя это успех.
        finishShutdown();
      } else {
        setAsk(false);
        notifyError(err, 'generic');
      }
    } finally {
      setBusy(false);
    }
  };

  const trayLabel = ru ? 'Свернуть в трей' : 'Minimize to tray';
  const offLabel = ru ? 'Выключить полностью' : 'Shut down completely';
  const btn = 'ms-btn-secondary shrink-0 p-2 min-h-[44px] min-w-[44px] sm:min-h-0 sm:min-w-0 inline-flex items-center justify-center gap-1.5';

  return (
    <>
      <button
        type="button"
        onClick={minimize}
        disabled={busy || done}
        data-testid="header-minimize-to-tray"
        title={trayLabel}
        aria-label={trayLabel}
        className={btn}
      >
        <Icon name="minimize" size={16} />
        <span className="hidden xl:inline text-xs">{trayLabel}</span>
      </button>
      <button
        type="button"
        onClick={() => setAsk(true)}
        disabled={busy || done}
        data-testid="header-shutdown"
        title={offLabel}
        aria-label={offLabel}
        className={btn}
      >
        <Icon name="power" size={16} />
        <span className="hidden xl:inline text-xs">{offLabel}</span>
      </button>

      {ask && !done && <ShutdownConfirm ru={ru} busy={busy} onCancel={() => setAsk(false)} onConfirm={shutdown} />}
      {done && <ShutdownDone ru={ru} />}
    </>
  );
}
