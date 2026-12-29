import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Lang } from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';

interface ScrollTabsProps {
  lang: Lang;
  children: React.ReactNode;
  className?: string;
  /** Роль самой полосы, например `tablist`. */
  role?: string;
  /** С какой ширины экрана переносить пункты на новую строку вместо прокрутки. */
  wrapFrom?: 'sm' | 'md' | 'lg' | 'always';
}

const WRAP_CLASSES: Record<NonNullable<ScrollTabsProps['wrapFrom']>, string> = {
  always: 'flex-wrap',
  sm: 'sm:flex-wrap',
  md: 'md:flex-wrap',
  lg: 'lg:flex-wrap',
};

/** Место под стрелкой: активный или сфокусированный пункт не должен под неё прятаться. */
const ARROW_PAD = 44;

/** Сдвиг мыши, после которого нажатие считается перетаскиванием полосы, а не выбором вкладки. */
const DRAG_THRESHOLD = 6;

/**
 * Полоса вкладок в одну строку. Если пункты не помещаются, переполненный край плавно растворяется, у него появляется
 * стрелка ‹ или ›, а снизу — тонкий указатель положения. Прокручивается стрелками, колесом, перетаскиванием и пальцем.
 * Активный пункт (`data-active` / `aria-selected`) прокручивается в видимую часть.
 */
