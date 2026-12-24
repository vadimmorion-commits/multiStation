import { test, expect, Page } from '@playwright/test';

// Чаты (этап 2 переноса дизайна): на телефоне два экрана «Все чаты» → переписка → «←», фильтры списка,
// «Сбросить фильтр»; на широком экране две колонки и поле ввода целиком в окне. Список чатов подменён, чтобы
// были непрочитанные, личные и групповые чаты; плашка «Неофициальная сборка» показывается всегда.

type Row = { conversation_id: string; title: string; kind: 'direct' | 'group'; unread: number; last_body: string };

function mockChats(page: Page) {
  const rows: Row[] = [
    { conversation_id: 'conv-l-anna', title: 'Анна Петрова', kind: 'direct', unread: 2, last_body: 'привет' },
    { conversation_id: 'conv-l-family', title: 'Семья', kind: 'group', unread: 0, last_body: 'ужин в семь' },
    { conversation_id: 'conv-l-dacha', title: '🌿 Дача', kind: 'group', unread: 4, last_body: 'полить грядки' },
  ];
  const at = new Date().toISOString();
  return Promise.all([
    page.route('**/api/release/status', (route) => route.fulfill({ json: { state: 'unofficial' } })),
    page.route('**/api/chats', (route) =>
      route.request().method() === 'GET'
        ? route.fulfill({ json: { chats: rows.map((r) => ({ ...r, message_count: 1, last_at: at })) } })
        : route.continue(),
    ),
    page.route('**/api/chats/*/messages', (route) =>
      route.request().method() === 'GET' ? route.fulfill({ json: { messages: [] } }) : route.continue(),
    ),
    page.route('**/api/chats/*/read', (route) => {
      const id = decodeURIComponent(route.request().url().split('/api/chats/')[1].split('/')[0]);
      const row = rows.find((r) => r.conversation_id === id);
      if (row) row.unread = 0;
      return route.fulfill({ json: { marked: 0 } });
    }),
  ]).then(() => rows);
}

async function openChats(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
  await expect(page.getByTestId('chat-list-item')).toHaveCount(3);
}

const titles = (page: Page) => page.getByTestId('chat-list-item').locator('span.truncate.font-semibold').allTextContents();
const pageScroll = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollHeight - document.documentElement.clientHeight);

