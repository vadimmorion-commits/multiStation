import { test, expect, Page } from '@playwright/test';

// Экран «Сеть и каналы»: настоящие данные семьи, код приглашения, QR, ожидающие устройства.
// Тесты идут на одном узле подряд. Создание семьи неизбежно меняет состояние узла (сети уже не будет «нет»):
// features.spec.ts ('контакты…') и так создаёт сеть, если её нет, а остальные тесты от наличия сети не зависят.
// Тест учитывает оба случая: сети ещё нет (создаём) и сеть уже есть (пропускаем создание).

// Образец, который раньше был зашит в интерфейс вместо настоящего кода.
const OLD_SAMPLE = 'dpp://invite/eyJuZXR3b3JrIjoi0JzQvtGPINGB0LXRgtGMIiwiYWRkciI6Imh0dHA6Ly8xOTIuMTY4LjAuMjQ1OjQwMDAiLCJ5Z2ciOiJbMjAxOjRmOGE6OTFjMjo6MV06NDAwMCJ9';

async function api(page: Page, path: string, method = 'GET', body?: unknown) {
  return page.evaluate(
    async ([p, m, b]: any) => {
      const r = await fetch(p, { method: m, headers: b ? { 'Content-Type': 'application/json' } : undefined, body: b ? JSON.stringify(b) : undefined });
      return { status: r.status, json: await r.json().catch(() => null) };
    },
    [path, method, body],
  );
}

function watch(page: Page) {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => m.type() === 'error' && problems.push('console: ' + m.text()));
  page.on('response', (r) => r.status() >= 500 && problems.push(`${r.status()} ${r.url()}`));
  return problems;
}

async function openNetwork(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
  await expect(page.getByRole('heading', { name: 'Сеть и отказоустойчивые каналы связи' })).toBeVisible();
}

test('семья: создание, настоящий код приглашения, QR и пустое «Ждут подключения»', async ({ page }) => {
  const problems = watch(page);
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await openNetwork(page);

  const before = await api(page, '/api/status');
  const hadNetwork = !!before.json.network;
  const familyName = 'Семья e2e';

  if (!hadNetwork) {
    // Сети нет: показан блок «Создать семью» и форма входа по коду, а образца кода нет.
    const create = page.getByTestId('family-create');
    await expect(create).toBeVisible();
    await expect(page.getByTestId('family-join')).toBeVisible();
    await expect(page.getByTestId('invite-code')).toHaveCount(0);
    const submit = create.getByRole('button', { name: 'Создать семью' });
    await expect(submit).toBeDisabled(); // пустое название
    await create.getByLabel('Название семьи').fill(familyName);
    await submit.click();
    await expect(page.getByTestId('family-name')).toHaveText(familyName);
  } else {
    await expect(page.getByTestId('family-name')).toHaveText(String(before.json.network[1]));
  }

  // Настоящий код приглашения (не образец), он разбирается и указывает на эту сеть.
  const status = (await api(page, '/api/status')).json;
  const code = await page.getByTestId('invite-code').inputValue();
  expect(code.startsWith('dpp://invite/')).toBe(true);
  expect(code).not.toBe(OLD_SAMPLE);
  const payloadPart = code.slice('dpp://invite/'.length).split('.')[0];
  const payload = JSON.parse(Buffer.from(payloadPart.replace(/-/g, '+').replace(/_/g, '/'), 'base64').toString('utf8'));
  expect(payload.network_id).toBe(status.network[0]);
  expect(payload.network_name).toBe(status.network[1]);
  expect(payload.invite_signature.length).toBeGreaterThan(40);

  // Кнопка копирования копирует именно этот код.
  await page.getByTestId('invite-copy').click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(code);

  // QR-код — встроенный SVG с непустым рисунком.
  const qr = page.getByTestId('invite-qr');
  await expect(qr).toBeVisible();
  expect(await qr.evaluate((el) => el.tagName.toLowerCase())).toBe('svg');
  expect(((await qr.locator('path').getAttribute('d')) || '').length).toBeGreaterThan(200);

  // Пустое состояние «Ждут подключения» и отсутствие имитаций.
  const pending = page.getByTestId('family-pending');
  await expect(pending.getByRole('heading', { name: /Ждут подключения/ })).toBeVisible();
  await expect(page.getByTestId('pending-empty')).toBeVisible();
  await expect(page.getByTestId('pending-device')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Тест: входящий стук|Simulate Knock/ })).toHaveCount(0);

  // Это устройство в списке, отключить себя нельзя.
  const mine = page.getByTestId('family-device').filter({ hasText: 'Это устройство' });
  await expect(mine).toHaveCount(1);
  await expect(mine.getByRole('button', { name: 'Отключить устройство' })).toHaveCount(0);

  expect(problems).toEqual([]);
});

test('чёрный список: добавление и снятие идут через настоящий API', async ({ page }) => {
  await openNetwork(page);
  await page.getByRole('tab', { name: 'Чёрный список' }).click();
  const panel = page.getByTestId('blacklist-panel');
  await expect(panel).toBeVisible();
  const source = '203.0.113.77';
  await panel.getByLabel('Кого заблокировать').fill(source);
  await panel.getByRole('button', { name: 'Заблокировать', exact: true }).click();
  await expect(panel.getByText(source).first()).toBeVisible();
  expect((await api(page, '/api/security/blacklist')).json.items.some((i: any) => i.source === source)).toBe(true);
  await panel.locator(`[data-source="${source}"]`).getByRole('button', { name: 'Разблокировать' }).click();
  await expect.poll(async () => (await api(page, '/api/security/blacklist')).json.items.some((i: any) => i.source === source)).toBe(false);
});

test('каналы связи: Yggdrasil и Tor показаны как «в разработке» без переключателей, проб с выдуманными задержками нет', async ({ page }) => {
  await openNetwork(page);
  await page.getByRole('tab', { name: 'Каналы связи' }).click();
  await expect(page.getByRole('switch', { name: /Локальная сеть/ })).toBeVisible();
  await expect(page.getByRole('switch', { name: /Yggdrasil/ })).toHaveCount(0);
  await expect(page.getByRole('switch', { name: /Tor/ })).toHaveCount(0);
  await expect(page.getByText('В разработке').first()).toBeVisible();
  await expect(page.getByRole('button', { name: /Проверить канал/ })).toHaveCount(0);
});

test('узкий экран: экран семьи без горизонтальной прокрутки', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openNetwork(page);
  await expect(page.getByTestId('family-header').or(page.getByTestId('family-empty'))).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});
