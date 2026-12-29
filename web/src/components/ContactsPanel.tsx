import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError, notifyHuman } from '../lib/notify';
import { tr } from '../i18n';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { ContactRoute, ContactRoutePanel, OldDevicesNote, routeLabel } from './ContactRoutePanel';

interface Contact {
  contact_id: string;
  name: string;
  direction: 'incoming' | 'outgoing';
  status: string;
  intro: string;
  trial_until: number | null;
  can_message: boolean;
  route: ContactRoute;
}

const STATUS_RU: Record<string, string> = {
  guest: 'гость, ждёт решения',
  requested: 'запрос отправлен',
  trial: 'испытательный срок',
  trial_expired: 'срок истёк, нужно решение',
  friend: 'друг',
  neighbor: 'сосед',
  rejected: 'отклонён',
  blocked: 'заблокирован',
};

/** Файлы: хозяин открывает отдельные файлы друзьям и соседям, гость видит и скачивает открытое. */
const ContactFiles: React.FC<{ contact: Contact; ru: boolean; onNotify: (m: string) => void }> = ({ contact, ru, onNotify }) => {
  const enc = encodeURIComponent;
  const [shares, setShares] = useState<any[]>([]);
  const [mine, setMine] = useState<any[]>([]);
  const [pick, setPick] = useState('');
  const incoming = contact.direction === 'incoming';
  // Через Tor качаются только небольшие файлы (тот же предел, что в узле).
  const tooBig = (size: number) => contact.route?.mode === 'tor' && size > 10 * 1024 * 1024;
  const base = `/api/contacts/${enc(contact.contact_id)}`;

  const load = useCallback(() => {
    if (incoming) {
      nodeApi(`${base}/shares`).then((r) => setShares(r.shares || [])).catch(() => setShares([]));
      nodeApi('/api/files').then((r) => setMine(r.files || [])).catch(() => setMine([]));
    } else {
      nodeApi(`${base}/shared`).then((r) => setShares(r.shares || [])).catch(() => setShares([]));
    }
  }, [base, incoming]);
  useEffect(load, [load]);

  return (
    <div className="space-y-2" data-testid="contact-files">
      <div className="font-semibold text-[var(--text-primary)]">{incoming ? (ru ? 'Открытые файлы' : 'Shared files') : (ru ? 'Что открыто для вас' : 'Shared with you')}</div>
      {shares.length === 0 && <div className="text-[var(--text-secondary)]">{ru ? 'Пока ничего' : 'Nothing yet'}</div>}
      <ul className="space-y-1">
        {shares.map((f) => (
          <li key={f.file_id} className="flex items-center gap-2">
            <span className="text-[var(--text-primary)]">{f.name}</span>
            {incoming ? (
              <button type="button" className="ms-btn-primary text-xs" onClick={() => nodeApi(`${base}/shares/${enc(f.file_id)}`, 'DELETE').then(() => { onNotify(ru ? 'Файл закрыт' : 'Closed'); load(); }).catch((e) => notifyError(e, 'save'))}>
                {ru ? 'Закрыть' : 'Close'}
              </button>
            ) : tooBig(f.size) ? (
              <span className="text-[var(--text-muted)]">{ru ? 'слишком большой для Tor' : 'too large for Tor'}</span>
            ) : (
              <a className="ms-btn-primary text-xs" href={`${base}/shared/${enc(f.file_id)}/download`} download>{ru ? 'Скачать' : 'Download'}</a>
            )}
          </li>
        ))}
      </ul>
      {incoming && ['friend', 'neighbor'].includes(contact.status) && (
        <div className="flex gap-2">
          <select value={pick} onChange={(e) => setPick(e.target.value)} className="ms-input flex-1 text-xs" aria-label="file-to-share">
            <option value="">{ru ? 'Выберите файл' : 'Choose a file'}</option>
            {mine.map((f) => (<option key={f.file_id} value={f.file_id}>{f.name}</option>))}
          </select>
          <button type="button" className="ms-btn-primary text-xs" disabled={!pick} onClick={() => nodeApi(`${base}/shares`, 'POST', { file_id: pick }).then(() => { setPick(''); onNotify(ru ? 'Файл открыт' : 'Shared'); load(); }).catch((e) => notifyError(e, 'share'))}>
            {ru ? 'Открыть' : 'Share'}
          </button>
        </div>
      )}
    </div>
  );
};

