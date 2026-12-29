import { test, expect, Page } from '@playwright/test';

// Выбор шрифта и размера интерфейса: встроенные шрифты с узла, 125–175 % без обрезанных подписей на 360 px,
// простой вид, подсказка при первом запуске.

const KEY = 'multistation_dpp_settings_v1';
const SMALL = { width: 360, height: 740 };
const DESK = { width: 1280, height: 800 };
const FONTS: [string, string][] = [
  ['inter', 'MS Inter'],
  ['roboto', 'MS Roboto'],
  ['pt-sans', 'MS PT Sans'],
  ['nunito', 'MS Nunito'],
  ['montserrat', 'MS Montserrat'],
  ['ibm-plex-sans', 'MS IBM Plex Sans'],
  ['pt-serif', 'MS PT Serif'],
  ['lora', 'MS Lora'],
  ['merriweather', 'MS Merriweather'],
  ['comfortaa', 'MS Comfortaa'],
  ['jetbrains-mono', 'MS JetBrains Mono'],
];

async function open(page: Page, size: { width: number; height: number }, settings?: Record<string, unknown>) {
  await page.setViewportSize(size);
  // на телефоне кнопок окна Windows (трей, выключение) нет
  if (size.width < 640) await page.route('**/api/app/tray', (r) => r.fulfill({ json: { supported: false, in_tray: false } }));
  if (settings) {
    await page.addInitScript(
      ([k, v]) => {
        if (!sessionStorage.getItem('seeded')) {
          localStorage.setItem(k, v);
          sessionStorage.setItem('seeded', '1');
        }
      },
      [KEY, JSON.stringify(settings)],
    );
  }
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

const stored = (page: Page) => page.evaluate((k) => JSON.parse(localStorage.getItem(k) || '{}'), KEY);

/** Что торчит за край экрана или обрезано без возможности прокрутить. */
const problems = (page: Page) =>
  page.evaluate(() => {
    const out: string[] = [];
    const width = document.documentElement.clientWidth;
    const root = document.querySelector('.ms-app-root')!;
    for (const el of Array.from(root.querySelectorAll<HTMLElement>('*'))) {
      const own = Array.from(el.childNodes).some((n) => n.nodeType === 3 && n.textContent!.trim());
      const control = el.matches('button, input, select, textarea');
      if (!own && !control) continue;
      const r = el.getBoundingClientRect();
      const s = getComputedStyle(el);
      if (r.width <= 1 || r.height <= 1 || s.visibility === 'hidden' || el.closest('.sr-only, [aria-hidden="true"]')) continue;
      let scrolls = false;
      for (let p = el.parentElement; p && p !== root; p = p.parentElement) {
        const o = getComputedStyle(p).overflowX;
        if (o === 'auto' || o === 'scroll') scrolls = true;
      }
      const label = `${el.tagName.toLowerCase()} «${(el.textContent || el.getAttribute('aria-label') || '').trim().slice(0, 40)}»`;
      if (!scrolls && (r.right > width + 1 || r.left < -1)) out.push(`за краем ${Math.round(r.left)}..${Math.round(r.right)}: ${label}`);
      // название раздела в шапке и подписи с многоточием по замыслу не считаются
      if (own && s.overflowX === 'hidden' && s.textOverflow !== 'ellipsis' && el.scrollWidth > el.clientWidth + 1)
        out.push(`обрезано ${el.clientWidth}<${el.scrollWidth}: ${label}`);
    }
    return out;
  });

async function walk(page: Page, visit: (name: string) => Promise<void>) {
  const menu = page.getByRole('button', { name: 'Menu', exact: true });
  const items = () => page.locator('nav[aria-label="Primary"]:visible button');
  if (await menu.isVisible()) await menu.click();
  const count = await items().count();
  expect(count).toBeGreaterThan(8);
  for (let i = 0; i < count; i++) {
    if (i > 0 && (await menu.isVisible())) await menu.click();
    const name = (await items().nth(i).textContent())!.trim();
    await items().nth(i).click();
    await page.waitForTimeout(250);
    await visit(name);
  }
}

test('встроенные шрифты отдаются узлом (woff2 и тексты лицензий) и применяются без нарушений CSP', async ({ page }) => {
  const errors: string[] = [];
  page.on('console', (m) => {
    if (/content security policy|refused to|decode downloaded font|OTS parsing/i.test(m.text())) errors.push(m.text());
  });
  await open(page, DESK);
  const file = await page.request.get(new URL('/fonts/inter/inter-cyrillic-400-normal.woff2', page.url()).href);
  expect(file.headers()['content-type']).toBe('font/woff2');
  expect((await file.body()).subarray(0, 4).toString()).toBe('wOF2');
  const licenses = await page.request.get(new URL('/fonts/LICENSES.txt', page.url()).href);
  expect(licenses.headers()['content-type']).toContain('text/plain');
  expect(await licenses.text()).toContain('SIL OPEN FONT LICENSE');

  await page.locator('aside').getByRole('button', { name: 'Настройки' }).click();
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Шрифты' }).click();
  for (const [id, family] of FONTS) {
    await page.getByTestId(`font-option-${id}`).click();
    await expect(page.locator('html')).toHaveAttribute('data-font', id);
    expect(await page.evaluate(() => getComputedStyle(document.body).fontFamily)).toContain(family);
    const loaded = await page.evaluate(async (f) => {
      const faces = await document.fonts.load(`400 16px "${f}"`, 'Їжак і єнот, ґудзик Qq');
      return faces.map((x) => x.status);
    }, family);
    expect(loaded, family).toEqual(['loaded', 'loaded']);
  }
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-font', 'jetbrains-mono');
  expect(errors).toEqual([]);
});

test('прежние значения шрифта и масштаба сохраняют вид', async ({ page }) => {
  await open(page, DESK, { fontFamily: 'serif', scale: 'compact' });
  await expect(page.locator('html')).toHaveAttribute('data-font', 'pt-serif');
  await expect(page.locator('html')).toHaveAttribute('data-ui-scale', '100');
  expect(await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))).toBeCloseTo(13.5, 1);
});

