import { test, expect, Page } from '@playwright/test';

// «Мой ПК»: здоровье, очистка, автозагрузка. Все ответы /api/syshelp/* подменены: настоящие файлы, службы,
// автозагрузка и журнал Windows не трогаются и не читаются.

interface Mock {
  posts: { path: string; body: any }[];
  journal: any[];
}

async function mock(page: Page): Promise<Mock> {
  const m: Mock = { posts: [], journal: [] };
  await page.route('**/api/syshelp/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    const body = req.method() === 'POST' ? req.postDataJSON() : null;
    if (body) m.posts.push({ path, body });
    const json = (data: any) => route.fulfill({ json: data });

    if (path.endsWith('/status'))
      return json({ elevated: false, system_changes_available: true, tweaks_applied: 0, snapshots: 0, power: { source: 'ac' } });
    if (path.endsWith('/catalog')) return json({ is_windows: true, system_changes_available: true, elevated: false, tweaks: [] });
    if (path.endsWith('/journal')) return json({ items: m.journal, applied: [] });
    if (path.endsWith('/health'))
      return json({
        supported: true,
        uptime_secs: 200000,
        incomplete: false,
        findings: [
          { id: 'disk_errors', severity: 'bad', count: 3, last: 1700000000, title: 'Ошибки диска', title_en: 'Disk errors', what: 'Что это.', what_en: 'What.', advice: 'Скопируйте важные файлы.', advice_en: 'Back up.', open: 'events', event_ids: [7, 51, 153], events: [{ at: 1700000000, event_id: 7, disk: 1 }] },
          { id: 'blue_screen', severity: 'bad', count: 1, last: 1700000000, title: 'Синие экраны', title_en: 'Blue screens', what: 'Что это.', what_en: 'What.', advice: 'Обновите.', advice_en: 'Update.', open: 'update', event_ids: [1001], events: [{ at: 1700000000, event_id: 1001, code: '0x9F', code_name: 'DRIVER_POWER_STATE_FAILURE', dump: 'C:\\Windows\\Minidump\\010125-1.dmp', dump_gone: false }] },
        ],
      });
    if (path.endsWith('/cleanup'))
      return json({
        supported: true,
        items: [
          { id: 'user_temp', title: 'Временные файлы', title_en: 'Temporary files', what: 'Старше суток.', what_en: 'Older than a day.', keeps: 'Документы и фото.', keeps_en: 'Documents.', risk: 'Несохранённое вложение пропадёт.', risk_en: 'Unsaved attachment is lost.', paths: ['C:\\Users\\someone\\AppData\\Local\\Temp\\a-very-long-folder-name-without-any-spaces-inside'], files: 4, bytes: 2048, truncated: false },
          { id: 'crash_dumps', title: 'Дампы сбоев программ', title_en: 'Crash dumps', what: 'Дампы.', what_en: 'Dumps.', paths: ['C:\\d'], files: 1, bytes: 10, truncated: false },
        ],
        manual: [{ id: 'recycle_bin', open: 'recycle_bin', title: 'Корзина', title_en: 'Recycle bin', advice: 'Очистите.', advice_en: 'Empty.' }],
      });
    if (path.endsWith('/cleanup/run'))
      return json({ results: [{ id: 'crash_dumps', title: 'Дампы сбоев программ', title_en: 'Crash dumps', deleted: 1, bytes: 10, skipped: 0 }] });
    if (path.endsWith('/startup')) {
      const off = m.journal.some((j) => !j.rolled_back);
      return json({
        supported: true,
        incomplete: false,
        items: [
          { key: 'startup.hkcu_run.Chat', id: 'startup.hkcu_run.Chat', kind: 'startup', name: 'Chat', command: 'C:\\Apps\\chat.exe', enabled: !off, reason: null, needs_admin: false, has_folder: true },
          { key: 'service.Vendor', id: 'service.Vendor', kind: 'service', name: 'Vendor Updater', command: 'C:\\Program Files\\V\\u.exe', enabled: true, reason: null, needs_admin: true, has_folder: true },
          { key: 'service.Spooler', id: null, kind: 'service', name: 'Print Spooler', command: 'C:\\Windows\\s.exe', enabled: true, reason: 'system', needs_admin: false, has_folder: true },
        ],
      });
    }
    if (path.endsWith('/tweaks/apply')) {
      m.journal = [{ id: 1, tweak_id: body.id, session_id: 's-1', action: 'apply', risk: 'low', applied_at: 1700000000, rolled_back: false }];
      return json({ status: 'applied', applied: true, session_id: 's-1' });
    }
    if (path.endsWith('/tweaks/rollback')) {
      m.journal = m.journal.map((j) => ({ ...j, rolled_back: true }));
      return json({ status: 'rolled_back', rolled_back: true });
    }
    return json({ opened: true });
  });
  // разбор дисков и драйверы этой вкладки тоже подменены
  await page.route('**/api/pc/**', (r) => r.fulfill({ json: {} }));
  await page.route('**/api/pc/drives', (r) => r.fulfill({ json: [] }));
  return m;
}

