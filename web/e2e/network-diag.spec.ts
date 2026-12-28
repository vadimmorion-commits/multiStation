import { test, expect, Page } from '@playwright/test';
import { SHOW_CALLS } from '../src/lib/hiddenFeatures';

// Волна 5, блок 3 (веб): «Проверка сети» в «Помощи по локальной сети» и карта связи семьи по данным узла.
// Ответы узла подменяются через page.route; настоящий узел не меняется. Тексты проверок приходят из ядра.

const SETTINGS_KEY = 'multistation_dpp_settings_v1';
const ME = { device_id: 'dev-e2e-me', name: 'Мой ПК' };

const DIAG = {
  condition: 'fail',
  network_condition: 'restricted',
  checked_at: Math.floor(Date.now() / 1000),
  checks: [
    { code: 'peer_listener', status: 'ok', reason: 'dual_stack', title: 'Приём подключений', detail: 'Порт 4000 принимает подключения по IPv4 и IPv6.', fix_hint: null },
    {
      code: 'network_profile',
      status: 'warn',
      reason: 'public',
      title: 'Профиль сети Windows',
      detail: 'Windows считает эту сеть общедоступной: подключения от устройств семьи могут не проходить.',
      fix_hint: 'Если это ваша домашняя сеть: «Параметры → Сеть и Интернет → свойства подключения» и выберите «Частная сеть».',
    },
    {
      code: 'port_local',
      status: 'fail',
      reason: 'no_answer',
      title: 'Самопроверка порта',
      detail: 'Порт 4000 не ответил даже с этого компьютера.',
      fix_hint: 'Перезапустите приложение.',
    },
    { code: 'discovery', status: 'unknown', reason: 'not_started', title: 'Поиск соседних устройств', detail: 'Поиск соседних устройств не запускался.', fix_hint: null },
  ],
};

async function useSettings(page: Page, settings: Record<string, unknown>) {
  await page.addInitScript(
    ({ key, value }) => {
      try {
        localStorage.setItem(key, JSON.stringify(value));
      } catch {
        /* storage disabled */
      }
    },
    { key: SETTINGS_KEY, value: settings },
  );
}

async function openNetwork(page: Page, name = 'Сеть и каналы') {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name }).first().click();
}

/** Карта связи — отдельная вкладка раздела «Сеть». */
async function openMap(page: Page) {
  await openNetwork(page);
  await page.getByRole('tab', { name: 'Карта и устройства' }).click();
}

async function openLanHelp(page: Page, tab = 'Помощь по локальной сети') {
  await page.getByRole('tab', { name: tab }).click();
  await expect(page.getByTestId('netdiag')).toBeVisible();
}

/** Перейти в раздел без перезагрузки страницы (состояние приложения сохраняется). */
async function goSection(page: Page, name: string) {
  await page.getByRole('button', { name }).first().click();
}

const COND_LABEL = {
  normal: 'Обычный интернет + LAN',
  restricted: 'Блокировки / DPI / замедление',
  lan_only: 'Только локальная сеть (без интернета)',
  offline: 'Полный офлайн (связи нет)',
} as const;

const condButton = (page: Page, c: keyof typeof COND_LABEL) => page.getByRole('button', { name: COND_LABEL[c], exact: true });

const overflowOf = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

// Контраст текста (WCAG) с фоном, СМЕШАННЫМ из всех полупрозрачных слоёв до первого непрозрачного предка
// (плашки статусов — rgba(...) поверх карточки). Фон, который не удалось разобрать, — ошибка теста, а не пропуск.
async function contrastOf(page: Page, selector: string): Promise<number> {
  return page.locator(selector).first().evaluate((el) => {
    type C = { r: number; g: number; b: number; a: number };
    const parse = (c: string): C | null => {
      const m = c.match(/^rgba?\(([^)]+)\)$/);
      if (!m) return null;
      const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number);
      return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 };
    };
    const lum = ({ r, g, b }: C) => {
      const f = (v: number) => {
        const s = v / 255;
        return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
      };
      return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
    };
    const over = (top: C, under: C): C => ({
      r: top.r * top.a + under.r * (1 - top.a),
      g: top.g * top.a + under.g * (1 - top.a),
      b: top.b * top.a + under.b * (1 - top.a),
      a: 1,
    });
    const layers: C[] = [];
    for (let n: Element | null = el as Element; n; n = n.parentElement) {
      const raw = getComputedStyle(n).backgroundColor;
      const c = parse(raw);
      if (!c) {
        if (raw !== 'transparent') throw new Error('Не удалось разобрать фон: ' + raw);
        continue;
      }
      if (c.a <= 0) continue;
      layers.push(c);
      if (c.a >= 0.99) break;
    }
    let bg: C = layers.length > 0 && layers[layers.length - 1].a >= 0.99 ? layers.pop()! : { r: 255, g: 255, b: 255, a: 1 };
    for (let i = layers.length - 1; i >= 0; i--) bg = over(layers[i], bg);
    const rawFg = getComputedStyle(el).color;
    const fg0 = parse(rawFg);
    if (!fg0) throw new Error('Не удалось разобрать цвет текста: ' + rawFg);
    const fg = fg0.a < 1 ? over(fg0, bg) : fg0;
    const l1 = lum(fg);
    const l2 = lum(bg);
    return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
  });
}

