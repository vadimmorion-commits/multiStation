// «Настройки → Безопасность»: разрешить управление этим компьютером, пароль доступа, идущий сеанс и журнал.
import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, type Lang } from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { endReasonText, fetchRemoteStatus, remoteFailure, type RemoteStatus } from '../lib/remote';
import { askProof } from './ProofDialog';
import { RemoteInternet } from './RemoteInternet';
import { SoftNotice } from './SoftNotice';

const MIN_PASSWORD = 8;

export const RemoteControlPanel: React.FC<{ lang: Lang; onNotify: (message: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const role = useDeviceRole();
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [editing, setEditing] = useState(false);
  const [password, setPassword] = useState('');
  const [repeat, setRepeat] = useState('');
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);

  const reload = useCallback(() => {
    fetchRemoteStatus()
      .then(setStatus)
      .catch(() => {});
  }, []);
  useEffect(() => {
    reload();
    // Идущий сеанс должен быть виден и здесь.
    const timer = window.setInterval(reload, 5000);
    return () => window.clearInterval(timer);
  }, [reload]);

  const closeForm = () => {
    setEditing(false);
    setPassword('');
    setRepeat('');
    setProblem('');
  };

  const save = async (enabled: boolean, accessPassword?: string) => {
    setBusy(true);
    setProblem('');
    try {
      // Выключить можно без подтверждения; включить и сменить пароль — как любое опасное действие.
      const needsProof = !!accessPassword || (enabled && !status?.enabled);
      const proof = needsProof ? await askProof() : {};
      if (!proof) return;
      setStatus(await nodeApi('/api/remote/settings', 'PUT', { enabled, access_password: accessPassword, ...proof }));
      closeForm();
      onNotify(
        !enabled
          ? ru ? 'Управление этим компьютером запрещено' : 'Remote control of this computer is off'
          : accessPassword && status?.enabled
            ? ru ? 'Пароль доступа изменён' : 'Access password changed'
            : ru ? 'Управление этим компьютером разрешено' : 'Remote control of this computer is on',
      );
    } catch (e) {
      setProblem(remoteFailure(e, lang));
    } finally {
      setBusy(false);
    }
  };

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (password.length < MIN_PASSWORD) {
      setProblem(ru ? 'Пароль доступа — не короче 8 символов.' : 'The access password needs at least 8 characters.');
    } else if (password !== repeat) {
      setProblem(ru ? 'Пароли не совпадают.' : 'The passwords do not match.');
    } else {
      void save(true, password);
    }
  };

  const toggle = (on: boolean) => {
    if (on && !status?.has_password) {
      setEditing(true);
      setProblem('');
    } else {
      void save(on);
    }
  };

  const disconnect = async () => {
    try {
      await nodeApi('/api/remote/disconnect', 'POST');
    } catch (e) {
      setProblem(remoteFailure(e, lang));
    }
    reload();
  };

  const when = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString(ru ? 'ru-RU' : 'en-GB', {
      day: '2-digit',
      month: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
    });
  const duration = (s: number) =>
    s < 60 ? `${s} ${ru ? 'с' : 's'}` : `${Math.floor(s / 60)} ${ru ? 'мин' : 'min'} ${s % 60} ${ru ? 'с' : 's'}`;

  return (
    <section className="ms-card p-4 sm:p-6 space-y-3" data-testid="remote-panel">
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {ru ? 'Управление этим компьютером' : 'Remote control of this computer'}
      </h2>
      {status && !status.supported ? (
        <SoftNotice kind="info" testId="remote-unsupported">
          {ru ? 'Пока только Windows.' : 'Windows only for now.'}
        </SoftNotice>
      ) : (
        <>
          <p className="text-xs text-[var(--text-muted)]">
            {ru
              ? 'Другое устройство вашей семьи в домашней сети сможет видеть этот экран и управлять мышью и клавиатурой, если знает пароль доступа. Здесь при этом ничего подтверждать не нужно: поверх всех окон висит предупреждение с кнопкой «Отключить».'
              : 'Another device of your family on the home network can see this screen and use the mouse and keyboard if it knows the access password. Nothing has to be confirmed here: a warning with a Disconnect button stays on top of all windows.'}
          </p>

          {status?.session && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg px-3 py-2 bg-[var(--status-warn-soft)]" data-testid="remote-session-now">
              <span className="text-xs font-semibold text-[var(--text-primary)] min-w-0 break-words">
                {ru ? `Вашим экраном управляет «${status.session.device_name}»${status.session.internet ? ' через интернет' : ''}` : `"${status.session.device_name}" controls your screen${status.session.internet ? ' over the internet' : ''}`}
              </span>
              <button type="button" onClick={() => void disconnect()} className="ms-btn-primary text-xs py-1 px-3">
                {ru ? 'Отключить' : 'Disconnect'}
              </button>
            </div>
          )}

          {role.child ? (
            <SoftNotice kind="info" testId="remote-child">
              {ru
                ? 'Разрешать управление и менять пароль доступа может только взрослый.'
                : 'Only an adult can allow remote control or change the access password.'}
            </SoftNotice>
          ) : (
            <>
              <label className="flex items-start gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
                <input
                  type="checkbox"
                  className="mt-0.5"
                  checked={!!status?.enabled}
                  disabled={!status || busy}
                  onChange={(e) => toggle(e.target.checked)}
                  data-testid="remote-enabled"
                />
                <span>{ru ? 'Разрешить управление этим компьютером' : 'Allow remote control of this computer'}</span>
              </label>

              {editing ? (
                <form onSubmit={submit} className="space-y-2 max-w-sm" data-testid="remote-password-form">
                  <input
                    type="password"
                    autoFocus
                    autoComplete="new-password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    maxLength={256}
                    placeholder={ru ? 'Пароль доступа (не короче 8 символов)' : 'Access password (8 characters or more)'}
                    aria-label={ru ? 'Пароль доступа' : 'Access password'}
                    className="ms-input text-sm w-full"
                    data-testid="remote-new-password"
                  />
                  <input
                    type="password"
                    autoComplete="new-password"
                    value={repeat}
                    onChange={(e) => setRepeat(e.target.value)}
                    maxLength={256}
                    placeholder={ru ? 'Повторите пароль доступа' : 'Repeat the access password'}
                    aria-label={ru ? 'Повторите пароль доступа' : 'Repeat the access password'}
                    className="ms-input text-sm w-full"
                    data-testid="remote-repeat-password"
                  />
                  <p className="text-[11px] text-[var(--text-muted)]">
                    {ru
                      ? 'Отдельный пароль, не такой, как у программы. Сохраняется только его отпечаток, посмотреть пароль потом нельзя.'
                      : 'A separate password, not the app one. Only its fingerprint is stored; it cannot be shown later.'}
                  </p>
                  <div className="flex flex-wrap gap-2">
                    <button type="submit" disabled={busy} className="ms-btn-primary text-xs py-1.5 px-3 disabled:opacity-60" data-testid="remote-save">
                      {status?.enabled ? (ru ? 'Сменить пароль' : 'Change password') : ru ? 'Разрешить' : 'Allow'}
                    </button>
                    <button type="button" onClick={closeForm} className="ms-btn-secondary text-xs py-1.5 px-3">
                      {ru ? 'Отмена' : 'Cancel'}
                    </button>
                  </div>
                </form>
              ) : (
                status?.has_password && (
                  <button type="button" onClick={() => setEditing(true)} className="ms-btn-secondary text-xs py-1 px-3">
                    {ru ? 'Сменить пароль доступа' : 'Change access password'}
                  </button>
                )
              )}
            </>
          )}

          {problem && (
            <SoftNotice kind="error" testId="remote-problem">
              {problem}
            </SoftNotice>
          )}

          {status && status.journal.length > 0 && (
            <div className="space-y-1.5" data-testid="remote-journal">
              <div className="text-xs font-semibold text-[var(--text-primary)]">{ru ? 'Кто подключался' : 'Who connected'}</div>
              <ul className="space-y-1 max-h-48 overflow-y-auto">
                {status.journal.map((item, i) => (
                  <li key={`${item.started_at}-${i}`} className="text-xs text-[var(--text-secondary)] break-words">
                    <span className="font-medium text-[var(--text-primary)]">{item.device_name}</span>
                    {` · ${when(item.started_at)}`}
                    {item.internet ? (ru ? ' · через интернет' : ' · over the internet') : ''}
                    {item.seconds != null ? ` · ${duration(item.seconds)}` : ''}
                    <span className="text-[var(--text-muted)]">{` · ${endReasonText(item.reason, lang)}`}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}
      {status && status.control && (
        <RemoteInternet lang={lang} status={status} child={role.child} onStatus={setStatus} onNotify={onNotify} />
      )}
    </section>
  );
};
