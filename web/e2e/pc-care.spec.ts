import { test, expect, Page } from '@playwright/test';

// Вкладка «Мой ПК»: предпросмотр перед применением, нехватка прав, откат сессии, узкий экран.
// Ответы /api/syshelp/* подменены через page.route: настоящий реестр и службы не трогаются.

const FORBIDDEN = /\b(500|403|401|404|409|HTTP|Failed|Error|Exception|fetch)\b/i;

interface Mock {
  calls: { path: string; body: any }[];
  journal: any[];
  elevated: boolean;
  role403: boolean;
  /** Ядро отвечает 422 protected_target: на предпросмотр (dry) и/или на настоящее действие (real). */
  protect: { dry: boolean; real: boolean };
}

const TWEAKS = [
  {
    id: 'disable_game_bar',
    title: 'Выключить Xbox Game Bar',
    title_en: 'Turn off Xbox Game Bar',
    description: 'Отключает фоновую панель игр.',
    description_en: 'Turns off the background game overlay.',
    benefit: 'Меньше фоновых процессов.',
    benefit_en: 'Fewer background processes.',
    risk: 'low',
    risk_note: '',
    risk_note_en: '',
    caveat: 'Запись игровых клипов через Game Bar перестанет работать.',
    caveat_en: 'Recording game clips with Game Bar will stop working.',
    needs_admin: false,
    reversible: true,
  },
  {
    id: 'disable_telemetry_policy',
    title: 'Ограничить телеметрию политикой',
    title_en: 'Limit telemetry by policy',
    description: 'Записывает политику в HKLM.',
    description_en: 'Writes a policy under HKLM.',
    benefit: 'Меньше отправки данных.',
    benefit_en: 'Less data sent.',
    risk: 'medium',
    risk_note: 'На Home и Pro значение 0 работает как 1.',
    risk_note_en: 'On Home and Pro the value 0 acts as 1.',
    caveat: null,
    caveat_en: null,
    needs_admin: true,
    reversible: true,
  },
];

function previewOf(t: any, elevated: boolean) {
  const locked = t.needs_admin && !elevated;
  return {
    dry_run: true,
    tweak_id: t.id,
    title: t.title,
    title_en: t.title_en,
    status: locked ? 'needs_admin' : 'preview',
    needs_admin: t.needs_admin,
    elevated,
    can_apply: !locked,
    already_applied: false,
    would_change: true,
    risk: t.risk,
    risk_note: t.risk_note,
    risk_note_en: t.risk_note_en,
    caveat: t.caveat,
    caveat_en: t.caveat_en,
    before: '1',
    before_missing: false,
    after: '0',
    read_error: null,
    message: locked ? 'Для этого изменения нужно запустить DPP от имени администратора.' : null,
    message_en: locked ? 'This change requires running DPP as administrator.' : null,
  };
}