async function openMyPc(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('Положение и мой ПК');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
  await expect(page.getByTestId('pc-tab-startup')).toBeVisible({ timeout: 20_000 });
}

test('здоровье и очистка: ничего не отмечено, удаление только после подтверждения', async ({ page }) => {
  const m = await mock(page);
  await openMyPc(page);
  await page.getByTestId('pc-tab-health').click();
  await page.getByTestId('pc-health-check').click();
  await expect(page.getByTestId('pc-health-disk_errors')).toContainText('Скопируйте важные файлы');

  await page.getByTestId('pc-health-details-blue_screen').click();
  const screen = page.getByTestId('pc-health-events-blue_screen');
  await expect(screen).toContainText('0x9F (DRIVER_POWER_STATE_FAILURE)');
  await screen.getByRole('button', { name: 'Показать в папке' }).click();
  await expect.poll(() => m.posts.map((p) => p.body)).toEqual([{ target: 'dump', id: '010125-1.dmp' }]);
  m.posts.length = 0;

  await page.getByTestId('pc-tab-cleanup').click();
  await page.getByTestId('pc-cleanup-scan').click();
  const box = page.getByTestId('pc-cleanup');
  await expect(box).toContainText('Не трогается: Документы и фото.');
  await expect(box).toContainText('Чем грозит: Несохранённое вложение пропадёт.');
  await expect(box.locator('input:checked')).toHaveCount(0);
  await expect(page.getByTestId('pc-cleanup-delete')).toBeDisabled();
  await page.getByTestId('pc-cleanup-item-crash_dumps').locator('input').check();
  await page.getByTestId('pc-cleanup-delete').click();
  await expect(page.getByTestId('pc-cleanup-confirm')).toContainText('без возможности восстановления');
  expect(m.posts).toEqual([]);
  await page.getByTestId('pc-cleanup-yes').click();
  await expect(page.getByTestId('pc-cleanup-result')).toContainText('удалено файлов 1');
  await expect(page.getByTestId('pc-cleanup-result')).toContainText('Освобождено 10 Б');
  expect(m.posts.map((p) => p.body)).toEqual([{ ids: ['crash_dumps'], confirm: true }]);
});

test('автозагрузка: выбор, подтверждение, возврат; системное и без прав не отметить', async ({ page }) => {
  const m = await mock(page);
  await openMyPc(page);
  await page.getByTestId('pc-tab-startup').click();
  await page.getByTestId('pc-startup-load').click();
  const box = page.getByTestId('pc-startup');
  await box.getByText('Службы с автозапуском').click();
  await expect(page.getByTestId('pc-startup-item-service.Vendor').locator('input')).toBeDisabled();
  await expect(page.getByTestId('pc-startup-item-service.Spooler').locator('input')).toBeDisabled();
  await expect(page.getByTestId('pc-startup-disable')).toBeDisabled();

  await page.getByTestId('pc-startup-item-startup.hkcu_run.Chat').locator('input').check();
  await page.getByTestId('pc-startup-disable').click();
  expect(m.posts).toEqual([]);
  await page.getByTestId('pc-startup-yes').click();
  await expect(page.getByTestId('pc-startup-item-startup.hkcu_run.Chat')).toContainText('отключено здесь');
  expect(m.posts.filter((p) => p.path.endsWith('/tweaks/apply')).map((p) => p.body.id)).toEqual(['startup.hkcu_run.Chat']);
  await expect(page.getByTestId('pc-history')).toContainText('Автозагрузка: Chat');

  await page.getByTestId('pc-startup-rollback-startup.hkcu_run.Chat').click();
  await expect(page.getByTestId('pc-startup-item-startup.hkcu_run.Chat')).not.toContainText('отключено здесь');
});

