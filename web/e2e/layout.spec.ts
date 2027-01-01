import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test, expect, Page, Locator } from '@playwright/test';
import { SHOW_PHOTO_FAMILY_ACCESS } from '../src/lib/hiddenFeatures';

// Мелочи раскладки: ничего не вылезает по ширине, полосы вкладок прокручиваются, листы и отступы на телефоне.

const SIZES = [
  { name: '390', width: 390, height: 844 },
  { name: '1280', width: 1280, height: 800 },
];
const SECTIONS = [
  'Обзор',
  'Чаты',
  'Медиа',
  'Файлы и документы',
  'Заметки и дела',
  'Сеть и каналы',
  'Резервные копии',
  'Положение и мой ПК',
  'Настройки',
  'Справка',
];
const PRESENCE_TITLE = 'Режим активности и уведомлений';

async function open(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

async function go(page: Page, label: string) {
  await page.keyboard.press('Control+K');
  await page.keyboard.type(label);
  await page.keyboard.press('Enter');
  await expect
    .poll(() => page.evaluate(() => document.querySelector('[aria-current="page"]')?.textContent?.trim() || ''))
    .toBe(label);
}

/** Насколько страница, шапка и основная область шире своего места. */
function overflow(page: Page) {
  return page.evaluate(() =>
    Math.max(
      ...[document.documentElement, document.querySelector('header')!, document.querySelector('main')!].map(
        (e) => e.scrollWidth - e.clientWidth,
      ),
    ),
  );
}

/** Пункт целиком внутри своей полосы (не обрезан и не спрятан за краем). */
function insideStrip(item: Locator) {
  return item.evaluate((el) => {
    const s = el.parentElement!.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    return r.left >= s.left - 1 && r.right <= s.right + 1;
  });
}

const stripItems = (strip: Locator) => strip.locator('button:not([data-scroll-arrow])');

for (const size of SIZES) {
  test.describe(`раскладка ${size.name}px`, () => {
    test.use({ viewport: { width: size.width, height: size.height } });

    test('все разделы и их вкладки помещаются по ширине, до каждой вкладки можно добраться', async ({ page }) => {
      test.setTimeout(180_000);
      const errors: string[] = [];
      page.on('pageerror', (e) => errors.push(e.message));
      await open(page);
      for (const label of SECTIONS) {
        await go(page, label);
        await page.waitForLoadState('networkidle');
        expect(await overflow(page), label).toBeLessThanOrEqual(1);
        const strip = page.locator('main [data-scroll-tabs]').first();
        if (!(await strip.count())) continue;
        const items = stripItems(strip);
        for (let i = 0; i < (await items.count()); i++) {
          const item = items.nth(i);
          await item.click();
          await expect.poll(() => insideStrip(item), `${label}: вкладка ${i}`).toBe(true);
          expect(await overflow(page), `${label}: вкладка ${i}`).toBeLessThanOrEqual(1);
        }
      }
      expect(errors).toEqual([]);
    });

    test('полоса вкладок настроек: стрелки только при переполнении, последняя вкладка достижима', async ({ page }) => {
      await open(page);
      await go(page, 'Настройки');
      const strip = page.locator('main [data-scroll-tabs]').first();
      const right = strip.locator('[data-scroll-arrow="right"]');
      const left = strip.locator('[data-scroll-arrow="left"]');
      const last = stripItems(strip).last();
      const fits = await strip.evaluate((el) => {
        const s = el.querySelector('div.overflow-x-auto')!;
        return s.scrollWidth <= s.clientWidth;
      });
      // Одна строка вкладок (макет 26.12): на широком экране допустимы стрелки, на узком они обязательны.
      if (size.width < 1280) expect(fits).toBe(false);
      await expect(left).toHaveCount(0);
      if (fits) {
        await expect(right).toHaveCount(0);
        return;
      }
      await expect(right).toBeVisible();
      await expect(right).toHaveAccessibleName('Прокрутить вкладки вправо');
      for (let i = 0; i < 8 && (await right.count()); i++) {
        await right.click();
        await page.waitForTimeout(400);
      }
      await expect(right).toHaveCount(0);
      await expect(left).toBeVisible();
      expect(await insideStrip(last)).toBe(true);
      await last.click();
      await expect(stripItems(strip).last()).toHaveClass(/shadow-sm/);
    });

    test('смена раздела с анимацией, при «меньше движения» — без неё', async ({ page }) => {
      await open(page);
      const anim = () => page.locator('.ms-page-enter').evaluate((e) => getComputedStyle(e).animationName);
      expect(await anim()).toBe('ms-page-enter');
      await page.emulateMedia({ reducedMotion: 'reduce' });
      expect(await anim()).toBe('none');
    });

    test('окно «Режим активности»: целиком на экране, закрывается нажатием мимо и Esc', async ({ page }) => {
      await open(page);
      const trigger = page.getByTitle(PRESENCE_TITLE);
      const dialog = page.getByRole('dialog', { name: 'Режим активности' });
      await trigger.click();
      await expect(dialog).toBeFocused();
      const box = (await dialog.boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.y).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(size.width + 1);
      expect(box.y + box.height).toBeLessThanOrEqual(size.height + 1);
      if (size.width < 640) {
        // лист прижат к низу во всю ширину
        expect(box.width).toBeGreaterThanOrEqual(size.width - 1);
        expect(Math.abs(box.y + box.height - size.height)).toBeLessThanOrEqual(1);
      } else {
        expect(box.y).toBeLessThan(80);
      }
      // нажатие мимо окна, ниже шапки
      await page.mouse.click(20, 130);
      await expect(dialog).toHaveCount(0);
      await trigger.click();
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
    });

    test('уведомления закрываются нажатием мимо окна, а не только в полосе шапки', async ({ page }) => {
      await open(page);
      // у кнопки режима активности имя тоже может быть «Уведомления»
      await page.locator('header button[aria-label="Уведомления"]').click();
      const scrim = page.getByTestId('notif-scrim');
      expect((await scrim.boundingBox())!.height).toBeGreaterThanOrEqual(size.height - 1);
      await page.mouse.click(20, size.height - 100);
      await expect(scrim).toHaveCount(0);
    });

    test('отступ под системную полосу: нижнее меню и уведомление поднимаются над ней', async ({ page }) => {
      await open(page);
      await expect(page.locator('meta[name="viewport"]')).toHaveAttribute('content', /viewport-fit=cover/);
      const nav = page.getByRole('navigation', { name: 'Mobile Navigation' });
      // сама полоса в обычном браузере равна нулю, для проверки задаём её вручную
      await page.addStyleTag({ content: 'html{--safe-bottom:34px}' });
      await trigger_toast(page);
      const toast = (await page.locator('#toast').boundingBox())!;
      if (size.width < 1024) {
        const bar = (await nav.boundingBox())!;
        const rem = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
        expect(Math.abs(bar.height - (3.5 * rem + 34))).toBeLessThanOrEqual(1);
        expect(toast.y + toast.height).toBeLessThanOrEqual(bar.y + 1);
        await go(page, 'Чаты');
        // окно чатов заканчивается ровно над нижним меню с отступом, страница не прокручивается
        // (ждём конца анимации появления раздела: она на долю секунды сдвигает окно)
        await expect
          .poll(async () => {
            const chats = (await page.getByTestId('chats-root').boundingBox())!;
            return Math.abs(chats.y + chats.height - (size.height - 3.5 * rem - 34));
          })
          .toBeLessThanOrEqual(1);
        expect(await page.evaluate(() => document.documentElement.scrollHeight - document.documentElement.clientHeight)).toBeLessThanOrEqual(1);
      } else {
        await expect(nav).toBeHidden();
        expect(toast.y + toast.height).toBeLessThanOrEqual(size.height - 34);
      }
    });
  });
}

async function trigger_toast(page: Page) {
  await page.getByTitle(PRESENCE_TITLE).click();
  await page.getByRole('button', { name: /^15 м$/ }).click();
  await page.keyboard.press('Escape');
  await expect(page.locator('#toast')).toBeVisible();
}

test('«Обзор» в две колонки уже на 1024px', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await open(page);
  const media = (await page.locator('[data-widget="media"]').boundingBox())!;
  const devices = (await page.locator('[data-widget="devices"]').boundingBox())!;
  expect(Math.abs(media.y - devices.y)).toBeLessThanOrEqual(1);
  expect(devices.x).toBeGreaterThan(media.x + media.width - 1);
  expect(await overflow(page)).toBeLessThanOrEqual(1);
});

