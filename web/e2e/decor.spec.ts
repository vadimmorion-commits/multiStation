import { test, expect, Page } from '@playwright/test';

// Декор фона: по умолчанию выключен и не загружается, настройки сохраняются, рисунки никогда не перехватывают нажатия
// и прокрутку, движение останавливается, когда на него не смотрят.

const KEY = 'multistation_dpp_settings_v1';
const THEMES = ['tech', 'botanical', 'slavic', 'celtic', 'runes', 'winter', 'march8', 'autumn', 'halloween', 'sea', 'christmas'];
const STYLES = ['engraving', 'ornament', 'atmosphere', 'masterpiece'];

test.use({ viewport: { width: 1280, height: 800 } });

/** Открывает приложение с заданными настройками декора; подсказка о празднике не мешает. */
async function open(page: Page, settings: Record<string, unknown> = {}) {
  await page.addInitScript(
    ([key, patch]) => {
      if (!localStorage.getItem(key as string)) localStorage.setItem(key as string, JSON.stringify(patch));
    },
    [KEY, { ambientMotion: 'gentle', ambientHolidayHints: false, ...settings }] as const,
  );
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

const decor = (page: Page) => page.getByTestId('ambient-decor');
const garland = (page: Page) => page.locator('[data-garland-mode]').first();

async function openAppearance(page: Page) {
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: 'Вид и темы' }).click();
  // блок декора по умолчанию свёрнут
  await page.getByTestId('decor-accordion').locator('button[aria-expanded="false"]').click();
  return page.getByTestId('ambient-settings');
}

test('по умолчанию декор выключен и его код не загружается', async ({ page }) => {
  const loaded: string[] = [];
  page.on('request', (r) => loaded.push(r.url()));
  await open(page);
  await expect(page.locator('html')).toHaveAttribute('data-ambient-active', 'false');
  await expect(decor(page)).toHaveCount(0);
  await expect(page.getByTestId('ambient-panel-toggle')).toHaveCount(0);
  expect(loaded.filter((u) => /Ambient(DecorLayer|Panel)/.test(u))).toEqual([]);
});

test('настройки: тема, стиль, движение и режим гирлянды применяются сразу и сохраняются', async ({ page }) => {
  await open(page);
  const box = await openAppearance(page);
  await box.locator('[data-ambient-theme-option="christmas"]').click();
  const layer = page.locator('[data-ambient-theme]');
  await expect(layer).toHaveAttribute('data-ambient-theme', 'christmas');
  await expect(layer).toHaveAttribute('data-ambient-style', 'ornament');
  await box.locator('[data-ambient-style-option="atmosphere"]').click();
  await box.locator('[data-ambient-motion-option="interactive"]').click();
  await box.getByRole('button', { name: 'Бегущие огни' }).click();
  await box.getByLabel('Акцент кнопок в тон декора').check();
  await expect(garland(page)).toHaveAttribute('data-garland-mode', 'chase');
  await expect(box.getByLabel('Менять режим нажатием по краю экрана')).not.toBeChecked();

  await page.reload();
  await expect(layer).toHaveAttribute('data-ambient-style', 'atmosphere');
  await expect(layer).toHaveAttribute('data-ambient-motion', 'interactive');
  await expect(garland(page)).toHaveAttribute('data-garland-mode', 'chase');
  await expect(page.locator('html')).toHaveAttribute('data-decor-accent', 'christmas');

  await (await openAppearance(page)).locator('[data-ambient-style-option="off"]').click();
  await expect(decor(page)).toHaveCount(0);
  await expect(page.locator('html')).not.toHaveAttribute('data-decor-accent', /./);
});

