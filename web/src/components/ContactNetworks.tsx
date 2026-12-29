// Tor и Yggdrasil для связи с контактами. Всё выключено по умолчанию; обе сети сторонние, их ставит сам пользователь.
import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { copyText } from '../lib/clipboard';
import { tr } from '../i18n';

interface TorStatus {
  enabled: boolean;
  socks: string;
  hs_dir: string;
  suggested_hs_dir: string;
  onion_port: number;
  share_onion: boolean;
  onion: string | null;
  listening: boolean;
  listen_error: string | null;
  torrc: string;
}

interface YggStatus {
  enabled: boolean;
  detected: string | null;
  dual_stack: boolean;
  url: string | null;
}

/** Честная оговорка про сторонние сети: показывается везде, где их включают или выбирают. */
export const NetworksNote: React.FC<{ lang: Lang }> = ({ lang }) => (
  <p className="text-xs text-[var(--text-muted)]" data-testid="networks-note">
    {lang === 'ru'
      ? 'Tor и Yggdrasil — сторонние сети: вы устанавливаете их сами и отвечаете за их использование. Анонимность не обещаем. Подходят только для текста и небольших файлов, без звонков и видео.'
      : 'Tor and Yggdrasil are third-party networks: you install them yourself and are responsible for using them. No anonymity is promised. They suit text and small files only, no calls or video.'}
  </p>
);

const Switch: React.FC<{ on: boolean; label: string; onClick: () => void }> = ({ on, label, onClick }) => (
  <button
    type="button"
    role="switch"
    aria-checked={on}
    aria-label={label}
    onClick={onClick}
    className={`relative w-11 h-6 rounded-full transition-colors shrink-0 cursor-pointer ${on ? 'bg-[var(--accent)]' : 'bg-[var(--border-strong)]'}`}
  >
    <span className={`absolute top-0.5 w-5 h-5 rounded-full bg-white transition-all ${on ? 'left-[22px]' : 'left-0.5'}`} />
  </button>
);

