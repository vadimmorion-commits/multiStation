import { test, expect, Page, Locator } from '@playwright/test';

// Тестовые записи крошечные, а мелкие звуковые файлы по умолчанию скрыты (галочка «Звуки»).
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem('multistation_show_sounds_v1', '1')));

// Выбор оболочки из шапки и Настроек; «Воздушная»: без бокового меню, нижний док с «Ещё».

const KEY = 'multistation_dpp_settings_v1';
const PHONE = { width: 390, height: 844 };
const SMALL = { width: 360, height: 740 };
const DESK = { width: 1280, height: 800 };
const DOCK = ['Обзор', 'Чаты', 'Медиа', 'Файлы', 'Сеть', 'Ещё'];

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

const stored = (page: Page) => page.evaluate((k) => JSON.parse(localStorage.getItem(k) || '{}'), KEY);
const shellIs = (page: Page, id: string) => expect(page.locator(`[data-shell="${id}"]`)).toHaveCount(1);
const toggle = (page: Page) => page.getByTestId('header-shell-toggle');
const picker = (page: Page) => page.getByTestId('shell-picker');
const dock = (page: Page) => page.getByTestId('air-dock');
const dockButton = (page: Page, name: string | RegExp) => dock(page).getByRole('button', { name }).first();
const title = (page: Page) => page.getByTestId('header-title');
const overflow = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
const cut = (l: Locator) => l.evaluate((e) => Math.max(e.scrollWidth - e.clientWidth, e.scrollHeight - e.clientHeight - 1));
/** Телефон: кнопок окна Windows (трей, выключение) там нет. */
const asPhone = (page: Page) => page.route('**/api/app/tray', (route) => route.fulfill({ json: { supported: false, in_tray: false } }));
const box = async (l: Locator) => (await l.boundingBox())!;

test('шапка: окно «Вид оболочки», три карточки, отметка на текущей; Esc, крестик и «Назад» закрывают', async ({ page }) => {
  await open(page, DESK);
  await toggle(page).click();
  await expect(picker(page)).toContainText('Вид оболочки');
  await expect(picker(page)).toContainText('Переключает сразу');
  await expect(picker(page).locator('[data-testid^="shell-pick-"]')).toHaveCount(3);
  await expect(page.getByTestId('shell-pick-classic')).toHaveAttribute('aria-pressed', 'true');
  await expect(picker(page).locator('[aria-pressed="true"]')).toHaveCount(1);
  await expect(picker(page)).not.toContainText('Сбросить');
  await page.keyboard.press('Escape');
  await expect(picker(page)).toHaveCount(0);
  await toggle(page).click();
  await picker(page).getByRole('button', { name: 'Закрыть' }).click();
  await expect(picker(page)).toHaveCount(0);
  await page.locator('aside').getByRole('button', { name: 'Настройки' }).click();
  await toggle(page).click();
  await page.goBack();
  await expect(picker(page)).toHaveCount(0);
  await expect(title(page)).toContainText('Настройки');
});

