import { test, expect } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Очистка настоящими запросами, без подмены ответов. Узел свой, его LOCALAPPDATA — временная папка с образцами:
// настоящие папки пользователя не читаются и не удаляются.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
const FILES = 3000;
let node: ChildProcess;
let root: string;
let local: string;
let url: string;

test.skip(process.platform !== 'win32', 'очистка есть только на Windows');

test.beforeAll(async () => {
  root = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-clean-'));
  local = path.join(root, 'local');
  mkdirSync(path.join(local, 'CrashDumps'), { recursive: true });
  for (let i = 0; i < FILES; i++) writeFileSync(path.join(local, 'CrashDumps', `${i}.dmp`), 'x'.repeat(100));
  writeFileSync(path.join(root, 'keep.txt'), 'keep');
  node = spawn(
    EXE,
    ['serve', '--data-dir', path.join(root, 'data'), '--port', '3953', '--peer-port', '4053', '--name', 'CleanE2E', '--advertise-url', 'http://127.0.0.1:4053'],
    { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true, env: { ...process.env, LOCALAPPDATA: local, DPP_SCAN_ROOTS: path.join(root, 'scan') } },
  );
  url = await new Promise<string>((resolve, reject) => {
    let buf = '';
    const timer = setTimeout(() => reject(new Error('узел не запустился: ' + buf)), 20_000);
    node.stdout!.on('data', (d) => {
      buf += d.toString();
      const m = buf.match(/http:\/\/127\.0\.0\.1:\d+\/\?t=[A-Za-z0-9_-]+/);
      if (m) {
        clearTimeout(timer);
        resolve(m[0]);
      }
    });
    node.on('exit', (c) => reject(new Error('узел завершился: ' + c + ' ' + buf)));
  });
});

test.afterAll(async () => {
  if (node && node.exitCode === null) {
    const gone = new Promise((r) => node.once('exit', r));
    node.kill();
    await gone;
  }
  rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
});

test('«Да, удалить»: ход, крупный итог, он переживает перечитывание и уход с экрана', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 800 });
  const openMyPc = async () => {
    await page.keyboard.press('Control+K');
    await page.keyboard.type('Положение и мой ПК');
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
    await page.getByTestId('pc-tab-cleanup').click();
    await page.getByTestId('pc-tab-cleanup').click();
    await expect(page.getByTestId('pc-cleanup')).toBeVisible({ timeout: 20_000 });
  };
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  // Компьютер организации — только показ: удалять там программа отказывается, проверять нечего.
  const viewOnly = await page.evaluate(async () => (await (await fetch('/api/syshelp/profile')).json()).view_only);
  test.skip(!!viewOnly, 'компьютер организации: очистка здесь только показывается');
  await openMyPc();

  await page.getByTestId('pc-tab-cleanup').click();
  await page.getByTestId('pc-cleanup-scan').click();
  const item = page.getByTestId('pc-cleanup-item-crash_dumps');
  // Прежде чем что-то удалять: узел действительно смотрит во временную папку.
  await expect(item).toContainText(path.join(local, 'CrashDumps'));
  await expect(item).toContainText(`файлов: ${FILES}`);
  await item.locator('input').check();
  await page.getByTestId('pc-cleanup-delete').click();
  await page.getByTestId('pc-cleanup-yes').click();

  const result = page.getByTestId('pc-cleanup-result');
  await expect(result).toContainText(`Удалено файлов: ${FILES}`, { timeout: 30_000 });
  await expect(result).toContainText('Освобождено 293 КБ');
  await expect(item).toContainText('файлов: 0');
  await expect(result).toBeInViewport();
  expect(existsSync(path.join(local, 'CrashDumps', '0.dmp'))).toBe(false);
  expect(existsSync(path.join(root, 'keep.txt'))).toBe(true);

  await page.reload();
  await page.waitForLoadState('networkidle');
  await openMyPc();
  await page.getByTestId('pc-tab-cleanup').click();
  await expect(page.getByTestId('pc-cleanup-result')).toContainText(`Удалено файлов: ${FILES}`);
});