const TorCard: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [state, setState] = useState<TorStatus | null>(null);
  const [socks, setSocks] = useState('');
  const [dir, setDir] = useState('');
  const [port, setPort] = useState('');
  const [check, setCheck] = useState<{ ok: boolean; code: string } | null>(null);

  const apply = useCallback((s: TorStatus) => {
    setState(s);
    setSocks(s.socks);
    setDir(s.hs_dir);
    setPort(String(s.onion_port));
  }, []);
  useEffect(() => {
    nodeApi('/api/tor').then(apply).catch(() => setState(null));
  }, [apply]);

  if (!state) return null;

  const save = (body: Record<string, unknown>, done: string) =>
    nodeApi('/api/tor', 'POST', body)
      .then((s) => {
        apply(s);
        onNotify(done);
      })
      .catch((e) => notifyError(e, 'save'));

  const runCheck = () =>
    nodeApi('/api/tor', 'POST', { socks })
      .then((s) => {
        apply(s);
        return nodeApi('/api/tor/check', 'POST', {});
      })
      .then(setCheck)
      .catch((e) => notifyError(e, 'connect'));

  return (
    <section className="ms-card p-4 sm:p-5 space-y-3 text-xs text-[var(--text-secondary)]" data-testid="tor-card">
      <div className="flex items-center justify-between gap-3">
        <h2 className="text-base font-semibold text-[var(--text-primary)]">Tor</h2>
        <Switch
          on={state.enabled}
          label={ru ? 'Использовать Tor для контактов' : 'Use Tor for contacts'}
          onClick={() => save({ enabled: !state.enabled }, ru ? (state.enabled ? 'Tor выключен' : 'Tor включён') : state.enabled ? 'Tor is off' : 'Tor is on')}
        />
      </div>
      <p>
        {ru
          ? 'Установите и запустите Tor сами (служба tor, Tor Browser или Orbot). Программа его не скачивает и не запускает. Какой контакт вести через Tor, выбирается в его карточке.'
          : 'Install and run Tor yourself (the tor service, Tor Browser or Orbot). The program neither downloads nor starts it. Choose Tor for a particular contact in its card.'}
      </p>
      <NetworksNote lang={lang} />

      {state.enabled && (
        <>
          <label className="flex flex-col gap-1">
            {ru ? 'Адрес SOCKS (tor — 9050, Tor Browser — 9150)' : 'SOCKS address (tor: 9050, Tor Browser: 9150)'}
            <input value={socks} onChange={(e) => setSocks(e.target.value)} className="ms-input w-full max-w-xs text-xs" aria-label="tor-socks" />
          </label>
          <button type="button" className="ms-btn-secondary text-xs" onClick={runCheck}>
            {ru ? 'Проверить Tor' : 'Check Tor'}
          </button>
          {check && (
            <p role="status" data-testid="tor-check-result" data-code={check.code} style={{ color: check.ok ? 'var(--status-ok)' : 'var(--status-warn)' }}>
              {check.ok ? (ru ? 'Tor отвечает' : 'Tor answers') : tr(lang, `route_err_${check.code}`)}
              {!check.ok && `. ${tr(lang, `route_err_${check.code}_hint`)}`}
            </p>
          )}

          <div className="space-y-2 pt-2 border-t border-[var(--border-hairline)]">
            <div className="font-semibold text-[var(--text-primary)]">
              {ru ? 'Свой onion-адрес (чтобы вам могли писать)' : 'Your own onion address (so others can write to you)'}
            </div>
            <label className="flex flex-col gap-1">
              {ru ? 'Папка скрытого сервиса (HiddenServiceDir)' : 'Hidden service folder (HiddenServiceDir)'}
              <input value={dir} onChange={(e) => setDir(e.target.value)} placeholder={state.suggested_hs_dir} className="ms-input w-full text-xs" aria-label="tor-hs-dir" />
            </label>
            {!dir && (
              <button type="button" className="ms-btn-ghost text-xs" onClick={() => setDir(state.suggested_hs_dir)}>
                {ru ? 'Подставить предлагаемую' : 'Use the suggested one'}
              </button>
            )}
            <label className="flex flex-col gap-1">
              {ru ? 'Порт для входящих через Tor (только на этом компьютере)' : 'Port for incoming Tor connections (this computer only)'}
              <input type="number" min={1024} max={65535} value={port} onChange={(e) => setPort(e.target.value)} className="ms-input w-32 text-xs" aria-label="tor-port" />
            </label>
            <button
              type="button"
              className="ms-btn-primary text-xs"
              onClick={() => save({ socks, hs_dir: dir, onion_port: Number(port) }, ru ? 'Настройки Tor сохранены' : 'Tor settings saved')}
            >
              {ru ? 'Сохранить' : 'Save'}
            </button>

            {state.hs_dir && (
              <>
                <p>
                  {ru
                    ? 'Добавьте эти строки в torrc и перезапустите Tor. Мосты, если они нужны, впишите туда же сами.'
                    : 'Add these lines to torrc and restart Tor. If you need bridges, add them there yourself.'}
                </p>
                <pre className="ms-input w-full text-[11px] font-mono whitespace-pre-wrap break-all" data-testid="tor-torrc">{state.torrc}</pre>
                <button
                  type="button"
                  className="ms-btn-secondary text-xs"
                  onClick={() => copyText(state.torrc).then((ok) => onNotify(ok ? (ru ? 'Скопировано' : 'Copied') : ru ? 'Не удалось скопировать' : 'Could not copy'))}
                >
                  {ru ? 'Копировать' : 'Copy'}
                </button>
                <p className="break-all" data-testid="tor-onion">
                  {state.onion
                    ? `${ru ? 'Ваш адрес' : 'Your address'}: ${state.onion}`
                    : ru
                      ? 'Адрес появится здесь после перезапуска Tor с этими строками.'
                      : 'The address appears here after Tor restarts with these lines.'}
                </p>
                {state.listen_error && (
                  <p role="alert" style={{ color: 'var(--status-warn)' }}>
                    {ru ? 'Порт для входящих не открылся: выберите другой.' : 'The incoming port did not open: choose another one.'}
                  </p>
                )}
                <label className="flex items-start gap-2 text-[var(--text-primary)]">
                  <input type="checkbox" checked={state.share_onion} onChange={(e) => save({ share_onion: e.target.checked }, ru ? 'Сохранено' : 'Saved')} />
                  <span>
                    {ru
                      ? 'Добавлять onion-адрес в код для гостей и сообщать всем контактам'
                      : 'Put the onion address into the guest code and tell it to all contacts'}
                  </span>
                </label>
              </>
            )}
          </div>
        </>
      )}
    </section>
  );
};

