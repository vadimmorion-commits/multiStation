import { test, expect, Page } from '@playwright/test';

// Порталы Media Station X в «Кинотеатре»: адрес как на телевизоре, запуск отдельным окном. Узел наружу не ходит:
// ответ запуска подменён.

async function cinema(page: Page) {
  await page.setViewportSize({ width: 1280, height: 850 });
  await page.route('**/api/app/tray', (route) => route.fulfill({ json: { supported: false, in_tray: false } }));
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name: 'Кинотеатр' }).first().click();
  await page.getByTestId('cinema-tab-sources').click();
}

test('домен без схемы сохраняется, портал запускается ссылкой в новой вкладке, чужой адрес объясняется', async ({ page }) => {
  await cinema(page);
  const id = await page.evaluate(async () => {
    const r = await fetch('/api/video-sources', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ name: 'Портал', url: 'portal.example.com' }),
    });
    const list = (await r.json()).sources;
    return list.find((s: { name: string }) => s.name === 'Портал');
  });
  expect(id.url).toBe('https://portal.example.com');
  try {
    let answer: { status: number; json: unknown } = {
      status: 200,
      json: { url: 'https://msx.benzac.de/?start=menu:https://portal.example.com/menu.json', opened: false },
    };
    await page.route('**/api/video-sources/*/launch', (route) => route.fulfill(answer));
    await page.reload();
    await cinema(page);
    const card = page.getByTestId('cinema-source').filter({ hasText: 'Портал' });
    await expect(card).toContainText('Портал Media Station X');
    await card.getByRole('button', { name: 'Смотреть' }).click();
    const link = card.getByTestId('cinema-portal-link');
    await expect(link).toHaveAttribute('href', /^https:\/\/msx\.benzac\.de\/\?start=menu:/);
    await expect(link).toHaveAttribute('rel', /noopener/);

    answer = { status: 400, json: { error: 'no', code: 'video_not_msx' } };
    await card.getByRole('button', { name: 'Смотреть' }).click();
    await expect(card.getByTestId('cinema-portal-error')).toContainText('не портал');
  } finally {
    await page.evaluate((n) => fetch(`/api/video-sources/${n}`, { method: 'DELETE' }), id.id);
  }
});
