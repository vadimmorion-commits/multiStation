import { test, expect, Page } from '@playwright/test';

// Действия над сообщениями и чатом на ширине телефона (390 px): правка, удаление у меня и у всех,
// закрепление, реакция, избранное, очистка истории. Всё идёт через настоящий узел, ничего не подменяется.

const stamp = () => `${Date.now().toString(36)}${Math.floor(Math.random() * 1000)}`;

async function openFreshChat(page: Page): Promise<string> {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(process.env.DPP_URL!);
  const title = `Действия ${stamp()}`;
  await page.evaluate(async () => {
    const st = await (await fetch('/api/status')).json().catch(() => ({}));
    if (!st.network_id && !st.network) {
      await fetch('/api/network/create', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: 'Семья теста' }),
      });
    }
  });
  const status = await page.evaluate(async (t) => {
    const r = await fetch('/api/chats', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: t }),
    });
    return r.status;
  }, title);
  expect(status).toBeLessThan(300);
  await page.reload();
  await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
  await page.getByRole('button', { name: title }).first().click();
  await expect(page.getByTestId('chat-empty')).toBeVisible();
  return title;
}

async function send(page: Page, text: string) {
  await page.getByTestId('chat-input-mobile').fill(text);
  await page.getByRole('button', { name: 'Отправить' }).click();
  const row = page.getByTestId('chat-msg').filter({ hasText: text });
  await expect(row).toBeVisible();
  // ждём, пока локальный черновик заменится сообщением с узла: только у него есть меню действий
  await expect(row).not.toHaveAttribute('data-msg-id', /^m-/);
  return row;
}

/**
 * Задерживает ответы GET /messages: ответ снимается с узла сразу (устаревший снимок), а на страницу доходит через
 * delayMs. Так воспроизводится гонка «опрос начался до правки, а ответ пришёл после»: правка не должна откатываться.
 */
async function delayMessagePolls(page: Page, delayMs: number) {
  const state = { fulfilled: 0 };
  await page.route('**/api/chats/*/messages', async (route) => {
    if (route.request().method() !== 'GET') return route.continue();
    const snapshot = await route.fetch();
    await new Promise((r) => setTimeout(r, delayMs));
    await route.fulfill({ response: snapshot }).catch(() => {});
    state.fulfilled += 1;
  });
  return state;
}

/** Запускает внеочередной опрос (приложение опрашивает чат и при возврате на вкладку). */
const triggerPoll = (page: Page) => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));

const afterPaint = (page: Page) =>
  page.evaluate(() => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))));

async function openMenu(page: Page, text: string) {
  await page.getByTestId('chat-msg').filter({ hasText: text }).getByTestId('chat-msg-menu-btn').click();
  await expect(page.getByTestId('chat-msg-menu')).toBeVisible();
}

