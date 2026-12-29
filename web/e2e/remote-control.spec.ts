import { test, expect, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Удалённое управление: два настоящих узла, экран и ввод на обоих подменены (DPP_REMOTE_FAKE).
// Настоящий экран не снимается, настоящий ввод не подаётся; всё по 127.0.0.1.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
const PASSWORD = 'correct horse 7';

async function start(name: string, port: number) {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-remote-'));
  const log = path.join(dataDir, 'fake-input.jsonl');
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dataDir, '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', `http://127.0.0.1:${port + 100}`],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: dataDir, DPP_REMOTE_FAKE: log } },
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
  const input = () => (existsSync(log) ? readFileSync(log, 'utf8') : '');
  return { url, call, child, dataDir, input };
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

const noSideScroll = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

test('управление экраном: разрешить, подключиться по паролю, ввод, отключение, журнал', async ({ browser }) => {
  test.setTimeout(90_000);
  let mine: Node | undefined;
  let home: Node | undefined;
  const contexts: { close: () => Promise<void> }[] = [];
  try {
    mine = await start('Ноутбук', 3971);
    home = await start('Домашний ПК', 3972);
    await mine.call('/api/network/create', { name: 'Пара' });
    const invite = await mine.call('/api/network/invite', {});
    const code = invite.invite_code;
    const first = await home.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const id = (await home.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await home.call('/api/network/join', { invite_code: code });
    }

    // Управляемый, окно 420 пикселей.
    const hostContext = await browser.newContext({ viewport: { width: 420, height: 800 } });
    contexts.push(hostContext);
    const host = await hostContext.newPage();
    await open(host, home);
    await host.getByRole('button', { name: 'Настройки' }).first().click();
    await host.getByRole('button', { name: /Безопасность/ }).first().click();
    const panel = host.getByTestId('remote-panel');
    await expect(panel.getByTestId('remote-enabled')).not.toBeChecked();
    await panel.getByTestId('remote-enabled').click();
    await panel.getByTestId('remote-new-password').fill('short');
    await panel.getByTestId('remote-repeat-password').fill('short');
    await panel.getByTestId('remote-save').click();
    await expect(panel.getByTestId('remote-problem')).toContainText('не короче 8');
    await panel.getByTestId('remote-new-password').fill(PASSWORD);
    await panel.getByTestId('remote-repeat-password').fill(PASSWORD);
    await panel.getByTestId('remote-save').click();
    await expect(panel.getByTestId('remote-enabled')).toBeChecked();
    expect(await noSideScroll(host)).toBeLessThanOrEqual(0);
    const box = await panel.boundingBox();
    expect(box && box.x >= 0 && box.x + box.width <= 420).toBeTruthy();

    // Управляющий.
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(context);
    const page = await context.newPage();
    await open(page, mine);
    await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
    await page.getByTestId('remote-open').click();
    const dialog = page.getByTestId('remote-connect');
    await expect(dialog.getByTestId('remote-remember')).not.toBeChecked();
    await dialog.getByTestId('remote-password').fill('wrong password');
    await dialog.getByTestId('remote-connect-ok').click();
    await expect(dialog.getByTestId('remote-connect-problem')).toContainText('Неверный пароль');
    await dialog.getByTestId('remote-password').fill(PASSWORD);
    await expect(dialog.getByTestId('remote-connect-ok')).toBeEnabled({ timeout: 10_000 });
    await dialog.getByTestId('remote-connect-ok').click();

    const session = page.getByTestId('remote-session');
    const screen = session.getByTestId('remote-screen');
    await expect(screen).toHaveAttribute('width', '640', { timeout: 10_000 });
    await expect(panel.getByTestId('remote-session-now')).toContainText('Ноутбук', { timeout: 10_000 });

    await screen.click();

    // Посылка с отпусканием клавиши потерялась: окно само досылает «отпустить всё».
    const lastScan = (scan: number) => () =>
      home!.input().split('\n').filter((l) => new RegExp(`"scan":${scan}\\b`).test(l)).pop() || '';
    await page.keyboard.down('Control');
    await expect.poll(lastScan(29)).toContain('"down":true');
    let dropped = 0;
    await page.route('**/api/remote/view/*/input', async (route) => {
      if (!dropped && route.request().postData()?.includes('"down":false')) {
        dropped += 1;
        await route.abort();
      } else await route.continue();
    });
    await page.keyboard.up('Control');
    await expect.poll(lastScan(29)).toContain('"down":false');
    expect(dropped).toBe(1);
    await page.unroute('**/api/remote/view/*/input');

    // Быстрые движения мыши не превращаются в сотни запросов.
    let batches = 0;
    const count = (r: { url: () => string }) => {
      if (r.url().endsWith('/input')) batches += 1;
    };
    page.on('request', count);
    const area = (await screen.boundingBox())!;
    const startedAt = Date.now();
    for (let i = 0; i < 200; i += 1) {
      await page.mouse.move(area.x + area.width / 2 + (i % 40), area.y + area.height / 2 + (i % 7));
    }
    await page.waitForTimeout(100);
    page.off('request', count);
    expect(batches).toBeGreaterThan(0);
    expect(batches).toBeLessThanOrEqual(((Date.now() - startedAt) / 1000) * 65 + 2);

    await page.keyboard.down('Shift');
    await page.keyboard.press('KeyA');
    await expect.poll(() => home!.input()).toContain('"scan":30');
    expect(home.input()).toContain('"left"');
    await session.getByTestId('remote-win').click();
    await expect.poll(() => home!.input()).toContain('"scan":91');

    await session.getByTestId('remote-monitor').selectOption('1');
    await expect(screen).toHaveAttribute('width', '320', { timeout: 10_000 });
    await session.getByTestId('remote-scale').click();
    await expect(session.getByTestId('remote-scale')).toHaveText('По размеру окна');

    // Shift всё ещё зажат: отключение должно отпустить его на управляемом.
    await session.getByTestId('remote-disconnect').click();
    await expect(session).toHaveCount(0);
    await expect
      .poll(() => home!.input().split('\n').filter((l) => l.includes('"scan":42')).pop() || '')
      .toContain('"down":false');

    await expect(panel.getByTestId('remote-session-now')).toHaveCount(0, { timeout: 10_000 });
    await expect(panel.getByTestId('remote-journal')).toContainText('Ноутбук', { timeout: 10_000 });
    await expect(panel.getByTestId('remote-journal')).toContainText('отключился сам');
    expect(await noSideScroll(host)).toBeLessThanOrEqual(0);

    // «Отключить» на управляемом: окно управляющего узнаёт об этом.
    await page.getByTestId('remote-open').click();
    await page.getByTestId('remote-password').fill(PASSWORD);
    await page.getByTestId('remote-connect-ok').click();
    await expect(page.getByTestId('remote-session')).toBeVisible();
    await panel.getByTestId('remote-session-now').getByRole('button', { name: 'Отключить' }).click({ timeout: 10_000 });
    await expect(page.getByTestId('remote-ended')).toContainText('Сеанс завершён', { timeout: 10_000 });
    await page.getByTestId('remote-ended').getByRole('button', { name: 'Закрыть' }).click();
    await expect(page.getByTestId('remote-session')).toHaveCount(0);
  } finally {
    for (const c of contexts) await c.close();
    stop(mine);
    stop(home);
  }
});
