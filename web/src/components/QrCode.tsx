import React, { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { encodeQr, qrSvgPath } from '../lib/qr';
import { useModal } from '../lib/useModal';
import { Icon } from './Icons';
import type { Lang } from '../types';

interface QrCodeProps {
  value: string;
  label: string;
  lang?: Lang;
  /** Верхняя граница стороны в px (по умолчанию 480). */
  size?: number;
  testId?: string;
  /** `null` — без подписи (по умолчанию она про QR семьи). */
  note?: null;
}

/** Желаемая сторона QR на широком экране: крупные модули читаются с экрана на расстоянии. */
const MIN_WIDE_PX = 320;

/**
 * Целочисленный масштаб модуля: каждая клетка занимает целое число пикселей, поэтому края чёткие.
 * Если из-за округления теряется больше 10% доступной ширины (узкий экран), заполняем ширину целиком.
 */
export function pickQrPixels(avail: number, viewSize: number): { px: number; integer: boolean } {
  const a = Math.max(1, Math.floor(avail));
  const scale = Math.floor(a / viewSize);
  if (scale < 1) return { px: a, integer: false };
  const px = scale * viewSize;
  if (a - px > a * 0.1) return { px: a, integer: false };
  return { px, integer: true };
}

const QrSvg: React.FC<{
  shape: { d: string; viewSize: number };
  px: number;
  label: string;
  testId?: string;
}> = ({ shape, px, label, testId }) => (
  <svg
    role="img"
    aria-label={label}
    data-testid={testId}
    width={px}
    height={px}
    viewBox={`0 0 ${shape.viewSize} ${shape.viewSize}`}
    shapeRendering="crispEdges"
    style={{ width: px, height: px, shapeRendering: 'crispEdges', imageRendering: 'pixelated' }}
    className="block rounded-lg border border-[var(--border-hairline)] max-w-full"
  >
    <rect width={shape.viewSize} height={shape.viewSize} fill="#ffffff" />
    <path d={shape.d} fill="#000000" />
  </svg>
);

const QrZoomDialog: React.FC<{
  shape: { d: string; viewSize: number };
  label: string;
  closeLabel: string;
  onClose: () => void;
}> = ({ shape, label, closeLabel, onClose }) => {
  const modal = useModal(onClose, label);
  const [box, setBox] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  useLayoutEffect(() => {
    const onResize = () => setBox({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  const avail = Math.min(box.w - 32, box.h - 150, 900);
  const { px } = pickQrPixels(avail, shape.viewSize);
  return (
    <div
      {...modal}
      data-testid="qr-zoom-dialog"
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4 outline-none"
    >
      <div onClick={(e) => e.stopPropagation()} className="flex flex-col items-center gap-3">
        <div className="p-2 rounded-xl bg-white">
          <QrSvg shape={shape} px={px} label={label} testId="qr-zoom" />
        </div>
        <button type="button" data-autofocus data-testid="qr-zoom-close" onClick={onClose} className="ms-btn-secondary text-xs">
          {closeLabel}
        </button>
      </div>
    </div>
  );
};

/**
 * QR-код как встроенный SVG (свой кодировщик, без библиотек).
 * Цвета фиксированы (чёрное на белом): для уверенного сканирования нужен контраст, не зависящий от темы.
 * Размер подбирается по ширине контейнера с целым числом пикселей на модуль; есть полноэкранный просмотр.
 */
export const QrCode: React.FC<QrCodeProps> = ({ value, label, lang = 'ru', size = 480, testId, note }) => {
  const ru = lang === 'ru';
  const shape = useMemo(() => {
    try {
      return qrSvgPath(encodeQr(value));
    } catch {
      return null;
    }
  }, [value]);

  const wrapRef = useRef<HTMLDivElement | null>(null);
  const [avail, setAvail] = useState(MIN_WIDE_PX);
  const [zoom, setZoom] = useState(false);

  useLayoutEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const measure = () => setAvail(Math.min(size, el.clientWidth || MIN_WIDE_PX));
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [size, shape]);

  if (!shape) return null;
  const { px } = pickQrPixels(avail, shape.viewSize);
  return (
    <div ref={wrapRef} className="w-full space-y-2 flex flex-col items-center">
      <QrSvg shape={shape} px={px} label={label} testId={testId} />
      <button type="button" data-testid="qr-zoom-open" onClick={() => setZoom(true)} className="ms-btn-secondary text-xs">
        <Icon name="maximize" size={14} />
        <span>{ru ? 'Увеличить' : 'Enlarge'}</span>
      </button>
      {note !== null && (
      <p className="text-[11px] text-center text-[var(--text-muted)] leading-snug" data-testid="qr-note">
        {ru
          ? 'Приложение на Android пока сканирует только коды контактов (dppc2.). QR семьи отсканируйте штатной камерой телефона, скопируйте код и вставьте его в «Войти в существующую семью».'
          : 'The Android app currently scans contact codes (dppc2.) only. Scan the family QR with the phone camera, copy the code and paste it into “Join an existing family”.'}
      </p>
      )}
      {zoom && <QrZoomDialog shape={shape} label={label} closeLabel={ru ? 'Закрыть' : 'Close'} onClose={() => setZoom(false)} />}
    </div>
  );
};
