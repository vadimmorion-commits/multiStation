import { test, expect, Page } from '@playwright/test';

// Тестовые записи крошечные, а мелкие звуковые файлы по умолчанию скрыты (галочка «Звуки»).
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem('multistation_show_sounds_v1', '1')));

// Автопоиск: фото, музыка, видео, документы и книги находятся без выбора файлов (образцы — в global-setup.ts).

test.describe.configure({ mode: 'serial' });

async function open(page: Page) {
  await page.setViewportSize({ width: 1280, height: 850 });
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

const nav = (page: Page, name: string) => page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name }).first();

test('книги находятся сами и переносятся в документы с сохранением выбора', async ({ page }) => {
  await open(page);
  await nav(page, 'Заметки и дела').click();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Библиотека' }).first().click();
  const books = page.getByTestId('device-docs-book');
  await expect(books.getByText('story.epub')).toBeVisible();
  await expect(books.getByText('roman.pdf')).toBeVisible();
  await expect(books.getByText('big-scan.pdf')).toBeVisible();
  await expect(books.getByText('contract.pdf')).toHaveCount(0);

  await books.locator('li', { hasText: 'big-scan.pdf' }).getByRole('button', { name: 'В документы' }).click();
  await expect(books.getByText('big-scan.pdf')).toHaveCount(0);
  await books.getByRole('button', { name: 'Искать снова' }).click();
  await expect(books.getByRole('button', { name: 'Искать снова' })).toBeEnabled();
  await expect(books.getByText('big-scan.pdf')).toHaveCount(0);

  await nav(page, 'Файлы и документы').click();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Документы' }).first().click();
  const docs = page.getByTestId('device-docs-document');
  for (const name of ['contract.pdf', 'letter.docx', 'big-scan.pdf']) await expect(docs.getByText(name)).toBeVisible();
  await docs.getByRole('searchbox').fill('letter');
  await expect(docs.getByText('contract.pdf')).toHaveCount(0);
});

test('сканирование находит маленькие фото, музыку и видео, фоторамка берёт фото из медиатеки', async ({ page }) => {
  await open(page);
  await nav(page, 'Медиа').click();
  await page.getByRole('button', { name: /Сканировать/ }).first().click();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Фото' }).first().click();
  await expect(page.getByRole('img', { name: 'sea.png' }).first()).toBeVisible();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Видео' }).first().click();
  await expect(page.getByText('clip', { exact: false }).first()).toBeVisible();
  await page.locator('main [data-scroll-tabs] button', { hasText: 'Музыка' }).first().click();
  await expect(page.getByText('song', { exact: false }).first()).toBeVisible();

  await page.locator('main [data-scroll-tabs] button', { hasText: 'Фото' }).first().click();
  await page.getByRole('button', { name: /Фоторамка/ }).first().click();
  await expect(page.locator('.pf-root img')).toHaveAttribute('alt', 'sea.png');
  await page.locator('.pf-root').getByRole('button', { name: 'Настройки' }).click();
  await expect(page.getByLabel('Что показывать')).toContainText('Отпуск');
});
