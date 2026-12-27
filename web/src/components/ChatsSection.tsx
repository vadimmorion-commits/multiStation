import React, { useEffect, useRef, useState } from 'react';
import {
  AppSettings,
  ChatMessage,
  ChatThread,
  NetworkCondition,
  PeerPresenceStatus,
  PresenceMode,
} from '../types';
import { tr } from '../i18n';
import { copyText } from '../lib/clipboard';
import { useModal } from '../lib/useModal';
import { localDateKey } from '../lib/dates';
import { isChatMuted } from '../lib/chatLabels';
import { Icon } from './Icons';
import { ChatConfirmDialog, ChatDialogChoice } from './ChatConfirmDialog';
import { ChatAttachComposer, ChatAttachmentView } from './ChatAttachments';
import { attachmentLabel } from '../lib/attachmentLabel';
import { TrashedChats } from './TrashedChats';
import { ChatMenuAction, ChatMessageMenu } from './ChatMessageMenu';
import { ChatStarredPanel } from './ChatStarredPanel';
import type { ChatScope, StarredMessage } from '../api';

interface ChatsSectionProps {
  /** Простой вид: крупнее и меньше лишнего; поиск по переписке уходит в меню чата. */
  simpleView?: boolean;
  settings: AppSettings;
  chats: ChatThread[];
  activeChatId?: string;
  effectivePresence: PresenceMode;
  networkCondition: NetworkCondition;
  /** Открыть сразу переписку, а не список (чат выбран из уведомления); после этого вызывается onOpenThreadDone. */
  openThread?: boolean;
  onOpenThreadDone?: () => void;
  /** Id чата, переписка которого видна (пусто — на телефоне открыт список): от этого зависит отметка «прочитано». */
  onThreadOnScreenChange?: (chatId: string) => void;
  onSelectChatId?: (chatId: string) => void;
  onSendMessage: (
    chatId: string,
    text: string,
    replyTo?: { id?: string; senderName: string; preview: string; senderMine?: boolean },
    attachment?: ChatMessage['attachment']
  ) => void;
  /** Возвращает id созданного чата или пустую строку, если создать не удалось. */
  onCreateChat: (title: string, members?: string[]) => Promise<string>;
  /** Другие устройства семьи: кому адресовать новый чат. */
  familyPeers?: { id: string; name: string }[];
  onToggleReaction: (chatId: string, msgId: string, label: string) => void;
  onTogglePinMessage: (chatId: string, msgId: string) => void;
  onEditMessage: (chatId: string, msgId: string, newText: string) => void;
  /** scope «me»: убрать у себя; «all»: удалить у всех (только своё сообщение). */
  onDeleteMessage: (chatId: string, msgId: string, scope: ChatScope, undo?: boolean) => void;
  onToggleStar: (chatId: string, msgId: string, starred: boolean) => Promise<boolean>;
  onForwardMessage: (msg: ChatMessage, targetChatId: string) => void;
  onSaveToNotes: (chatTitle: string, msg: ChatMessage) => void;
  /** Заглушить чат (untilMs — время окончания, без него навсегда) или вернуть звук. Настройка этого устройства. */
  onMuteChat?: (chatId: string, muted: boolean, untilMs?: number) => void;
  onClearChat: (chatId: string, scope: ChatScope) => void;
  onDeleteChat: (chatId: string, scope: ChatScope) => void;
  onMarkChatRead: (chatId: string) => void;
  onMarkAllRead: () => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  /** Состояние связи с другими устройствами семьи (по времени последней синхронизации). */
  peerLink?: 'ok' | 'stale' | 'no_peers';
  /** Сколько других устройств семьи недавно синхронизировались и сколько их всего (для шапки чата). */
  peerStats?: { recent: number; total: number };
  onRetryMessage?: (chatId: string, msgId: string) => void;
  onOpenPhotoLightbox: (src: string) => void;
  onNotify: (msg: string) => void;
}

// Реальных звонков из чата пока нет (вызовы смотрим отдельно).
const SHOW_CALL_BUTTONS = false;

const QUICK_EMOJIS = ['👍', '❤️', '😂', '😮', '😢', '🔥', '👏', '🙏'];
const MAX_LEN = 4000;
/** Отменить отправку (удалить у всех одним нажатием) можно в первые минуты после отправки. */
const UNDO_WINDOW_MS = 5 * 60 * 1000;
const LONG_PRESS_MS = 450;

const isLocalChatId = (id: string) => id.startsWith('chat-');
const isUnsentId = (id: string) => id.startsWith('m-');

/** «Сегодня», «Вчера» или дата; строки не в формате ГГГГ-ММ-ДД показываются как есть. */
function formatDay(group: string, lang: 'ru' | 'en'): string {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(group)) return group;
  const now = new Date();
  const today = localDateKey(now);
  const yesterday = localDateKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1));
  if (group === today) return lang === 'ru' ? 'Сегодня' : 'Today';
  if (group === yesterday) return lang === 'ru' ? 'Вчера' : 'Yesterday';
  return new Date(`${group}T12:00:00`).toLocaleDateString(lang === 'ru' ? 'ru-RU' : 'en-US', {
    day: 'numeric',
    month: 'long',
    year: now.getFullYear() === Number(group.slice(0, 4)) ? undefined : 'numeric',
  });
}
const COMPOSER_EMOJIS = ['😊', '👍', '❤️', '😂', '🔥', '🎉', '🙏', '👌', '🤝', '📌'];

/** Подпись и цвет присутствия собеседника; null, если присутствие неизвестно (серверные чаты семьи). */
function getPeerStatusMeta(status: PeerPresenceStatus, lang: 'ru' | 'en'): { color: string; label: string } | null {
  if (status === 'unknown') return null;
  const map: Record<Exclude<PeerPresenceStatus, 'unknown'>, { labelRu: string; labelEn: string; color: string }> = {
    online: { labelRu: 'в сети', labelEn: 'online', color: 'var(--status-ok)' },
    in_call: {
      labelRu: 'в звонке · занят',
      labelEn: 'in a call · busy',
      color: 'var(--status-warn)',
    },
    away: { labelRu: 'отошёл', labelEn: 'away', color: 'var(--text-muted)' },
    dnd: {
      labelRu: 'не беспокоить',
      labelEn: 'do not disturb',
      color: 'var(--status-danger)',
    },
    offline: { labelRu: 'не в сети', labelEn: 'offline', color: 'var(--text-muted)' },
  };
  return {
    color: map[status].color,
    label: lang === 'ru' ? map[status].labelRu : map[status].labelEn,
  };
}

/** Две буквы для круглого аватара: первые буквы двух первых слов (знаки и эмодзи пропускаются). */
function getChatInitials(title: string): string {
  const words = title.match(/[\p{L}\p{N}]+/gu) ?? [];
  const [first, second] = words;
  if (first && second) return `${[...first][0]}${[...second][0]}`.toUpperCase();
  if (first) return [...first].slice(0, 2).join('').toUpperCase();
  return '#';
}

const AVATAR_TONES = [
  'rgba(56, 189, 248, 0.22)',
  'rgba(129, 140, 248, 0.22)',
  'rgba(52, 211, 153, 0.22)',
  'rgba(251, 191, 36, 0.22)',
  'rgba(244, 114, 182, 0.22)',
  'rgba(45, 212, 191, 0.22)',
];

/** Цвет аватара постоянный для чата: зависит только от его id. */
function getAvatarTone(id: string): string {
  let hash = 0;
  for (let i = 0; i < id.length; i += 1) hash = (hash * 31 + id.charCodeAt(i)) | 0;
  return AVATAR_TONES[Math.abs(hash) % AVATAR_TONES.length];
}

type ChatFilter = 'all' | 'unread' | 'direct' | 'group';
/** Та же граница, что у `lg:` в Tailwind: с неё чаты в две колонки. */
const WIDE_QUERY = '(min-width: 1024px)';

const ChatAvatar: React.FC<{
  id: string;
  title: string;
  status: { color: string; label: string } | null;
  size: 'lg' | 'sm';
}> = ({ id, title, status, size }) => (
  <span
    aria-hidden="true"
    className={`relative rounded-full border border-[var(--border-hairline)] font-bold text-[var(--text-primary)] flex items-center justify-center shrink-0 ${
      size === 'lg' ? 'w-11 h-11 text-sm' : 'w-9 h-9 text-xs'
    }`}
    style={{ backgroundColor: getAvatarTone(id) }}
  >
    {getChatInitials(title)}
    {status && (
      <span
        className={`absolute bottom-0 right-0 rounded-full border-2 border-[var(--bg-surface)] ${size === 'lg' ? 'w-3 h-3' : 'w-2.5 h-2.5'}`}
        style={{ backgroundColor: status.color }}
      />
    )}
  </span>
);

/** Выбор чата для пересылки сообщения. */
const ForwardDialog: React.FC<{
  title: string;
  emptyText: string;
  cancelLabel: string;
  targets: { id: string; title: string }[];
  onClose: () => void;
  onPick: (chatId: string) => void;
}> = ({ title, emptyText, cancelLabel, targets, onClose, onPick }) => {
  const modal = useModal(onClose, title);
  return (
    <div
      {...modal}
      data-testid="chat-forward-dialog"
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-end sm:items-center justify-center p-3 sm:p-4 outline-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-sm p-4 space-y-3 shadow-2xl max-h-[80dvh] flex flex-col"
      >
        <h3 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h3>
        <div className="min-h-0 overflow-y-auto divide-y divide-[var(--border-hairline)] rounded-lg border border-[var(--border-hairline)]">
          {targets.length === 0 && <div className="p-3 text-xs text-[var(--text-secondary)]">{emptyText}</div>}
          {targets.map((c) => (
            <button
              key={c.id}
              type="button"
              data-testid="chat-forward-target"
              onClick={() => onPick(c.id)}
              className="w-full text-left px-3 py-2.5 text-sm text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer truncate"
            >
              {c.title}
            </button>
          ))}
        </div>
        <div className="flex justify-end">
          <button type="button" data-autofocus onClick={onClose} className="ms-btn-ghost text-xs">
            {cancelLabel}
          </button>
        </div>
      </div>
    </div>
  );
};