async function mockSyshelp(page: Page, opts: Partial<Mock> = {}): Promise<Mock> {
  const m: Mock = { calls: [], journal: [], elevated: false, role403: false, protect: { dry: false, real: false }, ...opts };
  const json = (route: any, body: any, status = 200) =>
    route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });

  await page.route('**/api/syshelp/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    const body = req.method() === 'POST' ? req.postDataJSON() : null;
    if (req.method() === 'POST') m.calls.push({ path, body });

    if (m.role403) return json(route, { error: 'section is closed in the child profile' }, 403);
    if (path.endsWith('/status'))
      return json(route, {
        elevated: m.elevated,
        system_changes_available: true,
        tweaks_applied: m.journal.filter((j) => j.action === 'apply' && !j.rolled_back).length,
        snapshots: 0,
        power: { source: 'ac' },
      });
    if (path.endsWith('/catalog'))
      return json(route, { is_windows: true, system_changes_available: true, elevated: m.elevated, tweaks: TWEAKS, package_privacy: TWEAKS.map((t) => t.id) });
    if (path.endsWith('/journal')) return json(route, { items: m.journal, applied: [] });

    if (/\/tweaks\/(apply|rollback|package\/apply|session\/rollback)$/.test(path) && (body?.dry_run ? m.protect.dry : m.protect.real))
      return json(route, { error: 'Это системная настройка Windows, менять её здесь небезопасно.', code: 'protected_target' }, 422);

    if (path.endsWith('/tweaks/apply')) {
      const t =TWEAKS.find((x) => x.id === body.id)!;
      if (body.dry_run) return json(route, previewOf(t, m.elevated));
      if (t.needs_admin && !m.elevated)
        return json(route, {
          status: 'needs_admin',
          needs_admin: true,
          applied: false,
          message: 'Для этого изменения нужно запустить DPP от имени администратора.',
          message_en: 'This change requires running DPP as administrator.',
          session_id: 's-1',
        });
      m.journal = [
        { id: 1, tweak_id: t.id, session_id: 's-1', action: 'apply', risk: t.risk, applied_at: Math.floor(Date.now() / 1000), rolled_back: false },
        ...m.journal,
      ];
      return json(route, { status: 'applied', applied: true, tweak_id: t.id, title: t.title, session_id: 's-1', journal_id: 1, before: '1', after: '0', warning: null });
    }

    if (path.endsWith('/tweaks/package/apply')) {
      if (body.dry_run)
        return json(route, {
          dry_run: true,
          package: 'weak_pc',
          session_id: null,
          elevated: m.elevated,
          needs_admin: !m.elevated,
          needs_admin_count: m.elevated ? 0 : 1,
          items: TWEAKS.map((t) => previewOf(t, m.elevated)),
        });
      const free = TWEAKS.filter((t) => !t.needs_admin || m.elevated);
      const locked = TWEAKS.filter((t) => t.needs_admin && !m.elevated);
      m.journal = [
        ...free.map((t, i) => ({
          id: 10 + i,
          tweak_id: t.id,
          session_id: 'pkg-1',
          action: 'apply',
          risk: t.risk,
          applied_at: Math.floor(Date.now() / 1000),
          rolled_back: false,
        })),
        ...m.journal,
      ];
      return json(route, {
        session_id: 'pkg-1',
        package: 'weak_pc',
        status: locked.length ? (free.length ? 'partial' : 'needs_admin') : 'applied',
        applied: free.map((t) => ({ tweak_id: t.id, title: t.title, title_en: t.title_en, status: 'applied', before: '1', after: '0' })),
        failed: locked.map((t) => ({
          tweak_id: t.id,
          title: t.title,
          title_en: t.title_en,
          status: 'needs_admin',
          reason: 'needs_admin',
          needs_admin: true,
          message: 'Для этого изменения нужно запустить DPP от имени администратора.',
          message_en: 'This change requires running DPP as administrator.',
        })),
        needs_admin: locked.length > 0,
        elevated: m.elevated,
        can_rollback: free.length > 0,
        warning: null,
      });
    }

    if (path.endsWith('/tweaks/session/rollback')) {
      const sid = body.session_id;
      const hit = m.journal.filter((j) => j.session_id === sid && j.action === 'apply' && !j.rolled_back);
      m.journal = m.journal.map((j) => (j.session_id === sid ? { ...j, rolled_back: true } : j));
      return json(route, {
        session_id: sid,
        status: 'rolled_back',
        rolled_back: hit.map((j) => ({ tweak_id: j.tweak_id, title: TWEAKS.find((t) => t.id === j.tweak_id)!.title, status: 'rolled_back', rolled_back: true })),
        failed: [],
        needs_admin: false,
        elevated: m.elevated,
      });
    }

    if (path.endsWith('/tweaks/rollback')) return json(route, { status: 'rolled_back', rolled_back: true, tweak_id: body.id });
    return json(route, {});
  });
  return m;
}

