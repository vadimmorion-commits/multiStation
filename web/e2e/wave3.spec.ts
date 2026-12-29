import { test, expect, Page } from '@playwright/test';
import { openBlock } from './settings-blocks';

// Третья волна: автозавершение присоединения к семье, перенос избранного медиа на узел, переключатели «Общие»,
// заглушка чата и подпись «Только на этом устройстве». Ответы узла подменяются через page.route,
// настоящий узел не меняется.

const ME = { device_id: 'dev-e2e-me', name: 'Мой ПК' };

async function openNetwork(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
  await expect(page.getByRole('heading', { name: 'Сеть и отказоустойчивые каналы связи' })).toBeVisible();
}

test('присоединение: после одобрения владельцем вход завершается сам, без второго нажатия', async ({ page }) => {
  test.setTimeout(60_000);
  let joined = false;
  let joinCalls = 0;
  await page.route('**/api/status', (route) =>
    route.fulfill({
      json: joined
        ? {
            identity: ME,
            network: ['net-e2e', 'Семья e2e', 'dev-owner'],
            devices: [
              { device_id: ME.device_id, name: ME.name, status: 'active', address: '', transport: 'lan', capabilities: [] },
              { device_id: 'dev-owner', name: 'Ноутбук', status: 'active', address: '', transport: 'lan', capabilities: [] },
            ],
            node: {},
          }
        : { identity: ME, network: null, devices: [], node: {} },
    }),
  );
  await page.route('**/api/network/join', async (route) => {
    joinCalls += 1;
    if (joinCalls === 1) return route.fulfill({ json: { join: { pending: true, network_name: 'Семья e2e' }, sync: [] } });
    // со второго обращения владелец «одобрил» устройство
    joined = true;
    return route.fulfill({ json: { join: { joined: true, network_name: 'Семья e2e' }, sync: [] } });
  });
  await openNetwork(page);
  await page.getByLabel('Код приглашения').fill('dpp://invite/e2e-mock');
  await page.getByRole('button', { name: 'Присоединиться' }).click();
  await expect(page.getByTestId('join-pending')).toBeVisible();
  // повторять запрос вручную не нужно: опрос раз в 5 секунд сам завершает вход
  await expect(page.getByTestId('family-name')).toHaveText('Семья e2e', { timeout: 20_000 });
  await expect(page.locator('#toast')).toContainText('Вы в семье');
  expect(joinCalls).toBe(2);
});

test('приглашение: подсказка про сеть только для частного адреса', async ({ page }) => {
  const payload = (url: string) =>
    'dpp://invite/' + Buffer.from(JSON.stringify({ network_id: 'n', url })).toString('base64url');
  let code = payload('http://192.168.1.20:4000');
  await page.route('**/api/status', (route) =>
    route.fulfill({
      json: {
        identity: ME,
        network: ['net-e2e', 'Семья e2e', ME.device_id],
        devices: [{ device_id: ME.device_id, name: ME.name, status: 'active', address: '', transport: 'lan', capabilities: [] }],
        node: {},
      },
    }),
  );
  await page.route('**/api/network/invite', (route) =>
    route.fulfill({ json: { invite_code: code, expires_at: Math.floor(Date.now() / 1000) + 3600 } }),
  );
  await openNetwork(page);
  await expect(page.getByTestId('invite-lan-only')).toContainText('пока устройства в одной сети');
  await expect(page.getByTestId('qr-note')).toContainText('dppc2.');
  // публичный адрес: подсказки нет
  code = payload('https://family.example.org');
  await page.getByRole('button', { name: 'Новый код' }).click();
  await expect(page.getByTestId('invite-lan-only')).toHaveCount(0);
});

