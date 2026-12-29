import { test, expect, Page } from '@playwright/test';

// Домашний экран из плиток: по умолчанию на телефоне, по выбору на широком экране; «Назад», клавиатура, скрытые разделы.

const KEY = 'multistation_dpp_settings_v1';
const PHONE = { width: 390, height: 844 };
const DESK = { width: 1280, height: 800 };
const SIZES = [PHONE, DESK];
const TILES = ['overview', 'chats', 'media', 'cinema', 'files', 'explorer', 'workspace', 'network', 'backups', 'devices', 'settings', 'help'];

async function open(page: Page, size: { width: number; height: number }, settings?: Record<string, unknown>) {
  await page.setViewportSize(size);
  if (settings) {
    await page.addInitScript(
      ([k, v]) => {
        if (!localStorage.getItem(k)) localStorage.setItem(k, v);
      },
      [KEY, JSON.stringify(settings)],
    );
  }
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

const home = (page: Page) => page.getByTestId('launcher-home');
const tile = (page: Page, id: string) => page.getByTestId(`tile-${id}`).locator(':scope > button');
const current = (page: Page) => page.locator('header [aria-current="page"]');
const overflow = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
const shownTiles = (page: Page) =>
  page.locator('[data-testid^="tile-"]:has(> button)').evaluateAll((els) => els.map((e) => e.getAttribute('data-testid')!.slice(5)));

for (const size of SIZES) {
  const settings = size === DESK ? { uiShell: 'launcher' } : undefined;

  test.describe(`домашний экран ${size.width}px`, () => {
    test('все разделы плитками, каждая открывает свой раздел, «Назад» возвращает', async ({ page }) => {
      test.setTimeout(90_000);
      const errors: string[] = [];
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
      await open(page, size, settings);
      await expect(home(page)).toBeVisible();
      expect(await shownTiles(page)).toEqual(TILES);
      expect(await overflow(page)).toBeLessThanOrEqual(1);
      await expect(page.getByTestId('nav-back')).toHaveCount(0);
      for (const id of TILES) {
        // у левого верхнего угла: середину плитки «Чаты» занимают строки чатов, они открывают сам чат
        await tile(page, id).click({ position: { x: 24, y: 24 } });
        await expect(home(page)).toHaveCount(0);
        await expect(current(page)).not.toHaveText('Домашний экран');
        expect(await overflow(page), id).toBeLessThanOrEqual(1);
        await page.getByTestId('nav-back').click();
        await expect(home(page)).toBeVisible();
        await expect(page.getByTestId('nav-back')).toHaveCount(0);
      }
      expect(errors).toEqual([]);
    });

    test('клавиатура: Tab и Enter открывают плитку, Alt+← назад, Alt+H домой', async ({ page }) => {
      await open(page, size, settings);
      await tile(page, 'overview').focus();
      await page.keyboard.press('Tab');
      await expect(tile(page, 'chats')).toBeFocused();
      await page.keyboard.press('Enter');
      await expect(current(page)).toHaveText('Чаты');
      await page.keyboard.press('Alt+ArrowLeft');
      await expect(home(page)).toBeVisible();
      await tile(page, 'files').focus();
      await page.keyboard.press('Space');
      await expect(current(page)).toHaveText('Файлы и документы');
      await page.keyboard.press('Alt+h');
      await expect(home(page)).toBeVisible();
    });

    test('системная «Назад» идёт по шагам, а открытое окно сначала закрывается', async ({ page }) => {
      await open(page, size, settings);
      await tile(page, 'network').click();
      await page.keyboard.press('Control+K');
      await page.keyboard.type('Настройки');
      await page.keyboard.press('Enter');
      await expect(current(page)).toHaveText('Настройки');
      await page.goBack();
      await expect(current(page)).toHaveText('Сеть и каналы');
      // меню открыто: «Назад» закрывает его и не меняет раздел
      await page.locator('header button[aria-label="Menu"]').click();
      await expect(page.getByRole('navigation', { name: 'Primary' }).last()).toBeVisible();
      await page.goBack();
      await expect(page.locator('div.fixed.inset-0.z-40')).toHaveCount(0);
      await expect(current(page)).toHaveText('Сеть и каналы');
      await page.goBack();
      await expect(home(page)).toBeVisible();
    });
  });
}

test('телефон: нижнее меню «Домой / Поиск / Настройки», подробностей в плитках нет', async ({ page }) => {
  await open(page, PHONE);
  const nav = page.getByRole('navigation', { name: 'Mobile Navigation' });
  await expect(nav.getByRole('button')).toHaveText(['Домой', 'Поиск', 'Настройки']);
  await expect(nav.locator('[aria-current="page"]')).toHaveText('Домой');
  await nav.getByRole('button', { name: 'Поиск' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await nav.getByRole('button', { name: 'Настройки' }).click();
  await expect(nav.locator('[aria-current="page"]')).toHaveText('Настройки');
  await nav.getByRole('button', { name: 'Домой' }).click();
  await expect(home(page)).toBeVisible();
  await expect(page.getByTestId('tile-chat').first()).toBeHidden();
});

test('широкий экран по умолчанию — боковое меню и «Обзор», плиток нет', async ({ page }) => {
  await open(page, DESK);
  await expect(page.locator('aside nav [aria-current="page"]')).toHaveText('Обзор');
  await expect(home(page)).toHaveCount(0);
  await expect(page.getByRole('navigation', { name: 'Primary' }).getByRole('button', { name: 'Домашний экран' })).toHaveCount(0);
});

test('оболочка меняется в Настройках сразу и переживает перезагрузку; ссылка возвращает классический вид', async ({ page }) => {
  await open(page, DESK);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: 'Внешний вид' }).first().click();
  await page.getByTestId('shell-card-launcher').click();
  await expect(page.locator('aside')).toHaveCount(0);
  await page.getByTestId('nav-home').click();
  await expect(home(page)).toBeVisible();
  await page.reload();
  await expect(home(page)).toBeVisible();
  await home(page).getByRole('button', { name: 'Классический вид с боковым меню' }).click();
  await expect(page.locator('aside nav [aria-current="page"]')).toHaveText('Обзор');
  const stored = await page.evaluate((k) => JSON.parse(localStorage.getItem(k)!), KEY);
  expect([stored.uiShell, stored.mobileUiShell]).toEqual(['classic', 'launcher']);
});

test('телефон с классической оболочкой: прежние пять пунктов и «Обзор»', async ({ page }) => {
  await open(page, PHONE, { mobileUiShell: 'classic' });
  const nav = page.getByRole('navigation', { name: 'Mobile Navigation' });
  await expect(nav.getByRole('button')).toHaveCount(5);
  await expect(nav.locator('[aria-current="page"]')).toHaveText('Обзор');
  await expect(home(page)).toHaveCount(0);
});

test('скрытые разделы не появляются ни плиткой, ни полосой «продолжить»', async ({ page }) => {
  await open(page, PHONE, { hiddenSections: ['media', 'backups'] });
  await expect(home(page)).toBeVisible();
  expect(await shownTiles(page)).toEqual(TILES.filter((x) => x !== 'media' && x !== 'backups'));
  await expect(page.getByTestId('launcher-track')).toHaveCount(0);
  await expect(page.getByTestId('launcher-video')).toHaveCount(0);
});

test('нет семьи и пустой узел: честные подписи, без выдуманных чисел', async ({ page }) => {
  await page.route('**/api/status', async (route) => {
    const body = await (await route.fetch()).json();
    await route.fulfill({ json: { ...body, network: null, devices: [] } });
  });
  for (const [url, key] of [['chats', 'chats'], ['files', 'files'], ['backups', 'backups']]) {
    await page.route(`**/api/${url}`, (route) => (route.request().method() === 'GET' ? route.fulfill({ json: { [key]: [] } }) : route.continue()));
  }
  await open(page, DESK, { uiShell: 'launcher' });
  await expect(page.getByTestId('tile-network')).toContainText('Семья ещё не создана');
  await expect(page.getByTestId('tile-chats')).toContainText('Пока нет чатов');
  await expect(page.getByTestId('tile-files')).toContainText('Пока нет файлов');
  await expect(page.getByTestId('tile-backups')).toContainText('Копий пока нет');
  await expect(page.getByTestId('tile-badge')).toHaveCount(0);
});

test('плитка «Чаты»: непрочитанные и переход сразу в переписку из строки чата', async ({ page }) => {
  const at = new Date().toISOString();
  await page.route('**/api/chats', (route) =>
    route.request().method() === 'GET'
      ? route.fulfill({ json: { chats: [{ conversation_id: 'conv-h-anna', title: 'Анна', kind: 'direct', unread: 3, message_count: 1, last_at: at }] } })
      : route.continue(),
  );
  await page.route('**/api/chats/*/messages', (route) => route.fulfill({ json: { messages: [] } }));
  await page.route('**/api/chats/*/read', (route) => route.fulfill({ json: { marked: 0 } }));
  // средняя ширина с настройкой «на телефоне»: подробности в плитках видны, чат открывается сразу перепиской
  await open(page, { width: 900, height: 800 });
  await expect(page.getByTestId('tile-chats')).toContainText('Непрочитанных: 3');
  await expect(page.getByTestId('tile-badge')).toHaveText('3');
  await page.getByTestId('tile-chat').first().click();
  await expect(page.getByTestId('chat-header-title')).toHaveText('Анна');
  await expect(page.getByTestId('chats-root')).toHaveAttribute('data-mobile-view', 'thread');
});

test('детский профиль: те же плитки, что и в меню, разделы открываются с прежними подсказками', async ({ page }) => {
  await page.route('**/api/roles/policy', (route) => route.fulfill({ json: { policy: { role: 'child', restrictions: {} } } }));
  await open(page, PHONE);
  expect(await shownTiles(page)).toEqual(TILES);
  await tile(page, 'backups').click();
  await expect(page.getByTestId('child-notice-backups')).toBeVisible();
  await page.goBack();
  await tile(page, 'settings').click();
  await expect(page.getByTestId('child-notice-settings')).toBeVisible();
});

test('Android: после сканирования кода «Сеть» открывается по [data-nav] из любого раздела', async ({ page }) => {
  await open(page, PHONE);
  await tile(page, 'help').click();
  await page.evaluate(() => (document.querySelector('[data-nav="network"]') as HTMLElement).click());
  await expect(current(page)).toHaveText('Сеть и каналы');
});

test('декор включён: плитки нажимаются, по ширине помещается', async ({ page }) => {
  for (const size of SIZES) {
    await open(page, size, { uiShell: 'launcher', ambientStyle: 'atmosphere', ambientTheme: 'christmas' });
    await expect(page.locator('[data-ambient-theme]').first()).toBeAttached();
    expect(await overflow(page)).toBeLessThanOrEqual(1);
    await tile(page, 'help').click();
    await expect(current(page)).toHaveText('Справка');
    await page.goBack();
    await expect(home(page)).toBeVisible();
  }
});

test('кнопка в шапке меняет плитки на боковое меню и обратно', async ({ page }) => {
  await open(page, { width: 500, height: 780 });
  await expect(home(page)).toBeVisible();
  await page.getByTestId('header-shell-toggle').click();
  await page.getByTestId('shell-pick-classic').click();
  await expect(home(page)).toHaveCount(0);
  expect(await overflow(page)).toBeLessThanOrEqual(1);
  await page.getByTestId('header-shell-toggle').click();
  await page.getByTestId('shell-pick-launcher').click();
  await expect(page.locator('[data-shell="launcher"]')).toHaveCount(1);
  // узкое окно Windows с кнопками трея и выключения: переключатель убран, чтобы не резать название раздела
  await expect(page.getByTestId('header-shutdown')).toBeVisible();
  await page.setViewportSize({ width: 390, height: 780 });
  await expect(page.getByTestId('header-shell-toggle')).toBeHidden();
  // в приложении на телефоне этих кнопок нет, и переключатель остаётся
  await page.getByTestId('header-shutdown').evaluate((e) => e.remove());
  await expect(page.getByTestId('header-shell-toggle')).toBeVisible();
});
