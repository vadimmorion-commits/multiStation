import { test, expect, Page } from '@playwright/test';

// Галерея «Фото» по значку: заголовки дней, папки плитками, масштаб снимка и «Удалить» в проигрывателе видео.

const MONTHS_RU = [
  'января',
  'февраля',
  'марта',
  'апреля',
  'мая',
  'июня',
  'июля',
  'августа',
  'сентября',
  'октября',
  'ноября',
  'декабря',
];

function start(section: 'photos' | 'videos') {
  const u = new URL(process.env.DPP_URL!);
  u.searchParams.set('open', section);
  return u.toString();
}

/** mtime на полдень UTC: в обычных поясах это тот же местный день. */
const mtimeOf = (y: number, m: number, d: number) => Math.floor(Date.UTC(y, m, d, 12) / 1000);

type MockPhoto = { path: string; name: string; folder: string; size: number; mtime: number };

async function mockPhotos(page: Page, photos: MockPhoto[]) {
  await page.route('**/api/photos/frame**', (route) =>
    route.fulfill({ json: { photos, total: photos.length } }),
  );
  // Настоящая картинка, чтобы увеличение и сдвиг можно было проверить по размеру.
  await page.route('**/api/photos/raw**', (route) =>
    route.fulfill({
      status: 200,
      contentType: 'image/svg+xml',
      body: '<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600"><rect width="800" height="600" fill="#4a90d9"/></svg>',
    }),
  );
}

/** Заголовок дня так же, как в web/src/lib/dates.ts (для проверки ожидаемого порядка). */
function expectedDayLabel(iso: string, now: Date): string {
  const [y, mo, d] = iso.split('-').map(Number);
  const pad = (n: number) => String(n).padStart(2, '0');
  const key = (dt: Date) => `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}`;
  if (iso === key(now)) return 'Сегодня';
  const yest = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (iso === key(yest)) return 'Вчера';
  return y === now.getFullYear() ? `${d} ${MONTHS_RU[mo - 1]}` : `${d} ${MONTHS_RU[mo - 1]} ${y}`;
}

async function swipe(page: Page, fromX: number, toX: number, y = 300) {
  await page.evaluate(
    ({ fromX, toX, y }) => {
      const el = document.querySelector('[data-testid="lightbox-stage"]')!;
      const mk = (x: number) =>
        new Touch({
          identifier: 1,
          target: el,
          clientX: x,
          clientY: y,
          pageX: x,
          pageY: y,
          screenX: x,
          screenY: y,
        });
      const a = mk(fromX);
      el.dispatchEvent(
        new TouchEvent('touchstart', {
          bubbles: true,
          cancelable: true,
          touches: [a],
          targetTouches: [a],
          changedTouches: [a],
        }),
      );
      const b = mk(toX);
      el.dispatchEvent(
        new TouchEvent('touchmove', {
          bubbles: true,
          cancelable: true,
          touches: [b],
          targetTouches: [b],
          changedTouches: [b],
        }),
      );
      el.dispatchEvent(
        new TouchEvent('touchend', {
          bubbles: true,
          cancelable: true,
          touches: [],
          targetTouches: [],
          changedTouches: [b],
        }),
      );
    },
    { fromX, toX, y },
  );
}

async function pinch(page: Page, x1: number, x2: number, nx1: number, nx2: number, y = 300) {
  await page.evaluate(
    ({ x1, x2, nx1, nx2, y }) => {
      const el = document.querySelector('[data-testid="lightbox-stage"]')!;
      const mk = (id: number, x: number) =>
        new Touch({
          identifier: id,
          target: el,
          clientX: x,
          clientY: y,
          pageX: x,
          pageY: y,
          screenX: x,
          screenY: y,
        });
      const a = mk(1, x1);
      const b = mk(2, x2);
      el.dispatchEvent(
        new TouchEvent('touchstart', {
          bubbles: true,
          cancelable: true,
          touches: [a, b],
          targetTouches: [a, b],
          changedTouches: [a, b],
        }),
      );
      const a2 = mk(1, nx1);
      const b2 = mk(2, nx2);
      el.dispatchEvent(
        new TouchEvent('touchmove', {
          bubbles: true,
          cancelable: true,
          touches: [a2, b2],
          targetTouches: [a2, b2],
          changedTouches: [a2, b2],
        }),
      );
      el.dispatchEvent(
        new TouchEvent('touchend', {
          bubbles: true,
          cancelable: true,
          touches: [],
          targetTouches: [],
          changedTouches: [a2, b2],
        }),
      );
    },
    { x1, x2, nx1, nx2, y },
  );
}

