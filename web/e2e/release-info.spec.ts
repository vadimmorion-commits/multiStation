import { test, expect } from '@playwright/test';
import { openBlock } from './settings-blocks';

// Версия в шапке, «Что нового» с архивом и кнопка «показать пароль».

test('версия в шапке открывает «Что нового»: три выпуска и архив', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const version = page.getByTestId('header-version');
  await expect(version).toBeVisible();
  await expect(version).toHaveText(/^v\d+\.\d+\.\d+ · \d\d\.\d\d \d\d:\d\d$/);
  await version.click();
  const news = page.getByTestId('whats-new');
  await expect(news).toBeVisible();
  const entries = news.getByTestId('whats-new-entry');
  await expect(entries.filter({ visible: true })).toHaveCount(3);
  await expect(entries.first()).toContainText((await version.innerText()).split(' ')[0]);
  await news.getByTestId('whats-new-archive').locator('summary').click();
  expect(await entries.filter({ visible: true }).count()).toBeGreaterThan(3);
});

test('на телефоне версия видна и шапка не шире экрана', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await page.goto(process.env.DPP_URL!);
  await expect(page.getByTestId('header-version')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
});

test('набранный пароль можно посмотреть', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByTestId('header-version').click();
  await page.getByRole('tab', { name: /Безопасность/ }).or(page.getByRole('button', { name: /^Безопасность/ })).first().click();
  await openBlock(page, 'sec-password-accordion');
  const field = page.getByTestId('new-password');
  await field.fill('Пароль Qwerty 1');
  await expect(field).toHaveAttribute('type', 'password');
  const eye = field.locator('xpath=following-sibling::button');
  await eye.click();
  await expect(field).toHaveAttribute('type', 'text');
  await eye.click();
  await expect(field).toHaveAttribute('type', 'password');
});

test('кнопка «Телеканалы» в кинотеатре ведёт к плейлистам', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 420 });
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Кинотеатр' }).first().click();
  await page.getByTestId('cinema-tv').click();
  await expect(page.getByTestId('iptv-add-open')).toBeVisible();
  await page.getByTestId('cinema-tab-sources').click();
  await expect(page.getByTestId('iptv-add-open')).toBeHidden();
});

test('дополнение «Торрент-ТВ»: сначала предупреждение, без нажатия ничего не скачивается', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const set = (enabled: boolean) =>
    page.evaluate(async (enabled) => {
      const now = await (await fetch('/api/engine')).json();
      await fetch('/api/engine', { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ...now, enabled }) });
    }, enabled);
  await set(true);
  await page.getByRole('button', { name: 'Кинотеатр' }).first().click();
  await page.getByTestId('cinema-manage').click();
  const addon = page.getByTestId('engine-addon');
  await addon.getByTestId('addon-open').click();
  await expect(addon.getByTestId('addon-confirm')).toContainText('раздаёт этот фильм другим');
  await expect(addon).toContainText('не установлен', { ignoreCase: true });
  await addon.getByRole('button', { name: 'Отмена' }).click();
  await expect(addon.getByTestId('addon-confirm')).toHaveCount(0);
  await set(false);
});