export const ChatsSection: React.FC<ChatsSectionProps> = ({
  simpleView = false,
  settings,
  chats,
  activeChatId,
  effectivePresence,
  networkCondition,
  openThread = false,
  onOpenThreadDone,
  onThreadOnScreenChange,
  onSelectChatId,
  onSendMessage,
  onCreateChat,
  familyPeers = [],
  onToggleReaction,
  onTogglePinMessage,
  onEditMessage,
  onDeleteMessage,
  onToggleStar,
  onForwardMessage,
  onSaveToNotes,
  onMuteChat,
  onClearChat,
  onDeleteChat,
  onMarkChatRead,
  onMarkAllRead,
  onStartCall,
  peerLink = 'ok',
  peerStats,
  onRetryMessage,
  onOpenPhotoLightbox,
  onNotify,
}) => {
  const { lang } = settings;
  const [selectedId, setSelectedId] = useState<string>(activeChatId || chats[0]?.id || '');
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [replyTo, setReplyTo] = useState<{ id?: string; senderName: string; preview: string; senderMine?: boolean } | null>(null);
  const [newChatName, setNewChatName] = useState('');
  const [newChatTo, setNewChatTo] = useState<string[]>([]);
  const [searchQuery, setSearchQuery] = useState('');
  const [inChatQuery, setInChatQuery] = useState('');
  const [showInChatSearch, setShowInChatSearch] = useState(false);
  const [showNewChatForm, setShowNewChatForm] = useState(false);
  const [chatFilter, setChatFilter] = useState<ChatFilter>('all');
  // На телефоне два экрана: список чатов и переписка; на широком экране видны оба сразу.
  const [mobileView, setMobileView] = useState<'list' | 'thread'>(openThread ? 'thread' : 'list');
  const starredFromRef = useRef<'list' | 'thread'>('list');
  const [showComposerEmoji, setShowComposerEmoji] = useState(false);
  const [editingMsgId, setEditingMsgId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [menuMsgId, setMenuMsgId] = useState<string | null>(null);
  const [deleteMsgId, setDeleteMsgId] = useState<string | null>(null);
  const [forwardMsgId, setForwardMsgId] = useState<string | null>(null);
  const [chatMenuOpen, setChatMenuOpen] = useState(false);
  const [chatDialog, setChatDialog] = useState<'clear' | 'hide' | 'delete' | 'mute' | null>(null);
  const [showStarred, setShowStarred] = useState(false);
  const [jumpTo, setJumpTo] = useState<{ chatId: string; msgId: string } | null>(null);
  const [highlightId, setHighlightId] = useState<string | null>(null);

  const feedRef = useRef<HTMLDivElement | null>(null);
  const stickRef = useRef(true);
  const lastChatRef = useRef('');
  const pressTimerRef = useRef<number | null>(null);
  const pressStartRef = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    if (activeChatId) {
      setSelectedId(activeChatId);
    }
  }, [activeChatId]);

  // Чат открыт из уведомления: сразу переписка, даже если раздел уже был открыт на списке.
  useEffect(() => {
    if (!openThread) return;
    setShowStarred(false);
    setMobileView('thread');
    onOpenThreadDone?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openThread]);

  // Широкий экран (lg): список и переписка видны одновременно.
  const [wide, setWide] = useState(() => window.matchMedia?.(WIDE_QUERY).matches ?? true);
  useEffect(() => {
    const mq = window.matchMedia?.(WIDE_QUERY);
    if (!mq) return;
    const on = () => setWide(mq.matches);
    on();
    mq.addEventListener('change', on);
    return () => mq.removeEventListener('change', on);
  }, []);
  const threadOnScreen = wide || (mobileView === 'thread' && !showStarred);
  // Выбранного чата может уже не быть в списке (его только что скрыли): тогда на экране ничего своего нет.
  const threadOnScreenId = threadOnScreen && chats.some((c) => c.id === selectedId) ? selectedId : '';
  useEffect(() => {
    onThreadOnScreenChange?.(threadOnScreenId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [threadOnScreenId]);
  useEffect(
    () => () => onThreadOnScreenChange?.(''),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    []
  );

  // Открытый чат скрыт или удалён (здесь или на другом устройстве): на телефоне возвращаемся к списку.
  useEffect(() => {
    if (mobileView === 'thread' && !showStarred && selectedId && !chats.some((c) => c.id === selectedId)) {
      setMobileView('list');
    }
  }, [chats, selectedId, mobileView, showStarred]);

  const activeChat = chats.find((c) => c.id === selectedId) ?? chats[0];

  // Ответ, правка, поиск, меню и диалоги относятся к одному чату: сбрасываем их при смене чата, каким бы путём она
  // ни произошла. Возврат к списку и повторное открытие того же чата ничего не сбрасывают.
  useEffect(() => {
    setReplyTo(null);
    setEditingMsgId(null);
    setEditDraft('');
    setShowInChatSearch(false);
    setInChatQuery('');
    setShowComposerEmoji(false);
    setMenuMsgId(null);
    setDeleteMsgId(null);
    setForwardMsgId(null);
    setChatMenuOpen(false);
    setChatDialog(null);
  }, [activeChat?.id]);

  // Поиск в списке только по названию: сообщения грузятся по чату, искать текст можно внутри открытого чата.
  const listQuery = searchQuery.trim().toLowerCase();
  const filteredChats = chats.filter((c) => {
    if (listQuery && !c.title.toLowerCase().includes(listQuery)) return false;
    if (chatFilter === 'unread') return c.unread > 0;
    if (chatFilter === 'direct') return c.kind === 'direct';
    if (chatFilter === 'group') return c.kind === 'group';
    return true;
  });

  const totalUnread = chats.reduce((acc, c) => acc + c.unread, 0);
  // Как в счётчике меню: заглушённые чаты в общий счётчик не входят.
  const loudUnread = chats.reduce((acc, c) => (isChatMuted(c) ? acc : acc + c.unread), 0);
  const otherUnread = chats.reduce(
    (acc, c) => (c.id === activeChat?.id || isChatMuted(c) ? acc : acc + c.unread),
    0
  );
  const totalMissedCalls = chats.reduce((acc, c) => acc + (c.missedCalls ?? 0), 0);

  const visibleMessages = activeChat
    ? inChatQuery.trim()
      ? activeChat.messages.filter((m) =>
          m.text.toLowerCase().includes(inChatQuery.trim().toLowerCase())
        )
      : activeChat.messages
    : [];

  // К последнему сообщению прокручиваем при смене чата и пока пользователь у нижнего края; читающего историю не дёргаем.
  useEffect(() => {
    const switched = lastChatRef.current !== (activeChat?.id ?? '');
    lastChatRef.current = activeChat?.id ?? '';
    if (feedRef.current && (switched || stickRef.current)) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
      stickRef.current = true;
    }
  }, [activeChat?.id, activeChat?.messages.length]);

  // На телефоне лента загружается, пока виден только список (скрытую не прокрутить): при открытии переписки — вниз.
  useEffect(() => {
    if (!threadOnScreen || !feedRef.current) return;
    feedRef.current.scrollTop = feedRef.current.scrollHeight;
    stickRef.current = true;
  }, [threadOnScreen]);

  const pinnedMsg =
    activeChat?.pinnedMessageId
      ? activeChat.messages.find((m) => m.id === activeChat.pinnedMessageId && !m.deleted)
      : undefined;
  const showPinnedBar = Boolean(
    activeChat?.pinnedMessageId && (pinnedMsg || (!activeChat.loaded && !isLocalChatId(activeChat.id)))
  );

  const scrollToMessage = (msgId: string) => {
    const el = feedRef.current?.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(msgId)}"]`);
    if (!el) return false;
    el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    stickRef.current = false;
    setHighlightId(msgId);
    window.setTimeout(() => setHighlightId((cur) => (cur === msgId ? null : cur)), 1800);
    return true;
  };

  // Переход к сообщению из избранного: ждём, пока чат и его сообщения появятся на экране.
  useEffect(() => {
    if (!jumpTo) return;
    // Чата уже нет в списке (удалён или скрыт): переход невозможен, не ждём вечно.
    if (!chats.some((c) => c.id === jumpTo.chatId)) {
      setJumpTo(null);
      onNotify(tr(lang, 'chat_err_chat_not_found'));
      return;
    }
    // Страховка: если чат так и не открылся или сообщение не появилось, ожидание снимается.
    const guard = window.setTimeout(() => setJumpTo(null), 8000);
    return () => window.clearTimeout(guard);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jumpTo, chats]);

  useEffect(() => {
    if (!jumpTo || !activeChat || activeChat.id !== jumpTo.chatId) return;
    if (activeChat.messages.some((m) => m.id === jumpTo.msgId)) {
      if (inChatQuery) setInChatQuery('');
      const target = jumpTo.msgId;
      setJumpTo(null);
      window.setTimeout(() => scrollToMessage(target), 60);
    } else if (activeChat.loaded) {
      setJumpTo(null);
      onNotify(tr(lang, 'chat_err_message_not_found'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [jumpTo, activeChat?.id, activeChat?.messages, activeChat?.loaded]);

  const currentDraft = activeChat ? drafts[activeChat.id] ?? '' : '';

  const handleSelectChat = (id: string) => {
    setSelectedId(id);
    onSelectChatId?.(id);
    setMobileView('thread');
    setShowStarred(false);
    onMarkChatRead(id);
  };

  const handleSend = () => {
    if (currentDraft.trim()) sendNow(currentDraft.trim());
  };
  const sendNow = (text: string, attachment?: ChatMessage['attachment']) => {
    if (!activeChat) return;
    if (text.length > MAX_LEN) {
      onNotify(tr(lang, 'chat_text_too_long'));
      return;
    }
    stickRef.current = true;
    onSendMessage(activeChat.id, text, replyTo ?? undefined, attachment);
    setDrafts((prev) => ({ ...prev, [activeChat.id]: '' }));
    setReplyTo(null);
    setShowComposerEmoji(false);
  };

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    const to = familyPeers.filter((d) => newChatTo.includes(d.id));
    const title = newChatName.trim() || to.map((d) => d.name).join(', ');
    if (!title) return;
    // Созданный чат открывается, как только узел вернул его id; при неудаче остаёмся там, где были.
    void onCreateChat(title, to.map((d) => d.id)).then((id) => {
      if (!id) return;
      setSelectedId(id);
      setMobileView('thread');
    });
    setNewChatName('');
    setNewChatTo([]);
    setShowNewChatForm(false);
  };

  const openStarred = () => {
    starredFromRef.current = mobileView;
    setShowStarred(true);
    setMobileView('thread');
  };
  const closeStarred = () => {
    setShowStarred(false);
    setMobileView(starredFromRef.current);
  };

  // ---------- меню сообщения, удаление, пересылка, меню чата ----------

  const menuMsg = activeChat && menuMsgId ? activeChat.messages.find((m) => m.id === menuMsgId) : undefined;
  const deleteMsg = activeChat && deleteMsgId ? activeChat.messages.find((m) => m.id === deleteMsgId) : undefined;
  const forwardMsg = activeChat && forwardMsgId ? activeChat.messages.find((m) => m.id === forwardMsgId) : undefined;
  const forwardTargets = chats.filter((c) => !isLocalChatId(c.id));

  const startPress = (msgId: string, e: React.PointerEvent) => {
    if (e.pointerType === 'mouse' || editingMsgId === msgId) return;
    pressStartRef.current = { x: e.clientX, y: e.clientY };
    if (pressTimerRef.current) window.clearTimeout(pressTimerRef.current);
    pressTimerRef.current = window.setTimeout(() => {
      pressTimerRef.current = null;
      setMenuMsgId(msgId);
    }, LONG_PRESS_MS);
  };
  const movePress = (e: React.PointerEvent) => {
    const st = pressStartRef.current;
    if (!st || !pressTimerRef.current) return;
    if (Math.abs(e.clientX - st.x) > 8 || Math.abs(e.clientY - st.y) > 8) endPress();
  };
  function endPress() {
    if (pressTimerRef.current) window.clearTimeout(pressTimerRef.current);
    pressTimerRef.current = null;
  }

  const copyMessageText = (text: string) => {
    void copyText(text).then((ok) => onNotify(tr(lang, ok ? 'chat_copied' : 'chat_copy_failed')));
  };

  const buildMessageActions = (msg: ChatMessage): ChatMenuAction[] => {
    if (!activeChat) return [];
    const chatId = activeChat.id;
    const real = !isLocalChatId(chatId) && !isUnsentId(msg.id);
    const hasText = msg.text.trim().length > 0;
    const close = () => setMenuMsgId(null);
    const list: ChatMenuAction[] = [];
    if (real) {
      list.push({
        id: 'reply',
        label: tr(lang, 'chat_act_reply'),
        icon: 'reply',
        onSelect: () => {
          setReplyTo({ id: msg.id, senderName: msg.senderName, preview: (msg.text || (msg.attachment ? attachmentLabel(msg.attachment.type, msg.attachment.title, lang) : '')).slice(0, 65), senderMine: msg.isMe });
          close();
        },
      });
    }
    if (real && (hasText || msg.attachment?.hash) && forwardTargets.length > 1) {
      list.push({
        id: 'forward',
        label: tr(lang, 'chat_act_forward'),
        icon: 'share',
        onSelect: () => {
          close();
          setForwardMsgId(msg.id);
        },
      });
    }
    if (hasText) {
      list.push({
        id: 'copy',
        label: tr(lang, 'chat_act_copy'),
        icon: 'copy',
        onSelect: () => {
          copyMessageText(msg.text);
          close();
        },
      });
    }
    if (real) {
      list.push({
        id: 'star',
        label: tr(lang, msg.starred ? 'chat_act_unstar' : 'chat_act_star'),
        icon: 'star',
        active: msg.starred,
        onSelect: () => {
          onToggleStar(chatId, msg.id, !msg.starred);
          close();
        },
      });
    }
    if (hasText) {
      list.push({
        id: 'note',
        label: tr(lang, 'chat_act_note'),
        icon: 'note',
        onSelect: () => {
          onSaveToNotes(activeChat.title, msg);
          close();
        },
      });
    }
    if (real) {
      const pinned = activeChat.pinnedMessageId === msg.id;
      list.push({
        id: 'pin',
        label: tr(lang, pinned ? 'chat_act_unpin' : 'chat_act_pin'),
        icon: 'pin',
        active: pinned,
        onSelect: () => {
          onTogglePinMessage(chatId, msg.id);
          close();
        },
      });
    }
    if (real && msg.isMe && hasText && !msg.attachment) {
      list.push({
        id: 'edit',
        label: tr(lang, 'chat_act_edit'),
        icon: 'pencil',
        onSelect: () => {
          setEditingMsgId(msg.id);
          setEditDraft(msg.text);
          close();
        },
      });
    }
    if (real && msg.isMe && msg.createdMs && Date.now() - msg.createdMs < UNDO_WINDOW_MS) {
      list.push({
        id: 'undo',
        label: tr(lang, 'chat_act_undo'),
        icon: 'rotate',
        danger: true,
        onSelect: () => {
          onDeleteMessage(chatId, msg.id, 'all', true);
          close();
        },
      });
    }
    list.push({
      id: 'delete',
      label: tr(lang, 'chat_act_delete'),
      icon: 'trash',
      danger: true,
      onSelect: () => {
        close();
        // Сообщение, которое ещё не дошло до узла, убирается без вопросов: у других его нет.
        if (!real) onDeleteMessage(chatId, msg.id, 'me');
        else setDeleteMsgId(msg.id);
      },
    });
    return list;
  };

  const buildChatMenuActions = (): ChatMenuAction[] => {
    if (!activeChat) return [];
    const close = () => setChatMenuOpen(false);
    const list: ChatMenuAction[] = [
      ...(simpleView
        ? [
            {
              id: 'search-in-chat',
              label: tr(lang, 'chat_search_in_chat'),
              icon: 'search' as const,
              onSelect: () => {
                close();
                setShowInChatSearch((v) => !v);
                setInChatQuery('');
              },
            },
          ]
        : []),
      {
        id: 'starred',
        label: tr(lang, 'chat_starred_open_btn'),
        icon: 'star',
        onSelect: () => {
          close();
          openStarred();
        },
      },
      {
        id: 'clear',
        label: tr(lang, 'chat_clear'),
        icon: 'trash',
        onSelect: () => {
          close();
          setChatDialog('clear');
        },
      },
      {
        id: 'hide',
        label: tr(lang, 'chat_hide'),
        icon: 'x',
        onSelect: () => {
          close();
          setChatDialog('hide');
        },
      },
    ];
    if (onMuteChat && activeChat.muteSupported && !isLocalChatId(activeChat.id)) {
      const muted = isChatMuted(activeChat);
      list.splice(1, 0, {
        id: muted ? 'unmute' : 'mute',
        label: tr(lang, muted ? 'chat_act_unmute' : 'chat_act_mute'),
        icon: muted ? 'bell' : 'volume-mute',
        onSelect: () => {
          close();
          if (muted) onMuteChat(activeChat.id, false);
          else setChatDialog('mute');
        },
      });
    }
    if (activeChat.canDelete ?? activeChat.canModerate) {
      list.push({
        id: 'delete-all',
        label: tr(lang, 'chat_delete_all'),
        icon: 'trash',
        danger: true,
        onSelect: () => {
          close();
          setChatDialog('delete');
        },
      });
    }
    return list;
  };

  const buildChatDialog = () => {
    if (!activeChat || !chatDialog) return null;
    const chatId = activeChat.id;
    const done = () => setChatDialog(null);
    if (chatDialog === 'clear') {
      const choices: ChatDialogChoice[] = [
        {
          id: 'clear-me',
          label: tr(lang, 'chat_clear_me'),
          hint: tr(lang, 'chat_clear_me_hint'),
          onSelect: () => {
            done();
            onClearChat(chatId, 'me');
          },
        },
      ];
      if (activeChat.canModerate) {
        choices.push({
          id: 'clear-all',
          label: tr(lang, 'chat_clear_all'),
          hint: tr(lang, 'chat_clear_all_hint'),
          danger: true,
          onSelect: () => {
            done();
            onClearChat(chatId, 'all');
          },
        });
      }
      return (
        <ChatConfirmDialog
          title={tr(lang, 'chat_clear_title')}
          choices={choices}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={done}
          testId="chat-clear-dialog"
        />
      );
    }
    if (chatDialog === 'mute' && onMuteChat) {
      const hourMs = Date.now() + 60 * 60 * 1000;
      const tomorrow = new Date();
      tomorrow.setDate(tomorrow.getDate() + 1);
      tomorrow.setHours(8, 0, 0, 0);
      return (
        <ChatConfirmDialog
          title={tr(lang, 'chat_mute_title')}
          text={tr(lang, 'chat_mute_text')}
          choices={[
            {
              id: 'mute-1h',
              label: tr(lang, 'chat_mute_1h'),
              onSelect: () => {
                done();
                onMuteChat(chatId, true, hourMs);
              },
            },
            {
              id: 'mute-tomorrow',
              label: tr(lang, 'chat_mute_tomorrow'),
              hint: tr(lang, 'chat_mute_tomorrow_hint'),
              onSelect: () => {
                done();
                onMuteChat(chatId, true, tomorrow.getTime());
              },
            },
            {
              id: 'mute-forever',
              label: tr(lang, 'chat_mute_forever'),
              hint: tr(lang, 'chat_mute_forever_hint'),
              onSelect: () => {
                done();
                onMuteChat(chatId, true);
              },
            },
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={done}
          testId="chat-mute-dialog"
        />
      );
    }
    if (chatDialog === 'hide') {
      return (
        <ChatConfirmDialog
          title={tr(lang, 'chat_hide_title')}
          text={tr(lang, 'chat_hide_hint')}
          choices={[
            {
              id: 'hide',
              label: tr(lang, 'chat_hide_confirm'),
              onSelect: () => {
                done();
                onDeleteChat(chatId, 'me');
              },
            },
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={done}
          testId="chat-hide-dialog"
        />
      );
    }
    return (
      <ChatConfirmDialog
        title={tr(lang, 'chat_delete_all_title')}
        text={tr(lang, 'chat_delete_all_hint')}
        choices={[
          {
            id: 'delete-chat-all',
            label: tr(lang, 'chat_delete_all_confirm'),
            danger: true,
            onSelect: () => {
              done();
              onDeleteChat(chatId, 'all');
            },
          },
        ]}
        cancelLabel={tr(lang, 'cancel')}
        onCancel={done}
        testId="chat-delete-dialog"
      />
    );
  };

  const openStarredMessage = (chatId: string, msgId: string) => {
    if (!chats.some((c) => c.id === chatId)) {
      onNotify(tr(lang, 'chat_err_chat_not_found'));
      return;
    }
    setShowStarred(false);
    setMobileView('thread');
    if (chatId !== activeChat?.id) handleSelectChat(chatId);
    setJumpTo({ chatId, msgId });
  };

  const handleCallAttempt = (mode: 'video' | 'audio') => {
    if (!activeChat) return;
    if (activeChat.peerStatus === 'in_call') {
      onNotify(
        lang === 'ru'
          ? `${activeChat.title} сейчас в звонке и не может принять вызов`
          : `${activeChat.title} is currently on another call`
      );
      return;
    }
    if (activeChat.peerStatus === 'dnd') {
      onNotify(
        lang === 'ru'
          ? `${activeChat.title} в режиме «Не беспокоить» — лучше оставить сообщение`
          : `${activeChat.title} is in Do Not Disturb mode`
      );
      return;
    }
    onStartCall(activeChat.title, activeChat.deviceLabel, mode);
  };

  const headerStatus = activeChat ? getPeerStatusMeta(activeChat.peerStatus, lang) : null;
  const headerPeers =
    activeChat && !isLocalChatId(activeChat.id) && peerStats && peerStats.total > 0
      ? tr(lang, 'chat_peers_recent').replace('{n}', String(peerStats.recent)).replace('{total}', String(peerStats.total))
      : '';

  const renderStatusReceipt = (status: ChatMessage['status'], msgId?: string) => {
    if (status === 'failed') {
      return (
        <span
          className="inline-flex items-center gap-1.5 text-[11px] text-[var(--status-warn)] font-medium"
          data-testid="chat-msg-status"
          data-status="failed"
        >
          <span>{tr(lang, 'chat_failed')}</span>
          {onRetryMessage && activeChat && msgId && (
            <button
              type="button"
              data-testid="chat-retry"
              onClick={() => onRetryMessage(activeChat.id, msgId)}
              className="ms-btn-secondary text-[11px] py-0.5 px-2.5 min-h-9 sm:min-h-0"
            >
              {tr(lang, 'chat_retry')}
            </button>
          )}
        </span>
      );
    }
    if (status === 'queued') {
      return (
        <span
          className="inline-flex items-center gap-1 text-[11px] text-[var(--status-warn)] font-medium"
          data-testid="chat-msg-status"
          data-status="queued"
          title={tr(lang, 'chat_status_queued_hint')}
          aria-label={tr(lang, 'chat_status_queued_hint')}
        >
          <Icon name="clock" size={12} />
          <span>{tr(lang, 'chat_status_queued')}</span>
        </span>
      );
    }
    if (status === 'local') {
      return (
        <span
          className="inline-flex items-center gap-1 text-[11px] text-[var(--text-muted)]"
          data-testid="chat-msg-status"
          data-status="local"
          title={tr(lang, 'chat_status_local_hint')}
          aria-label={tr(lang, 'chat_status_local_hint')}
        >
          <Icon name="device" size={12} />
          <span>{tr(lang, 'chat_status_local')}</span>
        </span>
      );
    }
    if (status === 'sent') {
      return (
        <span
          className="inline-flex items-center gap-1 text-[11px] text-[var(--text-muted)]"
          data-testid="chat-msg-status"
          data-status="sent"
          title={tr(lang, 'chat_status_sent_hint')}
          aria-label={tr(lang, 'chat_status_sent_hint')}
        >
          <Icon name="check" size={13} />
          <span>{tr(lang, 'chat_status_sent')}</span>
        </span>
      );
    }
    if (status === 'delivered') {
      return (
        <span
          className="inline-flex items-center gap-1 text-[11px] text-[var(--text-secondary)]"
          data-testid="chat-msg-status"
          data-status="delivered"
          title={tr(lang, 'chat_status_delivered_hint')}
          aria-label={tr(lang, 'chat_status_delivered_hint')}
        >
          <Icon name="check-double" size={13} />
          <span>{tr(lang, 'chat_status_delivered')}</span>
        </span>
      );
    }
    return (
      <span
        className="inline-flex items-center gap-1 text-[11px] text-[var(--accent)] font-medium"
        data-testid="chat-msg-status"
        data-status="read"
        title={tr(lang, 'chat_status_read_hint')}
        aria-label={tr(lang, 'chat_status_read_hint')}
      >
        <Icon name="eye" size={13} />
        <span>{tr(lang, 'chat_status_read')}</span>
      </span>
    );
  };

  const renderLastLine = (chat: ChatThread) => {
    const lastMsg = chat.messages[chat.messages.length - 1];
    if (lastMsg) {
      if (lastMsg.deleted) return tr(lang, 'chat_last_deleted');
      const who = lastMsg.isMe ? (lang === 'ru' ? 'Вы: ' : 'You: ') : lastMsg.isSystem ? '' : `${lastMsg.senderName}: `;
      return `${who}${lastMsg.text}`;
    }
    if (chat.lastDeleted) return tr(lang, 'chat_last_deleted');
    if (chat.lastBody) return `${chat.lastSender ? `${chat.lastSender}: ` : ''}${chat.lastBody}`;
    return lang === 'ru' ? 'Нет сообщений' : 'No messages';
  };

  const renderFilterTabs = () => {
    const items: { id: ChatFilter; label: string; count?: number }[] = [
      { id: 'all', label: tr(lang, 'chat_filter_all'), count: chats.length },
      { id: 'unread', label: tr(lang, 'chat_filter_unread'), count: chats.filter((c) => c.unread > 0).length },
      { id: 'direct', label: tr(lang, 'chat_filter_direct') },
      { id: 'group', label: tr(lang, 'chat_filter_group') },
    ];
    return (
      <div
        role="group"
        aria-label={tr(lang, 'chat_filters')}
        data-testid="chat-filters"
        className="flex items-center gap-1.5 overflow-x-auto no-scrollbar px-3 pb-2.5 shrink-0"
      >
        {items.map((item) => {
          const active = chatFilter === item.id;
          return (
            <button
              key={item.id}
              type="button"
              data-testid={`chat-filter-${item.id}`}
              aria-pressed={active}
              onClick={() => setChatFilter(item.id)}
              className={`px-2.5 py-1 min-h-8 rounded-full text-[11px] font-medium whitespace-nowrap shrink-0 cursor-pointer transition-colors inline-flex items-center gap-1 border ${
                active
                  ? 'bg-[var(--accent)] text-[var(--accent-ink)] border-transparent font-semibold'
                  : 'bg-[var(--bg-elevated)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] border-[var(--border-hairline)]'
              }`}
            >
              <span>{item.label}</span>
              {typeof item.count === 'number' && item.count > 0 && (
                <span className={`text-[10px] tabular-nums ${active ? 'opacity-85' : 'text-[var(--text-muted)]'}`}>
                  {item.count}
                </span>
              )}
            </button>
          );
        })}
      </div>
    );
  };

  const renderChatListRows = () => (
    <div className="divide-y divide-[var(--border-hairline)] overflow-y-auto flex-1 min-h-0" data-testid="chat-list">
      {filteredChats.length === 0 && (
        <div className="p-6 text-center space-y-2" data-testid="chat-list-empty">
          <div className="text-xs font-medium text-[var(--text-secondary)]">
            {tr(lang, chats.length === 0 ? 'chat_list_empty' : 'chat_list_not_found')}
          </div>
          {chats.length === 0 && (
            <div className="text-[11px] text-[var(--text-muted)]">{tr(lang, 'chat_list_empty_hint')}</div>
          )}
          {chats.length > 0 && (listQuery || chatFilter !== 'all') && (
            <button
              type="button"
              data-testid="chat-filter-reset"
              onClick={() => {
                setSearchQuery('');
                setChatFilter('all');
              }}
              className="text-[11px] font-semibold text-[var(--accent)] hover:underline cursor-pointer min-h-9"
            >
              {tr(lang, 'chat_filter_reset')}
            </button>
          )}
        </div>
      )}
      <TrashedChats lang={lang} listKey={chats.map((c) => c.id).join()} onNotify={onNotify} />
      {filteredChats.map((chat) => {
        const isSelected = activeChat?.id === chat.id;
        const statusMeta = getPeerStatusMeta(chat.peerStatus, lang);
        const muted = isChatMuted(chat);
        return (
          <button
            key={chat.id}
            type="button"
            data-testid="chat-list-item"
            aria-current={isSelected ? 'true' : undefined}
            onClick={() => handleSelectChat(chat.id)}
            className={`w-full text-left px-3.5 py-3 transition-colors cursor-pointer flex items-center gap-3 ${
              isSelected
                ? 'lg:bg-[var(--bg-active)] hover:bg-[var(--bg-hover)]'
                : 'hover:bg-[var(--bg-hover)] active:bg-[var(--bg-active)]'
            }`}
          >
            <ChatAvatar id={chat.id} title={chat.title} status={statusMeta} size="lg" />

            <div className="min-w-0 flex-1 space-y-1">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 min-w-0">
                  {chat.pinned && <Icon name="pin" size={12} className="text-[var(--text-muted)] shrink-0" />}
                  <span className="font-semibold text-sm text-[var(--text-primary)] truncate">{chat.title}</span>
                  {muted && (
                    <span
                      role="img"
                      data-testid="chat-muted-icon"
                      title={chat.mutedUntil ? tr(lang, 'chat_muted_until').replace('{time}', new Date(chat.mutedUntil).toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-GB', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })) : tr(lang, 'chat_muted_badge')}
                      aria-label={tr(lang, 'chat_muted_badge')}
                      className="shrink-0 text-[var(--text-muted)] inline-flex"
                    >
                      <Icon name="volume-mute" size={13} />
                    </span>
                  )}
                </div>
                <span className="text-[11px] text-[var(--text-muted)] tabular-nums shrink-0">{chat.lastTime}</span>
              </div>

              <div className="flex items-center justify-between gap-2">
                <div className="text-xs text-[var(--text-secondary)] truncate">{renderLastLine(chat)}</div>
                <div className="flex items-center gap-1 shrink-0">
                  {(chat.missedCalls ?? 0) > 0 && (
                    <span
                      className="h-5 px-1.5 rounded-full bg-[var(--status-danger-soft)] text-[var(--status-danger)] text-[10px] font-semibold inline-flex items-center gap-0.5 tabular-nums"
                      title={lang === 'ru' ? 'Пропущенные звонки' : 'Missed calls'}
                    >
                      <Icon name="phone-off" size={10} />
                      {chat.missedCalls}
                    </span>
                  )}
                  {chat.unread > 0 && (
                    <span
                      data-testid="chat-unread-badge"
                      data-muted={muted ? 'true' : undefined}
                      className={`min-w-[20px] h-5 px-1.5 rounded-full text-[11px] font-bold flex items-center justify-center tabular-nums ${
                        muted
                          ? 'bg-[var(--bg-subtle)] text-[var(--text-secondary)] border border-[var(--border-hairline)]'
                          : 'bg-[var(--accent)] text-[var(--accent-ink)]'
                      }`}
                    >
                      {chat.unread}
                    </span>
                  )}
                </div>
              </div>

              {!simpleView && (statusMeta || chat.deviceLabel) && (
                <div className="text-[11px] text-[var(--text-muted)] truncate flex items-center gap-1.5">
                  {statusMeta && <span style={{ color: statusMeta.color }}>{statusMeta.label}</span>}
                  {statusMeta && chat.deviceLabel && <span>·</span>}
                  {chat.deviceLabel && <span className="truncate">{chat.deviceLabel}</span>}
                </div>
              )}
            </div>
          </button>
        );
      })}
    </div>
  );

  return (
    <>
    <div
      data-testid="chats-root"
      data-mobile-view={mobileView}
      className="flex-1 min-h-0 flex flex-col lg:gap-4"
    >
      {/* Заголовок раздела на широком экране (на телефоне место отдано переписке) */}
      <div className="hidden lg:flex items-center justify-between gap-3 shrink-0">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {tr(lang, 'chatsTitle')}
          </h1>
          <p className="text-sm text-[var(--text-secondary)]">
            {tr(lang, 'chatsDesc')}
          </p>
        </div>
        <button
          type="button"
          onClick={() => setShowNewChatForm((v) => !v)}
          className="ms-btn-secondary text-sm self-start shrink-0"
        >
          <Icon name="plus" size={16} />
          <span>{tr(lang, 'chat_new_chat')}</span>
        </button>
      </div>

      {/* «Не беспокоить» и пропущенные звонки (узкая строка на телефоне, карточка на широком экране) */}
      {(effectivePresence === 'dnd' || totalMissedCalls > 0) && (
        <div className="px-3 py-2 lg:ms-card lg:px-4 lg:py-3 flex flex-wrap items-center justify-between gap-2 border-b lg:border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shrink-0">
          <div className="flex items-center gap-2 text-xs text-[var(--text-secondary)] min-w-0">
            <span
              className="w-2 h-2 rounded-full shrink-0"
              style={{
                backgroundColor:
                  effectivePresence === 'dnd'
                    ? 'var(--status-danger)'
                    : 'var(--status-warn)',
              }}
            />
            <span className="truncate">
              {effectivePresence === 'dnd'
                ? lang === 'ru'
                  ? `Не беспокоить: ${totalUnread} непроч., пропущено: ${totalMissedCalls}`
                  : `DND active: ${totalUnread} unread, ${totalMissedCalls} missed`
                : lang === 'ru'
                  ? `Пропущенных звонков: ${totalMissedCalls}`
                  : `Missed calls: ${totalMissedCalls}`}
            </span>
          </div>
          {(totalUnread > 0 || totalMissedCalls > 0) && (
            <button
              type="button"
              onClick={onMarkAllRead}
              className="text-[11px] font-semibold text-[var(--accent)] hover:underline cursor-pointer shrink-0"
            >
              {lang === 'ru' ? 'Прочитать всё' : 'Mark all read'}
            </button>
          )}
        </div>
      )}

      {/* Новый чат (на телефоне форма открывается из списка) */}
      {showNewChatForm && (
        <form
          onSubmit={handleCreate}
          className={`${mobileView === 'list' ? 'flex' : 'hidden lg:flex'} flex-wrap p-3 lg:ms-card lg:p-4 items-center gap-2 border-b lg:border border-[var(--border-hairline)] bg-[var(--bg-surface)] shrink-0`}
        >
          {familyPeers.length > 0 && (
            <fieldset className="w-full flex flex-wrap items-center gap-x-4 gap-y-1 text-sm" data-testid="chat-new-to">
              <legend className="text-[11px] text-[var(--text-muted)]">{lang === 'ru' ? 'Кому' : 'To'}</legend>
              <label className="inline-flex items-center gap-1.5 min-h-9 cursor-pointer">
                <input type="checkbox" checked={newChatTo.length === 0} onChange={() => setNewChatTo([])} />
                <span>{lang === 'ru' ? 'Всей семье' : 'Whole family'}</span>
              </label>
              {familyPeers.map((d) => (
                <label key={d.id} className="inline-flex items-center gap-1.5 min-h-9 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={newChatTo.includes(d.id)}
                    onChange={(e) =>
                      setNewChatTo((prev) => (e.target.checked ? [...prev, d.id] : prev.filter((x) => x !== d.id)))
                    }
                  />
                  <span>{d.name}</span>
                </label>
              ))}
            </fieldset>
          )}
          <input
            type="text"
            className="ms-input py-1.5 text-sm min-w-0"
            value={newChatName}
            onChange={(e) => setNewChatName(e.target.value)}
            placeholder={tr(lang, 'newChatPlaceholder')}
            autoFocus
          />
          <button type="submit" className="ms-btn-primary text-xs py-2 px-3 shrink-0">
            <Icon name="plus" size={14} />
            <span>{tr(lang, 'createChat')}</span>
          </button>
          <button
            type="button"
            onClick={() => setShowNewChatForm(false)}
            className="ms-btn-ghost p-2 shrink-0"
            aria-label={tr(lang, 'close')}
          >
            <Icon name="x" size={15} />
          </button>
        </form>
      )}

      {/* Телефон: два экрана («Все чаты» → переписка). Широкий экран: карточка в две колонки. */}
      <div className="relative flex-1 min-h-0 flex flex-col lg:grid lg:grid-cols-12 lg:grid-rows-[minmax(0,1fr)] lg:ms-card lg:overflow-hidden lg:min-h-[400px]">
        {/* Список чатов */}
        <aside
          data-testid="chat-list-pane"
          className={`${
            mobileView === 'list' ? 'flex' : 'hidden'
          } lg:flex lg:col-span-4 lg:border-r border-[var(--border-hairline)] flex-col min-h-0 flex-1 bg-[var(--bg-surface)] lg:bg-transparent`}
        >
          {/* Шапка «Все чаты» на телефоне */}
          <div className="lg:hidden px-3.5 pt-3 pb-2 flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <h2 className="text-base font-bold text-[var(--text-primary)] truncate">
                {tr(lang, 'chat_all_chats')}
              </h2>
              {loudUnread > 0 && (
                <span
                  data-testid="chat-total-unread"
                  className="min-w-[20px] h-5 px-1.5 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] text-[11px] font-bold flex items-center justify-center tabular-nums"
                >
                  {loudUnread}
                </span>
              )}
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                data-testid="chat-starred-btn-mobile"
                onClick={openStarred}
                className="ms-btn-ghost p-2"
                title={tr(lang, 'chat_starred_open_btn')}
                aria-label={tr(lang, 'chat_starred_open_btn')}
              >
                <Icon name="star" size={16} />
              </button>
              <button
                type="button"
                data-testid="chat-new-mobile"
                onClick={() => setShowNewChatForm((v) => !v)}
                className="ms-btn-primary text-xs py-1.5 px-3"
                aria-label={tr(lang, 'chat_new_chat')}
              >
                <Icon name="plus" size={14} />
                <span>{tr(lang, 'chat_new_short')}</span>
              </button>
            </div>
          </div>

          <div className="px-3 pb-2.5 lg:pt-3 flex items-center gap-2 shrink-0">
            <div className="relative flex-1 min-w-0">
              <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
                <Icon name="search" size={15} />
              </span>
              <input
                type="search"
                data-testid="chat-list-search"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={tr(lang, 'chat_search_titles')}
                aria-label={tr(lang, 'chat_search_titles')}
                className="ms-input pl-9 py-2 text-sm"
              />
            </div>
            <button
              type="button"
              data-testid="chat-starred-btn"
              onClick={openStarred}
              className={`hidden lg:inline-flex ms-btn-ghost p-2 ${showStarred ? 'text-[var(--accent)]' : ''}`}
              title={tr(lang, 'chat_starred_open_btn')}
              aria-label={tr(lang, 'chat_starred_open_btn')}
            >
              <Icon name="star" size={16} />
            </button>
          </div>

          {renderFilterTabs()}
          <div className="border-t border-[var(--border-hairline)] flex-1 min-h-0 flex flex-col">
            {renderChatListRows()}
          </div>
        </aside>

        {/* Переписка (на телефоне — отдельный экран со стрелкой «назад») */}
        <section
          data-testid="chat-thread-pane"
          className={`${
            mobileView === 'thread' ? 'flex' : 'hidden'
          } lg:flex flex-1 min-h-0 lg:col-span-8 flex-col bg-[var(--bg-elevated)]/40`}
        >
          {showStarred ? (
            <ChatStarredPanel
              lang={lang}
              onOpen={openStarredMessage}
              onUnstar={(item: StarredMessage) => onToggleStar(item.chatId, item.id, false)}
              onClose={closeStarred}
            />
          ) : activeChat ? (
            <>
              {/* Шапка переписки */}
              <div className="px-2 py-2 lg:px-5 lg:py-3.5 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
                <div className="flex items-center gap-2 min-w-0 flex-1">
                  <button
                    type="button"
                    data-testid="chat-back"
                    onClick={() => setMobileView('list')}
                    className="lg:hidden inline-flex items-center gap-0.5 p-1.5 min-h-10 rounded-xl hover:bg-[var(--bg-hover)] text-[var(--text-primary)] cursor-pointer shrink-0"
                    title={tr(lang, 'chat_back_to_list')}
                    aria-label={
                      otherUnread > 0
                        ? tr(lang, 'chat_back_unread').replace('{n}', String(otherUnread))
                        : tr(lang, 'chat_back_to_list')
                    }
                  >
                    <Icon name="chevron-left" size={20} />
                    {otherUnread > 0 && (
                      <span
                        data-testid="chat-back-unread"
                        className="min-w-[18px] h-[18px] px-1 rounded-full bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums"
                      >
                        {otherUnread}
                      </span>
                    )}
                  </button>

                  <ChatAvatar id={activeChat.id} title={activeChat.title} status={headerStatus} size="sm" />

                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="font-semibold text-sm text-[var(--text-primary)] truncate" data-testid="chat-header-title">
                        {activeChat.title}
                      </span>
                      {isChatMuted(activeChat) && (
                        <span
                          role="img"
                          data-testid="chat-header-muted"
                          title={tr(lang, 'chat_muted_badge')}
                          aria-label={tr(lang, 'chat_muted_badge')}
                          className="shrink-0 text-[var(--text-muted)] inline-flex"
                        >
                          <Icon name="volume-mute" size={13} />
                        </span>
                      )}
                      {headerStatus && (
                        <span
                          className="hidden sm:inline-flex items-center gap-1 text-[11px] font-medium shrink-0"
                          style={{ color: headerStatus.color }}
                        >
                          {headerStatus.label}
                        </span>
                      )}
                    </div>
                    {!simpleView && (
                      <div className="text-[11px] text-[var(--text-muted)] truncate" data-testid="chat-header-sub">
                        {headerStatus && <span className="sm:hidden">{headerStatus.label} · </span>}
                        {[activeChat.members.join(' · '), headerPeers].filter(Boolean).join(' · ')}
                      </div>
                    )}
                  </div>
                </div>

                <div className="flex items-center gap-1 sm:gap-2 shrink-0">
                  {!simpleView && (
                  <button
                    type="button"
                    data-testid="chat-search-btn"
                    onClick={() => {
                      setShowInChatSearch((v) => !v);
                      setInChatQuery('');
                    }}
                    className={`ms-btn-ghost p-2 ${showInChatSearch ? 'text-[var(--accent)]' : ''}`}
                    title={tr(lang, 'chat_search_in_chat')}
                    aria-label={tr(lang, 'chat_search_in_chat')}
                    aria-pressed={showInChatSearch}
                  >
                    <Icon name="search" size={15} />
                  </button>
                  )}
                  <button
                    type="button"
                    data-testid="chat-menu-btn"
                    onClick={() => setChatMenuOpen(true)}
                    className="ms-btn-ghost p-2"
                    title={tr(lang, 'chat_chat_menu')}
                    aria-label={tr(lang, 'chat_chat_menu')}
                  >
                    <Icon name="more" size={16} />
                  </button>
                  {SHOW_CALL_BUTTONS && (
                    <>
                  <button
                    type="button"
                    onClick={() => handleCallAttempt('audio')}
                    className="ms-btn-secondary text-xs p-2 sm:py-1.5 sm:px-3"
                    aria-label={tr(lang, 'audioCall')}
                  >
                    <Icon name="phone" size={14} />
                    <span className="hidden sm:inline">{tr(lang, 'audioCall')}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleCallAttempt('video')}
                    className="ms-btn-primary text-xs p-2 sm:py-1.5 sm:px-3"
                    aria-label={tr(lang, 'videoCall')}
                  >
                    <Icon name="video" size={14} />
                    <span className="hidden sm:inline">{tr(lang, 'videoCall')}</span>
                  </button>
                    </>
                  )}
                </div>
              </div>

              {/* Optional In-Chat Search Bar */}
              {showInChatSearch && (
                <div className="px-3 lg:px-5 py-2 bg-[var(--bg-surface)] border-b border-[var(--border-hairline)] flex items-center gap-2 shrink-0">
                  <Icon name="search" size={14} className="text-[var(--text-muted)]" />
                  <input
                    type="search"
                    value={inChatQuery}
                    onChange={(e) => setInChatQuery(e.target.value)}
                    placeholder={
                      lang === 'ru'
                        ? 'Найти слово в этом чате...'
                        : 'Find text in this conversation...'
                    }
                    className="flex-1 bg-transparent text-xs text-[var(--text-primary)] outline-none placeholder:text-[var(--text-muted)]"
                    autoFocus
                  />
                  {inChatQuery && (
                    <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
                      {visibleMessages.length}
                    </span>
                  )}
                </div>
              )}

              {/* Pinned Message Bar: общий на чат, клик ведёт к сообщению */}
              {showPinnedBar && (
                <div
                  data-testid="chat-pinned-bar"
                  className="px-3 lg:px-5 py-1.5 bg-[var(--bg-subtle)]/70 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 text-xs shrink-0"
                >
                  <button
                    type="button"
                    data-testid="chat-pinned-open"
                    onClick={() => pinnedMsg && scrollToMessage(pinnedMsg.id)}
                    className="flex items-center gap-1.5 min-w-0 text-left cursor-pointer flex-1"
                    title={tr(lang, 'chat_pinned_open')}
                  >
                    <Icon name="pin" size={12} className="text-[var(--accent)] shrink-0" />
                    <span className="font-semibold text-[var(--text-primary)] shrink-0">
                      {pinnedMsg ? `${pinnedMsg.senderName}:` : tr(lang, 'chat_pinned_label')}
                    </span>
                    <span className="text-[var(--text-secondary)] truncate">
                      {pinnedMsg ? pinnedMsg.text : tr(lang, 'chat_pinned_unavailable')}
                    </span>
                  </button>
                  <button
                    type="button"
                    data-testid="chat-unpin"
                    onClick={() =>
                      activeChat.pinnedMessageId &&
                      onTogglePinMessage(activeChat.id, activeChat.pinnedMessageId)
                    }
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer shrink-0 p-1 min-h-9 min-w-9 sm:min-h-0 sm:min-w-0 inline-flex items-center justify-center"
                    title={tr(lang, 'chat_act_unpin')}
                    aria-label={tr(lang, 'chat_act_unpin')}
                  >
                    <Icon name="x" size={13} />
                  </button>
                </div>
              )}

              {/* Offline warning banner when simulating offline */}
              {networkCondition === 'offline' && (
                <div className="px-3 lg:px-5 py-1.5 bg-[var(--status-warn-soft)] text-[var(--status-warn)] text-xs flex items-center gap-2 border-b border-[var(--border-hairline)] shrink-0">
                  <Icon name="alert" size={14} />
                  <span className="truncate">{tr(lang, 'offlineQueueHint')}</span>
                </div>
              )}

              {!activeChat.id.startsWith('chat-') && peerLink !== 'ok' && (
                <div
                  data-testid="chat-link-banner"
                  className="px-3 lg:px-5 py-1.5 bg-[var(--status-warn-soft)] text-[var(--status-warn)] text-xs flex items-center gap-2 border-b border-[var(--border-hairline)] shrink-0"
                >
                  <Icon name="alert" size={14} />
                  <span>{tr(lang, peerLink === 'no_peers' ? 'chat_no_peers' : 'chat_no_link')}</span>
                </div>
              )}

              {/* Independent Scrollable Message Feed */}
              <div
                ref={feedRef}
                data-testid="chat-feed"
                onScroll={(e) => {
                  const el = e.currentTarget;
                  stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
                }}
                className="flex-1 min-h-0 px-3 py-3 lg:p-5 space-y-3 lg:space-y-4 overflow-y-auto"
              >
                {visibleMessages.length === 0 && !inChatQuery.trim() && (
                  <div
                    data-testid="chat-empty"
                    className="h-full flex flex-col items-center justify-center text-center gap-1.5 text-[var(--text-secondary)] px-6"
                  >
                    <Icon name="chat" size={28} className="text-[var(--text-muted)]" />
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {tr(lang, 'chat_empty')}
                    </div>
                    <div className="text-xs max-w-xs">{tr(lang, 'chat_empty_hint')}</div>
                  </div>
                )}
                {visibleMessages.map((msg, idx) => {
                  const showDate =
                    idx === 0 || visibleMessages[idx - 1].dateGroup !== msg.dateGroup;

                  if (msg.isSystem) {
                    return (
                      <div key={msg.id} className="flex justify-center my-1">
                        <div className="px-3 py-1 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)] text-[11px] text-[var(--text-secondary)] flex items-center gap-2">
                          <Icon name="phone-off" size={12} className="text-[var(--status-warn)]" />
                          <span>{msg.text}</span>
                          <span className="text-[var(--text-muted)] tabular-nums">{msg.time}</span>
                        </div>
                      </div>
                    );
                  }

                  const highlighted = highlightId === msg.id;
                  const dateRow = showDate && (
                    <div className="flex items-center gap-3 my-1.5">
                      <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                      <span className="text-[11px] font-medium text-[var(--text-muted)]">
                        {formatDay(msg.dateGroup, lang)}
                      </span>
                      <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                    </div>
                  );

                  // Удалено у всех: серая строка вместо текста, без меню и реакций.
                  if (msg.deleted) {
                    return (
                      <React.Fragment key={msg.id}>
                        {dateRow}
                        <div
                          data-msg-id={msg.id}
                          data-testid="chat-msg-deleted"
                          className={`flex ${msg.isMe ? 'justify-end' : 'justify-start'}`}
                        >
                          <div className="px-3 py-1.5 rounded-2xl border border-dashed border-[var(--border-hairline)] bg-[var(--bg-subtle)]/60 text-xs italic text-[var(--text-muted)] flex items-center gap-2">
                            <Icon name="trash" size={12} />
                            <span>{tr(lang, 'chat_msg_deleted')}</span>
                            <span className="not-italic tabular-nums">{msg.time}</span>
                          </div>
                        </div>
                      </React.Fragment>
                    );
                  }

                  return (
                    <React.Fragment key={msg.id}>
                      {dateRow}

                      <div
                        data-msg-id={msg.id}
                        data-testid="chat-msg"
                        className={`flex flex-col ${
                          msg.isMe ? 'items-end' : 'items-start'
                        }`}
                      >
                        <div
                          onPointerDown={(e) => startPress(msg.id, e)}
                          onPointerMove={movePress}
                          onPointerUp={endPress}
                          onPointerCancel={endPress}
                          onPointerLeave={endPress}
                          onContextMenu={(e) => {
                            if (editingMsgId === msg.id) return;
                            e.preventDefault();
                            setMenuMsgId(msg.id);
                          }}
                          className={`relative max-w-[90%] sm:max-w-[78%] rounded-2xl px-3.5 py-2.5 lg:px-4 lg:py-3 border transition-shadow [-webkit-touch-callout:none] ${
                            msg.isMe
                              ? 'bg-[var(--accent-soft)] border-[var(--accent)]/30 text-[var(--text-primary)]'
                              : 'bg-[var(--bg-surface)] border-[var(--border-hairline)] text-[var(--text-primary)]'
                          } ${highlighted ? 'ring-2 ring-[var(--accent)]' : ''}`}
                        >
                          {!msg.isMe && (
                            <div className="text-xs font-semibold text-[var(--accent)] mb-1">
                              {msg.senderName}
                            </div>
                          )}

                          {msg.forwardedFrom && (
                            <div
                              data-testid="chat-forwarded"
                              className="mb-1.5 text-[11px] text-[var(--text-muted)] flex items-center gap-1"
                            >
                              <Icon name="share" size={11} />
                              <span className="truncate">
                                {tr(lang, 'chat_forwarded_from')} {msg.forwardedFrom}
                              </span>
                            </div>
                          )}

                          {msg.replyTo && (
                            <button
                              type="button"
                              data-testid="chat-reply-quote"
                              onClick={() => msg.replyTo?.id && scrollToMessage(msg.replyTo.id)}
                              className="mb-2 w-full text-left px-2.5 py-1.5 rounded-lg bg-[var(--bg-subtle)] text-xs text-[var(--text-secondary)] border-l-2 border-[var(--accent)] cursor-pointer"
                            >
                              <span className="font-semibold text-[var(--text-primary)]">
                                {msg.replyTo.senderName ? `${msg.replyTo.senderName}: ` : ''}
                              </span>
                              <span className="line-clamp-2 break-words">
                                {msg.replyTo.preview || tr(lang, 'chat_msg_deleted')}
                              </span>
                            </button>
                          )}

                          {/* Вложение, которое браузер пока не показывает: серая заглушка вместо пустого пузыря */}
                          {msg.hasAttachment && !msg.attachment && (
                            <div
                              data-testid="chat-attachment-placeholder"
                              title={tr(lang, 'chat_attachment_hint')}
                              className="mb-2 p-2.5 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-2.5 text-[var(--text-secondary)]"
                            >
                              <Icon name="paperclip" size={16} className="text-[var(--text-muted)]" />
                              <div className="min-w-0">
                                <div className="text-xs font-semibold">
                                  {tr(lang, msg.attachmentKind === 'photo' || msg.attachmentKind === 'image' ? 'chat_attachment_photo' : msg.attachmentKind === 'file' ? 'chat_attachment_file' : msg.attachmentKind === 'voice' || msg.attachmentKind === 'audio' ? 'chat_attachment_voice' : 'chat_attachment')}
                                </div>
                                <div className="text-[11px] text-[var(--text-muted)]">{tr(lang, 'chat_attachment_hint')}</div>
                              </div>
                            </div>
                          )}

                          {msg.attachment?.hash && !msg.deleted && (
                            <ChatAttachmentView attachment={msg.attachment} lang={lang} onOpenPhoto={onOpenPhotoLightbox} />
                          )}

                          {/* Attachment */}
                          {msg.attachment && !msg.attachment.hash &&
                            msg.attachment.type === 'photo' &&
                            msg.attachment.imageSrc && (
                              <button
                                type="button"
                                onClick={() => onOpenPhotoLightbox(msg.attachment!.imageSrc!)}
                                className="block mb-2 rounded-lg overflow-hidden border border-[var(--border-hairline)] cursor-pointer group"
                              >
                                <img
                                  src={msg.attachment.imageSrc}
                                  alt={msg.attachment.title}
                                  referrerPolicy="no-referrer"
                                  className="w-full max-h-48 sm:max-h-52 object-cover group-hover:scale-[1.02] transition-transform"
                                />
                                <div className="px-2.5 py-1.5 text-left text-[11px] text-[var(--text-secondary)] bg-[var(--bg-input)] flex justify-between gap-2">
                                  <span className="truncate">{msg.attachment.title}</span>
                                  <span className="shrink-0">{msg.attachment.meta}</span>
                                </div>
                              </button>
                            )}

                          {msg.attachment && !msg.attachment.hash && msg.attachment.type === 'file' && (
                            <div className="mb-2 p-2.5 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-3">
                              <Icon name="files" size={18} className="text-[var(--accent)]" />
                              <div className="min-w-0">
                                <div className="text-xs font-semibold truncate">
                                  {msg.attachment.title}
                                </div>
                                <div className="text-[11px] text-[var(--text-muted)]">
                                  {msg.attachment.meta}
                                </div>
                              </div>
                            </div>
                          )}

                          {editingMsgId === msg.id ? (
                            <div className="space-y-2">
                              <textarea
                                rows={2}
                                maxLength={MAX_LEN}
                                data-testid="chat-edit-input"
                                value={editDraft}
                                onChange={(e) => setEditDraft(e.target.value)}
                                onKeyDown={(e) => {
                                  if (e.key === 'Escape') setEditingMsgId(null);
                                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                                    e.preventDefault();
                                    if (editDraft.trim()) onEditMessage(activeChat.id, msg.id, editDraft.trim());
                                    setEditingMsgId(null);
                                  }
                                }}
                                className="ms-textarea w-full text-sm resize-none"
                                autoFocus
                              />
                              <div className="flex items-center gap-2">
                                <button
                                  type="button"
                                  data-testid="chat-edit-save"
                                  onClick={() => {
                                    if (editDraft.trim()) {
                                      onEditMessage(activeChat.id, msg.id, editDraft.trim());
                                    }
                                    setEditingMsgId(null);
                                  }}
                                  className="ms-btn-primary text-[11px] py-1 px-2.5"
                                >
                                  {tr(lang, 'save')}
                                </button>
                                <button
                                  type="button"
                                  data-testid="chat-edit-cancel"
                                  onClick={() => setEditingMsgId(null)}
                                  className="ms-btn-ghost text-[11px] py-1 px-2"
                                >
                                  {tr(lang, 'cancel')}
                                </button>
                                <span className="hidden sm:inline text-[10px] text-[var(--text-muted)]">
                                  {tr(lang, 'chat_edit_hint')}
                                </span>
                              </div>
                            </div>
                          ) : (
                            msg.text && (
                              <p className="text-sm leading-relaxed whitespace-pre-wrap break-words" data-testid="chat-msg-text">
                                {msg.text}
                              </p>
                            )
                          )}

                          {/* Emoji Reactions Row */}
                          {msg.reactions.length > 0 && (
                            <div className="mt-2 flex flex-wrap items-center gap-1.5">
                              {msg.reactions.map((r) => (
                                <button
                                  key={r.label}
                                  type="button"
                                  data-testid="chat-reaction"
                                  data-mine={r.reacted ? 'true' : 'false'}
                                  onClick={() =>
                                    onToggleReaction(activeChat.id, msg.id, r.label)
                                  }
                                  className={`px-2 py-0.5 rounded-md text-xs inline-flex items-center gap-1 cursor-pointer transition-colors border ${
                                    r.reacted
                                      ? 'bg-[var(--bg-active)] border-[var(--accent)]/50 text-[var(--text-primary)] font-semibold'
                                      : 'bg-[var(--bg-subtle)] border-transparent text-[var(--text-secondary)] hover:border-[var(--border-strong)]'
                                  }`}
                                >
                                  <span>{r.label}</span>
                                  <span className="text-[11px] tabular-nums">{r.count}</span>
                                </button>
                              ))}
                            </div>
                          )}

                          {/* Подвал сообщения: отметки, время, статус и одна кнопка «⋯» (реакции внутри меню) */}
                          <div className="mt-1 flex items-center justify-end gap-2 text-[11px] text-[var(--text-muted)]">
                            <div className="flex items-center gap-1.5 tabular-nums">
                              {activeChat.pinnedMessageId === msg.id && (
                                <Icon name="pin" size={11} className="text-[var(--accent)]" />
                              )}
                              {msg.starred && (
                                <span data-testid="chat-msg-starred" className="inline-flex text-[var(--accent)]">
                                  <Icon name="star" size={11} />
                                </span>
                              )}
                              {settings.showTechDetails && msg.transportUsed && (
                                <span className="hidden sm:inline">{msg.transportUsed} ·</span>
                              )}
                              {msg.edited && (
                                <span data-testid="chat-msg-edited" className="text-[10px]">
                                  {tr(lang, 'chat_edited')}
                                </span>
                              )}
                              <span>{msg.time}</span>
                              {msg.isMe && renderStatusReceipt(msg.status, msg.id)}
                            </div>
                                                      <button
                                type="button"
                                data-testid="chat-msg-menu-btn"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setMenuMsgId(msg.id);
                                }}
                                className="hover:text-[var(--text-primary)] cursor-pointer inline-flex items-center justify-center rounded-md p-0.5 min-h-8 min-w-8 sm:min-h-0 sm:min-w-0 opacity-75 hover:opacity-100"
                                title={tr(lang, 'chat_msg_menu')}
                                aria-label={tr(lang, 'chat_msg_menu')}
                              >
                                <Icon name="more" size={14} />
                              </button>
                          </div>
                        </div>
                      </div>
                    </React.Fragment>
                  );
                })}
              </div>

              {/* Sticky Bottom Composer (Compact 1-Row Mobile Bar + Spacious Desktop Composer) */}
              <div className="p-2.5 lg:p-4 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] space-y-2 shrink-0">
                {replyTo && (
                  <div className="flex items-center justify-between gap-2 px-3 py-1.5 rounded-lg bg-[var(--bg-subtle)] text-xs">
                    <span className="truncate text-[var(--text-secondary)]">
                      <strong className="text-[var(--text-primary)]">
                        {tr(lang, 'replyingTo')} {replyTo.senderMine ? tr(lang, 'chat_me_name') : replyTo.senderName}:
                      </strong>{' '}
                      {replyTo.preview}
                    </span>
                    <button
                      type="button"
                      onClick={() => setReplyTo(null)}
                      className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                    >
                      <Icon name="x" size={14} />
                    </button>
                  </div>
                )}

                {showComposerEmoji && (
                  <div className="flex flex-wrap items-center gap-1 px-2 py-1.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
                    {COMPOSER_EMOJIS.map((emoji) => (
                      <button
                        key={emoji}
                        type="button"
                        onClick={() =>
                          setDrafts((prev) => ({
                            ...prev,
                            [activeChat.id]: `${prev[activeChat.id] ?? ''}${emoji}`,
                          }))
                        }
                        className="w-8 h-8 rounded-md hover:bg-[var(--bg-hover)] text-base flex items-center justify-center cursor-pointer"
                      >
                        {emoji}
                      </button>
                    ))}
                  </div>
                )}

                {!isLocalChatId(activeChat.id) && (
                  <ChatAttachComposer
                    key={activeChat.id}
                    chatId={activeChat.id}
                    lang={lang}
                    onNotify={onNotify}
                    onSend={(attachment) => sendNow(currentDraft.trim(), attachment)}
                  />
                )}

                {/* Mobile Single-Row Sticky Input Bar (< sm) */}
                <div className="flex sm:hidden items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => setShowComposerEmoji((v) => !v)}
                    className={`p-2 rounded-lg shrink-0 cursor-pointer text-sm leading-none transition-colors ${
                      showComposerEmoji
                        ? 'bg-[var(--accent-soft)]'
                        : 'bg-[var(--bg-elevated)]'
                    }`}
                    aria-label={lang === 'ru' ? 'Эмодзи' : 'Emoji'}
                  >
                    😊
                  </button>
                  <input
                    type="text"
                    value={currentDraft}
                    onChange={(e) =>
                      setDrafts((prev) => ({ ...prev, [activeChat.id]: e.target.value }))
                    }
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' && !e.shiftKey) {
                        e.preventDefault();
                        handleSend();
                      }
                    }}
                    placeholder={lang === 'ru' ? (simpleView ? 'Текст...' : 'Сообщение...') : 'Message...'}
                    maxLength={MAX_LEN}
                    data-testid="chat-input-mobile"
                    className="ms-input py-2 px-3 text-sm flex-1 min-w-0"
                  />
                  <button
                    type="button"
                    onClick={handleSend}
                    disabled={!currentDraft.trim()}
                    className="ms-btn-primary p-2.5 shrink-0 disabled:opacity-50"
                    aria-label={tr(lang, 'send')}
                  >
                    <Icon name="send" size={16} />
                  </button>
                </div>

                {/* Desktop / Tablet Composer (sm+) */}
                <div className="hidden sm:flex gap-2.5">
                  <div className="flex-1 flex flex-col gap-1.5">
                    <textarea
                      rows={2}
                      value={currentDraft}
                      onChange={(e) =>
                        setDrafts((prev) => ({ ...prev, [activeChat.id]: e.target.value }))
                      }
                      onKeyDown={(e) => {
                        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                          e.preventDefault();
                          handleSend();
                        }
                      }}
                      placeholder={tr(lang, 'messagePlaceholder')}
                      maxLength={MAX_LEN}
                      className="ms-textarea w-full resize-none"
                    />
                    <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                      <div className="flex items-center gap-3">
                        <button
                          type="button"
                          onClick={() => setShowComposerEmoji((v) => !v)}
                          className="hover:text-[var(--text-primary)] cursor-pointer inline-flex items-center gap-1"
                        >
                          <span>😊</span>
                          <span>{lang === 'ru' ? 'Эмодзи' : 'Emoji'}</span>
                        </button>
                      </div>
                    </div>
                  </div>
                  <div className="flex flex-col justify-end gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={handleSend}
                      className="ms-btn-primary text-xs py-2 px-4"
                    >
                      <Icon name="send" size={15} />
                      <span>{tr(lang, 'send')}</span>
                    </button>
                  </div>
                </div>

                {!simpleView && !isLocalChatId(activeChat.id) && (
                  <ul
                    data-testid="chat-status-legend"
                    aria-label={tr(lang, 'chat_status_legend')}
                    className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-[var(--text-muted)]"
                  >
                    <li className="inline-flex items-center gap-1">
                      <Icon name="clock" size={12} />
                      <span>{tr(lang, 'chat_status_queued')}</span>
                    </li>
                    <li className="inline-flex items-center gap-1" data-testid="chat-legend-local">
                      <Icon name="device" size={12} />
                      <span>{tr(lang, 'chat_status_local')}</span>
                    </li>
                    <li className="inline-flex items-center gap-1">
                      <Icon name="check-double" size={12} />
                      <span>{tr(lang, 'chat_status_delivered_hint')}</span>
                    </li>
                    <li className="inline-flex items-center gap-1 text-[var(--accent)]">
                      <Icon name="eye" size={12} />
                      <span>{tr(lang, 'chat_status_read')}</span>
                    </li>
                  </ul>
                )}
              </div>
            </>
          ) : null}
        </section>
      </div>
    </div>

      {menuMsg && (
        <ChatMessageMenu
          title={tr(lang, 'chat_msg_menu')}
          actions={buildMessageActions(menuMsg)}
          emojis={QUICK_EMOJIS}
          myEmoji={menuMsg.reactions.find((r) => r.reacted)?.label}
          onReact={(emoji) => {
            if (activeChat) onToggleReaction(activeChat.id, menuMsg.id, emoji);
            setMenuMsgId(null);
          }}
          onClose={() => setMenuMsgId(null)}
        />
      )}

      {chatMenuOpen && activeChat && (
        <ChatMessageMenu
          title={tr(lang, 'chat_chat_menu')}
          actions={buildChatMenuActions()}
          onClose={() => setChatMenuOpen(false)}
          testId="chat-chat-menu"
        />
      )}

      {deleteMsg && activeChat && (
        <ChatConfirmDialog
          title={tr(lang, 'chat_del_title')}
          choices={[
            {
              id: 'delete-me',
              label: tr(lang, 'chat_del_me'),
              hint: tr(lang, 'chat_del_me_hint'),
              onSelect: () => {
                setDeleteMsgId(null);
                onDeleteMessage(activeChat.id, deleteMsg.id, 'me');
              },
            },
            ...(deleteMsg.isMe
              ? [
                  {
                    id: 'delete-all',
                    label: tr(lang, 'chat_del_all'),
                    hint: tr(lang, 'chat_del_all_hint'),
                    danger: true,
                    onSelect: () => {
                      setDeleteMsgId(null);
                      onDeleteMessage(activeChat.id, deleteMsg.id, 'all');
                    },
                  },
                ]
              : []),
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={() => setDeleteMsgId(null)}
          testId="chat-delete-msg-dialog"
        />
      )}

      {forwardMsg && activeChat && (
        <ForwardDialog
          title={tr(lang, 'chat_fwd_title')}
          emptyText={tr(lang, 'chat_fwd_empty')}
          cancelLabel={tr(lang, 'cancel')}
          targets={forwardTargets.filter((c) => c.id !== activeChat.id)}
          onClose={() => setForwardMsgId(null)}
          onPick={(chatId) => {
            setForwardMsgId(null);
            onForwardMessage(forwardMsg, chatId);
          }}
        />
      )}

      {buildChatDialog()}
    </>
  );
};
