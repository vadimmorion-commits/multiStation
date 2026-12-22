import React from 'react';
import { useModal } from '../lib/useModal';
import { Icon, IconName } from './Icons';

export interface ChatMenuAction {
  id: string;
  label: string;
  icon: IconName;
  danger?: boolean;
  /** Пункт включён (например «в избранном» подсвечивается). */
  active?: boolean;
  onSelect: () => void;
}

interface ChatMessageMenuProps {
  title: string;
  actions: ChatMenuAction[];
  /** Быстрые реакции над списком; не передавайте, если реакции недоступны. */
  emojis?: string[];
  myEmoji?: string;
  onReact?: (emoji: string) => void;
  onClose: () => void;
  testId?: string;
}

/**
 * Меню сообщения или чата: снизу на телефоне, по центру на широком экране.
 * Один и тот же компонент открывается и по кнопке «⋯», и по долгому нажатию.
 */
export const ChatMessageMenu: React.FC<ChatMessageMenuProps> = ({
  title,
  actions,
  emojis,
  myEmoji,
  onReact,
  onClose,
  testId = 'chat-msg-menu',
}) => {
  const modal = useModal(onClose, title);

  return (
    <div
      {...modal}
      data-testid={testId}
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/50 flex items-end sm:items-center justify-center p-3 sm:p-4 outline-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-xs p-1.5 shadow-2xl max-h-[85dvh] overflow-y-auto"
      >
        {emojis && onReact && (
          <div className="flex items-center justify-between gap-0.5 px-1 py-1.5 border-b border-[var(--border-hairline)]">
            {emojis.map((emoji) => (
              <button
                key={emoji}
                type="button"
                data-testid="chat-menu-emoji"
                onClick={() => onReact(emoji)}
                className={`w-9 h-9 rounded-lg text-lg flex items-center justify-center cursor-pointer transition-colors ${
                  myEmoji === emoji ? 'bg-[var(--bg-active)]' : 'hover:bg-[var(--bg-hover)]'
                }`}
              >
                {emoji}
              </button>
            ))}
          </div>
        )}
        <ul className="py-1">
          {actions.map((a) => (
            <li key={a.id}>
              <button
                type="button"
                data-testid={`chat-menu-${a.id}`}
                onClick={a.onSelect}
                className={`w-full flex items-center gap-3 px-3 py-2.5 rounded-lg text-sm text-left cursor-pointer hover:bg-[var(--bg-hover)] ${
                  a.danger
                    ? 'text-[var(--status-danger)]'
                    : a.active
                      ? 'text-[var(--accent)]'
                      : 'text-[var(--text-primary)]'
                }`}
              >
                <Icon name={a.icon} size={16} />
                <span className="min-w-0 truncate">{a.label}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
};
