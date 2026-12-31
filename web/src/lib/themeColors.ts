// Цвета текущей темы для родных экранов Android («Рекомендации по месту»): сплошные, в виде #rrggbb.
export function themeColors(): string {
  const root = document.documentElement;
  const css = getComputedStyle(root);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 1;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) return '';
  const base = css.getPropertyValue('--bg-canvas').trim();
  // Полупрозрачный цвет (рамки, мягкие заливки) сводится с фоном темы.
  const solid = (name: string) => {
    ctx.fillStyle = base || '#000000';
    ctx.fillRect(0, 0, 1, 1);
    ctx.fillStyle = css.getPropertyValue(name).trim() || base || '#000000';
    ctx.fillRect(0, 0, 1, 1);
    const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data;
    return '#' + [r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('');
  };
  return JSON.stringify({
    bg: solid('--bg-canvas'),
    surface: solid('--bg-surface'),
    subtle: solid('--bg-subtle'),
    text: solid('--text-primary'),
    muted: solid('--text-muted'),
    border: solid('--border-hairline'),
    accent: solid('--accent'),
    accentText: solid('--accent-ink'),
    warn: solid('--status-warn'),
    danger: solid('--status-danger'),
    isLight: root.getAttribute('data-mode') === 'light',
  });
}
