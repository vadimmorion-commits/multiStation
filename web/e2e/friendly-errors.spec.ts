import { test, expect, Page } from '@playwright/test';
import { openBlock } from './settings-blocks';

// Сбой запроса не должен показывать пользователю коды и сырые тексты: только спокойные фразы.
// Сбои имитируются через page.route, настоящий узел при этом не меняется.

const FORBIDDEN = /\b(500|403|401|404|409|HTTP|Failed|Error|Exception|fetch)\b/i;

function watch(page: Page) {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push('pageerror: ' + e.message));
  return problems;
}

async function openSecurity(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-password-accordion');
}

async function trySetPassword(page: Page) {
  await page.getByPlaceholder('Новый пароль (мин. 8 символов)').fill('correct-horse-battery');
  await page.getByRole('button', { name: 'Сохранить пароль' }).click();
}

async function expectSoftToast(page: Page, expected: RegExp) {
  const toast = page.locator('#toast');
  await expect(toast).toBeVisible();
  await expect(toast).toContainText(expected);
  const text = (await toast.innerText()).trim();
  expect(text, 'в тосте не должно быть кодов и технических слов').not.toMatch(FORBIDDEN);
}

test('сбой сервера (500): тост без «500» и «Error»', async ({ page }) => {
  const problems = watch(page);
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 500, contentType: 'application/json', body: JSON.stringify({ error: 'Internal Error: sqlite failure at db.rs:42' }) }),
  );
  await trySetPassword(page);
  await expectSoftToast(page, /Не получилось|на нашей стороне/);
  expect(problems).toEqual([]);
});

test('нет прав (403, «только владелец»): говорим про владельца, а не про пароль', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify({ error: 'forbidden: owner only' }) }),
  );
  await trySetPassword(page);
  await expectSoftToast(page, /доступно владельцу/);
  await expect(page.locator('#toast')).not.toContainText('Пароль не подошёл');
});

test('403 с кодом child_forbidden: действие доступно владельцу семьи', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify({ error: 'x', code: 'child_forbidden' }) }),
  );
  await trySetPassword(page);
  await expect(page.locator('#toast')).toBeVisible();
  await expect(page.locator('#toast')).not.toContainText('Пароль не подошёл');
});

test('401 при смене пароля: «Пароль не подошёл»', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 401, contentType: 'application/json', body: JSON.stringify({ error: 'invalid credentials' }) }),
  );
  await trySetPassword(page);
  await expectSoftToast(page, /Пароль не подошёл/);
});

test('обрыв сети: «Нет связи с узлом» вместо «Failed to fetch»', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) => route.abort('failed'));
  await trySetPassword(page);
  await expectSoftToast(page, /Нет связи с программой/);
});

test('англоязычный текст сервера не показывается пользователю', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 400, contentType: 'application/json', body: JSON.stringify({ error: 'password too weak: entropy check failed' }) }),
  );
  await trySetPassword(page);
  const toast = page.locator('#toast');
  await expect(toast).toBeVisible();
  await expect(toast).not.toContainText(/entropy|weak|password too/i);
});

test('тост закрывается кнопкой и не содержит JSON', async ({ page }) => {
  await openSecurity(page);
  await page.route('**/api/security/password', (route) =>
    route.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"boom"}' }),
  );
  await trySetPassword(page);
  const toast = page.locator('#toast');
  await expect(toast).toBeVisible();
  await expect(toast).not.toContainText(/[{}"]/);
  await toast.getByRole('button', { name: 'Закрыть' }).click();
  await expect(toast).toHaveCount(0);
});
