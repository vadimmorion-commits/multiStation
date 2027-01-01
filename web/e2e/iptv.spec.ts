import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import http from 'node:http';
import { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test, expect, Page } from '@playwright/test';
import { STATE } from './global-setup';

// IPTV по своему плейлисту: поток настоящий (ffmpeg готовит образец), сервер — локальный. Локальные адреса узел
// пускает только в проверочной сборке с DPP_IPTV_ALLOW_LOCAL (см. global-setup). Нужны Edge (H.264) и ffmpeg.

test.use({ channel: 'msedge' });
test.describe.configure({ mode: 'serial' });
test.setTimeout(90_000);

let dir = '';
let server: http.Server;
let base = '';

test.beforeAll(async () => {
  dir = mkdtempSync(path.join(tmpdir(), 'dpp-iptv-'));
  const source = ['-f', 'lavfi', '-i', 'testsrc=size=320x240:rate=25', '-f', 'lavfi', '-i', 'sine=frequency=440', '-t', '40',
    '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-g', '50', '-c:a', 'aac'];
  execFileSync('ffmpeg', ['-v', 'error', ...source, '-f', 'mpegts', path.join(dir, 'raw.ts')]);
  execFileSync('ffmpeg', ['-v', 'error', ...source, '-f', 'hls', '-hls_time', '2', '-hls_playlist_type', 'vod',
    '-hls_segment_filename', path.join(dir, 'seg%d.ts'), path.join(dir, 'live.m3u8')]);
  // DASH: список частей и сами части рядом, имена частей составляются по шаблону.
  execFileSync('ffmpeg', ['-v', 'error', ...source, '-f', 'dash', '-seg_duration', '2', 'dash.mpd'], { cwd: dir });
  // Старое кодирование MPEG-2: браузер его картинку не разбирает.
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc=size=320x240:rate=25', '-f', 'lavfi', '-i', 'sine', '-t', '40',
    '-c:v', 'mpeg2video', '-c:a', 'mp2', '-f', 'mpegts', path.join(dir, 'old.ts')]);
  // «Фильм» на 11 минут: крошечная картинка, чтобы не тратить время.
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'color=c=blue:size=64x48:rate=5', '-t', '660',
    '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', path.join(dir, 'film.mp4')]);
  server = http.createServer((req, res) => {
    const name = (req.url ?? '').split('?')[0].slice(1);
    if (name === 'list.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end([
        '#EXTM3U',
        '#EXTINF:-1 group-title="Спорт",Футбол', `${base}/gone.m3u8`,
        '#EXTINF:-1 group-title="Спорт",Футбол', `${base}/live.m3u8`,
        '#EXTINF:-1 group-title="Кино",Старое кино', `${base}/raw.ts`,
        '#EXTINF:-1 group-title="Кино",Выключенный', `${base}/gone.ts`,
        '',
      ].join('\n'));
      return;
    }
    if (name === 'dash.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end(['#EXTM3U', '#EXTINF:-1,Канал DASH', `${base}/dash.mpd`, ''].join('\n'));
      return;
    }
    if (name === 'films.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end(['#EXTM3U', '#EXTINF:-1 group-title="Кино",Долгий фильм', `${base}/film.mp4`, ''].join('\n'));
      return;
    }
    if (name === 'old.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end(['#EXTM3U', '#EXTINF:-1,Старый формат', `${base}/old.ts`, ''].join('\n'));
      return;
    }
    const file = path.join(dir, name);
    if (!/^[\w.-]+$/.test(name) || !existsSync(file)) {
      res.writeHead(404);
      res.end();
      return;
    }
    // Фильм перематывают: серверу нужны куски по запросу.
    const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
    if (range && name.endsWith('.mp4')) {
      const body = readFileSync(file);
      const from = Number(range[1]);
      const to = range[2] ? Number(range[2]) : body.length - 1;
      res.writeHead(206, { 'content-type': 'video/mp4', 'accept-ranges': 'bytes', 'content-range': `bytes ${from}-${to}/${body.length}` });
      res.end(body.subarray(from, to + 1));
      return;
    }
    res.writeHead(200, { 'content-type': name.endsWith('.ts') ? 'video/mp2t' : name.endsWith('.mp4') || name.endsWith('.m4s') ? 'video/mp4' : name.endsWith('.mpd') ? 'application/dash+xml' : 'application/vnd.apple.mpegurl' });
    res.end(readFileSync(file));
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

