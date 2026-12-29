import { test, expect, Page } from '@playwright/test';

// «Мой ПК»: паспорт, наборы, кнопка «Разрешить изменения», «только показ», перепроверка.
// Все ответы /api/syshelp/* подменены: настоящие настройки, окна Windows и запрос прав не трогаются.

const tweak = (id: string, title: string, extra: Record<string, unknown> = {}) => ({
  id,
  title,
  title_en: title,
  description: 'Описание.',
  description_en: 'Description.',
  benefit: '',
  benefit_en: '',
  risk: 'low',
  risk_note: '',
  risk_note_en: '',
  caveat: null,
  caveat_en: null,
  needs_admin: false,
  helper_allowed: false,
  reversible: true,
  ...extra,
});

const TWEAKS = [
  tweak('disable_ads_id', 'Отключить идентификатор рекламы'),
  tweak('disable_hibernation', 'Отключить гибернацию', { needs_admin: true, helper_allowed: true, risk: 'high' }),
];

const UNFIT = { reason: 'На ноутбуке гибернацию не отключаем: при севшей батарее пропала бы несохранённая работа.', reason_en: 'Not on a laptop.' };

interface Mock {
  calls: { method: string; path: string; body: any }[];
  purpose: string | null;
  helper: boolean;
  viewOnly: boolean;
  reverted: boolean;
  startAnswer: 'running' | 'cancelled';
}

function profile(m: Mock) {
  const group = (id: string, title: string, reason: string, items: any[]) => ({ id, title, title_en: title, reason, reason_en: reason, items });
  const item = (id: string, kind: string, target: string, title: string, effect: string) => ({
    id,
    kind,
    target,
    effect,
    title,
    title_en: title,
    note: 'Пояснение.',
    note_en: 'Note.',
  });
  const groups = m.viewOnly
    ? []
    : [
        group('base', 'Основа', 'Нужно любому личному компьютеру.', [
          item('startup', 'section', 'pc-startup', 'Программы в автозагрузке', 'noticeable'),
          item('defrag', 'window', 'defrag', 'Обслуживание дисков', 'almost_none'),
        ]),
        ...(m.purpose ? [group(`purpose_${m.purpose}`, 'Дом и интернет', 'Вы выбрали это назначение.', [item('disable_ads_id', 'tweak', 'disable_ads_id', 'Отключить идентификатор рекламы', 'almost_none')])] : []),
      ];
  return {
    supported: true,
    passport: { summary: 'Ноутбук, 8 ГБ памяти, SSD, Windows 11 Домашняя 25H2, свободно 12 из 237 ГБ', summary_en: 'Laptop' },
    support: { expired: false, text: 'Обновления безопасности — до октября 2027 года.', text_en: 'Until October 2027.' },
    view_only: m.viewOnly ? { reason: 'Компьютер подключён к организации, поэтому настройки здесь только показываются.', reason_en: 'Organization.' } : null,
    purpose: m.purpose,
    recommendation: m.viewOnly ? null : m.purpose ? 'Советуем набор «Дом и интернет»; добавка «Мало места»: на диске свободно 5 %.' : 'Скажите, для чего этот компьютер, и мы предложим набор.',
    recommendation_en: 'Suggestion.',
    unsuitable: { disable_hibernation: UNFIT },
    tweak_ids: m.viewOnly || !m.purpose ? [] : ['disable_ads_id'],
    groups,
  };
}