test('проверка сети: идёт спокойно, итог и проверки ok/warn/fail/unknown со значком и словами, проблемы выше', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.route('**/api/network/diagnose*', async (route) => {
    await new Promise((r) => setTimeout(r, 700));
    return route.fulfill({ json: DIAG });
  });
  await openNetwork(page);
  await openLanHelp(page);

  const run = page.getByTestId('netdiag-run');
  await expect(run).toHaveText(/Проверить/);
  // до запуска результатов нет, область объявлений уже есть и вежливая
  const live = page.getByTestId('netdiag-result');
  await expect(live).toHaveAttribute('role', 'status');
  await expect(live).toHaveAttribute('aria-live', 'polite');
  await expect(page.getByTestId('netdiag-check')).toHaveCount(0);

  await run.click();
  await expect(page.getByTestId('netdiag-running')).toContainText('несколько секунд');
  // нажатая кнопка не пропадает из порядка обхода: aria-disabled вместо disabled, без aria-describedby на живую область
  await expect(run).toHaveAttribute('aria-disabled', 'true');
  await expect(run).not.toHaveAttribute('disabled', /.*/);
  await expect(run).not.toHaveAttribute('aria-describedby', /.*/);
  await expect(run).toHaveAttribute('aria-busy', 'true');

  await expect(page.getByTestId('netdiag-summary')).toBeVisible();
  await expect(run).toHaveAttribute('aria-disabled', 'false');
  await expect(run).toHaveText(/Проверить ещё раз/);
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-status', 'fail');
  await expect(page.getByTestId('netdiag-summary')).toContainText('Нужно поправить настройки сети');
  await expect(page.getByTestId('netdiag-condition')).toContainText('есть замечания по сети');
  // в живой области нет времени: объявляются только итог и счётчики; время проверки — отдельной строкой снаружи
  expect(await live.innerText()).not.toMatch(/\d{1,2}:\d{2}/);
  await expect(live.getByTestId('netdiag-checked-at')).toHaveCount(0);
  await expect(page.getByTestId('netdiag-checked-at')).toContainText('Проверено в');

  const items = page.getByTestId('netdiag-check');
  await expect(items).toHaveCount(4);
  // проблемы выше: fail, warn, unknown, ok
  expect(await items.evaluateAll((els) => els.map((e) => e.getAttribute('data-status')))).toEqual(['fail', 'warn', 'unknown', 'ok']);

  // статус всегда словами (не только цветом) и значком
  await expect(items.nth(0)).toContainText('Нужно поправить');
  await expect(items.nth(1)).toContainText('Обратите внимание');
  await expect(items.nth(2)).toContainText('Не проверено');
  await expect(items.nth(3)).toContainText('В порядке');
  for (let i = 0; i < 4; i++) await expect(items.nth(i).locator('svg').first()).toBeVisible();

  // тексты ядра показаны как есть, подсказка подписана
  await expect(items.nth(1)).toContainText('Профиль сети Windows');
  await expect(items.nth(1)).toContainText('общедоступной');
  await expect(items.nth(1).getByTestId('netdiag-fix')).toContainText('Что сделать:');
  await expect(items.nth(1).getByTestId('netdiag-fix')).toContainText('Частная сеть');
  await expect(items.nth(3).getByTestId('netdiag-fix')).toHaveCount(0);

  // никаких страшилок и сырых кодов
  const text = await page.getByTestId('netdiag').innerText();
  expect(text).not.toMatch(/ошибк|Failed to fetch|\b401\b|\b500\b|timeout|таймаут/i);

  // определённое узлом состояние видно в «Обзоре» честной подписью (не «Блокировки / DPI») и с временем проверки
  await goSection(page, 'Обзор');
  const detected = page.getByTestId('cond-detected');
  await expect(detected).toHaveAttribute('data-condition', 'restricted');
  await expect(detected).toHaveText('Есть замечания по сети');
  await expect(page.getByTestId('cond-source')).toHaveAttribute('data-source', 'detected');
  await expect(page.getByTestId('cond-source')).toContainText(/По проверке сети в \d{2}:\d{2}/);
  // ручной симулятор остаётся ручным: ни одна его кнопка не выглядит «выбранной» проверкой
  for (const c of ['normal', 'restricted', 'lan_only', 'offline'] as const) {
    await expect(condButton(page, c)).toHaveAttribute('aria-pressed', 'false');
  }
});

test('проверка сети: старый узел без маршрута (404) — спокойное сообщение, без красных ошибок', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(e.message));
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ status: 404, json: { error: 'not found' } }));
  await openNetwork(page);
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-unavailable')).toContainText('недоступна на этом узле');
  await expect(page.getByTestId('netdiag-run')).toBeEnabled();
  await expect(page.getByTestId('netdiag-check')).toHaveCount(0);
  const text = await page.getByTestId('netdiag').innerText();
  expect(text).not.toMatch(/ошибк|Failed to fetch|404|\b401\b|\b500\b/i);
  expect(problems).toEqual([]);
  // уведомления об ошибке нет вовсе (элемент #toast создаётся только когда оно показано)
  await expect(page.locator('#toast')).toHaveCount(0);
});

test('проверка сети: сбой узла (500 и обрыв) — одна спокойная фраза без кодов, повтор работает', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  let calls = 0;
  await page.route('**/api/network/diagnose*', (route) => {
    calls += 1;
    if (calls === 1) return route.fulfill({ status: 500, json: { error: 'internal failure' } });
    if (calls === 2) return route.abort('failed');
    return route.fulfill({ json: DIAG });
  });
  await openNetwork(page);
  await openLanHelp(page);
  for (let i = 0; i < 2; i++) {
    await page.getByTestId('netdiag-run').click();
    await expect(page.getByTestId('netdiag-retry')).toContainText('не получилось');
    const text = await page.getByTestId('netdiag').innerText();
    expect(text).not.toMatch(/internal|Failed to fetch|\b500\b|\b401\b/i);
  }
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-summary')).toBeVisible();
  await expect(page.getByTestId('netdiag-retry')).toHaveCount(0);
});

test('проверка сети (английский): известные состояния переведены, неизвестное показано текстом узла', async ({ page }) => {
  await useSettings(page, { lang: 'en' });
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.route('**/api/network/diagnose*', (route) =>
    route.fulfill({
      json: {
        ...DIAG,
        checks: [
          ...DIAG.checks,
          { code: 'contacts', status: 'ok', reason: 'brand_new_reason', title: 'Контакты других семей', detail: 'Новая фраза от узла.', fix_hint: null },
        ],
      },
    }),
  );
  await openNetwork(page, 'Network & Channels');
  await openLanHelp(page, 'Local network help');
  await page.getByTestId('netdiag-run').click();
  const items = page.getByTestId('netdiag-check');
  await expect(items).toHaveCount(5);
  const port = items.filter({ hasText: 'Port self-check' });
  await expect(port).toContainText('Port 4000 did not answer even from this computer.');
  await expect(port).toContainText('Needs fixing');
  await expect(items.filter({ hasText: 'Windows network profile' })).toContainText('Windows treats this network as public');
  // перевода кода нет: текст ядра
  await expect(items.filter({ hasText: 'Новая фраза от узла.' })).toHaveCount(1);
});

