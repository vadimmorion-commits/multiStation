// Демонстрация экрана «только смотреть»: кнопка «Показать мой экран» у устройства семьи, согласие на каждый показ,
// плашка «Остановить», приглашение у зрителя и окно просмотра. Мыши и клавиатуры здесь нет вовсе.
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ApiError, nodeApi, type Lang } from '../api';
import { useModal } from '../lib/useModal';
import {
  fetchShareFrame,
  refreshShareStatus,
  shareEndedText,
  shareErrorText,
  shareFailure,
  useShareStatus,
} from '../lib/screenShare';
import { SoftNotice } from './SoftNotice';

export const ScreenShareButton: React.FC<{ lang: Lang; deviceId: string; deviceName: string }> = ({ lang, deviceId, deviceName }) => {
  const ru = lang === 'ru';
  const status = useShareStatus();
  const [asking, setAsking] = useState(false);
  if (!status.supported) return null;
  return (
    <>
      <button
        type="button"
        onClick={() => setAsking(true)}
        disabled={!!status.sharing}
        className="ms-btn-secondary text-xs py-1 px-2.5 disabled:opacity-60"
        data-testid="share-open"
      >
        {ru ? 'Показать мой экран' : 'Show my screen'}
      </button>
      {asking && createPortal(<ConsentDialog lang={lang} deviceId={deviceId} deviceName={deviceName} onClose={() => setAsking(false)} />, document.body)}
    </>
  );
};

/** Согласие спрашивается каждый раз: кому и какой монитор будет виден. */
const ConsentDialog: React.FC<{ lang: Lang; deviceId: string; deviceName: string; onClose: () => void }> = ({
  lang,
  deviceId,
  deviceName,
  onClose,
}) => {
  const ru = lang === 'ru';
  const title = ru ? `Показать свой экран «${deviceName}»?` : `Show your screen to "${deviceName}"?`;
  const modal = useModal(onClose, title);
  const { monitors } = useShareStatus();
  const [monitor, setMonitor] = useState(0);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);

  const start = async () => {
    setBusy(true);
    setProblem('');
    try {
      const reply: { ok: boolean; error?: string } = await nodeApi('/api/screen-share/start', 'POST', { device_id: deviceId, monitor });
      await refreshShareStatus();
      if (reply.ok) onClose();
      else setProblem(shareEndedText(reply.error || '', deviceName, lang) || shareErrorText(reply.error || '', lang) || String(reply.error));
    } catch (e) {
      setProblem(shareFailure(e, lang));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div {...modal} className="fixed inset-0 z-[75] bg-black/70 flex items-center justify-center p-4" data-testid="share-consent">
      <div className="ms-card p-5 space-y-3 w-full max-w-sm">
        <h2 className="text-sm font-semibold text-[var(--text-primary)] break-words">{title}</h2>
        <p className="text-xs text-[var(--text-secondary)]">
          {ru
            ? 'Там увидят всё, что на выбранном мониторе, включая сообщения и уведомления. Нажимать и печатать у вас не смогут. Остановить показ можно в любой момент.'
            : 'They will see everything on the chosen monitor, including messages and notifications. They cannot click or type. You can stop at any moment.'}
        </p>
        {monitors.length > 1 && (
          <select
            value={monitor}
            onChange={(e) => setMonitor(Number(e.target.value))}
            className="ms-input text-sm w-full"
            aria-label={ru ? 'Какой монитор показать' : 'Which monitor to show'}
            data-testid="share-monitor"
          >
            {monitors.map((m, i) => (
              <option key={i} value={i}>
                {`${ru ? 'Монитор' : 'Monitor'} ${i + 1} · ${m.w}×${m.h}`}
              </option>
            ))}
          </select>
        )}
        {problem && (
          <SoftNotice kind="warn" testId="share-problem">
            {problem}
          </SoftNotice>
        )}
        <div className="flex gap-2 justify-end">
          <button type="button" className="ms-btn-secondary text-xs" onClick={onClose}>
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button type="button" data-autofocus className="ms-btn-primary text-xs disabled:opacity-60" disabled={busy} onClick={() => void start()} data-testid="share-start">
            {busy ? (ru ? 'Начинаем…' : 'Starting…') : ru ? 'Начать показ' : 'Start showing'}
          </button>
        </div>
      </div>
    </div>
  );
};