test('все темы во всех стилях: рисуются без ошибок, ни один элемент не принимает нажатия', async ({ page }) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  await open(page);
  const box = await openAppearance(page);
  for (const theme of THEMES) {
    await box.locator(`[data-ambient-theme-option="${theme}"]`).click();
    for (const style of STYLES) {
      const name = `${theme}/${style}`;
      await box.locator(`[data-ambient-style-option="${style}"]`).click();
      const layer = page.locator(`[data-ambient-theme="${theme}"][data-ambient-style="${style}"]`);
      await expect(layer, name).toHaveCount(1);
      // сцена «Шедевр» подгружается отдельно
      if (style === 'masterpiece') await expect(page.getByTestId('ambient-masterpiece'), name).toHaveAttribute('data-scene', theme);
      const found = await decor(page).evaluate((root) => {
        const all = Array.from(root.querySelectorAll('*'));
        const hits: string[] = [];
        for (let x = 4; x < innerWidth; x += 26)
          for (let y = 4; y < innerHeight; y += 26) if (root.contains(document.elementFromPoint(x, y))) hits.push(`${x},${y}`);
        return {
          drawings: root.querySelectorAll('svg').length,
          catching: all.filter((e) => getComputedStyle(e).pointerEvents !== 'none').length,
          focusable: root.querySelectorAll('button, a, input, [tabindex]').length,
          hits,
        };
      });
      expect(found.drawings, name).toBeGreaterThan(0);
      expect(found, name).toMatchObject({ catching: 0, focusable: 0, hits: [] });
      expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), name).toBeLessThanOrEqual(0);
    }
  }
  expect(errors).toEqual([]);
});

for (const size of [
  { width: 1280, height: 800 },
  { width: 390, height: 844 },
]) {
  test(`кнопки под декором нажимаются, страница прокручивается (${size.width}px)`, async ({ page }) => {
    await page.setViewportSize(size);
    await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'christmas', garlandEdgeClicks: true });
    await expect(decor(page)).toHaveCount(1);
    // колесо над уголком в правом нижнем углу
    const hero = (await page.locator('[data-hero="garland"]').first().boundingBox())!;
    await page.mouse.move(hero.x + hero.width / 2, hero.y + hero.height / 2);
    await page.mouse.wheel(0, 400);
    await expect
      .poll(() => page.evaluate(() => Math.max(scrollY, ...Array.from(document.querySelectorAll('main, main *'), (e) => e.scrollTop))))
      .toBeGreaterThan(100);
    // кнопка, подставленная под самый уголок и под край с гирляндой, получает нажатие, а режим гирлянды не меняется
    await page.evaluate((r) => {
      const add = (id: string, left: number, top: number) => {
        const b = document.createElement('button');
        b.id = id;
        b.style.cssText = `position:absolute;left:${left + scrollX}px;top:${top + scrollY}px;width:12px;height:12px;z-index:1`;
        b.onclick = () => (b.dataset.clicked = 'yes');
        document.body.append(b);
      };
      add('under-hero', r.x + r.width / 2 - 6, r.y + r.height / 2 - 6);
      add('under-edge', innerWidth - 14, 300);
    }, hero);
    for (const id of ['under-hero', 'under-edge']) {
      const b = (await page.locator('#' + id).boundingBox())!;
      await page.mouse.click(b.x + 6, b.y + 6);
      await expect(page.locator('#' + id)).toHaveAttribute('data-clicked', 'yes');
    }
    await expect(garland(page)).toHaveAttribute('data-garland-mode', 'twinkle');
  });
}

test('нажатие по краю экрана меняет режим гирлянды только с отдельной настройкой', async ({ page }) => {
  await open(page, { ambientStyle: 'ornament', ambientTheme: 'christmas' });
  await expect(garland(page)).toHaveAttribute('data-garland-mode', 'twinkle');
  await page.mouse.click(1274, 420);
  await page.waitForTimeout(200);
  await expect(garland(page)).toHaveAttribute('data-garland-mode', 'twinkle');
  await (await openAppearance(page)).getByLabel('Менять режим нажатием по краю экрана').check();
  await page.mouse.click(1274, 420);
  await expect(garland(page)).toHaveAttribute('data-garland-mode', 'chase');
});

