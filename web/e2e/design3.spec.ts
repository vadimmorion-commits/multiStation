import { test, expect, Page } from '@playwright/test';
import { SHOW_FILE_DELETE } from '../src/lib/hiddenFeatures';

// Перенос нового макета: компоновка, схема сети, список файлов и «Кинотеатр».

const DESK = { width: 1280, height: 850 };
const PHONE = { width: 390, height: 800 };

async function open(page: Page, size = DESK) {
  await page.setViewportSize(size);
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

const nav = (page: Page, name: string) => page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name }).first();

const noSideScroll = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

test('компоновка: плотность, ширина и свёрнутое меню применяются и переживают перезагрузку', async ({ page }) => {
  await open(page);
  await nav(page, 'Настройки').click();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Вид и темы' }).first().click();
  const box = page.getByTestId('layout-settings');
  await expect(box).toBeVisible();
  const html = page.locator('html');
  const rail = page.locator('[data-rail="true"]');
  const buttons = box.locator('button[aria-pressed="false"]');
  const before = await html.getAttribute('data-density');
  const total = await buttons.count();
  expect(total).toBeGreaterThan(3);
  await box.getByRole('button', { name: 'Плотная' }).click();
  await expect(html).not.toHaveAttribute('data-density', before ?? '');
  const density = await html.getAttribute('data-density');

  await page.getByTestId('sidebar-collapse').click();
  await expect(rail).toHaveCount(1);
  await page.reload();
  await page.waitForLoadState('networkidle');
  await expect(rail).toHaveCount(1);
  await expect(html).toHaveAttribute('data-density', density!);
  expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
  await page.getByTestId('sidebar-collapse').click();
  await expect(rail).toHaveCount(0);
});

const FILES = {
  files: [
    { file_id: 'a', name: 'alpha.pdf', size: 3000, owner_device_id: 'dev', tags: 'document', chunks: 1, created_at: '2026-01-03T10:00:00Z' },
    { file_id: 'b', name: 'beta.zip', size: 9000, owner_device_id: 'dev', tags: '', chunks: 1, created_at: '2026-01-01T10:00:00Z' },
    { file_id: 'c', name: 'gamma.txt', size: 100, owner_device_id: 'dev', tags: '', chunks: 1, created_at: '2026-01-02T10:00:00Z' },
  ],
};

async function openFiles(page: Page, size = DESK) {
  await page.route('**/api/files', async (r) => {
    if (r.request().method() !== 'GET') return r.continue();
    // Файл «alpha» — этого устройства, остальные чужие: удалить можно только свой.
    const status = await (await r.fetch({ url: new URL('/api/status', r.request().url()).toString() })).json();
    const files = FILES.files.map((f) => (f.file_id === 'a' ? { ...f, owner_device_id: status.identity.device_id } : f));
    return r.fulfill({ json: { files } });
  });
  await open(page, size);
  if (size.width < 1024) await page.getByRole('button', { name: 'Файлы и документы' }).last().click();
  else await nav(page, 'Файлы и документы').click();
}

const names = (page: Page) => page.locator('main tbody tr td:first-child > div:first-child');