async function openMyPc(page: Page) {
  await page.goto(process.env.DPP_URL!);
  // на узком экране меню свёрнуто: переход через быстрый поиск
  await page.waitForLoadState('networkidle');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('Положение и мой ПК');
  await page.keyboard.press('Enter');
  await expect
    .poll(() => page.evaluate(() => document.querySelector('[aria-current="page"]')?.textContent?.trim() || ''))
    .toBe('Положение и мой ПК');
  await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
  await expect(page.getByTestId('pc-tab-tweaks')).toBeVisible({ timeout: 20_000 });
}

test('предпросмотр: «Применить» недоступно до предпросмотра, без него ничего не применяется', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: true });
  await openMyPc(page);
  await expect(page.getByTestId('pc-view-only')).toBeVisible();
  await expect(page.getByTestId('pc-elevated-ok')).toBeVisible();
  await expect(page.getByTestId('pc-apply-disable_game_bar')).toBeDisabled();
  expect(m.calls.filter((c) => !c.body?.dry_run)).toEqual([]);

  await page.getByTestId('pc-preview-btn-disable_game_bar').click();
  const box = page.getByTestId('pc-preview-disable_game_bar');
  await expect(box).toBeVisible();
  await expect(box).toContainText('Было');
  await expect(box).toContainText('Станет');
  await expect(box).toContainText('Запись игровых клипов');
  await expect(page.getByTestId('pc-apply-disable_game_bar')).toBeEnabled();
  // предпросмотр сам ничего не применил
  expect(m.calls.every((c) => c.body?.dry_run === true)).toBe(true);

  await page.getByTestId('pc-apply-disable_game_bar').click();
  await expect(page.getByTestId('pc-rollback-disable_game_bar')).toBeVisible();
  const real = m.calls.filter((c) => c.path.endsWith('/tweaks/apply') && !c.body.dry_run);
  expect(real).toHaveLength(1);
  expect(real[0].body.id).toBe('disable_game_bar');
});

test('обычные права: полоска, подсказка про администратора, спокойный результат пакета', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: false });
  await openMyPc(page);
  await expect(page.getByTestId('pc-elevated-strip')).toContainText('Обычные права: часть настроек недоступна');

  // твик с правами администратора: предпросмотр объясняет, кнопка «Применить» недоступна
  await page.getByTestId('pc-preview-btn-disable_telemetry_policy').click();
  await expect(page.getByTestId('pc-needs-admin-disable_telemetry_policy')).toContainText('«Разрешить изменения»');
  await expect(page.getByTestId('pc-apply-disable_telemetry_policy')).toBeDisabled();

  // пакет: сначала предпросмотр, потом применение того, что доступно
  await page.getByTestId('pc-package-preview').click();
  await expect(page.getByTestId('pc-package-preview-card')).toBeVisible();
  await expect(page.getByTestId('pc-package-needs-admin')).toBeVisible();
  expect(m.calls.every((c) => c.body?.dry_run === true)).toBe(true);
  await page.getByTestId('pc-package-apply').click();

  const result = page.getByTestId('pc-package-result');
  await expect(result).toHaveAttribute('data-status', 'partial');
  await expect(page.getByTestId('pc-package-applied')).toContainText('Выключить Xbox Game Bar');
  await expect(page.getByTestId('pc-package-skipped')).toContainText('нужны права администратора');
  const text = (await result.innerText()).trim();
  expect(text, 'в результате пакета нет кодов и технических слов').not.toMatch(FORBIDDEN);
});

test('откат всей сессии после пакета', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: false });
  await openMyPc(page);
  await page.getByTestId('pc-package-preview').click();
  await page.getByTestId('pc-package-apply').click();
  await expect(page.getByTestId('pc-session-rollback')).toBeVisible();

  await page.getByTestId('pc-session-rollback').click();
  await expect(page.getByTestId('pc-rollback-result')).toHaveAttribute('data-status', 'rolled_back');
  const rb = m.calls.find((c) => c.path.endsWith('/tweaks/session/rollback'));
  expect(rb?.body.session_id).toBe('pkg-1');
  // история показывает сессию, откатывать больше нечего
  await expect(page.getByTestId('pc-history-session-pkg-1')).toContainText('всё откачено');
});

