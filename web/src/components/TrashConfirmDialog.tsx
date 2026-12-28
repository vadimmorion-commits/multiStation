import React from 'react';
import { Lang } from '../types';

/** Подтверждение «в корзину»: общее для сетки медиатеки и проигрывателя видео. Ничего не удаляет само. */
export function TrashConfirmDialog({
  lang,
  count,
  days,
  onCancel,
  onConfirm,
  testId = 'trash-confirm-dialog',
}: {
  lang: Lang;
  count: number;
  days: number;
  onCancel: () => void;
  onConfirm: () => void;
  testId?: string;
}) {
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={lang === 'ru' ? `Переместить в корзину (${count})?` : `Move ${count} item(s) to trash?`}
      onClick={onCancel}
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-sm p-5 space-y-4 shadow-2xl"
        data-testid={testId}
      >
        <div className="space-y-1">
          <h3 className="text-sm font-semibold text-[var(--text-primary)]">
            {lang === 'ru'
              ? `Переместить в корзину (${count})?`
              : `Move ${count} item(s) to trash?`}
          </h3>
          <p className="text-xs text-[var(--text-secondary)]">
            {lang === 'ru'
              ? `Файлы будут убраны из списка и сохранены в 30-дневном карантине (${days} дн.).`
              : `Items will be removed from the view and kept in ${days}-day safety quarantine.`}
          </p>
        </div>
        <div className="flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="ms-btn-secondary text-xs"
          >
            {lang === 'ru' ? 'Отмена' : 'Cancel'}
          </button>
          <button
            type="button"
            data-testid={`${testId}-confirm`}
            onClick={onConfirm}
            className="px-3.5 py-2 rounded-lg bg-[var(--status-danger)] text-white text-xs font-semibold cursor-pointer"
          >
            {lang === 'ru' ? 'В корзину' : 'Move to trash'}
          </button>
        </div>
      </div>
    </div>
  );
}
