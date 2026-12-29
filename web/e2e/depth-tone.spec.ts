import { test, expect, type Page } from '@playwright/test';

// «Объём», «Тон» и матовое стекло карточек: значения по умолчанию, переключение и сохранение.

async function openAppearance(page: Page) {
  await page.getByRole('button', { name: 'Настройки', exact: true }).first().click();
  await page.locator('main [data-scroll-tabs] button', { hasText: /Оформление|Внешний вид/ }).first().click();
}

test('объём «приподнято», средний тон и без размытия по умолчанию; выбор применяется и сохраняется', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto(process.env.DPP_URL!);
  const html = page.locator('html');
  await expect(html).toHaveAttribute('data-depth', 'elevated');
  await expect(html).toHaveAttribute('data-tone', 'balanced');
  await expect(html).toHaveAttribute('data-card-blur', 'false');

  await openAppearance(page);
  await page.locator('[data-depth-option="expressive"]').click();
  await page.locator('[data-tone-option="rich"]').click();
  await page.getByTestId('card-blur').check();
  await page.reload();
  await expect(html).toHaveAttribute('data-depth', 'expressive');
  await expect(html).toHaveAttribute('data-tone', 'rich');
  await expect(html).toHaveAttribute('data-card-blur', 'true');
});

test('матовое стекло: только карточки страницы поверх декора, не окна и не карточка с открытым внутри окном', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto(process.env.DPP_URL!);
  await expect(page.locator('main')).toBeVisible();
  const probe = () =>
    page.evaluate(() => {
      const main = document.querySelector('main')!;
      const make = (cls: string, inner = '') => {
        const el = document.createElement('div');
        el.className = cls;
        el.innerHTML = inner;
        main.append(el);
        const v = getComputedStyle(el).backdropFilter;
        el.remove();
        return v;
      };
      return { card: make('ms-card'), dialog: make('ms-card fixed'), holder: make('ms-card', '<div class="fixed"></div>') };
    });
  expect(await probe()).toEqual({ card: 'none', dialog: 'none', holder: 'none' });
  await page.evaluate(() => {
    document.documentElement.setAttribute('data-ambient-active', 'true');
    document.documentElement.setAttribute('data-card-blur', 'true');
  });
  const on = await probe();
  expect(on.card).toContain('blur');
  expect(on.dialog).toBe('none');
  expect(on.holder).toBe('none');
});