async function doubleTap(page: Page, x: number, y = 300) {
  await page.evaluate(
    ({ x, y }) => {
      const el = document.querySelector('[data-testid="lightbox-stage"]')!;
      const tap = () => {
        const t = new Touch({
          identifier: 1,
          target: el,
          clientX: x,
          clientY: y,
          pageX: x,
          pageY: y,
          screenX: x,
          screenY: y,
        });
        el.dispatchEvent(
          new TouchEvent('touchstart', {
            bubbles: true,
            cancelable: true,
            touches: [t],
            targetTouches: [t],
            changedTouches: [t],
          }),
        );
        el.dispatchEvent(
          new TouchEvent('touchend', {
            bubbles: true,
            cancelable: true,
            touches: [],
            targetTouches: [],
            changedTouches: [t],
          }),
        );
      };
      tap();
      tap();
    },
    { x, y },
  );
}

test('галерея «Фото»: заголовки по датам и выбор нескольких снимков', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const now = new Date();
  const y = now.getFullYear();
  const m = now.getMonth();
  const d = now.getDate();
  const today = mtimeOf(y, m, d);
  const yesterday = mtimeOf(y, m, d - 1);
  // Дата в этом году (не сегодня и не вчера), если она уже была; иначе — прошлый год.
  let sameYearIso: string;
  let sameYearMtime: number;
  let sameYearLabel: string;
  let oldYear = y - 1;
  const back = new Date(y, m, d - 3, 12);
  if (back.getFullYear() === y) {
    sameYearMtime = mtimeOf(y, m, d - 3);
    sameYearIso = `${y}-${String(m + 1).padStart(2, '0')}-${String(d - 3).padStart(2, '0')}`;
    sameYearLabel = expectedDayLabel(sameYearIso, now);
  } else {
    // Самые первые дни января: берём дату прошлого года, чтобы порядок был предсказуем.
    sameYearMtime = mtimeOf(oldYear, 11, 20);
    sameYearIso = `${oldYear}-12-20`;
    sameYearLabel = expectedDayLabel(sameYearIso, now);
    oldYear -= 1;
  }
  const oldMtime = mtimeOf(oldYear, 2, 5);
  const oldIso = `${oldYear}-03-05`;
  const oldLabel = expectedDayLabel(oldIso, now);

  await mockPhotos(page, [
    { path: '/test/Camera/today.jpg', name: 'today.jpg', folder: 'Camera', size: 100, mtime: today },
    { path: '/test/Camera/yesterday.jpg', name: 'yesterday.jpg', folder: 'Camera', size: 100, mtime: yesterday },
    { path: '/test/Viber/old.jpg', name: 'old.jpg', folder: 'Viber', size: 100, mtime: sameYearMtime },
    { path: '/test/Viber/ancient.jpg', name: 'ancient.jpg', folder: 'Viber', size: 100, mtime: oldMtime },
  ]);
  await page.goto(start('photos'));

  const headers = page.getByTestId('gallery-date-header');
  await expect(headers).toHaveCount(4);
  expect(await headers.allTextContents()).toEqual(['Сегодня', 'Вчера', sameYearLabel, oldLabel]);

  // Выбор нескольких снимков работает как раньше.
  await page.locator('input[type="checkbox"][aria-label="today.jpg"]').check();
  await page.locator('input[type="checkbox"][aria-label="yesterday.jpg"]').check();
  const bulk = page.getByRole('region', { name: 'Массовые действия' });
  await expect(bulk).toContainText('Выбрано: 2');
});

test('галерея «Фото»: постраничная подгрузка работает с заголовками дней', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const now = new Date();
  const base = mtimeOf(now.getFullYear(), now.getMonth(), now.getDate());
  const many: MockPhoto[] = Array.from({ length: 90 }, (_, i) => ({
    path: `/test/Camera/p${String(i).padStart(2, '0')}.jpg`,
    name: `p${i}.jpg`,
    folder: 'Camera',
    size: 100,
    mtime: base - i,
  }));
  await mockPhotos(page, many);
  await page.goto(start('photos'));

  await expect(page.getByTestId('gallery-date-header')).toHaveCount(1);
  expect(await page.locator('article').count()).toBeLessThan(90);
  // Дальние куски ещё не построены; после прокрутки подгружаются и последний снимок появляется.
  await expect(page.getByRole('button', { name: 'p89.jpg' })).toHaveCount(0);
  await expect
    .poll(
      async () => {
        await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
        return page.getByRole('button', { name: 'p89.jpg' }).count();
      },
      { timeout: 15_000 },
    )
    .toBe(1);
  // Вернулись наверх — заголовок дня снова на месте.
  await page.evaluate(() => window.scrollTo(0, 0));
  await expect(page.getByTestId('gallery-date-header')).toHaveCount(1);
});

