// Кнопка «Управлять экраном» у компьютера семьи, ввод пароля доступа и окно сеанса.
import React, { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ApiError, nodeApi, type Lang } from '../api';
import { useModal } from '../lib/useModal';
import {
  fetchFrame,
  fetchRemoteStatus,
  remoteErrorText,
  remoteFailure,
  type RemoteConnectReply,
  type RemoteInput,
  type RemoteMonitor,
  type RemoteView,
} from '../lib/remote';
import { SoftNotice } from './SoftNotice';

interface Props {
  lang: Lang;
  deviceId: string;
  deviceName: string;
}

export const RemoteControlButton: React.FC<Props> = ({ lang, deviceId, deviceName }) => {
  const ru = lang === 'ru';
  const [asking, setAsking] = useState<null | { saved: boolean }>(null);
  const [session, setSession] = useState<RemoteView | null>(null);

  const open = () => {
    fetchRemoteStatus()
      .then((s) => setAsking({ saved: s.saved.includes(deviceId) }))
      .catch(() => setAsking({ saved: false }));
  };

  return (
    <>
      <button type="button" onClick={open} className="ms-btn-secondary text-xs py-1 px-2.5" data-testid="remote-open">
        {ru ? 'Управлять экраном' : 'Control screen'}
      </button>
      {asking &&
        createPortal(
          <ConnectDialog
            lang={lang}
            deviceId={deviceId}
            deviceName={deviceName}
            saved={asking.saved}
            onClose={() => setAsking(null)}
            onConnected={(view) => {
              setAsking(null);
              setSession(view);
            }}
          />,
          document.body,
        )}
      {session && createPortal(<RemoteSession lang={lang} session={session} onClose={() => setSession(null)} />, document.body)}
    </>
  );
};

const ConnectDialog: React.FC<
  Props & { saved: boolean; onClose: () => void; onConnected: (view: RemoteView) => void }
> = ({ lang, deviceId, deviceName, saved: initiallySaved, onClose, onConnected }) => {
  const ru = lang === 'ru';
  const title = ru ? `Управление экраном «${deviceName}»` : `Control the screen of "${deviceName}"`;
  const modal = useModal(onClose, title);
  const [saved, setSaved] = useState(initiallySaved);
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(false);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  const [retry, setRetry] = useState(0);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    if (retry <= 0) return;
    const timer = window.setTimeout(() => setRetry(retry - 1), 1000);
    return () => window.clearTimeout(timer);
  }, [retry]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setProblem('');
    try {
      const reply: RemoteConnectReply = await nodeApi('/api/remote/connect', 'POST', {
        device_id: deviceId,
        password: password || undefined,
        remember,
      });
      if (reply.ok === true) {
        // Окно уже закрыли, пока шло подключение: сеанс не оставляем.
        if (!alive.current) {
          void nodeApi(`/api/remote/view/${reply.view}/close`, 'POST').catch(() => {});
          return;
        }
        onConnected(reply);
        return;
      }
      setProblem(remoteErrorText(reply.error, reply.retry_after, lang) || reply.error);
      setRetry(Math.min(reply.retry_after, 900));
      if (saved && !password && reply.error === 'remote_password_wrong') setSaved(false);
    } catch (err) {
      setProblem(remoteFailure(err, lang));
    } finally {
      setBusy(false);
    }
  };

  const forget = async () => {
    try {
      await nodeApi(`/api/remote/saved/${deviceId}`, 'DELETE');
      setSaved(false);
    } catch (err) {
      setProblem(remoteFailure(err, lang));
    }
  };

  return (
    <div {...modal} className="fixed inset-0 z-[75] bg-black/70 flex items-center justify-center p-4" data-testid="remote-connect">
      <form className="ms-card p-5 space-y-3 w-full max-w-sm" onSubmit={submit}>
        <h2 className="text-sm font-semibold text-[var(--text-primary)] break-words">{title}</h2>
        <input
          type="password"
          data-autofocus
          autoComplete="off"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          maxLength={256}
          placeholder={saved ? (ru ? 'Сохранённый пароль' : 'Saved password') : ru ? 'Пароль доступа' : 'Access password'}
          aria-label={ru ? 'Пароль доступа' : 'Access password'}
          className="ms-input text-sm w-full"
          data-testid="remote-password"
        />
        {saved && !password ? (
          <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-muted)]">
            <span>{ru ? 'Пароль сохранён на этом компьютере.' : 'The password is saved on this computer.'}</span>
            <button type="button" onClick={() => void forget()} className="ms-btn-ghost text-xs px-2 py-0.5" data-testid="remote-forget">
              {ru ? 'Забыть' : 'Forget'}
            </button>
          </div>
        ) : (
          <label className="flex items-start gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
            <input type="checkbox" className="mt-0.5" checked={remember} onChange={(e) => setRemember(e.target.checked)} data-testid="remote-remember" />
            <span>
              {ru
                ? 'Запомнить пароль (только на этом компьютере, в копии и другим устройствам не попадает)'
                : 'Remember the password (on this computer only; not copied to backups or other devices)'}
            </span>
          </label>
        )}
        {problem && (
          <SoftNotice kind="warn" testId="remote-connect-problem">
            {problem}
          </SoftNotice>
        )}
        <div className="flex gap-2 justify-end">
          <button type="button" className="ms-btn-secondary text-xs" onClick={onClose}>
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button
            type="submit"
            className="ms-btn-primary text-xs disabled:opacity-60"
            disabled={busy || retry > 0 || (!password && !saved)}
            data-testid="remote-connect-ok"
          >
            {busy ? (ru ? 'Подключаемся…' : 'Connecting…') : retry > 0 ? `${ru ? 'Подождите' : 'Wait'} ${retry}` : ru ? 'Подключиться' : 'Connect'}
          </button>
        </div>
      </form>
    </div>
  );
};

