import { test, expect, type Page } from '@playwright/test';
import { SHUTDOWN_WARNING_RU } from '../src/lib/shutdownText';

// Блок 23 волны 5: кнопки шапки настольной версии. Реальное подтверждение выключения в e2e не нажимается —
// это остановило бы общий узел e2e для остальных тестов: «Выключить» проверяется только с подменой ответа узла.

const VIEWPORTS = [
  { name: '1280', width: 1280, height: 800 },
  { name: '390', width: 390, height: 844 },
];

/** Считает настоящие обращения к /api/app/shutdown (подменённые тоже): отмена и Escape их давать не должны. */
function countShutdownRequests(page: Page): () => number {
  let n = 0;
  page.on('request', (r) => {
    if (r.url().includes('/api/app/shutdown')) n += 1;
  });
  return () => n;
}

async function nodeAlive(page: Page) {
  const live = await page.evaluate(async () => (await fetch('/api/app/tray')).json());
  expect(live.supported).toBe(true);
}

for (const vp of VIEWPORTS) {
  test.describe(`шапка, окно ${vp.name}`, () => {
    test.use({ viewport: { width: vp.width, height: vp.height } });

    test('«Выключить полностью»: предупреждение на весь экран, «Отмена» ничего не выключает', async ({ page }) => {
      const shutdownCalls = countShutdownRequests(page);
      await page.goto(process.env.DPP_URL!);
      const off = page.getByTestId('header-shutdown');
      await expect(off).toBeVisible();
      await expect(page.getByTestId('header-minimize-to-tray')).toBeVisible();
      await off.click();
      const warn = page.getByTestId('shutdown-warning');
      await expect(warn).toBeVisible();
      // окно вынесено из шапки (порталом в body), поэтому не зажато её размерами и лежит поверх всего
      await expect(page.locator('body > [data-testid="shutdown-warning"]')).toHaveCount(1);
      await expect(warn).toHaveAttribute('aria-labelledby', /.+/);
      await expect(warn).toHaveAttribute('aria-describedby', /.+/);
      await expect(page.getByTestId('shutdown-warning-text')).toHaveText(SHUTDOWN_WARNING_RU);
      await expect(page.getByTestId('shutdown-confirm')).toHaveText('Выключить');
      await expect(page.getByTestId('shutdown-cancel')).toHaveText('Отмена');

      const box = (await warn.boundingBox())!;
      expect(Math.abs(box.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.y)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.width - vp.width)).toBeLessThanOrEqual(1);
      expect(Math.abs(box.height - vp.height)).toBeLessThanOrEqual(1);
      const card = (await page.getByTestId('shutdown-warning-card').boundingBox())!;
      expect(card.x).toBeGreaterThanOrEqual(0);
      expect(card.y).toBeGreaterThanOrEqual(0);
      expect(card.x + card.width).toBeLessThanOrEqual(vp.width + 1);
      expect(card.y + card.height).toBeLessThanOrEqual(vp.height + 1);
      // шапка не перекрывает окно: в точке над шапкой и в центре карточки находится именно оно
      const covered = await page.evaluate(
        ([cx, cy]) =>
          [
            document.elementFromPoint(5, 5),
            document.elementFromPoint(cx, cy),
          ].map((el) => !!el?.closest('[data-testid="shutdown-warning"]')),
        [card.x + card.width / 2, card.y + card.height / 2],
      );
      expect(covered).toEqual([true, true]);

      await page.getByTestId('shutdown-cancel').click();
      await expect(warn).toHaveCount(0);
      expect(shutdownCalls()).toBe(0);
      await nodeAlive(page);
    });

    test('предупреждение: фокус на «Отмена», Tab не уходит из окна, Escape закрывает и возвращает фокус', async ({ page }) => {
      const shutdownCalls = countShutdownRequests(page);
      await page.goto(process.env.DPP_URL!);
      const off = page.getByTestId('header-shutdown');
      await off.click();
      await expect(page.getByTestId('shutdown-warning')).toBeVisible();
      await expect(page.getByTestId('shutdown-cancel')).toBeFocused();
      await page.keyboard.press('Tab');
      await expect(page.getByTestId('shutdown-confirm')).toBeFocused();
      await page.keyboard.press('Tab');
      await expect(page.getByTestId('shutdown-cancel')).toBeFocused();
      await page.keyboard.press('Shift+Tab');
      await expect(page.getByTestId('shutdown-confirm')).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(page.getByTestId('shutdown-warning')).toHaveCount(0);
      await expect(off).toBeFocused();
      expect(shutdownCalls()).toBe(0);
      await nodeAlive(page);
    });

    test('кнопки шапки: цели нажатия не меньше 44 px на телефоне, шапка не переполняется', async ({ page }) => {
      await page.goto(process.env.DPP_URL!);
      const tray = page.getByTestId('header-minimize-to-tray');
      const off = page.getByTestId('header-shutdown');
      await expect(off).toBeVisible();
      for (const b of [tray, off]) {
        const r = (await b.boundingBox())!;
        expect(r.x).toBeGreaterThanOrEqual(0);
        expect(r.x + r.width).toBeLessThanOrEqual(vp.width);
        if (vp.width < 640) {
          expect(r.width).toBeGreaterThanOrEqual(43.5);
          expect(r.height).toBeGreaterThanOrEqual(43.5);
        }
      }
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow).toBeLessThanOrEqual(0);
    });
  });
}