test.afterAll(() => {
  server?.close();
  rmSync(dir, { recursive: true, force: true });
});

async function cinema(page: Page) {
  await page.setViewportSize({ width: 1280, height: 850 });
  // После reload() страница уже открыта: повторный goto перезапускал приложение второй раз и зря съедал время.
  const origin = new URL(process.env.DPP_URL!).origin;
  if (new URL(page.url()).origin !== origin) await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
  await page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name: 'Кинотеатр' }).first().click();
  // У ребёнка вкладок нет: сразу каналы.
  await expect(page.getByTestId('cinema')).toBeVisible();
  if (await page.getByTestId('cinema-tv').count()) await page.getByTestId('cinema-tv').click();
}

const panel = (page: Page) => page.getByTestId('iptv');
const channel = (page: Page, name: string) => panel(page).getByTestId('iptv-channel').filter({ hasText: name });
const player = (page: Page) => page.getByTestId('iptv-player');
const played = (page: Page) => player(page).locator('video').evaluate((v: HTMLVideoElement) => v.currentTime);

const api = (page: Page, url: string, method = 'GET', body?: unknown) =>
  page.evaluate(
    async ({ url, method, body }) => {
      const r = await fetch(url, { method, headers: { 'content-type': 'application/json' }, body: body ? JSON.stringify(body) : undefined });
      return { status: r.status, text: await r.text() };
    },
    { url, method, body },
  );

async function clear(page: Page) {
  const { playlists } = JSON.parse((await api(page, '/api/iptv/playlists')).text);
  for (const p of playlists) await api(page, `/api/iptv/playlists/${p.id}`, 'DELETE');
}

test('плейлист по адресу: группы, поиск, избранное, переход на другой адрес, MPEG-TS, неотвечающий канал', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(e.message));
  page.on('console', (m) => m.text().includes('Content Security Policy') && problems.push(m.text()));
  await cinema(page);
  await clear(page);
  await page.getByTestId('iptv-add-open').click();
  await page.getByTestId('iptv-add').getByLabel('Адрес плейлиста').fill(`${base}/list.m3u`);
  await page.getByTestId('iptv-add').getByRole('button', { name: 'Добавить' }).click();
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(3);
  await expect(channel(page, 'Футбол')).toContainText('адресов: 2');

  await panel(page).getByLabel('Группа').click();
  await page.getByRole('option', { name: /Кино/ }).click();
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(2);
  await panel(page).getByLabel('Группа').click();
  await page.getByRole('option', { name: /Все группы/ }).click();
  await panel(page).getByLabel('Найти канал').fill('ФУТ');
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(1);
  await panel(page).getByLabel('Найти канал').fill('');
  await panel(page).getByRole('button', { name: 'Избранный: Футбол' }).click();
  await panel(page).getByLabel('Только избранные').check();
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(1);
  await panel(page).getByLabel('Только избранные').uncheck();

  // Первый адрес не отвечает — играет второй.
  await channel(page, 'Футбол').getByRole('button', { name: 'Смотреть: Футбол' }).click();
  await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  await expect.poll(() => played(page)).toBeGreaterThan(1);
  await expect(player(page)).toContainText('адрес 2 из 2');

  await channel(page, 'Старое кино').getByRole('button', { name: 'Смотреть: Старое кино' }).click();
  await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  await expect.poll(() => played(page)).toBeGreaterThan(1);

  await channel(page, 'Выключенный').getByRole('button', { name: 'Смотреть: Выключенный' }).click();
  await expect(page.getByTestId('iptv-failed')).toBeVisible();
  await expect(channel(page, 'Выключенный')).toContainText('не отвечает');

  // Подделанная ссылка не открывается: узел не становится открытым прокси.
  const u = Buffer.from('http://example.com/').toString('base64url');
  expect((await api(page, `/api/iptv/hop/1?u=${u}&s=AAAA`)).status).toBe(403);
  expect(problems).toEqual([]);
});

