import { test, expect } from '@playwright/test';

// Удаление чата в корзину и восстановление, блок «Главное устройство»: настоящий узел, ширина телефона.
test('чат удаляется после подтверждения, лежит в «Удалённых чатах» и восстанавливается', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(process.env.DPP_URL!);
  const title = `Корзина ${Date.now().toString(36)}`;
  await page.evaluate(async (t) => {
    const post = (url: string, body: unknown) =>
      fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
    await post('/api/network/create', { name: 'Семья теста' }); // уже создана другим тестом — не ошибка
    await post('/api/chats', { title: t });
  }, title);
  await page.reload();
  await page.getByRole('button', { name: 'Чаты' }).first().click();
  await page.getByRole('button', { name: title }).first().click();

  await page.getByRole('button', { name: 'Меню чата' }).click();
  await page.getByRole('dialog', { name: 'Меню чата' }).getByRole('button', { name: 'Удалить чат', exact: true }).click();
  await expect(page.getByTestId('chat-delete-dialog')).toContainText('30 дней');
  await page.getByTestId('chat-confirm-delete-chat-all').click();
  await expect(page.getByRole('button', { name: title })).toHaveCount(0);

  await page.getByTestId('chat-trash-open').click();
  await page
    .getByTestId('chat-trash-dialog')
    .getByRole('button', { name: `Восстановить: ${title}` })
    .click();
  await expect(page.getByRole('button', { name: title }).first()).toBeVisible({ timeout: 15_000 });
});

test('код восстановления, паспорт семьи: сохранить файл и восстановить из него', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(process.env.DPP_URL!);
  await page.evaluate(() =>
    fetch('/api/network/create', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Семья теста' }) }),
  );
  await page.reload();
  await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
  const main = page.getByTestId('main-device');
  await main.scrollIntoViewIfNeeded();
  await main.getByTestId('main-recovery-new').click();
  const code = (await main.getByTestId('main-recovery-code').innerText()).trim();

  const passport = page.getByTestId('family-passport');
  await passport.scrollIntoViewIfNeeded();
  const download = page.waitForEvent('download');
  await passport.getByTestId('passport-save').click({ timeout: 40_000 });
  const file = await (await download).path();
  await passport.getByTestId('passport-file').setInputFiles(file);
  await passport.getByTestId('passport-code').fill(code);
  await passport.getByTestId('passport-restore').click();
  await expect(passport.getByTestId('passport-result')).toContainText('Добавлено');
  await passport.screenshot({ path: 'test-results/passport.png' });
  await main.screenshot({ path: 'test-results/main-device.png' });
});