test('галерея «Фото»: переключатель «Все фото» / «Папки», плитки папок и «Назад»', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const now = new Date();
  const base = mtimeOf(now.getFullYear(), now.getMonth(), now.getDate());
  await mockPhotos(page, [
    { path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base },
    { path: '/test/Camera/b.jpg', name: 'b.jpg', folder: 'Camera', size: 100, mtime: base - 60 },
    { path: '/test/Viber/c.jpg', name: 'c.jpg', folder: 'Viber', size: 100, mtime: base - 120 },
  ]);
  await page.goto(start('photos'));

  const bar = page.getByTestId('gallery-bar');
  await expect(bar.getByTestId('gallery-mode-all')).toHaveAttribute('aria-pressed', 'true');
  await bar.getByTestId('gallery-mode-folders').click();

  const tiles = page.getByTestId('gallery-folder-tile');
  await expect(tiles).toHaveCount(2);
  const camera = tiles.filter({ hasText: 'Camera' });
  const viber = tiles.filter({ hasText: 'Viber' });
  await expect(camera).toContainText('2 фото');
  await expect(viber).toContainText('1 фото');
  await expect(camera.locator('img')).toBeVisible();

  await camera.click();
  await expect(page.getByRole('button', { name: 'a.jpg' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'b.jpg' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'c.jpg' })).toHaveCount(0);
  await expect(bar.getByTestId('gallery-back')).toBeVisible();

  await bar.getByTestId('gallery-back').click();
  await expect(page.getByTestId('gallery-folders')).toBeVisible();
  await expect(tiles).toHaveCount(2);

  // «Все фото» возвращает общую сетку.
  await bar.getByTestId('gallery-mode-all').click();
  await expect(page.getByRole('button', { name: 'c.jpg' })).toBeVisible();
  await expect(page.getByTestId('gallery-folders')).toHaveCount(0);
});

test('галерея «Фото»: ярлык с папкой открывает её, «Назад» ведёт к плиткам', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const now = new Date();
  const base = mtimeOf(now.getFullYear(), now.getMonth(), now.getDate());
  await mockPhotos(page, [
    { path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base },
    { path: '/test/Viber/c.jpg', name: 'c.jpg', folder: 'Viber', size: 100, mtime: base - 60 },
  ]);
  await page.addInitScript(() =>
    localStorage.setItem('multistation_shortcut_folders_v1', JSON.stringify({ photos: 'test/Camera' })),
  );
  await page.goto(start('photos'));

  await expect(page.getByRole('button', { name: 'a.jpg' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'c.jpg' })).toHaveCount(0);
  const bar = page.getByTestId('gallery-bar');
  await expect(bar.getByTestId('gallery-back')).toBeVisible();
  await bar.getByTestId('gallery-back').click();
  await expect(page.getByTestId('gallery-folders')).toBeVisible();
  await expect(page.getByTestId('gallery-folder-tile')).toHaveCount(2);
});

test('просмотр снимка: колесо, щипок, сдвиг и отключённое листание при увеличении', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const now = new Date();
  const base = mtimeOf(now.getFullYear(), now.getMonth(), now.getDate());
  await mockPhotos(page, [
    { path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base },
    { path: '/test/Camera/b.jpg', name: 'b.jpg', folder: 'Camera', size: 100, mtime: base - 60 },
  ]);
  await page.goto(start('photos'));
  await page.getByRole('button', { name: 'a.jpg' }).click();

  const dialogA = page.getByRole('dialog', { name: 'a.jpg' });
  await expect(dialogA).toBeVisible();
  const stage = page.getByTestId('lightbox-stage');
  const zoom = page.getByTestId('photo-zoom');
  const img = stage.locator('img');
  await expect(zoom).toHaveText('100%');

  // Двойное касание — как раньше: 100% → 250% → 100%.
  await doubleTap(page, 195);
  await expect(zoom).toHaveText('250%');
  await page.waitForTimeout(350);
  await doubleTap(page, 195);
  await expect(zoom).toHaveText('100%');
  await page.waitForTimeout(300); // дать доиграть переходу масштаба

  // Колесо мыши увеличивает.
  const box0 = (await img.boundingBox())!;
  await stage.hover({ position: { x: 100, y: 100 } });
  await page.mouse.wheel(0, -300);
  await expect(zoom).toHaveText('125%');
  await page.waitForTimeout(300);
  const box1 = (await img.boundingBox())!;
  expect(box1.width).toBeGreaterThan(box0.width);

  // Сдвиг увеличенного снимка мышью.
  await page.mouse.move(195, 300);
  await page.mouse.down();
  await page.mouse.move(245, 320, { steps: 5 });
  await page.mouse.up();
  const box2 = (await img.boundingBox())!;
  expect(box2.x).toBeGreaterThan(box1.x);

  // Пока снимок увеличен, свайп его не листает.
  await swipe(page, 320, 80);
  await expect(dialogA).toBeVisible();

  // Уменьшили до 100% — свайп снова листает.
  await dialogA.getByRole('button', { name: 'Уменьшить' }).click();
  await expect(zoom).toHaveText('100%');
  await swipe(page, 320, 80);
  const dialogB = page.getByRole('dialog', { name: 'b.jpg' });
  await expect(dialogB).toBeVisible();
  await expect(zoom).toHaveText('100%');

  // Щипок двумя пальцами увеличивает.
  await pinch(page, 150, 250, 100, 300);
  await expect(zoom).toHaveText('200%');
});

