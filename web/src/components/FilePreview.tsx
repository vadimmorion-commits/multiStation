import React, { useState } from 'react';
import { createPortal } from 'react-dom';
import { useDeviceRole } from '../lib/deviceRole';
import { notifyError } from '../lib/notify';
import { useModal } from '../lib/useModal';
import { Icon } from './Icons';

/** Картинки, которые можно показать прямо в программе. */
export const isImageName = (name: string) => /\.(jpe?g|png|gif|webp|bmp)$/i.test(name);

type Bridge = { shareFiles?: (payload: string) => boolean | void };
const bridge = () => (window as unknown as { __dppMedia?: Bridge }).__dppMedia;

/**
 * Просмотр фото из чата и «Файлов» поверх всего окна: закрыть, скачать, поделиться.
 * Escape и кнопка «Назад» телефона (оболочка шлёт Escape, пока открыт role="dialog") закрывают его.
 */
export const FilePreview: React.FC<{
  /** Что показывать. */
  src: string;
  /** Адрес узла (`/api/…`), отдающий файл на сохранение. */
  downloadUrl: string;
  name: string;
  lang: 'ru' | 'en';
  onClose: () => void;
}> = ({ src, downloadUrl, name, lang, onClose }) => {
  const ru = lang === 'ru';
  const child = useDeviceRole().child;
  const modal = useModal(onClose, name);
  const [failed, setFailed] = useState(false);
  // Системное окно «Поделиться»: мост Android, иначе браузер, если умеет передавать файлы.
  const canShare =
    !child &&
    (typeof bridge()?.shareFiles === 'function' ||
      Boolean((navigator as Navigator).canShare?.({ files: [new File([''], 'a.jpg', { type: 'image/jpeg' })] })));

  const share = async () => {
    try {
      const native = bridge()?.shareFiles;
      if (native) {
        bridge()!.shareFiles!(JSON.stringify([{ title: name, url: downloadUrl }]));
        return;
      }
      const res = await fetch(src, { credentials: 'same-origin' });
      if (!res.ok) throw new Error(String(res.status));
      const blob = await res.blob();
      const ext = name.split('.').pop()?.toLowerCase() || 'jpeg';
      const type = blob.type.startsWith('image/') ? blob.type : `image/${ext === 'jpg' ? 'jpeg' : ext}`;
      await navigator.share({ files: [new File([blob], name, { type })] });
    } catch (e) {
      if ((e as Error)?.name !== 'AbortError') notifyError(e, 'load');
    }
  };

  // Окно лежит вне пузыря сообщения, но события React всё равно всплыли бы к нему (меню по долгому нажатию).
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();
  const button = 'ms-btn-secondary text-xs h-10 justify-center gap-1.5';

  return createPortal(
    <div
      {...modal}
      data-testid="file-preview"
      className="fixed inset-0 z-[70] bg-black/90 flex flex-col outline-none"
      style={{ paddingTop: 'env(safe-area-inset-top)', paddingBottom: 'env(safe-area-inset-bottom)' }}
      onClick={(e) => {
        e.stopPropagation();
        onClose();
      }}
      onContextMenu={stop}
      onPointerDown={stop}
      onTouchStart={stop}
      onTouchEnd={stop}
      onMouseDown={stop}
      onDoubleClick={stop}
    >
      <div className="px-3 py-2 text-xs text-white truncate">{name}</div>
      <div className="flex-1 min-h-0 flex items-center justify-center p-2">
        {failed ? (
          <span className="text-sm text-white text-center">
            {ru ? 'Этот файл пока не получен на это устройство' : 'This file is not on this device yet'}
          </span>
        ) : (
          <img
            src={src}
            alt={name}
            className="max-w-full max-h-full object-contain"
            onClick={stop}
            onError={() => setFailed(true)}
          />
        )}
      </div>
      <div className="flex flex-wrap items-center justify-center gap-2 p-3" onClick={stop}>
        <button type="button" className={button} onClick={onClose} data-autofocus>
          <Icon name="x" size={14} />
          {ru ? 'Закрыть' : 'Close'}
        </button>
        {!failed && (
          <a className={`${button} inline-flex items-center`} href={downloadUrl} download={name}>
            <Icon name="download" size={14} />
            {ru ? 'Скачать' : 'Download'}
          </a>
        )}
        {!failed && canShare && (
          <button type="button" className={button} onClick={() => void share()}>
            <Icon name="share" size={14} />
            {ru ? 'Поделиться' : 'Share'}
          </button>
        )}
      </div>
    </div>,
    document.body,
  );
};
