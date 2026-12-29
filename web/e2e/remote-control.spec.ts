import { test, expect, Page } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openBlock } from './settings-blocks';

// Удалённое управление: два настоящих узла, экран и ввод на обоих подменены (DPP_REMOTE_FAKE).
// Настоящий экран не снимается, настоящий ввод не подаётся; всё по 127.0.0.1.

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');
const PASSWORD = 'correct horse 7';

async function start(name: string, port: number, phone = false) {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-remote-'));
  const log = path.join(dataDir, 'fake-input.jsonl');
  // Подменённый «телефон»: что человек ответил на нём, читается из этого файла.
  const answers = path.join(dataDir, 'phone-answer');
  const env: NodeJS.ProcessEnv = { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: dataDir, DPP_REMOTE_FAKE: log };
  if (phone) env.DPP_REMOTE_FAKE_PHONE = answers;
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dataDir, '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', `http://127.0.0.1:${port + 100}`],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true, env },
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
  const input = () => (existsSync(log) ? readFileSync(log, 'utf8') : '');
  const answer = (word: 'allow' | 'deny' | 'stop') => writeFileSync(answers, word);
  return { url, call, child, dataDir, input, answer };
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
    await openBlock(host, 'sec-remote-accordion');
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
    // Случайное нажатие не отключает.
    await session.getByTestId('remote-stay').click();
    await expect(session.getByTestId('remote-leave')).toHaveCount(0);
    await session.getByTestId('remote-disconnect').click();
    await session.getByTestId('remote-leave-ok').click();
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