async function mockVideoApi(page: Page, onServerTrash: () => void) {
  await page.route('**/api/media/local**', (route) => {
    const u = new URL(route.request().url());
    if (u.pathname === '/api/media/local') {
      return route.fulfill({
        json: {
          items: [
            {
              id: 'lm-1',
              title: 'ролик.mp4',
              kind: 'video',
              size: 10,
              created_at: '',
              folder: 'Video',
              stream_url: '/api/media/local/lm-1/stream',
            },
          ],
          tags_pending: 0,
          total: 1,
        },
      });
    }
    if (u.pathname === '/api/media/local/trash' && route.request().method() === 'POST') {
      onServerTrash();
      return route.fulfill({ json: { trashed: 1, results: [{ id: 'lm-1', status: 'trashed' }] } });
    }
    return route.continue();
  });
}

test('проигрыватель видео: «Удалить» — сначала подтверждение, потом корзина узла', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  let trashPosts = 0;
  await mockVideoApi(page, () => {
    trashPosts += 1;
  });
  await page.goto(start('videos'));
  await page.getByText('ролик').first().click();

  const player = page.getByTestId('player-window');
  await expect(player).toBeVisible();
  await player.getByTestId('video-trash').click();

  const dialog = page.getByTestId('video-trash-dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog).toContainText('Переместить в корзину (1)?');
  expect(trashPosts).toBe(0);

  await dialog.getByRole('button', { name: 'Отмена' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(player).toBeVisible();
  expect(trashPosts).toBe(0);

  await player.getByTestId('video-trash').click();
  await page.getByTestId('video-trash-dialog').getByTestId('video-trash-dialog-confirm').click();
  await expect.poll(() => trashPosts).toBe(1);
  await expect(player).toHaveCount(0);
});

test('проигрыватель видео на телефоне: «Удалить» уходит в корзину телефона без окна сайта', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.addInitScript(() => {
    const w = window as unknown as { __dppMedia: unknown; trashed: string[] };
    w.trashed = [];
    w.__dppMedia = {
      trashInfo: () => JSON.stringify({ supported: true, days: 30, count: 0 }),
      trashResolvable: (json: string) => json,
      trashMedia: (json: string) => w.trashed.push(...(JSON.parse(json) as string[])),
    };
  });
  let trashPosts = 0;
  await mockVideoApi(page, () => {
    trashPosts += 1;
  });
  await page.goto(start('videos'));
  await page.getByText('ролик').first().click();
  const player = page.getByTestId('player-window');
  await expect(player).toBeVisible();

  await player.getByTestId('video-trash').click();
  await expect(page.getByTestId('video-trash-dialog')).toHaveCount(0);
  expect(trashPosts).toBe(0);
  expect(await page.evaluate(() => (window as unknown as { trashed: string[] }).trashed)).toEqual(['lm-1']);

  // Система подтвердила удаление: ролик пропадает из списка, окно плеера закрывается.
  await page.evaluate(() =>
    window.dispatchEvent(new CustomEvent('dpp:trash', { detail: { ids: ['lm-1'] } })),
  );
  await expect(page.getByTestId('player-window')).toHaveCount(0);
});

test('детский профиль без права удаления: кнопки «Удалить» в плеере нет', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.route('**/api/roles/policy**', (route) =>
    route.fulfill({
      json: {
        policy: {
          role: 'child',
          restrictions: { allow_file_delete: false, blocked_paths: [] },
        },
      },
    }),
  );
  await mockVideoApi(page, () => {});
  await page.goto(start('videos'));
  await page.getByText('ролик').first().click();
  await expect(page.getByTestId('player-window')).toBeVisible();
  await expect(page.getByTestId('video-trash')).toHaveCount(0);
});

