/**
 * Общий такт декора: около 30 кадров в секунду, при скрытом окне — ни одного.
 * Между кадрами ждём таймером, а не пустыми requestAnimationFrame: каждый из них заставляет браузер
 * пересчитать всю страницу.
 */
type FrameHandler = (now: number) => void;

const WAIT_MS = 22; // плюс ожидание ближайшего кадра экрана: ~33 мс на 60 Гц
const handlers = new Set<FrameHandler>();
let timer = 0;
let raf = 0;

function frame(now: number) {
  handlers.forEach((h) => h(now));
  timer = window.setTimeout(() => {
    raf = window.requestAnimationFrame(frame);
  }, WAIT_MS);
}

function restart() {
  window.clearTimeout(timer);
  window.cancelAnimationFrame(raf);
  if (handlers.size > 0 && !document.hidden) raf = window.requestAnimationFrame(frame);
}

/** Вызывать на каждом такте; возвращает отписку. */
export function onDecorFrame(handler: FrameHandler): () => void {
  if (handlers.size === 0) document.addEventListener('visibilitychange', restart);
  handlers.add(handler);
  if (handlers.size === 1) restart();
  return () => {
    handlers.delete(handler);
    if (handlers.size > 0) return;
    document.removeEventListener('visibilitychange', restart);
    restart();
  };
}

/**
 * Ровный такт по кадрам экрана для летящих частиц: 60 или 30 в секунду. Пауза таймером давала неровные
 * промежутки, и снег падал рывками. При скрытом окне кадров нет.
 */
export function onSmoothFrame(handler: FrameHandler, fps: 30 | 60): () => void {
  // Запас в 4 мс: кадры экрана приходят не точно через 16,7 мс.
  const gap = 1000 / fps - 4;
  let id = 0;
  let last = -Infinity;
  const tick = (now: number) => {
    if (now - last >= gap) {
      last = now;
      handler(now);
    }
    id = window.requestAnimationFrame(tick);
  };
  const sync = () => {
    window.cancelAnimationFrame(id);
    if (!document.hidden) id = window.requestAnimationFrame(tick);
  };
  document.addEventListener('visibilitychange', sync);
  sync();
  return () => {
    document.removeEventListener('visibilitychange', sync);
    window.cancelAnimationFrame(id);
  };
}
