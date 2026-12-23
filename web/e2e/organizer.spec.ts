import { test, expect, Page } from '@playwright/test';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Мастер «Порядок и каталоги» на настоящем узле: профиль → правила → предпросмотр → применение →
// история → откат на временной папке. Проверяется в RU и EN на телефонной и настольной ширине.

const SETTINGS_KEY = 'multistation_dpp_settings_v1';

function walkFiles(dir: string): string[] {
  if (!existsSync(dir)) return [];
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) out.push(...walkFiles(full));
    else out.push(full);
  }
  return out;
}

function makeFixture() {
  const root = mkdtempSync(path.join(tmpdir(), 'dpp-org-e2e-'));
  const src = path.join(root, 'inbox');
  const dest = path.join(root, 'library');
  mkdirSync(src);
  mkdirSync(dest);
  writeFileSync(path.join(src, 'Черновик.txt'), 'hello organizer');
  writeFileSync(path.join(src, 'Смета 2026.pdf'), '%PDF-1.4 test');
  writeFileSync(path.join(src, 'заметки.md'), '# notes');
  return { root, src, dest };
}

function watch(page: Page) {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  page.on('console', (m) => m.type() === 'error' && problems.push('console: ' + m.text()));
  page.on('response', (r) => r.status() >= 500 && problems.push(`${r.status()} ${r.url()}`));
  return problems;
}

const STRINGS = {
  ru: { nav: 'Файлы и документы', title: 'Порядок и каталоги', tabHistory: 'История и корзина' },
  en: { nav: 'Files & Docs', title: 'Organize & Catalog', tabHistory: 'History & Trash' },
};

const COMBOS = [
  { name: 'RU 1280', width: 1280, height: 900, lang: 'ru' as const },
  { name: 'RU 420', width: 420, height: 900, lang: 'ru' as const },
  { name: 'EN 1280', width: 1280, height: 900, lang: 'en' as const },
  { name: 'EN 420', width: 420, height: 900, lang: 'en' as const },
];

for (const c of COMBOS) {
  test(`организатор (${c.name}): предпросмотр → применение → история → откат`, async ({ page }) => {
    test.setTimeout(60_000);
    const problems = watch(page);
    const fixture = makeFixture();
    try {
      await page.setViewportSize({ width: c.width, height: c.height });
      if (c.lang === 'en') {
        await page.addInitScript(
          ({ key, lang }) => {
            try {
              localStorage.setItem(key, JSON.stringify({ lang }));
            } catch {
              /* storage disabled */
            }
          },
          { key: SETTINGS_KEY, lang: c.lang }
        );
      }
      const t = STRINGS[c.lang];

      await page.goto(process.env.DPP_URL!);
      await page.getByRole('button', { name: t.nav }).first().click();
      await page.getByTestId('organizer-open').click();

      const modal = page.getByTestId('org-modal');
      await expect(modal).toBeVisible();
      await expect(modal.getByRole('heading', { name: t.title })).toBeVisible();

      // Шаг 1: для раздела «Файлы» выбран профиль документов; идём к правилам.
      await expect(page.getByTestId('org-next-btn')).toBeEnabled({ timeout: 10_000 });
      await page.getByTestId('org-next-btn').click();

      // Шаг 2: источники, назначение и правила.
      await page.getByTestId('org-sources').fill(fixture.src);
      await page.getByTestId('org-dest').fill(fixture.dest);
      await expect(page.getByTestId('org-mode')).toHaveValue('copy');
      await page.getByTestId('org-preview-btn').click();

      // Шаг 3: предпросмотр «до → после» и реальные строки операций.
      await expect(page.getByTestId('org-summary')).toBeVisible({ timeout: 15_000 });
      await expect(page.getByTestId('org-op-row')).toHaveCount(3);
      await expect(page.getByTestId('org-op-row').first()).toContainText(fixture.src);

      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      expect(overflow).toBeLessThanOrEqual(1);

      // Применение.
      await page.getByTestId('org-apply-btn').click();
      await expect(page.getByTestId('org-apply-result')).toHaveAttribute('data-state', 'applied', {
        timeout: 20_000,
      });
      expect(walkFiles(fixture.src)).toHaveLength(3);
      expect(walkFiles(fixture.dest)).toHaveLength(3);
      // Конечные пути «после»: {тип}/{расширение}/имя, имена файлов сохранены.
      for (const [ext, name] of [
        ['txt', 'Черновик.txt'],
        ['pdf', 'Смета 2026.pdf'],
        ['md', 'заметки.md'],
      ]) {
        expect(existsSync(path.join(fixture.dest, 'Документы', ext, name))).toBe(true);
      }

      // История: пакет в журнале, состояние «применён», откат из истории.
      await page.getByTestId('org-go-history-btn').click();
      const firstRow = page.getByTestId('org-journal-row').first();
      await expect(firstRow).toHaveAttribute('data-state', 'applied', { timeout: 10_000 });
      await firstRow.getByTestId('org-history-rollback-btn').click();
      await expect(page.getByTestId('org-rollback-result')).toBeVisible({ timeout: 15_000 });
      await expect(firstRow).toHaveAttribute('data-state', 'rolled_back', { timeout: 10_000 });

      expect(walkFiles(fixture.src)).toHaveLength(3);
      // откат копий не стирает их, а кладёт в карантин (.dpp-quarantine) на 30 дней
      expect(walkFiles(fixture.dest).filter((f) => !f.includes('.dpp-quarantine'))).toHaveLength(0);
      expect(existsSync(path.join(fixture.src, 'Черновик.txt'))).toBe(true);

      await page.getByTestId('org-close').click();
      await expect(modal).toHaveCount(0);
      expect(problems).toEqual([]);
    } finally {
      // Временную папку убираем всегда, даже если проверка упала.
      rmSync(fixture.root, { recursive: true, force: true });
    }
  });
}

