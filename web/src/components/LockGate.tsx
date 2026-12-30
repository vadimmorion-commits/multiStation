// Экран входа. Спрашивает только после запуска программы: разблокированное остаётся открытым до перезапуска.
import React, { useEffect, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { uiLang } from '../lib/humanError';
import { codeFields } from './ProofDialog';
import { PasswordInput } from './PasswordInput';

export const LockGate: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [status, setStatus] = useState<any>(null);
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const ru = uiLang() === 'ru';

  useEffect(() => {
    // Узел недоступен — интерфейс сам покажет это состояние.
    nodeApi('/api/security/status')
      .then(setStatus)
      .catch(() => setStatus({ locked: false }));
  }, []);

  if (!status) return null;
  if (!status.locked) return <>{children}</>;

  const unlock = (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    nodeApi('/api/security/unlock', 'POST', { password: password || null, ...codeFields(code) })
      .then(() => setStatus({ locked: false }))
      .catch((err) => {
        setCode('');
        const s = err instanceof ApiError ? err.status : 0;
        setError(
          s === 429
            ? ru ? 'Слишком много попыток. Подождите минуту.' : 'Too many attempts. Wait a minute.'
            : s === 403
              ? ru ? 'Неверный пароль или код' : 'Wrong password or code'
              : ru ? 'Узел не отвечает' : 'The node is not responding'
        );
      })
      .finally(() => setBusy(false));
  };

  return (
    <div className="min-h-screen flex items-center justify-center p-4" data-testid="lock-screen">
      <form onSubmit={unlock} className="ms-card p-6 space-y-3 w-full max-w-sm">
        <h1 className="text-base font-semibold text-[var(--text-primary)]">MultiStation</h1>
        <p className="text-xs text-[var(--text-secondary)]">
          {ru ? 'Введите пароль, чтобы открыть программу.' : 'Enter the password to open the app.'}
        </p>
        {status.password_enabled && (
          <PasswordInput
            autoFocus
            data-testid="lock-password"
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder={ru ? 'Пароль' : 'Password'}
            className="ms-input text-sm"
          />
        )}
        {status.totp_enabled && (
          <input
            type="text"
            data-testid="lock-code"
            autoComplete="one-time-code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder={ru ? 'Код из приложения или резервный код' : 'Authenticator or recovery code'}
            className="ms-input text-sm font-mono"
          />
        )}
        {error && (
          <p role="alert" className="text-xs text-[var(--status-danger)]">
            {error}
          </p>
        )}
        <button type="submit" disabled={busy} data-testid="lock-unlock" className="ms-btn-primary text-sm w-full justify-center">
          {ru ? 'Открыть' : 'Unlock'}
        </button>
      </form>
    </div>
  );
};
