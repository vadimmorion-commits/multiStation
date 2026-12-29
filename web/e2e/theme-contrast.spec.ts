import { test, expect } from '@playwright/test';

// Контраст по токенам CSS для ВСЕХ тем приложения (WCAG AA, текст >= 4.5): статусные плашки ok/warn/danger
// (цвет токена на подложке --status-*-soft, наложенной на реальные фоны карточек) и --text-muted на всех фонах.
// Список тем берётся из самой таблицы стилей, поэтому новая тема не проскочит мимо проверки.
// Тема переключается атрибутом data-theme на <html>, значения читаются через getComputedStyle.

test('контраст токенов: статусы и text-muted во всех темах >= 4.5', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const { themes, rows } = await page.evaluate(() => {
    type C = [number, number, number, number];
    const parse = (raw: string): C => {
      const s = raw.trim();
      let m = s.match(/^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i); // #rgb, #rgba, #rrggbb, #rrggbbaa
      if (m) {
        let h = m[1];
        if (h.length <= 4) h = h.replace(/./g, (x) => x + x);
        const ch = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
        return [...ch, h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1] as C;
      }
      m = s.match(/^rgba?\(([^)]+)\)$/);
      if (!m) throw new Error('Не удалось разобрать цвет токена: ' + raw);
      const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number);
      return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1];
    };
    const over = (t: C, u: C): C => [0, 1, 2].map((i) => t[i] * t[3] + u[i] * (1 - t[3])).concat(1) as C;
    const lum = (c: C) => {
      const f = (v: number) => {
        const x = v / 255;
        return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
      };
      return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
    };
    const ratio = (a: C, b: C) => (Math.max(lum(a), lum(b)) + 0.05) / (Math.min(lum(a), lum(b)) + 0.05);

    const ids = new Set<string>(['dark-obsidian']); // тема по умолчанию живёт в :root
    for (const sheet of Array.from(document.styleSheets)) {
      for (const rule of Array.from(sheet.cssRules)) {
        const m = rule instanceof CSSStyleRule ? rule.selectorText.match(/^\[data-theme="([^"]+)"\]$/) : null;
        if (m) ids.add(m[1]);
      }
    }
    const html = document.documentElement;
    const out: { theme: string; what: string; bg: string; ratio: number }[] = [];
    const cards = ['--bg-canvas', '--bg-surface', '--bg-elevated', '--bg-subtle', '--bg-input'];
    // и каждый «тон гаммы»: мягкий, средний, насыщенный
    for (const [theme, tone] of [...ids].flatMap((t) => ['soft', 'balanced', 'rich'].map((n) => [t, n]))) {
      html.setAttribute('data-theme', theme);
      html.setAttribute('data-mode', theme.startsWith('light') ? 'light' : 'dark');
      html.setAttribute('data-tone', tone);
      const cs = getComputedStyle(html);
      const tok = (n: string) => {
        const v = cs.getPropertyValue(n);
        if (!v.trim()) throw new Error(`${theme}: нет токена ${n}`);
        return parse(v);
      };
      for (const s of ['ok', 'warn', 'danger']) {
        const fg = tok(`--status-${s}`);
        const soft = tok(`--status-${s}-soft`);
        for (const c of cards) out.push({ theme: `${theme}/${tone}`, what: `status-${s} на плашке`, bg: c, ratio: ratio(fg, over(soft, tok(c))) });
        for (const c of ['--bg-surface', '--bg-elevated', '--bg-subtle']) out.push({ theme: `${theme}/${tone}`, what: `status-${s} без плашки`, bg: c, ratio: ratio(fg, tok(c)) });
      }
      const mu = tok('--text-muted');
      const act = tok('--bg-active');
      for (const c of [...cards, '--bg-sidebar']) out.push({ theme: `${theme}/${tone}`, what: 'text-muted', bg: c, ratio: ratio(mu, tok(c)) });
      for (const c of ['--bg-surface', '--bg-elevated', '--bg-subtle']) out.push({ theme: `${theme}/${tone}`, what: 'text-muted', bg: `--bg-active на ${c}`, ratio: ratio(mu, over(act, tok(c))) });
    }
    html.setAttribute('data-tone', 'balanced');
    // Акцент «в тон декора»: надпись на главной кнопке, обычной и под указателем.
    const decors = ['tech', 'botanical', 'slavic', 'celtic', 'runes', 'winter', 'march8', 'autumn', 'halloween', 'sea', 'christmas'];
    for (const mode of ['dark', 'light']) {
      html.setAttribute('data-mode', mode);
      html.setAttribute('data-theme', mode === 'dark' ? 'dark-obsidian' : 'light-meadow');
      for (const d of decors) {
        html.setAttribute('data-decor-accent', d);
        const cs = getComputedStyle(html);
        const ink = parse(cs.getPropertyValue('--accent-ink'));
        for (const bg of ['--accent', '--accent-hover'])
          out.push({ theme: `декор ${d} (${mode})`, what: 'надпись на кнопке', bg, ratio: ratio(ink, parse(cs.getPropertyValue(bg))) });
      }
    }
    return { themes: [...ids], rows: out };
  });

  expect(themes.length).toBeGreaterThanOrEqual(12);
  const bad = rows.filter((r) => r.ratio < 4.5).map((r) => `${r.theme}: ${r.what} на ${r.bg} = ${r.ratio.toFixed(2)}`);
  expect(bad, bad.join('\n')).toEqual([]);
});