test('мелкие подписи в px и значки растут вместе с размером', async ({ page }) => {
  const sizes = () =>
    page.evaluate(() => {
      const label = document.querySelector('aside nav [class*="text-[11px]"]')!;
      const icon = document.querySelector('aside nav button svg')!;
      return [parseFloat(getComputedStyle(label).fontSize), icon.getBoundingClientRect().width];
    });
  await open(page, DESK);
  const before = await sizes();
  expect(before[0]).toBe(11);
  await page.locator('aside').getByRole('button', { name: 'Настройки' }).click();
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Шрифты' }).click();
  await page.getByTestId('ui-scale-175').click();
  const after = await sizes();
  expect(after[0]).toBeGreaterThan(18);
  expect(after[1]).toBeGreaterThan(before[1] * 1.3);
});

for (const [scale, simple] of [
  [125, 'auto'],
  [150, 'auto'],
  [175, 'auto'],
  [175, 'off'],
] as const) {
  test(`360 px, ${scale} %, простой вид ${simple}: все разделы и вкладки настроек без обрезанного`, async ({ page }) => {
    test.setTimeout(120_000);
    await open(page, SMALL, { uiScale: scale, scale: 'large', simpleViewOverride: simple, mobileUiShell: 'classic' });
    const bad: string[] = [];
    const check = async (where: string) => (await problems(page)).forEach((p) => bad.push(`${where}: ${p}`));
    await walk(page, async (name) => {
      await check(name);
      if (name.startsWith('Настройки')) {
        const tabs = page.locator('main [data-scroll-tabs] button:not([data-scroll-arrow])');
        for (let i = 0; i < (await tabs.count()); i++) {
          await tabs.nth(i).click();
          await page.waitForTimeout(150);
          await check(`настройки, вкладка ${i + 1}`);
          // свёрнутые блоки тоже должны помещаться по ширине
          const heads = page.locator('main section > button[aria-expanded]');
          for (let j = 0; j < (await heads.count()); j++) {
            if ((await heads.nth(j).getAttribute('aria-expanded')) === 'true') continue;
            await heads.nth(j).click();
            await page.waitForTimeout(150);
            await check(`настройки, вкладка ${i + 1}, блок ${j + 1}`);
          }
        }
      }
    });
    expect(bad).toEqual([]);
  });
}

test('1280 px, 175 %: все разделы без обрезанного, три оболочки', async ({ page }) => {
  test.setTimeout(120_000);
  await open(page, DESK, { uiScale: 175, scale: 'large' });
  const bad: string[] = [];
  await walk(page, async (name) => (await problems(page)).forEach((p) => bad.push(`${name}: ${p}`)));
  for (const uiShell of ['dock', 'launcher']) {
    await page.evaluate(
      ([k, v]) => localStorage.setItem(k, JSON.stringify({ ...JSON.parse(localStorage.getItem(k)!), uiShell: v })),
      [KEY, uiShell],
    );
    await page.reload();
    await page.waitForLoadState('networkidle');
    (await problems(page)).forEach((p) => bad.push(`${uiShell}: ${p}`));
  }
  expect(bad).toEqual([]);
});

test('простой вид на телефоне: шапка собрана в «Ещё», «Назад» закрывает меню, выключается вручную', async ({ page }) => {
  await open(page, SMALL, { uiScale: 150, scale: 'large', mobileUiShell: 'classic' });
  await expect(page.locator('html')).toHaveAttribute('data-simple-view', 'true');
  await expect(page.getByRole('button', { name: 'Уведомления' })).toBeHidden();
  await page.getByTestId('header-more-btn').click();
  await expect(page.getByTestId('header-more-menu')).toContainText('Уведомления');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('header-more-menu')).toHaveCount(0);
  await page.getByTestId('header-more-btn').click();
  await page.getByTestId('header-more-menu').getByRole('button', { name: 'Настройки' }).click();
  await expect(page.getByTestId('header-more-menu')).toHaveCount(0);
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Шрифты' }).click();
  await page.getByTestId('simple-view-toggle').click();
  await expect(page.locator('html')).toHaveAttribute('data-simple-view', 'false');
  await expect(page.getByTestId('header-more-btn')).toHaveCount(0);
  expect((await stored(page)).simpleViewOverride).toBe('off');
});

test.describe('первый запуск', () => {
  test.use({ storageState: { cookies: [], origins: [] } });

  test('подсказка о размере: выбор действует сразу, после «Готово» не возвращается', async ({ page }) => {
    await open(page, SMALL);
    const prompt = page.getByTestId('first-run-scale-prompt');
    await expect(prompt).toBeVisible();
    await prompt.getByRole('button', { name: /125 %/ }).click();
    await expect(page.locator('html')).toHaveAttribute('data-ui-scale', '125');
    await page.getByTestId('first-run-scale-done').click();
    await expect(prompt).toHaveCount(0);
    await page.reload();
    await page.waitForLoadState('networkidle');
    await expect(prompt).toHaveCount(0);
  });
});