test('«Воздушная»: выбор из шапки, док, «Ещё», «Назад», Alt+H, перезагрузка', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await open(page, DESK);
  await toggle(page).click();
  await page.getByTestId('shell-pick-dock').click();
  await shellIs(page, 'dock');
  await expect(picker(page)).toHaveCount(0);
  await expect(page.locator('aside')).toHaveCount(0);
  await expect(page.locator('#toast')).toContainText('Оболочка: Воздушная');
  await expect(page.getByTestId('header-brand')).toBeVisible();
  await expect(dock(page).locator(':scope > button, :scope > div > button')).toHaveCount(DOCK.length);
  for (const [i, name] of DOCK.entries()) await expect(dock(page).locator('button').nth(i)).toContainText(name.split(' ')[0]);
  await expect(dock(page)).not.toContainText('Кинотеатр');
  await expect(dock(page).locator('[aria-current="page"]')).toContainText('Обзор');

  await dockButton(page, /Файлы/).click();
  await expect(title(page)).toContainText('Файлы');
  await dockButton(page, 'Ещё').click();
  const more = page.getByTestId('dock-more');
  for (const name of ['Заметки', 'Резервные', 'мой ПК', 'Настройки', 'Справка']) await expect(more).toContainText(name);
  await page.goBack();
  await expect(more).toHaveCount(0);
  await expect(title(page)).toContainText('Файлы');
  await dockButton(page, 'Ещё').click();
  await page.keyboard.press('Escape');
  await expect(more).toHaveCount(0);
  await dockButton(page, 'Ещё').click();
  await page.getByTestId('dock-more-scrim').click({ position: { x: 20, y: 300 } });
  await expect(more).toHaveCount(0);
  await dockButton(page, 'Ещё').click();
  await more.getByRole('button', { name: 'Справка' }).click();
  await expect(more).toHaveCount(0);
  await expect(title(page)).toContainText('Справка');
  await page.getByTestId('nav-back').click();
  await expect(title(page)).toContainText('Файлы');
  await page.getByTestId('nav-home').click();
  await expect(title(page)).toContainText('Обзор');
  await dockButton(page, /Сеть/).click();
  await page.keyboard.press('Alt+h');
  await expect(title(page)).toContainText('Обзор');

  // «Ещё»: язык и тема
  await dockButton(page, 'Ещё').click();
  const mode = () => page.locator('html').getAttribute('data-mode');
  const before = await mode();
  await page.getByTestId('dock-theme').click();
  expect(await mode()).not.toBe(before);
  await page.getByTestId('dock-lang').click();
  await expect(dock(page)).toContainText('More');

  // выдвижное меню на широком экране и крестик в нём
  await page.locator('header button[aria-label="Menu"]').click();
  await page.getByTestId('drawer-close').click();
  await expect(page.getByRole('navigation', { name: 'Primary' })).toHaveCount(0);

  // Android после сканирования кода нажимает на [data-nav="network"]
  await page.evaluate(() => (document.querySelector('[data-nav="network"]') as HTMLElement).click());
  await expect(title(page)).toContainText('Network');

  await page.reload();
  await shellIs(page, 'dock');
  await expect(dock(page)).toBeVisible();
  expect((await stored(page)).uiShell).toBe('dock');
  expect(errors).toEqual([]);
});

test('«Воздушная»: скрытые разделы не появляются ни в доке, ни в «Ещё»', async ({ page }) => {
  await open(page, DESK, { uiShell: 'dock', hiddenSections: ['media', 'backups'] });
  await expect(dock(page)).not.toContainText('Медиа');
  await dockButton(page, 'Ещё').click();
  await expect(page.getByTestId('dock-more')).not.toContainText('Резервные');
  await expect(page.getByTestId('dock-more')).toContainText('Справка');
});

test('«Воздушная», детский профиль: те же пункты, разделы открываются с прежними подсказками', async ({ page }) => {
  await page.route('**/api/roles/policy', (route) => route.fulfill({ json: { policy: { role: 'child', restrictions: {} } } }));
  await open(page, DESK, { uiShell: 'dock' });
  await expect(dock(page).locator('button')).toHaveCount(DOCK.length);
  await dockButton(page, 'Ещё').click();
  await page.getByTestId('dock-more').getByRole('button', { name: /Резервные/ }).click();
  await expect(page.getByTestId('child-notice-backups')).toBeVisible();
});

test('«Воздушная»: счётчик непрочитанных на пункте дока', async ({ page }) => {
  await page.route('**/api/chats', (route) =>
    route.request().method() === 'GET'
      ? route.fulfill({ json: { chats: [{ conversation_id: 'conv-s-1', title: 'Анна', kind: 'direct', unread: 3, message_count: 1, last_at: new Date().toISOString() }] } })
      : route.continue(),
  );
  await page.route('**/api/chats/*/messages', (route) => route.fulfill({ json: { messages: [] } }));
  await open(page, DESK, { uiShell: 'dock' });
  await expect(dockButton(page, /Чаты/)).toContainText('3');
});