test('история сессий: откат сессии из журнала', async ({ page }) => {
  const now = Math.floor(Date.now() / 1000);
  const m = await mockSyshelp(page, {
    elevated: true,
    journal: [
      { id: 5, tweak_id: 'disable_game_bar', session_id: 'old-1', action: 'apply', risk: 'low', applied_at: now - 3600, rolled_back: false },
    ],
  });
  await openMyPc(page);
  await expect(page.getByTestId('pc-history')).toBeVisible();
  await page.getByTestId('pc-history').locator('summary').first().click();
  await page.getByTestId('pc-history-rollback-old-1').click();
  await expect(page.getByTestId('pc-rollback-result')).toBeVisible();
  expect(m.calls.some((c) => c.path.endsWith('/tweaks/session/rollback') && c.body.session_id === 'old-1')).toBe(true);
});

const PROTECTED_RU = 'Это системная настройка Windows. Менять её отсюда небезопасно — мы её не тронули.';
const PROTECTED_BAD = /422|protected_target|Проверьте данные|Проверьте введённые данные|Failed|Error/;

/** Мягкая плашка: нужный текст, тон warn (не красный), без кодов и «Проверьте данные». */
async function expectSoftProtected(page: Page, testId: string) {
  const box = page.getByTestId(testId);
  await expect(box).toBeVisible();
  await expect(box).toContainText(PROTECTED_RU);
  await expect(box).toHaveAttribute('data-kind', 'warn');
  const cls = (await box.getAttribute('class')) || '';
  expect(cls, 'не красный тон').not.toMatch(/error|danger|red|crit/i);
  expect(await box.innerText()).not.toMatch(PROTECTED_BAD);
  // тост об ошибке не появляется
  await expect(page.getByText(/Проверьте (введённые )?данные/)).toHaveCount(0);
  expect(await page.locator('body').innerText()).not.toMatch(/\b422\b|protected_target/);
}

test('защищённая системная настройка: предпросмотр (dry_run) отвечает 422, показывается мягкое замечание', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: true, protect: { dry: true, real: true } });
  await openMyPc(page);
  await page.getByTestId('pc-preview-btn-disable_game_bar').click();
  await expectSoftProtected(page, 'pc-protected-disable_game_bar');
  await expect(page.getByTestId('pc-preview-disable_game_bar')).toHaveCount(0);
  await expect(page.getByTestId('pc-apply-disable_game_bar')).toBeDisabled();
  // без повтора запроса
  await page.waitForTimeout(500);
  expect(m.calls.filter((c) => c.path.endsWith('/tweaks/apply'))).toHaveLength(1);
});

test('защищённая системная настройка: применение твика отвечает 422, мягкое замечание рядом с твиком', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: true });
  await openMyPc(page);
  await page.getByTestId('pc-preview-btn-disable_game_bar').click();
  await expect(page.getByTestId('pc-apply-disable_game_bar')).toBeEnabled();
  m.protect.real = true;
  await page.getByTestId('pc-apply-disable_game_bar').click();
  await expectSoftProtected(page, 'pc-protected-disable_game_bar');
  await expect(page.getByTestId('pc-rollback-disable_game_bar')).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(m.calls.filter((c) => c.path.endsWith('/tweaks/apply') && !c.body.dry_run)).toHaveLength(1);
});

test('защищённая системная настройка: пакет (dry_run и применение) отвечает 422, мягкое замечание у пакета', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: true, protect: { dry: true, real: false } });
  await openMyPc(page);
  await page.getByTestId('pc-package-preview').click();
  await expectSoftProtected(page, 'pc-protected-package');
  await expect(page.getByTestId('pc-package-preview-card')).toHaveCount(0);

  m.protect = { dry: false, real: true };
  await page.getByTestId('pc-package-preview').click();
  await expect(page.getByTestId('pc-package-preview-card')).toBeVisible();
  await page.getByTestId('pc-package-apply').click();
  await expectSoftProtected(page, 'pc-protected-package');
  await expect(page.getByTestId('pc-package-result')).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(m.calls.filter((c) => c.path.endsWith('/package/apply') && !c.body.dry_run)).toHaveLength(1);
});

