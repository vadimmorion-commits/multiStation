// Выбор пути к одному контакту: как раньше, только напрямую, через посредника, только Tor или только Yggdrasil.
import React, { useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { NetworksNote } from './ContactNetworks';

export interface ContactRoute {
  mode: string;
  address: string;
  has_onion: boolean;
  has_ygg: boolean;
}

const MODES: { id: string; ru: string; en: string }[] = [
  { id: 'auto', ru: 'Обычный (все известные адреса)', en: 'Usual (all known addresses)' },
  { id: 'direct', ru: 'Только напрямую', en: 'Direct only' },
  { id: 'hub', ru: 'Только через посредника', en: 'Through a relay only' },
  { id: 'tor', ru: 'Только через Tor', en: 'Through Tor only' },
  { id: 'ygg', ru: 'Только через Yggdrasil', en: 'Through Yggdrasil only' },
];

/** Прежняя версия программы выбор «только Tor» не знает: об этом говорится везде, где его делают. */
export const OldDevicesNote: React.FC<{ ru: boolean }> = ({ ru }) => (
  <p role="note" data-testid="tor-old-devices" style={{ color: 'var(--status-warn)' }}>
    {ru
      ? 'Устройства семьи со старой версией программы этот выбор не знают и соединяются напрямую. Обновите все устройства семьи, прежде чем полагаться на «только Tor».'
      : 'Family devices with an older version of the program do not know this choice and connect directly. Update all of them before relying on “Tor only”.'}
  </p>
);

export function routeLabel(mode: string, ru: boolean): string {
  const found = MODES.find((m) => m.id === mode);
  return found ? (ru ? found.ru : found.en) : ru ? 'из новой версии' : 'from a newer version';
}

export const ContactRoutePanel: React.FC<{
  contactId: string;
  route: ContactRoute;
  torEnabled: boolean;
  lang: Lang;
  onSaved: () => void;
  onNotify: (m: string) => void;
}> = ({ contactId, route, torEnabled, lang, onSaved, onNotify }) => {
  const ru = lang === 'ru';
  const [address, setAddress] = useState(route.address);
  useEffect(() => setAddress(route.address), [route.address]);

  const save = (body: Record<string, string>) =>
    nodeApi(`/api/contacts/${encodeURIComponent(contactId)}/route`, 'PUT', body)
      .then(() => {
        onNotify(ru ? 'Путь сохранён' : 'Route saved');
        onSaved();
      })
      .catch((e) => notifyError(e, 'save'));

  return (
    <div className="space-y-2 rounded-lg border border-[var(--border-hairline)] p-3" data-testid="contact-route">
      <label className="flex flex-col gap-1 text-[var(--text-primary)]">
        {ru ? 'Как связываться с этим контактом' : 'How to reach this contact'}
        <select value={route.mode} onChange={(e) => save({ mode: e.target.value })} className="ms-input w-full text-xs" aria-label="contact-route-mode">
          {!MODES.some((m) => m.id === route.mode) && <option value={route.mode}>{routeLabel(route.mode, ru)}</option>}
          {MODES.map((m) => (
            <option key={m.id} value={m.id}>
              {ru ? m.ru : m.en}
            </option>
          ))}
        </select>
      </label>

      {route.mode === 'tor' && (
        <p className="text-[var(--text-secondary)]">
          {ru
            ? 'Если Tor не работает, сообщения ждут в очереди: напрямую они не пойдут. Это касается только ваших обращений; чтобы и вам отвечали через Tor, контакт должен выбрать то же у себя.'
            : 'If Tor does not work, messages wait in the queue: they never go directly. This covers only your side; to get replies through Tor the contact has to choose the same.'}
        </p>
      )}
      {route.mode === 'tor' && <OldDevicesNote ru={ru} />}
      {route.mode === 'tor' && !torEnabled && (
        <p role="alert" style={{ color: 'var(--status-warn)' }}>
          {ru ? 'Tor выключен: включите его на вкладке «Каналы связи».' : 'Tor is off: turn it on in the “Channels” tab.'}
        </p>
      )}
      {route.mode === 'tor' && !route.has_onion && (
        <p role="alert" style={{ color: 'var(--status-warn)' }}>
          {ru ? 'Onion-адрес этого контакта неизвестен. Узнайте его у контакта и впишите ниже.' : 'This contact’s onion address is unknown. Ask them for it and enter it below.'}
        </p>
      )}
      {route.mode === 'ygg' && !route.has_ygg && (
        <p role="alert" style={{ color: 'var(--status-warn)' }}>
          {ru ? 'Адрес Yggdrasil этого контакта неизвестен. Впишите его ниже.' : 'This contact’s Yggdrasil address is unknown. Enter it below.'}
        </p>
      )}

      <label className="flex flex-col gap-1 text-[var(--text-secondary)]">
        {ru ? 'Адрес вручную: onion или Yggdrasil (необязательно)' : 'Address by hand: onion or Yggdrasil (optional)'}
        <input value={address} onChange={(e) => setAddress(e.target.value)} className="ms-input w-full text-xs" aria-label="contact-route-address" />
      </label>
      <button type="button" className="ms-btn-secondary text-xs" disabled={address === route.address} onClick={() => save({ mode: route.mode, address })}>
        {ru ? 'Сохранить адрес' : 'Save address'}
      </button>
      <NetworksNote lang={lang} />
    </div>
  );
};
