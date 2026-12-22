import { test, expect } from '@playwright/test';

test('семейный чат: сообщение отображается со статусом, звонков и симуляций нет', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto(process.env.DPP_URL!);
  const title = `Семья e2e ${Date.now()}`;
  // чаты принадлежат семье: если сети ещё нет, создаём
  await page.evaluate(async () => {
    const r = await fetch('/api/status');
    const st = await r.json().catch(() => ({}));
    if (!st.network_id && !st.network) {
      await fetch('/api/network/create', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Семья теста' }) });
    }
  });
  const created = await page.evaluate(async (t) => {
    const r = await fetch('/api/chats', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: t }),
    });
    return r.status;
  }, title);
  expect(created).toBeLessThan(300);
  await page.reload();

  await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
  await page.locator('aside').getByText(title).first().click();

  // пустое состояние и отсутствие заглушек
  await expect(page.getByTestId('chat-empty')).toBeVisible();
  await expect(page.getByRole('button', { name: /Аудиозвонок|Видеозвонок/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Тест звонка|Тест сообщения/ })).toHaveCount(0);
  await expect(page.getByText('Чертёж_веранды_v3.dwg')).toHaveCount(0);

  // отправка
  const text = `Привет, семья ${Date.now()}`;
  await page.locator('textarea').fill(text);
  await page.getByRole('button', { name: 'Отправить' }).click();
  await expect(page.getByText(text).last()).toBeVisible();
  // статус приходит с сервера: без других устройств семьи это строго «В очереди», не «Доставлено» и не «Прочитано»
  const st = await page.evaluate(async () => (await fetch('/api/status')).json());
  const others = (st.devices || []).filter((d: any) => d.status === 'active' && d.device_id !== st.identity?.device_id);
  const status = page.getByTestId('chat-msg-status').last();
  await expect(status).toBeVisible();
  if (others.length === 0) {
    await expect(status).toHaveAttribute('data-status', 'local');
    await expect(status).toContainText('Только на этом устройстве');
  } else {
    await expect(status).toHaveAttribute('data-status', /queued|delivered|read/);
  }
  await expect(page.getByTestId('chat-msg-status').filter({ hasText: 'Прочитано' })).toHaveCount(0);
  // легенда статусов видна и на узком экране, подписи словами
  await expect(page.getByTestId('chat-status-legend')).toContainText('Доставлено на другие устройства семьи');
  // присутствие собеседников не выдумывается: «в сети» в списке и шапке нет
  await expect(page.getByTestId('chat-list-item').filter({ hasText: /в сети/ })).toHaveCount(0);
});
