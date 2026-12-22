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
import { Icon } from './Icons';

interface ChatsSectionProps {
  settings: AppSettings;
  chats: ChatThread[];
  activeChatId?: string;
  effectivePresence: PresenceMode;
  networkCondition: NetworkCondition;
  hasMiniPlayer?: boolean;
  onSelectChatId?: (chatId: string) => void;
  onSendMessage: (
    chatId: string,
    text: string,
    replyTo?: { senderName: string; preview: string },
    asVoice?: boolean,
    attachment?: ChatMessage['attachment']
  ) => void;
  onCreateChat: (title: string) => void;
  onToggleReaction: (chatId: string, msgId: string, label: string) => void;
  onTogglePinMessage: (chatId: string, msgId: string) => void;
  onToggleMuteChat: (chatId: string) => void;
  onEditMessage: (chatId: string, msgId: string, newText: string) => void;
  onDeleteMessage: (chatId: string, msgId: string) => void;
  onMarkChatRead: (chatId: string) => void;
  onMarkAllRead: () => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  /** Состояние связи с другими устройствами семьи (по времени последней синхронизации). */
  peerLink?: 'ok' | 'stale' | 'no_peers';
  onRetryMessage?: (chatId: string, msgId: string) => void;
  onOpenPhotoLightbox: (src: string) => void;
  onNotify: (msg: string) => void;
}

// Реальных звонков и передачи вложений/голоса через чат пока нет (сервер: вложения требуют
// загрузки файла и скачивания по attachment_hash). Код оставлен под флагами.
const SHOW_CALL_BUTTONS = false;
const SHOW_ATTACHMENTS = false;
const SHOW_VOICE = false;

const QUICK_EMOJIS = ['👍', '❤️', '😂', '😮', '😢', '🔥', '👏', '🙏'];
const COMPOSER_EMOJIS = ['😊', '👍', '❤️', '😂', '🔥', '🎉', '🙏', '👌', '🤝', '📌'];

