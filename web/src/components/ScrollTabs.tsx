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
}

/** Место под стрелкой: активный или сфокусированный пункт не должен под неё прятаться. */
const ARROW_PAD = 40;

/**
 * Полоса вкладок в одну строку. Если пункты не помещаются, у переполненного края появляются
 * затухание и стрелка ‹ или ›. Активный пункт (`data-active` / `aria-selected`) прокручивается в видимую часть.
 */
export const ScrollTabs: React.FC<ScrollTabsProps> = ({ lang, children, className = '', role }) => {
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const shownActive = useRef<Element | null>(null);
  const [canLeft, setCanLeft] = useState(false);
  const [canRight, setCanRight] = useState(false);

  const update = useCallback(() => {
    const el = scrollerRef.current;
    if (!el) return;
    setCanLeft(el.scrollLeft > 4);
    setCanRight(el.scrollWidth - el.clientWidth - el.scrollLeft > 4);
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
  });

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      revealActive();
      update();
    });
    ro.observe(el);
    el.addEventListener('scroll', update, { passive: true });
    return () => {
      ro.disconnect();
      el.removeEventListener('scroll', update);
    };
  }, [revealActive, update]);

  const step = (dir: -1 | 1) => {
    const el = scrollerRef.current;
    if (!el) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollBy({ left: dir * Math.max(140, Math.round(el.clientWidth * 0.65)), behavior: reduced ? 'auto' : 'smooth' });
  };

  const arrow = (dir: -1 | 1) => (
    <div
      className={`absolute inset-y-0 z-10 flex items-center pointer-events-none ${
        dir < 0 ? 'left-0 pl-1 pr-4 rounded-l-xl' : 'right-0 pr-1 pl-4 rounded-r-xl'
      }`}
      style={{ background: `linear-gradient(${dir < 0 ? 90 : 270}deg, var(--bg-subtle) 60%, transparent)` }}
    >
      {/* вне порядка Tab: с клавиатуры пункты прокручиваются сами при фокусе */}
      <button
        type="button"
        tabIndex={-1}
        data-scroll-arrow={dir < 0 ? 'left' : 'right'}
        onClick={() => step(dir)}
        aria-label={tr(lang, dir < 0 ? 'scrollTabsLeft' : 'scrollTabsRight')}
        className="pointer-events-auto w-6 h-7 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] shadow-sm flex items-center justify-center cursor-pointer"
      >
        <Icon name={dir < 0 ? 'chevron-left' : 'chevron-right'} size={13} />
      </button>
    </div>
  );

  return (
    <div data-scroll-tabs className={`relative rounded-xl bg-[var(--bg-subtle)] w-fit max-w-full min-w-0 ${className}`}>
      {canLeft && arrow(-1)}
      <div ref={scrollerRef} role={role} className="flex items-center gap-1 p-1 overflow-x-auto no-scrollbar scroll-px-10">
        {children}
      </div>
      {canRight && arrow(1)}
    </div>
  );
};
