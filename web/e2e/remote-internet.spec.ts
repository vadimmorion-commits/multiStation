import { test, expect, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openBlock } from './settings-blocks';

// Управление экраном через интернет: два настоящих узла, экран и ввод подменены (DPP_REMOTE_FAKE), соединение iroh —
// по 127.0.0.1 без серверов-посредников (DPP_REMOTE_INTERNET_TEST=свой порт,порт собеседника). Внешняя сеть не нужна.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
const PASSWORD = 'correct horse 7';

async function start(name: string, port: number, advertise: string, internet: string) {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-rnet-'));
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dataDir, '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', advertise],
    {
      stdio: ['ignore', 'pipe', 'ignore'],
      windowsHide: true,
      env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: dataDir, DPP_REMOTE_FAKE: '1', DPP_REMOTE_INTERNET_TEST: internet },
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
  });
  const u = new URL(url);
  const call = async (p: string, body?: unknown): Promise<any> => {
    const r = await fetch(u.origin + p, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${u.searchParams.get('t')}` },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    expect(r.ok, `${p}: ${r.status}`).toBeTruthy();
    return r.json();
  };
  return { url, call, child, dataDir };
}

type Node = Awaited<ReturnType<typeof start>>;

function stop(n?: { child: ChildProcess; dataDir: string }) {
  if (!n) return;
  n.child.kill();
  setTimeout(() => rmSync(n.dataDir, { recursive: true, force: true }), 500);
}

async function open(page: Page, node: Node) {
  await page.addInitScript(() => localStorage.setItem('multistation_scale_chosen_v1', '1'));
  await page.goto(node.url);
}

async function openPanel(page: Page) {
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-remote-accordion');
  return page.getByTestId('remote-panel');
}

test('управление экраном через интернет: выключено по умолчанию, настройка, сеанс, выключение', async ({ browser }) => {
  test.setTimeout(180_000);
  let mine: Node | undefined;
  let parents: Node | undefined;
  const contexts: { close: () => Promise<void> }[] = [];
  try {
    mine = await start('Ноутбук', 3973, 'http://127.0.0.1:4073', '3975,3976');
    // Адрес из диапазона для примеров: в домашней сети этого компьютера нет.
    parents = await start('ПК родителей', 3974, 'http://203.0.113.9:4074', '3976,3975');
    await mine.call('/api/network/create', { name: 'Пара' });
    const code = (await mine.call('/api/network/invite', {})).invite_code;
    const first = await parents.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const id = (await parents.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await parents.call('/api/network/join', { invite_code: code });
    }

    // Управляемый, окно 420 пикселей.
    const hostContext = await browser.newContext({ viewport: { width: 420, height: 800 } });
    contexts.push(hostContext);
    const host = await hostContext.newPage();
    await open(host, parents);
    const panel = await openPanel(host);
    const net = panel.getByTestId('remote-internet');
    await expect(net.getByTestId('remote-internet-enabled')).not.toBeChecked();
    // Сказано, чьи это серверы и что они видят.
    await net.getByTestId('remote-internet-privacy').locator('summary').click();
    await expect(net.getByTestId('remote-internet-privacy')).toContainText('iroh');
    await expect(net.getByTestId('remote-internet-privacy')).toContainText('IP-адреса');
    await expect(net.getByTestId('remote-internet-privacy')).toContainText('relay.n0.iroh.link');
    expect(await host.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);

    await panel.getByTestId('remote-enabled').click();
    await panel.getByTestId('remote-new-password').fill(PASSWORD);
    await panel.getByTestId('remote-repeat-password').fill(PASSWORD);
    await panel.getByTestId('remote-save').click();
    await expect(panel.getByTestId('remote-enabled')).toBeChecked();

    // Свой посредник: плохой адрес отклоняется, хороший сохраняется, пустой возвращает общие серверы.
    await net.getByTestId('remote-relay-edit').click();
    await net.getByTestId('remote-relay-input').fill('http://relay.example.org');
    await net.getByTestId('remote-relay-save').click();
    await expect(net.getByTestId('remote-internet-problem')).toContainText('https://');
    await net.getByTestId('remote-relay-input').fill('https://relay.example.org');
    await net.getByTestId('remote-relay-save').click();
    await expect(net.getByTestId('remote-relay-now')).toContainText('https://relay.example.org');
    await net.getByTestId('remote-relay-edit').click();
    await net.getByTestId('remote-relay-input').fill('');
    await net.getByTestId('remote-relay-save').click();
    await expect(net.getByTestId('remote-relay-now')).toContainText('общие серверы');

    // Управляющий: пока у него выключено, отказ объясняет, что включить.
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(context);
    const page = await context.newPage();
    await open(page, mine);
    const connect = async () => {
      await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
      await page.getByTestId('remote-open').click();
      const dialog = page.getByTestId('remote-connect');
      await dialog.getByTestId('remote-password').fill(PASSWORD);
      await dialog.getByTestId('remote-connect-ok').click();
      return dialog;
    };
    let dialog = await connect();
    await expect(dialog.getByTestId('remote-connect-problem')).toContainText('на обоих устройствах');
    await dialog.getByRole('button', { name: 'Отмена' }).click();

    await net.getByTestId('remote-internet-enabled').click();
    await expect(net.getByTestId('remote-internet-enabled')).toBeChecked();
    const mineNet = (await openPanel(page)).getByTestId('remote-internet');
    await mineNet.getByTestId('remote-internet-enabled').click();
    await expect(mineNet.getByTestId('remote-internet-enabled')).toBeChecked();
    await expect(mineNet.getByTestId('remote-internet-state')).toContainText('можно подключаться к другим');

    dialog = await connect();
    const session = page.getByTestId('remote-session');
    await expect(session.getByTestId('remote-screen')).toHaveAttribute('width', '640', { timeout: 15_000 });
    await expect(session.getByTestId('remote-path')).toContainText('через интернет, напрямую');
    await expect(panel.getByTestId('remote-session-now')).toContainText('через интернет', { timeout: 10_000 });

    // Выключили на управляемом: сеанс заканчивается, в журнале видно, что он шёл через интернет.
    await net.getByTestId('remote-internet-enabled').click();
    await expect(net.getByTestId('remote-internet-enabled')).not.toBeChecked();
    await expect(session).toContainText('Сеанс завершён', { timeout: 5_000 });
    await expect(panel.getByTestId('remote-journal')).toContainText('через интернет');
    await expect(panel.getByTestId('remote-journal')).toContainText('управление через интернет выключили');

    // Управляемый пропал без прощания (выключился): окно не висит на последнем кадре.
    await net.getByTestId('remote-internet-enabled').click();
    await expect(net.getByTestId('remote-internet-enabled')).toBeChecked();
    await open(page, mine);
    await connect();
    await expect(session.getByTestId('remote-screen')).toHaveAttribute('width', '640', { timeout: 15_000 });
    stop(parents);
    await expect(session).toContainText(/Сеанс завершён|Связь потеряна/, { timeout: 60_000 });
  } finally {
    for (const c of contexts) await c.close();
    stop(mine);
    stop(parents);
  }
});