test('шапка: «Свернуть в трей» просит узел остаться в фоне, настройка не меняется, результат виден тостом', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const tray = page.getByTestId('header-minimize-to-tray');
  await expect(tray).toBeVisible();
  const wait = page.waitForResponse((r) => r.url().includes('/api/app/minimize-to-tray'));
  await tray.click();
  const response = await wait;
  expect(response.status()).toBe(200);
  await expect(page.locator('#toast')).toContainText('Узел работает в фоне, значок — в трее.');
  const info = await page.evaluate(async () => (await fetch('/api/app/tray')).json());
  expect(info.in_tray).toBe(true);
  expect(info.keep_running_on_close).toBe(false);
});

test('шапка: отказ узла при сворачивании — спокойный тост без кода и «Failed to fetch»', async ({ page }) => {
  await page.route('**/api/app/minimize-to-tray', (route) =>
    route.fulfill({ status: 400, contentType: 'application/json', body: JSON.stringify({ error: 'bad request' }) }),
  );
  await page.goto(process.env.DPP_URL!);
  await page.getByTestId('header-minimize-to-tray').click();
  const toast = page.locator('#toast');
  await expect(toast).toBeVisible();
  const text = (await toast.textContent()) || '';
  expect(text).not.toMatch(/400|Failed to fetch|bad request/i);
  expect(text).toContain('Не получилось');
});

test('шапка: подтверждённое выключение показывает «Узел выключен» на весь экран (ответ узла подменён)', async ({ page }) => {
  await page.route('**/api/app/shutdown', (route) =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ok: true }) }),
  );
  const shutdownCalls = countShutdownRequests(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto(process.env.DPP_URL!);
  await page.getByTestId('header-shutdown').click();
  await page.getByTestId('shutdown-confirm').click();
  const done = page.getByTestId('shutdown-done');
  await expect(done).toBeVisible();
  await expect(done).toHaveAttribute('role', 'alertdialog');
  await expect(done).toContainText('Узел выключен');
  await expect(page.getByTestId('shutdown-warning')).toHaveCount(0);
  const box = (await done.boundingBox())!;
  expect(Math.abs(box.width - 1280)).toBeLessThanOrEqual(1);
  expect(Math.abs(box.height - 800)).toBeLessThanOrEqual(1);
  expect(shutdownCalls()).toBe(1);
  await nodeAlive(page);
});

test('шапка: узел оборвал связь при выключении — это тоже «Узел выключен»', async ({ page }) => {
  await page.route('**/api/app/shutdown', (route) => route.abort('connectionreset'));
  await page.goto(process.env.DPP_URL!);
  await page.getByTestId('header-shutdown').click();
  await page.getByTestId('shutdown-confirm').click();
  await expect(page.getByTestId('shutdown-done')).toBeVisible();
});

test('шапка: другая ошибка выключения — спокойный тост, окно закрыто, «Узел выключен» не показывается', async ({ page }) => {
  await page.route('**/api/app/shutdown', (route) =>
    route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'boom' }) }),
  );
  await page.goto(process.env.DPP_URL!);
  await page.getByTestId('header-shutdown').click();
  await page.getByTestId('shutdown-confirm').click();
  await expect(page.getByTestId('shutdown-warning')).toHaveCount(0);
  await expect(page.getByTestId('shutdown-done')).toHaveCount(0);
  const toast = page.locator('#toast');
  await expect(toast).toBeVisible();
  expect((await toast.textContent()) || '').not.toMatch(/500|boom|Failed to fetch/i);
});

test('шапка: если узел не поддерживает трей, кнопок нет', async ({ page }) => {
  await page.route('**/api/app/tray', (route) =>
    route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ supported: false, in_tray: false, keep_running_on_close: false }),
    }),
  );
  const asked = page.waitForResponse((r) => r.url().includes('/api/app/tray'));
  await page.goto(process.env.DPP_URL!);
  await asked;
  await expect(page.getByRole('button', { name: 'Настройки' }).first()).toBeVisible();
  await expect(page.getByTestId('header-shutdown')).toHaveCount(0);
  await expect(page.getByTestId('header-minimize-to-tray')).toHaveCount(0);
});

test('шапка: временный сбой запроса состояния трея не прячет кнопки насовсем', async ({ page }) => {
  let calls = 0;
  await page.route('**/api/app/tray', (route) => {
    calls += 1;
    if (calls === 1) return route.abort('connectionreset');
    return route.continue();
  });
  await page.goto(process.env.DPP_URL!);
  await expect(page.getByTestId('header-shutdown')).toBeVisible({ timeout: 15000 });
  expect(calls).toBeGreaterThanOrEqual(2);
});