const BUTTONS = ['left', 'middle', 'right', 'back', 'forward'] as const;
const MAX_EVENTS = 256;
/** Посылки ввода не чаще ~60 в секунду: пределы узлов (150 запросов сеанса, 200 своих) с кадрами не достигаются. */
const INPUT_GAP_MS = 16;
/** Пауза после неудачной посылки перед отпусканием всего. */
const INPUT_RETRY_MS = 300;

const pause = (ms: number) => new Promise<void>((resolve) => window.setTimeout(resolve, ms));

/** Точка указателя в долях показываемого экрана; `null` — мимо изображения (поля вокруг при подгонке). */
function screenPoint(canvas: HTMLCanvasElement, clientX: number, clientY: number, clamp: boolean) {
  const box = canvas.getBoundingClientRect();
  if (!canvas.width || !canvas.height || !box.width || !box.height) return null;
  const scale = Math.min(box.width / canvas.width, box.height / canvas.height);
  const w = canvas.width * scale;
  const h = canvas.height * scale;
  const x = (clientX - box.left - (box.width - w) / 2) / w;
  const y = (clientY - box.top - (box.height - h) / 2) / h;
  if (!clamp && (x < 0 || x > 1 || y < 0 || y > 1)) return null;
  const limit = (v: number) => Math.min(1, Math.max(0, v));
  return { x: limit(x), y: limit(y) };
}

