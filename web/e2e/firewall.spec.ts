import { test, expect, Page } from '@playwright/test';

// «Выполнить от имени администратора», когда помощника нет. Запуск всегда подменён: окно UAC здесь не показывается.

const lanInfo = {
  lan_ip: '192.168.1.20',
  advertise_url: 'http://192.168.1.20:4000',
  advertised_on_lan: true,
  peer_port: 4000,
  discovery_port: 43100,
  peers: [],
  is_windows: true,
  firewall_command: "New-NetFirewallRule -DisplayName 'MultiStation LAN TCP 4000'",
  firewall_command_external: "New-NetFirewallRule -DisplayName 'MultiStation external TCP 4000'",
  firewall_command_remove_external: "Remove-NetFirewallRule -DisplayName 'MultiStation external TCP 4000'",
};

const answer = (status: string, message: string) => ({
  ok: status === 'done',
  status,
  exit_code: status === 'done' ? 0 : null,
  message,
  message_en: message,
});

/** Подменяет оба вызова узла; все POST перехватываются, до настоящего запуска они не доходят. */
async function openLanHelp(
  page: Page,
  opts: { helper: boolean; isPublic?: boolean; post?: { status?: number; json: unknown }; info?: Record<string, unknown> },
) {
  const calls: unknown[] = [];
  await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: { ...lanInfo, ...(opts.info || {}) } }));
  await page.route('**/api/network/firewall/elevated', (route) => {
    if (route.request().method() === 'GET') {
      return route.fulfill({ json: { is_windows: true, helper_available: opts.helper, network_public: opts.isPublic ?? false } });
    }
    calls.push(route.request().postDataJSON());
    return route.fulfill(opts.post ?? { json: answer('done', 'Правило брандмауэра изменено.') });
  });
  await page.setViewportSize({ width: 390, height: 900 });
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.keyboard.press('Control+K');
  await page.keyboard.type('Сеть и каналы');
  await page.keyboard.press('Enter');
  await page.getByRole('tab', { name: 'Помощь по локальной сети' }).click();
  await expect(page.getByText('3. Брандмауэр ОС')).toBeVisible();
  return calls;
}

test('помощника нет: кнопка запуска от имени администратора, успех только по ответу узла', async ({ page }) => {
  const calls = await openLanHelp(page, { helper: false });
  await expect(page.getByTestId('lan-firewall-helper')).toHaveCount(0);
  await expect(page.getByText('Появится запрос Windows').first()).toBeVisible();
  await expect(page.getByTestId('lan-network-public')).toHaveCount(0);
  await page.getByTestId('lan-firewall-elevated').click();
  await expect(page.getByTestId('lan-elevated-result')).toHaveText('Правило брандмауэра изменено.');
  await expect(page.getByTestId('lan-other-firewall')).toContainText('только брандмауэр Windows');
  await page.getByTestId('lan-external-elevated-open').click();
  await expect.poll(() => calls).toEqual([
    { rule: 'lan', enabled: true },
    { rule: 'external', enabled: true },
  ]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
});

test('отказ в окне Windows: настоящая причина, без слов об успехе', async ({ page }) => {
  await openLanHelp(page, { helper: false, post: { json: answer('cancelled', 'Запрос Windows отклонён, ничего не изменено.') } });
  await page.getByTestId('lan-firewall-elevated').click();
  await expect(page.getByTestId('lan-elevated-result')).toHaveText('Запрос Windows отклонён, ничего не изменено.');
  await expect(page.getByText('Правило брандмауэра изменено.')).toHaveCount(0);
});

test('помощник отказал: появляется прямой запуск', async ({ page }) => {
  await page.route('**/api/network/firewall/helper', (route) => route.fulfill({ status: 400, json: { error: 'x' } }));
  await openLanHelp(page, { helper: true });
  await expect(page.getByTestId('lan-firewall-elevated')).toHaveCount(0);
  await page.getByTestId('lan-firewall-helper').click();
  await expect(page.locator('#toast')).not.toContainText('Подтвердите запрос');
  await expect(page.getByTestId('lan-firewall-elevated')).toBeVisible();
});

test('помощник не запустился (папка без защиты): настоящая причина, без слов об успехе и без UAC', async ({ page }) => {
  // Узел отвечает 200 с ok:false и причиной: окна UAC в этот момент не было (src/api.rs, network_firewall_helper).
  await page.route('**/api/network/firewall/helper', (route) =>
    route.fulfill({
      json: {
        ok: false,
        changed: false,
        helper_started: false,
        status: 'unavailable',
        reason: 'install_not_protected',
        message: 'Права администратора доступны, когда программа установлена для всех пользователей.',
        message_en: 'Administrator rights are available when the program is installed for all users.',
      },
    }),
  );
  await openLanHelp(page, { helper: true });
  await page.getByTestId('lan-firewall-helper').click();
  await expect(page.locator('#toast')).toContainText('Права администратора доступны');
  await expect(page.locator('#toast')).not.toContainText('создано через помощника');
  // И остаётся ручной путь: команда и запуск от имени администратора.
  await expect(page.getByTestId('lan-firewall-elevated')).toBeVisible();
});

test('сторонний брандмауэр: предупреждение в проверке и отдельной строкой', async ({ page }) => {
  await openLanHelp(page, { helper: false, info: { third_party_firewall: ['ESET Security'] } });
  await expect(page.getByTestId('lan-third-party-firewall')).toContainText('ESET Security');
  await expect(page.getByText('На компьютере есть сторонний брандмауэр: ESET Security')).toBeVisible();
});

test('общедоступная сеть: сказано, что правило пока не подействует', async ({ page }) => {
  await openLanHelp(page, { helper: false, isPublic: true });
  await expect(page.getByTestId('lan-network-public')).toContainText('пока сеть не станет частной');
});

test('детский профиль: кнопок запуска нет', async ({ page }) => {
  await page.route('**/api/roles/policy', (route) => route.fulfill({ json: { policy: { role: 'child', restrictions: {} } } }));
  await openLanHelp(page, { helper: false });
  await expect(page.getByTestId('lan-firewall-command')).toBeVisible();
  await expect(page.getByTestId('lan-firewall-elevated')).toHaveCount(0);
  await expect(page.getByTestId('lan-external-elevated-open')).toHaveCount(0);
});
