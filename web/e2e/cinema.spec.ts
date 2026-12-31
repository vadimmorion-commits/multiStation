import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import http from 'node:http';
import { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test, expect, Page } from '@playwright/test';
import { STATE } from './global-setup';

// «Кинотеатр»: витрина на настоящих файлах и каналах, плеер телеканала при переходе по разделам, пульт и
// необязательный модуль внешнего движка (вместо TorrServer и Ace Stream — маленький подменный сервер).

test.use({ channel: 'msedge' });
test.describe.configure({ mode: 'serial' });
test.setTimeout(90_000);

let dir = '';
let server: http.Server;
let base = '';
let videos = '';
const asked: string[] = [];
const HASH = '0123456789abcdef0123456789abcdef01234567';

function serve(req: http.IncomingMessage, res: http.ServerResponse, file: string, type: string) {
  const body = readFileSync(file);
  const range = /bytes=(\d+)-(\d*)/.exec(req.headers.range ?? '');
  if (!range) {
    res.writeHead(200, { 'content-type': type, 'content-length': body.length, 'accept-ranges': 'bytes' });
    res.end(body);
    return;
  }
  const from = Number(range[1]);
  const to = range[2] ? Number(range[2]) : body.length - 1;
  res.writeHead(206, { 'content-type': type, 'content-length': to - from + 1, 'content-range': `bytes ${from}-${to}/${body.length}`, 'accept-ranges': 'bytes' });
  res.end(body.subarray(from, to + 1));
}

test.beforeAll(async () => {
  dir = mkdtempSync(path.join(tmpdir(), 'dpp-cinema-'));
  const source = ['-f', 'lavfi', '-i', 'testsrc=size=320x240:rate=25', '-f', 'lavfi', '-i', 'sine=frequency=440', '-t', '60',
    '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-g', '50', '-c:a', 'aac'];
  execFileSync('ffmpeg', ['-v', 'error', ...source, '-f', 'mpegts', path.join(dir, 'raw.ts')]);
  execFileSync('ffmpeg', ['-v', 'error', ...source, '-movflags', '+faststart', path.join(dir, 'film.mp4')]);
  // Видео для витрины кладутся в проверочную папку поиска и убираются после.
  const { dataDir } = JSON.parse(readFileSync(STATE, 'utf8'));
  videos = path.join(dataDir, 'scan', 'Videos', 'Поход');
  mkdirSync(videos, { recursive: true });
  for (const name of ['Перевал.mp4', 'Озеро.mp4']) execFileSync('ffmpeg', ['-v', 'error', '-i', path.join(dir, 'film.mp4'), '-c', 'copy', path.join(videos, name)]);

  server = http.createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://x');
    asked.push(`${req.method} ${url.pathname}${url.search}`);
    const json = (body: unknown) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(body));
    };
    if (url.pathname === '/list.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end(['#EXTM3U', '#EXTINF:-1 group-title="Природа",Горы', `${base}/raw.ts?a`, '#EXTINF:-1 group-title="Природа",Море', `${base}/raw.ts?b`, ''].join('\n'));
      return;
    }
    if (url.pathname === '/ace.m3u') {
      res.writeHead(200, { 'content-type': 'audio/x-mpegurl' });
      res.end(['#EXTM3U', '#EXTINF:-1 group-title="Спорт",Эфир Ace', `acestream://${HASH}`, ''].join('\n'));
      return;
    }
    // TorrServer
    if (url.pathname === '/echo') return res.end('MatriX.test');
    if (url.pathname === '/torrents') {
      let body = '';
      req.on('data', (d) => (body += d));
      req.on('end', () => {
        const { action } = JSON.parse(body);
        const files = [{ id: 1, path: 'Набор/фильм.mp4', length: 1000 }, { id: 2, path: 'Набор/описание.txt', length: 5 }];
        // Как настоящий: сразу после добавления файлов ещё нет.
        json({ hash: HASH, title: 'Мой набор', file_stats: action === 'get' ? files : [] });
      });
      return;
    }
    if (url.pathname === '/stream') return serve(req, res, path.join(dir, 'film.mp4'), 'video/mp4');
    // Ace Stream
    if (url.pathname === '/webui/api/service') return json({ result: { version: '3.test' }, error: null });
    if (url.pathname === '/ace/manifest.m3u8')
      return json({ response: { playback_url: 'http://elsewhere.invalid/ace/m/1.m3u8', command_url: `${base}/ace/cmd/1` }, error: null });
    // Как настоящий: куски названы адресом самого движка.
    if (url.pathname === '/ace/m/1.m3u8') {
      res.writeHead(200, { 'content-type': 'application/vnd.apple.mpegurl' });
      return res.end('#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:60\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:60.0,\nhttp://127.0.0.1:1/ace/c/x/0.ts\n');
    }
    if (url.pathname === '/ace/c/x/0.ts' || url.pathname === '/raw.ts') return serve(req, res, path.join(dir, 'raw.ts'), 'video/mp2t');
    if (url.pathname === '/ace/cmd/1') return json({ response: 'ok' });
    const file = path.join(dir, url.pathname.slice(1));
    if (!/^\/[\w.]+$/.test(url.pathname) || !existsSync(file)) {
      res.writeHead(404);
      return res.end();
    }
    serve(req, res, file, 'video/mp2t');
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