/** Считает кадры декора: каждый начинается с очистки холста. */
async function countFrames(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __frames: number };
    w.__frames = 0;
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (...a) {
      if (this.canvas.closest('[data-testid="ambient-decor"]')) w.__frames += 1;
      return clear.apply(this, a);
    };
  });
  return async (ms: number) => {
    const read = () => page.evaluate(() => (window as unknown as { __frames: number }).__frames);
    const before = await read();
    await page.waitForTimeout(ms);
    return (await read()) - before;
  };
}

test('движение: частицы идут с кадрами экрана, при скрытом окне и в фоторамке стоят', async ({ page }) => {
  const frames = await countFrames(page);
  await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'winter', ambientMotion: 'interactive' });
  await expect(decor(page)).toHaveAttribute('data-paused', 'false');
  const running = await frames(2000);
  expect(running).toBeGreaterThan(8);
  expect(running).toBeLessThanOrEqual(150);

  const setHidden = (hidden: boolean) =>
    page.evaluate((h) => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => h });
      document.dispatchEvent(new Event('visibilitychange'));
    }, hidden);
  await setHidden(true);
  await expect(decor(page)).toHaveAttribute('data-suspended', 'true');
  expect(await frames(700)).toBe(0);
  await setHidden(false);
  await expect.poll(() => frames(300)).toBeGreaterThan(0);

  await page.getByRole('button', { name: 'Медиа', exact: true }).first().click();
  await page.locator('main [data-scroll-tabs]').getByText('Фото', { exact: true }).click();
  await page.getByRole('button', { name: /Фоторамка/ }).first().click();
  await expect(decor(page)).toHaveAttribute('data-paused', 'true');
  await page.waitForTimeout(200);
  expect(await frames(700)).toBe(0);
});

test('«меньше движения» в системе: рисунки есть, движения нет', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const frames = await countFrames(page);
  await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'autumn' });
  await expect(page.locator('[data-ambient-theme="autumn"]')).toHaveCount(1);
  expect(await frames(700)).toBe(0);
  expect(await decor(page).evaluate((e) => e.getAnimations({ subtree: true }).filter((a) => a.playState === 'running').length)).toBe(0);
});

test('подсказка перед праздником: включает декор одним нажатием, отказ запоминается, вне праздников её нет', async ({ page }) => {
  await page.clock.setFixedTime(new Date(2026, 11, 24, 12));
  await open(page, { ambientHolidayHints: true });
  const hint = page.getByTestId('holiday-hint');
  await expect(hint).toHaveAttribute('data-holiday', 'christmas');
  await expect(decor(page)).toHaveCount(0);
  await hint.getByRole('button', { name: 'Не сейчас' }).click();
  await expect(hint).toHaveCount(0);
  await page.reload();
  await page.waitForLoadState('networkidle');
  await expect(hint).toHaveCount(0);

  // следующий праздник предлагается снова
  await page.clock.setFixedTime(new Date(2027, 2, 5, 12));
  await page.reload();
  await expect(hint).toHaveAttribute('data-holiday', 'march8');
  await hint.getByRole('button', { name: 'Украсить' }).click();
  await expect(page.locator('[data-ambient-theme="march8"]')).toHaveCount(1);
  await expect(hint).toHaveCount(0);

  await page.clock.setFixedTime(new Date(2027, 5, 10, 12));
  await page.reload();
  await page.waitForLoadState('networkidle');
  await expect(hint).toHaveCount(0);
});

test('панель быстрого выбора: открывается кнопкой, меняет тему, закрывается по Esc, убирается с экрана', async ({ page }) => {
  await open(page, { ambientPanelEnabled: true });
  await page.getByTestId('ambient-panel-toggle').click();
  const panel = page.getByTestId('ambient-panel');
  await panel.getByRole('button', { name: 'Осень' }).click();
  await expect(page.locator('[data-ambient-theme="autumn"]')).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(panel).toHaveCount(0);
  await page.getByTestId('ambient-panel-toggle').click();
  await panel.getByRole('button', { name: 'Убрать' }).click();
  await expect(panel).toHaveCount(0);
  await expect(page.getByTestId('ambient-panel-toggle')).toHaveCount(0);
  await expect(page.locator('[data-ambient-theme="autumn"]')).toHaveCount(1);
});

