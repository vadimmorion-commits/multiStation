// Зеркало релиза на Cloudflare: Workers не принимает статические файлы больше 25 МиБ,
// поэтому publish_mirrors.ps1 режет крупные файлы на части, а этот код отдаёт их одним файлом
// по прежнему адресу. Остальные файлы Cloudflare отдаёт сам, сюда такие запросы не доходят.
// split.js создаёт скрипт публикации: { "имя файла": { size, parts } }.
import split from './split.js';

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const name = url.pathname.startsWith('/dpp/') ? url.pathname.slice('/dpp/'.length) : '';
    if (!Object.hasOwn(split, name)) return new Response('Not found', { status: 404 });
    if (request.method !== 'GET' && request.method !== 'HEAD') {
      return new Response('Method not allowed', { status: 405, headers: { Allow: 'GET, HEAD' } });
    }
    const { size, parts } = split[name];
    const headers = {
      'Content-Type': name.endsWith('.apk') ? 'application/vnd.android.package-archive' : 'application/octet-stream',
      'Content-Length': String(size),
      'Content-Disposition': `attachment; filename="${name}"`,
    };
    if (request.method === 'HEAD') return new Response(null, { headers });

    // FixedLengthStream сохраняет Content-Length: видно ход загрузки, а обрыв не сойдёт за целый файл.
    const { readable, writable } = new FixedLengthStream(size);
    const send = async () => {
      try {
        for (let i = 0; i < parts; i++) {
          const part = await env.ASSETS.fetch(new URL(`/dpp/${name}.part${i}`, url));
          if (!part.ok) throw new Error(`part ${i} of ${name}: ${part.status}`);
          await part.body.pipeTo(writable, { preventClose: true });
        }
        await writable.close();
      } catch (error) {
        await writable.abort(error).catch(() => {});
      }
    };
    ctx.waitUntil(send());
    return new Response(readable, { headers });
  },
};
