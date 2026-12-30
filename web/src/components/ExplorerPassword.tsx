// Пароль доступа другого устройства в панели проводника: через интернет без него файлы не открываются. Пароль тот же,
// что для управления экраном; запоминается только там, где есть защищённое хранилище (Windows).
import React, { useEffect, useState } from 'react';
import * as ex from '../lib/explorer';
import { fetchRemoteStatus, remoteErrorText, remoteFailure } from '../lib/remote';
import { PasswordInput } from './PasswordInput';

export const ExplorerPassword: React.FC<{ ru: boolean; device: string; onOpened: () => void }> = ({ ru, device, onOpened }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const lang = ru ? 'ru' : 'en';
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(false);
  const [canRemember, setCanRemember] = useState(false);
  const [problem, setProblem] = useState('');
  const [busy, setBusy] = useState(false);
  const [wait, setWait] = useState(0);
  useEffect(() => {
    let live = true;
    fetchRemoteStatus()
      .then((s) => live && setCanRemember(s.remember))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (wait <= 0) return;
    const timer = window.setTimeout(() => setWait(wait - 1), 1000);
    return () => window.clearTimeout(timer);
  }, [wait]);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setProblem('');
    try {
      const reply = await ex.unlockDevice(device, password, canRemember && remember);
      setPassword('');
      if (reply.ok) return onOpened();
      setProblem(remoteErrorText(reply.error, reply.retry_after, lang) || reply.error);
      setWait(Math.min(reply.retry_after, 900));
    } catch (err) {
      setProblem(ex.knownCode(err) ? ex.errorText(err, ru) : remoteFailure(err, lang));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="p-4 space-y-2 text-xs" onSubmit={(e) => void submit(e)} data-testid="explorer-password-form">
      <p>
        {t(
          'Это устройство открывается через интернет. Введите его пароль доступа — тот же, что для управления его экраном.',
          'This device is reached over the internet. Enter its access password, the same one as for controlling its screen.',
        )}
      </p>
      <PasswordInput wrap="relative block w-full max-w-sm"
        autoComplete="off"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        maxLength={256}
        placeholder={t('Пароль доступа того устройства', 'Access password of that device')}
        aria-label={t('Пароль доступа того устройства', 'Access password of that device')}
        className="ms-input text-sm w-full max-w-sm"
        data-testid="explorer-password"
      />
      {canRemember && (
        <label className="flex items-start gap-2 text-[var(--text-secondary)] cursor-pointer">
          <input type="checkbox" className="mt-0.5" checked={remember} onChange={(e) => setRemember(e.target.checked)} data-testid="explorer-remember" />
          <span>
            {t(
              'Запомнить пароль (только на этом компьютере, в копии и другим устройствам не попадает)',
              'Remember the password (on this computer only; not copied to backups or other devices)',
            )}
          </span>
        </label>
      )}
      {problem && (
        <p role="alert" className="text-[var(--status-danger)]" data-testid="explorer-password-problem">
          {problem}
        </p>
      )}
      <button type="submit" className="ms-btn-primary text-xs disabled:opacity-60" disabled={busy || wait > 0 || !password} data-testid="explorer-password-ok">
        {busy ? t('Проверяем…', 'Checking…') : wait > 0 ? `${t('Подождите', 'Wait')} ${wait}` : t('Открыть файлы', 'Open files')}
      </button>
      <p className="text-[var(--text-muted)]">
        {t('Если 15 минут не обращаться к файлам, пароль понадобится снова.', 'After 15 minutes without using the files the password is needed again.')}
      </p>
    </form>
  );
};