function getPeerStatusMeta(status: PeerPresenceStatus, lang: 'ru' | 'en') {
  const map: Record<PeerPresenceStatus, { labelRu: string; labelEn: string; color: string }> = {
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

function getChatInitials(title: string): string {
  const words = title.trim().split(/\s+/);
  if (words.length >= 2) {
    return `${words[0][0] ?? ''}${words[1][0] ?? ''}`.toUpperCase();
  }
  return title.slice(0, 2).toUpperCase();
}

export const ChatsSection: React.FC<ChatsSectionProps> = ({
  settings,
  chats,
  activeChatId,
  effectivePresence,
  networkCondition,
  hasMiniPlayer = false,
  onSelectChatId,
  onSendMessage,
  onCreateChat,
  onToggleReaction,
  onTogglePinMessage,
  onToggleMuteChat,
  onEditMessage,
  onDeleteMessage,
  onMarkChatRead,
  onMarkAllRead,
  onStartCall,
  peerLink = 'ok',
  onRetryMessage,
  onOpenPhotoLightbox,
  onNotify,
}) => {
  const { lang } = settings;
  const [selectedId, setSelectedId] = useState<string>(activeChatId || chats[0]?.id || '');
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [replyTo, setReplyTo] = useState<{ senderName: string; preview: string } | null>(null);
  const [newChatName, setNewChatName] = useState('');
  const [searchQuery, setSearchQuery] = useState('');
  const [inChatQuery, setInChatQuery] = useState('');
  const [showInChatSearch, setShowInChatSearch] = useState(false);
  const [playingVoiceId, setPlayingVoiceId] = useState<string | null>(null);
  const [showNewChatForm, setShowNewChatForm] = useState(false);
  const [mobileListOpen, setMobileListOpen] = useState(false);
  const [openPickerMsgId, setOpenPickerMsgId] = useState<string | null>(null);
  const [showComposerEmoji, setShowComposerEmoji] = useState(false);
  const [showAttachPicker, setShowAttachPicker] = useState(false);
  const [editingMsgId, setEditingMsgId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');

  const feedRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (activeChatId) {
      setSelectedId(activeChatId);
    }
  }, [activeChatId]);

  const activeChat = chats.find((c) => c.id === selectedId) ?? chats[0];
  const filteredChats = chats.filter((c) =>
    c.title.toLowerCase().includes(searchQuery.trim().toLowerCase())
  );

  const totalUnread = chats.reduce((acc, c) => acc + c.unread, 0);
  const totalMissedCalls = chats.reduce((acc, c) => acc + (c.missedCalls ?? 0), 0);

  const visibleMessages = activeChat
    ? inChatQuery.trim()
      ? activeChat.messages.filter((m) =>
          m.text.toLowerCase().includes(inChatQuery.trim().toLowerCase())
        )
      : activeChat.messages
    : [];

  // Auto-scroll message feed to latest message when switching chats or receiving/sending messages
  useEffect(() => {
    if (feedRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
    }
  }, [activeChat?.id, activeChat?.messages.length]);

  const pinnedMsg = activeChat?.pinnedMessageId
    ? activeChat.messages.find((m) => m.id === activeChat.pinnedMessageId)
    : undefined;

  const currentDraft = activeChat ? drafts[activeChat.id] ?? '' : '';

  const handleSelectChat = (id: string) => {
    setSelectedId(id);
    onSelectChatId?.(id);
    setReplyTo(null);
    setOpenPickerMsgId(null);
    setMobileListOpen(false);
    setShowInChatSearch(false);
    setInChatQuery('');
    onMarkChatRead(id);
  };

  const handleSend = () => {
    if (!activeChat || !currentDraft.trim()) return;
    onSendMessage(activeChat.id, currentDraft.trim(), replyTo ?? undefined);
    setDrafts((prev) => ({ ...prev, [activeChat.id]: '' }));
    setReplyTo(null);
    setShowComposerEmoji(false);
  };

  const handleSendVoice = () => {
    if (!activeChat) return;
    onSendMessage(
      activeChat.id,
      lang === 'ru' ? 'Голосовая заметка (Opus)' : 'Voice note (Opus)',
      replyTo ?? undefined,
      true
    );
    setReplyTo(null);
  };

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    if (!newChatName.trim()) return;
    onCreateChat(newChatName.trim());
    setNewChatName('');
    setShowNewChatForm(false);
    setMobileListOpen(false);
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

  const renderStatusReceipt = (status: ChatMessage['status'], msgId?: string) => {
    if (status === 'failed') {
      return (
        <span
          className="inline-flex items-center gap-1.5 text-[11px] text-[var(--status-danger)] font-medium"
          data-testid="chat-msg-status"
          data-status="failed"
        >
          <span>{tr(lang, 'chat_failed')}</span>
          {onRetryMessage && activeChat && msgId && (
            <button
              type="button"
              data-testid="chat-retry"
              onClick={() => onRetryMessage(activeChat.id, msgId)}
              className="ms-btn-secondary text-[11px] py-0.5 px-2"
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
          title={lang === 'ru' ? 'Ожидает доставки на другие устройства' : 'Waiting to be delivered to other devices'}
        >
          <span>{lang === 'ru' ? 'В очереди' : 'Queued'}</span>
        </span>
      );
    }
    if (status === 'sent') {
      return (
        <span
          className="inline-flex items-center gap-0.5 text-[11px] text-[var(--text-muted)]"
          title={lang === 'ru' ? 'Отправлено с вашего узла' : 'Sent from your node'}
        >
          <Icon name="check" size={13} />
          <span className="hidden sm:inline">{lang === 'ru' ? 'Отправлено' : 'Sent'}</span>
        </span>
      );
    }
    if (status === 'delivered') {
      return (
        <span
          className="inline-flex items-center gap-0.5 text-[11px] text-[var(--text-secondary)]"
          data-testid="chat-msg-status"
          data-status="delivered"
          title={lang === 'ru' ? 'Получено на устройстве собеседника' : 'Delivered to peer device'}
        >
          <Icon name="check-double" size={13} />
          <span className="hidden sm:inline">{lang === 'ru' ? 'Получено' : 'Delivered'}</span>
        </span>
      );
    }
    return (
      <span
        className="inline-flex items-center gap-0.5 text-[11px] text-[var(--accent)] font-medium"
        data-testid="chat-msg-status"
        data-status="read"
        title={lang === 'ru' ? 'Собеседник прочёл сообщение' : 'Read by recipient'}
      >
        <Icon name="check-double" size={13} />
        <span className="hidden sm:inline">{lang === 'ru' ? 'Прочёл' : 'Read'}</span>
      </span>
    );
  };

  const renderChatListRows = () => (
    <div className="divide-y divide-[var(--border-hairline)] overflow-y-auto flex-1">
      {filteredChats.map((chat) => {
        const lastMsg = chat.messages[chat.messages.length - 1];
        const isSelected = activeChat?.id === chat.id;
        const statusMeta = getPeerStatusMeta(chat.peerStatus, lang);
        return (
          <button
            key={chat.id}
            type="button"
            onClick={() => handleSelectChat(chat.id)}
            className={`w-full text-left p-3.5 transition-colors cursor-pointer flex items-start justify-between gap-3 ${
              isSelected
                ? 'bg-[var(--bg-active)]'
                : 'hover:bg-[var(--bg-hover)]'
            }`}
          >
            <div className="min-w-0 space-y-1">
              <div className="flex items-center gap-1.5">
                <span
                  className="w-2 h-2 rounded-full shrink-0"
                  style={{ backgroundColor: statusMeta.color }}
                  title={statusMeta.label}
                />
                {chat.pinned && (
                  <Icon name="pin" size={12} className="text-[var(--text-muted)] shrink-0" />
                )}
                <span className="font-semibold text-sm text-[var(--text-primary)] truncate">
                  {chat.title}
                </span>
              </div>
              <div className="text-xs text-[var(--text-secondary)] truncate">
                {lastMsg
                  ? `${lastMsg.isMe ? (lang === 'ru' ? 'Вы: ' : 'You: ') : lastMsg.isSystem ? '' : `${lastMsg.senderName}: `}${lastMsg.text}`
                  : lang === 'ru'
                    ? 'Нет сообщений'
                    : 'No messages'}
              </div>
              <div className="text-[11px] text-[var(--text-muted)] truncate flex items-center gap-1.5">
                <span style={{ color: statusMeta.color }}>{statusMeta.label}</span>
                <span>·</span>
                <span className="truncate">{chat.deviceLabel}</span>
              </div>
            </div>

            <div className="flex flex-col items-end gap-1.5 shrink-0">
              <span className="text-[11px] text-[var(--text-muted)] tabular-nums">
                {chat.lastTime}
              </span>
              <div className="flex items-center gap-1">
                {(chat.missedCalls ?? 0) > 0 && (
                  <span
                    className="h-5 px-1.5 rounded-md bg-[var(--status-danger-soft)] text-[var(--status-danger)] text-[10px] font-semibold inline-flex items-center gap-1 tabular-nums"
                    title={lang === 'ru' ? 'Пропущенные звонки' : 'Missed calls'}
                  >
                    <Icon name="phone-off" size={11} />
                    {chat.missedCalls}
                  </span>
                )}
                {chat.unread > 0 && (
                  <span className="min-w-[20px] h-5 px-1.5 rounded-md bg-[var(--accent)] text-[var(--accent-ink)] text-[11px] font-semibold flex items-center justify-center tabular-nums">
                    {chat.unread}
                  </span>
                )}
              </div>
            </div>
          </button>
        );
      })}
    </div>
  );

  return (
    <div
      className={`${
        hasMiniPlayer ? 'h-[calc(100dvh-11.25rem)]' : 'h-[calc(100dvh-7rem)]'
      } lg:h-auto flex flex-col lg:space-y-4`}
      onClick={() => {
        if (openPickerMsgId) setOpenPickerMsgId(null);
      }}
    >
      {/* Desktop Section Header (hidden on mobile to maximize live chat screen space) */}
      <div className="hidden lg:flex sm:items-center justify-between gap-3">
        <div>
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
          className="ms-btn-secondary text-sm self-start"
        >
          <Icon name="plus" size={16} />
          <span>{lang === 'ru' ? 'Новый чат' : 'New Chat'}</span>
        </button>
      </div>

      {/* Silent DND Accumulation Notice (compact on mobile, card on desktop) */}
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

      {/* New Chat Form (works on both desktop and mobile) */}
      {showNewChatForm && (
        <form
          onSubmit={handleCreate}
          className="p-3 lg:ms-card lg:p-4 flex items-center gap-2 border-b lg:border border-[var(--border-hairline)] bg-[var(--bg-surface)] shrink-0"
        >
          <input
            type="text"
            className="ms-input py-1.5 text-sm"
            value={newChatName}
            onChange={(e) => setNewChatName(e.target.value)}
            placeholder={tr(lang, 'newChatPlaceholder')}
            autoFocus
          />
          <button type="submit" className="ms-btn-primary text-xs py-2 px-3">
            <Icon name="plus" size={14} />
            <span>{tr(lang, 'createChat')}</span>
          </button>
          <button
            type="button"
            onClick={() => setShowNewChatForm(false)}
            className="ms-btn-ghost p-2"
            aria-label={tr(lang, 'close')}
          >
            <Icon name="x" size={15} />
          </button>
        </form>
      )}

      {/* MOBILE INSTANT 1-TAP CHAT SWITCHER BAR (< lg only) */}
      <div className="lg:hidden shrink-0 bg-[var(--bg-surface)] border-b border-[var(--border-hairline)] px-2.5 py-2 flex items-center gap-2">
        {/* Horizontal 1-tap switcher chips — switch any chat immediately without scrolling */}
        <div className="flex-1 flex items-center gap-1.5 overflow-x-auto no-scrollbar">
          {chats.map((chat) => {
            const isSelected = activeChat?.id === chat.id;
            const statusMeta = getPeerStatusMeta(chat.peerStatus, lang);
            const shortTitle = chat.title.split(' (')[0];
            return (
              <button
                key={chat.id}
                type="button"
                onClick={() => handleSelectChat(chat.id)}
                className={`shrink-0 flex items-center gap-2 pl-1.5 pr-2.5 py-1.5 rounded-xl border text-xs transition-colors cursor-pointer ${
                  isSelected
                    ? 'bg-[var(--bg-active)] border-[var(--accent)]/60 text-[var(--text-primary)] font-semibold'
                    : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] text-[var(--text-secondary)]'
                }`}
              >
                <span className="relative w-6 h-6 rounded-lg bg-[var(--bg-subtle)] text-[10px] font-bold text-[var(--text-primary)] flex items-center justify-center shrink-0">
                  {getChatInitials(shortTitle)}
                  <span
                    className="absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full border-2 border-[var(--bg-surface)]"
                    style={{ backgroundColor: statusMeta.color }}
                  />
                </span>
                <span className="max-w-[92px] truncate">{shortTitle}</span>
                {chat.unread > 0 && (
                  <span className="min-w-[16px] h-4 px-1 rounded bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold flex items-center justify-center tabular-nums">
                    {chat.unread}
                  </span>
                )}
              </button>
            );
          })}
        </div>

        {/* Full Chat List / Search Toggle + New Chat */}
        <div className="flex items-center gap-1 shrink-0 pl-1 border-l border-[var(--border-hairline)]">
          <button
            type="button"
            onClick={() => setMobileListOpen((v) => !v)}
            className={`p-2 rounded-lg transition-colors cursor-pointer ${
              mobileListOpen
                ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                : 'bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
            }`}
            title={lang === 'ru' ? 'Все чаты и поиск' : 'All chats & search'}
            aria-label={lang === 'ru' ? 'Все чаты и поиск' : 'All chats & search'}
          >
            <Icon name={mobileListOpen ? 'x' : 'search'} size={15} />
          </button>
          <button
            type="button"
            onClick={() => {
              setShowNewChatForm((v) => !v);
              setMobileListOpen(false);
            }}
            className="p-2 rounded-lg bg-[var(--bg-elevated)] text-[var(--text-secondary)] cursor-pointer"
            title={lang === 'ru' ? 'Новый чат' : 'New chat'}
            aria-label={lang === 'ru' ? 'Новый чат' : 'New chat'}
          >
            <Icon name="plus" size={15} />
          </button>
        </div>
      </div>

      {/* Main Messenger Container: Full-Height Single-Pane on Mobile, 2-Column Card on Desktop */}
      <div className="relative flex-1 min-h-0 flex flex-col lg:grid lg:grid-cols-12 lg:ms-card lg:overflow-hidden lg:min-h-[620px] lg:max-h-[760px]">
        {/* Mobile Slide-Down Full Chat Directory Overlay (when user taps Search/All Chats) */}
        {mobileListOpen && (
          <div className="lg:hidden absolute inset-0 z-20 bg-[var(--bg-surface)] flex flex-col">
            <div className="p-3 border-b border-[var(--border-hairline)] flex items-center gap-2">
              <div className="relative flex-1">
                <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
                  <Icon name="search" size={15} />
                </span>
                <input
                  type="search"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder={lang === 'ru' ? 'Поиск чатов...' : 'Filter chats...'}
                  className="ms-input pl-9 py-2 text-sm"
                  autoFocus
                />
              </div>
              <button
                type="button"
                onClick={() => setMobileListOpen(false)}
                className="ms-btn-secondary text-xs py-2 px-3"
              >
                {tr(lang, 'close')}
              </button>
            </div>
            {renderChatListRows()}
          </div>
        )}

        {/* Desktop Left Sidebar: Chat List (hidden on mobile because mobile has the instant top strip + overlay) */}
        <aside className="hidden lg:flex lg:col-span-4 lg:border-r border-[var(--border-hairline)] flex-col min-h-0">
          <div className="p-3 border-b border-[var(--border-hairline)]">
            <div className="relative">
              <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
                <Icon name="search" size={15} />
              </span>
              <input
                type="search"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={lang === 'ru' ? 'Поиск чатов...' : 'Filter chats...'}
                className="ms-input pl-9 py-2 text-sm"
              />
            </div>
          </div>

          {renderChatListRows()}
        </aside>

        {/* Active Conversation Pane (Always immediately visible on both Mobile & Desktop!) */}
        <section className="flex-1 min-h-0 lg:col-span-8 flex flex-col bg-[var(--bg-elevated)]/40">
          {activeChat ? (
            <>
              {/* Compact Adaptive Chat Header */}
              <div className="px-3 py-2.5 lg:px-5 lg:py-3.5 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-semibold text-sm text-[var(--text-primary)] truncate">
                      {activeChat.title}
                    </span>
                    <span
                      className="inline-flex items-center gap-1 text-[11px] font-medium shrink-0"
                      style={{
                        color: getPeerStatusMeta(activeChat.peerStatus, lang).color,
                      }}
                    >
                      <span
                        className="w-1.5 h-1.5 rounded-full"
                        style={{
                          backgroundColor: getPeerStatusMeta(activeChat.peerStatus, lang).color,
                        }}
                      />
                      <span className="hidden sm:inline">
                        {getPeerStatusMeta(activeChat.peerStatus, lang).label}
                      </span>
                    </span>
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)] truncate">
                    <span className="sm:hidden">
                      {getPeerStatusMeta(activeChat.peerStatus, lang).label} ·{' '}
                    </span>
                    {activeChat.members.join(' · ')}
                  </div>
                </div>

                <div className="flex items-center gap-1 sm:gap-2 shrink-0">
                  <button
                    type="button"
                    onClick={() => onToggleMuteChat(activeChat.id)}
                    className={`ms-btn-ghost p-2 text-xs ${
                      activeChat.muted ? 'text-[var(--status-warn)]' : ''
                    }`}
                    title={
                      activeChat.muted
                        ? lang === 'ru'
                          ? 'Включить звук этого чата'
                          : 'Unmute this chat'
                        : lang === 'ru'
                          ? 'Заглушить только этот чат'
                          : 'Mute only this chat'
                    }
                  >
                    <Icon name="bell" size={15} />
                    {activeChat.muted && (
                      <span className="hidden sm:inline ml-1 text-[10px]">
                        {lang === 'ru' ? 'выкл' : 'muted'}
                      </span>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setShowInChatSearch((v) => !v);
                      setInChatQuery('');
                    }}
                    className={`ms-btn-ghost p-2 ${showInChatSearch ? 'text-[var(--accent)]' : ''}`}
                    title={lang === 'ru' ? 'Поиск в чате' : 'Search in chat'}
                    aria-label="Search in chat"
                  >
                    <Icon name="search" size={15} />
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

              {/* Pinned Message Bar */}
              {pinnedMsg && (
                <div className="px-3 lg:px-5 py-1.5 bg-[var(--bg-subtle)]/70 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 text-xs shrink-0">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <Icon name="pin" size={12} className="text-[var(--accent)] shrink-0" />
                    <span className="font-semibold text-[var(--text-primary)] shrink-0">
                      {pinnedMsg.senderName}:
                    </span>
                    <span className="text-[var(--text-secondary)] truncate">
                      {pinnedMsg.text}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => onTogglePinMessage(activeChat.id, pinnedMsg.id)}
                    className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer shrink-0"
                    title={lang === 'ru' ? 'Открепить' : 'Unpin'}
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
                  const isVoicePlaying = playingVoiceId === msg.id;
                  const isPinned = activeChat.pinnedMessageId === msg.id;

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

                  return (
                    <React.Fragment key={msg.id}>
                      {showDate && (
                        <div className="flex items-center gap-3 my-1.5">
                          <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                          <span className="text-[11px] font-medium text-[var(--text-muted)]">
                            {msg.dateGroup}
                          </span>
                          <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                        </div>
                      )}

                      <div
                        className={`flex flex-col ${
                          msg.isMe ? 'items-end' : 'items-start'
                        }`}
                      >
                        <div
                          className={`relative max-w-[90%] sm:max-w-[78%] rounded-2xl px-3.5 py-2.5 lg:px-4 lg:py-3 border ${
                            msg.isMe
                              ? 'bg-[var(--accent-soft)] border-[var(--accent)]/30 text-[var(--text-primary)]'
                              : 'bg-[var(--bg-surface)] border-[var(--border-hairline)] text-[var(--text-primary)]'
                          }`}
                        >
                          {!msg.isMe && (
                            <div className="text-xs font-semibold text-[var(--accent)] mb-1">
                              {msg.senderName}
                            </div>
                          )}

                          {msg.replyTo && (
                            <div className="mb-2 px-2.5 py-1.5 rounded-lg bg-[var(--bg-subtle)] text-xs text-[var(--text-secondary)] border-l-2 border-[var(--accent)]">
                              <span className="font-semibold text-[var(--text-primary)]">
                                {msg.replyTo.senderName}:{' '}
                              </span>
                              <span className="truncate">{msg.replyTo.preview}</span>
                            </div>
                          )}

                          {/* Attachment */}
                          {msg.attachment &&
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

                          {msg.attachment && msg.attachment.type === 'file' && (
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

                          {msg.attachment && msg.attachment.type === 'voice' && (
                            <div className="mb-2 p-2.5 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-3">
                              <button
                                type="button"
                                onClick={() =>
                                  setPlayingVoiceId(isVoicePlaying ? null : msg.id)
                                }
                                className="w-8 h-8 rounded-lg bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center cursor-pointer shrink-0"
                                aria-label={isVoicePlaying ? 'Pause' : 'Play'}
                              >
                                <Icon name={isVoicePlaying ? 'pause' : 'play'} size={14} />
                              </button>
                              <div className="flex-1 flex items-center gap-1 h-6">
                                {[35, 65, 90, 50, 80, 45, 95, 70, 40, 85, 60, 30, 75, 55, 45].map(
                                  (h, i) => (
                                    <span
                                      key={i}
                                      className="flex-1 rounded-full transition-colors"
                                      style={{
                                        height: `${h}%`,
                                        backgroundColor:
                                          isVoicePlaying && i < 8
                                            ? 'var(--accent)'
                                            : 'var(--border-strong)',
                                      }}
                                    />
                                  )
                                )}
                              </div>
                              <span className="text-xs font-mono tabular-nums text-[var(--text-secondary)]">
                                {msg.attachment.duration}
                              </span>
                            </div>
                          )}

                          {editingMsgId === msg.id ? (
                            <div className="space-y-2">
                              <textarea
                                rows={2}
                                value={editDraft}
                                onChange={(e) => setEditDraft(e.target.value)}
                                className="ms-textarea w-full text-sm resize-none"
                                autoFocus
                              />
                              <div className="flex items-center gap-2">
                                <button
                                  type="button"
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
                                  onClick={() => setEditingMsgId(null)}
                                  className="ms-btn-ghost text-[11px] py-1 px-2"
                                >
                                  {tr(lang, 'cancel')}
                                </button>
                              </div>
                            </div>
                          ) : (
                            <p className="text-sm leading-relaxed whitespace-pre-wrap">
                              {msg.text}
                              {msg.edited && (
                                <span className="ml-1.5 text-[10px] text-[var(--text-muted)]">
                                  ({lang === 'ru' ? 'изм.' : 'edited'})
                                </span>
                              )}
                            </p>
                          )}

                          {/* Emoji Reactions Row */}
                          {msg.reactions.length > 0 && (
                            <div className="mt-2 flex flex-wrap items-center gap-1.5">
                              {msg.reactions.map((r) => (
                                <button
                                  key={r.label}
                                  type="button"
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

                          {/* Message Footer: Compact Actions + Timestamp + Delivery/Read Status */}
                          <div className="mt-1.5 pt-1.5 border-t border-[var(--border-hairline)]/60 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
                            <div className="flex items-center gap-2 relative">
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenPickerMsgId(
                                    openPickerMsgId === msg.id ? null : msg.id
                                  );
                                }}
                                className="hover:text-[var(--text-primary)] cursor-pointer inline-flex items-center gap-0.5"
                                title={lang === 'ru' ? 'Добавить реакцию' : 'Add emoji reaction'}
                              >
                                <span>+😊</span>
                              </button>

                              {/* Floating Emoji Reaction Picker */}
                              {openPickerMsgId === msg.id && (
                                <div
                                  onClick={(e) => e.stopPropagation()}
                                  className={`absolute ${
                                    msg.isMe ? 'right-0' : 'left-0'
                                  } bottom-7 z-30 ms-card px-2 py-1.5 shadow-xl flex items-center gap-1 max-w-[calc(100vw-2.5rem)] overflow-x-auto no-scrollbar`}
                                >
                                  {QUICK_EMOJIS.map((emoji) => (
                                    <button
                                      key={emoji}
                                      type="button"
                                      onClick={() => {
                                        onToggleReaction(activeChat.id, msg.id, emoji);
                                        setOpenPickerMsgId(null);
                                      }}
                                      className="w-7 h-7 rounded-md hover:bg-[var(--bg-hover)] text-base flex items-center justify-center cursor-pointer transition-transform hover:scale-115"
                                    >
                                      {emoji}
                                    </button>
                                  ))}
                                </div>
                              )}

                              <button
                                type="button"
                                onClick={() =>
                                  setReplyTo({
                                    senderName: msg.senderName,
                                    preview: msg.text.slice(0, 65),
                                  })
                                }
                                className="inline-flex items-center gap-1 hover:text-[var(--text-primary)] cursor-pointer"
                                title={lang === 'ru' ? 'Ответить' : 'Reply'}
                              >
                                <Icon name="reply" size={12} />
                                <span className="hidden sm:inline">
                                  {lang === 'ru' ? 'Ответить' : 'Reply'}
                                </span>
                              </button>

                              <button
                                type="button"
                                onClick={() => onTogglePinMessage(activeChat.id, msg.id)}
                                className={`inline-flex items-center cursor-pointer ${
                                  isPinned
                                    ? 'text-[var(--accent)]'
                                    : 'hover:text-[var(--text-primary)]'
                                }`}
                                title={
                                  isPinned
                                    ? lang === 'ru'
                                      ? 'Открепить'
                                      : 'Unpin'
                                    : lang === 'ru'
                                      ? 'Закрепить в чате'
                                      : 'Pin in chat'
                                }
                              >
                                <Icon name="pin" size={11} />
                              </button>

                              <button
                                type="button"
                                onClick={() => {
                                  navigator.clipboard?.writeText(msg.text).catch(() => {});
                                  onNotify(
                                    lang === 'ru' ? 'Текст скопирован' : 'Message copied'
                                  );
                                }}
                                className="hover:text-[var(--text-primary)] cursor-pointer"
                                title={lang === 'ru' ? 'Копировать текст' : 'Copy text'}
                              >
                                <Icon name="copy" size={11} />
                              </button>

                              {msg.isMe && (
                                <>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setEditingMsgId(msg.id);
                                      setEditDraft(msg.text);
                                    }}
                                    className="hover:text-[var(--text-primary)] cursor-pointer"
                                    title={lang === 'ru' ? 'Редактировать' : 'Edit'}
                                  >
                                    <Icon name="note" size={11} />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => onDeleteMessage(activeChat.id, msg.id)}
                                    className="hover:text-[var(--status-danger)] cursor-pointer"
                                    title={lang === 'ru' ? 'Удалить сообщение' : 'Delete message'}
                                  >
                                    <Icon name="trash" size={11} />
                                  </button>
                                </>
                              )}
                            </div>

                            <div className="flex items-center gap-1.5 tabular-nums ml-auto">
                              {settings.showTechDetails && msg.transportUsed && (
                                <span className="hidden sm:inline">{msg.transportUsed} ·</span>
                              )}
                              <span>{msg.time}</span>
                              {msg.isMe && renderStatusReceipt(msg.status, msg.id)}
                            </div>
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
                        {tr(lang, 'replyingTo')} {replyTo.senderName}:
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

                {SHOW_ATTACHMENTS && showAttachPicker && (
                  <div className="p-2.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex flex-wrap items-center gap-2 text-xs">
                    <span className="text-[11px] text-[var(--text-muted)]">
                      {lang === 'ru'
                        ? 'Прикрепить с локального узла:'
                        : 'Attach from local node:'}
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        onSendMessage(
                          activeChat.id,
                          lang === 'ru'
                            ? 'Отправил фото с узла (оригинал без сжатия)'
                            : 'Shared full-resolution photo from node',
                          replyTo ?? undefined,
                          false,
                          {
                            type: 'photo',
                            title: 'Маяк на закате у побережья.jpg',
                            meta: '4.8 МБ · SHA-256 проверен',
                            imageSrc:
                              '/src/assets/images/photo_coastal_sunset_1797595160014.jpg',
                          }
                        );
                        setShowAttachPicker(false);
                        setReplyTo(null);
                      }}
                      className="ms-btn-secondary text-[11px] py-1 px-2.5"
                    >
                      <Icon name="photo" size={13} />
                      <span>{lang === 'ru' ? 'Фото (оригинал)' : 'Photo (Original)'}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        onSendMessage(
                          activeChat.id,
                          lang === 'ru'
                            ? 'Отправил документ напрямую с диска'
                            : 'Shared document directly from disk',
                          replyTo ?? undefined,
                          false,
                          {
                            type: 'file',
                            title: 'Чертёж_веранды_v3.dwg',
                            meta: '17.8 МБ · Чанки 256 КБ',
                          }
                        );
                        setShowAttachPicker(false);
                        setReplyTo(null);
                      }}
                      className="ms-btn-secondary text-[11px] py-1 px-2.5"
                    >
                      <Icon name="files" size={13} />
                      <span>{lang === 'ru' ? 'Файл / Документ' : 'File / Doc'}</span>
                    </button>
                  </div>
                )}

                {/* Mobile Single-Row Sticky Input Bar (< sm) */}
                <div className="flex sm:hidden items-center gap-1.5">
                  {SHOW_ATTACHMENTS && (
                  <button
                    type="button"
                    onClick={() => {
                      setShowAttachPicker((v) => !v);
                      setShowComposerEmoji(false);
                    }}
                    className={`p-2 rounded-lg shrink-0 cursor-pointer transition-colors ${
                      showAttachPicker
                        ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                        : 'bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                    }`}
                    aria-label={lang === 'ru' ? 'Прикрепить файл' : 'Attach file'}
                  >
                    <Icon name="paperclip" size={16} />
                  </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      setShowComposerEmoji((v) => !v);
                      setShowAttachPicker(false);
                    }}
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
                    placeholder={lang === 'ru' ? 'Сообщение...' : 'Message...'}
                    className="ms-input py-2 px-3 text-sm flex-1 min-w-0"
                  />
                  {currentDraft.trim() || !SHOW_VOICE ? (
                    <button
                      type="button"
                      onClick={handleSend}
                      disabled={!currentDraft.trim()}
                      className="ms-btn-primary p-2.5 shrink-0 disabled:opacity-50"
                      aria-label={tr(lang, 'send')}
                    >
                      <Icon name="send" size={16} />
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={handleSendVoice}
                      className="ms-btn-secondary p-2.5 shrink-0"
                      aria-label={tr(lang, 'voiceMsg')}
                    >
                      <Icon name="mic" size={16} />
                    </button>
                  )}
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
                      className="ms-textarea w-full resize-none"
                    />
                    <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                      <div className="flex items-center gap-3">
                        <button
                          type="button"
                          onClick={() => {
                            setShowComposerEmoji((v) => !v);
                            setShowAttachPicker(false);
                          }}
                          className="hover:text-[var(--text-primary)] cursor-pointer inline-flex items-center gap-1"
                        >
                          <span>😊</span>
                          <span>{lang === 'ru' ? 'Эмодзи' : 'Emoji'}</span>
                        </button>
                        {SHOW_ATTACHMENTS && (
                        <button
                          type="button"
                          onClick={() => {
                            setShowAttachPicker((v) => !v);
                            setShowComposerEmoji(false);
                          }}
                          className="hover:text-[var(--text-primary)] cursor-pointer inline-flex items-center gap-1"
                        >
                          <Icon name="paperclip" size={12} />
                          <span>{lang === 'ru' ? 'Прикрепить файл' : 'Attach file'}</span>
                        </button>
                        )}
                      </div>
                      <span>
                        {lang === 'ru'
                          ? '✓ Отправлено · ✓✓ Получено · акцентные ✓✓ Прочёл'
                          : '✓ Sent · ✓✓ Delivered · colored ✓✓ Read'}
                      </span>
                    </div>
                  </div>
                  <div className="flex flex-col justify-end gap-2 shrink-0">
                    {SHOW_VOICE && (
                    <button
                      type="button"
                      onClick={handleSendVoice}
                      className="ms-btn-secondary text-xs py-2 px-3"
                    >
                      <Icon name="mic" size={15} />
                      <span>{tr(lang, 'voiceMsg')}</span>
                    </button>
                    )}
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
              </div>
            </>
          ) : null}
        </section>
      </div>
    </div>
  );
};
