import React, { useCallback, useEffect, useState } from 'react';
import { listStarred, StarredMessage } from '../api';
import { notifyError } from '../lib/notify';
import { tr } from '../i18n';
import { Lang } from '../types';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';

interface ChatStarredPanelProps {
  lang: Lang;
  /** Показать исходное сообщение в его чате. */
  onOpen: (chatId: string, messageId: string) => void;
  /** Убрать из избранного; true, если сервер подтвердил. */
  onUnstar: (item: StarredMessage) => Promise<boolean>;
  onClose: () => void;
}

function fmt(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleString(undefined, { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

/** Раздел «Избранные сообщения»: список с сервера, переход к источнику, «убрать из избранного». */
export const ChatStarredPanel: React.FC<ChatStarredPanelProps> = ({ lang, onOpen, onUnstar, onClose }) => {
  const [items, setItems] = useState<StarredMessage[] | null>(null);
  const [failed, setFailed] = useState(false);

  const load = useCallback(() => {
    setFailed(false);
    listStarred()
      .then(setItems)
      .catch((e) => {
        setFailed(true);
        notifyError(e, 'load');
      });
  }, []);
  useEffect(load, [load]);

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-[var(--bg-surface)]" data-testid="chat-starred-panel">
      <div className="px-3 py-2.5 lg:px-5 lg:py-3.5 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <Icon name="star" size={15} className="text-[var(--accent)]" />
          <span className="font-semibold text-sm text-[var(--text-primary)] truncate">{tr(lang, 'chat_starred_title')}</span>
        </div>
        <button
          type="button"
          data-testid="chat-starred-close"
          onClick={onClose}
          className="ms-btn-secondary text-xs py-1.5 px-3"
        >
          {tr(lang, 'chat_starred_back')}
        </button>
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto p-3 lg:p-5 space-y-2">
        {failed && (
          <SoftNotice kind="info" testId="chat-starred-failed">
            <span>{tr(lang, 'chat_starred_load_failed')}. </span>
            <button type="button" onClick={load} className="underline cursor-pointer">
              {tr(lang, 'chat_retry')}
            </button>
          </SoftNotice>
        )}
        {items && items.length === 0 && (
          <div
            data-testid="chat-starred-empty"
            className="py-10 flex flex-col items-center text-center gap-1.5 text-[var(--text-secondary)]"
          >
            <Icon name="star" size={26} className="text-[var(--text-muted)]" />
            <div className="text-sm font-semibold text-[var(--text-primary)]">{tr(lang, 'chat_starred_empty')}</div>
            <div className="text-xs max-w-xs">{tr(lang, 'chat_starred_empty_hint')}</div>
          </div>
        )}
        {(items || []).map((m) => (
          <div
            key={m.id}
            data-testid="chat-starred-item"
            className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-2.5 space-y-1.5"
          >
            <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
              <span className="truncate">
                <span className="font-semibold text-[var(--text-secondary)]">{m.senderName}</span>
                {m.chatTitle ? ` · ${m.chatTitle}` : ''}
              </span>
              <span className="tabular-nums shrink-0">{fmt(m.createdAt)}</span>
            </div>
            {m.hasAttachment && (
              <div
                data-testid="chat-starred-attachment"
                title={tr(lang, 'chat_attachment_hint')}
                className="p-2 rounded-lg bg-[var(--bg-subtle)] flex items-center gap-2 text-xs text-[var(--text-secondary)]"
              >
                <Icon name="paperclip" size={14} className="text-[var(--text-muted)]" />
                <span className="font-semibold">{tr(lang, 'chat_attachment')}</span>
              </div>
            )}
            {m.body && (
              <p className="text-sm text-[var(--text-primary)] whitespace-pre-wrap break-words line-clamp-4">{m.body}</p>
            )}
            <div className="flex items-center gap-2 pt-0.5">
              <button
                type="button"
                data-testid="chat-starred-open"
                onClick={() => onOpen(m.chatId, m.id)}
                className="ms-btn-secondary text-[11px] py-1 px-2.5"
              >
                {tr(lang, 'chat_starred_open')}
              </button>
              <button
                type="button"
                data-testid="chat-starred-remove"
                onClick={() => {
                  onUnstar(m).then((ok) => {
                    if (ok) setItems((prev) => (prev ? prev.filter((x) => x.id !== m.id) : prev));
                  });
                }}
                className="ms-btn-ghost text-[11px] py-1 px-2"
              >
                {tr(lang, 'chat_starred_remove')}
              </button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};
