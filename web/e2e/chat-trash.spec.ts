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
  await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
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