// ---------- Карта связи ----------

const NOW_ISO = () => new Date(Date.now() - 2 * 60 * 1000).toISOString();

const STATUS = {
  identity: ME,
  network: ['net-e2e', 'Семья e2e', ME.device_id],
  devices: [
    { device_id: ME.device_id, name: ME.name, status: 'active', address: '', transport: 'lan', capabilities: [] },
    { device_id: 'abc123-laptop', name: 'Ноутбук', status: 'active', address: 'http://192.168.1.30:4000', transport: 'lan', capabilities: [], last_sync_at: NOW_ISO() },
    { device_id: 'def456-phone', name: 'Телефон', status: 'active', address: 'http://[2001:db8::5]:4000', transport: 'lan', capabilities: [], last_sync_at: NOW_ISO() },
  ],
  node: {},
};

const node = (id: string, kind: string, name: string, extra: Record<string, unknown> = {}) => ({
  id,
  kind,
  name,
  short_id: null,
  roles: [],
  online: true,
  address_kind: 'lan',
  relation: null,
  ...extra,
});
const edge = (to: string, via: string, status: string, extra: Record<string, unknown> = {}) => ({
  from: 'this',
  to,
  kind: 'family',
  via,
  status,
  last_contact_ago: 120,
  last_sync_ago: 120,
  seen_nearby: false,
  routes: [via],
  queued: 0,
  ...extra,
});

const TOPOLOGY = {
  checked_at: Math.floor(Date.now() / 1000),
  this: { advertise: 'lan', listening: true },
  nodes: [
    node('this', 'this', 'Мой ПК', { short_id: 'dev-e2', roles: ['contacts_hub'] }),
    node('family-1', 'family', 'Ноутбук', { short_id: 'abc123' }),
    node('family-2', 'family', 'Телефон', { short_id: 'def456' }),
    node('family-3', 'family', 'Дача', { online: false, address_kind: 'internet' }),
    node('family-4', 'family', 'Сервер', { roles: ['hub'], address_kind: 'relay' }),
    node('family-5', 'family', 'Старый планшет', { online: null, address_kind: 'none' }),
    node('contact-1', 'contact', 'Тётя Оля', { relation: 'friend', roles: ['relay'] }),
    node('nearby-1', 'nearby', 'Сосед снизу', { relation: 'other' }),
  ],
  edges: [
    edge('family-1', 'lan', 'ok'),
    edge('family-2', 'ipv6', 'stale', { last_contact_ago: 7300, last_sync_ago: 7300 }),
    edge('family-3', 'internet', 'failing', { last_contact_ago: 3 * 3600, last_sync_ago: null }),
    edge('family-4', 'relay', 'ok', { last_contact_ago: 30 }),
    edge('family-4', 'relay', 'ok', { kind: 'hub_link', last_contact_ago: 5, last_sync_ago: null }),
    edge('family-5', 'none', 'never', { last_contact_ago: null, last_sync_ago: null }),
    edge('contact-1', 'relay', 'ok', { kind: 'contact', last_sync_ago: null, queued: 2 }),
    edge('nearby-1', 'lan', 'ok', { kind: 'nearby', last_sync_ago: null, seen_nearby: true }),
  ],
  truncated: { family: 0, contacts: 0, nearby: 0 },
};

async function mockFamily(
  page: Page,
  topology: { status?: number; json?: unknown } | null = { json: TOPOLOGY },
  status: unknown = STATUS,
) {
  await page.route('**/api/status', (route) => route.fulfill({ json: status }));
  await page.route('**/api/network/topology', (route) =>
    topology === null
      ? route.fulfill({ status: 404, json: { error: 'not found' } })
      : route.fulfill({ status: topology.status ?? 200, json: topology.json ?? TOPOLOGY }),
  );
}

test('карта связи: настоящие узлы и рёбра, подписи «как идёт связь», свежесть и статус словами, без proxy_tunnel', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockFamily(page);
  await openMap(page);
  const map = page.getByTestId('topology-map');
  await expect(map.getByTestId('topology-self')).toContainText('Мой ПК');
  await expect(map.getByTestId('topology-self')).toContainText('Посредник для друзей и соседей');

  // по умолчанию только семья: 5 карточек
  const nodes = map.getByTestId('topology-node');
  await expect(nodes).toHaveCount(5);
  await expect(map.getByTestId('topology-summary')).toContainText('Семья, недавно на связи: 2 из 5');

  const card = (name: string) => nodes.filter({ has: page.getByTestId('topology-node-name').filter({ hasText: name }) });
  await expect(card('Ноутбук').getByTestId('topology-via')).toHaveText('в своей сети');
  await expect(card('Ноутбук').getByTestId('topology-status')).toContainText('Недавно на связи');
  await expect(card('Ноутбук').getByTestId('topology-fresh')).toContainText('2 мин назад');
  await expect(card('Телефон').getByTestId('topology-via')).toHaveText('IPv6');
  await expect(card('Телефон').getByTestId('topology-status')).toContainText('Давно не было связи');
  await expect(card('Телефон').getByTestId('topology-fresh')).toContainText('2 ч назад');
  await expect(card('Дача').getByTestId('topology-via')).toHaveText('через интернет');
  await expect(card('Дача').getByTestId('topology-status')).toContainText('Сейчас не отвечает');
  await expect(card('Дача').getByTestId('topology-fresh')).toContainText('3 ч назад');
  await expect(card('Сервер').getByTestId('topology-via').first()).toHaveText('через посредника');
  await expect(card('Сервер')).toContainText('Посредник семьи');
  await expect(card('Сервер').getByTestId('topology-edge')).toHaveCount(2);
  await expect(card('Старый планшет').getByTestId('topology-via')).toHaveText('нет связи');
  await expect(card('Старый планшет').getByTestId('topology-status')).toContainText('Связи ещё не было');

  // звонок только устройству, которое на связи
  // звонки спрятаны флагом SHOW_CALLS: тогда кнопки нет ни у кого
  await expect(page.getByRole('button', { name: 'Видеозвонок: Ноутбук' })).toHaveCount(SHOW_CALLS ? 1 : 0);
  await expect(page.getByRole('button', { name: /Видеозвонок: (Дача|Телефон)/ })).toHaveCount(0);

  // контакты и соседи — по переключателю
  await expect(map.getByText('Тётя Оля')).toHaveCount(0);
  await map.getByRole('button', { name: /Семья и контакты \(\+2\)/ }).click();
  await expect(nodes).toHaveCount(7);
  await expect(card('Тётя Оля').getByTestId('topology-via')).toHaveText('через посредника');
  await expect(card('Тётя Оля')).toContainText('друг');
  await expect(card('Тётя Оля').getByTestId('topology-fresh')).toContainText('сообщений ждёт доставки: 2');
  await expect(card('Сосед снизу')).toContainText('Рядом');

  // выдуманных каналов нет
  const html = await map.innerHTML();
  expect(html).not.toMatch(/proxy_tunnel|Proxy/);
  expect(await map.innerText()).not.toMatch(/ошибк|Failed to fetch|proxy/i);
});

