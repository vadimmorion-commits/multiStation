import { test, expect, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Проводник: два настоящих узла, вместо дисков и корзины — временные папки (DPP_EXPLORER_ROOTS, DPP_TRASH_DIR).
// Настоящие файлы не читаются и не меняются; всё по 127.0.0.1.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
/** Куда сохранить снимки экрана для просмотра глазами (не обязательно). */
const SHOTS = process.env.DPP_SHOTS;

async function start(name: string, port: number, folder: string) {
  const base = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-explorer-'));
  const files = path.join(base, folder);
  const trash = path.join(base, 'trash');
  mkdirSync(files);
  const child = spawn(
    EXE,
    ['serve', '--data-dir', path.join(base, 'data'), '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', `http://127.0.0.1:${port + 100}`],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: files, DPP_EXPLORER_ROOTS: files, DPP_TRASH_DIR: trash } },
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
  const put = (name_: string, text: string) => {
    const file = path.join(files, name_);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, text);
  };
  const read = (name_: string) => (existsSync(path.join(files, name_)) ? readFileSync(path.join(files, name_), 'utf8') : null);
  const trashed = () => (existsSync(trash) ? readdirSync(trash) : []);
  return { url, call, child, base, files, put, read, trashed };
}

type Node = Awaited<ReturnType<typeof start>>;

async function stop(n?: { child: ChildProcess; base: string }) {
  if (!n) return;
  const exited = new Promise((resolve) => n.child.once('exit', resolve));
  n.child.kill();
  await exited;
  rmSync(n.base, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

async function explorer(page: Page, node: Node) {
  await page.addInitScript(() => localStorage.setItem('multistation_scale_chosen_v1', '1'));
  await page.goto(node.url);
  await page.getByRole('button', { name: 'Проводник' }).first().click();
  await expect(page.getByTestId('explorer')).toBeVisible();
}

const noSideScroll = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

const row = (page: Page, side: 'left' | 'right', name: string) =>
  page.getByTestId(`explorer-panel-${side}`).locator(`[data-testid="explorer-row"][data-name="${name}"]`);

const shot = async (page: Page, name: string) => {
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, name) });
};