for (const size of [{ width: 1024, height: 768 }, DESK]) {
  test(`«Воздушная» ${size.width}px с декором: мини-плеер, уведомление и кнопка декора над доком, меню не занимает места`, async ({ page }) => {
    await page.route(/\/api\/media\/local(\?|$)/, (route) =>
      route.fulfill({
        json: {
          items: [{ id: 'mock-a', title: 'Песня.mp3', path: 'C:/music/Песня.mp3', kind: 'audio', size: 1000, mtime: 1_700_000_000, created_at: '2026-01-01T00:00:00Z' }],
          tags_pending: 0,
        },
      }),
    );
    await open(page, size, { uiShell: 'dock', ambientStyle: 'atmosphere', ambientTheme: 'christmas', ambientPanelEnabled: true });
    await dockButton(page, /Медиа/).click();
    await page.getByRole('button', { name: 'Музыка', exact: true }).first().click();
    await page.getByRole('button', { name: /^(Играть|Play)$/ }).first().click();
    await dockButton(page, /Обзор/).click();
    const top = (await box(dock(page))).y;
    const player = page.getByRole('region', { name: 'Глобальный мини-плеер' });
    await expect(player).toBeVisible();
    const p = await box(player);
    expect(p.y + p.height).toBeLessThanOrEqual(top);
    expect(p.x).toBeLessThanOrEqual(24);
    const d = await box(page.getByTestId('ambient-panel-toggle'));
    expect(d.y + d.height).toBeLessThanOrEqual(p.y);
    expect(d.x).toBeLessThanOrEqual(24);
    // уведомление
    await toggle(page).click();
    await page.getByTestId('shell-pick-dock').click();
    const t = await box(page.locator('#toast'));
    expect(t.y + t.height).toBeLessThanOrEqual(top);
    // чаты занимают экран и не заезжают под док и плеер
    await dockButton(page, /Чаты/).click();
    const chats = await box(page.getByTestId('chats-root'));
    expect(chats.y + chats.height).toBeLessThanOrEqual((await box(player)).y + 1);
    expect(await overflow(page)).toBeLessThanOrEqual(1);
  });
}

test('домашний экран: мини-плеер не отступает на ширину бокового меню', async ({ page }) => {
  await page.route(/\/api\/media\/local(\?|$)/, (route) =>
    route.fulfill({
      json: { items: [{ id: 'mock-a', title: 'Песня.mp3', path: 'C:/music/Песня.mp3', kind: 'audio', size: 1000, mtime: 1_700_000_000, created_at: '2026-01-01T00:00:00Z' }], tags_pending: 0 },
    }),
  );
  await open(page, DESK, { uiShell: 'launcher' });
  await page.getByTestId('launcher-track').click();
  const player = page.getByRole('region', { name: 'Глобальный мини-плеер' });
  expect((await box(player)).x).toBeLessThanOrEqual(24);
});

for (const size of [SMALL, PHONE]) {
  test(`телефон ${size.width}px: окно листом снизу, отдельный вид и его сброс, «Воздушная» без дока`, async ({ page }) => {
    await asPhone(page);
    await open(page, size);
    await shellIs(page, 'launcher');
    await toggle(page).click();
    await expect(picker(page)).toContainText('для этого телефона');
    const sheet = await box(picker(page));
    expect(sheet.x).toBe(0);
    expect(sheet.width).toBe(size.width);
    expect(Math.round(sheet.y + sheet.height)).toBe(size.height);
    await page.getByRole('button', { name: 'Сбросить отдельный вид телефона' }).click();
    await shellIs(page, 'classic');
    expect((await stored(page)).mobileUiShell).toBe('same');

    await toggle(page).click();
    await expect(picker(page)).not.toContainText('Сбросить');
    await page.getByTestId('shell-pick-launcher').click();
    await shellIs(page, 'launcher');
    await expect(page.getByTestId('launcher-home')).toBeVisible();
    expect([(await stored(page)).uiShell, (await stored(page)).mobileUiShell]).toEqual(['classic', 'launcher']);

    await toggle(page).click();
    await page.getByTestId('shell-pick-dock').click();
    await shellIs(page, 'dock');
    expect([(await stored(page)).uiShell, (await stored(page)).mobileUiShell]).toEqual(['dock', 'same']);
    await expect(dock(page)).toBeHidden();
    await expect(page.getByRole('navigation', { name: 'Mobile Navigation' }).getByRole('button')).toHaveCount(5);
    expect(await overflow(page)).toBeLessThanOrEqual(1);

    // поворот/широкое окно — появляется док, обратно — исчезает вместе с «Ещё»
    await page.setViewportSize(DESK);
    await dockButton(page, 'Ещё').click();
    await page.setViewportSize(size);
    await expect(page.getByTestId('dock-more')).toHaveCount(0);
  });
}

