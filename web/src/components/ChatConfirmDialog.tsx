import React from 'react';
import { useModal } from '../lib/useModal';

export interface ChatDialogChoice {
  id: string;
  label: string;
  /** Пояснение под кнопкой: что именно произойдёт. */
  hint?: string;
  /** Опасное действие: красная кнопка. */
  danger?: boolean;
  onSelect: () => void;
}

interface ChatConfirmDialogProps {
  title: string;
  /** Общий текст под заголовком. */
  text?: string;
  choices: ChatDialogChoice[];
  cancelLabel: string;
  onCancel: () => void;
  testId?: string;
}

/** Диалог подтверждения в стиле приложения (вместо window.confirm): несколько вариантов с честными подписями. */
export const ChatConfirmDialog: React.FC<ChatConfirmDialogProps> = ({
  title,
  text,
  choices,
  cancelLabel,
  onCancel,
  testId = 'chat-confirm-dialog',
}) => {
  const modal = useModal(onCancel, title);

  return (
    <div
      {...modal}
      data-testid={testId}
      onClick={onCancel}
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-end sm:items-center justify-center p-3 sm:p-4 outline-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-sm p-4 sm:p-5 space-y-4 shadow-2xl"
      >
        <div className="space-y-1">
          <h3 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h3>
          {text && <p className="text-xs text-[var(--text-secondary)] whitespace-pre-line break-words">{text}</p>}
        </div>
        {/* Один выбор: две равные кнопки в ряд. Несколько: столбиком, «Отмена» того же размера. */}
        <div className={choices.length === 1 ? 'grid grid-cols-2 gap-3 items-start' : 'space-y-3'}>
          {choices.map((c) => (
            <div key={c.id} className="space-y-1">
              <button
                type="button"
                data-testid={`chat-confirm-${c.id}`}
                onClick={c.onSelect}
                className={
                  c.danger
                    ? 'w-full h-10 px-3.5 rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] border border-[var(--status-danger)]/40 text-[var(--status-danger)] text-xs font-semibold cursor-pointer hover:bg-[var(--status-danger)]/20'
                    : 'ms-btn-secondary w-full h-10 text-xs'
                }
              >
                {c.label}
              </button>
              {c.hint && <p className="text-[11px] text-[var(--text-muted)] leading-snug">{c.hint}</p>}
            </div>
          ))}
          <button
            type="button"
            data-autofocus
            data-testid="chat-confirm-cancel"
            onClick={onCancel}
            className="ms-btn-secondary w-full h-10 text-xs"
          >
            {cancelLabel}
          </button>
        </div>
      </div>
    </div>
  );
};
