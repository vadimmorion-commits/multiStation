// Стрелки пульта и клавиатуры между карточками «Кинотеатра» (`data-cinema-card`). Пока фокус не на карточке,
// стрелки не трогаем: в полях, списках и на странице они работают как обычно.
import { useEffect } from 'react';
import type { RefObject } from 'react';

const STEPS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

export function useRemoteNav(root: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const step = STEPS[e.key];
      if (!step || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !root.current) return;
      const cards = Array.from(root.current.querySelectorAll<HTMLElement>('[data-cinema-card]')).filter((c) => c.offsetParent !== null);
      const active = document.activeElement as HTMLElement | null;
      const go = (card: HTMLElement) => {
        e.preventDefault();
        card.focus({ preventScroll: true });
        card.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      };
      if (!active || active === document.body) {
        // Пульт без Tab: первая же стрелка «вниз» или «вправо» ставит фокус на первую карточку.
        if ((e.key === 'ArrowDown' || e.key === 'ArrowRight') && cards[0] && window.scrollY < 40) go(cards[0]);
        return;
      }
      if (!cards.includes(active)) return;
      const centre = (el: HTMLElement) => {
        const r = el.getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2, h: r.height };
      };
      const from = centre(active);
      const [dx, dy] = step;
      let best: HTMLElement | null = null;
      let bestScore = Infinity;
      for (const card of cards) {
        if (card === active) continue;
        const to = centre(card);
        const along = (to.x - from.x) * dx + (to.y - from.y) * dy;
        const across = Math.abs((to.x - from.x) * dy) + Math.abs((to.y - from.y) * dx);
        // Вверх и вниз — только в другой ряд; влево и вправо — только в своём.
        if (dy ? along < from.h / 2 : along < 4 || across > from.h / 2) continue;
        const score = dy ? along * 4 + across : along;
        if (score < bestScore) {
          best = card;
          bestScore = score;
        }
      }
      if (best) go(best);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [root]);
}
