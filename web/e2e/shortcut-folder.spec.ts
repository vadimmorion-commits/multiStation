import { test, expect, Page } from '@playwright/test';

// Значок «Фото»: сразу сетка выбранной папки без шапки и домашнего экрана; «Вся программа» возвращает всё.

// gone: что уже в корзине, узел в списке не отдаёт (иначе повторное чтение возвращает удалённый снимок).
async function photos(page: Page, gone = new Set<string>()) {
  const all = [
    { path: '/test/Camera/new.jpg', name: 'new.jpg', folder: 'Camera', size: 2048, mtime: 1700000000 },
    { path: '/test/Viber/other.jpg', name: 'other.jpg', folder: 'Viber', size: 2048, mtime: 1600000000 },
  ];
  await page.route('**/api/photos/frame**', (route) => {
    const left = all.filter((p) => !gone.has(p.path));
    return route.fulfill({ json: { photos: left, total: left.length } });
  });
}

const start = (folder: string) => {
  const u = new URL(process.env.DPP_URL!);
  u.searchParams.set('open', 'photos');
  return { url: u.toString(), folder };
};

for (const [name, folder, count] of [
  ['выбранная папка', 'test/Camera', 1],
  ['папки больше нет — все фото', 'test/Нет такой', 2],
] as const) {
  test(`значок «Фото»: ${name}`, async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 800 });
    await photos(page);
    await page.addInitScript((f) => localStorage.setItem('multistation_shortcut_folders_v1', JSON.stringify({ photos: f })), folder);
    await page.goto(start(folder).url);
    const bar = page.getByTestId('gallery-bar');
    await expect(bar).toBeVisible();
    await expect(bar).toContainText(String(count));
    await expect(page.locator('header')).toBeHidden();
    await expect(page.getByRole('button', { name: 'new.jpg' }).first()).toBeVisible();
    await expect(page.getByRole('button', { name: 'other.jpg' })).toHaveCount(count === 2 ? 1 : 0);
    // «Назад» в галерее не уводит на домашний экран: в истории нет нашего шага.
    expect(await page.evaluate(() => (window.history.state?.ms?.depth as number) ?? 0)).toBe(0);
    await page.getByTestId('gallery-exit').click();
    await expect(bar).toHaveCount(0);
    await expect(page.locator('header')).toBeVisible();
  });
}

test('корзина телефона: кнопка в просмотре и в выборе, без своего окна поверх системного', async ({ page }) => {
  const gone = new Set<string>();
  await photos(page, gone);
  // Подмена моста Android: запоминаем, что страница попросила убрать.
  await page.addInitScript(() => {
    const w = window as unknown as { __dppMedia: unknown; trashed: string[] };
    w.trashed = [];
    w.__dppMedia = {
      trashInfo: () => JSON.stringify({ supported: true, days: 30, count: 0 }),
      trashResolvable: (json: string) => json,
      trashMedia: (json: string) => w.trashed.push(...(JSON.parse(json) as string[])),
    };
  });
  await page.goto(start('').url);
  await page.getByRole('button', { name: 'new.jpg' }).first().click();
  await page.getByTestId('lightbox-trash').click();
  expect(await page.evaluate(() => (window as unknown as { trashed: string[] }).trashed)).toEqual(['/test/Camera/new.jpg']);
  await expect(page.getByTestId('chat-confirm-dialog')).toHaveCount(0);
  // Система подтвердила: фото уходит из списка, просмотр показывает следующее.
  gone.add('/test/Camera/new.jpg');
  await page.evaluate(() => window.dispatchEvent(new CustomEvent('dpp:trash', { detail: { ids: ['/test/Camera/new.jpg'] } })));
  await expect(page.getByRole('dialog', { name: 'other.jpg' })).toBeVisible();
});
