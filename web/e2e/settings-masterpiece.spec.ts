import { test, expect, Page } from '@playwright/test';
import { openBlock } from './settings-blocks';

// Экран настроек по макету (свёрнутые блоки, поиск, выбор темы) и уровень декора «Шедевр».

const KEY = 'multistation_dpp_settings_v1';
const THEMES = ['tech', 'botanical', 'slavic', 'celtic', 'runes', 'winter', 'march8', 'autumn', 'halloween', 'sea', 'christmas'];

/** Подписи тем в панели быстрого выбора, в порядке THEMES. */
const NAMES = ['Техно', 'Ботаника', 'Славянский', 'Кельтский', 'Руны', 'Зима', '8 марта', 'Осень', 'Хэллоуин', 'Море', 'Новый год'];

test.use({ viewport: { width: 1280, height: 800 } });

async function open(page: Page, settings: Record<string, unknown> = {}) {
  await page.addInitScript(
    ([key, patch]) => {
      if (!localStorage.getItem(key as string)) localStorage.setItem(key as string, JSON.stringify(patch));
    },
    [KEY, { ambientHolidayHints: false, ...settings }] as const,
  );
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

async function openSettings(page: Page, tab: string) {
  await page.getByRole('navigation', { name: 'Primary' }).last().getByRole('button', { name: 'Настройки' }).click();
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: tab, exact: true }).click();
}

const stage = (page: Page) => page.getByTestId('ambient-masterpiece');
const collectErrors = (page: Page) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  return errors;
};
const sideScroll = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

test('настройки: порядок вкладок, свёрнутые блоки, поиск открывает нужный, строка шрифта ведёт к шрифтам', async ({ page }) => {
  await open(page);
  await openSettings(page, 'Вид и темы');
  await expect(page.locator('main [data-scroll-tabs] button:not([data-scroll-arrow])')).toHaveText([
    'Звук и устройства', 'Видео', 'Вид и темы', 'Шрифты', 'Безопасность', 'Общие', 'Расширенные', 'О программе',
  ]);
  await expect(page.getByTestId('decor-accordion').locator('button[aria-expanded]')).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByTestId('ambient-settings')).toHaveCount(0);
  await expect(page.getByRole('group', { name: 'Оболочка для телефона' })).toHaveCount(0);

  await page.getByTestId('font-summary-link').click();
  await expect(page.locator('main [data-scroll-tabs] [data-active="true"]')).toHaveText('Шрифты');

  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Безопасность', exact: true }).click();
  const blocks = page.locator('main button[aria-expanded]');
  await expect(blocks).toHaveCount(8);
  for (const b of await blocks.all()) await expect(b).toHaveAttribute('aria-expanded', 'false');

  await page.getByTestId('settings-search-toggle').click();
  const search = page.getByTestId('settings-search-panel');
  await search.locator('input').fill('qqqq');
  await expect(search).toContainText('Ничего не найдено');
  await search.locator('input').fill('прокси');
  await search.locator('input').press('Enter');
  await expect(search).toHaveCount(0);
  await expect(page.getByTestId('proxy-unused-note')).toBeVisible();

  await page.getByTestId('settings-search-toggle').click();
  await search.locator('input').fill('гирлянда');
  await search.locator('[data-settings-result="decor"]').click();
  await expect(page.getByTestId('ambient-settings')).toBeVisible();
  await page.getByTestId('settings-search-toggle').click();
  await search.locator('input').press('Escape');
  await expect(search).toHaveCount(0);
});

test('темы: светлые и тёмные на одном месте, открыта группа текущей темы', async ({ page }) => {
  await open(page);
  await openSettings(page, 'Вид и темы');
  const card = page.getByTestId('theme-picker-card');
  await expect(card.getByTestId('theme-tab-dark')).toHaveAttribute('aria-pressed', 'true');
  await expect(card.locator('[data-theme-option]')).toHaveCount(6);
  const dark = await card.locator('[data-theme-option][aria-pressed="true"]').getAttribute('data-theme-option');
  await card.getByTestId('theme-tab-light').click();
  await expect(card.locator('[data-theme-option]')).toHaveCount(6);
  await expect(card.locator('[data-theme-option][aria-pressed="true"]')).toHaveCount(0);
  await card.locator('[data-theme-option]').first().click();
  await expect(card.locator('[data-theme-option]').first()).toHaveAttribute('aria-pressed', 'true');
  await expect(card.locator(`[data-theme-option="${dark}"]`)).toHaveCount(0);
  await expect(page.locator('[data-tone-option="rich"]')).toHaveText('Контрастный');
});

test('настройки на телефоне: все вкладки с развёрнутыми блоками без боковой прокрутки', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page, { mobileUiShell: 'classic', ambientStyle: 'ornament', ambientTheme: 'christmas' });
  await page.locator('header button[aria-label="Menu"]').click();
  await page.getByRole('navigation', { name: 'Primary' }).last().getByRole('button', { name: 'Настройки' }).click();
  const tabs = page.locator('main [data-scroll-tabs] button:not([data-scroll-arrow])');
  for (let i = 0; i < 8; i++) {
    await tabs.nth(i).click();
    const closed = page.locator('main button[aria-expanded="false"]');
    while (await closed.count()) await closed.first().click();
    await page.waitForTimeout(300);
    expect(await sideScroll(page), String(await tabs.nth(i).textContent())).toBeLessThanOrEqual(0);
  }
});