test('детский профиль: только отмеченные каналы, чужих нет и по прямому запросу; большой плейлист', async ({ page }) => {
  await cinema(page);
  const ids: Record<string, number> = {};
  for (const c of JSON.parse((await api(page, '/api/iptv/channels')).text).channels) ids[c.name] = c.id;
  const set = (role: string) =>
    page.evaluate(async (role) => {
      const post = (path: string, method: string, body: unknown) =>
        fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
      await post('/api/parent/password', 'POST', { password: 'parent-pass' });
      await post('/api/parent/unlock', 'POST', { password: 'parent-pass' });
      return (await post('/api/roles/policy', 'PUT', { role })).status;
    }, role);
  try {
    expect(await set('child')).toBe(200);
    await page.reload();
    await cinema(page);
    await expect(page.getByTestId('child-notice-cinema')).toBeVisible();
    expect(await set('adult')).toBe(200);
    await page.reload();
    await cinema(page);
    await channel(page, 'Футбол').getByLabel('детям').click();
    await expect(channel(page, 'Футбол').getByLabel('детям')).toBeChecked();
    expect(await set('child')).toBe(200);
    await page.reload();
    await cinema(page);
    await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(1);
    await expect(page.getByTestId('iptv-add-open')).toHaveCount(0);
    expect((await api(page, `/api/iptv/channels/${ids['Старое кино']}/sources`)).status).toBe(404);
    expect((await api(page, '/api/iptv/playlists')).status).toBe(403);
    expect((await api(page, '/api/iptv/playlists', 'POST', { url: `${base}/list.m3u` })).status).toBe(403);
    expect((await api(page, `/api/iptv/channels/${ids['Старое кино']}`, 'PUT', { child_allowed: true })).status).toBe(403);
    expect((await api(page, `/api/iptv/channels/${ids['Футбол']}/address`)).status).toBe(403);
    await channel(page, 'Футбол').getByRole('button', { name: 'Смотреть: Футбол' }).click();
    await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  } finally {
    await set('adult');
  }
  await page.reload();
  await cinema(page);
  await clear(page);
  const big = ['#EXTM3U', ...Array.from({ length: 40_000 }, (_, i) => `#EXTINF:-1 group-title="Г${i % 50}",Канал ${i}\nhttp://example.com/${i}`)].join('\n');
  expect((await api(page, '/api/iptv/playlists', 'POST', { name: 'Большой', content: big })).status).toBe(200);
  const started = Date.now();
  await page.reload();
  await cinema(page);
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(200);
  await panel(page).getByLabel('Найти канал').fill('Канал 39999');
  await expect(panel(page).getByTestId('iptv-channel')).toHaveCount(1);
  expect(Date.now() - started).toBeLessThan(15_000);
  await clear(page);
});

test('плейлист из файла выбирается кнопкой', async ({ page }) => {
  await cinema(page);
  await clear(page);
  await page.getByTestId('iptv-add-open').click();
  const form = page.getByTestId('iptv-add');
  const chooser = page.waitForEvent('filechooser');
  await form.getByRole('button', { name: 'Выбрать файл…' }).click();
  await (await chooser).setFiles({ name: 'мой.m3u', mimeType: 'audio/x-mpegurl', buffer: Buffer.from(`#EXTM3U\n#EXTINF:-1,Из файла\n${base}/film.mp4\n`) });
  await expect(form).toContainText('мой.m3u');
  await form.getByRole('button', { name: 'Добавить' }).click();
  await expect(channel(page, 'Из файла')).toBeVisible();
});

test('фильм продолжается с того же места, «С начала» — сначала', async ({ page }) => {
  await cinema(page);
  await clear(page);
  await page.getByTestId('iptv-add-open').click();
  await page.getByTestId('iptv-add').getByLabel('Адрес плейлиста').fill(`${base}/films.m3u`);
  await page.getByTestId('iptv-add').getByRole('button', { name: 'Добавить' }).click();
  const watch = () => channel(page, 'Долгий фильм').getByRole('button', { name: 'Смотреть: Долгий фильм' }).click();
  const video = player(page).locator('video');
  await watch();
  await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  await video.evaluate((v: HTMLVideoElement) => (v.currentTime = 300));
  await expect.poll(() => page.evaluate(() => JSON.parse(localStorage.getItem('multistation_tv_places') || '{}')['Долгий фильм'] ?? 0)).toBeGreaterThanOrEqual(300);
  await player(page).getByRole('button', { name: 'Закрыть плеер' }).click();
  await watch();
  await expect(page.getByTestId('tv-resumed')).toContainText('Продолжаю с 0:05:', { timeout: 30_000 });
  await expect.poll(() => played(page)).toBeGreaterThanOrEqual(300);
  await page.getByTestId('tv-resumed').getByRole('button', { name: 'С начала' }).click();
  await expect.poll(() => played(page)).toBeLessThan(60);
});

