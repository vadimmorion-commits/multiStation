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

/** «только что», «5 мин назад», «3 ч назад», «2 дн. назад» по числу секунд (как присылает карта сети). */
export function agoFromSeconds(sec: number | null | undefined, lang: 'ru' | 'en'): string {
  const ru = lang === 'ru';
  if (sec === null || sec === undefined || !Number.isFinite(sec)) return ru ? 'связи ещё не было' : 'no contact yet';
  const min = Math.floor(Math.max(0, sec) / 60);
  if (min < 1) return ru ? 'только что' : 'just now';
  if (min < 60) return ru ? `${min} мин назад` : `${min} min ago`;
  const h = Math.floor(min / 60);
  if (h < 24) return ru ? `${h} ч назад` : `${h} h ago`;
  const d = Math.floor(h / 24);
  return ru ? `${d} дн. назад` : `${d} d ago`;
}