async function mockSyshelp(page: Page, opts: Partial<Mock> = {}): Promise<Mock> {
  const m: Mock = { calls: [], purpose: null, helper: false, viewOnly: false, reverted: false, startAnswer: 'running', ...opts };
  const json = (route: any, body: any, status = 200) =>
    route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
  await page.route('**/api/syshelp/**', async (route) => {
    const req = route.request();
    const path = new URL(req.url()).pathname;
    const body = req.method() === 'GET' ? null : req.postDataJSON();
    if (req.method() !== 'GET') m.calls.push({ method: req.method(), path, body });

    if (path.endsWith('/status'))
      return json(route, {
        elevated: false,
        system_changes_available: true,
        tweaks_applied: m.reverted ? 1 : 0,
        snapshots: 0,
        power: { source: 'ac' },
        helper: { running: m.helper },
        helper_can_start: true,
      });
    if (path.endsWith('/catalog')) return json(route, { is_windows: true, system_changes_available: true, elevated: false, tweaks: TWEAKS });
    if (path.endsWith('/journal'))
      return json(route, {
        items: m.reverted
          ? [{ id: 1, tweak_id: 'disable_ads_id', session_id: 's-1', action: 'apply', risk: 'low', applied_at: 1_700_000_000, rolled_back: false }]
          : [],
        applied: [],
      });
    if (path.endsWith('/recheck'))
      return json(route, { reverted: m.reverted ? [{ tweak_id: 'disable_ads_id', title: 'Отключить идентификатор рекламы', title_en: 'Ads ID' }] : [] });
    if (path.endsWith('/profile')) return json(route, profile(m));
    if (path.endsWith('/purpose')) {
      m.purpose = body.purpose;
      return json(route, { purpose: body.purpose });
    }
    if (path.endsWith('/helper/start')) {
      if (m.startAnswer === 'running') {
        m.helper = true;
        return json(route, { status: 'running', running: true });
      }
      return json(route, { status: 'cancelled', running: false, message: 'Запрос прав отклонён, изменения не применяются.', message_en: 'Declined.' });
    }
    if (path.endsWith('/helper/stop')) {
      m.helper = false;
      return json(route, { status: 'stopped', running: false });
    }
    if (path.endsWith('/tweaks/package/apply')) {
      if (body.dry_run)
        return json(route, {
          dry_run: true,
          needs_admin: false,
          items: [
            { tweak_id: 'disable_ads_id', title: 'Отключить идентификатор рекламы', status: 'preview', can_apply: true, would_change: true, already_applied: false, risk: 'low', before: '1', after: '0' },
          ],
        });
      return json(route, { session_id: 's-2', status: 'applied', applied: [{ tweak_id: 'disable_ads_id', title: 'Отключить идентификатор рекламы', status: 'applied', before: '1', after: '0' }], failed: [], skipped: [], can_rollback: true });
    }
    return json(route, {});
  });
  return m;
}

async function openMyPc(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('Положение и мой ПК');
  await page.keyboard.press('Enter');
  await expect
    .poll(() => page.evaluate(() => document.querySelector('[aria-current="page"]')?.textContent?.trim() || ''))
    .toBe('Положение и мой ПК');
  await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
  await expect(page.getByText('Оптимизация Windows')).toBeVisible({ timeout: 20_000 });
}

test('паспорт, вопрос о назначении, набор с предпросмотром и применением', async ({ page }) => {
  const m = await mockSyshelp(page);
  await openMyPc(page);
  await expect(page.getByTestId('pc-passport')).toContainText('Ноутбук, 8 ГБ памяти, SSD');
  await expect(page.getByTestId('pc-support')).toContainText('до октября 2027');
  await expect(page.getByTestId('pc-recommendation')).toContainText('Скажите, для чего');
  await expect(page.getByTestId('pc-set-preview')).toHaveCount(0);

  await page.getByTestId('pc-purpose-home').click();
  await expect(page.getByTestId('pc-purpose-home')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('pc-recommendation')).toContainText('Мало места');
  expect(m.calls.find((c) => c.path.endsWith('/purpose'))).toMatchObject({ method: 'PUT', body: { purpose: 'home' } });

  const base = page.getByTestId('pc-set-group-base');
  await base.locator('summary').click();
  await expect(base).toContainText('польза: заметно');
  await expect(base.getByRole('button', { name: 'Открыть окно Windows' })).toBeVisible();
  await expect(base.getByRole('button', { name: 'Показать на этом экране' })).toBeVisible();

  await page.getByTestId('pc-set-preview').click();
  await expect(page.getByTestId('pc-package-preview-card')).toContainText('Предпросмотр набора');
  // до «Применить выбранное» был только предпросмотр
  expect(m.calls.filter((c) => c.path.endsWith('/package/apply'))).toEqual([expect.objectContaining({ body: { dry_run: true, set: true } })]);
  await page.getByTestId('pc-package-apply').click();
  await expect(page.getByTestId('pc-package-result')).toHaveAttribute('data-status', 'applied');
  expect(m.calls.filter((c) => c.path.endsWith('/package/apply')).at(-1)?.body).toEqual({ ids: ['disable_ads_id'], set: true });

  await page.getByTestId('pc-not-done').locator('summary').click();
  await expect(page.getByTestId('pc-not-done')).toContainText('Чистка реестра');
});