test('ширина 390: нет горизонтальной прокрутки, предпросмотр и результат читаются', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockSyshelp(page, { elevated: false });
  await openMyPc(page);
  await page.getByTestId('pc-preview-btn-disable_game_bar').click();
  await expect(page.getByTestId('pc-preview-disable_game_bar')).toBeVisible();
  await page.getByTestId('pc-package-preview').click();
  await page.getByTestId('pc-package-apply').click();
  await expect(page.getByTestId('pc-package-result')).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});

test('ребёнок: только «доступно взрослому», без кодов', async ({ page }) => {
  await mockSyshelp(page, { role403: true });
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Положение и мой ПК' }).first().click();
  await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
  const box = page.getByTestId('pc-adult-only');
  await expect(box).toContainText('Доступно взрослому');
  expect((await box.innerText()).trim()).not.toMatch(FORBIDDEN);
  await expect(page.getByTestId('pc-package-preview')).toHaveCount(0);
});

test('пакет: применяется только отмеченное, «Ничего» отключает кнопку', async ({ page }) => {
  const m = await mockSyshelp(page, { elevated: true });
  await openMyPc(page);
  await page.getByTestId('pc-package-preview').click();
  const card = page.getByTestId('pc-package-preview-card');
  const apply = page.getByTestId('pc-package-apply');
  await card.getByRole('button', { name: 'Ничего' }).click();
  await expect(apply).toBeDisabled();
  await expect(apply).toContainText('(0)');
  const first = card.locator('input[type="checkbox"]:enabled').first();
  await first.check();
  await expect(apply).toContainText('Применить выбранное (1)');
  await apply.click();
  await expect(page.getByTestId('pc-package-result')).toBeVisible();
  const sent = m.calls.filter((c) => c.path.endsWith('/tweaks/package/apply') && !c.body?.dry_run);
  expect(sent).toHaveLength(1);
  expect(sent[0].body.ids).toHaveLength(1);
});

test('диск и драйверы: папки, типы мест, история и проверка обновлений', async ({ page }) => {
  await mockSyshelp(page, { elevated: false });
  await page.route('**/api/pc/drives', (r) => r.fulfill({ json: [{ root: 'C:\\', name: '', total: 1e11, free: 4e10 }] }));
  await page.route('**/api/pc/scan**', (r) =>
    r.fulfill({
      json: {
        running: false,
        files: 3,
        bytes: 30,
        week: { snapshots: 1, since: 1700000000, full_from: 1700600000, items: [] },
        month: { snapshots: 1, since: 1700000000, full_from: 1702600000, items: [] },
        report: {
          root: 'C:\\', finished_at: 1700000000, cancelled: false, files: 3, bytes: 3000000, unreadable: 2,
          dir: 'C:\\', parent: null,
          folders: [{ path: 'C:\\Users', size: 2000000, mtime: 1700000000, category: 'personal' }],
          largest: [], types: [], duplicates: [],
          categories: [{ id: 'cache', size: 1000000, count: 1 }],
        },
      },
    }),
  );
  await page.route('**/api/pc/drivers', (r) =>
    r.fulfill({
      json: {
        checking: false,
        result: { checked_at: 1700000000, updates: [], drivers: [], errors: ['update'], problems: [{ id: 'x', name: 'Камера', code: 28 }] },
      },
    }),
  );
  await openMyPc(page);
  await page.getByTestId('pc-tab-disk').click();
  const disk = page.getByTestId('pc-disk');
  await expect(disk).toContainText('Кэш и временные файлы');
  await expect(disk).toContainText('Users');
  await expect(disk).not.toContainText('Истории пока мало');
  await page.getByTestId('pc-tab-drivers').click();
  const drivers = page.getByTestId('pc-drivers');
  await expect(drivers).toContainText('Не удалось спросить Windows Update');
  await expect(drivers).toContainText('нет драйвера');
});