test('карта связи: старый узел без маршрута (404) — спокойное сообщение и список устройств семьи', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockFamily(page, null);
  await openMap(page);
  const map = page.getByTestId('topology-map');
  await expect(map.getByTestId('topology-unavailable')).toContainText('недоступна на этом узле');
  await expect(map.getByTestId('topology-unavailable')).toContainText('Ниже список устройств семьи');
  await expect(map.getByTestId('topology-fallback')).toContainText('Ноутбук');
  await expect(map.getByTestId('topology-node')).toHaveCount(0);
  expect(await map.innerText()).not.toMatch(/ошибк|Failed to fetch|404|proxy/i);
});

test('карта связи (390 px): без горизонтальной прокрутки, все подписи видны', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await mockFamily(page);
  await openMap(page);
  const map = page.getByTestId('topology-map');
  await expect(map.getByTestId('topology-node')).toHaveCount(5);
  await map.getByRole('button', { name: /Семья и контакты/ }).click();
  await expect(map.getByTestId('topology-node')).toHaveCount(7);
  expect(await overflowOf(page)).toBeLessThanOrEqual(1);
  // карточки не шире экрана
  const wide = await map.getByTestId('topology-node').evaluateAll((els) => els.filter((e) => e.getBoundingClientRect().right > window.innerWidth + 1).length);
  expect(wide).toBe(0);
  // кнопки управления достаточно крупные
  if (SHOW_CALLS) {
    const call = page.getByRole('button', { name: 'Видеозвонок: Ноутбук' });
    expect((await call.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  }
});

test('проверка сети (390 px): без горизонтальной прокрутки, кнопка крупная', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: DIAG }));
  await openNetwork(page);
  await openLanHelp(page);
  const run = page.getByTestId('netdiag-run');
  expect((await run.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await run.click();
  await expect(page.getByTestId('netdiag-check')).toHaveCount(4);
  expect(await overflowOf(page)).toBeLessThanOrEqual(1);
});

// ---------- Итоги проверки: формулировки не обещают лишнего ----------

const okCheck = (code: string, reason: string, title: string, detail: string) => ({ code, status: 'ok', reason, title, detail, fix_hint: null });
const diagPayload = (condition: string, network_condition: string | null, checks: unknown[]) => ({
  condition,
  network_condition,
  checked_at: Math.floor(Date.now() / 1000),
  checks,
});

test('проверка сети: «normal» не обещает интернет без данных, при непроверенных пунктах не говорит «Сеть в порядке», warn — спокойно', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  let payload: unknown = null;
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: payload }));
  await openNetwork(page);
  await openLanHelp(page);
  const run = page.getByTestId('netdiag-run');
  const title = page.getByTestId('netdiag-summary-title');
  const cond = page.getByTestId('netdiag-condition');

  // всё в порядке, но один пункт не проверен, доступ снаружи выключен
  payload = diagPayload('ok', 'normal', [
    okCheck('peer_listener', 'dual_stack', 'Приём подключений', 'Порт 4000 принимает подключения по IPv4 и IPv6.'),
    okCheck('external_access', 'off', 'Доступ из интернета', '«Доступ снаружи» выключен: устройство принимает подключения только из своей сети.'),
    { code: 'discovery', status: 'unknown', reason: 'not_started', title: 'Поиск соседних устройств', detail: 'Поиск соседних устройств не запускался.', fix_hint: null },
  ]);
  await run.click();
  await expect(title).toHaveText('Всё, что удалось проверить, в порядке');
  await expect(cond).toContainText('из своей сети');
  await expect(cond).not.toContainText('из интернета');
  await expect(page.getByTestId('netdiag-external')).toHaveCount(0);

  // всё проверено, доступ из интернета настроен (порт на роутере): итог «Сеть в порядке», доступ из интернета — отдельной фразой
  payload = diagPayload('ok', 'normal', [
    okCheck('peer_listener', 'dual_stack', 'Приём подключений', 'Порт 4000 принимает подключения по IPv4 и IPv6.'),
    okCheck('external_access', 'router_port', 'Доступ из интернета', 'Роутер открыл порт для подключений из интернета. Подключение снаружи пока никто не проверял.'),
  ]);
  await run.click();
  await expect(title).toHaveText('Сеть в порядке');
  await expect(page.getByTestId('netdiag-external')).toContainText('Доступ из интернета настроен');
  await expect(page.getByTestId('netdiag-external')).toContainText('никто не проверял');

  // замечание: «есть что поправить», без тревоги
  payload = diagPayload('warn', 'restricted', [
    {
      code: 'network_profile',
      status: 'warn',
      reason: 'public',
      title: 'Профиль сети Windows',
      detail: 'Windows считает эту сеть общедоступной: подключения от устройств семьи могут не проходить.',
      fix_hint: 'Выберите «Частная сеть».',
    },
  ]);
  await run.click();
  await expect(title).toHaveText('Есть что поправить, чтобы устройства подключались надёжнее');
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-status', 'warn');
});