test.describe('чаты 390px', () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test('список → переписка → «←» → список; счётчики; страница не прокручивается при плашке', async ({ page }) => {
    await mockChats(page);
    await openChats(page);
    const root = page.getByTestId('chats-root');
    const list = page.getByTestId('chat-list-pane');
    const thread = page.getByTestId('chat-thread-pane');

    await expect(page.getByTestId('build-warning')).toBeVisible();
    await expect(root).toHaveAttribute('data-mobile-view', 'list');
    await expect(list).toBeVisible();
    await expect(thread).toBeHidden();
    await expect(page.getByText('Все чаты', { exact: true })).toBeVisible();
    await expect(page.getByTestId('chat-total-unread')).toHaveText('6');
    // круглый аватар с инициалами (эмодзи в названии пропускается)
    await expect(page.getByTestId('chat-list-item').filter({ hasText: 'Дача' }).locator('[aria-hidden="true"]').first()).toHaveText('ДА');
    await expect(page.getByTestId('chat-list-item').filter({ hasText: 'Анна' }).locator('[aria-hidden="true"]').first()).toHaveText('АП');
    expect(await pageScroll(page)).toBeLessThanOrEqual(1);

    await page.getByTestId('chat-list-item').filter({ hasText: 'Анна Петрова' }).click();
    await expect(root).toHaveAttribute('data-mobile-view', 'thread');
    await expect(list).toBeHidden();
    await expect(thread).toBeVisible();
    await expect(page.getByTestId('chat-header-title')).toHaveText('Анна Петрова');
    // «←» показывает непрочитанное в других чатах (Дача: 4)
    await expect(page.getByTestId('chat-back-unread')).toHaveText('4');
    await expect(page.getByTestId('chat-back')).toHaveAccessibleName('Ко всем чатам: непрочитанных в других чатах — 4');

    // поле ввода целиком над нижним меню, страница не прокручивается
    const input = (await page.getByTestId('chat-input-mobile').boundingBox())!;
    const nav = (await page.getByRole('navigation', { name: 'Mobile Navigation' }).boundingBox())!;
    expect(input.y + input.height).toBeLessThanOrEqual(nav.y);
    expect(await pageScroll(page)).toBeLessThanOrEqual(1);

    // поиск по тексту — только внутри открытого чата
    await page.getByTestId('chat-search-btn').click();
    await expect(page.getByPlaceholder('Найти слово в этом чате...')).toBeVisible();

    await page.getByTestId('chat-back').click();
    await expect(root).toHaveAttribute('data-mobile-view', 'list');
    await expect(list).toBeVisible();
    await expect(thread).toBeHidden();
    await expect(page.getByTestId('chat-total-unread')).toHaveText('4');
  });

  test('фильтры «Непрочит.», «Личные», «Группы» и «Сбросить фильтр»', async ({ page }) => {
    const rows = await mockChats(page);
    await openChats(page);
    await expect(page.getByTestId('chat-filter-all')).toHaveAttribute('aria-pressed', 'true');

    await page.getByTestId('chat-filter-unread').click();
    await expect(page.getByTestId('chat-filter-unread')).toHaveAttribute('aria-pressed', 'true');
    const unread = rows.filter((r) => r.unread > 0).map((r) => r.title);
    await expect.poll(() => titles(page)).toEqual(unread);

    await page.getByTestId('chat-filter-direct').click();
    await expect.poll(() => titles(page)).toEqual(['Анна Петрова']);

    await page.getByTestId('chat-filter-group').click();
    await expect.poll(() => titles(page)).toEqual(['Семья', '🌿 Дача']);

    // ничего не найдено: подпись и «Сбросить фильтр» возвращают весь список и очищают поиск
    const search = page.getByTestId('chat-list-search');
    await expect(search).toHaveAttribute('placeholder', 'Поиск по названию чата...');
    await search.fill('Анна');
    await expect(page.getByTestId('chat-list-empty')).toContainText('Чаты не найдены');
    await page.getByTestId('chat-filter-reset').click();
    await expect(page.getByTestId('chat-list-item')).toHaveCount(3);
    await expect(search).toHaveValue('');
    await expect(page.getByTestId('chat-filter-all')).toHaveAttribute('aria-pressed', 'true');

    // поиск в списке идёт по названию, а не по тексту сообщений
    await search.fill('грядки');
    await expect(page.getByTestId('chat-list-item')).toHaveCount(0);
    await search.fill('дач');
    await expect.poll(() => titles(page)).toEqual(['🌿 Дача']);
  });
});

test('чаты 390px: переписка открывается у последнего сообщения, хотя грузилась за списком', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockChats(page);
  const base = Date.now() - 3_600_000;
  const messages = Array.from({ length: 30 }, (_, i) => ({
    message_id: `srv-${i}`,
    sender_device_id: 'dev-anna',
    sender_name: 'Анна',
    body: `сообщение номер ${i}`,
    created_at: new Date(base + i * 1000).toISOString(),
    mine: false,
    reactions: [],
  }));
  await page.route('**/api/chats/*/messages', (route) => route.fulfill({ json: { messages } }));
  await openChats(page);
  // сообщения первого чата уже загружены, пока виден только список
  await expect(page.getByTestId('chat-msg')).toHaveCount(30);
  await expect(page.getByTestId('chat-thread-pane')).toBeHidden();
  await page.getByTestId('chat-list-item').first().click();
  await expect(page.getByText('сообщение номер 29', { exact: true })).toBeInViewport();
});

test('чаты 390px: новый чат создаётся из списка и сразу открывается', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(process.env.DPP_URL!);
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
  await page.reload();
  await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
  const title = `Новый ${Date.now().toString(36)}`;
  await page.getByTestId('chat-new-mobile').click();
  await page.locator('form input[type="text"]').fill(title);
  await page.locator('form button[type="submit"]').click();
  await expect(page.getByTestId('chats-root')).toHaveAttribute('data-mobile-view', 'thread');
  await expect(page.getByTestId('chat-header-title')).toHaveText(title);
});