test('медиа: избранное из браузера переносится на узел один раз', async ({ page }) => {
  let putBody: any = null;
  let putCalls = 0;
  await page.addInitScript(() => {
    if (!localStorage.getItem('multistation_media_favorites_migrated')) {
      localStorage.setItem('multistation_media_favorites_v1', JSON.stringify(['e2e-a', 'e2e-b']));
    }
  });
  await page.route('**/api/media/favorites', async (route) => {
    const m = route.request().method();
    if (m === 'PUT') {
      putCalls += 1;
      putBody = route.request().postDataJSON();
      return route.fulfill({ json: { ids: putBody.ids, count: putBody.ids.length } });
    }
    return route.fulfill({ json: { ids: [], count: 0 } });
  });
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Медиа' }).first().click();
  await expect.poll(() => putBody).toEqual({ ids: ['e2e-a', 'e2e-b'] });
  await expect
    .poll(() =>
      page.evaluate(() => ({
        flag: localStorage.getItem('multistation_media_favorites_migrated'),
        legacy: localStorage.getItem('multistation_media_favorites_v1'),
      })),
    )
    .toEqual({ flag: '1', legacy: null });
  // повторный вход в раздел не переносит заново
  await page.getByRole('button', { name: 'Обзор' }).first().click();
  await page.getByRole('button', { name: 'Медиа' }).first().click();
  await page.waitForTimeout(500);
  expect(putCalls).toBe(1);
});

async function openGeneral(page: Page) {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: 'Общие' }).first().click();
  await expect(page.getByTestId('app-controls')).toBeVisible();
}

test('настройки «Общие»: автозапуск и работа в фоне переключаются через узел', async ({ page }) => {
  const calls: { autostart: any[]; keep: any[] } = { autostart: [], keep: [] };
  let autostart = false;
  let keep = true;
  await page.route('**/api/autostart', async (route) => {
    if (route.request().method() === 'POST') {
      const b = route.request().postDataJSON();
      calls.autostart.push(b);
      autostart = !!b.enabled;
    }
    return route.fulfill({ json: { supported: true, enabled: autostart, autostart_enabled: autostart } });
  });
  await page.route('**/api/app/keep-running', async (route) => {
    if (route.request().method() === 'POST') {
      const b = route.request().postDataJSON();
      calls.keep.push(b);
      keep = !!b.keep_running_on_close;
    }
    return route.fulfill({ json: { keep_running_on_close: keep } });
  });
  await openGeneral(page);
  const auto = page.getByRole('switch', { name: 'Запускать при входе в систему' });
  const bg = page.getByRole('switch', { name: /Продолжать работу в фоне/ });
  await expect(auto).toHaveAttribute('aria-checked', 'false');
  await expect(bg).toHaveAttribute('aria-checked', 'true');
  await expect(page.getByTestId('setting-keep-running')).toContainText('остановит связь с другими устройствами');
  await auto.click();
  await expect(auto).toHaveAttribute('aria-checked', 'true');
  expect(calls.autostart).toEqual([{ enabled: true }]);
  await bg.click();
  await expect(bg).toHaveAttribute('aria-checked', 'false');
  expect(calls.keep).toEqual([{ keep_running_on_close: false }]);
});

test('настройки «Общие»: ребёнок (403) и система без автозапуска не видят лишних переключателей', async ({ page }) => {
  await page.route('**/api/autostart', (route) => route.fulfill({ status: 403, json: { error: 'adult only' } }));
  await page.route('**/api/app/keep-running', (route) => route.fulfill({ status: 403, json: { error: 'adult only' } }));
  await openGeneral(page);
  await expect(page.getByTestId('setting-autostart')).toHaveCount(0);
  await expect(page.getByTestId('setting-keep-running')).toHaveCount(0);
});

test('настройки «Общие»: автозапуск скрыт, если система его не поддерживает', async ({ page }) => {
  await page.route('**/api/autostart', (route) => route.fulfill({ json: { supported: false, enabled: false, autostart_enabled: false } }));
  await openGeneral(page);
  await expect(page.getByTestId('setting-autostart')).toHaveCount(0);
  await expect(page.getByTestId('setting-keep-running')).toBeVisible();
});

// ---------- чаты: заглушка и «Только на этом устройстве» ----------

function chatRow(extra: Record<string, unknown>) {
  return {
    conversation_id: 'conv-e2e-mute',
    title: 'Чат для заглушки',
    kind: 'group',
    unread: 3,
    message_count: 1,
    last_body: 'привет',
    last_at: new Date().toISOString(),
    ...extra,
  };
}

