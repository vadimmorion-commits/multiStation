// Окно подтверждения опасного действия: пароль и (при 2FA) код из приложения или резервный код.
import React, { useState } from 'react';
import { createRoot } from 'react-dom/client';
import { fetchSecurityStatus } from '../api';
import { uiLang } from '../lib/humanError';
import { useModal } from '../lib/useModal';
import { PasswordInput } from './PasswordInput';

export interface Proof {
  password?: string;
  totp_code?: string;
  recovery_code?: string;
}

/** Шесть цифр — код из приложения, иначе резервный код. */
export function codeFields(code: string): Proof {
  const c = code.trim();
  if (!c) return {};
  return /^\d{3}\s?\d{3}$/.test(c) ? { totp_code: c } : { recovery_code: c };
}

const ProofDialog: React.FC<{
  password: boolean;
  code: boolean;
  onDone: (proof: Proof | null) => void;
}> = ({ password, code, onDone }) => {
  const ru = uiLang() === 'ru';
  const title = ru ? 'Подтвердите, что это вы' : 'Confirm it is you';
  const modal = useModal(() => onDone(null), title);
  const [pw, setPw] = useState('');
  const [second, setSecond] = useState('');
  return (
    <div {...modal} className="fixed inset-0 z-[80] bg-black/70 flex items-center justify-center p-4" data-testid="proof-dialog">
      <form
        className="ms-card p-5 space-y-3 w-full max-w-sm"
        onSubmit={(e) => {
          e.preventDefault();
          onDone({ ...(password ? { password: pw } : {}), ...(code ? codeFields(second) : {}) });
        }}
      >
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h2>
        {password && (
          <PasswordInput
            data-autofocus
            data-testid="proof-password"
            autoComplete="current-password"
            value={pw}
            onChange={(e) => setPw(e.target.value)}
            placeholder={ru ? 'Пароль этого устройства' : 'This device password'}
            className="ms-input text-sm"
          />
        )}
        {code && (
          <input
            type="text"
            data-testid="proof-code"
            autoComplete="one-time-code"
            value={second}
            onChange={(e) => setSecond(e.target.value)}
            placeholder={ru ? 'Код из приложения или резервный код' : 'Authenticator or recovery code'}
            className="ms-input text-sm font-mono"
          />
        )}
        <div className="flex gap-2 justify-end">
          <button type="button" className="ms-btn-secondary text-xs" onClick={() => onDone(null)}>
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button type="submit" className="ms-btn-primary text-xs" data-testid="proof-ok">
            {ru ? 'Подтвердить' : 'Confirm'}
          </button>
        </div>
      </form>
    </div>
  );
};

/**
 * Спрашивает то, что нужно узлу для опасного действия. `{}` — спрашивать нечего, `null` — человек отменил.
 * `always` — спросить, даже когда подтверждения выключены; `code: false` — только пароль.
 */
export async function askProof(opts: { always?: boolean; code?: boolean } = {}): Promise<Proof | null> {
  const status = await fetchSecurityStatus();
  if (!opts.always && status.confirm_dangerous === false) return {};
  const password = !!status.password_enabled;
  const code = opts.code !== false && !!status.totp_enabled;
  if (!password && !code) return {};
  return new Promise((resolve) => {
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    const done = (proof: Proof | null) => {
      root.unmount();
      host.remove();
      resolve(proof);
    };
    root.render(<ProofDialog password={password} code={code} onDone={done} />);
  });
}
