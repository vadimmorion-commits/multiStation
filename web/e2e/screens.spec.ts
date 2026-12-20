import { test, expect, Page } from '@playwright/test';

const SIZES = [
  { name: '390', width: 390, height: 844 },
  { name: '1280', width: 1280, height: 800 },
];
const SCREENS = [
  'Обзор',
  'Чаты и звонки',
  'Файлы и документы',
  'Заметки и дела',
  'Сеть и каналы',
  'Резервные копии',
  'Положение и мой ПК',
  'Настройки',
  'Справка',
];

function watch(page: Page) {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => m.type() === 'error' && problems.push('console: ' + m.text()));
  page.on('response', (r) => {
    if (r.status() >= 500) problems.push(`${r.status()} ${r.url()}`);
  });
  return problems;
}

async function open(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

async function go(page: Page, label: string) {
  await page.keyboard.press('Control+K');
  await page.keyboard.type(label);
  await page.keyboard.press('Enter');
  // навигация действительно произошла: активный пункт меню совпадает с выбранным
  await expect
    .poll(() => page.evaluate(() => document.querySelector('[aria-current="page"]')?.textContent?.trim() || ''))
    .toBe(label);
}

for (const size of SIZES) {
  test.describe(`экраны ${size.name}px`, () => {
    test.use({ viewport: { width: size.width, height: size.height } });

    for (const label of SCREENS) {
      test(`«${label}»: без ошибок и без горизонтальной прокрутки`, async ({ page }) => {
        const problems = watch(page);
        await open(page);
        await go(page, label);
        await page.waitForLoadState('networkidle');
        const overflow = await page.evaluate(
          () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
        );
        expect(overflow, 'горизонтальная прокрутка').toBeLessThanOrEqual(1);
        expect(problems).toEqual([]);
      });
    }
  });
}
