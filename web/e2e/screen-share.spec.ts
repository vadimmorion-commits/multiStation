import { test, expect, Browser, BrowserContext, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Демонстрация экрана: два настоящих узла, экран на обоих подменён (DPP_REMOTE_FAKE) — настоящий не снимается.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
// Куда складывать снимки для просмотра глазами (по умолчанию не пишутся).
const SHOTS = process.env.DPP_SHOTS;

async function start(name: string, port: number) {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-share-'));
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dataDir, '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', `http://127.0.0.1:${port + 100}`],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: dataDir, DPP_REMOTE_FAKE: '1' } },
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
  const call = async (p: string, body?: unknown, method?: string): Promise<any> => {
    const r = await fetch(u.origin + p, {
      method: method || (body === undefined ? 'GET' : 'POST'),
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
  n.child.once('exit', () => rmSync(n.dataDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  n.child.kill();
}

async function family(mine: Node, home: Node) {
  await home.call('/api/network/create', { name: 'Семья' });
  const invite = await home.call('/api/network/invite', {});
  const first = await mine.call('/api/network/join', { invite_code: invite.invite_code });
  if (!first.joined) {
    const id = (await mine.call('/api/status')).identity.device_id;
    await home.call(`/api/devices/${id}/approve`, {});
    await mine.call('/api/network/join', { invite_code: invite.invite_code });
  }
}

async function open(browser: Browser, contexts: BrowserContext[], node: Node, size: { width: number; height: number }, touch = false) {
  const context = await browser.newContext({ viewport: size, hasTouch: touch, isMobile: touch });
  contexts.push(context);
  const page = await context.newPage();
  await page.addInitScript(() => localStorage.setItem('multistation_scale_chosen_v1', '1'));
  await page.goto(node.url);
  return page;
}

async function devices(page: Page) {
  await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
}

const noSideScroll = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);

const inside = async (page: Page, testId: string) => {
  const box = (await page.getByTestId(testId).boundingBox())!;
  const size = page.viewportSize()!;
  expect(box.x >= 0 && box.y >= 0 && box.x + box.width <= size.width + 0.5 && box.y + box.height <= size.height + 0.5, `${testId} ${JSON.stringify(box)}`).toBeTruthy();
};

const shot = async (page: Page, name: string) => {
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, name) });
};