test('файлы: сортировка по колонкам, простой список, группировка; вид запоминается', async ({ page }) => {
  await openFiles(page);
  await expect(names(page)).toContainText(['alpha.pdf', 'beta.zip', 'gamma.txt']);
  await page.getByRole('button', { name: /^Размер/ }).click();
  await expect(names(page)).toContainText(['beta.zip', 'alpha.pdf', 'gamma.txt']);
  await page.getByRole('button', { name: /^Добавлен/ }).click();
  await expect(names(page)).toContainText(['beta.zip', 'gamma.txt', 'alpha.pdf']);
  await expect(page.locator('main tbody')).toContainText(/2026-01-01 \d\d:00/);

  await page.getByRole('button', { name: 'Простой список' }).click();
  await expect(page.locator('main table')).toHaveCount(0);
  await page.getByTestId('files-sort').selectOption('name');
  await page.getByRole('button', { name: 'Дерево' }).click();
  await expect(page.getByText('Дерево папок')).toBeVisible();

  await page.reload();
  await page.waitForLoadState('networkidle');
  await nav(page, 'Файлы и документы').click();
  await expect(page.getByRole('button', { name: 'Простой список' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('button', { name: 'Дерево' })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('files-sort')).toHaveValue('name');

  await page.getByRole('button', { name: 'Папки', exact: true }).click();
  await expect(page.locator('main')).toContainText('Без папки');
  if (!SHOW_FILE_DELETE) {
    await expect(page.getByTitle('Удалить')).toHaveCount(0);
    return;
  }
  // кнопка есть только у своего файла, удаление спрашивает подтверждение
  await expect(page.locator('main').getByTitle('Удалить')).toHaveCount(1);
  await page.locator('main').getByTitle('Удалить').click();
  await expect(page.getByTestId('file-delete-dialog')).toBeVisible();
});

test('кинотеатр: пустой список, свои источники, прямой файл и «открыть отдельно» с подтверждением', async ({ page }) => {
  await open(page);
  await nav(page, 'Кинотеатр').click();
  await page.getByTestId('cinema-tab-sources').click();
  await expect(page.getByTestId('cinema-empty')).toBeVisible();
  await page.getByRole('button', { name: 'Добавить источник' }).click();
  const panel = page.getByTestId('video-sources');
  await expect(panel).toBeVisible();

  for (const [name, url] of [
    ['Свой ролик', 'https://media.invalid/film.mp4'],
    ['Мой плейлист', 'http://user:secret@tv.invalid/list.m3u?key=secret'],
  ]) {
    await panel.getByRole('button', { name: 'Добавить источник' }).click();
    await panel.getByLabel('Название').fill(name);
    await panel.getByLabel('Адрес').fill(url);
    await panel.getByRole('button', { name: 'Добавить', exact: true }).click();
    await expect(panel.getByRole('listitem').filter({ hasText: name })).toBeVisible();
  }

  try {
    await nav(page, 'Кинотеатр').click();
    const cards = page.getByTestId('cinema-source');
    await expect(cards).toHaveCount(2);
    // в карточках только имя сервера, без логина и ключа
    await expect(page.getByTestId('cinema')).not.toContainText('secret');
    const list = cards.filter({ hasText: 'Мой плейлист' });
    await expect(list.getByRole('button', { name: 'Смотреть' })).toHaveCount(0);
    await list.getByRole('button', { name: 'Открыть отдельно' }).click();
    await expect(list).toContainText('Открыть адрес на tv.invalid');
    await list.getByRole('button', { name: 'Отмена' }).click();

    await cards.filter({ hasText: 'Свой ролик' }).getByRole('button', { name: 'Смотреть' }).click();
    await expect(page.getByTestId('cinema-player').locator('video')).toHaveAttribute('src', 'https://media.invalid/film.mp4');
    await expect(page.getByTestId('cinema-play-error')).toBeVisible();
    await page.getByRole('button', { name: 'Закрыть плеер' }).click();
    await expect(page.getByTestId('cinema-player')).toHaveCount(0);

    // мост Android: подтверждает сам, ссылка передаётся как есть
    await page.evaluate(() => {
      (window as any).opened = [];
      (window as any).__dppMedia = { openExternal: (u: string) => ((window as any).opened.push(u), true) };
    });
    await list.getByRole('button', { name: 'Открыть отдельно' }).click();
    expect(await page.evaluate(() => (window as any).opened)).toEqual(['http://user:secret@tv.invalid/list.m3u?key=secret']);

    await page.setViewportSize(PHONE);
    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
  } finally {
    await page.setViewportSize(DESK);
    await nav(page, 'Настройки').click();
    await page.locator('main [data-scroll-tabs] button', { hasText: 'Видео' }).click();
    for (const name of ['Свой ролик', 'Мой плейлист']) {
      await panel.getByRole('button', { name: `Удалить ${name}` }).click();
      await panel.getByRole('button', { name: 'Точно удалить' }).click();
    }
    await expect(panel.getByRole('listitem')).toHaveCount(0);
  }
});

test('кинотеатр в детском профиле закрыт, список источников не запрашивается', async ({ page }) => {
  let calls = 0;
  await page.route('**/api/roles/policy', (r) => r.fulfill({ json: { policy: { role: 'child', restrictions: {} } } }));
  await page.route('**/api/video-sources', (r) => {
    calls += 1;
    return r.fulfill({ status: 403, json: { error: 'forbidden', code: 'child_forbidden' } });
  });
  await open(page);
  await nav(page, 'Кинотеатр').click();
  await expect(page.getByTestId('child-notice-cinema')).toBeVisible();
  await expect(page.getByTestId('cinema-source')).toHaveCount(0);
  await expect(page.getByTestId('cinema-manage')).toHaveCount(0);
  // роль читается до первого показа раздела, поэтому запросов нет
  expect(calls).toBe(0);
});
