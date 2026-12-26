import { expect, test } from '@playwright/test';
import { createHmac } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { STATE } from './global-setup';

const PASSWORD = 'e2e-lock-password';

function base32(text: string): Buffer {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = '';
  for (const c of text) bits += alphabet.indexOf(c).toString(2).padStart(5, '0');
  return Buffer.from((bits.match(/.{8}/g) || []).map((b) => parseInt(b, 2)));
}

function totp(secret: string): string {
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000)));
  const h = createHmac('sha1', base32(secret)).update(counter).digest();
  const o = h[h.length - 1] & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}

test('пароль и 2FA: перезагрузка показывает экран входа, после входа программа открывается', async ({ page }) => {
  const { url } = JSON.parse(readFileSync(STATE, 'utf8'));
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  const call = (path: string, body: unknown) =>
    page.evaluate(
      async ([p, b]) => {
        const r = await fetch(p as string, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(b) });
        return { status: r.status, body: await r.json() };
      },
      [path, body] as const,
    );
  expect((await call('/api/security/password', { new_password: PASSWORD })).status).toBe(200);
  const setup = await call('/api/security/totp/setup', { password: PASSWORD });
  const enabled = await call('/api/security/totp/enable', { code: totp(setup.body.secret) });
  expect(enabled.status).toBe(200);
  const codes: string[] = enabled.body.recovery_codes;
  try {
    await call('/api/security/lock', {});
    await page.reload();
    await expect(page.getByTestId('lock-screen')).toBeVisible();
    await page.getByTestId('lock-password').fill(PASSWORD);
    await page.getByTestId('lock-code').fill(codes[0]);
    await page.getByTestId('lock-unlock').click();
    await expect(page.getByTestId('lock-screen')).toBeHidden();
    // Новое окно до перезапуска программы пароль не спрашивает.
    await page.goto(url);
    await page.waitForLoadState('networkidle');
    await expect(page.getByTestId('lock-screen')).toBeHidden();
  } finally {
    // Узел общий для всех тестов: защита снимается.
    await call('/api/security/password/disable', { password: PASSWORD, recovery_code: codes[1] });
  }
});