const YggCard: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [state, setState] = useState<YggStatus | null>(null);
  const load = useCallback(() => {
    nodeApi('/api/ygg').then(setState).catch(() => setState(null));
  }, []);
  useEffect(load, [load]);

  if (!state) return null;

  const set = (enabled: boolean) =>
    nodeApi('/api/ygg', 'POST', { enabled })
      .then((s) => {
        setState(s);
        onNotify(enabled ? (ru ? 'Адрес Yggdrasil используется' : 'Yggdrasil address is in use') : ru ? 'Адрес Yggdrasil больше не используется' : 'Yggdrasil address is no longer used');
      })
      .catch((e) => notifyError(e, 'save'));

  return (
    <section className="ms-card p-4 sm:p-5 space-y-3 text-xs text-[var(--text-secondary)]" data-testid="ygg-card">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">Yggdrasil</h2>
      <p>
        {ru
          ? 'Установите и запустите Yggdrasil сами и выберите пиров (лучше свои, семейные). Если у компьютера есть его адрес, контакты смогут писать на него. Из сети Yggdrasil тогда принимаются только обращения контактов, с подписью; всё остальное (синхронизация семьи, подключение устройств) по-прежнему требует «Доступа снаружи».'
          : 'Install and run Yggdrasil yourself and choose peers (your own family ones are best). If this computer has its address, contacts can write to it. Only signed requests from contacts are then accepted from the Yggdrasil network; everything else (family sync, adding devices) still needs “Access from outside”.'}
      </p>
      {state.detected ? (
        <p className="break-all" data-testid="ygg-address">
          {ru ? 'Найден адрес' : 'Address found'}: {state.detected}
        </p>
      ) : (
        <p data-testid="ygg-missing">{ru ? 'Yggdrasil на этом компьютере не обнаружен.' : 'Yggdrasil is not detected on this computer.'}</p>
      )}
      {state.detected && !state.dual_stack && <p>{tr(lang, 'route_err_ygg_no_ipv6')}</p>}
      <div className="flex flex-wrap gap-2">
        {!state.enabled && (
          <button type="button" className="ms-btn-primary text-xs disabled:opacity-50" disabled={!state.detected || !state.dual_stack} onClick={() => set(true)}>
            {ru ? 'Использовать' : 'Use it'}
          </button>
        )}
        {state.enabled && (
          <button type="button" className="ms-btn-secondary text-xs" onClick={() => set(false)}>
            {ru ? 'Не использовать' : 'Stop using it'}
          </button>
        )}
        <button type="button" className="ms-btn-ghost text-xs" onClick={load}>
          {ru ? 'Проверить снова' : 'Check again'}
        </button>
      </div>
    </section>
  );
};

/** Настройки дополнительных сетей на вкладке «Каналы связи». Ребёнку узел их не отдаёт, и карточки не видно. */
export const ContactNetworks: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => (
  <div className="grid grid-cols-1 lg:grid-cols-2 gap-5 items-start">
    <TorCard lang={lang} onNotify={onNotify} />
    <YggCard lang={lang} onNotify={onNotify} />
  </div>
);
