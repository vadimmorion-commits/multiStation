// Копирование в буфер обмена. navigator.clipboard работает только в безопасном контексте (https или localhost),
// а веб узла часто открывают по http://LAN-IP с телефона, поэтому есть запасной путь через временное текстовое поле.
export async function copyText(text: string, fallbackEl?: HTMLInputElement | HTMLTextAreaElement | null): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText && window.isSecureContext !== false) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // пробуем запасной путь
  }
  if (typeof document === 'undefined') return false;
  const prevFocus = document.activeElement as HTMLElement | null;
  const el = fallbackEl && document.contains(fallbackEl) ? fallbackEl : document.createElement('textarea');
  const temp = el !== fallbackEl;
  if (temp) {
    const ta = el as HTMLTextAreaElement;
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.setAttribute('aria-hidden', 'true');
    ta.style.cssText = 'position:fixed;top:0;left:0;width:1px;height:1px;opacity:0;pointer-events:none;';
    document.body.appendChild(ta);
  }
  try {
    el.focus();
    el.select();
    (el as HTMLInputElement).setSelectionRange?.(0, text.length);
    return document.execCommand('copy');
  } catch {
    return false;
  } finally {
    if (temp) el.remove();
    try {
      prevFocus?.focus?.();
    } catch {
      // фокус не вернуть
    }
  }
}
