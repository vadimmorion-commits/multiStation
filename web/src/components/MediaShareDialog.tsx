import React, { useEffect, useState } from 'react';
import { LocalMediaItem, importLocalMedia, nodeApi, sendMessage } from '../api';
import { composeText, humanizeError, HumanError } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';

/** «Поделиться»: файлы копируются в раздел «Файлы» и открываются получателю, получателю уходит сообщение. */
type MediaBridge = { shareFiles?: (payload: string) => boolean | void };

const mediaBridge = () => (window as unknown as { __dppMedia?: MediaBridge }).__dppMedia;

/** Файл для системного окна «Поделиться» на ПК: скачивается с узла как есть (только выбранные файлы). */
async function fetchMediaFile(f: LocalMediaItem): Promise<File> {
  const url = f.download_url || f.stream_url;
  const res = await fetch(url, { credentials: 'same-origin' });
  if (!res.ok) throw new Error(`${res.status}`);
  const blob = await res.blob();
  const name = (f.title || 'file').replace(/[\\/:*?"<>|]/g, '_');
  return new File([blob], name, { type: blob.type || 'application/octet-stream' });
}

export function MediaShareDialog({ ru, child, files, onClose, onDone }: {
  ru: boolean;
  child: boolean;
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
  const [otherError, setOtherError] = useState('');
  // Android-оболочка умеет открыть системное окно «Поделиться»; в браузере — только через navigator.share.
  const nativeShare = typeof mediaBridge()?.shareFiles === 'function';
  const webShare = typeof navigator !== 'undefined' && typeof (navigator as Navigator & { share?: unknown }).share === 'function';

  // Esc и кнопка «Назад» телефона (она шлёт Escape в окно) закрывают.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !busy) onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [busy, onClose]);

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

  // «Другие приложения»: отправка выбранных файлов в другое приложение через системное окно «Поделиться».
  const otherShare = async () => {
    setOtherError('');
    try {
      if (nativeShare) {
        const payload = JSON.stringify(
          files.map((f) => ({ title: f.title, url: f.download_url || f.stream_url })),
        );
        const result = mediaBridge()?.shareFiles?.(payload);
        if (result === false) {
          throw new Error(ru ? 'оболочка не на странице узла' : 'the shell is not on the node page');
        }
        return;
      }
      const nav = navigator as Navigator & {
        canShare?: (data: { files?: File[] }) => boolean;
        share?: (data: { files?: File[]; title?: string; text?: string }) => Promise<void>;
      };
      if (typeof nav.share !== 'function') {
        setOtherError(
          ru
            ? 'Этот браузер не умеет отправлять файлы в другие приложения.'
            : 'This browser cannot share files with other apps.',
        );
        return;
      }
      const list: File[] = [];
      for (const f of files) list.push(await fetchMediaFile(f));
      if (nav.canShare && !nav.canShare({ files: list })) {
        setOtherError(
          ru
            ? 'Браузер не умеет передавать такие файлы в другие приложения.'
            : 'This browser cannot share these files with other apps.',
        );
        return;
      }
      await nav.share!({ files: list });
    } catch (e: any) {
      if (e && e.name === 'AbortError') return;
      setOtherError(
        ru
          ? `Не получилось открыть окно «Поделиться»: ${e?.message || e}`
          : `Could not open the share sheet: ${e?.message || e}`,
      );
    }
  };

  return (
    // Настоящее окно поверх всего: раньше блок стоял внутри страницы, и кнопки шапки лежали на нём.
    <div
      className="fixed inset-0 z-50 bg-black/65 flex items-end sm:items-center justify-center p-3 sm:p-4"
      onClick={() => !busy && onClose()}
    >
    <div
      className="ms-card w-full max-w-md max-h-[85dvh] overflow-y-auto p-4 space-y-3 text-xs shadow-2xl"
      role="dialog"
      aria-modal="true"
      data-testid="share-dialog"
      onClick={(e) => e.stopPropagation()}
    >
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
      {!child && (nativeShare || webShare) && (
        <div className="pt-2 border-t border-[var(--border-hairline)] space-y-1.5" data-testid="share-other-apps-block">
          <div className="font-medium text-[var(--text-primary)]">
            {ru ? 'Другие приложения' : 'Other apps'}
          </div>
          <div className="text-[var(--text-muted)]">
            {nativeShare
              ? ru
                ? 'Откроется системное окно «Поделиться»: выберите приложение. Передаются только выбранные файлы, доступ — на время отправки.'
                : 'The system share sheet opens: pick an app. Only the selected files are passed, with temporary read access.'
              : ru
                ? 'Откроется системное окно «Поделиться», если браузер это умеет.'
                : 'The system share sheet opens if the browser supports it.'}
          </div>
          {otherError && <SoftNotice testId="share-other-error">{otherError}</SoftNotice>}
          <button
            type="button"
            data-testid="share-other-apps"
            className="ms-btn-secondary text-xs"
            onClick={() => void otherShare()}
          >
            {ru ? 'Другие приложения' : 'Other apps'}
          </button>
        </div>
      )}
    </div>
    </div>
  );
}
