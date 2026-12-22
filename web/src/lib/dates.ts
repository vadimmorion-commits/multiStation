// Даты по местному времени пользователя: группы сообщений «Сегодня/Вчера» не должны считаться по UTC.
const pad = (n: number) => String(n).padStart(2, '0');

/** Ключ дня ГГГГ-ММ-ДД по местному часовому поясу. */
export function localDateKey(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Ключ дня для ISO-времени с сервера; если время не разобрать, берём первые 10 символов как есть. */
export function dateKeyOfIso(iso: string | undefined | null): string {
  const s = iso || '';
  const t = Date.parse(s);
  return Number.isNaN(t) ? s.slice(0, 10) : localDateKey(new Date(t));
}
