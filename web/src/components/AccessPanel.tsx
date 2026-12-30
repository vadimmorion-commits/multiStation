// Пароль входа и двухфакторное подтверждение этого устройства.
import React, { useEffect, useState } from 'react';
import { fetchSecurityStatus, nodeApi, type NodeSecurityStatus } from '../api';
import { notifyError } from '../lib/notify';
import { tr } from '../i18n';
import type { Lang } from '../types';
import { Icon } from './Icons';
import { QrCode } from './QrCode';
import { askProof } from './ProofDialog';
import { PasswordInput } from './PasswordInput';

interface Props {
  lang: Lang;
  onNotify: (msg: string, kind?: 'success' | 'warn' | 'info') => void;
  onState: (state: { passwordEnabled: boolean; twoFactorEnabled: boolean }) => void;
  /** Настройки кладут каждую часть в свой свёрнутый блок; состояние у них общее. */
  frame: (part: 'password' | 'totp', on: boolean, body: React.ReactNode) => React.ReactNode;
}

export const AccessPanel: React.FC<Props> = ({ lang, onNotify, onState, frame }) => {
  const ru = lang === 'ru';
  const [status, setStatus] = useState<NodeSecurityStatus | null>(null);
  const [newPassword, setNewPassword] = useState('');
  const [setup, setSetup] = useState<{ secret: string; otpauth_uri: string } | null>(null);
  const [code, setCode] = useState('');
  const [recovery, setRecovery] = useState<string[]>([]);

  const load = () =>
    fetchSecurityStatus()
      .then((s) => {
        setStatus(s);
        onState({ passwordEnabled: !!s.password_enabled, twoFactorEnabled: !!s.totp_enabled });
      })
      .catch(() => {});
  useEffect(() => {
    load();
  }, []);

  const fail = (context: 'password' | 'code') => (err: unknown) => notifyError(err, context);

  const savePassword = async () => {
    if (newPassword.length < 8) {
      onNotify(tr(lang, 'msg_pw_short'), 'warn');
      return;
    }
    const proof = status?.password_enabled ? await askProof() : {};
    if (!proof) return;
    const { password, ...second } = proof as { password?: string };
    await nodeApi('/api/security/password', 'POST', { current_password: password || null, new_password: newPassword, ...second });
    setNewPassword('');
    onNotify(ru ? 'Пароль устройства обновлён' : 'Node password updated');
    await load();
  };

  const disablePassword = async () => {
    const proof = await askProof();
    if (!proof) return;
    await nodeApi('/api/security/password/disable', 'POST', proof);
    onNotify(ru ? 'Пароль устройства отключён' : 'Node password disabled');
    setRecovery([]);
    await load();
  };

  const startTotp = async () => {
    const proof = await askProof({ always: true, code: false });
    if (!proof) return;
    setSetup(await nodeApi('/api/security/totp/setup', 'POST', proof));
    setCode('');
  };

  const enableTotp = async () => {
    if (code.trim().length !== 6) {
      onNotify(tr(lang, 'msg_totp_len'), 'warn');
      return;
    }
    const res = await nodeApi('/api/security/totp/enable', 'POST', { code: code.trim() });
    setSetup(null);
    setCode('');
    setRecovery(res.recovery_codes || []);
    onNotify(ru ? '2FA включена. Сохраните резервные коды' : '2FA is on. Save the recovery codes');
    await load();
  };

  const disableTotp = async () => {
    const proof = await askProof();
    if (!proof) return;
    await nodeApi('/api/security/totp/disable', 'POST', proof);
    setRecovery([]);
    onNotify(ru ? '2FA отключено' : '2FA disabled');
    await load();
  };

  const newCodes = async () => {
    const proof = await askProof();
    if (!proof) return;
    const res = await nodeApi('/api/security/recovery/regenerate', 'POST', proof);
    setRecovery(res.recovery_codes || []);
    await load();
  };

  const toggleConfirm = async (enabled: boolean) => {
    const proof = enabled ? {} : await askProof({ always: true });
    if (!proof) return;
    await nodeApi('/api/security/confirm', 'POST', { enabled, ...proof });
    await load();
  };

  const badge = (on: boolean, yes: string, no: string) => (
    <span className="text-xs font-medium" style={{ color: on ? 'var(--status-ok)' : 'var(--text-muted)' }}>
      {on ? yes : no}
    </span>
  );
  const pwOn = !!status?.password_enabled;
  const totpOn = !!status?.totp_enabled;

  const passwordPart = (
      <section className="ms-card p-6 space-y-4" data-testid="access-password">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Вход на этом устройстве' : 'Local Device Password'}</h2>
          {badge(pwOn, ru ? 'Включён' : 'Enabled', ru ? 'Не задан' : 'Disabled')}
        </div>
        <p className="text-xs text-[var(--text-muted)]">
          {ru
            ? 'Пароль спрашивается один раз после запуска программы. Синхронизация и уведомления работают без него.'
            : 'Asked once after the app starts. Sync and notifications work without it.'}
        </p>
        <PasswordInput
          data-testid="new-password"
          autoComplete="new-password"
          value={newPassword}
          onChange={(e) => setNewPassword(e.target.value)}
          placeholder={ru ? 'Новый пароль (мин. 8 символов)' : 'New password (min 8 chars)'}
          className="ms-input text-sm"
        />
        <div className="flex gap-2 flex-wrap">
          <button type="button" data-testid="set-password" onClick={() => savePassword().catch(fail('password'))} className="ms-btn-primary text-xs">
            <Icon name="lock" size={14} />
            <span>{ru ? 'Сохранить пароль' : 'Set Password'}</span>
          </button>
          {pwOn && (
            <>
              <button type="button" data-testid="disable-password" onClick={() => disablePassword().catch(fail('password'))} className="ms-btn-secondary text-xs">
                {ru ? 'Отключить' : 'Disable'}
              </button>
              <button
                type="button"
                data-testid="lock-now"
                onClick={() => nodeApi('/api/security/lock', 'POST', {}).then(() => window.location.reload()).catch(fail('password'))}
                className="ms-btn-secondary text-xs"
              >
                {ru ? 'Заблокировать сейчас' : 'Lock now'}
              </button>
            </>
          )}
        </div>
        {pwOn && (
          <label className="flex items-start gap-2 text-xs text-[var(--text-secondary)]">
            <input
              type="checkbox"
              data-testid="confirm-dangerous"
              checked={status?.confirm_dangerous !== false}
              onChange={(e) => toggleConfirm(e.target.checked).catch(fail('password'))}
            />
            <span>
              {ru
                ? 'Спрашивать пароль перед опасными действиями: отключение защиты, смена пароля, отключение устройства семьи'
                : 'Ask for the password before dangerous actions: turning protection off, changing the password, removing a family device'}
            </span>
          </label>
        )}
      </section>
  );
  const totpPart = (
      <section className="ms-card p-6 space-y-4" data-testid="access-totp">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Двухфакторное подтверждение (2FA)' : 'Two-Factor Auth (TOTP)'}</h2>
          {badge(totpOn, ru ? 'Активно' : 'Active', ru ? 'Выключено' : 'Off')}
        </div>
        {!totpOn && !setup && (
          <>
            <p className="text-xs text-[var(--text-secondary)]">
              {ru
                ? 'Кроме пароля при входе понадобится код из приложения-аутентификатора на телефоне.'
                : 'Besides the password, signing in will need a code from an authenticator app.'}
            </p>
            <button type="button" data-testid="totp-setup" onClick={() => startTotp().catch(fail('password'))} className="ms-btn-primary text-xs">
              <Icon name="shield" size={14} />
              <span>{ru ? 'Настроить' : 'Set up'}</span>
            </button>
          </>
        )}
        {!totpOn && setup && (
          <div className="space-y-3">
            <p className="text-xs text-[var(--text-secondary)]">
              {ru ? 'Отсканируйте QR приложением-аутентификатором или введите секрет вручную.' : 'Scan the QR with an authenticator app or type the secret.'}
            </p>
            <QrCode value={setup.otpauth_uri} label="TOTP" lang={lang} size={260} testId="totp-qr" note={null} />
            <p className="text-xs font-mono break-all text-[var(--text-primary)]" data-testid="totp-secret">
              {setup.secret}
            </p>
            <div className="flex gap-2">
              <input
                type="text"
                data-testid="totp-code"
                value={code}
                onChange={(e) => setCode(e.target.value)}
                placeholder="123456"
                className="ms-input text-sm font-mono w-36"
              />
              <button type="button" data-testid="totp-enable" onClick={() => enableTotp().catch(fail('code'))} className="ms-btn-primary text-xs">
                {ru ? 'Подтвердить и включить' : 'Verify & Enable'}
              </button>
            </div>
          </div>
        )}
        {totpOn && (
          <>
            <p className="text-xs text-[var(--text-secondary)]">
              {ru ? `Резервных кодов осталось: ${status?.recovery_codes_left}` : `Recovery codes left: ${status?.recovery_codes_left}`}
            </p>
            <div className="flex gap-2 flex-wrap">
              <button type="button" data-testid="totp-disable" onClick={() => disableTotp().catch(fail('code'))} className="ms-btn-secondary text-xs">
                {ru ? 'Выключить 2FA' : 'Disable 2FA'}
              </button>
              <button type="button" data-testid="recovery-new" onClick={() => newCodes().catch(fail('code'))} className="ms-btn-secondary text-xs">
                {ru ? 'Новые резервные коды' : 'New recovery codes'}
              </button>
            </div>
          </>
        )}
        {recovery.length > 0 && (
          <div className="space-y-1" data-testid="recovery-codes">
            <p className="text-xs text-[var(--text-secondary)]">
              {ru
                ? 'Запишите эти коды: каждый срабатывает один раз, если телефон с аутентификатором недоступен. Больше они не покажутся.'
                : 'Write these down: each works once if the authenticator is unavailable. They will not be shown again.'}
            </p>
            <ul className="text-xs font-mono text-[var(--text-primary)] grid grid-cols-1 sm:grid-cols-2 gap-x-3">
              {recovery.map((c) => (
                <li key={c}>{c}</li>
              ))}
            </ul>
          </div>
        )}
      </section>
  );
  return (
    <>
      {frame('password', pwOn, passwordPart)}
      {frame('totp', totpOn, totpPart)}
    </>
  );
};
