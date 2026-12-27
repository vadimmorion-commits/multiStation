import React, { useCallback, useEffect, useState } from 'react';
import * as api from '../api';
import { tr } from '../i18n';
import type { Lang } from '../types';
import { ChatConfirmDialog } from './ChatConfirmDialog';

interface Props {
  lang: Lang;
  /** Меняется вместе со списком чатов: после удаления корзина перечитывается сразу. */
  listKey: string;
  onNotify: (msg: string) => void;
}

/** «Удалённые чаты»: то, что это устройство удалило за последние 30 дней и может вернуть. */
export const TrashedChats: React.FC<Props> = ({ lang, listKey, onNotify }) => {
  const [items, setItems] = useState<api.TrashedChat[]>([]);
  const [open, setOpen] = useState(false);

  const load = useCallback(() => {
    api
      .fetchTrashedChats()
      .then(setItems)
      .catch(() => {});
  }, []);

  useEffect(() => {
    load();
    // Удаление уходит на узел чуть позже, чем чат пропадает из списка.
    const soon = window.setTimeout(load, 1000);
    const timer = window.setInterval(load, 15000);
    return () => {
      window.clearTimeout(soon);
      window.clearInterval(timer);
    };
  }, [load, listKey]);

  if (items.length === 0) return null;

  const date = (iso: string | null) => (iso ? new Date(iso).toLocaleDateString(lang === 'ru' ? 'ru-RU' : 'en-GB') : '');

  return (
    <>
      <button
        type="button"
        data-testid="chat-trash-open"
        onClick={() => setOpen(true)}
        className="w-full px-4 py-2 min-h-11 text-left text-[11px] font-semibold text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer"
      >
        {tr(lang, 'chat_trash')} ({items.length})
      </button>
      {open && (
        <ChatConfirmDialog
          title={tr(lang, 'chat_trash')}
          text={tr(lang, 'chat_trash_hint')}
          testId="chat-trash-dialog"
          cancelLabel={tr(lang, 'chat_trash_close')}
          onCancel={() => setOpen(false)}
          choices={items.map((c) => ({
            id: `restore-${c.conversation_id}`,
            label: `${tr(lang, 'chat_trash_restore')}: ${c.title}`,
            hint: tr(lang, 'chat_trash_until').replace('{date}', date(c.purge_at)),
            onSelect: () => {
              setOpen(false);
              api
                .restoreChat(c.conversation_id)
                .then(() => onNotify(tr(lang, 'chat_trash_restored')))
                .catch((e) => onNotify(String(e?.message || e)))
                .finally(load);
            },
          }))}
        />
      )}
    </>
  );
};
