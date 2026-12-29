import { test, expect, Page } from '@playwright/test';

// «Файлы → Рабочий стол»: разбор, предпросмотр, подтверждение, отмена. Все ответы /api/desktop-tidy* подменены:
// настоящий рабочий стол не читается и не меняется.

const item = (id: string, name: string, kind: string, extra: object = {}) => ({
  id,
  name,
  kind,
  size: 2048,
  modified: '2026-12-01T10:00:00+00:00',
  action: kind === 'broken' || kind === 'duplicate' ? 'remove' : 'move',
  locked: null,
  folder: kind === 'spreadsheet' ? 'Таблицы' : 'Убранные ярлыки',
  target: null,
  duplicate_of: null,
  has_shortcut: false,
  ...extra,
});

async function mock(page: Page) {
  const calls: { path: string; body: any }[] = [];
  let batches: any[] = [];
  await page.route('**/api/desktop-tidy**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    if (req.method() === 'GET')
      return route.fulfill({
        json: {
          supported: true,
          desktop: 'C:\\Users\\Test\\Desktop',
          documents: 'C:\\Users\\Test\\Documents',
          root_name: 'С рабочего стола 2026-12-29',
          items: [
            item('g', 'Старая игра.lnk', 'broken', { target: 'D:\\Games\\old.exe' }),
            item('d', 'Браузер — копия.lnk', 'duplicate', { duplicate_of: 'Браузер' }),
            item('t', 'Отчёт.xlsx', 'spreadsheet'),
            item('f', 'Проекты', 'folder', { locked: 'folder', action: 'none', folder: null }),
          ],
          batches,
        },
      });
    const body = req.postDataJSON();
    calls.push({ path, body });
    if (path.endsWith('/preview')) {
      if (body.dest === 'C:\\Windows')
        return route.fulfill({ status: 400, json: { error: 'В эту папку переносить нельзя', code: 'bad_destination' } });
      return route.fulfill({
        json: {
          plan_id: 'p1',
          dest: 'C:\\Users\\Test\\Documents',
          bytes: 2048,
          ops: [{ name: 'Отчёт.xlsx', action: 'move', from: 'C:\\Users\\Test\\Desktop\\Отчёт.xlsx', to: 'C:\\Users\\Test\\Documents\\С рабочего стола 2026-12-29\\Таблицы\\Отчёт.xlsx' }],
        },
      });
    }
    const batch = { id: 'b1', created_at: '2026-12-29T10:00:00+00:00', dest: 'C:\\Users\\Test\\Documents', state: 'applied', moved: 1, total: 1, problems: [] };
    batches = [path.endsWith('/undo') ? { ...batch, state: 'undone', moved: 0 } : batch];
    return route.fulfill({ json: batches[0] });
  });
  return calls;
}

async function openFiles(page: Page, width: number) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  if (width < 1024) await page.getByRole('button', { name: 'Файлы и документы' }).last().click();
  else await page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name: 'Файлы и документы' }).first().click();
}

for (const width of [390, 1280]) {
  test(`порядок на рабочем столе: ничего заранее, предпросмотр, отмена, ширина ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    const calls = await mock(page);
    await openFiles(page, width);
    await page.locator('main [data-scroll-tabs]').getByText('Рабочий стол', { exact: true }).click();

    const panel = page.getByTestId('desktop-tidy');
    await expect(panel.getByTestId('tidy-group-broken')).toContainText('D:\\Games\\old.exe');
    await expect(panel.getByTestId('tidy-group-duplicate')).toContainText('«Браузер»');
    for (const box of await panel.getByRole('checkbox').all()) await expect(box).not.toBeChecked();
    await expect(panel.getByRole('checkbox', { name: 'Проекты' })).toBeDisabled();
    await expect(panel.getByTestId('tidy-preview-open')).toHaveCount(0);

    await panel.getByRole('checkbox', { name: 'Отчёт.xlsx' }).check();
    await panel.getByTestId('tidy-dest').fill('C:\\Windows');
    await panel.getByTestId('tidy-preview-open').click();
    await expect(panel.getByRole('alert')).toContainText('В эту папку переносить нельзя');

    await panel.getByTestId('tidy-dest').fill('');
    await panel.getByTestId('tidy-preview-open').click();
    const dialog = page.getByTestId('tidy-preview');
    await expect(dialog).toContainText('Desktop\\Отчёт.xlsx');
    await expect(dialog).toContainText('Таблицы\\Отчёт.xlsx');
    await dialog.getByTestId('tidy-cancel').click();
    expect(calls.filter((c) => c.path.endsWith('/apply'))).toHaveLength(0);

    await panel.getByTestId('tidy-preview-open').click();
    await page.getByTestId('tidy-apply').click();
    await expect(panel.getByTestId('tidy-notice')).toContainText('Перенесено: 1 из 1');
    expect(calls.find((c) => c.path.endsWith('/apply'))!.body).toEqual({ plan_id: 'p1', confirm: true });
    expect(calls.find((c) => c.path.endsWith('/preview'))!.body.ids).toEqual(['t']);

    await panel.getByTestId('tidy-undo').click();
    await expect(panel.getByTestId('tidy-notice')).toContainText('возвращено');
    await expect(panel.getByTestId('tidy-history')).toContainText('отменено');
    await expect(panel.getByTestId('tidy-undo')).toHaveCount(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  });
}

test('детскому профилю вкладки нет', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.route('**/api/roles/policy', (r) => r.fulfill({ json: { policy: { role: 'child', restrictions: {} } } }));
  await openFiles(page, 1280);
  const tabs = page.locator('main [data-scroll-tabs]');
  await expect(tabs.getByText('Последние', { exact: true })).toBeVisible();
  await expect(tabs.getByText('Рабочий стол', { exact: true })).toHaveCount(0);
});
