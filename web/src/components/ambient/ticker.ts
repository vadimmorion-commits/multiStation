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