// Закрытие мастера: подложка не закрывает окно при несохранённых правках и при занятости, Esc закрывает в покое.
test('организатор: клик по подложке не закрывает при правках и при построении плана, Esc закрывает в покое', async ({ page }) => {
  test.setTimeout(60_000);
  const problems = watch(page);
  const fixture = makeFixture();
  try {
    await page.setViewportSize({ width: 420, height: 900 });
    // Построение плана искусственно задерживаем, чтобы мастер заведомо был «занят».
    await page.route('**/api/organizer/preview', async (route) => {
      await new Promise((r) => setTimeout(r, 2500));
      await route.continue();
    });
    await page.goto(process.env.DPP_URL!);
    await page.getByRole('button', { name: STRINGS.ru.nav }).first().click();
    await page.getByTestId('organizer-open').click();
    const modal = page.getByTestId('org-modal');
    const backdrop = page.getByTestId('org-backdrop');
    await expect(modal).toBeVisible();
    await expect(page.getByTestId('org-next-btn')).toBeEnabled({ timeout: 10_000 });
    await page.getByTestId('org-next-btn').click();

    // Несохранённые правки: подложка не закрывает, Esc просит подтверждение, «Остаться» возвращает к мастеру.
    await page.getByTestId('org-sources').fill(fixture.src);
    await page.getByTestId('org-dest').fill(fixture.dest);
    await backdrop.click({ position: { x: 4, y: 4 } });
    await expect(modal).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('org-close-confirm')).toBeVisible();
    await page.getByTestId('org-close-stay').click();
    await expect(page.getByTestId('org-close-confirm')).toHaveCount(0);
    await expect(modal).toBeVisible();

    // Занято (строится план): подложка не закрывает окно.
    await page.getByTestId('org-preview-btn').click();
    await expect(page.getByTestId('org-preview-btn')).toBeDisabled();
    await backdrop.click({ position: { x: 4, y: 4 } });
    await expect(modal).toBeVisible();
    await expect(page.getByTestId('org-summary')).toBeVisible({ timeout: 20_000 });

    // В покое Esc закрывает окно (незавершённый план убирается тихо).
    await page.keyboard.press('Escape');
    await expect(modal).toHaveCount(0);
    expect(walkFiles(fixture.src)).toHaveLength(3);
    // откат копий не стирает их, а кладёт в карантин (.dpp-quarantine) на 30 дней
      expect(walkFiles(fixture.dest).filter((f) => !f.includes('.dpp-quarantine'))).toHaveLength(0);
    expect(problems).toEqual([]);
  } finally {
    rmSync(fixture.root, { recursive: true, force: true });
  }
});

test('организатор: карантин показывает «возвращается»/«удаляется» без кодов, 409 ядра — спокойные фразы', async ({ page }) => {
  test.setTimeout(60_000);
  const items = [
    { quarantine_id: 1, batch_id: 'b1', op_id: 1, original_path: 'C:/x/a.txt', quarantine_path: 'q/1', size: 10, sha256: '', state: 'held', created_at: 1, expires_at: 4102444800, restored_at: null, restored_path: '', purged_at: null, error: '' },
    { quarantine_id: 2, batch_id: 'b1', op_id: 2, original_path: 'C:/x/b.txt', quarantine_path: 'q/2', size: 10, sha256: '', state: 'restoring', created_at: 1, expires_at: 4102444800, restored_at: null, restored_path: '', purged_at: null, error: '' },
    { quarantine_id: 3, batch_id: 'b1', op_id: 3, original_path: 'C:/x/c.txt', quarantine_path: 'q/3', size: 10, sha256: '', state: 'purging', created_at: 1, expires_at: 1, restored_at: null, restored_path: '', purged_at: null, error: '' },
  ];
  await page.route('**/api/organizer/quarantine', (route) => route.fulfill({ json: { items } }));
  await page.route('**/api/organizer/quarantine/1/restore', (route) =>
    route.fulfill({ status: 409, json: { error: 'Идёт упорядочивание файлов, работа с карантином или восстановление базы. Дождитесь завершения и повторите' } }),
  );
  await page.route('**/api/organizer/quarantine/purge', (route) =>
    route.fulfill({ status: 409, json: { error: 'Идёт упорядочивание файлов, работа с карантином или восстановление базы. Дождитесь завершения и повторите' } }),
  );
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: STRINGS.ru.nav }).first().click();
  await page.getByTestId('organizer-open').click();
  await page.getByRole('tab', { name: STRINGS.ru.tabHistory }).click();

  const states = page.getByTestId('org-quarantine-state');
  await expect(states).toHaveCount(3);
  await expect(states.nth(1)).toHaveText('Возвращается…');
  await expect(states.nth(2)).toHaveText('Удаляется окончательно…');
  // для записей «в процессе» кнопки «Вернуть» нет, только для «В карантине»
  await expect(page.getByTestId('org-restore-btn')).toHaveCount(1);

  await page.getByTestId('org-restore-btn').click();
  await expect(page.getByTestId('org-soft')).toContainText('Карантин сейчас занят');
  await page.getByRole('button', { name: 'Очистить истёкшие' }).click();
  await expect(page.getByTestId('org-soft')).toContainText('Карантин сейчас занят');
  const text = await page.getByTestId('org-modal').innerText();
  expect(text).not.toMatch(/restoring|purging|unknown/);
});