test('шапка: название раздела не обрезано на 390 и 1024px', async ({ page }) => {
  for (const [width, height] of [[390, 844], [1024, 768]]) {
    await page.setViewportSize({ width, height });
    await mockChats(page);
    await openChats(page);
    const title = page.locator('header span.truncate', { hasText: 'Чаты и звонки' }).first();
    await expect(title).toBeVisible();
    // ждём, пока появятся кнопки «Свернуть» и «Выключить»: с ними места меньше всего
    await expect(page.getByTestId('header-shutdown')).toBeVisible();
    expect(await title.evaluate((e) => e.scrollWidth - e.clientWidth), `${width}px`).toBeLessThanOrEqual(1);
  }
});

/** Сообщения по одному своему и одному чужому в каждом чате: у них есть меню действий (id с узла). */
async function mockMessages(page: Page) {
  await page.route('**/api/chats/*/messages', (route) => {
    const id = decodeURIComponent(route.request().url().split('/api/chats/')[1].split('/')[0]);
    const row = (n: string, mine: boolean) => ({
      message_id: `srv-${id}-${n}`,
      sender_device_id: mine ? 'dev-me' : 'dev-other',
      sender_name: mine ? 'Я' : 'Анна',
      body: `${mine ? 'моё' : 'чужое'} в ${id}`,
      created_at: new Date().toISOString(),
      mine,
      delivery_status: 'delivered',
      reactions: [],
    });
    return route.fulfill({ json: { messages: [row('1', false), row('2', true)] } });
  });
}

async function messageAction(page: Page, text: string, action: string) {
  await page.getByTestId('chat-msg').filter({ hasText: text }).getByTestId('chat-msg-menu-btn').click();
  await page.getByTestId(`chat-menu-${action}`).click();
}

const item = (page: Page, title: string) => page.getByTestId('chat-list-item').filter({ hasText: title });

/** Скрытие чата: узел убирает его из списка. */
async function mockHide(page: Page, rows: Row[]) {
  await page.route('**/api/chats/*?scope=me', (route) => {
    const id = decodeURIComponent(new URL(route.request().url()).pathname.split('/').pop()!);
    const i = rows.findIndex((r) => r.conversation_id === id);
    if (i >= 0) rows.splice(i, 1);
    return route.fulfill({ json: { ok: true } });
  });
}

async function hideOpenChat(page: Page) {
  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-hide').click();
  await page.getByTestId('chat-confirm-hide').click();
}

test('чаты 390px: после скрытия чата соседний остаётся непрочитанным, пока его не открыли', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const rows = await mockChats(page);
  await mockHide(page, rows);
  const reads: string[] = [];
  page.on('request', (r) => {
    if (r.url().endsWith('/read')) reads.push(r.url());
  });
  await openChats(page);
  await item(page, 'Семья').click();
  await hideOpenChat(page);
  await expect(page.getByTestId('chats-root')).toHaveAttribute('data-mobile-view', 'list');
  await expect(page.locator('#toast')).toContainText('Чат скрыт');
  await expect(page.getByTestId('chat-list-item')).toHaveCount(2);
  await expect(item(page, 'Дача').getByTestId('chat-unread-badge')).toHaveText('4');
  expect(reads.filter((u) => u.includes('dacha'))).toEqual([]);
  // а когда открыли — прочитан
  await item(page, 'Дача').click();
  await expect.poll(() => reads.filter((u) => u.includes('dacha')).length).toBe(1);
});