test('канал в формате DASH играет: все части идут через узел', async ({ page }) => {
  const outside: string[] = [];
  const own = new URL(process.env.DPP_URL!).origin;
  page.on('request', (r) => /^https?:/.test(r.url()) && !r.url().startsWith(own) && outside.push(r.url()));
  await cinema(page);
  await clear(page);
  await page.getByTestId('iptv-add-open').click();
  await page.getByTestId('iptv-add').getByLabel('Адрес плейлиста').fill(`${base}/dash.m3u`);
  await page.getByTestId('iptv-add').getByRole('button', { name: 'Добавить' }).click();
  await channel(page, 'Канал DASH').getByRole('button', { name: 'Смотреть: Канал DASH' }).click();
  await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  await expect.poll(() => played(page), { timeout: 30_000 }).toBeGreaterThan(3);
  expect(outside).toEqual([]);
});

test('картинку, которую окно не разбирает, показывает конвертер', async ({ page }) => {
  test.setTimeout(150_000);
  // Вместо скачивания кладём свой FFmpeg туда же, куда встаёт скачанный.
  const { dataDir } = JSON.parse(readFileSync(STATE, 'utf8'));
  const folder = path.join(dataDir, 'addons', 'ffmpeg');
  mkdirSync(folder, { recursive: true });
  const found = execFileSync(process.platform === 'win32' ? 'where' : 'which', ['ffmpeg']).toString().split(/\r?\n/)[0];
  copyFileSync(found, path.join(folder, 'ffmpeg.exe'));
  try {
    await cinema(page);
    await clear(page);
    await page.getByTestId('iptv-add-open').click();
    await page.getByTestId('iptv-add').getByLabel('Адрес плейлиста').fill(`${base}/old.m3u`);
    await page.getByTestId('iptv-add').getByRole('button', { name: 'Добавить' }).click();
    await channel(page, 'Старый формат').getByRole('button', { name: 'Смотреть: Старый формат' }).click();
    await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 60_000 });
    await expect.poll(() => played(page), { timeout: 45_000 }).toBeGreaterThan(1);
    await expect.poll(() => player(page).locator('video').evaluate((v: HTMLVideoElement) => v.videoWidth)).toBeGreaterThan(0);
  } finally {
    // Другим проверкам чужие каналы мешают.
    // Закрытый плеер должен закрыть и конвертер: иначе его файл не удалить.
    await page.reload();
    await clear(page);
    // Пока FFmpeg жив, узел удалить его не может.
    await expect.poll(() => page.evaluate(async () => (await fetch('/api/converter', { method: 'DELETE' })).status), { timeout: 20_000 }).toBe(200);
  }
});

test('списки выгружаются в файл и загружаются из файла', async ({ page }) => {
  await cinema(page);
  await clear(page);
  await api(page, '/api/iptv/playlists', 'POST', { name: 'Дом', content: `#EXTM3U\n#EXTINF:-1,Первый\n${base}/live.m3u8\n` });
  await page.reload();
  await cinema(page);
  const [download] = await Promise.all([page.waitForEvent('download'), panel(page).getByTestId('iptv-export-iptv').click()]);
  expect(download.suggestedFilename()).toBe('multistation-iptv.json');
  const file = path.join(dir, 'export.json');
  await download.saveAs(file);
  await clear(page);
  await panel(page).getByTestId('iptv-import-file').setInputFiles(file);
  await expect(channel(page, 'Первый')).toBeVisible();
  // Обычный M3U сюда не годится: программа говорит, куда его нести.
  await panel(page).getByTestId('iptv-import-file').setInputFiles({ name: 'x.json', mimeType: 'application/json', buffer: Buffer.from('#EXTM3U') });
  await expect(panel(page).getByTestId('iptv-share-note')).toContainText('Добавить плейлист');
  await page.setViewportSize({ width: 390, height: 780 });
  await panel(page).getByTestId('iptv-share').scrollIntoViewIfNeeded();
  await page.screenshot({ path: process.env.SHARE_SHOT ?? path.join(dir, 'share.png') });
  await clear(page);
});
