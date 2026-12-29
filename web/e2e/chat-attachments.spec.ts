import { test, expect } from '@playwright/test';

// Вложения на настоящем узле: фото и файл прикрепляются, показывают предпросмотр и уходят в чат.
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAACgAAAAeCAIAAADRv8uKAAAALElEQVR4nO3NMQ0AAAgDMCRNItKQhgw4mvRvpedEicVisVgsFovFYrE4b+MFMsi9W7nFO4UAAAAASUVORK5CYII=',
  'base64',
);

for (const width of [390, 1280]) {
  test(`фото и файл отправляются в чат, ширина ${width}`, async ({ page }) => {
    // Две загрузки вложений, две полные перезагрузки страницы и два способа закрыть просмотр:
    // под нагрузкой сценарий закономерно дольше обычных 30 секунд, это не зависание программы.
    test.setTimeout(90_000);
    await page.setViewportSize({ width, height: 800 });
    await page.goto(process.env.DPP_URL!);
    const title = `Вложения ${width} ${Date.now().toString(36)}`;
    await page.evaluate(async (t) => {
      const post = (url: string, body: unknown) =>
        fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      await post('/api/network/create', { name: 'Семья теста' });
      await post('/api/chats', { title: t });
    }, title);
    await page.reload();
    await page.getByRole('button', { name: 'Чаты' }).first().click();
    await page.getByRole('button', { name: title }).first().click();

    await page.getByTestId('chat-att-photo-input').setInputFiles({ name: 'точка.png', mimeType: 'image/png', buffer: PNG });
    await page.getByTestId('chat-att-send').click();
    await expect(page.getByTestId('chat-att-photo')).toBeVisible({ timeout: 15_000 });

    await page
      .getByTestId('chat-att-file-input')
      .setInputFiles({ name: 'список.txt', mimeType: 'text/plain', buffer: Buffer.from('молоко') });
    await page.getByTestId('chat-att-send').click();
    const file = page.getByTestId('chat-att-file');
    await expect(file).toContainText('список.txt', { timeout: 15_000 });

    // После перезагрузки вложения на месте — пришли из узла, а не из памяти страницы.
    await page.reload();
    await page.getByRole('button', { name: 'Чаты' }).first().click();
    await page.getByRole('button', { name: title }).first().click();
    await expect(page.getByTestId('chat-att-photo')).toBeVisible();
    await expect(page.getByTestId('chat-att-file')).toContainText('список.txt');
    await page.screenshot({ path: `test-results/attachments-${width}.png` });

    // Нажатие по фото открывает его здесь же, а не уводит в галерею.
    await page.getByTestId('chat-att-photo').click();
    const preview = page.getByTestId('file-preview');
    await expect(preview.getByRole('img', { name: 'точка.png' })).toBeVisible();
    await expect(preview.getByRole('link', { name: 'Скачать' })).toHaveAttribute('href', /\/api\/attachments\/.+\?dl=1$/);
    await page.keyboard.press('Escape');
    await expect(preview).toHaveCount(0);
    await page.getByTestId('chat-att-photo').click();
    await preview.getByRole('button', { name: 'Закрыть' }).click();
    await expect(preview).toHaveCount(0);
  });
}