test('галерея «Фото»: вложенные папки отдельными плитками или внутри верхней', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const base = Math.floor(Date.now() / 1000) - 60;
  await mockPhotos(page, [
    { path: '/test/Trip/a.jpg', name: 'a.jpg', folder: 'Trip', size: 100, mtime: base },
    { path: '/test/Trip/Sea/b.jpg', name: 'b.jpg', folder: 'Sea', size: 100, mtime: base - 60 },
  ]);
  await page.goto(start('photos'));
  await page.getByTestId('gallery-mode-folders').click();

  const tiles = page.getByTestId('gallery-folder-tile');
  await expect(tiles).toHaveCount(2);
  await expect(tiles.filter({ hasText: 'Trip' })).toContainText('2 фото');

  await page.getByTestId('gallery-nested').uncheck();
  await expect(tiles).toHaveCount(1);
  await tiles.click();
  await expect(page.getByRole('button', { name: 'b.jpg' })).toBeVisible();
});

test('галерея «Фото»: массовое скачивание и удаление с подтверждением, «Вся программа» и обратно', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const base = Math.floor(Date.now() / 1000) - 60;
  await mockPhotos(page, [
    { path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base },
    { path: '/test/Camera/b.jpg', name: 'b.jpg', folder: 'Camera', size: 100, mtime: base - 60 },
  ]);
  await page.goto(start('photos'));
  await page.getByTestId('gallery-select-all').click();

  const saved: string[] = [];
  page.on('download', (d) => saved.push(d.suggestedFilename()));
  await page.getByTestId('bulk-download').click();
  await expect.poll(() => saved.sort().join(',')).toBe('a.jpg,b.jpg');

  await page.getByTestId('bulk-trash').click();
  await expect(page.getByRole('dialog')).toContainText('(2)');
  await page.getByRole('button', { name: 'Отмена' }).click();

  await page.getByTestId('gallery-exit').click();
  await expect(page.getByTestId('gallery-bar')).toHaveCount(0);
  await page.getByTestId('gallery-enter').click();
  await expect(page.getByTestId('gallery-bar')).toBeVisible();
});

test('галерея «Видео»: массово выбрать всё, скачать, поделиться и удалить с подтверждением', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await mockVideoApi(page, () => {});
  await page.goto(start('videos'));
  await page.getByTestId('gallery-select-all').click();
  await expect(page.getByTestId('bulk-download')).toBeVisible();
  await page.getByRole('button', { name: 'Поделиться' }).click();
  await expect(page.getByTestId('share-dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.getByTestId('bulk-trash').click();
  await expect(page.getByRole('dialog')).toContainText('Переместить в корзину');
});

test('галерея «Фото»: названия файлов показаны по умолчанию и выключаются галочкой', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const base = Math.floor(Date.now() / 1000) - 60;
  await mockPhotos(page, [{ path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base }]);
  await page.goto(start('photos'));
  await expect(page.getByTestId('gallery-name')).toHaveText('a.jpg');
  await page.getByTestId('gallery-names').uncheck();
  await expect(page.getByTestId('gallery-name')).toHaveCount(0);
});

test('галерея «Фото», вид «Папки»: галочки «Названия» и «Полный путь папки»', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  const base = Math.floor(Date.now() / 1000) - 60;
  await mockPhotos(page, [{ path: '/test/Camera/a.jpg', name: 'a.jpg', folder: 'Camera', size: 100, mtime: base }]);
  await page.goto(start('photos'));
  await page.getByTestId('gallery-mode-folders').click();
  const tile = page.getByTestId('gallery-folder-tile');
  await expect(tile).toContainText('Camera');
  await expect(page.getByTestId('gallery-tile-path')).toHaveCount(0);
  await page.getByTestId('gallery-names').uncheck();
  await expect(tile).not.toContainText('Camera');
  await page.getByTestId('gallery-full-path').check();
  await expect(page.getByTestId('gallery-tile-path')).toHaveText('/test/Camera');
  await tile.click();
  await expect(page.getByTestId('gallery-folder-path')).toHaveText('/test/Camera');
  await expect(page.getByTestId('gallery-name')).toHaveCount(0);
  await page.getByTestId('gallery-names').check();
  await expect(page.getByTestId('gallery-name')).toHaveText('a.jpg');
});