test('проверка сети: повторный запуск оставляет прежний результат приглушённым, страница не прыгает, повторный клик не шлёт второй запрос', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  let calls = 0;
  await page.route('**/api/network/diagnose*', async (route) => {
    calls += 1;
    if (calls === 2) await new Promise((r) => setTimeout(r, 1200));
    return route.fulfill({ json: DIAG });
  });
  await openNetwork(page);
  await openLanHelp(page);
  const run = page.getByTestId('netdiag-run');
  await run.click();
  await expect(page.getByTestId('netdiag-check')).toHaveCount(4);
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-stale', 'false');
  const before = (await page.getByTestId('netdiag').boundingBox())!.height;

  await run.click();
  await expect(page.getByTestId('netdiag-running')).toBeVisible();
  // прежний результат на месте, но приглушён и помечен занятым
  await expect(page.getByTestId('netdiag-check')).toHaveCount(4);
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-stale', 'true');
  await expect(page.getByTestId('netdiag-list')).toHaveAttribute('aria-busy', 'true');
  await expect(run).toHaveAttribute('aria-disabled', 'true');
  const during = (await page.getByTestId('netdiag').boundingBox())!.height;
  expect(Math.abs(during - before)).toBeLessThanOrEqual(6);
  // клик по занятой кнопке ничего не запускает
  await run.click({ force: true });

  await expect(page.getByTestId('netdiag-running')).toHaveCount(0);
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-stale', 'false');
  await expect(page.getByTestId('netdiag-list')).toHaveAttribute('aria-busy', 'false');
  expect(calls).toBe(2);
});

test('проверка сети: неизвестный статус не ломает экран и не показывается сырым кодом', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.route('**/api/network/diagnose*', (route) =>
    route.fulfill({
      json: diagPayload('mystery', null, [
        { code: 'peer_listener', status: 'weird_status', reason: 'dual_stack', title: 'Приём подключений', detail: 'Порт 4000 принимает подключения по IPv4 и IPv6.', fix_hint: null },
      ]),
    }),
  );
  await openNetwork(page);
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-check')).toHaveCount(1);
  await expect(page.getByTestId('netdiag-check')).toHaveAttribute('data-status', 'unknown');
  await expect(page.getByTestId('netdiag-check')).toContainText('Не проверено');
  await expect(page.getByTestId('netdiag-summary')).toHaveAttribute('data-status', 'unknown');
  const text = await page.getByTestId('netdiag').innerText();
  expect(text).not.toMatch(/weird_status|mystery/);
  // узел не назвал состояние сети: строки «Связь: …» нет
  await expect(page.getByTestId('netdiag-condition')).toHaveCount(0);
});

// ---------- Состояние сети: проверка узла и ручной симулятор ----------

test('состояние сети: определённое узлом подписано и отличается от ручного, ручной выбор после проверки побеждает, пустой ответ убирает прежнее', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockFamily(page);
  let nc: string | null = 'lan_only';
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: diagPayload('warn', nc, DIAG.checks) }));
  await page.goto(process.env.DPP_URL!);

  // 1. ручной выбор в «Обзоре»: подпись «выбрано вручную»
  await condButton(page, 'restricted').click();
  await expect(condButton(page, 'restricted')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('cond-source')).toHaveAttribute('data-source', 'manual');
  await expect(page.getByTestId('cond-source')).toContainText('Выбрано вручную');
  await expect(page.getByTestId('cond-detected')).toHaveCount(0);

  // 2. проверка сети определила «только своя сеть»: поверх ручного выбора, но с явной подписью и временем
  await goSection(page, 'Сеть и каналы');
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-condition')).toContainText('доступ из интернета не настроен');
  await goSection(page, 'Обзор');
  const detected = page.getByTestId('cond-detected');
  await expect(detected).toHaveAttribute('data-condition', 'lan_only');
  // «своя сеть» от узла — не «без интернета», а ручной «Только локальная сеть (без интернета)» остаётся ручным
  await expect(detected).toHaveText('Работает в своей сети; доступ из интернета не настроен');
  await expect(detected).not.toContainText('без интернета');
  await expect(page.getByTestId('cond-source')).toContainText(/По проверке сети в \d{2}:\d{2}/);
  await expect(condButton(page, 'lan_only')).toHaveAttribute('aria-pressed', 'false');
  await expect(condButton(page, 'restricted')).toHaveAttribute('aria-pressed', 'false');

  // 3. ручной выбор ПОСЛЕ проверки побеждает
  await condButton(page, 'offline').click();
  await expect(detected).toHaveCount(0);
  await expect(condButton(page, 'offline')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByTestId('cond-source')).toHaveAttribute('data-source', 'manual');

  // 4. новая проверка снова выше ручного выбора; «нет сети» от узла подписано честно
  nc = 'offline';
  await goSection(page, 'Сеть и каналы');
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-condition')).toContainText('нет подключения к сети');
  await goSection(page, 'Обзор');
  await expect(detected).toHaveText('Нет сети');

  // 5. проверка без названного состояния убирает прежнее определённое: остаётся ручной выбор
  nc = null;
  await goSection(page, 'Сеть и каналы');
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-summary')).toBeVisible();
  await expect(page.getByTestId('netdiag-condition')).toHaveCount(0);
  await goSection(page, 'Обзор');
  await expect(detected).toHaveCount(0);
  await expect(page.getByTestId('cond-source')).toHaveAttribute('data-source', 'manual');
  await expect(condButton(page, 'offline')).toHaveAttribute('aria-pressed', 'true');
});

test('состояние сети: определённое узлом устаревает через 5 минут, звонки не блокируются устаревшим «нет сети»', async ({ page }) => {
  test.skip(!SHOW_CALLS, 'звонки спрятаны');
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.clock.install();
  await mockFamily(page);
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: diagPayload('fail', 'offline', DIAG.checks) }));
  await page.goto(process.env.DPP_URL!);
  await goSection(page, 'Сеть и каналы');
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-condition')).toContainText('нет подключения к сети');
  await goSection(page, 'Обзор');
  await expect(page.getByTestId('cond-detected')).toHaveText('Нет сети');

  // свежее «нет сети» блокирует звонок спокойным сообщением
  const call = page.getByTitle('Аудиозвонок').first();
  await call.click();
  await expect(page.locator('#toast')).toContainText('Нет сети для звонка');
  await expect(page.getByRole('dialog', { name: 'Активный звонок WebRTC' })).toHaveCount(0);

  // через 6 минут проверка устарела: возвращается ручной выбор (по умолчанию «Обычный интернет + LAN»)
  await page.clock.fastForward('06:00');
  await expect(page.getByTestId('cond-detected')).toHaveCount(0);
  await expect(page.getByTestId('cond-source')).toHaveAttribute('data-source', 'manual');
  await expect(condButton(page, 'normal')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('#toast')).toHaveCount(0);

  await call.click();
  await expect(page.getByRole('dialog', { name: 'Активный звонок WebRTC' })).toBeVisible();
  await expect(page.locator('#toast')).toHaveCount(0);
});

