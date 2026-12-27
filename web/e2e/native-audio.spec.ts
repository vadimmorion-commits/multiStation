import { test, expect } from '@playwright/test';

// Тестовые записи крошечные, а мелкие звуковые файлы по умолчанию скрыты (галочка «Звуки»).
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem('multistation_show_sounds_v1', '1')));

// Свой проигрыватель на ПК: страница управляет узлом. Ответы /api/audio подменены — звука нет.
const KEY = 'multistation_dpp_settings_v1';
const item = (id: string, title: string) => ({ id, title, path: `C:/music/${title}`, kind: 'audio', size: 1000, mtime: 1_700_000_000, created_at: '2026-01-01T00:00:00Z', stream_url: `/api/media/local/${id}/stream` });

test('устройство «напрямую»: играет узел, следующий трек и пауза', async ({ page }) => {
  const plays: { media_id: string; device_id: string; exclusive: boolean }[] = [];
  let stops = 0;
  let ended = false;
  await page.route(/\/api\/media\/local(\?|$)/, (r) => r.fulfill({ json: { items: [item('mock-a', 'А.flac'), item('mock-b', 'Б.flac')], tags_pending: 0 } }));
  await page.route('**/api/audio/info', (r) => r.fulfill({ json: { supported: true, ffmpeg: false, devices: [{ id: 'dac', name: 'USB DAC', default: true }] } }));
  await page.route('**/api/audio/play', (r) => {
    plays.push(r.request().postDataJSON());
    return r.fulfill({ json: { state: 'playing', session: plays.length } });
  });
  await page.route('**/api/audio/stop', (r) => {
    stops += 1;
    return r.fulfill({ json: { state: 'idle', session: plays.length } });
  });
  await page.route('**/api/audio/status**', async (r) => {
    await new Promise((ok) => setTimeout(ok, 200));
    const state = ended && plays.length === 1 ? 'ended' : 'playing';
    await r.fulfill({ json: { state, session: plays.length, media_id: 'mock-a', position: 1, source: null, output: null, bit_perfect: false, error: '' } }).catch(() => {});
  });
  await page.addInitScript(
    ([k]) => localStorage.setItem(k, JSON.stringify({ nativeAudioDevice: 'dac', nativeAudioExclusive: true })),
    [KEY],
  );
  await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('domcontentloaded');
  await page.getByRole('button', { name: /^Медиа/ }).first().click();
  await page.getByRole('button', { name: 'Музыка', exact: true }).first().click();
  await page.getByRole('button', { name: /^(Играть|Play)$/ }).first().click();
  await expect.poll(() => plays.length).toBe(1);
  expect(plays[0]).toMatchObject({ device_id: 'dac', exclusive: true });
  expect(await page.locator('audio').first().evaluate((a: HTMLAudioElement) => a.paused)).toBe(true);
  ended = true;
  await expect.poll(() => plays.length).toBe(2);
  expect(plays[1].media_id).not.toBe(plays[0].media_id);
  const before = stops;
  await page.getByRole('button', { name: /^(Пауза|Pause)$/ }).first().click();
  await expect.poll(() => stops).toBeGreaterThan(before);
});