async function openMockedChat(page: Page, list: () => any[]) {
  await page.setViewportSize({ width: 390, height: 800 });
  await page.route('**/api/chats', (route) =>
    route.request().method() === 'GET' ? route.fulfill({ json: { chats: list() } }) : route.continue(),
  );
  await page.route('**/api/chats/conv-e2e-mute/messages', (route) =>
    route.fulfill({
      json: {
        messages: [
          {
            message_id: 'm-e2e-1',
            sender_device_id: 'dev-e2e-me',
            sender_name: 'Мой ПК',
            body: 'привет',
            created_at: new Date().toISOString(),
            mine: true,
            delivery_status: 'local',
            reactions: [],
          },
        ],
      },
    }),
  );
  await page.route('**/api/chats/conv-e2e-mute/read', (route) => route.fulfill({ json: { marked: 0 } }));
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Чаты' }).first().click();
  // на телефоне сначала список «Все чаты»: переписка открывается нажатием (чат в подмене один, название может быть пустым)
  await page.getByTestId('chat-list-item').first().click();
  await expect(page.getByTestId('chat-msg').first()).toBeVisible();
}

test('чат: заглушка на час уходит на узел, значок и серый счётчик в списке, звук возвращается', async ({ page }) => {
  let state: { muted: boolean; muted_until?: string | null } = { muted: false, muted_until: null };
  const puts: any[] = [];
  await page.route('**/api/chats/conv-e2e-mute/mute', async (route) => {
    const b = route.request().postDataJSON();
    puts.push(b);
    state = { muted: !!b.muted, muted_until: b.until ?? null };
    return route.fulfill({ json: { conversation_id: 'conv-e2e-mute', ...state } });
  });
  await openMockedChat(page, () => [chatRow(state)]);
  // подпись статуса «Только на этом устройстве» и пункт в легенде
  await expect(page.getByTestId('chat-msg-status').first()).toContainText('Только на этом устройстве');
  await expect(page.getByTestId('chat-legend-local')).toBeVisible();

  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-mute').click();
  await page.getByTestId('chat-confirm-mute-1h').click();
  await expect.poll(() => puts.length).toBe(1);
  expect(puts[0].muted).toBe(true);
  const until = Date.parse(puts[0].until);
  expect(until - Date.now()).toBeGreaterThan(50 * 60 * 1000);
  expect(until - Date.now()).toBeLessThan(70 * 60 * 1000);
  await expect(page.getByTestId('chat-header-muted')).toBeVisible();
  await expect(page.getByTestId('chat-muted-icon')).toHaveCount(1);

  await page.getByTestId('chat-menu-btn').click();
  await page.getByTestId('chat-menu-unmute').click();
  await expect.poll(() => puts.length).toBe(2);
  expect(puts[1]).toEqual({ muted: false });
  await expect(page.getByTestId('chat-muted-icon')).toHaveCount(0);
});

test('чат: если узел не отдаёт поле muted, кнопки «Заглушить» нет', async ({ page }) => {
  await openMockedChat(page, () => [chatRow({})]);
  await page.getByTestId('chat-menu-btn').click();
  await expect(page.getByTestId('chat-chat-menu')).toBeVisible();
  await expect(page.getByTestId('chat-menu-mute')).toHaveCount(0);
});

test('чат без названия: «Чат» меняется вместе с языком сразу, без перезагрузки данных', async ({ page }) => {
  await openMockedChat(page, () => [chatRow({ title: '' })]);
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(page.getByTestId('chat-list-item').first()).toContainText('Чат');
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: 'Вид и темы' }).first().click();
  await page.getByRole('button', { name: 'English' }).click();
  await page.getByRole('button', { name: 'Chats' }).first().click();
  await expect(page.getByTestId('chat-list-item').first()).toContainText('Chat');
});

// Помощник сети: команда брандмауэра приходит с узла и показывается только на Windows,
// текст объясняет, что правило действует для сети «Частная».
const FIREWALL_CMD =
  "New-NetFirewallRule -DisplayName 'MultiStation LAN TCP 4000' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 4000 -Profile Private,Domain; New-NetFirewallRule -DisplayName 'MultiStation Discovery UDP 43100' -Direction Inbound -Action Allow -Protocol UDP -LocalPort 43100 -Profile Private,Domain";

function lanInfo(extra: Record<string, unknown>) {
  return {
    lan_ip: '192.168.1.20',
    advertise_url: 'http://192.168.1.20:4000',
    advertised_on_lan: true,
    peer_port: 4000,
    discovery_port: 43100,
    peers: [],
    firewall_command: FIREWALL_CMD,
    ...extra,
  };
}