test('телефон 390 px: касания, долгое нажатие, перетаскивание, два пальца, клавиатура и кнопки', async ({ browser }) => {
  test.setTimeout(120_000);
  let mine: Node | undefined;
  let home: Node | undefined;
  let context: Awaited<ReturnType<typeof browser.newContext>> | undefined;
  try {
    mine = await start('Телефон', 3975);
    home = await start('Рабочий ПК', 3976);
    await mine.call('/api/network/create', { name: 'Семья' });
    const invite = await mine.call('/api/network/invite', {});
    const code = invite.invite_code;
    const first = await home.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const id = (await home.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await home.call('/api/network/join', { invite_code: code });
    }
    await home.call('/api/remote/settings', { enabled: true, access_password: PASSWORD }, 'PUT');

    context = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
    // Так выглядит узел на Android: свой экран не показывает, управлять чужим умеет, пароль не запоминает.
    await context.route('**/api/remote/status', async (route) => {
      const response = await route.fetch();
      const status = await response.json();
      await route.fulfill({ response, json: { ...status, supported: false, control: true, remember: false } });
    });
    const page = await context.newPage();
    await open(page, mine);
    await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
    await page.getByTestId('remote-open').click();
    const dialog = page.getByTestId('remote-connect');
    await expect(dialog.getByTestId('remote-remember')).toHaveCount(0);
    await dialog.getByTestId('remote-password').fill(PASSWORD);
    await dialog.getByTestId('remote-connect-ok').click();

    const session = page.getByTestId('remote-session');
    const screen = session.getByTestId('remote-screen');
    await expect(screen).toHaveAttribute('width', '640', { timeout: 15_000 });
    await expect(session.getByTestId('remote-disconnect')).toBeVisible();
    expect(await noSideScroll(page)).toBeLessThanOrEqual(0);
    for (const id of ['remote-disconnect', 'remote-esc', 'remote-tab', 'remote-enter', 'remote-win', 'remote-ctrl', 'remote-alt', 'remote-keyboard']) {
      const b = await session.getByTestId(id).boundingBox();
      expect(b, id).toBeTruthy();
      expect(b!.x >= 0 && b!.x + b!.width <= 390 && b!.y >= 0 && b!.y + b!.height <= 844, id).toBeTruthy();
    }
    const canvasBox = (await screen.boundingBox())!;
    const headerBottom = await session.evaluate((el) => {
      const firstBar = el.firstElementChild as HTMLElement;
      return firstBar.getBoundingClientRect().bottom;
    });
    expect(canvasBox.y).toBeGreaterThanOrEqual(headerBottom - 1);

    const input = () => home!.input();
    const cdp = await context.newCDPSession(page);
    const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd' | 'touchCancel', points: { x: number; y: number; id: number }[]) =>
      cdp.send('Input.dispatchTouchEvent', {
        type,
        touchPoints: points.map((p) => ({ x: p.x, y: p.y, id: p.id, radiusX: 2, radiusY: 2, force: 1 })),
      });
    const cx = canvasBox.x + canvasBox.width / 2;
    const cy = canvasBox.y + canvasBox.height / 2;
    const count = (needle: string) => input().split(needle).length - 1;

    // Касание — левый щелчок.
    let leftDown = count('"left"');
    await page.touchscreen.tap(cx, cy);
    await expect.poll(() => count('"left"')).toBeGreaterThan(leftDown);
    expect(input()).toContain('"down":true');

    // Долгое нажатие — правый щелчок.
    const rightBefore = count('"right"');
    await touch('touchStart', [{ x: cx, y: cy, id: 1 }]);
    await page.waitForTimeout(700);
    await touch('touchEnd', []);
    await expect.poll(() => count('"right"')).toBeGreaterThan(rightBefore);
    expect(input().split('\n').filter((l) => l.includes('"right"'))[0]).toContain('"down":true');

    // Двойное касание — два щелчка подряд.
    const beforeDouble = count('"left"');
    await page.touchscreen.tap(cx, cy);
    await page.waitForTimeout(80);
    await page.touchscreen.tap(cx, cy);
    await expect.poll(() => count('"left"')).toBeGreaterThanOrEqual(beforeDouble + 4);

    // Перетаскивание: кнопка зажата на время движения и отпущена.
    const beforeDrag = count('"left"');
    await touch('touchStart', [{ x: cx, y: cy, id: 2 }]);
    await touch('touchMove', [{ x: cx + 40, y: cy + 10, id: 2 }]);
    await touch('touchMove', [{ x: cx + 80, y: cy + 20, id: 2 }]);
    await touch('touchEnd', []);
    await expect.poll(() => count('"Move"')).toBeGreaterThan(0);
    const dragLines = input().split('\n').slice(beforeDrag);
    expect(dragLines.some((l) => l.includes('"left"') && l.includes('"down":true'))).toBeTruthy();
    expect(dragLines.some((l) => l.includes('"left"') && l.includes('"down":false'))).toBeTruthy();

    // Два пальца: увеличение и прокрутка (сдвиг) увеличенного экрана.
    expect(await screen.evaluate((el) => (el as HTMLElement).style.transform)).toBe('');
    await touch('touchStart', [{ x: cx - 30, y: cy, id: 10 }, { x: cx + 30, y: cy, id: 11 }]);
    await touch('touchMove', [{ x: cx - 70, y: cy, id: 10 }, { x: cx + 70, y: cy, id: 11 }]);
    await expect.poll(() => screen.evaluate((el) => (el as HTMLElement).style.transform)).toContain('scale(');
    const zoomed = await screen.evaluate((el) => (el as HTMLElement).style.transform);
    expect(zoomed).not.toContain('scale(1)');
    await touch('touchMove', [{ x: cx - 50, y: cy + 30, id: 10 }, { x: cx + 90, y: cy + 30, id: 11 }]);
    await touch('touchEnd', []);
    await expect.poll(() => screen.evaluate((el) => (el as HTMLElement).style.transform)).not.toBe(zoomed);

    // Два пальца в одну сторону — прокрутка колесом, картинка не увеличивается.
    await session.getByTestId('remote-scale').click();
    await expect.poll(() => screen.evaluate((el) => (el as HTMLElement).style.transform)).toBe('');
    const wheels = count('Wheel');
    await touch('touchStart', [{ x: cx - 30, y: cy, id: 20 }, { x: cx + 30, y: cy, id: 21 }]);
    await touch('touchMove', [{ x: cx - 30, y: cy - 20, id: 20 }, { x: cx + 30, y: cy - 20, id: 21 }]);
    await touch('touchMove', [{ x: cx - 30, y: cy - 60, id: 20 }, { x: cx + 30, y: cy - 60, id: 21 }]);
    await touch('touchEnd', []);
    await expect.poll(() => count('Wheel')).toBeGreaterThan(wheels);
    expect(await screen.evaluate((el) => (el as HTMLElement).style.transform)).toBe('');

    // Экономный режим: картинка приходит уменьшенной и возвращается обратно.
    const full = await screen.getAttribute('width');
    await session.getByTestId('remote-eco').click();
    await expect(session.getByTestId('remote-eco')).toHaveAttribute('aria-pressed', 'true');
    await session.getByTestId('remote-eco').click();
    await expect(screen).toHaveAttribute('width', full!);

    // «Настоящий размер» на телефоне — увеличение: картинку можно двигать пальцем, мышь не тащится.
    const scale = session.getByTestId('remote-scale');
    // Картинка уже увеличена двумя пальцами: сначала вернуть по размеру окна.
    if ((await scale.textContent()) === 'По размеру окна') await scale.click();
    await expect(scale).toHaveText('Настоящий размер');
    await scale.click();
    await expect(scale).toHaveText('По размеру окна');
    await expect(screen).toHaveAttribute('style', /scale\(/);
    const before = await screen.getAttribute('style');
    const pressed = count('"left"');
    await touch('touchStart', [{ x: cx, y: cy, id: 7 }]);
    await touch('touchMove', [{ x: cx + 60, y: cy + 10, id: 7 }]);
    await touch('touchEnd', []);
    await expect(screen).not.toHaveAttribute('style', before!);
    expect(count('"left"')).toBe(pressed);

    // Долгое нажатие и движение тащит левой кнопкой даже на увеличенной картинке, без правого щелчка.
    const zoomedStyle = await screen.getAttribute('style');
    const rights = count('"right"');
    await touch('touchStart', [{ x: cx, y: cy, id: 12 }]);
    await expect(session.getByTestId('remote-held')).toBeVisible();
    await touch('touchMove', [{ x: cx + 60, y: cy + 10, id: 12 }]);
    await touch('touchEnd', []);
    await expect.poll(() => count('"left"')).toBeGreaterThanOrEqual(pressed + 2);
    await expect(session.getByTestId('remote-held')).toHaveCount(0);
    expect(count('"right"')).toBe(rights);
    expect(await screen.getAttribute('style')).toBe(zoomedStyle);

    // «Назад» телефона (приложение шлёт искусственный Escape, браузер — возврат по истории) переспрашивает.
    await page.evaluate(() => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
    await expect(session.getByTestId('remote-leave')).toBeVisible();
    await page.evaluate(() => window.history.back());
    await expect(session.getByTestId('remote-leave')).toHaveCount(0);
    // Приложение вернуло историю на прежнее место: сеанс и раздел остались.
    await expect.poll(() => page.evaluate(() => window.history.state?.ms?.depth)).toBe(1);
    await page.evaluate(() => window.history.back());
    await expect(session.getByTestId('remote-leave')).toBeVisible();
    await session.getByTestId('remote-stay').click();

    await scale.click();
    await expect(scale).toHaveText('Настоящий размер');
    await scale.click();
    const area = (await session.getByTestId('remote-area').boundingBox())!;
    const top = area.y + 10;
    await touch('touchStart', [{ x: area.x + 20, y: top, id: 8 }, { x: area.x + area.width - 20, y: top, id: 9 }]);
    await touch('touchMove', [{ x: cx - 5, y: top, id: 8 }, { x: cx + 5, y: top, id: 9 }]);
    await touch('touchEnd', []);
    await expect(scale).toHaveText('Настоящий размер');

    // Экранная клавиатура: текст уходит как набран, раскладка компьютера не влияет.
    await session.getByTestId('remote-keyboard').click();
    const keys = session.getByTestId('remote-keyboard-input');
    await expect(keys).toBeVisible();
    await keys.fill('Жи!');
    // Коды UTF-16: «Ж», «и», «!».
    await expect.poll(() => input()).toContain('"unit":1046');
    expect(input()).toContain('"unit":1080');
    expect(input()).toContain('"unit":33');
    await session.getByTestId('remote-enter').click();
    await expect.poll(() => input()).toContain('"scan":28');
    await expect(keys).toHaveValue('');
    await session.getByTestId('remote-esc').click();
    await expect.poll(() => input()).toContain('"scan":1');
    await session.getByTestId('remote-tab').click();
    await expect.poll(() => input()).toContain('"scan":15');

    // Ctrl залипает по нажатию и отпускается при сворачивании (blur), а не остаётся зажатым.
    await session.getByTestId('remote-ctrl').click();
    await expect(session.getByTestId('remote-ctrl')).toHaveAttribute('aria-pressed', 'true');
    await expect.poll(() => input()).toContain('"scan":29');
    await page.evaluate(() => window.dispatchEvent(new Event('blur')));
    await expect(session.getByTestId('remote-ctrl')).toHaveAttribute('aria-pressed', 'false');
    await expect
      .poll(() => input().split('\n').filter((l) => l.includes('"scan":29')).pop() || '')
      .toContain('"down":false');

    // «Отключиться» видно всегда (шапка на месте при прокрутке и без неё).
    await page.evaluate(() => window.scrollTo(0, 500));
    await expect(session.getByTestId('remote-disconnect')).toBeVisible();
    const off = await session.getByTestId('remote-disconnect').boundingBox();
    expect(off && off.y >= 0 && off.y + off.height <= 844).toBeTruthy();
    await session.getByTestId('remote-disconnect').click();
    await session.getByTestId('remote-leave-ok').click();
    await expect(session).toHaveCount(0);
  } finally {
    if (context) await context.close();
    stop(mine);
    stop(home);
  }
});

test('телефон как управляемый: подтверждение на нём, касания и кнопки, два отказа — пауза', async ({ browser }) => {
  test.setTimeout(120_000);
  let mine: Node | undefined;
  let phone: Node | undefined;
  const contexts: { close: () => Promise<void> }[] = [];
  try {
    mine = await start('Ноутбук', 3977);
    phone = await start('Телефон мамы', 3978, true);
    await mine.call('/api/network/create', { name: 'Дом' });
    const invite = await mine.call('/api/network/invite', {});
    const code = invite.invite_code;
    const first = await phone.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const id = (await phone.call('/api/status')).identity.device_id;
      await mine.call(`/api/devices/${id}/approve`, {});
      await phone.call('/api/network/join', { invite_code: code });
    }

    // Настройки на телефоне: свои слова, чего не хватает и что не получится.
    const hostContext = await browser.newContext({ viewport: { width: 390, height: 844 } });
    contexts.push(hostContext);
    let inputOff = true;
    await hostContext.route('**/api/remote/status', async (route) => {
      const response = await route.fetch();
      const status = await response.json();
      await route.fulfill({ response, json: { ...status, phone: { missing: inputOff ? 'remote_input_off' : null } } });
    });
    await hostContext.addInitScript(() => {
      const opened: string[] = ((window as any).__opened = []);
      (window as any).__dppRemote = {
        openAccessibility: () => opened.push('accessibility'),
        openNotifications: () => opened.push('notifications'),
        openAppInfo: () => opened.push('info'),
      };
    });
    const host = await hostContext.newPage();
    await open(host, phone);
    await host.getByRole('button', { name: 'Настройки' }).first().click();
    await host.getByRole('button', { name: /Безопасность/ }).first().click();
    await openBlock(host, 'sec-remote-accordion');
    const panel = host.getByTestId('remote-panel');
    await expect(panel).toContainText('Разрешить управление этим телефоном');
    await expect(panel.getByTestId('remote-input-off')).toContainText('ограниченн');
    await panel.getByRole('button', { name: 'Открыть специальные возможности' }).click();
    expect(await host.evaluate(() => (window as any).__opened)).toEqual(['accessibility']);
    await expect(panel.getByTestId('remote-phone-limits')).toContainText('чёрными');
    expect(await noSideScroll(host)).toBeLessThanOrEqual(0);
    inputOff = false;
    await panel.getByTestId('remote-enabled').click();
    await panel.getByTestId('remote-new-password').fill(PASSWORD);
    await panel.getByTestId('remote-repeat-password').fill(PASSWORD);
    await panel.getByTestId('remote-save').click();
    await expect(panel.getByTestId('remote-enabled')).toBeChecked();
    await expect(panel.getByTestId('remote-input-off')).toHaveCount(0, { timeout: 10_000 });

    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    contexts.push(context);
    const page = await context.newPage();
    await open(page, mine);
    await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
    const dialog = page.getByTestId('remote-connect');
    const session = page.getByTestId('remote-session');
    const connect = async () => {
      await page.getByTestId('remote-open').click();
      await dialog.getByTestId('remote-password').fill(PASSWORD);
      await dialog.getByTestId('remote-connect-ok').click();
    };

    await connect();
    await expect(session.getByTestId('remote-waiting')).toContainText('Подтвердите на телефоне');
    await expect(panel.getByTestId('remote-session-now')).toContainText('ждёт вашего подтверждения', { timeout: 10_000 });
    const screen = session.getByTestId('remote-screen');
    // До согласия нет ни кадров, ни ввода.
    await session.getByTestId('remote-home').click();
    await page.waitForTimeout(1200);
    await expect(screen).toHaveAttribute('width', '0');
    expect(phone.input()).toBe('');

    phone.answer('allow');
    await expect(screen).toHaveAttribute('width', '360', { timeout: 10_000 });
    await expect(session.getByTestId('remote-waiting')).toHaveCount(0);
    await expect(session.getByTestId('remote-phone-note')).toContainText('поля паролей');
    for (const id of ['remote-win', 'remote-alt-tab', 'remote-ctrl', 'remote-alt', 'remote-tab']) {
      await expect(session.getByTestId(id), id).toHaveCount(0);
    }

    await screen.click();
    await expect.poll(() => phone!.input()).toContain('"c":"stroke"');
    // Физическая клавиатура компьютера печатает знаками.
    await page.keyboard.press('KeyQ');
    await expect.poll(() => phone!.input()).toContain('"text":"q"');
    for (const [id, key] of [['remote-back', 'back'], ['remote-home', 'home'], ['remote-recents', 'recents'], ['remote-backspace', 'backspace']]) {
      await session.getByTestId(id).click();
      await expect.poll(() => phone!.input(), id).toContain(`"key":"${key}"`);
    }

    // «Отключить» на телефоне.
    phone.answer('stop');
    await expect(page.getByTestId('remote-ended')).toContainText('Сеанс завершён', { timeout: 10_000 });
    await page.getByTestId('remote-ended').getByRole('button', { name: 'Закрыть' }).click();

    for (let i = 0; i < 2; i += 1) {
      await connect();
      await expect(session.getByTestId('remote-waiting')).toBeVisible();
      phone.answer('deny');
      await expect(page.getByTestId('remote-ended')).toContainText('не разрешили', { timeout: 10_000 });
      await page.getByTestId('remote-ended').getByRole('button', { name: 'Закрыть' }).click();
    }
    await connect();
    await expect(dialog.getByTestId('remote-connect-problem')).toContainText('дважды не разрешили');
    await expect(dialog.getByTestId('remote-connect-ok')).toBeDisabled();
    await expect(panel.getByTestId('remote-journal')).toContainText('отклонили на телефоне', { timeout: 10_000 });
  } finally {
    for (const c of contexts) await c.close();
    stop(mine);
    stop(phone);
  }
});
