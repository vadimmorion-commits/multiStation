import { test, expect } from '@playwright/test';

// «Убрать папку из медиатеки»: меню по правой кнопке, окно подтверждения с честным текстом,
// список исключённых папок в настройках медиа и кнопка «Вернуть». Ответы узла подменяются.
test('медиатека: папку можно убрать из медиатеки правой кнопкой и вернуть из настроек', async ({ page }) => {
  let excludePosts = 0;
  let restorePosts = 0;
  let excluded: string[] = [];

  await page.route('**/api/photos/frame**', (route) =>
    route.fulfill({
      json: {
        photos: [
          { path: '/test/Фото/one.jpg', name: 'one.jpg', folder: 'Фото', size: 2048, mtime: 1700000000 },
        ],
        total: 1,
      },
    }),
  );
  await page.route('**/api/media/local**', (route) => {
    const u = new URL(route.request().url());
    if (u.pathname === '/api/media/local') {
      return route.fulfill({ json: { items: [], tags_pending: 0, total: 0 } });
    }
    return route.continue();
  });
  await page.route('**/api/media/excluded**', async (route) => {
    const u = new URL(route.request().url());
    const req = route.request();
    if (u.pathname === '/api/media/excluded/restore' && req.method() === 'POST') {
      restorePosts += 1;
      const body = req.postDataJSON() as { folder: string };
      excluded = excluded.filter((d) => d !== body.folder);
      return route.fulfill({ json: { folders: excluded } });
    }
    if (u.pathname === '/api/media/excluded' && req.method() === 'POST') {
      excludePosts += 1;
      const body = req.postDataJSON() as { folder: string };
      excluded = [...excluded, body.folder];
      return route.fulfill({ json: { folders: excluded, removed: 1 } });
    }
    return route.fulfill({ json: { folders: excluded } });
  });

  await page.goto(process.env.DPP_URL!);
  // Уведомление о статистике при первом запуске не должно мешать нажатиям.
  const telemetry = page.getByRole('button', { name: 'Понятно' });
  if (await telemetry.isVisible().catch(() => false)) await telemetry.click();
  await page.getByRole('button', { name: 'Медиа' }).first().click();
  await page.getByRole('button', { name: 'Фото', exact: true }).first().click();

  const folder = page.locator('[data-testid="folder-group"]', { hasText: 'Фото' }).first();
  await expect(folder).toBeVisible();
  await folder.click({ button: 'right' });
  await page.getByTestId('folder-exclude').click();

  const dialog = page.getByTestId('folder-exclude-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('Файлы на диске останутся. Программа перестанет их показывать.');
  await dialog.getByTestId('chat-confirm-exclude-folder').click();
  await expect.poll(() => excludePosts).toBe(1);
  await expect(dialog).toHaveCount(0);

  // Настройки медиа: список исключённых папок и кнопка «Вернуть».
  await page.getByRole('button', { name: 'Настройки медиа' }).click();
  const list = page.getByTestId('excluded-folders');
  await expect(list).toContainText('/test/Фото');
  await list.getByTestId('restore-excluded-folder').click();
  await expect.poll(() => restorePosts).toBe(1);
  const restored = page.getByTestId('folder-restored-dialog');
  await expect(restored).toBeVisible();
  await expect(restored).toContainText('Найти файлы этой папки сейчас?');
  await restored.getByTestId('chat-confirm-cancel').click();
});