interface Watching {
  view: string;
  device_name: string;
}

/** Всё, что должно быть видно в любом разделе: свой идущий показ, чужое приглашение и окно просмотра. */
export const ScreenShareCenter: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const status = useShareStatus();
  const [watching, setWatching] = useState<Watching | null>(null);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  const [dismissed, setDismissed] = useState('');
  const { sharing, ended } = status;
  const invite = watching ? undefined : status.invites[0];
  const endedText = !sharing && ended && ended.id !== dismissed ? shareEndedText(ended.reason, ended.device_name, lang) : '';

  const act = async (run: () => Promise<void>) => {
    setBusy(true);
    setProblem('');
    try {
      await run();
    } catch (e) {
      setProblem(shareFailure(e, lang));
    } finally {
      setBusy(false);
      void refreshShareStatus();
    }
  };

  return createPortal(
    <>
      <div className="fixed left-0 right-0 bottom-0 z-[95] flex flex-col items-center gap-2 p-2 pointer-events-none">
        {invite && (
          <div className="ms-card p-4 space-y-3 w-full max-w-sm pointer-events-auto" role="alertdialog" aria-label={ru ? 'Приглашение посмотреть экран' : 'Invitation to view a screen'} data-testid="share-invite">
            <p className="text-sm text-[var(--text-primary)] break-words">
              {ru ? `«${invite.device_name}» хочет показать вам свой экран.` : `"${invite.device_name}" wants to show you their screen.`}
            </p>
            <div className="flex gap-2 justify-end">
              <button
                type="button"
                disabled={busy}
                className="ms-btn-secondary text-xs disabled:opacity-60"
                onClick={() => void act(async () => void (await nodeApi('/api/screen-share/dismiss', 'POST', { id: invite.id })))}
                data-testid="share-dismiss"
              >
                {ru ? 'Не сейчас' : 'Not now'}
              </button>
              <button
                type="button"
                disabled={busy}
                className="ms-btn-primary text-xs disabled:opacity-60"
                onClick={() => void act(async () => setWatching(await nodeApi('/api/screen-share/watch', 'POST', { id: invite.id })))}
                data-testid="share-watch"
              >
                {ru ? 'Смотреть' : 'Watch'}
              </button>
            </div>
          </div>
        )}
        {problem && (
          <div className="ms-card p-2 w-full max-w-sm pointer-events-auto">
            <SoftNotice kind="warn" testId="share-watch-problem">
              {problem}
            </SoftNotice>
            <button type="button" className="ms-btn-ghost text-xs px-2 py-1 mt-1" onClick={() => setProblem('')}>
              {ru ? 'Закрыть' : 'Close'}
            </button>
          </div>
        )}
        {endedText && ended && (
          <div className="ms-card p-3 flex items-center gap-3 w-full max-w-md pointer-events-auto" role="status" data-testid="share-ended-notice">
            <span className="text-xs text-[var(--text-primary)] flex-1 min-w-0 break-words">{endedText}</span>
            <button type="button" className="ms-btn-secondary text-xs py-1 px-2.5 shrink-0" onClick={() => setDismissed(ended.id)}>
              {ru ? 'Понятно' : 'OK'}
            </button>
          </div>
        )}
        {sharing && (
          <div
            className="ms-card p-3 flex items-center gap-3 w-full max-w-md pointer-events-auto border-2 border-[var(--status-danger)]"
            role="status"
            data-testid="share-banner"
          >
            <span className="w-2.5 h-2.5 rounded-full shrink-0 bg-[var(--status-danger)] animate-pulse" aria-hidden />
            <span className="flex-1 min-w-0 break-words">
              <span className="block text-xs font-semibold text-[var(--text-primary)]">
                {ru ? `Вы показываете экран: «${sharing.device_name}»` : `You are showing your screen to "${sharing.device_name}"`}
              </span>
              <span className="block text-[11px] text-[var(--text-muted)]" data-testid="share-state">
                {sharing.watching
                  ? ru ? 'Сейчас смотрят. Управлять не могут.' : 'Being watched. No control.'
                  : sharing.delivered
                    ? ru ? 'Приглашение доставлено, ждём ответа…' : 'Invitation delivered, waiting…'
                    : ru ? 'Устройство пока не отвечает. Откройте на нём программу.' : 'No answer yet. Open the app on that device.'}
              </span>
            </span>
            <button
              type="button"
              className="ms-btn-primary text-xs py-1.5 px-3 shrink-0"
              style={{ backgroundColor: 'var(--status-danger)', color: 'var(--accent-ink)' }}
              onClick={() => void act(async () => void (await nodeApi('/api/screen-share/stop', 'POST')))}
              data-testid="share-stop"
            >
              {ru ? 'Остановить' : 'Stop'}
            </button>
          </div>
        )}
      </div>
      {watching && <Viewer lang={lang} watching={watching} onClose={() => setWatching(null)} />}
    </>,
    document.body,
  );
};