export const RemoteSession: React.FC<{ lang: Lang; session: RemoteView; onClose: () => void }> = ({ lang, session, onClose }) => {
  const ru = lang === 'ru';
  const [monitor, setMonitor] = useState(session.monitor);
  const [actual, setActual] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const [available, setAvailable] = useState(true);
  const [picture, setPicture] = useState(false);
  const [ended, setEnded] = useState('');
  const root = useRef<HTMLDivElement | null>(null);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const monitorRef = useRef(monitor);
  monitorRef.current = monitor;
  const queue = useRef<RemoteInput[]>([]);
  const sending = useRef(false);
  const sentAt = useRef(0);
  const over = useRef(false);
  const base = `/api/remote/view/${session.view}`;

  const finish = useCallback(
    (error: unknown) => {
      over.current = true;
      queue.current = [];
      const code = error instanceof ApiError ? error.code : '';
      setEnded(
        code === 'remote_ended'
          ? remoteErrorText('remote_ended', 0, lang)
          : ru
            ? `Связь потеряна. ${remoteFailure(error, lang)}`
            : `Connection lost. ${remoteFailure(error, lang)}`,
      );
    },
    [lang, ru],
  );

  // Ввод уходит по очереди: пока идёт одна посылка, новые события копятся, перемещения мыши склеиваются.
  const flush = useCallback(async () => {
    if (sending.current) return;
    sending.current = true;
    while (queue.current.length > 0 && !over.current) {
      const wait = sentAt.current + INPUT_GAP_MS - performance.now();
      if (wait > 0) await pause(wait);
      const events = queue.current.splice(0, MAX_EVENTS);
      if (events.length === 0) break;
      sentAt.current = performance.now();
      try {
        await nodeApi(`${base}/input`, 'POST', { events });
      } catch (e) {
        if (e instanceof ApiError && e.code === 'remote_ended') {
          finish(e);
          break;
        }
        // Посылка могла не дойти вместе с отпусканием клавиши. Саму её не повторяем (чтобы не нажать дважды), а
        // досылаем «отпустить всё», пока не дойдёт.
        if (queue.current[0]?.t !== 'release') queue.current.unshift({ t: 'release' });
        await pause(INPUT_RETRY_MS);
      }
    }
    sending.current = false;
  }, [base, finish]);

  const send = useCallback(
    (...events: RemoteInput[]) => {
      if (over.current) return;
      for (const event of events) {
        const last = queue.current[queue.current.length - 1];
        if (event.t === 'move' && last?.t === 'move') queue.current[queue.current.length - 1] = event;
        else queue.current.push(event);
      }
      void flush();
    },
    [flush],
  );

  // Кадры: следующий запрашивается после того, как нарисован предыдущий.
  useEffect(() => {
    over.current = false;
    const abort = new AbortController();
    let full = true;
    let failures = 0;
    let stopped = false;
    void (async () => {
      while (!stopped && !over.current) {
        try {
          const frame = await fetchFrame(session.view, full, monitorRef.current, abort.signal);
          failures = 0;
          const images = await Promise.all(
            frame.tiles.map((t) => createImageBitmap(new Blob([t.data], { type: 'image/jpeg' }))),
          );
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
          full = false;
        } catch (e) {
          if (stopped) return;
          full = true;
          failures += 1;
          if ((e instanceof ApiError && e.code === 'remote_ended') || failures > 5) {
            finish(e);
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
  }, [session.view, finish]);

  // Закрытие окна и ухода со страницы: сеанс заканчивается, управляемый отпускает всё зажатое.
  useEffect(() => {
    const close = () => {
      void fetch(`${base}/close`, { method: 'POST', keepalive: true }).catch(() => {});
    };
    window.addEventListener('pagehide', close);
    return () => {
      window.removeEventListener('pagehide', close);
    };
  }, [base]);

  const disconnect = () => {
    over.current = true;
    void nodeApi(`${base}/close`, 'POST').catch(() => {});
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    onClose();
  };

  // Окно убрали не кнопкой (перешли в другой раздел) — тоже отключаемся. Отложено на такт: повторный монтаж
  // в режиме разработки не должен закрывать только что открытый сеанс.
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      window.setTimeout(() => {
        if (!mounted.current && !over.current) void nodeApi(`${base}/close`, 'POST').catch(() => {});
      }, 0);
    };
  }, [base]);

  // Клавиатура целиком уходит на управляемый компьютер: сочетания программы и браузера здесь не срабатывают.
  useEffect(() => {
    const key = (down: boolean) => (e: KeyboardEvent) => {
      if (over.current || !e.code) return;
      e.preventDefault();
      e.stopPropagation();
      send({ t: 'key', code: e.code, down });
    };
    const onDown = key(true);
    const onUp = key(false);
    const release = () => send({ t: 'release' });
    const visibility = () => {
      if (document.visibilityState !== 'visible') release();
    };
    window.addEventListener('keydown', onDown, true);
    window.addEventListener('keyup', onUp, true);
    window.addEventListener('blur', release);
    document.addEventListener('visibilitychange', visibility);
    return () => {
      window.removeEventListener('keydown', onDown, true);
      window.removeEventListener('keyup', onUp, true);
      window.removeEventListener('blur', release);
      document.removeEventListener('visibilitychange', visibility);
    };
  }, [send]);

  // Колесо: обработчик не пассивный, чтобы страница не прокручивалась вместе с чужим экраном.
  useEffect(() => {
    const target = canvas.current;
    if (!target) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const step = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 800 : 1.2;
      send({ t: 'wheel', dx: Math.round(e.deltaX * step), dy: Math.round(-e.deltaY * step) });
    };
    target.addEventListener('wheel', wheel, { passive: false });
    return () => target.removeEventListener('wheel', wheel);
  }, [send]);

  useEffect(() => {
    const changed = () => {
      const on = document.fullscreenElement === root.current;
      setFullscreen(on);
      // Во весь экран браузер может отдать нам и системные сочетания (Alt+Tab, Win), если умеет.
      const keyboard = (navigator as any).keyboard;
      if (on) void keyboard?.lock?.()?.catch?.(() => {});
      else keyboard?.unlock?.();
    };
    document.addEventListener('fullscreenchange', changed);
    return () => {
      document.removeEventListener('fullscreenchange', changed);
      (navigator as any).keyboard?.unlock?.();
    };
  }, []);

  const toggleFullscreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void root.current?.requestFullscreen?.().catch(() => {});
  };

  const button = (e: React.PointerEvent<HTMLCanvasElement>, down: boolean) => {
    const b = BUTTONS[e.button];
    const point = canvas.current && screenPoint(canvas.current, e.clientX, e.clientY, !down);
    if (!b || !point) return;
    e.preventDefault();
    if (down) e.currentTarget.setPointerCapture(e.pointerId);
    send({ t: 'button', b, down, ...point });
  };

  const tap = (...codes: string[]) =>
    send(
      ...codes.map((code): RemoteInput => ({ t: 'key', code, down: true })),
      ...[...codes].reverse().map((code): RemoteInput => ({ t: 'key', code, down: false })),
    );

  const monitorName = (m: RemoteMonitor, i: number) =>
    `${ru ? 'Монитор' : 'Monitor'} ${i + 1} · ${m.w}×${m.h}`;
  const tool = 'ms-btn-secondary text-xs py-1 px-2.5';

  return (
    <div
      ref={root}
      role="dialog"
      aria-modal="true"
      aria-label={ru ? `Экран «${session.device_name}»` : `Screen of "${session.device_name}"`}
      className="fixed inset-0 z-[90] flex flex-col bg-[var(--bg-canvas)]"
      data-testid="remote-session"
    >
      <div className="flex flex-wrap items-center gap-1.5 px-3 py-2 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)]">
        <span className="text-xs font-semibold text-[var(--text-primary)] mr-auto min-w-0 truncate">{session.device_name}</span>
        {session.monitors.length > 1 && (
          <select
            value={monitor}
            onChange={(e) => {
              setMonitor(Number(e.target.value));
              e.target.blur();
            }}
            className="ms-input text-xs py-1 w-auto"
            aria-label={ru ? 'Монитор' : 'Monitor'}
            data-testid="remote-monitor"
          >
            {session.monitors.map((m, i) => (
              <option key={i} value={i}>
                {monitorName(m, i)}
              </option>
            ))}
          </select>
        )}
        <button type="button" className={tool} onClick={() => setActual(!actual)} data-testid="remote-scale">
          {actual ? (ru ? 'По размеру окна' : 'Fit to window') : ru ? 'Настоящий размер' : 'Actual size'}
        </button>
        <button type="button" className={tool} onClick={toggleFullscreen}>
          {fullscreen ? (ru ? 'Выйти из полного экрана' : 'Exit full screen') : ru ? 'Во весь экран' : 'Full screen'}
        </button>
        <button type="button" className={tool} onClick={() => tap('AltLeft', 'Tab')} data-testid="remote-alt-tab">
          Alt+Tab
        </button>
        <button type="button" className={tool} onClick={() => tap('MetaLeft')} data-testid="remote-win">
          Win
        </button>
        <button
          type="button"
          className="ms-btn-primary text-xs py-1 px-3"
          style={{ backgroundColor: 'var(--status-danger)', color: 'var(--accent-ink)' }}
          onClick={disconnect}
          data-testid="remote-disconnect"
        >
          {ru ? 'Отключиться' : 'Disconnect'}
        </button>
      </div>

      {!ended && !available && (
        <SoftNotice kind="warn" className="m-2" testId="remote-unavailable">
          {ru
            ? 'Экран сейчас не показывается: там блокировка или запрос прав администратора. Ими отсюда управлять нельзя.'
            : 'The screen is not shown right now: it is locked or asks for administrator rights. Those cannot be controlled from here.'}
        </SoftNotice>
      )}

      <div className="relative flex-1 min-h-0">
        <div className={`absolute inset-0 overflow-auto ${actual ? '' : 'flex'}`}>
          <canvas
            ref={canvas}
            width={0}
            height={0}
            tabIndex={0}
            className={`touch-none outline-none ${actual ? 'block max-w-none' : 'w-full h-full object-contain'}`}
            data-testid="remote-screen"
            onPointerDown={(e) => {
              // Фокус уходит с кнопок панели на экран.
              e.currentTarget.focus({ preventScroll: true });
              button(e, true);
            }}
            onPointerUp={(e) => button(e, false)}
            onPointerCancel={() => send({ t: 'release' })}
            onPointerMove={(e) => {
              const point = canvas.current && screenPoint(canvas.current, e.clientX, e.clientY, e.buttons !== 0);
              if (point) send({ t: 'move', ...point });
            }}
            onContextMenu={(e) => e.preventDefault()}
            onMouseDown={(e) => e.preventDefault()}
          />
        </div>
        {!picture && !ended && (
          <div className="absolute inset-0 flex items-center justify-center pointer-events-none text-xs text-[var(--text-muted)]">
            {ru ? 'Ждём изображение…' : 'Waiting for the picture…'}
          </div>
        )}
        {ended && (
          <div className="absolute inset-0 flex items-center justify-center p-4 bg-black/60">
            <div className="ms-card p-5 space-y-3 max-w-sm" role="alert" data-testid="remote-ended">
              <p className="text-sm text-[var(--text-primary)] break-words">{ended}</p>
              <button type="button" className="ms-btn-primary text-xs" onClick={disconnect}>
                {ru ? 'Закрыть' : 'Close'}
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