test('включённое обратно вне программы можно отключить снова; неполная очистка видна', async ({ page }) => {
  const m = await mock(page);
  // Журнал помнит отключение, а в Windows пункт снова включён.
  m.journal = [{ id: 1, tweak_id: 'startup.hkcu_run.Chat', session_id: 's-0', action: 'apply', risk: 'low', applied_at: 1700000000, rolled_back: false }];
  await page.route('**/api/syshelp/startup', (r) =>
    r.fulfill({ json: { supported: true, incomplete: false, items: [{ key: 'startup.hkcu_run.Chat', id: 'startup.hkcu_run.Chat', kind: 'startup', name: 'Chat', command: 'C:\\Apps\\chat.exe', enabled: true, reason: null, needs_admin: false, has_folder: false }] } }),
  );
  await page.route('**/api/syshelp/cleanup/run', (r) =>
    r.fulfill({ json: { results: [{ id: 'crash_dumps', title: 'Дампы сбоев программ', title_en: 'Crash dumps', deleted: 1, bytes: 10, skipped: 0, truncated: true }] } }),
  );
  await openMyPc(page);
  await page.getByTestId('pc-tab-startup').click();
  await page.getByTestId('pc-startup-load').click();
  const item = page.getByTestId('pc-startup-item-startup.hkcu_run.Chat');
  await expect(item).toContainText('включено вне программы');
  await expect(item).not.toContainText('отключено здесь');
  await item.locator('input').check();
  await page.getByTestId('pc-startup-disable').click();
  await page.getByTestId('pc-startup-yes').click();
  await expect.poll(() => m.posts.filter((p) => p.path.endsWith('/tweaks/apply')).map((p) => p.body.id)).toEqual(['startup.hkcu_run.Chat']);

  await page.getByTestId('pc-tab-cleanup').click();
  await page.getByTestId('pc-cleanup-scan').click();
  await page.getByTestId('pc-cleanup-item-crash_dumps').locator('input').check();
  await page.getByTestId('pc-cleanup-delete').click();
  await page.getByTestId('pc-cleanup-yes').click();
  await expect(page.getByTestId('pc-cleanup-result')).toContainText('Очищено не всё');
});

test('ширина 420 и английский: без горизонтальной прокрутки', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 800 });
  await mock(page);
  await openMyPc(page);
  await page.getByTestId('pc-tab-health').click();
  await page.getByTestId('pc-health-check').click();
  await page.getByTestId('pc-tab-cleanup').click();
  await page.getByTestId('pc-cleanup-scan').click();
  await page.getByTestId('pc-tab-startup').click();
  await page.getByTestId('pc-startup-load').click();
  await page.getByTestId('pc-tab-cleanup').click();
  await expect(page.getByTestId('pc-cleanup-item-user_temp')).toBeVisible();
  await page.getByTestId('pc-tab-startup').click();
  await expect(page.getByTestId('pc-startup-item-startup.hkcu_run.Chat')).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