test('экран звонка: для состояния от узла нет ложных «Yggdrasil» и «LAN Direct»', async ({ page }) => {
  test.skip(!SHOW_CALLS, 'звонки спрятаны');
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockFamily(page);
  await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: diagPayload('warn', 'restricted', DIAG.checks) }));
  await page.goto(process.env.DPP_URL!);
  await goSection(page, 'Сеть и каналы');
  await openLanHelp(page);
  await page.getByTestId('netdiag-run').click();
  await expect(page.getByTestId('netdiag-summary')).toBeVisible();
  await goSection(page, 'Обзор');
  await page.getByTitle('Аудиозвонок').first().click();
  const dialog = page.getByRole('dialog', { name: 'Активный звонок WebRTC' });
  // подпись канала появляется, когда звонок соединился
  await expect(dialog).toContainText('Автовыбор канала', { timeout: 15_000 });
  expect(await dialog.innerText()).not.toMatch(/Yggdrasil|LAN Direct|LAN WebRTC/);
});

// ---------- Английский: числа берутся из шаблона ----------

test('проверка сети (английский): порт берётся из шаблона, а не любое число из текста; частые причины переведены', async ({ page }) => {
  await useSettings(page, { lang: 'en' });
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.route('**/api/network/diagnose*', (route) =>
    route.fulfill({
      json: diagPayload('warn', 'restricted', [
        // в тексте есть «IPv4», «IPv6» и порт: раньше такой текст оставался русским
        {
          code: 'peer_listener',
          status: 'ok',
          reason: 'ipv4_only',
          title: 'Приём подключений',
          detail: 'Порт 4000 принимает подключения по IPv4: IPv6 на этом устройстве недоступен. В своей сети устройства подключаются как обычно.',
          fix_hint: null,
        },
        {
          code: 'firewall_rule',
          status: 'warn',
          reason: 'block_all',
          title: 'Брандмауэр Windows',
          detail: 'Брандмауэр Windows для этой сети не пропускает входящие подключения, даже разрешённые.',
          fix_hint: 'Так настроено политикой организации — обратитесь к администратору.',
        },
        {
          code: 'family_devices',
          status: 'ok',
          reason: 'some_reachable',
          title: 'Устройства семьи',
          detail: 'Сейчас отвечают 2 из 3; остальные, возможно, выключены или в другой сети.',
          fix_hint: null,
        },
        {
          code: 'contacts',
          status: 'ok',
          reason: 'queued',
          title: 'Контакты других семей',
          detail: 'Контактов: 3; последний обмен — 5 мин назад. Ждут доставки сообщений: 2 — они уйдут, когда контакт будет на связи.',
          fix_hint: null,
        },
        {
          code: 'external_access',
          status: 'warn',
          reason: 'no_upnp',
          title: 'Доступ из интернета',
          detail: 'Роутер не открыл порт автоматически: UPnP выключен или не поддерживается.',
          fix_hint: 'Включите UPnP в настройках роутера или откройте на нём порт 4000 вручную. Другой путь — посредник семьи.',
        },
        // формулировка узла изменилась и не сходится с шаблоном: показывается текст узла
        { code: 'discovery', status: 'ok', reason: 'port_busy', title: 'Поиск соседних устройств', detail: 'Совсем другая фраза про порт UDP 4001.', fix_hint: null },
      ]),
    }),
  );
  await openNetwork(page, 'Network & Channels');
  await openLanHelp(page, 'Local network help');
  await page.getByTestId('netdiag-run').click();
  const row = (code: string) => page.locator(`[data-testid="netdiag-check"][data-code="${code}"]`);
  await expect(row('peer_listener').getByTestId('netdiag-check-detail')).toHaveText(
    'Port 4000 accepts connections over IPv4: IPv6 is not available on this device. Devices on your network connect as usual.',
  );
  await expect(row('firewall_rule').getByTestId('netdiag-check-detail')).toHaveText(
    'Windows Firewall for this network does not let inbound connections through, even allowed ones.',
  );
  await expect(row('firewall_rule').getByTestId('netdiag-fix')).toContainText('contact the administrator');
  await expect(row('family_devices').getByTestId('netdiag-check-detail')).toHaveText(
    '2 of 3 are answering now; the others may be off or on another network.',
  );
  await expect(row('contacts').getByTestId('netdiag-check-detail')).toHaveText(
    'Contacts: 3; last exchange: 5 min ago. Messages waiting for delivery: 2; they will go out when the contact is online.',
  );
  await expect(row('external_access').getByTestId('netdiag-fix')).toContainText('open port 4000 on it manually');
  await expect(row('discovery').getByTestId('netdiag-check-detail')).toHaveText('Совсем другая фраза про порт UDP 4001.');
});

// ---------- Карта связи: статус по связям, опрос, сбои ----------

const topoOf = (nodes: unknown[], edges: unknown[]) => ({
  checked_at: Math.floor(Date.now() / 1000),
  this: { advertise: 'lan', listening: true },
  nodes: [node('this', 'this', 'Мой ПК'), ...nodes],
  edges,
  truncated: { family: 0, contacts: 0, nearby: 0 },
});

const cardOf = (page: Page, name: string) =>
  page.getByTestId('topology-node').filter({ has: page.getByTestId('topology-node-name').filter({ hasText: name }) });

