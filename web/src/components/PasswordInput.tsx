// Поле пароля с кнопкой «показать»: чтобы увидеть раскладку и регистр, не угадывая.
import React, { useState } from 'react';
import { Icon } from './Icons';

export const PasswordInput: React.FC<React.InputHTMLAttributes<HTMLInputElement> & { wrap?: string }> = ({ wrap = 'relative block w-full', className = '', ...props }) => {
  const [shown, setShown] = useState(false);
  // Язык интерфейса уже стоит на <html lang>.
  const ru = document.documentElement.lang !== 'en';
  const label = shown ? (ru ? 'Скрыть набранное' : 'Hide what was typed') : ru ? 'Показать набранное' : 'Show what was typed';
  return (
    <span className={wrap}>
      <input
        {...props}
        type={shown ? 'text' : 'password'}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        className={`${className} w-full !pr-11`}
      />
      <button
        type="button"
        onClick={() => setShown((v) => !v)}
        aria-label={label}
        aria-pressed={shown}
        title={label}
        className="absolute inset-y-0 right-0 w-11 flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
        data-testid="password-eye"
      >
        <Icon name={shown ? 'eye-off' : 'eye'} size={17} />
      </button>
    </span>
  );
};
