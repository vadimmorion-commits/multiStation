import { test, expect, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openBlock } from './settings-blocks';

// Файлы через интернет: два настоящих узла, вместо дисков — временные папки, соединение iroh — по 127.0.0.1 без
// серверов-посредников (DPP_REMOTE_INTERNET_TEST=свой порт,порт собеседника). Внешняя сеть не нужна.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
/** Куда сохранить снимки экрана для просмотра глазами (не обязательно). */
const SHOTS = process.env.DPP_SHOTS;

async function start(name: string, port: number, advertise: string, internet: string) {
  const base = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-exnet-'));
  const files = path.join(base, 'Файлы');
  mkdirSync(files);
  const child = spawn(
    EXE,
    ['serve', '--data-dir', path.join(base, 'data'), '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', advertise],
    {
      stdio: ['ignore', 'pipe', 'ignore'],
      windowsHide: true,
      env: {
        ...process.env,
        DPP_ALLOW_UNOFFICIAL: '1',
        DPP_SCAN_ROOTS: files,
        DPP_EXPLORER_ROOTS: files,
        DPP_TRASH_DIR: path.join(base, 'trash'),
        DPP_REMOTE_FAKE: '1',
        DPP_REMOTE_INTERNET_TEST: internet,
      },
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
  const call = async (p: string, body?: unknown, method = body === undefined ? 'GET' : 'POST'): Promise<any> => {
    const r = await fetch(u.origin + p, {
      method,
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${u.searchParams.get('t')}` },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    expect(r.ok, `${p}: ${r.status}`).toBeTruthy();
    return r.json();
  };
  return { url, call, child, base, files };
}

type Node = Awaited<ReturnType<typeof start>>;

async function stop(n?: { child: ChildProcess; base: string }) {
  if (!n) return;
  const exited = new Promise((resolve) => n.child.once('exit', resolve));
  n.child.kill();
  await exited;
  rmSync(n.base, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

async function open(page: Page, node: Node) {
  await page.addInitScript(() => localStorage.setItem('multistation_scale_chosen_v1', '1'));
  await page.goto(node.url);
}

async function internetBlock(page: Page) {
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-remote-accordion');
  return page.getByTestId('remote-panel').getByTestId('remote-internet');
}

const shot = async (page: Page, name: string) => {
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, name) });
};

const PASSWORD = 'correct horse 7';

test('файлы через интернет: свой выключатель, пароль доступа, копирование, выключение на той стороне', async ({ browser }) => {
  test.setTimeout(150_000);
  let mine: Node | undefined;
  let home: Node | undefined;
  const contexts: { close: () => Promise<void> }[] = [];
  try {
    mine = await start('Ноутбук', 3985, 'http://127.0.0.1:4085', '3987,3988');
    // Адрес из диапазона для примеров: в домашней сети этого компьютера нет.
    home = await start('Домашний ПК', 3986, 'http://203.0.113.9:4086', '3988,3987');
    await mine.call('/api/network/create', { name: 'Пара' });
    const code = (await mine.call('/api/network/invite', {})).invite_code;
    const first = await home.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const id = (await home.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await home.call('/api/network/join', { invite_code: code });
    }
    const laptop = (await mine.call('/api/status')).identity.device_id;
    await home.call('/api/explorer/access', { own: [laptop], shares: [] }, 'PUT');
    writeFileSync(path.join(home.files, 'рецепт.txt'), 'борщ');
    writeFileSync(path.join(mine.files, 'отчёт.txt'), 'готов');

    // Домашний ПК, окно 420 пикселей: оба выключателя выключены; включение одного не включает другой.
    const hostContext = await browser.newContext({ viewport: { width: 420, height: 800 } });
    contexts.push(hostContext);
    const host = await hostContext.newPage();
    await open(host, home);
    const hostNet = await internetBlock(host);
    await expect(hostNet.getByTestId('remote-internet-files')).not.toBeChecked();
    await expect(hostNet).toContainText('нужен ещё пароль доступа');
    await hostNet.getByTestId('remote-internet-files').click();
    await expect(hostNet.getByTestId('remote-internet-files')).toBeChecked();
    await expect(hostNet.getByTestId('remote-internet-enabled')).not.toBeChecked();
    expect(await host.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
    // Пароль доступа можно задать, не разрешая управление экраном.
    await expect(hostNet.getByTestId('remote-files-no-password')).toBeVisible();
    const hostPanel = host.getByTestId('remote-panel');
    await hostPanel.getByTestId('remote-set-password').click();
    await hostPanel.getByTestId('remote-new-password').fill(PASSWORD);
    await hostPanel.getByTestId('remote-repeat-password').fill(PASSWORD);
    await hostPanel.getByTestId('remote-save').click();
    await expect(hostNet.getByTestId('remote-files-no-password')).toHaveCount(0);
    await expect(hostPanel.getByTestId('remote-enabled')).not.toBeChecked();
    await hostNet.getByTestId('remote-internet-files').scrollIntoViewIfNeeded();
    await shot(host, 'files-switch-420.png');

    // Ноутбук: пока здесь выключено, отказ говорит, что включить.
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(context);
    const page = await context.newPage();
    await open(page, mine);
    const explorer = () => page.getByRole('button', { name: 'Проводник' }).first().click();
    const right = page.getByTestId('explorer-panel-right');
    await explorer();
    await expect(right).toContainText('Файлы через интернет');
    const mineNet = await internetBlock(page);
    await mineNet.getByTestId('remote-internet-files').click();
    await expect(mineNet.getByTestId('remote-internet-files')).toBeChecked();

    // Нужен пароль доступа: неверный не подходит и заставляет подождать.
    await explorer();
    const ask = right.getByTestId('explorer-password-form');
    await expect(ask).toBeVisible({ timeout: 20_000 });
    await expect(page.getByTestId('explorer')).toContainText('Сначала введите пароль доступа «Домашний ПК»');
    await shot(page, 'files-password.png');
    await ask.getByTestId('explorer-password').fill('wrong password');
    await ask.getByTestId('explorer-password-ok').click();
    await expect(ask.getByTestId('explorer-password-problem')).toContainText('Неверный пароль');
    await expect(ask.getByTestId('explorer-password-ok')).toContainText('Подождите');
    await ask.getByTestId('explorer-password').fill(PASSWORD);
    await expect(ask.getByTestId('explorer-password-ok')).toBeEnabled({ timeout: 10_000 });
    await ask.getByTestId('explorer-password-ok').click();

    // Работает, и видно, как идёт связь.
    const row = (side: 'left' | 'right', name: string) =>
      page.getByTestId(`explorer-panel-${side}`).locator(`[data-testid="explorer-row"][data-name="${name}"]`);
    await expect(row('right', 'рецепт.txt')).toBeVisible({ timeout: 20_000 });
    await expect(right.getByTestId('explorer-link')).toContainText('через интернет, напрямую');
    await expect(page.getByTestId('explorer-panel-left').getByTestId('explorer-link')).toHaveCount(0);
    await shot(page, 'files-explorer.png');

    // Копирование в обе стороны.
    const { me, devices } = await mine.call('/api/explorer/devices');
    expect(me.device_id).toBe('local');
    const far = devices[0].device_id;
    const copy = async (from: string, to: string, name: string) => {
      const root = async (device: string) => (await mine!.call('/api/explorer/roots', { device })).roots[0].id;
      const body = {
        from: { device: from, root: await root(from), parts: [] },
        to: { device: to, root: await root(to), parts: [] },
        names: [name],
        move: false,
      };
      await mine!.call('/api/explorer/copy', body);
    };
    await copy(far, 'local', 'рецепт.txt');
    await copy('local', far, 'отчёт.txt');
    await expect.poll(() => existsSync(path.join(mine!.files, 'рецепт.txt'))).toBeTruthy();
    await expect.poll(() => existsSync(path.join(home!.files, 'отчёт.txt'))).toBeTruthy();
    expect(readFileSync(path.join(mine.files, 'рецепт.txt'), 'utf8')).toBe('борщ');
    expect(readFileSync(path.join(home.files, 'отчёт.txt'), 'utf8')).toBe('готов');

    // Там видно, кто открывал файлы.
    await expect(hostPanel.getByTestId('remote-journal')).toContainText('Ноутбук', { timeout: 10_000 });
    await expect(hostPanel.getByTestId('remote-journal')).toContainText('файлы · через интернет');
    await expect(hostPanel.getByTestId('remote-journal')).toContainText('доступ открыт');

    // Там выключили: файлы больше не открываются.
    await hostNet.getByTestId('remote-internet-files').click();
    await expect(hostNet.getByTestId('remote-internet-files')).not.toBeChecked();
    await right.getByRole('button', { name: 'Обновить' }).click();
    await expect(right).toContainText(/выключили файлы через интернет|ни через интернет/, { timeout: 40_000 });
  } finally {
    for (const c of contexts) await c.close();
    await stop(mine);
    await stop(home);
  }
});