test('проводник: доступ, копирование, занятые имена, перенос и корзина между двумя устройствами', async ({ browser }) => {
  test.setTimeout(120_000);
  let mine: Node | undefined;
  let home: Node | undefined;
  const contexts: { close: () => Promise<void> }[] = [];
  try {
    mine = await start('Ноутбук', 3981, 'Мои файлы');
    home = await start('Домашний ПК', 3982, 'Семейные');
    await mine.call('/api/network/create', { name: 'Пара' });
    const invite = await mine.call('/api/network/invite', {});
    const first = await home.call('/api/network/join', { invite_code: invite.invite_code });
    if (!first.joined) {
      const id = (await home.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await home.call('/api/network/join', { invite_code: invite.invite_code });
    }
    const laptop = (await mine.call('/api/status')).identity.device_id;

    home.put('Отпуск/море.txt', 'море');
    home.put('Отпуск/горы.txt', 'горы');
    home.put('Открытое/рецепт.txt', 'борщ');
    home.put('личное.txt', 'секрет');
    mine.put('отчёт.txt', 'первый');

    // Домашний ПК: пока ничего не выдано.
    const hostContext = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(hostContext);
    const host = await hostContext.newPage();
    await explorer(host, home);

    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(context);
    const page = await context.newPage();
    await explorer(page, mine);
    const right = page.getByTestId('explorer-panel-right');
    await expect(right.getByTestId('explorer-device-right')).toHaveValue(/.{20,}/);
    await expect(right.getByTestId('explorer-nothing')).toContainText('ничего вам не открыло');

    // Открыть одну папку: видна только она.
    await row(host, 'left', 'Открытое').getByTestId('explorer-name').dblclick();
    await host.getByTestId('explorer-open-access').click();
    let access = host.getByTestId('explorer-access');
    await access.getByTestId('explorer-share-add').click();
    await access.getByTestId('explorer-share-everyone').check();
    await shot(host, 'access.png');
    await access.getByTestId('explorer-access-save').click();
    await expect(access).toBeHidden();

    await right.getByRole('button', { name: 'Обновить' }).click();
    await expect(row(page, 'right', 'рецепт.txt')).toBeVisible();
    await expect(row(page, 'right', 'личное.txt')).toHaveCount(0);
    await expect(right).toContainText('только чтение');
    // В открытую только для чтения папку копировать нечем.
    await row(page, 'left', 'отчёт.txt').getByRole('checkbox').check();
    await expect(page.getByTestId('explorer-copy')).toBeDisabled();
    await expect(page.getByTestId('explorer-why')).toBeVisible();

    // Отметить ноутбук своим устройством: доступно всё.
    await host.getByTestId('explorer-open-access').click();
    access = host.getByTestId('explorer-access');
    await access.getByTestId(`explorer-own-${laptop}`).check();
    await access.getByTestId('explorer-own-confirm').click();
    await access.getByTestId('explorer-access-save').click();
    await expect(access).toBeHidden();
    await right.getByRole('button', { name: 'Обновить' }).click();
    await expect(row(page, 'right', 'личное.txt')).toBeVisible();

    // Копирование папки с другого устройства (клавиша F5 из правой панели).
    await row(page, 'right', 'Отпуск').getByRole('checkbox').check();
    await expect(page.getByTestId('explorer-copy')).toHaveAttribute('aria-label', 'Копировать на Ноутбук');
    await page.keyboard.press('F5');
    const confirm = page.getByTestId('explorer-confirm');
    await expect(confirm).toContainText('Домашний ПК');
    await expect(confirm).toContainText('Ноутбук');
    await expect(confirm).toContainText('Файлов: 2');
    await shot(page, 'confirm.png');
    await confirm.getByTestId('chat-confirm-go').click();
    await expect(page.getByTestId('explorer-job').first()).toHaveAttribute('data-state', 'done');
    expect(mine.read('Отпуск/море.txt')).toBe('море');
    expect(mine.read('Отпуск/горы.txt')).toBe('горы');
    await expect(row(page, 'left', 'Отпуск')).toBeVisible();

    // Занятое имя: ничего не заменяется без выбора.
    home.put('отчёт.txt', 'старый');
    await right.getByRole('button', { name: 'Обновить' }).click();
    await expect(row(page, 'right', 'отчёт.txt')).toBeVisible();
    await row(page, 'left', 'отчёт.txt').getByRole('checkbox').check();
    await page.getByTestId('explorer-copy').click();
    await expect(confirm).toContainText('Уже есть с таким именем');
    await confirm.getByTestId('chat-confirm-rename').click();
    await expect(row(page, 'right', 'отчёт (2).txt')).toBeVisible();
    expect(home.read('отчёт.txt')).toBe('старый');
    expect(home.read('отчёт (2).txt')).toBe('первый');

    // Новая папка на другом устройстве и перенос в неё.
    await right.getByTestId('explorer-device-right').focus();
    await page.getByTestId('explorer-mkdir-right').click();
    await page.getByTestId('explorer-folder-name').fill('Архив');
    await page.getByTestId('explorer-folder-ok').click();
    await row(page, 'right', 'Архив').getByTestId('explorer-name').dblclick();
    await expect(right).toContainText('Папка пуста');
    await row(page, 'left', 'отчёт.txt').getByRole('checkbox').check();
    await page.getByTestId('explorer-move').click();
    await expect(confirm).toContainText('отправится в корзину');
    await confirm.getByTestId('chat-confirm-go').click();
    await expect(row(page, 'right', 'отчёт.txt')).toBeVisible();
    await expect(row(page, 'left', 'отчёт.txt')).toHaveCount(0);
    expect(home.read('Архив/отчёт.txt')).toBe('первый');
    expect(mine.read('отчёт.txt')).toBeNull();
    expect(mine.trashed().join()).toContain('отчёт.txt');

    // Удаление в корзину на другом устройстве: с подтверждением.
    await row(page, 'right', 'отчёт.txt').getByRole('checkbox').check();
    await page.getByTestId('explorer-delete').click();
    await expect(confirm).toContainText('корзин');
    await confirm.getByTestId('chat-confirm-cancel').click();
    expect(home.read('Архив/отчёт.txt')).toBe('первый');
    await page.getByTestId('explorer-delete').click();
    await confirm.getByTestId('chat-confirm-delete').click();
    await expect(row(page, 'right', 'отчёт.txt')).toHaveCount(0);
    expect(home.read('Архив/отчёт.txt')).toBeNull();
    expect(home.trashed().join()).toContain('отчёт.txt');

    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
    await shot(page, 'desktop.png');

    // Виды: значки с картинками (своими и с другого устройства), список и снова таблица.
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWmjtwAAAABJRU5ErkJggg==', 'base64');
    writeFileSync(path.join(mine.files, 'своя.png'), png);
    writeFileSync(path.join(home.files, 'Архив', 'чужая.png'), png);
    const left = page.getByTestId('explorer-panel-left');
    await left.getByRole('button', { name: 'Обновить' }).click();
    await right.getByRole('button', { name: 'Обновить' }).click();
    await left.getByTestId('explorer-view-left-medium').click();
    await right.getByTestId('explorer-view-right-small').click();
    await expect(row(page, 'left', 'своя.png').getByTestId('explorer-thumb')).toBeVisible();
    await expect(row(page, 'right', 'чужая.png').getByTestId('explorer-thumb')).toBeVisible();
    await row(page, 'left', 'своя.png').getByRole('checkbox').check();
    await expect(page.getByTestId('explorer-copy')).toBeEnabled();
    await shot(page, 'icons.png');
    await left.getByTestId('explorer-view-left-list').click();
    await expect(row(page, 'left', 'своя.png')).toBeVisible();
    await shot(page, 'list.png');
    await left.getByTestId('explorer-view-left-table').click();
    await right.getByTestId('explorer-view-right-table').click();

    // Перетаскивание из правой панели в левую: то же подтверждение, что и у кнопки.
    await right.getByTestId('explorer-up').click();
    await row(page, 'right', 'личное.txt').dragTo(left);
    await expect(confirm).toContainText('личное.txt');
    await confirm.getByTestId('chat-confirm-go').click();
    await expect(row(page, 'left', 'личное.txt')).toBeVisible();
    await page.getByTestId('explorer-swap').click();
    await expect(page.getByTestId('explorer-panel-left').getByTestId('explorer-device-left')).toHaveValue(/.{20,}/);
    await page.getByTestId('explorer-swap').click();

    // Узкий экран: одна панель, копирование через окно «Куда скопировать?», без прокрутки вбок.
    await page.setViewportSize({ width: 390, height: 800 });
    await expect(page.getByTestId('explorer-swap')).toHaveCount(0);
    const shownPanel = page.locator('[data-testid^="explorer-panel-"]:visible');
    await expect(shownPanel).toHaveCount(1);
    await shot(page, 'phone.png');
    await shownPanel.getByRole('checkbox', { name: 'Выбрать личное.txt' }).check();
    await page.getByTestId('explorer-bar-copy').click();
    const sheet = page.getByTestId('explorer-target-sheet');
    await sheet.getByTestId('explorer-target-device').filter({ hasText: 'Ноутбук' }).click();
    await shot(page, 'sheet.png');
    await sheet.getByTestId('explorer-target-confirm').click();
    await expect(confirm).toContainText('Домашний ПК');
    await confirm.getByTestId('chat-confirm-cancel').click();
    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
  } finally {
    for (const c of contexts) await c.close();
    await stop(mine);
    await stop(home);
  }
});

test('проводник: «Выбрать всё» не берёт молча то, что не показано', async ({ browser }) => {
  let node: Node | undefined;
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  try {
    node = await start('Ноутбук', 3983, 'Мои файлы');
    for (let i = 0; i < 503; i += 1) node.put(`файл-${String(i).padStart(3, '0')}.txt`, 'x');
    const page = await context.newPage();
    await explorer(page, node);
    const left = page.getByTestId('explorer-panel-left');
    await left.getByRole('checkbox', { name: 'Выбрать всё' }).check();
    await expect(left).toContainText('Выбрано: 500 из 503');
    await left.getByRole('button', { name: 'Отметить все 503' }).click();
    await expect(left).toContainText('Выбрано: 503 из 503');
    await expect(left.getByTestId('explorer-only-shown-left')).toHaveCount(0);
  } finally {
    await context.close();
    await stop(node);
  }
});