/** Контакты других семей: гость → испытательный срок → друг или сосед. Только для взрослого устройства. */
export const ContactsPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [allowed, setAllowed] = useState(true);
  const [items, setItems] = useState<Contact[]>([]);
  const [code, setCode] = useState('');
  const [myCode, setMyCode] = useState('');
  const [intro, setIntro] = useState('');
  const [trialDays, setTrialDays] = useState(14);
  const [open, setOpen] = useState<string | null>(null);
  const [filesFor, setFilesFor] = useState<string | null>(null);
  const [routeFor, setRouteFor] = useState<string | null>(null);
  // Tor выключен по умолчанию: пока не включён, отправка запроса «через Tor» не предлагается.
  const [torEnabled, setTorEnabled] = useState(false);
  const [viaTor, setViaTor] = useState(false);
  useEffect(() => {
    nodeApi('/api/tor').then((r) => setTorEnabled(!!r.enabled)).catch(() => setTorEnabled(false));
  }, []);
  const [msgs, setMsgs] = useState<any[]>([]);
  const [text, setText] = useState('');
  // Удаление переписки с контактом: только у себя, собеседник свою копию сохраняет (честная подпись в диалоге).
  const [delMsg, setDelMsg] = useState<{ contactId: string; id: string } | null>(null);
  const [clearFor, setClearFor] = useState<string | null>(null);

  const load = useCallback(() => {
    nodeApi('/api/contacts')
      .then((r) => {
        setAllowed(true);
        setItems(r.contacts || []);
        setTrialDays(r.trial_days);
      })
      .catch(() => setAllowed(false));
  }, []);
  useEffect(load, [load]);

  const act = (p: Promise<any>, ok: string) =>
    p.then(() => {
      onNotify(ok);
      load();
    }).catch((e) => notifyError(e, 'save'));

  const openChat = (id: string) => {
    setOpen(id);
    nodeApi(`/api/contacts/${encodeURIComponent(id)}/messages`).then((r) => setMsgs(r.messages || [])).catch(() => setMsgs([]));
  };

  if (!allowed) {
    return (
      <section className="ms-card p-6" data-testid="contacts-panel">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Контакты' : 'Contacts'}</h2>
        <p className="text-xs text-[var(--text-secondary)] mt-2">
          {ru ? 'Контактами управляет только взрослое устройство.' : 'Contacts are managed by an adult device only.'}
        </p>
      </section>
    );
  }

  const label = (s: string) => (ru ? STATUS_RU[s] || s : s);
  const btn = 'ms-btn-primary text-xs';
  const enc = encodeURIComponent;

  return (
    <section className="ms-card p-6 space-y-5" data-testid="contacts-panel">
      <div>
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Контакты: друзья и соседи' : 'Contacts: friends and neighbours'}</h2>
        <p className="text-xs text-[var(--text-secondary)] mt-1">
          {ru
            ? 'Это другие семьи. Ключ вашей сети им не передаётся: только сообщения и то, что вы откроете сами.'
            : 'These are other families. They never get your network key: only messages and what you share.'}
        </p>
      </div>

      <div className="space-y-2">
        <div className="text-xs font-semibold text-[var(--text-primary)]">{ru ? 'Дать код гостю' : 'Give a code to a guest'}</div>
        <button type="button" className={btn} onClick={() => nodeApi('/api/contacts/code').then((r) => setMyCode(r.code)).catch((e) => notifyError(e, 'generic'))}>
          {ru ? 'Показать код' : 'Show code'}
        </button>
        <button type="button" className={`${btn} ml-2`} onClick={() => act(nodeApi('/api/contacts/code/rotate', 'POST', {}).then((r) => setMyCode(r.code)), ru ? 'Код заменён, старый не работает' : 'Code replaced')}>
          {ru ? 'Заменить код' : 'Replace code'}
        </button>
        {myCode && <textarea readOnly value={myCode} className="ms-input w-full text-[10px] font-mono" rows={3} aria-label="my-contact-code" />}
      </div>

      <div className="space-y-2">
        <div className="text-xs font-semibold text-[var(--text-primary)]">{ru ? 'Попросить контакт у другой семьи' : 'Ask another family for contact'}</div>
        <input value={code} onChange={(e) => setCode(e.target.value)} placeholder={ru ? 'Код, который вам дали' : 'Code you received'} className="ms-input w-full text-xs" aria-label="contact-code" />
        <textarea value={intro} onChange={(e) => setIntro(e.target.value)} maxLength={500} rows={2} placeholder={ru ? 'Кто вы и почему просите принять' : 'Who you are'} className="ms-input w-full text-xs" aria-label="contact-intro" />
        {torEnabled && (
          <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
            <input type="checkbox" checked={viaTor} onChange={(e) => setViaTor(e.target.checked)} />
            <span>{ru ? 'Отправить и дальше общаться только через Tor' : 'Send and keep talking through Tor only'}</span>
          </label>
        )}
        {torEnabled && viaTor && (
          <div className="text-xs">
            <OldDevicesNote ru={ru} />
          </div>
        )}
        <button
          type="button"
          className={btn}
          onClick={() =>
            act(
              nodeApi('/api/contacts/request', 'POST', viaTor && torEnabled ? { code, intro, route: 'tor' } : { code, intro }).then(() => { setCode(''); setIntro(''); }),
              ru ? 'Запрос отправлен' : 'Request sent',
            )
          }
        >
          {ru ? 'Отправить запрос' : 'Send request'}
        </button>
      </div>

      <div className="flex items-end gap-2 text-xs text-[var(--text-primary)]">
        <label className="flex flex-col gap-1">
          {ru ? 'Испытательный срок, дней' : 'Trial, days'}
          <input type="number" min={1} max={90} value={trialDays} onChange={(e) => setTrialDays(Number(e.target.value))} className="ms-input w-24" aria-label="trial-days" />
        </label>
        <button type="button" className={btn} onClick={() => act(nodeApi('/api/contacts/settings', 'PUT', { trial_days: trialDays }), ru ? 'Срок сохранён' : 'Saved')}>
          {ru ? 'Сохранить' : 'Save'}
        </button>
      </div>

      <ul className="divide-y divide-[var(--border-hairline)]" data-testid="contacts-list">
        {items.length === 0 && <li className="py-2 text-xs text-[var(--text-secondary)]">{ru ? 'Контактов пока нет' : 'No contacts yet'}</li>}
        {items.map((c) => (
          <li key={c.contact_id} className="py-3 space-y-2 text-xs" data-status={c.status}>
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-semibold text-[var(--text-primary)]">{c.name}</span>
              <span className="text-[var(--text-secondary)]">{label(c.status)}{c.trial_until && c.status === 'trial' ? ` · ${ru ? 'до' : 'until'} ${new Date(c.trial_until * 1000).toLocaleDateString()}` : ''}</span>
            </div>
            {c.intro && <div className="text-[var(--text-secondary)]">«{c.intro}»</div>}
            <div className="flex flex-wrap gap-2">
              {c.direction === 'incoming' && c.status === 'guest' && (
                <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/accept`, 'POST', {}), ru ? 'Гость принят' : 'Accepted')}>{ru ? 'Принять на срок' : 'Accept (trial)'}</button>
              )}
              {c.direction === 'incoming' && ['trial', 'trial_expired', 'friend', 'neighbor'].includes(c.status) && (
                <>
                  <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/promote`, 'POST', { relation: 'friend' }), ru ? 'Теперь друг' : 'Friend')}>{ru ? 'В друзья' : 'Friend'}</button>
                  <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/promote`, 'POST', { relation: 'neighbor' }), ru ? 'Теперь сосед' : 'Neighbour')}>{ru ? 'В соседи' : 'Neighbour'}</button>
                </>
              )}
              {c.direction === 'incoming' && !['rejected', 'blocked'].includes(c.status) && (
                <>
                  <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/reject`, 'POST', {}), ru ? 'Отклонён' : 'Rejected')}>{ru ? 'Отклонить' : 'Reject'}</button>
                  <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/reject`, 'POST', { block: true }), ru ? 'Заблокирован' : 'Blocked')}>{ru ? 'Заблокировать' : 'Block'}</button>
                </>
              )}
              {c.direction === 'outgoing' && (
                <button type="button" className={btn} onClick={() => act(nodeApi(`/api/contacts/${enc(c.contact_id)}/refresh`, 'POST', {}), ru ? 'Статус обновлён' : 'Refreshed')}>{ru ? 'Обновить статус' : 'Refresh'}</button>
              )}
              {['friend', 'neighbor'].includes(c.status) && (
                <button type="button" className={btn} onClick={() => setFilesFor(filesFor === c.contact_id ? null : c.contact_id)}>{ru ? 'Файлы' : 'Files'}</button>
              )}
              {c.can_message && (
                <button type="button" className={btn} onClick={() => openChat(c.contact_id)}>{ru ? 'Сообщения' : 'Messages'}</button>
              )}
              {!['rejected', 'blocked'].includes(c.status) && (
                <button type="button" className="ms-btn-secondary text-xs" aria-expanded={routeFor === c.contact_id} onClick={() => setRouteFor(routeFor === c.contact_id ? null : c.contact_id)}>
                  {ru ? 'Путь' : 'Route'}
                </button>
              )}
            </div>
            {c.route.mode !== 'auto' && (
              <div className="text-[var(--text-muted)]" data-testid="contact-route-label">{routeLabel(c.route.mode, ru)}</div>
            )}
            {routeFor === c.contact_id && (
              <ContactRoutePanel contactId={c.contact_id} route={c.route} torEnabled={torEnabled} lang={lang} onSaved={load} onNotify={onNotify} />
            )}
            {filesFor === c.contact_id && <ContactFiles contact={c} ru={ru} onNotify={onNotify} />}
            {open === c.contact_id && (
              <div className="space-y-2" data-testid="contact-chat">
                <ul className="max-h-48 overflow-y-auto space-y-1">
                  {msgs.map((m) => (
                    <li key={m.id} className={m.direction === 'out' ? 'text-right' : ''}>
                      <span className="inline-block rounded-lg px-2 py-1 bg-[var(--bg-elevated,rgba(255,255,255,0.06))] text-[var(--text-primary)]">{m.body}{m.direction === 'out' && !m.delivered ? ' ⚠' : ''}</span>
                      <button
                        type="button"
                        data-testid="contact-msg-delete"
                        className="ml-1 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                        title={tr(lang, 'chat_del_me')}
                        aria-label={tr(lang, 'chat_del_me')}
                        onClick={() => setDelMsg({ contactId: c.contact_id, id: m.id })}
                      >
                        ×
                      </button>
                    </li>
                  ))}
                </ul>
                {msgs.length > 0 && (
                  <button type="button" data-testid="contact-clear" className="text-[11px] text-[var(--text-muted)] underline cursor-pointer" onClick={() => setClearFor(c.contact_id)}>
                    {tr(lang, 'chat_clear_me')}
                  </button>
                )}
                <div className="flex gap-2">
                  <input value={text} onChange={(e) => setText(e.target.value)} className="ms-input flex-1 text-xs" aria-label="contact-message" />
                  <button
                    type="button"
                    className={btn}
                    onClick={() =>
                      nodeApi(`/api/contacts/${enc(c.contact_id)}/messages`, 'POST', { body: text })
                        .then((r) => {
                          // Не дошло из-за выбранного пути: сказать почему (сообщение уже в очереди).
                          if (!r.delivered && r.code) notifyHuman({ title: tr(lang, `route_err_${r.code}`), hint: tr(lang, 'route_queued'), kind: 'warn', retryable: true });
                          setText('');
                          openChat(c.contact_id);
                        })
                        .catch((e) => notifyError(e, 'send'))
                    }
                  >
                    {ru ? 'Отправить' : 'Send'}
                  </button>
                </div>
              </div>
            )}
          </li>
        ))}
      </ul>

      {delMsg && (
        <ChatConfirmDialog
          title={tr(lang, 'chat_del_title')}
          text={tr(lang, 'chat_del_me_contact_hint')}
          choices={[
            {
              id: 'contact-delete-me',
              label: tr(lang, 'chat_del_me'),
              onSelect: () => {
                const { contactId, id } = delMsg;
                setDelMsg(null);
                nodeApi(`/api/contacts/${enc(contactId)}/messages/${enc(id)}`, 'DELETE')
                  .then(() => {
                    onNotify(tr(lang, 'chat_del_done_me'));
                    openChat(contactId);
                  })
                  .catch((e) => notifyError(e, 'delete'));
              },
            },
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={() => setDelMsg(null)}
          testId="contact-delete-dialog"
        />
      )}
      {clearFor && (
        <ChatConfirmDialog
          title={tr(lang, 'chat_clear_title')}
          text={tr(lang, 'chat_del_me_contact_hint')}
          choices={[
            {
              id: 'contact-clear-me',
              label: tr(lang, 'chat_clear_me'),
              onSelect: () => {
                const contactId = clearFor;
                setClearFor(null);
                nodeApi(`/api/contacts/${enc(contactId)}/clear`, 'POST', {})
                  .then(() => {
                    onNotify(tr(lang, 'chat_clear_done_me'));
                    openChat(contactId);
                  })
                  .catch((e) => notifyError(e, 'delete'));
              },
            },
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={() => setClearFor(null)}
          testId="contact-clear-dialog"
        />
      )}
    </section>
  );
};