export const ScrollTabs: React.FC<ScrollTabsProps> = ({ lang, children, className = '', role, wrapFrom }) => {
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const shownActive = useRef<Element | null>(null);
  const drag = useRef({ active: false, moved: false, startX: 0, startScroll: 0 });
  const [canLeft, setCanLeft] = useState(false);
  const [canRight, setCanRight] = useState(false);
  const [thumb, setThumb] = useState({ left: 0, width: 100 });
  const [dragging, setDragging] = useState(false);
  // Подсветка выбранной вкладки переезжает от пункта к пункту.
  const [pill, setPill] = useState<{ left: number; top: number; width: number; height: number } | null>(null);

  const measurePill = useCallback(() => {
    const active = scrollerRef.current?.querySelector<HTMLElement>('[data-active="true"], [aria-selected="true"]');
    const next = active
      ? { left: active.offsetLeft, top: active.offsetTop, width: active.offsetWidth, height: active.offsetHeight }
      : null;
    setPill((prev) =>
      prev && next && prev.left === next.left && prev.top === next.top && prev.width === next.width && prev.height === next.height
        ? prev
        : next,
    );
  }, []);

  const update = useCallback(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const max = el.scrollWidth - el.clientWidth;
    setCanLeft(max > 4 && el.scrollLeft > 4);
    setCanRight(max - el.scrollLeft > 4);
    if (max <= 4) return;
    const width = Math.max(18, Math.round((el.clientWidth / el.scrollWidth) * 100));
    const left = Math.round((el.scrollLeft / max) * (100 - width));
    setThumb((prev) => (prev.left === left && prev.width === width ? prev : { left, width }));
  }, []);

  const revealActive = useCallback(() => {
    const el = scrollerRef.current;
    const active = el?.querySelector<HTMLElement>('[data-active="true"], [aria-selected="true"]');
    shownActive.current = active ?? null;
    if (!el || !active) return;
    const box = el.getBoundingClientRect();
    const item = active.getBoundingClientRect();
    // только сама полоса: scrollIntoView сдвинул бы и страницу
    if (item.left < box.left + ARROW_PAD) el.scrollLeft -= box.left + ARROW_PAD - item.left;
    else if (item.right > box.right - ARROW_PAD) el.scrollLeft += item.right - (box.right - ARROW_PAD);
  }, []);

  // после каждой отрисовки: надписи и счётчики на вкладках могли измениться
  useEffect(() => {
    const active = scrollerRef.current?.querySelector('[data-active="true"], [aria-selected="true"]') ?? null;
    if (active !== shownActive.current) revealActive();
    update();
    measurePill();
  });

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      revealActive();
      update();
      measurePill();
    });
    ro.observe(el);
    // Колесо двигает полосу, пока есть куда; у края прокручивается страница. Обработчик не пассивный, поэтому не через React.
    const onWheel = (e: WheelEvent) => {
      const max = el.scrollWidth - el.clientWidth;
      if (e.ctrlKey || max <= 4 || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      if (e.deltaY < 0 ? el.scrollLeft <= 1 : el.scrollLeft >= max - 1) return;
      e.preventDefault();
      el.scrollLeft += e.deltaMode === WheelEvent.DOM_DELTA_LINE ? e.deltaY * 32 : e.deltaY;
    };
    el.addEventListener('scroll', update, { passive: true });
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      ro.disconnect();
      el.removeEventListener('scroll', update);
      el.removeEventListener('wheel', onWheel);
    };
  }, [measurePill, revealActive, update]);

  const step = (dir: -1 | 1) => {
    const el = scrollerRef.current;
    if (!el) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollBy({ left: dir * Math.max(140, Math.round(el.clientWidth * 0.65)), behavior: reduced ? 'auto' : 'smooth' });
  };

  const startDrag = (e: React.PointerEvent) => {
    const el = scrollerRef.current;
    const active = e.pointerType === 'mouse' && e.button === 0 && !!el && el.scrollWidth > el.clientWidth + 4;
    drag.current = { active, moved: false, startX: e.clientX, startScroll: el?.scrollLeft ?? 0 };
  };

  const moveDrag = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d.active || !scrollerRef.current) return;
    const dx = e.clientX - d.startX;
    if (!d.moved && Math.abs(dx) > DRAG_THRESHOLD) {
      d.moved = true;
      setDragging(true);
    }
    if (d.moved) scrollerRef.current.scrollLeft = d.startScroll - dx;
  };

  const stopDrag = () => {
    drag.current.active = false;
    setDragging(false);
  };

  /** Отпускание после перетаскивания — не выбор вкладки. */
  const swallowDragClick = (e: React.MouseEvent) => {
    if (!drag.current.moved || e.detail === 0) return;
    drag.current.moved = false;
    e.preventDefault();
    e.stopPropagation();
  };

  const arrow = (dir: -1 | 1) => (
    // вне порядка Tab: с клавиатуры пункты прокручиваются сами при фокусе
    <button
      type="button"
      tabIndex={-1}
      data-scroll-arrow={dir < 0 ? 'left' : 'right'}
      onClick={() => step(dir)}
      aria-label={tr(lang, dir < 0 ? 'scrollTabsLeft' : 'scrollTabsRight')}
      className={`absolute top-1/2 -translate-y-1/2 z-10 w-7 h-7 rounded-full bg-[var(--bg-surface)] border border-[var(--border-strong)] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] shadow-md flex items-center justify-center cursor-pointer transition-colors ${
        dir < 0 ? 'left-1.5' : 'right-1.5'
      }`}
    >
      <Icon name={dir < 0 ? 'chevron-left' : 'chevron-right'} size={14} />
    </button>
  );

  const overflowing = canLeft || canRight;
  const maskImage = overflowing
    ? `linear-gradient(90deg, ${canLeft ? 'transparent 0, black 44px' : 'black 0'}, ${
        canRight ? 'black calc(100% - 44px), transparent 100%' : 'black 100%'
      })`
    : undefined;

  return (
    <div
      data-scroll-tabs
      data-has-pill={pill ? 'true' : undefined}
      className={`relative overflow-hidden rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-subtle)] w-fit max-w-full min-w-0 ${className}`}
    >
      {canLeft && arrow(-1)}
      <div
        ref={scrollerRef}
        role={role}
        onPointerDown={startDrag}
        onPointerMove={moveDrag}
        onPointerUp={stopDrag}
        onPointerCancel={stopDrag}
        onPointerLeave={stopDrag}
        onClickCapture={swallowDragClick}
        style={{ maskImage, WebkitMaskImage: maskImage }}
        className={`ms-scroll-wrap relative flex items-center gap-1 p-1 overflow-x-auto no-scrollbar scroll-px-11 select-none ${
          dragging ? 'cursor-grabbing' : overflowing ? 'cursor-grab' : ''
        } ${wrapFrom ? WRAP_CLASSES[wrapFrom] : ''}`}
      >
        {pill && (
          <span
            aria-hidden="true"
            className="ms-tab-pill pointer-events-none absolute left-0 top-0 rounded-lg bg-[var(--bg-surface)] shadow-sm border border-[var(--border-hairline)]"
            style={{ width: pill.width, height: pill.height, transform: `translate(${pill.left}px, ${pill.top}px)` }}
          />
        )}
        {children}
      </div>
      {canRight && arrow(1)}
      {overflowing && (
        <div aria-hidden="true" className="h-[2.5px] mx-2 mb-1 rounded-full bg-[var(--border-hairline)] overflow-hidden pointer-events-none">
          <div
            className="h-full rounded-full bg-[var(--accent)]/65"
            style={{ width: `${thumb.width}%`, marginLeft: `${thumb.left}%` }}
          />
        </div>
      )}
    </div>
  );
};