for (const size of [DESK, SMALL, PHONE]) {
  test(`Настройки ${size.width}px: три карточки и отдельный вид телефона`, async ({ page }) => {
    await open(page, size, { uiShell: 'classic', mobileUiShell: 'same' });
    if (size !== DESK) await page.locator('header button[aria-label="Menu"]').click();
    await page.getByRole('navigation', { name: 'Primary' }).last().getByRole('button', { name: 'Настройки' }).click();
    await page.getByRole('button', { name: 'Вид и темы' }).first().click();
    const section = page.getByTestId('shell-settings');
    await expect(section.locator('[data-testid^="shell-card-"]')).toHaveCount(3);
    await expect(page.getByTestId('shell-card-classic')).toHaveAttribute('aria-pressed', 'true');
    await page.getByTestId('shell-card-dock').click();
    await shellIs(page, 'dock');
    await expect(page.getByTestId('shell-card-dock')).toHaveAttribute('aria-pressed', 'true');
    await page.getByTestId('shell-card-launcher').click();
    // из Настроек на плитки не уводит
    await expect(section).toBeVisible();
    await shellIs(page, 'launcher');
    expect(await overflow(page)).toBeLessThanOrEqual(1);
    await page.getByTestId('layout-extra-toggle').click();
    const phoneRow = page.getByRole('group', { name: 'Оболочка для телефона' });
    await phoneRow.getByRole('button', { name: 'Классика' }).click();
    expect((await stored(page)).mobileUiShell).toBe('classic');
    await shellIs(page, size === DESK ? 'launcher' : 'classic');
    if (size === DESK) {
      await section.getByRole('button', { name: 'Открыть плитки' }).click();
      await expect(page.getByTestId('launcher-home')).toBeVisible();
    }
  });
}

test('название раздела в шапке не обрезается, в том числе с кнопками окна Windows', async ({ page }) => {
  test.setTimeout(120_000);
  const sections = ['overview', 'chats', 'media', 'cinema', 'files', 'workspace', 'network', 'backups', 'devices', 'settings', 'help'];
  for (const shell of ['classic', 'dock', 'launcher']) {
    for (const width of [360, 390, 1024, 1280]) {
      await page.setViewportSize({ width, height: 780 });
      await page.goto(process.env.DPP_URL!);
      await page.evaluate(([k, s]) => localStorage.setItem(k, JSON.stringify({ uiShell: s, mobileUiShell: 'same' })), [KEY, shell]);
      await page.reload();
      await page.waitForLoadState('networkidle');
      await expect(page.getByTestId('header-shutdown')).toBeVisible();
      for (const id of sections) {
        // переход через поиск работает одинаково во всех оболочках и на всех ширинах
        await page.evaluate((s) => window.history.pushState({ ms: { section: s, mediaTab: 'video', depth: 1 } }, ''), id);
        await page.evaluate(() => window.dispatchEvent(new PopStateEvent('popstate', { state: window.history.state })));
        await expect(page.locator(`main [class*="ms-page-enter"]`)).toBeVisible();
        expect(await cut(title(page)), `${shell} ${width} ${id}`).toBeLessThanOrEqual(0);
        expect(await overflow(page), `${shell} ${width} ${id}`).toBeLessThanOrEqual(1);
      }
    }
  }
});
