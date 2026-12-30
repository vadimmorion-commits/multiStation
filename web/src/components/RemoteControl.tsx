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
  sessionOver,
  type RemoteConnectReply,
  type RemoteInput,
  type RemoteMonitor,
  type RemotePath,
  type RemoteView,
} from '../lib/remote';
import { SoftNotice } from './SoftNotice';
import { PasswordInput } from './PasswordInput';

interface Props {
  lang: Lang;
  deviceId: string;
  deviceName: string;
}

export const RemoteControlButton: React.FC<Props> = ({ lang, deviceId, deviceName }) => {
  const ru = lang === 'ru';
  const [asking, setAsking] = useState<null | { saved: boolean; canRemember: boolean }>(null);
  const [session, setSession] = useState<RemoteView | null>(null);

  const open = () => {
    fetchRemoteStatus()
      .then((s) => setAsking({ saved: s.saved.includes(deviceId), canRemember: s.remember }))
      .catch(() => setAsking({ saved: false, canRemember: false }));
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
            canRemember={asking.canRemember}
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
  Props & { saved: boolean; canRemember: boolean; onClose: () => void; onConnected: (view: RemoteView) => void }
> = ({ lang, deviceId, deviceName, saved: initiallySaved, canRemember, onClose, onConnected }) => {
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
        remember: canRemember && remember,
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
        <PasswordInput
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
        ) : canRemember ? (
          <label className="flex items-start gap-2 text-xs text-[var(--text-secondary)] cursor-pointer">
            <input type="checkbox" className="mt-0.5" checked={remember} onChange={(e) => setRemember(e.target.checked)} data-testid="remote-remember" />
            <span>
              {ru
                ? 'Запомнить пароль (только на этом компьютере, в копии и другим устройствам не попадает)'
                : 'Remember the password (on this computer only; not copied to backups or other devices)'}
            </span>
          </label>
        ) : null}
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

/** Символ (латиница, кириллица, цифры, знаки) → физическая клавиша и нужен ли Shift. */
const CHAR_KEYS: Record<string, [string, boolean]> = (() => {
  const map: Record<string, [string, boolean]> = {};
  const add = (chars: string, code: string, shift = false) => {
    for (const ch of chars) map[ch] = [code, shift];
  };
  'abcdefghijklmnopqrstuvwxyz'.split('').forEach((ch, i) => {
    map[ch] = [`Key${ch.toUpperCase()}`, false];
    map[ch.toUpperCase()] = [`Key${ch.toUpperCase()}`, true];
    void i;
  });
  '0123456789'.split('').forEach((ch, i) => {
    map[ch] = [`Digit${(i + 1) % 10}`, false];
  });
  add(' ', 'Space');
  add('.', 'Period');
  add(',', 'Comma');
  add('-', 'Minus');
  add('=', 'Equal');
  add('/', 'Slash');
  add(';', 'Semicolon');
  add("'", 'Quote');
  add('[', 'BracketLeft');
  add(']', 'BracketRight');
  add('\\', 'Backslash');
  add('`', 'Backquote');
  add('!', 'Digit1', true);
  add('@', 'Digit2', true);
  add('#', 'Digit3', true);
  add('$', 'Digit4', true);
  add('%', 'Digit5', true);
  add('^', 'Digit6', true);
  add('&', 'Digit7', true);
  add('*', 'Digit8', true);
  add('(', 'Digit9', true);
  add(')', 'Digit0', true);
  add('_', 'Minus', true);
  add('+', 'Equal', true);
  add(':', 'Semicolon', true);
  add('"', 'Quote', true);
  add('<', 'Comma', true);
  add('>', 'Period', true);
  add('?', 'Slash', true);
  // Русская раскладка: буква → физическая клавиша ЙЦУКЕН.
  const ru: Record<string, string> = {
    й: 'KeyQ', ц: 'KeyW', у: 'KeyE', к: 'KeyR', е: 'KeyT', н: 'KeyY', г: 'KeyU', ш: 'KeyI', щ: 'KeyO', з: 'KeyP',
    х: 'BracketLeft', ъ: 'BracketRight', ф: 'KeyA', ы: 'KeyS', в: 'KeyD', а: 'KeyF', п: 'KeyG', р: 'KeyH', о: 'KeyJ',
    л: 'KeyK', д: 'KeyL', ж: 'Semicolon', э: 'Quote', я: 'KeyZ', ч: 'KeyX', с: 'KeyC', м: 'KeyV', и: 'KeyB',
    т: 'KeyN', ь: 'KeyM', б: 'Comma', ю: 'Period', ё: 'Backquote',
  };
  for (const [ch, code] of Object.entries(ru)) {
    map[ch] = [code, false];
    map[ch.toUpperCase()] = [code, true];
  }
  return map;
})();

/** Нажатия и отпускания клавиш для набранного текста. */
function textInputEvents(text: string): RemoteInput[] {
  const out: RemoteInput[] = [];
  for (const ch of text) {
    const key = CHAR_KEYS[ch];
    if (!key) continue;
    const [code, shift] = key;
    if (shift) out.push({ t: 'key', code: 'ShiftLeft', down: true });
    out.push({ t: 'key', code, down: true }, { t: 'key', code, down: false });
    if (shift) out.push({ t: 'key', code: 'ShiftLeft', down: false });
  }
  return out;
}

/** Больше этого картинка пальцами не увеличивается (широкий экран на узком телефоне — примерно пятикратно). */
const MAX_ZOOM = 8;

/** Единиц колеса на точку движения пальцев (120 — один щелчок колеса). */
const SCROLL_SPEED = 2.5;
const ECO_KEY = 'dpp_remote_eco';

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
  // Телефон: ждём, пока там подтвердят.
  const [waiting, setWaiting] = useState(!!session.confirm);
  const phone = !!session.phone;
  const [ended, setEnded] = useState('');
  // Переспрашиваем: кнопку легко задеть пальцем.
  const [leaving, setLeaving] = useState(false);
  // Палец держат на месте дольше полсекунды: отпустят — правая кнопка, поведут — перетаскивание.
  const [held, setHeld] = useState(false);
  // Экономный режим для слабой сети; выбор помнится на этом устройстве.
  const [eco, setEco] = useState(() => localStorage.getItem(ECO_KEY) === '1');
  const [path, setPath] = useState<RemotePath>(session.internet ? 'unknown' : 'home');
  const ecoRef = useRef(eco);
  ecoRef.current = eco;
  const root = useRef<HTMLDivElement | null>(null);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const monitorRef = useRef(monitor);
  monitorRef.current = monitor;
  const queue = useRef<RemoteInput[]>([]);
  const sending = useRef(false);
  const sentAt = useRef(0);
  const over = useRef(false);
  const base = `/api/remote/view/${session.view}`;
  const [keyboardOpen, setKeyboardOpen] = useState(false);
  const [ctrlHeld, setCtrlHeld] = useState(false);
  const [altHeld, setAltHeld] = useState(false);
  const [view, setView] = useState({ zoom: 1, x: 0, y: 0 });
  const viewRef = useRef(view);
  viewRef.current = view;
  const ctrlRef = useRef(false);
  const altRef = useRef(false);
  ctrlRef.current = ctrlHeld;
  altRef.current = altHeld;
  // Через интернет: напрямую или через посредника. Может меняться по ходу сеанса.
  useEffect(() => {
    if (!session.internet) return;
    let stopped = false;
    const ask = () => {
      if (over.current) return;
      nodeApi(`${base}/path`)
        .then((r: { path: RemotePath }) => {
          if (stopped) return;
          setPath(r.path);
          // Общий посредник медленный: пока человек не выбрал сам, экономный режим включается и выключается за него.
          if (r.path !== 'unknown' && localStorage.getItem(ECO_KEY) === null) setEco(r.path === 'relay');
        })
        .catch(() => {});
    };
    ask();
    const timer = window.setInterval(ask, 5000);
    return () => {
      stopped = true;
      window.clearInterval(timer);
    };
  }, [base, session.internet]);
  const touchInput = useRef<HTMLInputElement | null>(null);
  const lastText = useRef('');
  const taps = useRef<{ t: number; x: number; y: number } | null>(null);
  interface TouchTrack {
    id: number;
    startX: number;
    startY: number;
    lastX: number;
    lastY: number;
    moved: boolean;
    dragging: boolean;
    longFired: boolean;
    timer: number | null;
  }
  const touches = useRef(new Map<number, TouchTrack>());
  const pinch = useRef<{
    // Что делают два пальца: пока неясно, увеличивают или прокручивают. Решается один раз за жест.
    kind?: 'zoom' | 'scroll';
    dist: number;
    midX: number;
    midY: number;
    zoom: number;
    x: number;
    y: number;
  } | null>(null);

  const clearTouches = useCallback(() => {
    for (const t of touches.current.values()) {
      if (t.timer !== null) window.clearTimeout(t.timer);
    }
    touches.current.clear();
    pinch.current = null;
    taps.current = null;
    setHeld(false);
  }, []);

  const resetModifiers = useCallback(() => {
    ctrlRef.current = false;
    altRef.current = false;
    setCtrlHeld(false);
    setAltHeld(false);
  }, []);

  const finish = useCallback(
    (error: unknown) => {
      over.current = true;
      queue.current = [];
      clearTouches();
      resetModifiers();
      setEnded(
        sessionOver(error)
          ? remoteErrorText((error as ApiError).code, 0, lang)
          : ru
            ? `Связь потеряна. ${remoteFailure(error, lang)}`
            : `Connection lost. ${remoteFailure(error, lang)}`,
      );
    },
    [clearTouches, lang, resetModifiers, ru],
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
        if (sessionOver(e)) {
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
        else if (event.t === 'wheel' && last?.t === 'wheel')
          queue.current[queue.current.length - 1] = { t: 'wheel', dx: last.dx + event.dx, dy: last.dy + event.dy };
        else queue.current.push(event);
      }
      void flush();
    },
    [flush],
  );

  // Отпустить всё: зажатые клавиши и кнопки, модификаторы, жесты и таймеры долгого нажатия.
  const releaseAll = useCallback(() => {
    if (!over.current) send({ t: 'release' });
    clearTouches();
    resetModifiers();
    lastText.current = '';
    if (touchInput.current) touchInput.current.value = '';
  }, [clearTouches, resetModifiers, send]);

  // Кадры: следующий запрашивается после того, как нарисован предыдущий.
  useEffect(() => {
    over.current = false;
    const abort = new AbortController();
    let full = true;
    let failures = 0;
    let stopped = false;
    const ask = () => {
      const reply = fetchFrame(session.view, full, monitorRef.current, ecoRef.current, abort.signal);
      // Заранее запрошенный кадр могут так и не взять (окно закрыли) — отказ не должен всплывать сам.
      reply.catch(() => {});
      return reply;
    };
    void (async () => {
      let next: ReturnType<typeof ask> | null = null;
      while (!stopped && !over.current) {
        try {
          const frame = await (next ?? ask());
          failures = 0;
          full = false;
          // Следующий кадр снимается и идёт по сети, пока этот разбирается и рисуется.
          next = ask();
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
          setWaiting(frame.waiting);
          setAvailable(frame.available);
        } catch (e) {
          if (stopped) return;
          // Упреждающий кадр отбрасываем: после сбоя нужен весь экран.
          next = null;
          full = true;
          failures += 1;
          if (sessionOver(e) || failures > 5) {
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
    releaseAll();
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
      clearTouches();
      resetModifiers();
      window.setTimeout(() => {
        if (!mounted.current && !over.current) void nodeApi(`${base}/close`, 'POST').catch(() => {});
      }, 0);
    };
  }, [base, clearTouches, resetModifiers]);

  /** «Назад» телефона: сеанс сам не закрывается, а переспрашивает (повторное «Назад» убирает вопрос). */
  const backRef = useRef(() => {});
  backRef.current = () => {
    if (ended) return disconnect();
    releaseAll();
    setLeaving((v) => !v);
  };
  useEffect(() => {
    // Приложение Android на «Назад» шлёт странице искусственный Escape, браузер — возвращает по истории (App.tsx).
    const onBack = () => backRef.current();
    const onEscape = (e: KeyboardEvent) => {
      if (e.isTrusted || e.key !== 'Escape') return;
      e.preventDefault();
      e.stopImmediatePropagation();
      backRef.current();
    };
    window.addEventListener('dpp:remote-back', onBack);
    window.addEventListener('keydown', onEscape, true);
    return () => {
      window.removeEventListener('dpp:remote-back', onBack);
      window.removeEventListener('keydown', onEscape, true);
    };
  }, []);

  // Клавиатура целиком уходит на управляемый компьютер: сочетания программы и браузера здесь не срабатывают.
  useEffect(() => {
    const key = (down: boolean) => (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.dataset?.remoteKeyboard !== undefined) return;
      if (over.current || !e.code) return;
      e.preventDefault();
      e.stopPropagation();
      // Телефону клавиши нажать нечем: знак уходит готовым текстом, уже в раскладке этого компьютера.
      if (phone && down && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
        send({ t: 'text', text: e.key });
        return;
      }
      send({ t: 'key', code: e.code, down });
    };
    const onDown = key(true);
    const onUp = key(false);
    const release = () => releaseAll();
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
  }, [send, releaseAll, phone]);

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

  // На сенсорном экране «настоящий размер» — это увеличение картинки, а не прокрутка: палец занят управлением,
  // а два пальца и перемещение работают так же, как после увеличения вручную.
  const [touchScreen] = useState(() => window.matchMedia('(pointer: coarse)').matches);
  const toggleScale = () => {
    if (!touchScreen) return setActual(!actual);
    const target = canvas.current;
    const box = target?.parentElement;
    if (!target?.width || !box) return;
    const fitted = Math.min(box.clientWidth / target.width, box.clientHeight / target.height);
    const zoom = viewRef.current.zoom > 1.01 ? 1 : Math.min(MAX_ZOOM, Math.max(1, 1 / fitted));
    const next = { zoom, x: 0, y: 0 };
    moveView(next);
  };

  // Горизонтально принудительно: только в приложении Android, браузер сам этого не умеет.
  const chrome = (window as any).__dppChrome as { setLandscape?: (on: boolean) => void } | undefined;
  const [landscape, setLandscapeState] = useState(false);
  const setLandscape = (on: boolean) => {
    chrome?.setLandscape?.(on);
    setLandscapeState(on);
  };
  useEffect(() => () => (window as any).__dppChrome?.setLandscape?.(false), []);

  const toggleFullscreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void root.current?.requestFullscreen?.().catch(() => {});
  };

  const button = (e: React.PointerEvent<HTMLElement>, down: boolean) => {
    const b = BUTTONS[e.button];
    const point = canvas.current && screenPoint(canvas.current, e.clientX, e.clientY, !down);
    if (!b || !point) return;
    e.preventDefault();
    if (down) e.currentTarget.setPointerCapture(e.pointerId);
    send({ t: 'button', b, down, ...point });
  };

  const sendButtonAt = (b: (typeof BUTTONS)[number], down: boolean, clientX: number, clientY: number) => {
    const point = canvas.current && screenPoint(canvas.current, clientX, clientY, true);
    if (point) send({ t: 'button', b, down, ...point });
  };

  const sendMoveAt = (clientX: number, clientY: number) => {
    const point = canvas.current && screenPoint(canvas.current, clientX, clientY, true);
    if (point) send({ t: 'move', ...point });
  };

  /** Сдвиг не дальше края картинки: иначе её можно было увести с экрана целиком. */
  const moveView = (next: { zoom: number; x: number; y: number }) => {
    const target = canvas.current;
    const box = target?.parentElement;
    if (target?.width && box) {
      const fitted = Math.min(box.clientWidth / target.width, box.clientHeight / target.height);
      const limit = (v: number, picture: number, room: number) => {
        const edge = Math.max(0, (picture * fitted * next.zoom - room) / 2);
        return Math.min(edge, Math.max(-edge, v));
      };
      next = { zoom: next.zoom, x: limit(next.x, target.width, box.clientWidth), y: limit(next.y, target.height, box.clientHeight) };
    }
    viewRef.current = next;
    setView(next);
  };

  const LONG_PRESS_MS = 500;
  const touchDown = (e: React.PointerEvent<HTMLElement>) => {
    if (over.current) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    if (touches.current.size >= 2) return;
    const track: TouchTrack = {
      id: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      lastX: e.clientX,
      lastY: e.clientY,
      moved: false,
      dragging: false,
      longFired: false,
      timer: null,
    };
    if (touches.current.size === 0) {
      track.timer = window.setTimeout(() => {
        const cur = touches.current.get(e.pointerId);
        if (!cur || cur.moved || cur.dragging || cur.longFired || touches.current.size !== 1 || over.current) return;
        cur.timer = null;
        // Что это было, станет ясно дальше: отпустят на месте — правый щелчок, поведут — перетаскивание.
        cur.longFired = true;
        setHeld(true);
        (navigator as any).vibrate?.(30);
      }, LONG_PRESS_MS);
    }
    touches.current.set(e.pointerId, track);
    if (touches.current.size === 2) {
      setHeld(false);
      const pair = Array.from(touches.current.values());
      for (const one of pair) {
        if (one.timer !== null) {
          window.clearTimeout(one.timer);
          one.timer = null;
        }
        if (one.dragging) {
          one.dragging = false;
          sendButtonAt('left', false, one.lastX, one.lastY);
        }
        one.moved = true;
      }
      const [a, b] = pair;
      const v = viewRef.current;
      pinch.current = {
        dist: Math.max(1, Math.hypot(b.startX - a.startX, b.startY - a.startY)),
        midX: (a.startX + b.startX) / 2,
        midY: (a.startY + b.startY) / 2,
        zoom: v.zoom,
        x: v.x,
        y: v.y,
      };
    }
  };

  const touchMove = (e: React.PointerEvent<HTMLElement>) => {
    const track = touches.current.get(e.pointerId);
    if (!track) return;
    e.preventDefault();
    const prevX = track.lastX;
    const prevY = track.lastY;
    track.lastX = e.clientX;
    track.lastY = e.clientY;
    if (touches.current.size >= 2) {
      const pair = Array.from(touches.current.values()).slice(0, 2);
      const [a, b] = pair;
      let g = pinch.current;
      if (!g) {
        const v = viewRef.current;
        g = {
          dist: Math.max(1, Math.hypot(b.startX - a.startX, b.startY - a.startY)),
          midX: (a.startX + b.startX) / 2,
          midY: (a.startY + b.startY) / 2,
          zoom: v.zoom,
          x: v.x,
          y: v.y,
        };
        pinch.current = g;
      }
      const midX = (a.lastX + b.lastX) / 2;
      const midY = (a.lastY + b.lastY) / 2;
      if (!g.kind) {
        const [ax, ay, bx, by] = [a.lastX - a.startX, a.lastY - a.startY, b.lastX - b.startX, b.lastY - b.startY];
        const la = Math.hypot(ax, ay);
        const lb = Math.hypot(bx, by);
        if (la > 8 && lb > 8) {
          // В одну сторону — прокрутка, навстречу или врозь — увеличение.
          g.kind = (ax * bx + ay * by) / (la * lb) > 0.5 ? 'scroll' : 'zoom';
          if (g.kind === 'scroll') {
            // Колесо крутит то окно, над которым указатель.
            sendMoveAt(g.midX, g.midY);
            g.midX = midX;
            g.midY = midY;
          }
        } else if (Math.max(la, lb) > 40) g.kind = 'zoom';
        if (!g.kind) return;
      }
      if (g.kind === 'scroll') {
        // Содержимое идёт за пальцами, как на телефоне.
        const dx = Math.round((g.midX - midX) * SCROLL_SPEED);
        const dy = Math.round((midY - g.midY) * SCROLL_SPEED);
        if (dx || dy) {
          send({ t: 'wheel', dx, dy });
          g.midX = midX;
          g.midY = midY;
        }
        return;
      }
      const dist = Math.max(1, Math.hypot(b.lastX - a.lastX, b.lastY - a.lastY));
      const zoom = Math.min(MAX_ZOOM, Math.max(1, (g.zoom * dist) / g.dist));
      const next =
        zoom <= 1.001
          ? { zoom: 1, x: 0, y: 0 }
          : { zoom, x: g.x + (midX - g.midX), y: g.y + (midY - g.midY) };
      moveView(next);
      return;
    }
    if (touches.current.size !== 1 || pinch.current) return;
    if (!track.moved) {
      if (Math.hypot(e.clientX - track.startX, e.clientY - track.startY) <= 8) return;
      track.moved = true;
      if (track.timer !== null) {
        window.clearTimeout(track.timer);
        track.timer = null;
      }
      setHeld(false);
      // Увеличенную картинку палец двигает; после долгого нажатия он и на ней тащит левой кнопкой.
      if (viewRef.current.zoom > 1.01 && !track.longFired) {
        const v = viewRef.current;
        const next = { ...v, x: v.x + (e.clientX - prevX), y: v.y + (e.clientY - prevY) };
        moveView(next);
      } else {
        track.dragging = true;
        sendButtonAt('left', true, track.startX, track.startY);
        sendMoveAt(e.clientX, e.clientY);
      }
    } else if (track.dragging) {
      sendMoveAt(e.clientX, e.clientY);
    } else if (viewRef.current.zoom > 1.01) {
      const v = viewRef.current;
      const next = { ...v, x: v.x + (e.clientX - prevX), y: v.y + (e.clientY - prevY) };
      moveView(next);
    }
  };

  const touchEnd = (e: React.PointerEvent<HTMLElement>, cancel: boolean) => {
    const track = touches.current.get(e.pointerId);
    if (!track) return;
    e.preventDefault();
    if (track.timer !== null) {
      window.clearTimeout(track.timer);
      track.timer = null;
    }
    touches.current.delete(e.pointerId);
    if (!cancel) {
      track.lastX = e.clientX;
      track.lastY = e.clientY;
    }
    if (pinch.current) {
      if (track.dragging) {
        track.dragging = false;
        sendButtonAt('left', false, track.lastX, track.lastY);
      }
      if (touches.current.size < 2) pinch.current = null;
      for (const rest of touches.current.values()) {
        rest.moved = true;
        rest.longFired = true;
        rest.dragging = false;
        rest.startX = rest.lastX;
        rest.startY = rest.lastY;
        if (rest.timer !== null) {
          window.clearTimeout(rest.timer);
          rest.timer = null;
        }
      }
      if (cancel) send({ t: 'release' });
      return;
    }
    if (cancel) {
      setHeld(false);
      if (track.dragging) sendButtonAt('left', false, track.lastX, track.lastY);
      send({ t: 'release' });
      return;
    }
    if (track.dragging) {
      sendButtonAt('left', false, track.lastX, track.lastY);
      return;
    }
    setHeld(false);
    if (track.moved) return;
    if (track.longFired) {
      sendButtonAt('right', true, track.startX, track.startY);
      sendButtonAt('right', false, track.startX, track.startY);
      return;
    }
    const now = performance.now();
    const last = taps.current;
    const doubleTap = !!last && now - last.t < 350 && Math.hypot(track.startX - last.x, track.startY - last.y) < 30;
    taps.current = doubleTap ? null : { t: now, x: track.startX, y: track.startY };
    // Касание — левый щелчок; повторное быстрое касание даёт второй щелчок (двойной щелчок системы).
    sendButtonAt('left', true, e.clientX, e.clientY);
    sendButtonAt('left', false, e.clientX, e.clientY);
  };

  const tap = (...codes: string[]) =>
    send(
      ...codes.map((code): RemoteInput => ({ t: 'key', code, down: true })),
      ...[...codes].reverse().map((code): RemoteInput => ({ t: 'key', code, down: false })),
    );

  const toggleModifier = (which: 'ctrl' | 'alt') => {
    const next = which === 'ctrl' ? !ctrlRef.current : !altRef.current;
    if (which === 'ctrl') {
      ctrlRef.current = next;
      setCtrlHeld(next);
    } else {
      altRef.current = next;
      setAltHeld(next);
    }
    send({ t: 'key', code: which === 'ctrl' ? 'ControlLeft' : 'AltLeft', down: next });
  };

  // Отправили Enter — строка на телефоне пустая, как в чате; набранное уже на компьютере.
  const clearTyped = () => {
    lastText.current = '';
    if (touchInput.current) touchInput.current.value = '';
  };

  const onTouchKeyboardKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter' || e.key === 'Tab' || e.key === 'Escape') {
      e.preventDefault();
      const code = e.key === 'Enter' ? 'Enter' : e.key === 'Tab' ? 'Tab' : 'Escape';
      send({ t: 'key', code, down: true }, { t: 'key', code, down: false });
      if (code === 'Enter') clearTyped();
    } else if (e.key === 'Backspace' && !e.currentTarget.value) {
      e.preventDefault();
      send({ t: 'key', code: 'Backspace', down: true }, { t: 'key', code: 'Backspace', down: false });
    }
  };

  // Текст уходит как есть (на языке телефона); с зажатым Ctrl или Alt — клавишами, чтобы работали сочетания.
  const typeText = (text: string) => {
    if (!text) return;
    send(...(ctrlRef.current || altRef.current ? textInputEvents(text) : [{ t: 'text', text } as RemoteInput]));
  };

  const onTouchKeyboardInput = (e: React.FormEvent<HTMLInputElement>) => {
    const el = e.currentTarget;
    const value = el.value;
    const prev = lastText.current;
    if (value.length > prev.length && value.startsWith(prev)) {
      typeText(value.slice(prev.length));
    } else if (value.length < prev.length && prev.startsWith(value)) {
      for (let i = 0; i < prev.length - value.length; i += 1) {
        send({ t: 'key', code: 'Backspace', down: true }, { t: 'key', code: 'Backspace', down: false });
      }
    } else {
      for (let i = 0; i < prev.length; i += 1) {
        send({ t: 'key', code: 'Backspace', down: true }, { t: 'key', code: 'Backspace', down: false });
      }
      typeText(value);
    }
    lastText.current = value;
  };

  const monitorName = (m: RemoteMonitor, i: number) =>
    `${ru ? 'Монитор' : 'Monitor'} ${i + 1} · ${m.w}×${m.h}`;
  const tool = 'ms-btn-secondary text-[11px] sm:text-xs py-1 px-2';
  const toolActive = 'ms-btn-primary text-[11px] sm:text-xs py-1 px-2';

  return (
    <div
      ref={root}
      role="dialog"
      aria-modal="true"
      aria-label={ru ? `Экран «${session.device_name}»` : `Screen of "${session.device_name}"`}
      className="fixed inset-0 z-[90] flex flex-col bg-[var(--bg-canvas)]"
      data-testid="remote-session"
    >
      <div className="shrink-0 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)]">
        <div className="flex items-center gap-2 px-2 sm:px-3 py-1.5">
          <span className="text-xs font-semibold text-[var(--text-primary)] flex-1 min-w-0 truncate">
            {session.device_name}
            {path !== 'home' && (
              <span className="font-normal text-[var(--text-muted)]" data-testid="remote-path">
                {` · ${
                  path === 'direct'
                    ? ru ? 'через интернет, напрямую' : 'over the internet, direct'
                    : path === 'relay'
                      ? ru ? 'через посредника, медленно' : 'via a relay, slow'
                      : ru ? 'через интернет' : 'over the internet'
                }`}
              </span>
            )}
          </span>
          <button
            type="button"
            className="ms-btn-primary text-xs py-1 px-2.5 shrink-0"
            style={{ backgroundColor: 'var(--status-danger)', color: 'var(--accent-ink)' }}
            onClick={() => (ended ? disconnect() : setLeaving(true))}
            data-testid="remote-disconnect"
          >
            {ru ? 'Отключиться' : 'Disconnect'}
          </button>
        </div>
        <div className="flex flex-wrap items-center gap-1 px-2 sm:px-3 pb-1.5">
          {session.monitors.length > 1 && (
            <select
              value={monitor}
              onChange={(e) => {
                setMonitor(Number(e.target.value));
                e.target.blur();
              }}
              className="ms-input text-[11px] sm:text-xs py-1 w-auto max-w-[9rem]"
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
          <button type="button" className={tool} onClick={toggleScale} data-testid="remote-scale">
            {(touchScreen ? view.zoom > 1.01 : actual) ? (ru ? 'По размеру окна' : 'Fit to window') : ru ? 'Настоящий размер' : 'Actual size'}
          </button>
          {chrome?.setLandscape && (
            <button type="button" className={landscape ? toolActive : tool} aria-pressed={landscape} onClick={() => setLandscape(!landscape)} data-testid="remote-rotate">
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
            data-testid="remote-eco"
          >
            {ru ? 'Экономный' : 'Economy'}
          </button>
          <button type="button" className={tool} onClick={toggleFullscreen}>
            {fullscreen ? (ru ? 'Выйти из полного экрана' : 'Exit full screen') : ru ? 'Во весь экран' : 'Full screen'}
          </button>
          {/* Телефону те же клавиши значат «назад», «домой» и «недавние»; Tab, Ctrl и Alt там нажать нечем. */}
          {phone ? (
            <>
              <button type="button" className={tool} onClick={() => tap('Escape')} data-testid="remote-back">
                {ru ? 'Назад' : 'Back'}
              </button>
              <button type="button" className={tool} onClick={() => tap('MetaLeft')} data-testid="remote-home">
                {ru ? 'Домой' : 'Home'}
              </button>
              <button type="button" className={tool} onClick={() => tap('AltLeft', 'Tab')} data-testid="remote-recents">
                {ru ? 'Недавние' : 'Recents'}
              </button>
              <button type="button" className={tool} onClick={() => tap('Backspace')} data-testid="remote-backspace">
                {ru ? 'Стереть' : 'Backspace'}
              </button>
            </>
          ) : (
            <>
              <button type="button" className={tool} onClick={() => tap('AltLeft', 'Tab')} data-testid="remote-alt-tab">
                Alt+Tab
              </button>
              <button type="button" className={tool} onClick={() => tap('MetaLeft')} data-testid="remote-win">
                Win
              </button>
              <button type="button" className={tool} onClick={() => tap('Escape')} data-testid="remote-esc">
                Esc
              </button>
              <button type="button" className={tool} onClick={() => tap('Tab')} data-testid="remote-tab">
                Tab
              </button>
            </>
          )}
          <button type="button" className={tool} onClick={() => {
              tap('Enter');
              clearTyped();
            }} data-testid="remote-enter">
            Enter
          </button>
          {!phone && (
          <>
          <button
            type="button"
            className={ctrlHeld ? toolActive : tool}
            aria-pressed={ctrlHeld}
            onClick={() => toggleModifier('ctrl')}
            data-testid="remote-ctrl"
          >
            Ctrl
          </button>
          <button
            type="button"
            className={altHeld ? toolActive : tool}
            aria-pressed={altHeld}
            onClick={() => toggleModifier('alt')}
            data-testid="remote-alt"
          >
            Alt
          </button>
          </>
          )}
          <button
            type="button"
            className={keyboardOpen ? toolActive : tool}
            aria-pressed={keyboardOpen}
            onClick={() => {
              if (keyboardOpen) {
                lastText.current = '';
                if (touchInput.current) touchInput.current.value = '';
                setKeyboardOpen(false);
              } else {
                setKeyboardOpen(true);
              }
            }}
            data-testid="remote-keyboard"
          >
            {ru ? 'Клавиатура' : 'Keyboard'}
          </button>
        </div>
        {keyboardOpen && (
          <div className="flex items-center gap-2 px-2 sm:px-3 pb-1.5">
            <input
              ref={touchInput}
              type="text"
              autoFocus
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              data-remote-keyboard="1"
              data-testid="remote-keyboard-input"
              onKeyDown={onTouchKeyboardKey}
              onInput={onTouchKeyboardInput}
              placeholder={phone ? (ru ? 'Введите текст для телефона' : 'Type text for the phone') : ru ? 'Введите текст для компьютера' : 'Type text for the computer'}
              aria-label={phone ? (ru ? 'Текст для телефона' : 'Text for the phone') : ru ? 'Текст для компьютера' : 'Text for the computer'}
              className="ms-input text-sm w-full min-w-0"
            />
          </div>
        )}
      </div>

      {!ended && !waiting && !available && (
        <SoftNotice kind="warn" className="m-2" testId="remote-unavailable">
          {phone
            ? ru ? 'Телефон сейчас не передаёт изображение.' : 'The phone is not sending the picture right now.'
            : ru
              ? 'Экран сейчас не показывается: там блокировка или запрос прав администратора. Ими отсюда управлять нельзя.'
              : 'The screen is not shown right now: it is locked or asks for administrator rights. Those cannot be controlled from here.'}
        </SoftNotice>
      )}
      {phone && !ended && !waiting && (
        <p className="shrink-0 px-2 sm:px-3 py-1 text-[11px] text-[var(--text-muted)]" data-testid="remote-phone-note">
          {ru
            ? 'Защищённые окна телефона видны чёрными; в поля паролей и часть других полей текст не набирается. Перетаскивание выполняется, когда вы отпускаете. Без действий 10 минут сеанс закончится сам.'
            : 'Secure phone windows show black; text cannot be typed into password and some other fields. A drag is performed when you let go. With no actions for 10 minutes the session ends by itself.'}
        </p>
      )}

      <div className="relative flex-1 min-h-0">
        {/* Касания ловит вся область: увеличенную и сдвинутую картинку можно уменьшить, начав рядом с ней. */}
        <div
          data-testid="remote-area"
          className={`absolute inset-0 touch-none ${actual ? 'overflow-auto' : 'overflow-hidden flex items-center justify-center'}`}
          onPointerDown={(e) => {
            // Фокус уходит с кнопок панели на экран.
            canvas.current?.focus({ preventScroll: true });
            if (e.pointerType === 'touch') touchDown(e);
            else button(e, true);
          }}
          onPointerUp={(e) => {
            if (e.pointerType === 'touch') touchEnd(e, false);
            else button(e, false);
          }}
          onPointerCancel={(e) => {
            if (e.pointerType === 'touch') touchEnd(e, true);
            else send({ t: 'release' });
          }}
          onPointerMove={(e) => {
            if (e.pointerType === 'touch') {
              touchMove(e);
              return;
            }
            const point = canvas.current && screenPoint(canvas.current, e.clientX, e.clientY, e.buttons !== 0);
            if (point) send({ t: 'move', ...point });
          }}
          onContextMenu={(e) => e.preventDefault()}
          onMouseDown={(e) => e.preventDefault()}
        >
          <canvas
            ref={canvas}
            width={0}
            height={0}
            tabIndex={0}
            className={`touch-none outline-none ${actual ? 'block max-w-none' : 'w-full h-full object-contain'}`}
            style={
              view.zoom !== 1 || view.x !== 0 || view.y !== 0
                ? { transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` }
                : undefined
            }
            data-testid="remote-screen"
            data-player
          />
        </div>
        {held && !ended && (
          <p className="ms-card absolute left-1/2 top-2 -translate-x-1/2 px-3 py-1.5 text-[11px] whitespace-nowrap pointer-events-none" role="status" data-testid="remote-held">
            {ru ? 'Отпустите — правая кнопка, ведите — перетаскивание' : 'Lift for right click, move to drag'}
          </p>
        )}
        {!picture && !ended && !waiting && (
          <div className="absolute inset-0 flex items-center justify-center pointer-events-none text-xs text-[var(--text-muted)]">
            {ru ? 'Ждём изображение…' : 'Waiting for the picture…'}
          </div>
        )}
        {waiting && !ended && (
          <div className="absolute inset-0 flex items-center justify-center p-4 pointer-events-none">
            <p className="ms-card p-4 max-w-sm text-sm text-[var(--text-primary)] break-words" role="status" data-testid="remote-waiting">
              {ru
                ? `Подтвердите на телефоне «${session.device_name}»: там появился вопрос (или уведомление). Ответ ждём минуту.`
                : `Confirm on the phone "${session.device_name}": a question (or a notification) has appeared there. The answer is awaited for a minute.`}
            </p>
          </div>
        )}
        {leaving && !ended && (
          <div className="absolute inset-0 flex items-center justify-center p-4 bg-black/60">
            <div className="ms-card p-5 space-y-4 w-full max-w-sm" role="alertdialog" data-testid="remote-leave">
              <p className="text-sm text-[var(--text-primary)] break-words">
                {ru ? `Отключиться от «${session.device_name}»?` : `Disconnect from "${session.device_name}"?`}
              </p>
              <div className="flex flex-col gap-2">
                <button type="button" className="ms-btn-secondary text-sm py-3 justify-center" onClick={() => setLeaving(false)} data-testid="remote-stay">
                  {ru ? 'Остаться' : 'Stay'}
                </button>
                <button type="button" className="ms-btn-primary text-sm py-3 justify-center" onClick={disconnect} data-testid="remote-leave-ok">
                  {ru ? 'Отключиться' : 'Disconnect'}
                </button>
              </div>
            </div>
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