for (const size of SIZES) {
  test(`просмотр фото ${size.name}px: подписи по-русски, кнопки и лента в пределах экрана`, async ({ page }) => {
    await page.setViewportSize(size);
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dpp-e2e-layout-'));
    const png = Buffer.from(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
      'base64',
    );
    const names = Array.from({ length: 12 }, (_, i) => `layout-очень-длинное-название-семейной-фотографии-${String(i).padStart(2, '0')}.png`);
    for (const n of names) fs.writeFileSync(path.join(dir, n), png);
    const setFolders = (folders: string[]) =>
      page.evaluate(async (f) => {
        const r = await fetch('/api/photos/folders', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ folders: f }),
        });
        return r.status;
      }, folders);
    try {
      await open(page);
      expect(await setFolders([dir])).toBe(200);
      await page.reload();
      await page.getByRole('button', { name: 'Медиа' }).first().click();
      await page.getByRole('button', { name: 'Фото', exact: true }).first().click();
      await page.locator(`main img[alt^="layout-"]`).first().click({ timeout: 15_000 });
      const viewer = page.getByRole('dialog');
      await expect(viewer).toBeVisible();
      for (const name of [...(size.width < 640 ? ['Увеличить'] : ['Уменьшить', 'Увеличить']), 'Повернуть', ...(SHOW_PHOTO_FAMILY_ACCESS ? ['Поделиться'] : []), 'Скачать', 'Закрыть', 'Предыдущее фото', 'Следующее фото']) {
        const button = viewer.getByRole('button', { name, exact: true });
        const b = (await button.boundingBox())!;
        expect(b.x, name).toBeGreaterThanOrEqual(0);
        expect(b.x + b.width, name).toBeLessThanOrEqual(size.width + 1);
      }
      // последняя миниатюра достижима стрелкой и видна в ленте
      await page.keyboard.press('ArrowLeft');
      const current = viewer.locator('[aria-current="true"]');
      const strip = viewer.getByTestId('photo-strip');
      await expect
        .poll(async () => {
          const c = (await current.boundingBox())!;
          const s = (await strip.boundingBox())!;
          return c.x >= s.x - 1 && c.x + c.width <= s.x + s.width + 1;
        })
        .toBe(true);
      await viewer.getByRole('button', { name: 'Закрыть', exact: true }).click();
      await expect(viewer).toHaveCount(0);
    } finally {
      await setFolders([]);
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
}
