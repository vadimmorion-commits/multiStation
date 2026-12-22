// Подписи «Я» и «Чат» зависят от языка интерфейса, поэтому в данных хранится только признак (mine / untitled),
// а готовая строка подставляется при показе. Объекты, у которых подпись уже верная, не пересоздаются.
import { tr } from '../i18n';
import type { ChatMessage, ChatThread, Lang } from '../types';

/** Заглушён ли чат сейчас (истёкшая заглушка не действует). */
export function isChatMuted(c: Pick<ChatThread, 'muted' | 'mutedUntil'>, now = Date.now()): boolean {
  return !!c.muted && (!c.mutedUntil || c.mutedUntil > now);
}

export function chatTitle(c: Pick<ChatThread, 'title' | 'untitled'>, lang: Lang): string {
  return c.title || (c.untitled ? tr(lang, 'chat_default_title') : '');
}

function localizeMessage(m: ChatMessage, me: string): ChatMessage {
  let out = m;
  if (m.isMe && !m.isSystem && m.senderName !== me) out = { ...out, senderName: me };
  if (m.replyTo?.senderMine && m.replyTo.senderName !== me) out = { ...out, replyTo: { ...m.replyTo, senderName: me } };
  return out;
}

/** Чаты в виде для показа: «Я» у своих сообщений и «Чат» у чатов без названия на языке интерфейса. */
export function localizeChats(chats: ChatThread[], lang: Lang): ChatThread[] {
  const me = tr(lang, 'chat_me_name');
  return chats.map((c) => {
    const title = chatTitle(c, lang);
    let changed = title !== c.title;
    const messages = c.messages.map((m) => {
      const next = localizeMessage(m, me);
      if (next !== m) changed = true;
      return next;
    });
    return changed ? { ...c, title, messages: messages.some((m, i) => m !== c.messages[i]) ? messages : c.messages } : c;
  });
}
