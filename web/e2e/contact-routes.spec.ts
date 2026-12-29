import { test, expect, Page } from '@playwright/test';
import { ChildProcess, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Контакты через Tor на двух своих узлах. Настоящего Tor и сети нет: подставной SOCKS5 на loopback ведёт «onion»
// на порт onion второго узла. Узлы общего прогона не трогаются.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');

interface Node {
  url: string;
  token: string;
  dir: string;
  process: ChildProcess;
}

const freePort = () =>
  new Promise<number>((resolve) => {
    const s = net.createServer();
    s.listen(0, '127.0.0.1', () => {
      const { port } = s.address() as net.AddressInfo;
      s.close(() => resolve(port));
    });
  });

async function startNode(name: string): Promise<Node> {
  const dir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-tor-'));
  mkdirSync(path.join(dir, 'scan'));
  const peer = await freePort();
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dir, '--port', String(await freePort()), '--peer-port', String(peer), '--name', name, '--advertise-url', `http://127.0.0.1:${peer}`],
    {
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
      // наружу из этих узлов не уходит ничего: всё, кроме loopback, упирается в закрытый порт
      env: { ...process.env, DPP_SCAN_ROOTS: path.join(dir, 'scan'), HTTP_PROXY: 'http://127.0.0.1:9', HTTPS_PROXY: 'http://127.0.0.1:9', NO_PROXY: '127.0.0.1,localhost' },
    },
  );
  const url = await new Promise<string>((resolve, reject) => {
    let buf = '';
    const timer = setTimeout(() => reject(new Error('узел не запустился: ' + buf)), 20_000);
    child.stdout!.on('data', (d) => {
      buf += d.toString();
      const m = buf.match(/http:\/\/127\.0\.0\.1:\d+\/\?t=[A-Za-z0-9_-]+/);
      if (m) {
        clearTimeout(timer);
        resolve(m[0]);
      }
    });
    child.on('exit', (c) => reject(new Error('узел завершился: ' + c + ' ' + buf)));
  });
  return { url, token: new URL(url).searchParams.get('t')!, dir, process: child };
}