const MAX_ZOOM = 8;
const ECO_KEY = 'dpp_share_eco';

interface View {
  zoom: number;
  x: number;
  y: number;
}

const Viewer: React.FC<{ lang: Lang; watching: Watching; onClose: () => void }> = ({ lang, watching, onClose }) => {
  const ru = lang === 'ru';
  const base = `/api/screen-share/view/${watching.view}`;
  const [picture, setPicture] = useState(false);
  const [available, setAvailable] = useState(true);
  const [ended, setEnded] = useState('');
  const [fullscreen, setFullscreen] = useState(false);
  const [landscape, setLandscapeState] = useState(false);
  const [eco, setEco] = useState(() => localStorage.getItem(ECO_KEY) === '1');
  const ecoRef = useRef(eco);
  ecoRef.current = eco;
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const over = useRef(false);
  const [view, setView] = useState<View>({ zoom: 1, x: 0, y: 0 });
  const viewRef = useRef(view);
  viewRef.current = view;
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ dist: number; midX: number; midY: number; view: View } | null>(null);

  // Кадры: следующий запрашивается после того, как пришёл предыдущий.
  useEffect(() => {
    over.current = false;
    const abort = new AbortController();
    let full = true;
    let failures = 0;
    let stopped = false;
    void (async () => {
      while (!stopped) {
        try {
          const frame = await fetchShareFrame(watching.view, full, ecoRef.current, abort.signal);
          failures = 0;
          full = false;
          const images = await Promise.all(frame.tiles.map((t) => createImageBitmap(new Blob([t.data], { type: 'image/jpeg' }))));
          const target = canvas.current;
          if (stopped || !target) return;
          if (frame.available) {
            if (target.width !== frame.w || target.height !== frame.h) {
              target.width = frame.w;
              target.height = frame.h;
            }
            const context = target.getContext('2d');
            images.forEach((image, i) => {
              context?.drawImage(image, frame.tiles[i].x, frame.tiles[i].y);
              image.close();
            });
            if (images.length > 0) setPicture(true);
          }
          setAvailable(frame.available);
        } catch (e) {
          if (stopped) return;
          full = true;
          failures += 1;
          const gone = e instanceof ApiError && e.code === 'share_ended';
          if (gone || failures > 5) {
            over.current = true;
            setEnded(gone ? shareErrorText('share_ended', lang) : `${ru ? 'Связь потеряна.' : 'Connection lost.'} ${shareFailure(e, lang)}`);
            return;
          }
          await new Promise((resolve) => window.setTimeout(resolve, 700));
        }
      }
    })();
    return () => {
      stopped = true;
      abort.abort();
    };
  }, [watching.view, lang, ru]);

  // Уход со страницы и любое другое исчезновение окна заканчивают просмотр. Отложено на такт: повторный монтаж в
  // режиме разработки не должен закрывать только что открытое окно.
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    const leave = () => void fetch(`${base}/close`, { method: 'POST', keepalive: true }).catch(() => {});
    window.addEventListener('pagehide', leave);
    return () => {
      window.removeEventListener('pagehide', leave);
      mounted.current = false;
      window.setTimeout(() => {
        if (!mounted.current && !over.current) leave();
      }, 0);
    };
  }, [base]);

  const chrome = (window as any).__dppChrome as { setLandscape?: (on: boolean) => void } | undefined;
  const setLandscape = (on: boolean) => {
    chrome?.setLandscape?.(on);
    setLandscapeState(on);
  };
  useEffect(() => () => (window as any).__dppChrome?.setLandscape?.(false), []);

  useEffect(() => {
    const changed = () => setFullscreen(document.fullscreenElement !== null);
    document.addEventListener('fullscreenchange', changed);
    return () => document.removeEventListener('fullscreenchange', changed);
  }, []);

  const close = useCallback(() => {
    if (!over.current) void nodeApi(`${base}/close`, 'POST').catch(() => {});
    over.current = true;
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    onClose();
  }, [base, onClose]);
  const modal = useModal(close, ru ? `Экран «${watching.device_name}»` : `Screen of "${watching.device_name}"`);

  /** Сдвиг не дальше края картинки. */
  const move = (next: View) => {
    const target = canvas.current;
    const box = target?.parentElement;
    if (next.zoom <= 1.001) next = { zoom: 1, x: 0, y: 0 };
    else if (target?.width && box) {
      const fitted = Math.min(box.clientWidth / target.width, box.clientHeight / target.height);
      const limit = (v: number, size: number, room: number) => {
        const edge = Math.max(0, (size * fitted * next.zoom - room) / 2);
        return Math.min(edge, Math.max(-edge, v));
      };
      next = { zoom: next.zoom, x: limit(next.x, target.width, box.clientWidth), y: limit(next.y, target.height, box.clientHeight) };
    }
    viewRef.current = next;
    setView(next);
  };

  const toggleScale = () => {
    const target = canvas.current;
    const box = target?.parentElement;
    if (viewRef.current.zoom > 1.01) return move({ zoom: 1, x: 0, y: 0 });
    if (!target?.width || !box) return;
    const fitted = Math.min(box.clientWidth / target.width, box.clientHeight / target.height);
    move({ zoom: Math.min(MAX_ZOOM, Math.max(1, 1 / fitted)), x: 0, y: 0 });
  };

  const gesture = () => {
    const [a, b] = Array.from(pointers.current.values());
    return { dist: Math.max(1, Math.hypot(b.x - a.x, b.y - a.y)), midX: (a.x + b.x) / 2, midY: (a.y + b.y) / 2 };
  };

  const pointerEnd = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
    pinch.current = null;
  };

  const tool = 'ms-btn-secondary text-[11px] sm:text-xs py-1 px-2';
  const toolActive = 'ms-btn-primary text-[11px] sm:text-xs py-1 px-2';

  return (
    <div
      {...modal}
      className="fixed inset-0 z-[90] flex flex-col bg-[var(--bg-canvas)]"
      data-testid="share-viewer"
    >
      <div className="shrink-0 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)]">
        <div className="flex items-center gap-2 px-2 sm:px-3 py-1.5">
          <span className="flex-1 min-w-0 truncate text-xs text-[var(--text-primary)]">
            <span className="font-semibold">{watching.device_name}</span>
            <span className="text-[var(--text-muted)]">{ru ? ' · только просмотр' : ' · view only'}</span>
          </span>
          <button type="button" className="ms-btn-primary text-xs py-1 px-2.5 shrink-0" onClick={close} data-testid="share-close">
            {ru ? 'Закрыть' : 'Close'}
          </button>
        </div>
        <div className="flex flex-wrap items-center gap-1 px-2 sm:px-3 pb-1.5">
          <button type="button" className={tool} onClick={toggleScale} data-testid="share-scale">
            {view.zoom > 1.01 ? (ru ? 'По размеру окна' : 'Fit to window') : ru ? 'Настоящий размер' : 'Actual size'}
          </button>
          {chrome?.setLandscape && (
            <button type="button" className={landscape ? toolActive : tool} aria-pressed={landscape} onClick={() => setLandscape(!landscape)}>
              {ru ? 'Повернуть' : 'Rotate'}
            </button>
          )}
          <button
            type="button"
            className={eco ? toolActive : tool}
            aria-pressed={eco}
            title={ru ? 'Для слабой сети: чёрно-белое, грубее и реже' : 'For a slow network: black and white, coarser and less often'}
            onClick={() => {
              localStorage.setItem(ECO_KEY, eco ? '0' : '1');
              setEco(!eco);
            }}
            data-testid="share-eco"
          >
            {ru ? 'Экономный' : 'Economy'}
          </button>
          <button
            type="button"
            className={tool}
            onClick={() => {
              if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
              else void modal.ref.current?.requestFullscreen?.().catch(() => {});
            }}
          >
            {fullscreen ? (ru ? 'Выйти из полного экрана' : 'Exit full screen') : ru ? 'Во весь экран' : 'Full screen'}
          </button>
        </div>
      </div>

      {!ended && !available && (
        <SoftNotice kind="warn" className="m-2" testId="share-unavailable">
          {ru
            ? 'Экран сейчас не показывается: там блокировка, запрос прав администратора или отключили монитор.'
            : 'The screen is not shown right now: it is locked, asks for administrator rights, or the monitor was unplugged.'}
        </SoftNotice>
      )}

      <div
        className="relative flex-1 min-h-0 overflow-hidden flex items-center justify-center touch-none"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          if (pointers.current.size >= 2) return;
          pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
          pinch.current = pointers.current.size === 2 ? { ...gesture(), view: viewRef.current } : null;
        }}
        onPointerMove={(e) => {
          const from = pointers.current.get(e.pointerId);
          if (!from) return;
          pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
          const start = pinch.current;
          if (start && pointers.current.size === 2) {
            const now = gesture();
            move({
              zoom: Math.min(MAX_ZOOM, Math.max(1, (start.view.zoom * now.dist) / start.dist)),
              x: start.view.x + (now.midX - start.midX),
              y: start.view.y + (now.midY - start.midY),
            });
          } else if (viewRef.current.zoom > 1.01) {
            const v = viewRef.current;
            move({ zoom: v.zoom, x: v.x + (e.clientX - from.x), y: v.y + (e.clientY - from.y) });
          }
        }}
        onPointerUp={pointerEnd}
        onPointerCancel={pointerEnd}
      >
        <canvas
          data-player
          ref={canvas}
          width={0}
          height={0}
          className="w-full h-full object-contain"
          style={view.zoom !== 1 ? { transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` } : undefined}
          data-testid="share-screen"
        />
        {!picture && !ended && (
          <div className="absolute inset-0 flex items-center justify-center pointer-events-none text-xs text-[var(--text-muted)]">
            {ru ? 'Ждём изображение…' : 'Waiting for the picture…'}
          </div>
        )}
      </div>
      {ended && (
        <div className="absolute inset-0 flex items-center justify-center p-4 bg-black/60">
          <div className="ms-card p-5 space-y-3 max-w-sm" role="alert" data-testid="share-over">
            <p className="text-sm text-[var(--text-primary)] break-words">{ended}</p>
            <button type="button" className="ms-btn-primary text-xs" onClick={close}>
              {ru ? 'Закрыть' : 'Close'}
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
