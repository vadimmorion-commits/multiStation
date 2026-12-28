// Окно плеера, которое можно двигать и менять в размере: мышью, пальцем (за край) и щипком.
// Место и размер запоминаются на устройстве отдельно для каждого режима; двойной щелчок по заголовку возвращает обычные.
import React, { useCallback, useEffect, useRef, useState } from 'react';

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type Corner = 'nw' | 'ne' | 'sw' | 'se';

interface Margins {
  top: number;
  bottom: number;
}

const MIN_W = 220;
const MIN_H = 160;

export function clampBox(b: Box, m: Margins): Box {
  const maxW = window.innerWidth;
  const maxH = Math.max(MIN_H, window.innerHeight - m.top - m.bottom);
  const w = Math.min(Math.max(b.w, Math.min(MIN_W, maxW)), maxW);
  const h = Math.min(Math.max(b.h, MIN_H), maxH);
  return {
    w,
    h,
    x: Math.min(Math.max(0, b.x), maxW - w),
    y: Math.min(Math.max(m.top, b.y), Math.max(m.top, window.innerHeight - m.bottom - h)),
  };
}

export function useFloatingBox(key: string, margins: () => Margins) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [box, setBox] = useState<Box | null>(() => {
    try {
      const v = JSON.parse(localStorage.getItem(key) || 'null') as Box | null;
      return v && [v.x, v.y, v.w, v.h].every(Number.isFinite) ? v : null;
    } catch {
      return null;
    }
  });
  const marginsRef = useRef(margins);
  marginsRef.current = margins;
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const dragged = useRef(false);

  // Поворот экрана или уменьшение окна программы: окно плеера не должно остаться за краем.
  const [, setScreen] = useState(0);
  useEffect(() => {
    const onResize = () => setScreen((n) => n + 1);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const current = (): Box => {
    const r = ref.current!.getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  };

  const save = (b: Box) => {
    const next = clampBox(b, marginsRef.current());
    setBox(next);
    localStorage.setItem(key, JSON.stringify(next));
  };

  const follow = (move: (e: PointerEvent) => void) => {
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
  };

  const startDrag = useCallback((e: React.PointerEvent) => {
    if (!ref.current || e.button !== 0 || (e.target as HTMLElement).closest('button,input,select,a')) return;
    if (document.fullscreenElement) return;
    const from = current();
    const sx = e.clientX;
    const sy = e.clientY;
    const id = e.pointerId;
    dragged.current = false;
    follow((m) => {
      if (m.pointerId !== id || pointers.current.size > 1) return;
      if (!dragged.current && Math.hypot(m.clientX - sx, m.clientY - sy) < 6) return;
      dragged.current = true;
      save({ ...from, x: from.x + m.clientX - sx, y: from.y + m.clientY - sy });
    });
  }, []);

  const startResize = (corner: Corner) => (e: React.PointerEvent) => {
    if (!ref.current) return;
    e.preventDefault();
    e.stopPropagation();
    const from = current();
    const sx = e.clientX;
    const sy = e.clientY;
    follow((m) => {
      const dx = m.clientX - sx;
      const dy = m.clientY - sy;
      const w = Math.max(MIN_W, from.w + (corner[1] === 'e' ? dx : -dx));
      const h = Math.max(MIN_H, from.h + (corner[0] === 's' ? dy : -dy));
      save({
        w,
        h,
        x: corner[1] === 'e' ? from.x : from.x + from.w - w,
        y: corner[0] === 's' ? from.y : from.y + from.h - h,
      });
    });
  };

  // Щипок двумя пальцами: размер меняется вокруг середины окна.
  const pinch = useRef<{ dist: number; box: Box } | null>(null);
  const distance = () => {
    const [a, b] = [...pointers.current.values()];
    return Math.hypot(a.x - b.x, a.y - b.y);
  };
  const lift = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
    pinch.current = null;
  };
  const pinchHandlers = {
    onPointerDownCapture: (e: React.PointerEvent) => {
      if (e.pointerType !== 'touch') return;
      if (e.isPrimary) pointers.current.clear();
      pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (pointers.current.size === 2 && ref.current) pinch.current = { dist: distance(), box: current() };
    },
    onPointerMove: (e: React.PointerEvent) => {
      if (!pointers.current.has(e.pointerId)) return;
      pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (pointers.current.size !== 2 || !pinch.current || !pinch.current.dist) return;
      dragged.current = true;
      const k = distance() / pinch.current.dist;
      const b = pinch.current.box;
      save({ w: b.w * k, h: b.h * k, x: b.x + (b.w * (1 - k)) / 2, y: b.y + (b.h * (1 - k)) / 2 });
    },
    onPointerUp: lift,
    onPointerCancel: lift,
    // Щелчок после перетаскивания не должен ставить видео на паузу.
    onClickCapture: (e: React.MouseEvent) => {
      if (dragged.current) {
        dragged.current = false;
        e.stopPropagation();
        e.preventDefault();
      }
    },
  };

  const reset = (e?: React.MouseEvent) => {
    if (e && (e.target as HTMLElement).closest('button,input,select,a')) return;
    localStorage.removeItem(key);
    setBox(null);
  };

  const shown = box ? clampBox(box, margins()) : null;
  const style: React.CSSProperties | undefined = shown
    ? {
        position: 'fixed',
        left: shown.x,
        top: shown.y,
        width: shown.w,
        height: shown.h,
        right: 'auto',
        bottom: 'auto',
        margin: 0,
        maxWidth: 'none',
        maxHeight: 'none',
      }
    : undefined;

  return { ref, style, sized: !!shown, startDrag, startResize, reset, pinchHandlers };
}
