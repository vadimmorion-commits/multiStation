import React, { useEffect, useState } from 'react';
import { LocalMediaItem, importLocalMedia, nodeApi, sendMessage } from '../api';
import { composeText, humanizeError, HumanError } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';

/** «Поделиться»: файлы копируются в раздел «Файлы» и открываются получателю, получателю уходит сообщение. */
export function MediaShareDialog({ ru, files, onClose, onDone }: {
  ru: boolean;
  files: LocalMediaItem[];
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [chats, setChats] = useState<{ conversation_id: string; title: string }[]>([]);
  const [contacts, setContacts] = useState<{ contact_id: string; name: string; status: string }[]>([]);
  const [target, setTarget] = useState<'family' | 'contact'>('family');
  const [chatId, setChatId] = useState('');
  const [contactId, setContactId] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    nodeApi('/api/chats')
      .then((r) => {
        const list = r.chats || [];
        setChats(list);
        if (list.length) setChatId(list[0].conversation_id);
      })
      .catch(() => {});
    nodeApi('/api/contacts')
      .then((r) => {
        const list = (r.contacts || []).filter((c: any) => ['friend', 'neighbor'].includes(c.status));
        setContacts(list);
        if (list.length) setContactId(list[0].contact_id);
      })
      .catch(() => {});
  }, []);

  const run = async () => {
    setBusy(true);
    setError('');
    let ok = 0;
    const failed: string[] = [];
    let reason: HumanError | null = null;
    for (const f of files) {
      try {
        const up = await importLocalMedia(f.id, target === 'family');
        if (target === 'contact') {
          await nodeApi(`/api/contacts/${encodeURIComponent(contactId)}/shares`, 'POST', { file_id: up.file_id });
        }
        ok += 1;
      } catch (e: any) {
        failed.push(`«${f.title}»`);
        reason = reason || humanizeError(e);
      }
    }
    if (ok > 0) {
      const more = files.length > 3 ? (ru ? ` и ещё ${files.length - 3}` : ` and ${files.length - 3} more`) : '';
      const names = files.slice(0, 3).map((f) => `«${f.title}»`).join(', ') + more;
      const text = ru
        ? `Поделился файлами (${ok}): ${names}. Они доступны в разделе «Файлы».`
        : `Shared ${ok} file(s): ${names}. They are available in Files.`;
      try {
        if (target === 'family' && chatId) await sendMessage(chatId, text);
        if (target === 'contact' && contactId) await nodeApi(`/api/contacts/${encodeURIComponent(contactId)}/messages`, 'POST', { body: text });
      } catch (e: any) {
        failed.push(ru ? 'уведомление получателю' : 'the notice to the recipient');
        reason = reason || humanizeError(e);
      }
    }
    setBusy(false);
    if (failed.length) {
      const list = failed.slice(0, 3).join(', ') + (failed.length > 3 ? (ru ? ` и ещё ${failed.length - 3}` : ` and ${failed.length - 3} more`) : '');
      const why = reason ? composeText(reason) : '';
      setError(ru ? `Не получилось отправить: ${list}. ${why}` : `Could not send: ${list}. ${why}`);
    }
    if (ok > 0 && failed.length === 0) {
      onDone(ru ? `Открыто файлов: ${ok}, получатель уведомлён` : `Shared ${ok} file(s), recipient notified`);
    }
  };

  return (
    <div className="p-3 rounded-lg border border-[var(--accent)] bg-[var(--bg-elevated)] space-y-2 text-xs" role="dialog" data-testid="share-dialog">
      <div className="font-medium text-[var(--text-primary)]">{ru ? `Поделиться файлами: ${files.length}` : `Share ${files.length} file(s)`}</div>
      <div className="flex flex-wrap gap-4">
        <label className="flex items-center gap-1">
          <input type="radio" name="share-target" checked={target === 'family'} onChange={() => setTarget('family')} />
          {ru ? 'Семье (все мои устройства)' : 'Family (all my devices)'}
        </label>
        <label className="flex items-center gap-1">
          <input type="radio" name="share-target" checked={target === 'contact'} onChange={() => setTarget('contact')} disabled={contacts.length === 0} />
          {ru ? 'Другу или соседу' : 'A friend or neighbor'}
        </label>
      </div>
      {target === 'family' ? (
        <label className="flex items-center gap-2">
          {ru ? 'Написать в чат:' : 'Notify in chat:'}
          <select value={chatId} onChange={(e) => setChatId(e.target.value)} className="ms-input text-xs" aria-label="share-chat">
            <option value="">{ru ? '— без сообщения —' : '— no message —'}</option>
            {chats.map((c) => (
              <option key={c.conversation_id} value={c.conversation_id}>{c.title}</option>
            ))}
          </select>
        </label>
      ) : (
        <label className="flex items-center gap-2">
          {ru ? 'Контакт:' : 'Contact:'}
          <select value={contactId} onChange={(e) => setContactId(e.target.value)} className="ms-input text-xs" aria-label="share-contact">
            {contacts.map((c) => (
              <option key={c.contact_id} value={c.contact_id}>{c.name}</option>
            ))}
          </select>
        </label>
      )}
      <div className="text-[var(--text-muted)]">
        {ru
          ? 'Файлы копируются в раздел «Файлы» и открываются получателю автоматически (до 256 МБ каждый); получатель увидит сообщение.'
          : 'Files are copied to Files and opened to the recipient automatically (up to 256 MB each); the recipient gets a message.'}
      </div>
      {error && <SoftNotice testId="share-error">{error}</SoftNotice>}
      <div className="flex gap-2">
        <button type="button" className="ms-btn-primary text-xs" onClick={run} disabled={busy || (target === 'contact' && !contactId)}>
          {busy ? (ru ? 'Отправка…' : 'Sending…') : ru ? 'Поделиться' : 'Share'}
        </button>
        <button type="button" className="ms-btn-secondary text-xs" onClick={onClose} disabled={busy}>
          {ru ? 'Отмена' : 'Cancel'}
        </button>
      </div>
    </div>
  );
}