test('гибернация на ноутбуке: серая, с причиной и без кнопок', async ({ page }) => {
  await mockSyshelp(page);
  await openMyPc(page);
  await expect(page.getByTestId('pc-unfit-disable_hibernation')).toContainText('На ноутбуке гибернацию не отключаем');
  await expect(page.getByTestId('pc-apply-disable_hibernation')).toHaveCount(0);
  await expect(page.getByTestId('pc-preview-btn-disable_hibernation')).toHaveCount(0);
});

test('«Разрешить изменения»: запрос только по нажатию, отказ показан спокойно, разрешение можно снять', async ({ page }) => {
  const m = await mockSyshelp(page, { startAnswer: 'cancelled' });
  await openMyPc(page);
  await expect(page.getByTestId('pc-elevated-strip')).toContainText('Обычные права');
  expect(m.calls.filter((c) => c.path.includes('/helper/'))).toEqual([]);

  await page.getByTestId('pc-helper-start').click();
  await expect(page.getByTestId('pc-helper-message')).toContainText('отклонён');

  m.startAnswer = 'running';
  await page.getByTestId('pc-helper-start').click();
  await expect(page.getByTestId('pc-helper-running')).toContainText('Изменения разрешены');
  await page.getByTestId('pc-helper-stop').click();
  await expect(page.getByTestId('pc-helper-start')).toBeVisible();
});

test('компьютер организации: только показ', async ({ page }) => {
  await mockSyshelp(page, { viewOnly: true });
  await openMyPc(page);
  await expect(page.getByTestId('pc-org-view-only')).toContainText('Только показ');
  await expect(page.getByTestId('pc-passport')).toBeVisible();
  await expect(page.getByTestId('pc-purpose-home')).toHaveCount(0);
  await expect(page.getByTestId('pc-set-preview')).toHaveCount(0);
  await expect(page.getByTestId('pc-helper-start')).toHaveCount(0);
  await expect(page.getByTestId('pc-apply-disable_ads_id')).toHaveCount(0);
});

test('перепроверка: вернувшееся названо и само не применяется', async ({ page }) => {
  const m = await mockSyshelp(page, { reverted: true });
  await openMyPc(page);
  await expect(page.getByTestId('pc-reverted')).toContainText('Отключить идентификатор рекламы');
  await expect(page.getByTestId('pc-tweak-disable_ads_id')).toContainText('вернулось как было');
  await expect(page.getByTestId('pc-preview-btn-disable_ads_id')).toBeVisible();
  await expect(page.getByTestId('pc-rollback-disable_ads_id')).toBeVisible();
  expect(m.calls).toEqual([]);
});

test('ширина 390: набор и список «не делаем» без горизонтальной прокрутки', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockSyshelp(page, { purpose: 'home' });
  await openMyPc(page);
  await page.getByTestId('pc-set-group-base').locator('summary').click();
  await page.getByTestId('pc-not-done').locator('summary').click();
  await page.getByTestId('pc-set-preview').click();
  await expect(page.getByTestId('pc-package-preview-card')).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});
