import React, { useRef } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';

type Props = Omit<React.InputHTMLAttributes<HTMLInputElement>, 'type' | 'onChange' | 'className'> & {
  lang: Lang;
  /** Выбранные файлы (пусто — выбор отменён). */
  onPick: (files: FileList | null) => void;
  /** Что уже выбрано: показывается рядом с кнопкой. */
  chosen?: string;
};

/** Выбор файла заметной кнопкой: родное поле мелкое, выглядит как текст и открывает окно не с любого места. */
export const FilePick: React.FC<Props> = ({ lang, onPick, chosen, disabled, ...input }) => {
  const ref = useRef<HTMLInputElement>(null);
  const t = (ru: string, en: string) => (lang === 'ru' ? ru : en);
  return (
    <div className="flex flex-wrap items-center gap-2">
      <button type="button" className="ms-btn-secondary text-xs disabled:opacity-50" disabled={disabled} onClick={() => ref.current?.click()}>
        <Icon name="folder" size={14} />
        <span>{t('Выбрать файл…', 'Choose a file…')}</span>
      </button>
      <span className="text-xs text-[var(--text-secondary)] break-all">{chosen || t('не выбран', 'none chosen')}</span>
      <input
        {...input}
        ref={ref}
        type="file"
        className="hidden"
        onChange={(e) => {
          onPick(e.target.files);
          // Сброс, чтобы тот же файл можно было выбрать ещё раз.
          e.target.value = '';
        }}
      />
    </div>
  );
};
