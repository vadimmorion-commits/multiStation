import { test, expect, Page } from '@playwright/test';

// Свои источники видео в Настройках: добавить, изменить, выбрать, удалить, импорт из файла, детский профиль.

async function open(page: Page, width = 1280) {
  await page.setViewportSize({ width, height: 844 });
  await page.addInitScript(() => {
    localStorage.setItem('multistation_dpp_settings_v1', JSON.stringify({ uiShell: 'classic', mobileUiShell: 'classic' }));
  });
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  if (width < 1024) await page.locator('header button[aria-label="Menu"]').click();
  await page.getByRole('navigation', { name: 'Primary' }).last().getByRole('button', { name: 'Настройки' }).click();
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Видео', exact: true }).click();
}

const panel = (page: Page) => page.getByTestId('video-sources');
const rows = (page: Page) => panel(page).locator('ul > li');
const active = (page: Page) => panel(page).getByLabel('Активный источник');
const file = (name: string, text: string) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text, 'utf-8') });

async function fill(page: Page, name: string, url: string, submit = 'Добавить') {
  await panel(page).getByLabel('Название').fill(name);
  await panel(page).getByLabel('Адрес').fill(url);
  await panel(page).locator('form').getByRole('button', { name: submit, exact: true }).click();
}

async function clear(page: Page) {
  await page.evaluate(async () => {
    const { sources } = await (await fetch('/api/video-sources')).json();
    for (const s of sources) await fetch(`/api/video-sources/${s.id}`, { method: 'DELETE' });
  });
}

test.describe.configure({ mode: 'serial' });

test('пустой список, добавление, ошибки, изменение, выбор и удаление', async ({ page }) => {
  await open(page);
  await expect(panel(page)).toContainText('Список источников пуст');
  await panel(page).getByRole('button', { name: 'Добавить источник' }).click();
  await expect(panel(page).getByLabel('Адрес')).toHaveValue('');
  await fill(page, '', 'http://example.com/a');
  await expect(panel(page).locator('form')).toContainText('Укажите название');
  await fill(page, 'Первый', 'ftp://example.com/a');
  await expect(panel(page).locator('form')).toContainText('http:// или https://');
  await fill(page, 'Первый', 'http://example.com/a');
  await expect(rows(page)).toHaveCount(1);
  await expect(panel(page).locator('form')).toHaveCount(0);

  await panel(page).getByRole('button', { name: 'Добавить источник' }).click();
  await fill(page, 'Повтор', 'http://example.com/a');
  await expect(panel(page).locator('form')).toContainText('уже есть');
  await fill(page, 'Второй', 'https://example.com/b');
  await expect(rows(page)).toHaveCount(2);

  await expect(active(page)).not.toContainText('Второй');
  await active(page).click();
  await page.getByRole('option', { name: 'Второй' }).click();
  await rows(page).nth(1).getByRole('button', { name: 'Изменить' }).click();
  await fill(page, 'Второй новый', 'https://example.com/b2', 'Сохранить');
  await expect(rows(page).nth(1)).toContainText('https://example.com/b2');

  await page.reload();
  await open(page);
  await expect(active(page)).toContainText('Второй новый');

  await panel(page).getByRole('button', { name: 'Удалить Второй новый' }).click();
  await panel(page).getByRole('button', { name: 'Нет' }).click();
  await expect(rows(page)).toHaveCount(2);
  await panel(page).getByRole('button', { name: 'Удалить Второй новый' }).click();
  await panel(page).getByRole('button', { name: 'Точно удалить' }).click();
  await expect(rows(page)).toHaveCount(1);
  await expect(active(page)).not.toContainText('Второй');
  await clear(page);
});

for (const width of [1280, 390]) {
  test(`импорт из файла ${width}px: добавленное и пропущенное с причинами`, async ({ page }) => {
    await open(page, width);
    const input = page.getByTestId('video-sources-file');
    const result = page.getByTestId('video-sources-import-result');
    await input.setInputFiles(file('list.txt', 'http://example.com/1\nКино | https://example.com/2\nhttp://example.com/1\nмусор\n'));
    await expect(result).toContainText('Добавлено: 2. Пропущено: 2.');
    await expect(result).toContainText('уже есть в списке: 1 (№ в файле 3)');
    await expect(result).toContainText('не адрес http/https: 1 (№ в файле 4)');
    await expect(rows(page)).toHaveCount(2);

    const long = `http://example.com/${'long'.repeat(100)}`;
    await input.setInputFiles(file('list.json', JSON.stringify([{ name: 'J'.repeat(100), url: long }])));
    await expect(result).toContainText('Добавлено: 1. Пропущено: 0.');
    expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);

    await input.setInputFiles(file('bad.json', '[{'));
    await expect(panel(page)).toContainText('не JSON-массив');
    await expect(result).toHaveCount(0);
    await input.setInputFiles(file('big.txt', 'a'.repeat(256 * 1024 + 1)));
    await expect(panel(page)).toContainText('Файл больше 256 КБ');
    await expect(rows(page)).toHaveCount(3);
    await clear(page);
  });
}

test('детский профиль: ни списка, ни кнопок, узел отвечает отказом', async ({ page }) => {
  await open(page);
  await panel(page).getByRole('button', { name: 'Добавить источник' }).click();
  await fill(page, 'Взрослый', 'http://example.com/adult');
  await expect(rows(page)).toHaveCount(1);
  const set = (role: string) =>
    page.evaluate(async (role) => {
      const post = (path: string, method: string, body: unknown) =>
        fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      await post('/api/parent/password', 'POST', { password: 'parent-pass' });
      await post('/api/parent/unlock', 'POST', { password: 'parent-pass' });
      return (await post('/api/roles/policy', 'PUT', { role })).status;
    }, role);
  try {
    expect(await set('child')).toBe(200);
    await page.reload();
    await open(page);
    await expect(page.getByTestId('child-notice-video-sources')).toBeVisible();
    await expect(panel(page)).not.toContainText('example.com');
    await expect(panel(page).getByRole('button')).toHaveCount(0);
    expect(await page.evaluate(async () => (await fetch('/api/video-sources')).status)).toBe(403);
  } finally {
    await set('adult');
    await clear(page);
  }
});