async function openLanHelp(page: Page) {
  // помощник «доступен»: у тестовой сборки из своей папки он недоступен, и вместо него был бы прямой запуск
  await page.route('**/api/network/firewall/elevated', (route) =>
    route.fulfill({ json: { is_windows: true, helper_available: true, network_public: null } }),
  );
  await openNetwork(page);
  await page.getByRole('tab', { name: 'Помощь по локальной сети' }).click();
  await expect(page.getByText('3. Брандмауэр ОС')).toBeVisible();
}

test('помощь по сети (420 px): на Windows видна команда и подсказка про сеть «Частная»', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: lanInfo({ is_windows: true }) }));
  await openLanHelp(page);
  await expect(page.getByTestId('lan-firewall-command')).toContainText('New-NetFirewallRule');
  await expect(page.getByText('переключите её на «Частная»')).toBeVisible();
  await expect(page.getByText('Не проверено')).toBeVisible();
  await expect(page.getByText('Пока никого не нашли')).toBeVisible();
  // страница не должна уезжать вбок
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

test('помощь по сети: если узел не на Windows, команды брандмауэра нет', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: lanInfo({ is_windows: false }) }));
  await openLanHelp(page);
  await expect(page.getByTestId('lan-firewall-command')).toHaveCount(0);
  await expect(page.getByText('переключите её на «Частная»')).toHaveCount(0);
});

// «Доступ из интернета»: отдельная команда брандмауэра для внешнего правила (не только для своей подсети).
const EXTERNAL_CMD =
  "New-NetFirewallRule -DisplayName 'MultiStation External TCP 4000' -Direction Inbound -Action Allow -Protocol TCP -LocalPort 4000 -Profile Any";
const REMOVE_EXTERNAL_CMD = "Remove-NetFirewallRule -DisplayName 'MultiStation External TCP 4000'";

test('помощь по сети (390 px): блок «Доступ из интернета» с командой и отменой, без переполнения', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await page.route('**/api/network/lan-info', (route) =>
    route.fulfill({
      json: lanInfo({
        is_windows: true,
        firewall_command_external: EXTERNAL_CMD,
        firewall_command_remove_external: REMOVE_EXTERNAL_CMD,
      }),
    }),
  );
  await openLanHelp(page);
  const block = page.getByTestId('lan-external-access');
  await expect(block).toBeVisible();
  await expect(block).toContainText('отдельная команда');
  await expect(page.getByTestId('lan-external-command')).toContainText('-Profile Any');
  const copy = page.getByTestId('lan-external-copy');
  const remove = page.getByTestId('lan-external-remove-copy');
  await expect(copy).toBeVisible();
  await expect(remove).toBeVisible();
  for (const b of [copy, remove]) {
    const box = await b.boundingBox();
    expect(box!.height).toBeGreaterThanOrEqual(44);
  }
  // команда своей подсети остаётся на месте
  await expect(page.getByTestId('lan-firewall-command')).toContainText('Private,Domain');
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

test('помощь по сети: «Доступ снаружи» выключен — спокойная подсказка вместо команды', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  await page.route('**/api/network/lan-info', (route) =>
    route.fulfill({
      json: lanInfo({
        is_windows: true,
        firewall_command_external: null,
        firewall_command_remove_external: REMOVE_EXTERNAL_CMD,
      }),
    }),
  );
  await openLanHelp(page);
  await expect(page.getByTestId('lan-external-off')).toContainText('выключен');
  await expect(page.getByTestId('lan-external-command')).toHaveCount(0);
  await expect(page.getByTestId('lan-external-copy')).toHaveCount(0);
});

test('помощь по сети: старый узел без полей и не-Windows — блока «Доступ из интернета» нет', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 900 });
  await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: lanInfo({ is_windows: true }) }));
  await openLanHelp(page);
  await expect(page.getByTestId('lan-external-access')).toHaveCount(0);
  await page.unroute('**/api/network/lan-info');
  await page.route('**/api/network/lan-info', (route) =>
    route.fulfill({
      json: lanInfo({
        is_windows: false,
        firewall_command: null,
        firewall_command_external: null,
        firewall_command_remove_external: null,
      }),
    }),
  );
  await page.reload();
  await openLanHelp(page);
  await expect(page.getByTestId('lan-external-access')).toHaveCount(0);
});