test('чаты 390px: «←» и возврат в тот же чат сохраняют ответ, правку и поиск; в другой чат они не переходят', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockChats(page);
  await mockMessages(page);
  await openChats(page);
  await item(page, 'Анна').click();
  await messageAction(page, 'чужое в conv-l-anna', 'reply');
  await messageAction(page, 'моё в conv-l-anna', 'edit');
  await page.getByTestId('chat-edit-input').fill('правлю');
  await page.getByTestId('chat-search-btn').click();
  const search = page.getByPlaceholder('Найти слово в этом чате...');
  await search.fill('conv-l-anna');
  const quote = page.getByText('Ответ для');
  await expect(quote).toBeVisible();

  await page.getByTestId('chat-back').click();
  await item(page, 'Анна').click();
  await expect(quote).toBeVisible();
  await expect(search).toHaveValue('conv-l-anna');
  await expect(page.getByTestId('chat-edit-input')).toHaveValue('правлю');

  await page.getByTestId('chat-back').click();
  await item(page, 'Семья').click();
  await expect(page.getByTestId('chat-msg')).toHaveCount(2);
  await expect(quote).toHaveCount(0);
  await expect(search).toHaveCount(0);
  await expect(page.getByTestId('chat-edit-input')).toHaveCount(0);
});

test('чаты 1280px: ответ из скрытого чата не остаётся в соседнем', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const rows = await mockChats(page);
  await mockMessages(page);
  await mockHide(page, rows);
  await openChats(page);
  await item(page, 'Анна').click();
  await messageAction(page, 'чужое в conv-l-anna', 'reply');
  await expect(page.getByText('Ответ для')).toBeVisible();
  await hideOpenChat(page);
  await expect(page.getByTestId('chat-header-title')).toHaveText('Семья');
  await expect(page.getByText('Ответ для')).toHaveCount(0);
});

test('чаты 390px: если чат создать не удалось, переписка потом не открывается сама', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const rows = await mockChats(page);
  await page.route('**/api/chats', (route) =>
    route.request().method() === 'POST' ? route.fulfill({ status: 500, json: { error: 'сбой' } }) : route.fallback(),
  );
  await openChats(page);
  await page.getByTestId('chat-new-mobile').click();
  await page.locator('form input[type="text"]').fill('Не создастся');
  const failed = page.waitForResponse((r) => r.request().method() === 'POST' && r.url().endsWith('/api/chats'));
  await page.locator('form button[type="submit"]').click();
  await failed;
  await expect(page.locator('#toast')).toBeVisible();
  // активный чат удалили на другом устройстве: приложение само выбирает другой, но список остаётся на экране
  rows.shift();
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(page.getByTestId('chat-list-item')).toHaveCount(2);
  await page.waitForTimeout(300);
  await expect(page.getByTestId('chats-root')).toHaveAttribute('data-mobile-view', 'list');
});

test.describe('чаты 1280px', () => {
  test.use({ viewport: { width: 1280, height: 700 } });

  test('две колонки, поле ввода и кнопка «Отправить» целиком в окне высотой 700', async ({ page }) => {
    await mockChats(page);
    // остаётся одна плашка «Неофициальная сборка»; разовые карточки статистики и установки убраны
    await page.route('**/api/analytics/telemetry', (route) =>
      route.request().method() === 'GET' ? route.fulfill({ json: { notice_required: false } }) : route.continue(),
    );
    await page.route('**/api/app/install', (route) => route.fulfill({ json: { notice: false, mode: 'installed', windows: true } }));
    await openChats(page);
    await page.getByTestId('chat-list-item').filter({ hasText: 'Семья' }).click();
    const list = (await page.getByTestId('chat-list-pane').boundingBox())!;
    const thread = (await page.getByTestId('chat-thread-pane').boundingBox())!;
    expect(thread.x).toBeGreaterThanOrEqual(list.x + list.width - 1);
    expect(Math.abs(thread.y - list.y)).toBeLessThanOrEqual(1);
    await expect(page.getByTestId('chat-back')).toBeHidden();
    await expect(page.getByTestId('chat-list-item').filter({ hasText: 'Семья' })).toHaveAttribute('aria-current', 'true');

    const box = (await page.getByPlaceholder('Напишите сообщение', { exact: false }).boundingBox())!;
    const send = (await page.getByRole('button', { name: 'Отправить' }).boundingBox())!;
    expect(box.y + box.height).toBeLessThanOrEqual(700);
    expect(send.y + send.height).toBeLessThanOrEqual(700);
    expect(await pageScroll(page)).toBeLessThanOrEqual(1);
  });
});
