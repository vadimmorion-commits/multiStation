import { test, expect } from '@playwright/test';

// «Файлы»: последние сверху, открытие по нажатию на имя, время — местное (узел хранит по Гринвичу).
test.use({ timezoneId: 'Europe/Kyiv' });

const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpkIQAAAABJRU5ErkJggg==', 'base64');
const file = (file_id: string, name: string, created_at: string) => ({ file_id, name, size: 100, owner_device_id: 'dev', tags: '', chunks: 1, created_at });

for (const width of [390, 1280]) {
  test(`последние файлы, местное время и просмотр фото, ширина ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await page.route('**/api/files', (r) =>
      r.request().method() !== 'GET'
        ? r.continue()
        : r.fulfill({
            json: {
              files: [
                file('a', 'старый.txt', '2026-01-10T09:00:00Z'),
                // 23:30 по Гринвичу — в Киеве уже следующий день
                file('b', 'фото.png', '2026-12-28T16:42:00.123Z'),
                file('c', 'ночной.pdf', '2026-07-01T23:30:00Z'),
              ],
            },
          }),
    );
    await page.route('**/api/files/b/stream', (r) => r.fulfill({ body: PNG, contentType: 'image/png' }));
    await page.goto(process.env.DPP_URL!);
    await page.waitForLoadState('networkidle');
    if (width < 1024) await page.getByRole('button', { name: 'Файлы и документы' }).last().click();
    else await page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name: 'Файлы и документы' }).first().click();

    await page.locator('main [data-scroll-tabs]').getByText('Последние', { exact: true }).click();
    const names = page.getByTestId('file-open');
    await expect(names).toHaveText([/фото\.png/, /ночной\.pdf/, /старый\.txt/]);
    await expect(page.locator('main')).toContainText('2026-12-28 18:42');
    await expect(page.locator('main')).toContainText('2026-07-02 02:30');

    await expect(names.nth(1)).toHaveAttribute('download', 'ночной.pdf');
    await names.first().click();
    const preview = page.getByTestId('file-preview');
    await expect(preview.getByRole('img', { name: 'фото.png' })).toBeVisible();
    await expect(preview.getByRole('link', { name: 'Скачать' })).toHaveAttribute('href', '/api/files/b/download');
    // Так же шлёт оболочка телефона по кнопке «Назад».
    await page.keyboard.press('Escape');
    await expect(preview).toHaveCount(0);
  });
}