test('полоса вкладок: прокрутка колесом и перетаскиванием, перетаскивание не выбирает вкладку', async ({ page }) => {
  await open(page);
  await openAppearance(page);
  await page.setViewportSize({ width: 390, height: 844 });
  const strip = page.locator('main [data-scroll-tabs]').first();
  const scroller = strip.locator('div.overflow-x-auto');
  const left = () => scroller.evaluate((e) => e.scrollLeft);
  const box = (await scroller.boundingBox())!;
  const y = box.y + box.height / 2;
  await scroller.evaluate((e) => (e.scrollLeft = 0));
  await page.mouse.move(box.x + 150, y);
  await page.mouse.wheel(0, 120);
  await expect.poll(left).toBeGreaterThan(60);

  await scroller.evaluate((e) => (e.scrollLeft = 0));
  await page.mouse.move(box.x + 250, y);
  await page.mouse.down();
  await page.mouse.move(box.x + 100, y, { steps: 6 });
  await page.mouse.up();
  expect(await left()).toBeGreaterThan(100);
  await expect(page.getByTestId('ambient-settings')).toBeVisible();
});

test('снег: слои двигаются сами (только transform), canvas без искр не перерисовывается', async ({ page }) => {
  // Тестовый браузер рисует без видеокарты, а там остаётся canvas: называем себя обычным компьютером.
  await page.addInitScript(() => {
    const get = WebGLRenderingContext.prototype.getParameter;
    WebGLRenderingContext.prototype.getParameter = function (name) {
      return name === 0x9246 ? 'Test GPU' : get.call(this, name);
    };
  });
  const frames = await countFrames(page);
  await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'winter' });
  const snow = page.getByTestId('ambient-snow');
  await expect(snow).toHaveCount(1);
  const running = () => snow.evaluate((e) => e.getAnimations({ subtree: true }).filter((a) => a.playState === 'running').length);
  await expect.poll(running).toBe(6);
  expect(await frames(700)).toBeLessThanOrEqual(1);
  await page.evaluate(() => {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await expect.poll(running).toBe(0);
});

test('слабое устройство: один раз предлагается остановить украшения, сами они не выключаются', async ({ page }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => 2 }));
  await open(page, { ambientStyle: 'ornament', ambientTheme: 'winter' });
  const box = await openAppearance(page);
  await expect(box.getByTestId('decor-load-note')).toBeVisible();
  const hint = box.getByTestId('decor-load-hint');
  await expect(hint).toBeVisible();
  await expect(page.locator('[data-ambient-theme="winter"]')).toHaveCount(1);
  await hint.getByRole('button', { name: 'Оставить как есть' }).click();
  await expect(hint).toHaveCount(0);
  await page.reload();
  await expect((await openAppearance(page)).getByTestId('decor-load-hint')).toHaveCount(0);
});

test('плавность: по умолчанию 60, 30 выбирается в настройках, запоминается и даёт вдвое меньше кадров', async ({ page }) => {
  const frames = await countFrames(page);
  await open(page, { ambientStyle: 'atmosphere', ambientTheme: 'winter', ambientMotion: 'interactive' });
  const box = await openAppearance(page);
  await expect(box.locator('[data-ambient-fps-option="60"]')).toHaveAttribute('aria-pressed', 'true');
  await box.locator('[data-ambient-fps-option="30"]').click();
  expect(await frames(2000)).toBeLessThanOrEqual(66);
  await page.reload();
  await expect((await openAppearance(page)).locator('[data-ambient-fps-option="30"]')).toHaveAttribute('aria-pressed', 'true');
});
