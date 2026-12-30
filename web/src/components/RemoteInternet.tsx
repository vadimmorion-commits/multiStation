// «Настройки → Безопасность → Управление этим устройством»: управление экраном и файлы через интернет. Два отдельных
// выключателя, оба выключены по умолчанию; включаются на каждом из двух устройств. Здесь же честно сказано, чьи серверы при этом участвуют.
import React, { useState } from 'react';
import { nodeApi, type Lang } from '../api';
import { remoteFailure, type RemoteStatus } from '../lib/remote';
import { askProof } from './ProofDialog';
import { SoftNotice } from './SoftNotice';

interface Props {
  lang: Lang;
  status: RemoteStatus;
  child: boolean;
  onStatus: (status: RemoteStatus) => void;
  onNotify: (message: string) => void;
}

export const RemoteInternet: React.FC<Props> = ({ lang, status, child, onStatus, onNotify }) => {
  const ru = lang === 'ru';
  const net = status.internet;
  // `null` — форма закрыта.
  const [relay, setRelay] = useState<string | null>(null);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);

  const save = async (change: { enabled?: boolean; files?: boolean; relay?: string }) => {
    setBusy(true);
    setProblem('');
    try {
      const changed = change.relay !== undefined && change.relay.trim() !== net.relay;
      const widens = (change.enabled && !net.enabled) || (change.files && !net.files);
      // Выключить можно без подтверждения.
      const proof = widens || changed ? await askProof() : {};
      if (!proof) return;
      onStatus(await nodeApi('/api/remote/internet', 'PUT', { ...change, ...proof }));
      setRelay(null);
      if (change.files !== undefined) {
        onNotify(
          change.files
            ? ru ? 'Файлы через интернет включены на этом устройстве' : 'Files over the internet are on for this device'
            : ru ? 'Файлы через интернет выключены' : 'Files over the internet are off',
        );
      }
      if (change.enabled !== undefined) {
        onNotify(
          change.enabled
            ? ru ? 'Управление экраном через интернет включено на этом устройстве' : 'Screen control over the internet is on for this device'
            : ru ? 'Управление экраном через интернет выключено' : 'Screen control over the internet is off',
        );
      }
    } catch (e) {
      setProblem(remoteFailure(e, lang));
    } finally {
      setBusy(false);
    }
  };

  const state = !net.enabled && !net.files
    ? ''
    : net.problem
      ? ru ? 'Не удалось запустить связь через интернет. Программа попробует ещё раз сама.' : 'The internet link could not start. The app will try again by itself.'
      : net.connected_relay
        ? ru ? `Связь с сервером-посредником есть (${net.connected_relay}).` : `Connected to the relay server (${net.connected_relay}).`
        : net.accepting
          ? ru ? 'Связи с сервером-посредником пока нет. Проверьте интернет.' : 'No connection to the relay server yet. Check the internet.'
          : status.supported
            ? ru ? 'С этого устройства можно подключаться к другим. Чтобы подключались к нему, разрешите выше управление этим устройством.' : 'This device can connect to others. To let others connect to it, allow remote control of this device above.'
            : ru ? 'С этого устройства можно подключаться к другим.' : 'This device can connect to others.';

  return (
    <div className="space-y-2 border-t border-[var(--border-hairline)] pt-3" data-testid="remote-internet">
      <div className="text-xs font-semibold text-[var(--text-primary)]">
        {ru ? 'Через интернет, не из дома' : 'Over the internet, away from home'}
      </div>
      {!net.supported ? (
        <SoftNotice kind="info">{ru ? 'На этом устройстве пока не работает.' : 'Not available on this device yet.'}</SoftNotice>
      ) : (
        <>
          <p className="text-xs text-[var(--text-muted)]">
            {ru
              ? 'Управление экраном и файлы включаются отдельно, и каждое — на обоих устройствах. Подключиться смогут только устройства вашей семьи. Порты на роутере не открываются.'
              : 'Screen control and files are turned on separately, each on both devices. Only devices of your family can connect. No router ports are opened.'}
          </p>
          <details className="text-xs text-[var(--text-muted)]" data-testid="remote-internet-privacy">
            <summary className="cursor-pointer text-[var(--text-secondary)]">
              {ru ? 'Какие чужие серверы участвуют и что они видят' : 'Which outside servers take part and what they see'}
            </summary>
            <div className="mt-1.5 space-y-1.5">
              <p>
                {ru
                  ? 'Чтобы устройства нашли друг друга, нужен сервер-посредник. Если свой не указан, это бесплатные общие серверы проекта iroh (компания number 0; стоят в Северной Америке, Европе и Азии). Мы ими не управляем: они ограничивают скорость и работу не гарантируют.'
                  : 'The devices need a relay server to find each other. Unless you set your own, these are the free public servers of the iroh project (run by number 0; located in North America, Europe and Asia). They are not ours: they limit speed and give no guarantees.'}
              </p>
              <p className="break-words">{net.default_relays.join(', ')}</p>
              <p>
                {ru
                  ? 'Посредник видит: IP-адреса устройств (по ним понятны провайдер и примерное место), постоянные номера устройств, какое с каким связывается, когда и сколько передано. Пока включены файлы через интернет или управление экраном (и управление этим устройством разрешено), он видит и то, что оно в сети.'
                  : 'The relay sees: IP addresses of the devices (which reveal the provider and rough location), permanent device numbers, which device talks to which, when and how much. While files over the internet are on, or screen control is on and remote control is allowed, it also sees that this device is online.'}
              </p>
              <p>
                {ru
                  ? 'Посредник не видит: изображение экрана, нажатия клавиш, файлы и их названия, пароль доступа и имена устройств — всё это зашифровано от устройства до устройства. Когда получается, устройства соединяются напрямую; тогда они узнают IP-адреса друг друга.'
                  : 'The relay does not see: the screen picture, key presses, files and their names, the access password or device names — all of it is encrypted from device to device. When possible the devices connect directly; then they learn each other’s IP addresses.'}
              </p>
            </div>
          </details>

          {child ? (
            <SoftNotice kind="info">{ru ? 'Включить может только взрослый.' : 'Only an adult can turn this on.'}</SoftNotice>
          ) : (
            <>
              <label className="flex items-start gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={net.enabled}
                  disabled={busy}
                  onChange={(e) => void save({ enabled: e.target.checked })}
                  data-testid="remote-internet-enabled"
                />
                <span>
                  {ru ? 'Управление экраном через интернет' : 'Screen control over the internet'}
                  <span className="block text-[var(--text-muted)]">
                    {ru
                      ? 'Только с паролем доступа; телефон каждый раз спросит согласие на месте.'
                      : 'Only with the access password; a phone also asks for consent on the spot every time.'}
                  </span>
                </span>
              </label>
              <label className="flex items-start gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={net.files}
                  disabled={busy}
                  onChange={(e) => void save({ files: e.target.checked })}
                  data-testid="remote-internet-files"
                />
                <span>
                  {ru ? 'Файлы через интернет (раздел «Проводник»)' : 'Files over the internet (the Explorer section)'}
                  <span className="block text-[var(--text-muted)]">
                    {ru
                      ? 'Доступ тот же, что и дома: устройства, которые вы отметили своими, открывают все файлы, остальные — только папки, которые вы им открыли. Не из дома нужен ещё пароль доступа этого устройства (дома — нет); неверные пароли тормозятся так же, как при управлении экраном. После 15 минут без обращений пароль нужен снова. Потеряли своё устройство — отключите его от семьи на этом устройстве («Сеть и каналы») и смените пароль доступа.'
                      : 'Access is the same as at home: devices you marked as your own open all files, others only the folders you shared with them. Away from home the access password of this device is needed too (not at home); wrong passwords are slowed down just as for screen control. After 15 minutes without use the password is needed again. If you lose one of your own devices, disconnect it from the family on this device and change the access password.'}
                  </span>
                </span>
              </label>
              {net.files && !status.has_password && (
                <SoftNotice kind="warn" testId="remote-files-no-password">
                  {ru
                    ? 'Пароль доступа не задан, поэтому через интернет файлы этого устройства никому не откроются. Задайте его выше. Открывать файлы других устройств это не мешает.'
                    : 'No access password is set, so nobody can open the files of this device over the internet. Set it above. Opening files of other devices works without it.'}
                </SoftNotice>
              )}
              {relay === null ? (
                <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-secondary)]">
                  <span className="min-w-0 break-all" data-testid="remote-relay-now">
                    {ru ? 'Сервер-посредник: ' : 'Relay server: '}
                    {net.relay || (ru ? 'общие серверы iroh' : 'public iroh servers')}
                  </span>
                  <button type="button" onClick={() => setRelay(net.relay)} className="ms-btn-ghost text-xs px-2 py-0.5" data-testid="remote-relay-edit">
                    {ru ? 'Указать свой' : 'Use your own'}
                  </button>
                </div>
              ) : (
                <form
                  className="space-y-2 max-w-sm"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void save({ relay });
                  }}
                >
                  <input
                    type="text"
                    inputMode="url"
                    autoFocus
                    autoComplete="off"
                    spellCheck={false}
                    maxLength={300}
                    value={relay}
                    onChange={(e) => setRelay(e.target.value)}
                    placeholder="https://relay.example.org"
                    aria-label={ru ? 'Адрес своего сервера-посредника' : 'Address of your own relay server'}
                    className="ms-input text-sm w-full"
                    data-testid="remote-relay-input"
                  />
                  <p className="text-[11px] text-[var(--text-muted)]">
                    {ru
                      ? 'Адрес сервера iroh-relay. На обоих устройствах должен быть один и тот же, иначе они не найдут друг друга. Пустое поле — общие серверы.'
                      : 'Address of an iroh-relay server. It must be the same on both devices, or they will not find each other. Leave empty for the public servers.'}
                  </p>
                  <div className="flex flex-wrap gap-2">
                    <button type="submit" disabled={busy} className="ms-btn-primary text-xs py-1.5 px-3 disabled:opacity-60" data-testid="remote-relay-save">
                      {ru ? 'Сохранить' : 'Save'}
                    </button>
                    <button type="button" onClick={() => setRelay(null)} className="ms-btn-secondary text-xs py-1.5 px-3">
                      {ru ? 'Отмена' : 'Cancel'}
                    </button>
                  </div>
                </form>
              )}
            </>
          )}
          {state && (
            <p className="text-xs text-[var(--text-secondary)]" data-testid="remote-internet-state">
              {state}
            </p>
          )}
          {problem && (
            <SoftNotice kind="error" testId="remote-internet-problem">
              {problem}
            </SoftNotice>
          )}
        </>
      )}
    </div>
  );
};