test.afterAll(() => {
  server?.closeAllConnections();
  server?.close();
  rmSync(videos, { recursive: true, force: true });
  rmSync(dir, { recursive: true, force: true });
});

const nav = (page: Page, name: string) => page.locator('nav[aria-label="Primary"]:visible').getByRole('button', { name }).first();

async function open(page: Page) {
  await page.setViewportSize({ width: 1280, height: 850 });
  const origin = new URL(process.env.DPP_URL!).origin;
  if (new URL(page.url()).origin !== origin) await page.goto(process.env.DPP_URL!);
  await page.waitForLoadState('networkidle');
}

async function cinema(page: Page) {
  await open(page);
  await nav(page, 'Кинотеатр').click();
}

const api = (page: Page, url: string, method = 'GET', body?: unknown) =>
  page.evaluate(
    async ({ url, method, body }) => {
      const r = await fetch(url, { method, headers: { 'content-type': 'application/json' }, body: body ? JSON.stringify(body) : undefined });
      return { status: r.status, text: await r.text() };
    },
    { url, method, body },
  );

const tab = (page: Page, id: 'video' | 'tv' | 'torrent' | 'sources') => page.getByTestId(id === 'tv' ? 'cinema-tv' : `cinema-tab-${id}`).click();

const player = (page: Page) => page.getByTestId('iptv-player');
const video = (page: Page) => player(page).locator('video');
const played = (page: Page) => video(page).evaluate((v: HTMLVideoElement) => v.currentTime);

