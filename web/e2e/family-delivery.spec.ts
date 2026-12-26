import { test, expect } from '@playwright/test';
import { spawn, ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

const EXE = process.env.DPP_EXE || path.resolve(process.cwd(), '../target/release/dpp.exe');

/** Отдельный узел этого теста: общий узел остальных тестов в чужую семью не попадает. */
async function start(name: string, port: number) {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-pair-'));
  const child = spawn(
    EXE,
    ['serve', '--data-dir', dataDir, '--port', String(port), '--peer-port', String(port + 100), '--name', name, '--advertise-url', `http://127.0.0.1:${port + 100}`],
    { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: dataDir } },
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

function stop(n?: { child: ChildProcess; dataDir: string }) {
  if (!n) return;
  n.child.kill();
  setTimeout(() => rmSync(n.dataDir, { recursive: true, force: true }), 500);
}

test('чат конкретному устройству: выбор адресата, доставка сразу, связь показана верно', async ({ page }) => {
  let pc: Awaited<ReturnType<typeof start>> | undefined;
  let phone: Awaited<ReturnType<typeof start>> | undefined;
  try {
    pc = await start('Компьютер', 3961);
    phone = await start('Телефон', 3962);
    await pc.call('/api/network/create', { name: 'Пара' });
    const invite = await pc.call('/api/network/invite', {});
    const code = invite.invite_code;
    const first = await phone.call('/api/network/join', { invite_code: code });
    if (!first.joined) {
      const phoneId = (await phone.call('/api/status')).identity.device_id;
      await pc.call(`/api/devices/${phoneId}/approve`, {});
      await phone.call('/api/network/join', { invite_code: code });
    }

    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto(pc.url);
    await page.getByRole('button', { name: 'Чаты и звонки' }).first().click();
    await page.getByRole('button', { name: /Новый чат/ }).first().click();
    await page.getByTestId('chat-new-to').getByLabel('Телефон').check();
    await page.getByRole('button', { name: 'Создать', exact: true }).click();
    const text = `Куку ${Date.now()}`;
    await page.locator('textarea').fill(text);
    const sent = Date.now();
    await page.getByRole('button', { name: 'Отправить' }).click();

    await expect
      .poll(
        async () => {
          const chats = (await phone!.call('/api/chats')).chats;
          return chats.find((c: any) => c.last_body === text)?.title;
        },
        { timeout: 8000, intervals: [200] },
      )
      .toBe('Компьютер');
    expect(Date.now() - sent).toBeLessThan(8000);
    await expect(page.getByTestId('chat-header-sub')).toContainText('1 из 1', { timeout: 15_000 });
    await expect(page.getByText('Нет связи с другими устройствами')).toHaveCount(0);
  } finally {
    stop(pc);
    stop(phone);
  }
});
