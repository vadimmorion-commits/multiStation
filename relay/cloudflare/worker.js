// Внешний посредник MultiStation на Cloudflare Workers (последняя ступень «лесенки связи»).
//
// Устройство за роутером держит сюда исходящий «долгий опрос» и забирает запросы контактов.
// Посредник ничего не хранит на диске и ничего не расшифровывает: он только передаёт запросы
// вида /t/<id>/api/peer/contact/... устройству и возвращает его ответ.
//
// id устройства = первые 32 hex-символа SHA-256 его публичного ключа Ed25519, поэтому занять чужой
// адрес нельзя: опрос и ответ подписаны ключом, из которого этот id получен.
// Всё состояние живёт в одном Durable Object (память), при его перезапуске устройства просто
// переподключаются.

const POLL_WAIT_MS = 20000;
const JOB_WAIT_MS = 25000;
const FRESH_MS = 45000;
const SKEW_S = 120;
const MAX_REQUEST_BYTES = 1024 * 1024;
const MAX_REPLY_BYTES = 8 * 1024 * 1024;
const ALLOWED_PREFIX = '/api/peer/contact/';
const FORWARDED = ['x-dpp-device-id', 'x-dpp-timestamp', 'x-dpp-nonce', 'x-dpp-signature', 'content-type'];

const enc = new TextEncoder();
const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');
const b64ToBytes = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const bytesToB64 = (bytes) => {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};
const json = (obj, status = 200) =>
  new Response(JSON.stringify(obj), { status, headers: { 'content-type': 'application/json' } });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === '/' || url.pathname === '/health') {
      return new Response('MultiStation relay', { headers: { 'content-type': 'text/plain' } });
    }
    const stub = env.HUB.get(env.HUB.idFromName('main'));
    return stub.fetch(request);
  },
};

export class Hub {
  constructor() {
    this.queues = new Map(); // rid -> jobs[]
    this.waiters = new Map(); // rid -> { wake }
    this.pending = new Map(); // jobId -> { rid, resolve }
    this.lastSeen = new Map(); // rid -> ms
    this.nonces = new Map(); // nonce -> expires ms
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname === '/poll' && request.method === 'POST') return this.poll(request);
    if (url.pathname === '/reply' && request.method === 'POST') return this.reply(request);
    const m = url.pathname.match(/^\/t\/([0-9a-f]{32})(\/.*)$/);
    if (m) return this.forward(request, m[1], m[2], url.search);
    return json({ error: 'not found' }, 404);
  }

  // Проверка подписи устройства; возвращает { rid, body } или Response с ошибкой.
  async authenticate(request, path) {
    const body = new Uint8Array(await request.arrayBuffer());
    if (body.length > MAX_REPLY_BYTES * 2) return json({ error: 'too large' }, 413);
    const pub = request.headers.get('x-dpp-public-key') || '';
    const ts = Number(request.headers.get('x-dpp-timestamp'));
    const nonce = request.headers.get('x-dpp-nonce') || '';
    const sig = request.headers.get('x-dpp-signature') || '';
    const nowS = Date.now() / 1000;
    if (!pub || !nonce || !sig || !Number.isFinite(ts) || Math.abs(nowS - ts) > SKEW_S) {
      return json({ error: 'bad auth' }, 401);
    }
    let raw;
    try {
      raw = b64ToBytes(pub);
    } catch {
      return json({ error: 'bad key' }, 401);
    }
    const bodyHash = hex(await crypto.subtle.digest('SHA-256', body));
    const input = enc.encode(`POST\n${path}\n${ts}\n${nonce}\n${bodyHash}`);
    let ok = false;
    try {
      const key = await crypto.subtle.importKey('raw', raw, { name: 'Ed25519' }, false, ['verify']);
      ok = await crypto.subtle.verify({ name: 'Ed25519' }, key, b64ToBytes(sig), input);
    } catch {
      ok = false;
    }
    if (!ok) return json({ error: 'bad signature' }, 401);
    const now = Date.now();
    for (const [n, exp] of this.nonces) if (exp < now) this.nonces.delete(n);
    if (this.nonces.has(nonce)) return json({ error: 'replay' }, 401);
    this.nonces.set(nonce, now + SKEW_S * 2000);
    const rid = hex(await crypto.subtle.digest('SHA-256', raw)).slice(0, 32);
    return { rid, body };
  }

  async poll(request) {
    const auth = await this.authenticate(request, '/poll');
    if (auth instanceof Response) return auth;
    const { rid } = auth;
    const fresh = !this.lastSeen.has(rid) || Date.now() - this.lastSeen.get(rid) > FRESH_MS;
    this.lastSeen.set(rid, Date.now());
    // Старый опрос этого устройства завершаем: остаётся один.
    const old = this.waiters.get(rid);
    if (old) old.wake();
    const queue = this.queues.get(rid) || [];
    if (queue.length) return json({ job: queue.shift() });
    if (fresh) return json({ job: null }); // первое подключение подтверждаем сразу
    let wake;
    const woken = new Promise((r) => (wake = r));
    this.waiters.set(rid, { wake });
    await Promise.race([woken, sleep(POLL_WAIT_MS)]);
    if (this.waiters.get(rid)?.wake === wake) this.waiters.delete(rid);
    this.lastSeen.set(rid, Date.now());
    const q = this.queues.get(rid) || [];
    return json({ job: q.length ? q.shift() : null });
  }

  async reply(request) {
    const auth = await this.authenticate(request, '/reply');
    if (auth instanceof Response) return auth;
    let msg;
    try {
      msg = JSON.parse(new TextDecoder().decode(auth.body));
    } catch {
      return json({ error: 'bad json' }, 400);
    }
    const p = this.pending.get(msg.id);
    if (p && p.rid === auth.rid) {
      this.pending.delete(msg.id);
      p.resolve(msg);
    }
    return json({ ok: true });
  }

  async forward(request, rid, rest, search) {
    if (request.method !== 'POST' || !rest.startsWith(ALLOWED_PREFIX)) {
      return json({ error: 'this path is not available through the relay' }, 403);
    }
    const last = this.lastSeen.get(rid);
    if (!last || Date.now() - last > FRESH_MS) {
      return json({ error: 'device is not connected to this relay' }, 502);
    }
    const body = new Uint8Array(await request.arrayBuffer());
    if (body.length > MAX_REQUEST_BYTES) return json({ error: 'body is too large' }, 413);
    const headers = [];
    for (const name of FORWARDED) {
      const v = request.headers.get(name);
      if (v !== null) headers.push([name, v]);
    }
    const id = crypto.randomUUID();
    const job = { id, method: 'POST', path: rest + search, headers, body: bytesToB64(body) };
    const answer = new Promise((resolve) => this.pending.set(id, { rid, resolve }));
    const q = this.queues.get(rid) || [];
    q.push(job);
    this.queues.set(rid, q);
    this.waiters.get(rid)?.wake();
    const reply = await Promise.race([answer, sleep(JOB_WAIT_MS).then(() => null)]);
    this.pending.delete(id);
    if (!reply) {
      const left = this.queues.get(rid) || [];
      this.queues.set(rid, left.filter((j) => j.id !== id));
      return json({ error: 'device did not answer through the relay' }, 504);
    }
    return new Response(b64ToBytes(reply.body || ''), {
      status: Number(reply.status) || 502,
      headers: { 'content-type': reply.content_type || 'application/octet-stream' },
    });
  }
}
