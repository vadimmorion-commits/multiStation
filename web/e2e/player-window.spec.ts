import { test, expect, Locator, Page } from '@playwright/test';

// Окно плеера и окно в углу: двигаются, меняют размер, помнят место; громкость видна и на телефоне.

async function drag(page: Page, from: Locator, dx: number, dy: number) {
  const b = (await from.boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2 + dx, b.y + b.height / 2 + dy, { steps: 5 });
  await page.mouse.up();
}

for (const width of [390, 1280]) {
  test(`плеер ${width}px: громкость, размер и место обоих окон`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await page.route('**/api/media/local**', (route) => {
      if (new URL(route.request().url()).pathname !== '/api/media/local') return route.continue();
      return route.fulfill({
        json: {
          items: [{ id: 'lm-1', title: 'ролик.mp4', kind: 'video', size: 10, created_at: '', folder: 'Video', stream_url: '/api/media/local/lm-1/stream' }],
          tags_pending: 0,
          total: 1,
        },
      });
    });
    const u = new URL(process.env.DPP_URL!);
    u.searchParams.set('open', 'videos');
    await page.goto(u.toString());
    await page.getByText('ролик').first().click();

    const win = page.getByTestId('player-window');
    await expect(win).toBeVisible();
    await expect(win.getByTestId('video-volume')).toBeVisible();
    await win.getByTestId('video-volume').fill('30');
    expect(await win.locator('video').evaluate((v: HTMLVideoElement) => v.volume)).toBeCloseTo(0.3);

    const before = (await win.boundingBox())!;
    await drag(page, win.getByTestId('resize-se'), -60, -60);
    const smaller = (await win.boundingBox())!;
    expect(smaller.height).toBeLessThan(before.height);
    await drag(page, win.getByTestId('player-title-bar').locator('h2'), 20, 30);
    expect((await win.boundingBox())!.y).toBeGreaterThan(smaller.y);
    await win.getByTestId('player-title-bar').locator('h2').dblclick();
    expect(Math.round((await win.boundingBox())!.height)).toBe(Math.round(before.height));

    await win.getByRole('button', { name: /PiP|картинка/ }).or(win.locator('button[title*="мини-окно"]')).first().click();
    const corner = page.getByTestId('player-corner');
    await expect(corner.getByTestId('video-volume')).toBeAttached();
    const at = (await corner.boundingBox())!;
    await drag(page, corner.getByTestId('player-title-bar').locator('span').first(), -40, -200);
    const moved = (await corner.boundingBox())!;
    expect(moved.y).toBeLessThan(at.y);
    expect(moved.x).toBeGreaterThanOrEqual(0);
    await drag(page, corner.getByTestId('resize-se'), 40, 40);
    expect((await corner.boundingBox())!.height).toBeGreaterThan(moved.height);
    // Далеко за край — окно остаётся на экране.
    await drag(page, corner.getByTestId('player-title-bar').locator('span').first(), -2000, -2000);
    const edge = (await corner.boundingBox())!;
    expect(edge.x).toBeGreaterThanOrEqual(0);
    expect(edge.y).toBeGreaterThanOrEqual(56);
  });
}