test('помощь по сети (390 px): правило брандмауэра применяется через помощника (UAC)', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  const calls: unknown[] = [];
  await page.route('**/api/network/lan-info', (route) =>
    route.fulfill({
      json: lanInfo({
        is_windows: true,
        firewall_command_external: EXTERNAL_CMD,
        firewall_command_remove_external: REMOVE_EXTERNAL_CMD,
      }),
    }),
  );
  await page.route('**/api/network/firewall/helper', async (route) => {
    calls.push(route.request().postDataJSON());
    await route.fulfill({ json: { changed: true, rules: ['MultiStation LAN TCP 4000'] } });
  });
  await openLanHelp(page);
  const lanBtn = page.getByTestId('lan-firewall-helper');
  await expect(lanBtn).toBeVisible();
  expect((await lanBtn.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await lanBtn.click();
  await expect(page.getByText('Правило брандмауэра создано через помощника администратора')).toBeVisible();
  await page.getByTestId('lan-external-helper-open').click();
  await expect(page.getByText('Доступ снаружи открыт через помощника администратора')).toBeVisible();
  expect(calls).toEqual([
    { rule: 'lan', enabled: true },
    { rule: 'external', enabled: true },
  ]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

test('помощь по сети: отмена окна UAC — спокойная фраза, а не «проверьте введённые данные»', async ({ page }) => {
  await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: lanInfo({ is_windows: true }) }));
  await page.route('**/api/network/firewall/helper', (route) =>
    route.fulfill({ status: 400, json: { error: 'Запрос прав отклонён в окне Windows, помощник не запущен.' } }),
  );
  await openLanHelp(page);
  await page.getByTestId('lan-firewall-helper').click();
  await expect(page.locator('#toast')).toContainText('Правило брандмауэра не изменено. Запрос прав отклонён');
  await expect(page.locator('#toast')).not.toContainText('введённые данные');
});

// Детский профиль: интерфейс не предлагает то, в чём узел откажет (src/child_mode.rs). Роль подменяется
// ответом /api/roles/policy, настоящий узел не меняется.
for (const width of [390, 1280]) {
  test(`детский профиль (${width} px): закрытых кнопок нет, отказ без чужой подсказки`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.route('**/api/roles/policy', (route) =>
      route.fulfill({ json: { state: 'policy_ok', policy: { role: 'child', restrictions: {} } } }),
    );
    await page.route('**/api/network/lan-info', (route) => route.fulfill({ json: lanInfo({ is_windows: true }) }));
    const noOverflow = async () =>
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth),
      ).toBeLessThanOrEqual(0);

    await openLanHelp(page);
    await expect(page.getByTestId('child-notice-network')).toBeVisible();
    await expect(page.getByTestId('install-notice-install')).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Отключить отправку' })).toHaveCount(0);
    await expect(page.getByTestId('lan-firewall-command')).toBeVisible();
    await expect(page.getByTestId('lan-firewall-helper')).toHaveCount(0);
    await noOverflow();

    await page.goto(process.env.DPP_URL!);
    await page.waitForLoadState('networkidle');
    // переход палитрой: на узком экране пункт спрятан в меню «Ещё»
    const go = async (label: string) => {
      await page.keyboard.press('Control+K');
      await page.keyboard.type(label);
      await page.keyboard.press('Enter');
    };
    await go('Резервные копии');
    await expect(page.getByTestId('child-notice-backups')).toBeVisible();
    await expect(page.getByTestId('recovery-panel').getByRole('button', { name: 'Проверить базу' })).toBeVisible();
    await expect(page.getByTestId('recovery-repair')).toHaveCount(0);
    await expect(page.getByRole('button', { name: /Перенести на другой ПК|Восстановить|снимок|пакет/i })).toHaveCount(0);
    await noOverflow();

    await page.route('**/api/security/password', (route) =>
      route.fulfill({ status: 403, json: { error: 'x', code: 'child_forbidden' } }),
    );
    await page.goto(process.env.DPP_URL!);
    await page.waitForLoadState('networkidle');
    await go('Настройки');
    await expect(page.getByTestId('child-notice-settings')).toBeVisible();
    await page.getByRole('button', { name: /Безопасность/ }).first().click();
    await openBlock(page, 'sec-password-accordion');
    await page.getByPlaceholder('Новый пароль (мин. 8 символов)').fill('correct-horse-battery');
    await page.getByRole('button', { name: 'Сохранить пароль' }).click();
    await expect(page.locator('#toast')).toContainText('В детском профиле это недоступно');
    await expect(page.locator('#toast')).not.toContainText('только у себя');
    await noOverflow();
  });
}