test('«Шедевр»: грузится только выбранная сцена, без него его код не загружается', async ({ page }) => {
  const loaded: string[] = [];
  page.on('request', (r) => loaded.push(r.url().split('/').pop()!));
  await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'sea' });
  await expect(page.getByTestId('ambient-decor')).toHaveCount(1);
  expect(loaded.filter((n) => /^(MasterpieceStage|sea|halloween)-/.test(n))).toEqual([]);
  await openSettings(page, 'Вид и темы');
  await openBlock(page, 'decor-accordion');
  await page.locator('[data-ambient-style-option="masterpiece"]').click();
  await expect(stage(page)).toHaveAttribute('data-scene', 'sea');
  const scenes = loaded.filter((n) => new RegExp(`^(${THEMES.join('|')})-.*\\.js$`).test(n));
  expect(scenes.map((n) => n.split('-')[0])).toEqual(['sea']);
});

test('«Шедевр», все 11 сцен: настроения, действия и горячие точки без ошибок, нажатия не перехватываются', async ({ page }) => {
  test.setTimeout(180_000);
  const errors = collectErrors(page);
  await open(page, { ambientStyle: 'masterpiece', ambientTheme: 'tech', ambientMotion: 'interactive', ambientPanelEnabled: true });
  await page.getByTestId('ambient-panel-toggle').click();
  const panel = page.getByTestId('ambient-panel');
  for (const [i, theme] of THEMES.entries()) {
    await panel.locator('button[aria-pressed]', { hasText: NAMES[i] }).first().click();
    await expect(stage(page), theme).toHaveAttribute('data-scene', theme);
    const controls = panel.getByTestId('ambient-scene-controls');
    await expect(controls.locator('button')).not.toHaveCount(0);
    for (const b of await controls.locator('button').all()) await b.click();
    await page.mouse.move(200 + i * 40, 300);
    // каждая горячая точка сцены, как при нажатии по пустому месту над ней
    const spots = await stage(page).evaluate((root) => {
      const all = root.querySelectorAll('[data-hotspot]');
      all.forEach((el) => el.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: 600, clientY: 500 })));
      return all.length;
    });
    expect(spots, theme).toBeGreaterThan(0);
    await page.waitForTimeout(400);
    const found = await page.getByTestId('ambient-decor').evaluate((root) => ({
      catching: Array.from(root.querySelectorAll('.ms-masterpiece, .ms-masterpiece *')).filter((e) => getComputedStyle(e).pointerEvents !== 'none').length,
      focusable: root.querySelectorAll('button, a, input, [tabindex]').length,
    }));
    expect(found, theme).toEqual({ catching: 0, focusable: 0 });
    expect(await sideScroll(page), theme).toBeLessThanOrEqual(0);
    expect(errors, theme).toEqual([]);
  }
});

test('«Шедевр»: нажатие по пустому месту над горячей точкой отвечает, кнопка под ней важнее', async ({ page }) => {
  await open(page, { ambientStyle: 'masterpiece', ambientTheme: 'halloween', ambientMotion: 'gentle' });
  await expect(stage(page)).toHaveAttribute('data-scene', 'halloween');
  const points = await stage(page).evaluate((root) =>
    Array.from(root.querySelectorAll('[data-hotspot]'))
      .map((el) => el.getBoundingClientRect())
      .filter((r) => r.width > 0 && r.bottom < innerHeight && r.right < innerWidth)
      .map((r) => ({ x: r.x + r.width / 2, y: r.y + r.height / 2 })),
  );
  expect(points.length).toBeGreaterThan(0);
  const start = await stage(page).getAttribute('data-mood');

  // кнопка под точкой получает нажатие, сцена на него не отвечает
  for (const p of points) {
    await page.evaluate(({ x, y }) => {
      const b = document.createElement('button');
      b.id = 'under';
      b.style.cssText = `position:fixed;left:${x - 6}px;top:${y - 6}px;width:12px;height:12px;z-index:1`;
      b.onclick = () => (b.dataset.clicked = 'yes');
      document.body.append(b);
    }, p);
    await page.mouse.click(p.x, p.y);
    await expect(page.locator('#under')).toHaveAttribute('data-clicked', 'yes');
    await page.locator('#under').evaluate((e) => e.remove());
  }
  await expect(stage(page)).toHaveAttribute('data-mood', start!);

  // без кнопки: одна из точек (тыква) меняет настроение сцены. Что под точкой на странице, зависит от её содержимого,
  // поэтому пустое место делается накрывающим слоем без кнопок
  await page.evaluate(() => {
    const empty = document.createElement('div');
    empty.style.cssText = 'position:fixed;inset:0;z-index:2147483647';
    document.body.append(empty);
  });
  let changed = false;
  for (const p of points) {
    await page.mouse.click(p.x, p.y);
    await page.waitForTimeout(150);
    if ((await stage(page).getAttribute('data-mood')) !== start) {
      changed = true;
      break;
    }
  }
  expect(changed).toBe(true);
});