test('карта связи: статус карточки — худший по связям семьи, посредник и «рядом» — отдельной пометкой; звонок только при связи по семье; счётчик по тому же правилу', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const topo = topoOf(
    [
      node('family-1', 'family', 'Ноутбук', { short_id: 'abc123' }),
      node('family-2', 'family', 'Телефон', { short_id: 'def456' }),
      node('family-3', 'family', 'Без связей', { online: true }),
      node('family-4', 'family', 'Странный', { roles: ['hub', 'mystery_role'], online: null }),
    ],
    [
      // связь по семье не отвечает, а через посредника всё хорошо: карточка — «не отвечает», без звонка
      edge('family-1', 'lan', 'failing', { last_contact_ago: 600 }),
      edge('family-1', 'relay', 'ok', { kind: 'hub_link', last_sync_ago: null, last_contact_ago: 5 }),
      // связь по семье в порядке, посредник не отвечает: карточка — «на связи», звонок есть
      edge('family-2', 'lan', 'ok'),
      edge('family-2', 'relay', 'failing', { kind: 'hub_link', last_sync_ago: null }),
      // неизвестные значения от узла не ломают карточку и не видны сырым кодом
      edge('family-4', 'mystery_via', 'weird_status', { kind: 'mystery_kind' }),
    ],
  );
  await mockFamily(page, { json: topo });
  await openMap(page);
  const map = page.getByTestId('topology-map');
  await expect(map.getByTestId('topology-node')).toHaveCount(4);

  const laptop = cardOf(page, 'Ноутбук');
  await expect(laptop).toHaveAttribute('data-status', 'failing');
  await expect(laptop.getByTestId('topology-status')).toContainText('Сейчас не отвечает');
  await expect(laptop).toContainText('Также через посредника');
  await expect(laptop.locator('[data-testid="topology-edge"][data-kind="hub_link"]')).toHaveAttribute('data-primary', 'false');
  await expect(page.getByRole('button', { name: 'Видеозвонок: Ноутбук', exact: true })).toHaveCount(0);

  const phone = cardOf(page, 'Телефон');
  await expect(phone).toHaveAttribute('data-status', 'ok');
  await expect(phone.getByTestId('topology-status')).toContainText('Недавно на связи');
  await expect(page.getByRole('button', { name: 'Видеозвонок: Телефон', exact: true })).toHaveCount(SHOW_CALLS ? 1 : 0);

  // узел без связей: по признаку online («На связи») и в счётчике
  await expect(cardOf(page, 'Без связей').getByTestId('topology-status')).toContainText('На связи');
  await expect(map.getByTestId('topology-summary')).toHaveText('Семья, недавно на связи: 2 из 4');

  // неизвестная роль скрыта, известная показана; неизвестный статус/вид связи — спокойное «не определено» (не «связи ещё не было»)
  const strange = cardOf(page, 'Странный');
  await expect(strange).toContainText('Посредник семьи');
  await expect(strange.getByTestId('topology-status')).toContainText('Не определено');
  expect(await map.innerText()).not.toMatch(/mystery|weird_status/);
});

test('карта связи: время обновления не в живой области', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await mockFamily(page);
  await openMap(page);
  const map = page.getByTestId('topology-map');
  const summary = map.getByTestId('topology-summary');
  await expect(summary).toHaveAttribute('role', 'status');
  await expect(summary).toContainText('Семья, недавно на связи');
  expect(await summary.innerText()).not.toMatch(/\d{1,2}:\d{2}/);
  await expect(map.locator('[role="status"] [data-testid="topology-updated"]')).toHaveCount(0);
  await expect(map.getByTestId('topology-updated')).toContainText('обновлено');
});

test('карта связи: в семье только это устройство — карты нет вовсе, запрос не уходит, пустого списка и фразы про список ниже нет', async ({ page }) => {
  // Карта показывается, когда в семье есть хотя бы два действующих устройства (NetworkSection): одинокому узлу нечего связывать.
  await page.setViewportSize({ width: 1280, height: 900 });
  let calls = 0;
  await page.route('**/api/status', (route) => route.fulfill({ json: { ...STATUS, devices: STATUS.devices.slice(0, 1) } }));
  await page.route('**/api/network/topology', (route) => {
    calls += 1;
    return route.fulfill({ status: 404, json: { error: 'not found' } });
  });
  await openMap(page);
  await expect(page.getByTestId('map-no-devices')).toBeVisible();
  await expect(page.getByTestId('topology-map')).toHaveCount(0);
  await expect(page.getByTestId('topology-unavailable')).toHaveCount(0);
  await expect(page.getByTestId('topology-fallback')).toHaveCount(0);
  await page.waitForTimeout(300);
  expect(calls).toBe(0);
});

test('карта связи: устаревший ответ не затирает более свежий', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const one = (name: string) => topoOf([node('family-1', 'family', name, { short_id: 'abc123' })], [edge('family-1', 'lan', 'ok')]);
  let calls = 0;
  let slowDelivered!: () => void;
  const slowDone = new Promise<void>((r) => (slowDelivered = r));
  await page.route('**/api/status', (route) => route.fulfill({ json: STATUS }));
  await page.route('**/api/network/topology', async (route) => {
    calls += 1;
    if (calls === 1) {
      // первый (автоматический) запрос отвечает поздно
      await new Promise((r) => setTimeout(r, 1500));
      await route.fulfill({ json: one('Старая карта') });
      slowDelivered();
      return;
    }
    return route.fulfill({ json: one('Свежая карта') });
  });
  await openMap(page);
  await page.getByRole('button', { name: 'Обновить карту связи', exact: true }).click();
  await expect(cardOf(page, 'Свежая карта')).toBeVisible();
  await slowDone;
  await page.waitForTimeout(400);
  await expect(cardOf(page, 'Старая карта')).toHaveCount(0);
  await expect(cardOf(page, 'Свежая карта')).toBeVisible();
});

test('карта связи: сбой обновления — прежние данные и спокойная пометка, без страшных слов; следующий успех пометку убирает', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  let mode: 'ok' | 'fail' = 'ok';
  await page.route('**/api/status', (route) => route.fulfill({ json: STATUS }));
  await page.route('**/api/network/topology', (route) =>
    mode === 'ok' ? route.fulfill({ json: TOPOLOGY }) : route.fulfill({ status: 500, json: { error: 'internal failure' } }),
  );
  await openMap(page);
  const map = page.getByTestId('topology-map');
  await expect(map.getByTestId('topology-node')).toHaveCount(5);
  await expect(map.getByTestId('topology-stale')).toHaveCount(0);

  mode = 'fail';
  await map.getByRole('button', { name: 'Обновить карту связи', exact: true }).click();
  await expect(map.getByTestId('topology-stale')).toContainText('показаны прежние данные');
  await expect(map.getByTestId('topology-node')).toHaveCount(5);
  expect(await map.innerText()).not.toMatch(/ошибк|Failed|\b500\b|internal/i);

  mode = 'ok';
  await map.getByRole('button', { name: 'Обновить карту связи', exact: true }).click();
  await expect(map.getByTestId('topology-stale')).toHaveCount(0);
});