test('телеканал играет дальше в углу при переходе по разделам; «Недавние», пульт, карточка видео', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(e.message));
  await open(page);
  for (const p of JSON.parse((await api(page, '/api/iptv/playlists')).text).playlists) await api(page, `/api/iptv/playlists/${p.id}`, 'DELETE');
  expect((await api(page, '/api/iptv/playlists', 'POST', { url: `${base}/list.m3u` })).status).toBe(200);
  await api(page, '/api/media/local/scan', 'POST', {});
  await expect.poll(async () => (await api(page, '/api/media/local')).text).toContain('Перевал');
  await page.reload();
  await cinema(page);

  await tab(page, 'video');
  await expect(page.getByTestId('shelf-new').getByTestId('cinema-video').first()).toBeVisible();
  await tab(page, 'tv');
  await page.getByTestId('iptv').getByRole('button', { name: 'Смотреть: Горы' }).click();
  await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
  await expect(player(page)).toHaveAttribute('data-mini', 'false');
  await expect(page.getByTestId('shelf-continue').getByRole('button', { name: 'Смотреть: Горы' })).toBeVisible();
  await video(page).evaluate((v: HTMLVideoElement & { mark?: number }) => (v.mark = 1));

  await nav(page, 'Обзор').click();
  await expect(page.getByTestId('tv-dock')).toBeVisible();
  await expect(player(page)).toHaveAttribute('data-mini', 'true');
  const at = await played(page);
  await expect.poll(() => played(page), { timeout: 20_000 }).toBeGreaterThan(at + 2);
  // Тот же самый элемент: поток не открывался заново.
  expect(await video(page).evaluate((v: HTMLVideoElement & { mark?: number }) => v.mark)).toBe(1);

  await page.getByTestId('tv-expand').click();
  await expect(player(page)).toHaveAttribute('data-mini', 'false');
  await expect(page.getByTestId('tv-dock')).toBeHidden();
  await expect.poll(() => video(page).evaluate((v: HTMLVideoElement) => !v.paused)).toBe(true);
  await nav(page, 'Обзор').click();
  await page.getByTestId('tv-dock').getByRole('button', { name: 'Закрыть плеер' }).click();
  await expect(player(page)).toHaveCount(0);

  // Пульт: стрелки ходят по карточкам, Enter открывает.
  await cinema(page);
  await tab(page, 'video');
  const cards = page.getByTestId('shelf-new').getByTestId('cinema-video');
  await cards.first().focus();
  await page.keyboard.press('ArrowRight');
  await expect(cards.nth(1)).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await expect(cards.first()).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('cinema-details')).toContainText('Формат');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('cinema-details')).toHaveCount(0);

  await page.getByTestId('cinema-carousel-toggle').click();
  await expect(page.getByTestId('shelf-carousel')).toBeVisible();
  await page.getByTestId('cinema-carousel-toggle').click();

  // Забывание — только после «да»: сначала один канал (отмена ничего не меняет), потом все.
  await tab(page, 'tv');
  const shelf = page.getByTestId('shelf-continue');
  const mountains = shelf.getByRole('button', { name: 'Смотреть: Горы' });
  await shelf.getByRole('button', { name: 'Забыть: Горы' }).click();
  await page.getByTestId('cinema-confirm').getByRole('button', { name: 'Отмена' }).click();
  await expect(mountains).toHaveCount(1);
  await page.getByTestId('cinema-clear-recent').click();
  await page.getByTestId('cinema-confirm-ok').click();
  await expect(page.getByTestId('shelf-continue').getByRole('button', { name: 'Смотреть: Горы' })).toHaveCount(0);
  expect(problems).toEqual([]);
});