async function api(node: Node, route: string, method = 'GET', body?: unknown): Promise<any> {
  const res = await fetch(new URL(route, node.url), {
    method,
    headers: { 'x-dpp-token': node.token, 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${route}: ${res.status} ${JSON.stringify(json)}`);
  return json;
}

/** SOCKS5: только то, что шлёт узел (без пароля, имя строкой). `down` — отвечает «узел недоступен». */
function fakeSocks(routes: Map<string, number>) {
  const state = { down: false, asked: [] as string[], port: 0, close: () => {} };
  const sockets = new Set<net.Socket>();
  const server = net.createServer((client) => {
    sockets.add(client);
    client.on('error', () => client.destroy());
    let stage = 0;
    let buf = Buffer.alloc(0);
    const onData = (chunk: Buffer) => {
      buf = Buffer.concat([buf, chunk]);
      if (stage === 0 && buf.length >= 3) {
        buf = buf.subarray(3);
        stage = 1;
        client.write(Buffer.from([5, 0]));
      }
      if (stage === 1 && buf.length >= 5 && buf.length >= 7 + buf[4]) {
        const host = buf.subarray(5, 5 + buf[4]).toString();
        state.asked.push(`${buf[3]} ${host}`);
        const rest = buf.subarray(7 + buf[4]);
        const target = routes.get(host);
        stage = 2;
        client.off('data', onData);
        if (state.down || !target) {
          client.end(Buffer.from([5, 4, 0, 1, 0, 0, 0, 0, 0, 0]));
          return;
        }
        const upstream = net.connect(target, '127.0.0.1', () => {
          client.write(Buffer.from([5, 0, 0, 1, 0, 0, 0, 0, 0, 0]));
          if (rest.length) upstream.write(rest);
          client.pipe(upstream).pipe(client);
        });
        sockets.add(upstream);
        upstream.on('error', () => client.destroy());
      }
    };
    client.on('data', onData);
  });
  return new Promise<typeof state>((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      state.port = (server.address() as net.AddressInfo).port;
      state.close = () => {
        sockets.forEach((s) => s.destroy());
        server.close();
      };
      resolve(state);
    });
  });
}

const onion = (letter: string) => `${letter.repeat(56)}.onion`;

function hiddenService(node: Node, letter: string): string {
  const dir = path.join(node.dir, 'hs');
  mkdirSync(dir, { recursive: true });
  writeFileSync(path.join(dir, 'hostname'), onion(letter) + '\n');
  return dir;
}

async function open(page: Page, node: Node, lang: 'ru' | 'en' = 'ru') {
  await page.addInitScript((l) => {
    localStorage.setItem('multistation_scale_chosen_v1', '1');
    if (l === 'en') localStorage.setItem('multistation_dpp_settings_v1', JSON.stringify({ lang: 'en' }));
  }, lang);
  await page.goto(node.url);
}

const noSideScroll = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

test('контакт только через Tor: настройка, запрос по коду, переписка, понятный отказ; узкий экран', async ({ page }, info) => {
  test.setTimeout(150_000);
  const routes = new Map<string, number>();
  const socks = await fakeSocks(routes);
  const nodes: Node[] = [];
  try {
    const a = await startNode('Дом');
    nodes.push(a);
    const b = await startNode('Соседи');
    nodes.push(b);
    await api(a, '/api/network/create', 'POST', { name: 'Наша семья' });
    await api(b, '/api/network/create', 'POST', { name: 'Семья соседей' });
    const [portA, portB] = [await freePort(), await freePort()];
    routes.set(onion('a'), portA);
    routes.set(onion('b'), portB);
    await api(b, '/api/tor', 'POST', { enabled: true, socks: `127.0.0.1:${socks.port}`, hs_dir: hiddenService(b, 'b'), onion_port: portB, share_onion: true });
    const { code } = await api(b, '/api/contacts/code');

    // Выключено по умолчанию: в форме запроса про Tor ничего нет.
    await open(page, a);
    await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
    const contacts = page.getByTestId('contacts-panel');
    await expect(contacts).toBeVisible();
    await expect(contacts.getByText('только через Tor')).toHaveCount(0);

    await page.getByRole('tab', { name: 'Каналы связи' }).click();
    const card = page.getByTestId('tor-card');
    const toggle = card.getByRole('switch', { name: 'Использовать Tor для контактов' });
    await expect(toggle).toHaveAttribute('aria-checked', 'false');
    await expect(card.getByTestId('networks-note')).toContainText('Анонимность не обещаем');
    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-checked', 'true');

    await card.getByLabel('tor-socks').fill(`127.0.0.1:${await freePort()}`);
    await card.getByRole('button', { name: 'Проверить Tor' }).click();
    await expect(card.getByTestId('tor-check-result')).toContainText('Tor не запущен', { timeout: 15_000 });
    await card.getByLabel('tor-socks').fill(`127.0.0.1:${socks.port}`);
    await card.getByRole('button', { name: 'Проверить Tor' }).click();
    await expect(card.getByTestId('tor-check-result')).toContainText('Tor отвечает');

    await card.getByLabel('tor-hs-dir').fill(hiddenService(a, 'a'));
    await card.getByLabel('tor-port').fill(String(portA));
    await card.getByRole('button', { name: 'Сохранить' }).click();
    await expect(card.getByTestId('tor-torrc')).toContainText(`HiddenServicePort 80 127.0.0.1:${portA}`);
    await expect(card.getByTestId('tor-onion')).toContainText(onion('a'));
    await expect(page.getByTestId('ygg-card')).toBeVisible();

    // Запрос по коду только через Tor.
    await page.getByRole('tab', { name: 'Семья и устройства' }).click();
    await contacts.getByLabel('contact-code').fill(code);
    await contacts.getByLabel('contact-intro').fill('Мы из соседнего дома');
    await contacts.getByLabel('Отправить и дальше общаться только через Tor').check();
    await expect(contacts.getByTestId('tor-old-devices')).toContainText('соединяются напрямую');
    await contacts.getByRole('button', { name: 'Отправить запрос' }).click();
    await expect(contacts.getByTestId('contact-route-label')).toHaveText('Только через Tor', { timeout: 20_000 });
    const guest = (await api(b, '/api/contacts')).contacts[0];
    expect(guest.route.mode).toBe('tor');
    await api(b, `/api/contacts/${guest.contact_id}/accept`, 'POST', {});

    await contacts.getByRole('button', { name: 'Обновить статус' }).click();
    await contacts.getByRole('button', { name: 'Сообщения' }).click();
    await contacts.getByLabel('contact-message').fill('привет через Tor');
    await contacts.getByRole('button', { name: 'Отправить', exact: true }).click();
    await expect
      .poll(async () => (await api(b, `/api/contacts/${guest.contact_id}/messages`)).messages.map((m: any) => m.body))
      .toEqual(['привет через Tor']);

    socks.down = true;
    await contacts.getByLabel('contact-message').fill('пока вас нет');
    await contacts.getByRole('button', { name: 'Отправить', exact: true }).click();
    await expect(page.locator('#toast')).toContainText('Контакт не отвечает через Tor', { timeout: 20_000 });
    await expect(page.locator('#toast')).toContainText('в очереди');

    // Узкий экран: выбор пути и настройки помещаются.
    await contacts.getByRole('button', { name: 'Путь' }).click();
    const panel = contacts.getByTestId('contact-route');
    await expect(panel.getByLabel('contact-route-mode')).toHaveValue('tor');
    await expect(panel.getByTestId('tor-old-devices')).toBeVisible();
    await page.setViewportSize({ width: 420, height: 900 });
    await panel.scrollIntoViewIfNeeded();
    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
    await page.screenshot({ path: info.outputPath('route-420.png') });
    await page.getByRole('tab', { name: 'Каналы связи' }).click();
    await card.scrollIntoViewIfNeeded();
    await expect(card.getByTestId('tor-torrc')).toBeVisible();
    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
    await page.screenshot({ path: info.outputPath('tor-420.png') });

    expect(socks.asked.length).toBeGreaterThan(0);
    for (const asked of socks.asked) expect(asked).toMatch(/^3 [a-z2-7]{56}\.onion$/);
  } finally {
    socks.close();
    for (const node of nodes) node.process.kill();
    await new Promise((r) => setTimeout(r, 500));
    for (const node of nodes) rmSync(node.dir, { recursive: true, force: true, maxRetries: 5 });
  }
});

test('Yggdrasil и английский интерфейс: без демона кнопка недоступна, найденный адрес включается', async ({ page }) => {
  let enabled = false;
  let detected: string | null = null;
  await page.route('**/api/ygg', (route) => {
    if (route.request().method() === 'POST') enabled = route.request().postDataJSON().enabled;
    return route.fulfill({ json: { enabled, detected, dual_stack: true, url: null } });
  });
  await open(page, { url: process.env.DPP_URL! } as Node, 'en');
  await page.getByRole('button', { name: /Network/ }).first().click();
  await page.getByRole('tab', { name: 'Channels' }).click();
  const card = page.getByTestId('ygg-card');
  await expect(card.getByTestId('ygg-missing')).toContainText('not detected');
  await expect(card.getByRole('button', { name: 'Use it' })).toBeDisabled();
  await expect(page.getByTestId('tor-card').getByTestId('networks-note')).toContainText('No anonymity is promised');
  await expect(page.getByTestId('tor-card').getByRole('switch')).toHaveAttribute('aria-checked', 'false');

  detected = '201:abcd::1';
  await card.getByRole('button', { name: 'Check again' }).click();
  await expect(card.getByTestId('ygg-address')).toContainText('201:abcd::1');
  await card.getByRole('button', { name: 'Use it' }).click();
  await expect.poll(() => enabled).toBe(true);
  await card.getByRole('button', { name: 'Stop using it' }).click();
  await expect.poll(() => enabled).toBe(false);
  await page.setViewportSize({ width: 420, height: 900 });
  expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
});