test('карта связи: после «недоступно на этом узле» не опрашиваем чаще раза в 5 минут', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.clock.install();
  let calls = 0;
  await page.route('**/api/status', (route) => route.fulfill({ json: STATUS }));
  await page.route('**/api/network/topology', (route) => {
    calls += 1;
    return route.fulfill({ status: 404, json: { error: 'not found' } });
  });
  await openMap(page);
  await expect(page.getByTestId('topology-unavailable')).toBeVisible();
  expect(calls).toBe(1);

  // за 2 минуты таймер опроса срабатывает, но запрос не уходит
  await page.clock.fastForward('02:00');
  await page.waitForTimeout(300);
  expect(calls).toBe(1);

  // за 6 минут уже можно спросить снова
  await page.clock.fastForward('06:00');
  await expect.poll(() => calls).toBe(2);
});

test('карта связи: при возврате на вкладку обновляется, но не чаще чем раз в несколько секунд', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.clock.install();
  let calls = 0;
  await page.route('**/api/status', (route) => route.fulfill({ json: STATUS }));
  await page.route('**/api/network/topology', (route) => {
    calls += 1;
    return route.fulfill({ json: TOPOLOGY });
  });
  await openMap(page);
  await expect(page.getByTestId('topology-node').first()).toBeVisible();
  expect(calls).toBe(1);

  const back = () => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await back();
  await page.waitForTimeout(300);
  expect(calls).toBe(1); // только что спрашивали

  await page.clock.fastForward('00:10');
  await back();
  await expect.poll(() => calls).toBe(2);
});

for (const theme of ['dark-obsidian', 'light-meadow'] as const) {
  test(`темы: проверка сети и карта читаются (${theme})`, async ({ page }) => {
    await useSettings(page, { theme });
    await page.setViewportSize({ width: 1280, height: 900 });
    await mockFamily(page);
    await page.route('**/api/network/diagnose*', (route) => route.fulfill({ json: DIAG }));
    await openMap(page);

    // карта
    const map = page.getByTestId('topology-map');
    await expect(map.getByTestId('topology-node')).toHaveCount(5);
    expect(await contrastOf(page, '[data-testid="topology-node-name"]')).toBeGreaterThanOrEqual(4.5);
    expect(await contrastOf(page, '[data-testid="topology-fresh"]')).toBeGreaterThanOrEqual(4.5);
    expect(await contrastOf(page, '[data-testid="topology-via"]')).toBeGreaterThanOrEqual(4.5);
    for (const s of ['ok', 'stale', 'failing', 'never']) {
      expect(await contrastOf(page, `[data-testid="topology-node"][data-status="${s}"] [data-testid="topology-status"]`)).toBeGreaterThanOrEqual(4.5);
    }

    // проверка сети
    await openLanHelp(page);
    await page.getByTestId('netdiag-run').click();
    await expect(page.getByTestId('netdiag-check')).toHaveCount(4);
    for (const s of ['ok', 'warn', 'fail', 'unknown']) {
      const li = `[data-testid="netdiag-check"][data-status="${s}"]`;
      expect(await contrastOf(page, `${li} [data-testid="netdiag-check-detail"]`)).toBeGreaterThanOrEqual(4.5);
      expect(await contrastOf(page, `${li} [data-testid="netdiag-check-status"]`)).toBeGreaterThanOrEqual(4.5);
    }
    expect(await contrastOf(page, '[data-testid="netdiag-summary-title"]')).toBeGreaterThanOrEqual(4.5);
    expect(await contrastOf(page, '[data-testid="netdiag-condition"]')).toBeGreaterThanOrEqual(4.5);
  });
}

test('карта связи: «само обращалось» только когда свежее исходящей связи; неизвестные вид узла и статус не выдаются за другое', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  const topo = {
    ...TOPOLOGY,
    nodes: [
      node('this', 'this', 'Мой ПК', { short_id: 'dev-e2' }),
      node('family-1', 'family', 'Ноутбук', { short_id: 'abc123' }),
      node('family-2', 'family', 'Телефон', { short_id: 'def456' }),
      node('family-3', 'family', 'Дача'),
      node('family-4', 'family', 'Гараж'),
      node('thing-1', 'robot_vacuum', 'Пылесос'),
    ],
    edges: [
      // свежее входящее, исходящее старше: строка есть
      edge('family-1', 'lan', 'ok', { last_sync_ago: 3600, last_inbound_ago: 300 }),
      // исходящее свежее входящего: строки нет
      edge('family-2', 'lan', 'ok', { last_sync_ago: 60, last_inbound_ago: 900 }),
      // исходящей нет, входящее есть: строка есть; статус незнакомый
      edge('family-3', 'lan', 'strange_status', { last_sync_ago: null, last_inbound_ago: 120 }),
      // поля нет вовсе (старый узел): строки нет
      edge('family-4', 'lan', 'ok', { last_sync_ago: 60 }),
    ],
  };
  await mockFamily(page, { json: topo });
  await openMap(page);
  const map = page.getByTestId('topology-map');
  const nodes = map.getByTestId('topology-node');
  const card = (name: string) => nodes.filter({ has: page.getByTestId('topology-node-name').filter({ hasText: name }) });

  await expect(card('Ноутбук').getByTestId('topology-inbound')).toContainText('Устройство само обращалось 5 мин назад');
  await expect(card('Телефон').getByTestId('topology-inbound')).toHaveCount(0);
  await expect(card('Дача').getByTestId('topology-inbound')).toContainText('Устройство само обращалось 2 мин назад');
  await expect(card('Гараж').getByTestId('topology-inbound')).toHaveCount(0);
  await expect(card('Дача').getByTestId('topology-status')).toContainText('Не определено');

  // неизвестный вид узла: нейтральное «Устройство», а не «Рядом»
  await map.getByRole('button', { name: /Семья и контакты \(\+1\)/ }).click();
  const robot = card('Пылесос');
  await expect(robot).toHaveAttribute('data-kind', 'other');
  await expect(robot).toContainText('Устройство');
  await expect(robot).not.toContainText('Рядом');
});