test('анализ диска: прирост по датам файлов, что не трогать, переходы для драйверов', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 800 });
  const m = await mock(page);
  const file = 'C:\\Users\\someone\\Downloads\\a-very-long-file-name-without-any-spaces-inside-it-at-all.iso';
  const period = (days: number, bytes: number) => ({
    days, new_bytes: bytes, new_files: 2, per_day: Math.floor(bytes / days), changed_bytes: 0, changed_files: 0,
    folders: [{ path: 'C:\\Users\\someone\\Downloads', new: bytes, changed: 0 }],
    new_largest: [{ path: file, size: bytes, time: 1700000000 }], changed_largest: [],
  });
  await page.route('**/api/pc/scan', (r) =>
    r.fulfill({
      json: {
        running: false,
        week: { snapshots: 1, full_from: 1700600000, items: [] },
        month: { snapshots: 1, full_from: 1702600000, items: [] },
        report: {
          root: 'C:\\', finished_at: 1700000000, cancelled: false, files: 3, bytes: 3000000, unreadable: 0,
          dir: 'C:\\', parent: null, folders: [], largest: [], types: [], duplicates: [],
          categories: [{ id: 'cache', size: 1000000, count: 1 }, { id: 'system', size: 10, count: 1 }],
          recent: [period(7, 7 * 1048576), period(14, 28 * 1048576), period(30, 60 * 1048576)],
        },
      },
    }),
  );
  await page.route('**/api/pc/drivers', (r) =>
    r.fulfill({ json: { checking: false, result: { checked_at: 1700000000, updates: [{ title: 'Vendor Display', date: '' }], drivers: [], errors: [], problems: [] } } }),
  );
  await openMyPc(page);
  await page.getByTestId('pc-tab-disk').click();
  const disk = page.getByTestId('pc-disk');
  await expect(disk.getByRole('button', { name: 'Анализ диска' })).toBeVisible();
  await expect(disk).toContainText('ничего не удаляет');
  await expect(page.getByTestId('pc-disk-category-system')).toContainText('вручную не трогайте');
  const growth = page.getByTestId('pc-disk-growth');
  await expect(growth).toContainText('28 МБ (2), ~2 МБ/сут');
  await growth.locator('summary').first().click();
  await growth.getByRole('button', { name: '7 дней' }).click();
  await expect(growth).toContainText('7 МБ (2), ~1 МБ/сут');
  await growth.getByText('Крупные новые файлы').click();
  await growth.getByRole('button', { name: 'Показать в папке' }).last().click();
  await expect.poll(() => m.posts.map((p) => p.body)).toEqual([{ target: 'scan_item', id: file }]);
  m.posts.length = 0;

  await page.getByTestId('pc-tab-drivers').click();
  const drivers = page.getByTestId('pc-drivers');
  await page.getByTestId('pc-drivers-howto').locator('summary').click();
  await drivers.getByRole('button', { name: 'Открыть необязательные обновления' }).click();
  await drivers.getByRole('button', { name: 'Открыть Диспетчер устройств' }).click();
  await expect.poll(() => m.posts.map((p) => p.body.target)).toEqual(['optional_updates', 'devices']);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

test('очистка: пока идёт — ход и без повторных нажатий; отказ виден рядом с кнопкой', async ({ page }) => {
  await mock(page);
  let release = () => {};
  const held = new Promise<void>((r) => (release = r));
  let running = false;
  await page.route('**/api/syshelp/cleanup/progress', (r) =>
    r.fulfill({ json: { running, files: 2, bytes: 1024, skipped: 0, total_files: 4, total_bytes: 2048, title: 'Временные файлы', title_en: 'Temporary files', results: null } }),
  );
  await page.route('**/api/syshelp/cleanup/run', async (r) => {
    running = true;
    await held;
    running = false;
    await r.fulfill({ status: 409, json: { error: 'cleanup is already running' } });
  });
  await openMyPc(page);
  await page.getByTestId('pc-tab-cleanup').click();
  await page.getByTestId('pc-cleanup-scan').click();
  await page.getByTestId('pc-cleanup-item-crash_dumps').locator('input').check();
  await page.getByTestId('pc-cleanup-delete').click();
  await page.getByTestId('pc-cleanup-yes').click();
  const progress = page.getByTestId('pc-cleanup-progress');
  await expect(progress).toContainText('Удаляю…');
  await expect(progress).toContainText('удалено файлов 2 из примерно 4');
  await expect(page.getByTestId('pc-cleanup-scan')).toBeDisabled();
  await expect(page.getByTestId('pc-cleanup-yes')).toHaveCount(0);
  release();
  await expect(page.getByTestId('pc-cleanup-error')).toContainText('Очистка не выполнена.');
  await expect(page.getByTestId('pc-cleanup-yes')).toBeEnabled();
});