test('демонстрация экрана: согласие, приглашение, просмотр на телефоне, остановка с обеих сторон', async ({ browser }) => {
  test.setTimeout(120_000);
  let mine: Node | undefined;
  let home: Node | undefined;
  const contexts: BrowserContext[] = [];
  try {
    home = await start('Домашний ПК', 3991);
    mine = await start('Телефон', 3992);
    await family(mine, home);

    const host = await open(browser, contexts, home, { width: 1280, height: 800 });
    const phone = await open(browser, contexts, mine, { width: 390, height: 800 }, true);

    // Согласие спрашивается до показа; отмена ничего не начинает.
    await devices(host);
    await host.getByTestId('share-open').click();
    const consent = host.getByTestId('share-consent');
    await expect(consent).toContainText('Нажимать и печатать у вас не смогут');
    await expect(consent.getByTestId('share-monitor')).toBeVisible();
    await shot(host, '1-consent.png');
    await consent.getByRole('button', { name: 'Отмена' }).click();
    await expect(consent).toHaveCount(0);
    expect((await home.call('/api/screen-share/status')).sharing).toBeNull();

    await host.getByTestId('share-open').click();
    await host.getByTestId('share-start').click();
    const banner = host.getByTestId('share-banner');
    await expect(banner).toContainText('Вы показываете экран: «Телефон»');
    await expect(banner).toContainText('Приглашение доставлено');
    await expect(host.getByTestId('share-open')).toBeDisabled();
    await shot(host, '2-waiting.png');

    // Приглашение видно в любом разделе телефона.
    const invite = phone.getByTestId('share-invite');
    await expect(invite).toContainText('«Домашний ПК» хочет показать вам свой экран', { timeout: 10_000 });
    await inside(phone, 'share-invite');
    await shot(phone, '3-invite-phone.png');
    await invite.getByTestId('share-watch').click();

    const viewer = phone.getByTestId('share-viewer');
    const screen = viewer.getByTestId('share-screen');
    await expect(screen).toHaveAttribute('width', '640', { timeout: 10_000 });
    await expect(viewer).toContainText('только просмотр');
    await expect(banner).toContainText('Сейчас смотрят', { timeout: 10_000 });
    await inside(phone, 'share-close');
    expect(await noSideScroll(phone)).toBeLessThanOrEqual(0);
    await shot(phone, '4-viewer-phone.png');
    await shot(host, '5-watched.png');

    // Увеличение двумя пальцами не уводит картинку с экрана.
    const box = (await screen.boundingBox())!;
    const cx = box.x + box.width / 2;
    const cy = box.y + box.height / 2;
    const cdp = await phone.context().newCDPSession(phone);
    const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', points: { x: number; y: number; id: number }[]) =>
      cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points });
    await touch('touchStart', [{ x: cx - 30, y: cy, id: 1 }, { x: cx + 30, y: cy, id: 2 }]);
    await touch('touchMove', [{ x: cx - 90, y: cy, id: 1 }, { x: cx + 90, y: cy, id: 2 }]);
    await touch('touchEnd', []);
    await expect(screen).toHaveAttribute('style', /scale\(/);
    await viewer.getByTestId('share-scale').click();
    await expect(screen).not.toHaveAttribute('style', /scale\(/);

    // Экономный режим и обратно: картинка продолжает приходить.
    await viewer.getByTestId('share-eco').click();
    await expect(viewer.getByTestId('share-eco')).toHaveAttribute('aria-pressed', 'true');
    await viewer.getByTestId('share-eco').click();
    await expect(screen).toHaveAttribute('width', '640');

    // «Остановить» у показывающего: зритель узнаёт об этом.
    await banner.getByTestId('share-stop').click();
    await expect(banner).toHaveCount(0);
    await expect(phone.getByTestId('share-over')).toContainText('Показ экрана закончен', { timeout: 10_000 });
    await shot(phone, '6-over-phone.png');
    await phone.getByTestId('share-over').getByRole('button', { name: 'Закрыть' }).click();
    await expect(viewer).toHaveCount(0);

    // «Не сейчас»: показывающему говорят, почему показ не состоялся.
    await host.getByTestId('share-open').click();
    await host.getByTestId('share-start').click();
    await phone.getByTestId('share-dismiss').click({ timeout: 10_000 });
    await expect(host.getByTestId('share-ended-notice')).toContainText('приглашение отклонено', { timeout: 10_000 });
    await shot(host, '7-declined.png');
    await host.getByTestId('share-ended-notice').getByRole('button', { name: 'Понятно' }).click();
    await expect(host.getByTestId('share-ended-notice')).toHaveCount(0);

    // Зритель закрыл окно сам: показ заканчивается.
    await host.getByTestId('share-open').click();
    await host.getByTestId('share-start').click();
    await phone.getByTestId('share-watch').click({ timeout: 10_000 });
    await expect(screen).toHaveAttribute('width', '640', { timeout: 10_000 });
    await viewer.getByTestId('share-close').click();
    await expect(viewer).toHaveCount(0);
    await expect(host.getByTestId('share-ended-notice')).toContainText('закрыл просмотр', { timeout: 10_000 });
    await expect(banner).toHaveCount(0);

    // Узкое окно показывающего и светлая тема: плашка помещается.
    await host.setViewportSize({ width: 420, height: 800 });
    await home.call('/api/screen-share/start', { device_id: (await mine.call('/api/status')).identity.device_id });
    await expect(banner).toBeVisible({ timeout: 10_000 });
    await host.evaluate(() => {
      document.documentElement.setAttribute('data-theme', 'light-paper');
      document.documentElement.setAttribute('data-mode', 'light');
    });
    await inside(host, 'share-banner');
    expect(await noSideScroll(host)).toBeLessThanOrEqual(0);
    await shot(host, '8-banner-narrow-light.png');
    await shot(phone, '9-invite-phone-2.png');
    await banner.getByTestId('share-stop').click();
    await expect(phone.getByTestId('share-invite')).toHaveCount(0, { timeout: 10_000 });
  } finally {
    for (const c of contexts) await c.close();
    stop(mine);
    stop(home);
  }
});
