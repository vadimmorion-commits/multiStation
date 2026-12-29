// Даты по местному времени пользователя: группы сообщений «Сегодня/Вчера» не должны считаться по UTC.
const pad = (n: number) => String(n).padStart(2, '0');

/** Ключ дня ГГГГ-ММ-ДД по местному часовому поясу. */
export function localDateKey(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Ключ дня для ISO-времени с сервера; если время не разобрать, берём первые 10 символов как есть. */
export function dateKeyOfIso(iso: string | undefined | null): string {
  const s = iso || '';
  // Дата без времени — уже нужный день: Date.parse счёл бы её полночью по Гринвичу и сдвинул к соседнему.
  if (/^\d{4}-\d\d-\d\d$/.test(s)) return s;
  const t = Date.parse(s);
  return Number.isNaN(t) ? s.slice(0, 10) : localDateKey(new Date(t));
}

const MONTHS_RU_GEN = [
  'января',
  'февраля',
  'марта',
  'апреля',
  'мая',
  'июня',
  'июля',
  'августа',
  'сентября',
  'октября',
  'ноября',
  'декабря',
];
const MONTHS_EN = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

/** Заголовок дня для сетки фото: «Сегодня», «Вчера», «15 марта», «15 марта 2024». */
export function dayHeading(dateIso: string, lang: 'ru' | 'en', now: Date = new Date()): string {
  const key = (dateIso || '').slice(0, 10);
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  if (!m) return dateIso || '';
  const y = Number(m[1]);
  const mo = Number(m[2]);
  const d = Number(m[3]);
  if (mo < 1 || mo > 12 || d < 1) return dateIso || '';
  if (key === localDateKey(now)) return lang === 'ru' ? 'Сегодня' : 'Today';
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (key === localDateKey(yesterday)) return lang === 'ru' ? 'Вчера' : 'Yesterday';
  if (lang === 'ru') {
    const month = MONTHS_RU_GEN[mo - 1];
    return y === now.getFullYear() ? `${d} ${month}` : `${d} ${month} ${y}`;
  }
  const month = MONTHS_EN[mo - 1];
  return y === now.getFullYear() ? `${month} ${d}` : `${month} ${d}, ${y}`;
}

/**
 * «ГГГГ-ММ-ДД ЧЧ:ММ» по местному времени устройства. Узел хранит время по Гринвичу: RFC3339 с поясом
 * или «ГГГГ-ММ-ДД ЧЧ:ММ:СС» из SQLite без него. Даты без времени и готовые подписи («Только что») — как есть.
 */
export function localDateTime(value: string | null | undefined): string {
  const s = value || '';
  const m = /^(\d{4}-\d\d-\d\d)[T ](\d\d:\d\d(?::\d\d(?:\.\d+)?)?)(Z|[+-]\d\d:?\d\d)?$/i.exec(s);
  if (!m) return s;
  const d = new Date(`${m[1]}T${m[2]}${m[3] || 'Z'}`);
  if (Number.isNaN(d.getTime())) return s;
  return `${localDateKey(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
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