test('внешний движок: выключен, пока не включат; TorrServer и Ace Stream через узел; ребёнку закрыт', async ({ page }) => {
  await cinema(page);
  await expect(page.getByTestId('cinema')).toBeVisible();
  await expect(page.getByTestId('torrent-tv')).toHaveCount(0);
  expect((await api(page, '/api/engine/open', 'POST', { link: `magnet:?xt=urn:btih:${HASH}` })).status).toBe(409);
  // Интернет-адрес движком быть не может.
  expect((await api(page, '/api/engine', 'PUT', { enabled: true, torrserver_url: 'http://8.8.8.8:8090' })).text).toContain('engine_bad_address');

  await nav(page, 'Настройки').click();
  await page.locator('main [data-scroll-tabs]').getByRole('button', { name: 'Видео', exact: true }).click();
  const settings = page.getByTestId('engine-settings');
  await settings.getByTestId('engine-enabled').click();
  await settings.getByText('Адреса движков и поиск в домашней сети').click();
  await settings.getByLabel(/Адрес TorrServer/).fill(base);
  await settings.getByLabel(/Адрес Ace Stream/).fill(base);
  await settings.getByRole('button', { name: 'Проверить' }).first().click();
  await expect(settings.getByTestId('engine-check-torrserver')).toContainText('MatriX.test');
  await settings.getByRole('button', { name: 'Проверить' }).nth(1).click();
  await expect(settings.getByTestId('engine-check-acestream')).toContainText('3.test');
  await settings.getByRole('button', { name: 'Сохранить адреса' }).click();
  await expect(settings.getByRole('button', { name: 'Сохранить адреса' })).toBeDisabled();

  try {
    await cinema(page);
    await tab(page, 'torrent');
    const tv = page.getByTestId('torrent-tv');
    await tv.getByLabel('Ссылка magnet или acestream').fill('http://example.com/a.torrent');
    await tv.getByRole('button', { name: 'Открыть' }).click();
    await expect(tv.getByTestId('torrent-error')).toContainText('magnet:');

    await tv.getByLabel('Ссылка magnet или acestream').fill(`magnet:?xt=urn:btih:${HASH}`);
    await tv.getByRole('button', { name: 'Открыть' }).click();
    await expect(tv.getByTestId('torrent-file')).toHaveCount(1, { timeout: 15_000 });
    await tv.getByTestId('torrent-file').click();
    await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
    await expect.poll(() => played(page)).toBeGreaterThan(1);
    expect(asked).toContain(`GET /stream?link=${encodeURIComponent(`magnet:?xt=urn:btih:${HASH}`)}&index=1&play`);

    await tv.getByLabel('Ссылка magnet или acestream').fill(`acestream://${HASH}`);
    await tv.getByRole('button', { name: 'Открыть' }).click();
    await expect(player(page)).toContainText('Ace Stream');
    await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
    await expect.poll(() => played(page)).toBeGreaterThan(1);
    // Чужой сервер из ответа движка не используется.
    expect(asked).toContain('GET /ace/c/x/0.ts');
    // Звук переводит движок.
    expect(asked.some((a) => a.startsWith('GET /ace/manifest.m3u8?') && a.includes('transcode_audio=1'))).toBe(true);
    await tv.getByRole('button', { name: 'Убрать' }).click();
    await expect.poll(() => asked).toContain('GET /ace/cmd/1?method=stop');
    await expect(player(page)).toHaveCount(0);

    // Строка acestream:// в плейлисте — обычный канал, играет через тот же движок.
    expect((await api(page, '/api/iptv/playlists', 'POST', { url: `${base}/ace.m3u` })).status).toBe(200);
    await page.reload();
    await cinema(page);
    await tab(page, 'tv');
    await page.getByTestId('iptv').getByRole('button', { name: 'Смотреть: Эфир Ace' }).click();
    await expect(player(page)).toHaveAttribute('data-status', 'playing', { timeout: 30_000 });
    await expect.poll(() => played(page)).toBeGreaterThan(1);
    // Другой программе достаётся адрес движка из настроек.
    const id = JSON.parse((await api(page, '/api/iptv/channels?q=' + encodeURIComponent('Эфир Ace'))).text).channels[0].id;
    expect((await api(page, `/api/iptv/channels/${id}/address`)).text).toContain(`${base}/ace/getstream?content_id=${HASH.toLowerCase()}`);
    const stops = () => asked.filter((a) => a === 'GET /ace/cmd/1?method=stop').length;
    const before = stops();
    await player(page).getByRole('button', { name: 'Закрыть плеер' }).click();
    // Закрытый плеер останавливает и движок.
    await expect.poll(stops).toBe(before + 1);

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
      expect((await api(page, '/api/engine')).status).toBe(403);
      expect((await api(page, '/api/engine/open', 'POST', { link: `acestream://${HASH}` })).status).toBe(403);
      expect((await api(page, '/api/engine/stream/x?file=0')).status).toBe(403);
      await page.reload();
      await cinema(page);
      await expect(page.getByTestId('torrent-tv')).toHaveCount(0);
    } finally {
      await set('adult');
    }
  } finally {
    await api(page, '/api/engine', 'PUT', { enabled: false, torrserver_url: 'http://127.0.0.1:8090', acestream_url: 'http://127.0.0.1:6878' });
    for (const p of JSON.parse((await api(page, '/api/iptv/playlists')).text).playlists) await api(page, `/api/iptv/playlists/${p.id}`, 'DELETE');
    rmSync(videos, { recursive: true, force: true });
    await api(page, '/api/media/local/cleanup', 'POST', {});
  }
});