test('чат на 390 px: правка не откатывается, удаление у меня и у всех, закрепление, реакция, избранное, очистка', async ({
  page,
}) => {
  test.setTimeout(120_000);
  const title = await openFreshChat(page);
  const toast = page.locator('#toast');
  const polls = await delayMessagePolls(page, 2500);

  // отправка и правка
  const a = `первое ${stamp()}`;
  await send(page, a);
  await openMenu(page, a);
  await page.getByTestId('chat-menu-edit').click();
  const edited = `${a} изменено`;
  await page.getByTestId('chat-edit-input').fill(edited);
  // опрос стартует ДО сохранения правки: его (устаревший) ответ придёт уже после неё
  const firedBefore = polls.fulfilled;
  await triggerPoll(page);
  await page.getByTestId('chat-edit-save').click();
  await expect(page.getByTestId('chat-msg-text').filter({ hasText: edited })).toBeVisible();
  await expect.poll(() => polls.fulfilled, { timeout: 15_000 }).toBeGreaterThan(firedBefore);
  await afterPaint(page);
  await expect(page.getByTestId('chat-msg-text').filter({ hasText: edited })).toBeVisible();
  await expect(page.getByTestId('chat-msg').filter({ hasText: edited }).getByTestId('chat-msg-edited')).toBeVisible();

  // закрепление и реакция на первом сообщении
  await openMenu(page, edited);
  await page.getByTestId('chat-menu-pin').click();
  await expect(page.getByTestId('chat-pinned-bar')).toContainText(edited);
  await openMenu(page, edited);
  await page.getByTestId('chat-menu-emoji').first().click();
  const reaction = page.getByTestId('chat-msg').filter({ hasText: edited }).getByTestId('chat-reaction');
  await expect(reaction).toBeVisible();
  await expect(reaction).toHaveAttribute('data-mine', 'true');

  // избранное
  await openMenu(page, edited);
  await page.getByTestId('chat-menu-star').click();
  await expect(page.getByTestId('chat-msg').filter({ hasText: edited }).getByTestId('chat-msg-starred')).toBeVisible();

  // удалить у меня: строка исчезает совсем, подпись честная
  const b = `второе ${stamp()}`;
  await send(page, b);
  await openMenu(page, b);
  await page.getByTestId('chat-menu-delete').click();
  await expect(page.getByTestId('chat-delete-msg-dialog')).toContainText('у собеседников оно останется');
  await page.getByTestId('chat-confirm-delete-me').click();
  await expect(page.getByTestId('chat-msg').filter({ hasText: b })).toHaveCount(0);
  await expect(toast).toContainText('Удалено на этом устройстве');

  // удалить у всех: остаётся серая строка «Сообщение удалено»
  const c = `третье ${stamp()}`;
  await send(page, c);
  await openMenu(page, c);
  await page.getByTestId('chat-menu-delete').click();
  await page.getByTestId('chat-confirm-delete-all').click();
  await expect(page.getByTestId('chat-msg-deleted')).toHaveCount(1);
  await expect(page.getByText(c)).toHaveCount(0);

  // правка, закрепление, реакция и избранное не откатываются опросом: запускаем его при задержанном ответе
  const firedAfter = polls.fulfilled;
  await triggerPoll(page);
  await expect.poll(() => polls.fulfilled, { timeout: 15_000 }).toBeGreaterThan(firedAfter);
  await afterPaint(page);
  await expect(page.getByTestId('chat-msg-text').filter({ hasText: edited })).toBeVisible();
  await expect(page.getByTestId('chat-pinned-bar')).toContainText(edited);
  await expect(page.getByTestId('chat-msg').filter({ hasText: edited }).getByTestId('chat-reaction')).toBeVisible();
  await expect(page.getByTestId('chat-msg-deleted')).toHaveCount(1);
  await expect(page.getByTestId('chat-msg').filter({ hasText: b })).toHaveCount(0);

  // «Избранные сообщения»: на телефоне кнопка в шапке списка «Все чаты», из переписки — стрелка «назад»
  await page.getByTestId('chat-back').click();
  await page.getByTestId('chat-starred-btn-mobile').click();
  await expect(page.getByTestId('chat-starred-item').filter({ hasText: edited })).toBeVisible();
  await page.getByTestId('chat-starred-open').first().click();
  await expect(page.getByTestId('chat-starred-panel')).toHaveCount(0);
  await expect(page.getByTestId('chat-msg').filter({ hasText: edited })).toBeVisible();
  await page.getByTestId('chat-back').click();
  await page.getByTestId('chat-starred-btn-mobile').click();
  await page.getByTestId('chat-starred-remove').first().click();
  await expect(page.getByTestId('chat-starred-empty')).toBeVisible();
  // закрытие возвращает туда, откуда открыли (к списку)
  await page.getByTestId('chat-starred-close').click();
  await expect(page.getByTestId('chat-list-pane')).toBeVisible();
  await page.getByTestId('chat-list-item').filter({ hasText: title }).click();

  // открепить
  await page.getByTestId('chat-unpin').click();
  await expect(page.getByTestId('chat-pinned-bar')).toHaveCount(0);

  // очистить историю у меня
  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-clear').click();
  await expect(page.getByTestId('chat-clear-dialog')).toContainText('у собеседников они останутся');
  await page.getByTestId('chat-confirm-clear-me').click();
  await expect(page.getByTestId('chat-empty')).toBeVisible();
  await expect(toast).toContainText('История очищена на этом устройстве');
});

test('чат: «Отменить отправку» убирает только что отправленное у всех', async ({ page }) => {
  await openFreshChat(page);
  const text = `ошибся ${stamp()}`;
  await send(page, text);
  await openMenu(page, text);
  await page.getByTestId('chat-menu-undo').click();
  await expect(page.getByTestId('chat-msg-deleted')).toHaveCount(1);
  await expect(page.getByText(text)).toHaveCount(0);
});

test('чат: очистить историю у всех доступно создателю чата', async ({ page }) => {
  await openFreshChat(page);
  const text = `для очистки ${stamp()}`;
  await send(page, text);
  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-clear').click();
  await expect(page.getByTestId('chat-confirm-clear-all')).toBeVisible();
  await page.getByTestId('chat-confirm-clear-all').click();
  await expect(page.getByText(text)).toHaveCount(0);
  await expect(page.locator('#toast')).toContainText('История очищена у всех');
});

test('чат: «скрыть чат» убирает его из списка без красных плашек', async ({ page }) => {
  const title = await openFreshChat(page);
  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-hide').click();
  await expect(page.getByTestId('chat-hide-dialog')).toBeVisible();
  await page.getByTestId('chat-confirm-hide').click();
  await expect(page.getByRole('button', { name: title })).toHaveCount(0);
  await expect(page.locator('#toast')).toContainText('Чат скрыт на этом устройстве');
});