test('«Шедевр»: статика, «меньше движения» и 0 % количества обходятся без холстов', async ({ page }) => {
  await open(page, { ambientStyle: 'masterpiece', ambientTheme: 'autumn', ambientMotion: 'static' });
  await expect(stage(page)).toHaveAttribute('data-scene', 'autumn');
  await expect(stage(page).locator('canvas')).toHaveCount(0);
  await expect(stage(page).locator('svg').first()).toBeAttached();
  const running = () => page.getByTestId('ambient-decor').evaluate((e) => e.getAnimations({ subtree: true }).filter((a) => a.playState === 'running').length);
  expect(await running()).toBe(0);

  const set = async (patch: Record<string, unknown>) => {
    await page.evaluate(([k, p]) => localStorage.setItem(k as string, JSON.stringify({ ...JSON.parse(localStorage.getItem(k as string)!), ...(p as object) })), [KEY, patch] as const);
    await page.reload();
    await expect(stage(page)).toHaveAttribute('data-scene', 'autumn');
  };
  await set({ ambientMotion: 'gentle', ambientDensity: 0 });
  await expect(stage(page).locator('canvas')).toHaveCount(0);
  await set({ ambientDensity: 1 });
  await expect(stage(page).locator('canvas')).toHaveCount(2);

  await page.emulateMedia({ reducedMotion: 'reduce' });
  await expect(stage(page).locator('canvas')).toHaveCount(0);
  await expect.poll(running).toBe(0);
});

test('«Шедевр», все 11 сцен в «Статике»: ни холстов, ни идущих анимаций', async ({ page }) => {
  test.setTimeout(120_000);
  const errors = collectErrors(page);
  await open(page, { ambientStyle: 'masterpiece', ambientTheme: 'tech', ambientMotion: 'static', ambientPanelEnabled: true });
  await page.getByTestId('ambient-panel-toggle').click();
  const panel = page.getByTestId('ambient-panel');
  for (const [i, theme] of THEMES.entries()) {
    await panel.locator('button[aria-pressed]', { hasText: NAMES[i] }).first().click();
    await expect(stage(page), theme).toHaveAttribute('data-scene', theme);
    await expect(stage(page).locator('canvas'), theme).toHaveCount(0);
    await expect(panel.getByTestId('ambient-scene-controls').locator('button:disabled'), theme).not.toHaveCount(0);
    await expect
      .poll(() => page.getByTestId('ambient-decor').evaluate((e) => e.getAnimations({ subtree: true }).filter((a) => a.playState === 'running').length), theme)
      .toBe(0);
    expect(errors, theme).toEqual([]);
  }
});

test('«Шедевр»: 30 кадров вдвое реже 60, при скрытом окне и в фоторамке кадров нет', async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { __frames: number };
    w.__frames = 0;
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      // один холст на кадр: тот, что летает над карточками
      if (this.canvas.closest('.ms-masterpiece') && this.canvas.className.includes('lg:z-')) w.__frames += 1;
      return clear.apply(this, a);
    };
  });
  const frames = async (ms: number) => {
    const read = () => page.evaluate(() => (window as unknown as { __frames: number }).__frames);
    const before = await read();
    await page.waitForTimeout(ms);
    return (await read()) - before;
  };
  await open(page, { ambientStyle: 'masterpiece', ambientTheme: 'halloween', ambientMotion: 'gentle', ambientFps: 60 });
  await expect(stage(page)).toHaveAttribute('data-scene', 'halloween');
  const fast = await frames(2000);
  expect(fast).toBeGreaterThan(8);
  expect(fast).toBeLessThanOrEqual(135);

  const setHidden = (hidden: boolean) =>
    page.evaluate((h) => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => h });
      document.dispatchEvent(new Event('visibilitychange'));
    }, hidden);
  await setHidden(true);
  await expect(page.getByTestId('ambient-decor')).toHaveAttribute('data-suspended', 'true');
  expect(await frames(700)).toBe(0);
  await setHidden(false);
  await expect.poll(() => frames(300)).toBeGreaterThan(0);

  await openSettings(page, 'Вид и темы');
  await openBlock(page, 'decor-accordion');
  await page.locator('[data-ambient-fps-option="30"]').click();
  await page.waitForTimeout(300);
  expect(await frames(2000)).toBeLessThanOrEqual(68);

  await page.getByRole('button', { name: 'Медиа', exact: true }).first().click();
  await page.locator('main [data-scroll-tabs]').getByText('Фото', { exact: true }).click();
  await page.getByRole('button', { name: /Фоторамка/ }).first().click();
  await expect(page.getByTestId('ambient-decor')).toHaveAttribute('data-paused', 'true');
  await page.waitForTimeout(200);
  expect(await frames(700)).toBe(0);
});
