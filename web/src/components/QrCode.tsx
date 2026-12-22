import React, { useMemo } from 'react';
import { encodeQr, qrSvgPath } from '../lib/qr';

interface QrCodeProps {
  value: string;
  label: string;
  /** Максимальная сторона в px; на узких экранах картинка сжимается по ширине контейнера. */
  size?: number;
  testId?: string;
}

/**
 * QR-код как встроенный SVG (свой кодировщик, без библиотек).
 * Цвета фиксированы (чёрное на белом): для уверенного сканирования нужен контраст, не зависящий от темы.
 */
export const QrCode: React.FC<QrCodeProps> = ({ value, label, size = 208, testId }) => {
  const shape = useMemo(() => {
    try {
      return qrSvgPath(encodeQr(value));
    } catch {
      return null;
    }
  }, [value]);

  if (!shape) return null;
  return (
    <svg
      role="img"
      aria-label={label}
      data-testid={testId}
      viewBox={`0 0 ${shape.viewSize} ${shape.viewSize}`}
      shapeRendering="crispEdges"
      className="block w-full h-auto rounded-lg border border-[var(--border-hairline)]"
      style={{ maxWidth: size }}
    >
      <rect width={shape.viewSize} height={shape.viewSize} fill="#ffffff" />
      <path d={shape.d} fill="#000000" />
    </svg>
  );
};
