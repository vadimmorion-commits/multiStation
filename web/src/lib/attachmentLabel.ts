/** Подпись вложения там, где вместо текста нужна строка: цитата ответа, список чатов. */
export function attachmentLabel(type: string, title: string, lang: 'ru' | 'en'): string {
  if (type === 'photo') return lang === 'ru' ? '📷 Фото' : '📷 Photo';
  if (type === 'voice') return lang === 'ru' ? '🎤 Голосовое сообщение' : '🎤 Voice message';
  return `📎 ${title || (lang === 'ru' ? 'Файл' : 'File')}`;
}
