// Общее поведение модального окна: начальный фокус, ловушка фокуса (Tab/Shift+Tab), закрытие по Escape,
// возврат фокуса на элемент, с которого окно открыли, и правильные ARIA-атрибуты диалога.
import { useEffect, useRef } from 'react';
import type { RefObject } from 'react';

const FOCUSABLE =
  'a[href],button:not([disabled]),input:not([disabled]):not([type="hidden"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

// Открытые окна друг над другом: Escape и Tab обрабатывает только самое верхнее.
const stack: symbol[] = [];

function focusables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => !el.hasAttribute('hidden') && el.getAttribute('aria-hidden') !== 'true',
  );
}

export interface ModalProps {
  ref: RefObject<HTMLDivElement | null>;
  role: 'dialog';
  'aria-modal': true;
  'aria-label': string;
  tabIndex: -1;
}

/**
 * Возвращает свойства для корневого элемента окна: `<div {...useModal(onClose, title)} ...>`.
 * Фокус при открытии: элемент с data-autofocus, иначе первый доступный, иначе само окно.
 */
export function useModal(onClose: () => void, label: string): ModalProps {
  const ref = useRef<HTMLDivElement | null>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const id = Symbol('modal');
    stack.push(id);
    const prev = document.activeElement as HTMLElement | null;
    const root = ref.current;
    if (root) {
      const target = root.querySelector<HTMLElement>('[data-autofocus]') || focusables(root)[0] || root;
      target.focus({ preventScroll: true });
    }
    const onKey = (e: KeyboardEvent) => {
      if (stack[stack.length - 1] !== id) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        closeRef.current();
        return;
      }
      if (e.key !== 'Tab' || !ref.current) return;
      const items = focusables(ref.current);
      if (items.length === 0) {
        e.preventDefault();
        ref.current.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement as HTMLElement | null;
      const inside = !!active && ref.current.contains(active);
      if (e.shiftKey && (active === first || !inside || active === ref.current)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && (active === last || !inside)) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      const i = stack.indexOf(id);
      if (i >= 0) stack.splice(i, 1);
      // Возвращаем фокус, если элемент ещё на странице.
      if (prev && document.contains(prev)) {
        try {
          prev.focus({ preventScroll: true });
        } catch {
          // фокус вернуть нельзя
        }
      }
    };
  }, []);

  return { ref, role: 'dialog', 'aria-modal': true, 'aria-label': label, tabIndex: -1 };
}
