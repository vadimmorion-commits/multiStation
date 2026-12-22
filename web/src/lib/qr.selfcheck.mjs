// Самопроверка кодировщика QR (qr.ts). Запуск: node web/src/lib/qr.selfcheck.mjs
// Проверяет: таблицы (ёмкость версий, позиции выравнивающих шаблонов), код Рида-Соломона на известном
// векторе, структуру матрицы (размер, шаблоны, формат), и затем декодирует собственные матрицы
// независимым простым декодером (маска, чтение кодовых слов, синдромы Рида-Соломона, разбор байтового режима).
import { readFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));

async function loadQr() {
  try {
    const tsMod = await import(pathToFileURL(path.join(here, '../../node_modules/typescript/lib/typescript.js')).href);
    const ts = tsMod.default ?? tsMod;
    const src = readFileSync(path.join(here, 'qr.ts'), 'utf8');
    const js = ts.transpileModule(src, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
    return await import('data:text/javascript;base64,' + Buffer.from(js).toString('base64'));
  } catch (e) {
    // Запасной путь: Node 22.18+ читает .ts напрямую.
    return await import('./qr.ts');
  }
}

const qr = await loadQr();
let failures = 0;
let checks = 0;
function ok(cond, msg) {
  checks++;
  if (!cond) {
    failures++;
    console.error('ОШИБКА: ' + msg);
  }
}
function eq(a, b, msg) {
  ok(JSON.stringify(a) === JSON.stringify(b), `${msg}: ожидалось ${JSON.stringify(b)}, получено ${JSON.stringify(a)}`);
}

// ---------- 1. Таблицы из стандарта ----------
// Ёмкость в байтах, уровень M, версии 1..25 (таблица ISO 18004).
const CAP_M = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666, 711, 779, 857, 911, 997];
for (let v = 1; v <= 25; v++) eq(qr.qrByteCapacity(v), CAP_M[v - 1], `ёмкость версии ${v}-M`);

// Позиции центров выравнивающих шаблонов (таблица E.1 стандарта).
const ALIGN = {
  1: [], 2: [6, 18], 3: [6, 22], 4: [6, 26], 5: [6, 30], 6: [6, 34], 7: [6, 22, 38], 8: [6, 24, 42], 9: [6, 26, 46],
  10: [6, 28, 50], 11: [6, 30, 54], 12: [6, 32, 58], 13: [6, 34, 62], 14: [6, 26, 46, 66], 15: [6, 26, 48, 70],
  16: [6, 26, 50, 74], 17: [6, 30, 54, 78], 18: [6, 30, 56, 82], 19: [6, 30, 58, 86], 20: [6, 34, 62, 90],
  21: [6, 28, 50, 72, 94], 22: [6, 26, 50, 74, 98], 23: [6, 30, 54, 78, 102], 24: [6, 28, 54, 80, 106],
  25: [6, 32, 58, 84, 110],
};
// Общее число кодовых слов и блоки коррекции (уровень M): [всего слов, байт коррекции на блок, блоков].
const CW = {
  1: [26, 10, 1], 2: [44, 16, 1], 3: [70, 26, 1], 4: [100, 18, 2], 5: [134, 24, 2], 6: [172, 16, 4], 7: [196, 18, 4],
  8: [242, 22, 4], 9: [292, 22, 5], 10: [346, 26, 5], 11: [404, 30, 5], 12: [466, 22, 8], 13: [532, 22, 9],
  14: [581, 24, 9], 15: [655, 24, 10], 16: [733, 28, 10], 17: [815, 28, 11], 18: [901, 26, 13], 19: [991, 26, 14],
  20: [1085, 26, 16], 21: [1156, 26, 17], 22: [1258, 28, 17], 23: [1364, 28, 18], 24: [1474, 28, 20], 25: [1588, 28, 21],
};

// ---------- 2. Рид-Соломон на известном векторе ("HELLO WORLD", 1-M, буквенно-цифровой режим) ----------
// Источник: разбор кодирования "HELLO WORLD" в учебнике по QR (данные и байты коррекции версии 1-M).
const helloData = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
const helloEcc = [196, 35, 39, 119, 235, 215, 231, 226, 93, 23];
eq(qr.reedSolomonRemainder(helloData, 10), helloEcc, 'байты коррекции HELLO WORLD 1-M');

// ---------- 3. Независимый декодер ----------
// Таблицы GF(256) через логарифмы (другая реализация, чем в qr.ts).
const EXP = new Array(512);
const LOG = new Array(256);
{
  let x = 1;
  for (let i = 0; i < 255; i++) {
    EXP[i] = x;
    LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) EXP[i] = EXP[i - 255];
}
const gmul = (a, b) => (a === 0 || b === 0 ? 0 : EXP[LOG[a] + LOG[b]]);


function formatWord(mask) {
  const data = (0 << 3) | mask; // M = 00
  let rem = data << 10;
  for (let i = 14; i >= 10; i--) if ((rem >>> i) & 1) rem ^= 0x537 << (i - 10);
  return ((data << 10) | rem) ^ 0x5412;
}
const FORMAT_TO_MASK = new Map();
for (let m = 0; m < 8; m++) FORMAT_TO_MASK.set(formatWord(m), m);

function versionWord(v) {
  let rem = v << 12;
  for (let i = 17; i >= 12; i--) if ((rem >>> i) & 1) rem ^= 0x1f25 << (i - 12);
  return (v << 12) | rem;
}

function formatCells(size) {
  const c1 = [];
  const c2 = [];
  for (let i = 0; i <= 5; i++) c1.push([8, i]);
  c1.push([8, 7], [8, 8], [7, 8]);
  for (let i = 9; i < 15; i++) c1.push([14 - i, 8]);
  for (let i = 0; i < 8; i++) c2.push([size - 1 - i, 8]);
  for (let i = 8; i < 15; i++) c2.push([8, size - 15 + i]);
  return [c1, c2];
}

function reservedMap(version) {
  const size = version * 4 + 17;
  const r = Array.from({ length: size }, () => new Array(size).fill(false));
  for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) {
    r[y][x] = true;
    r[y][size - 1 - x] = true;
    r[size - 1 - y][x] = true;
  }
  for (let i = 0; i < size; i++) { r[6][i] = true; r[i][6] = true; }
  for (let i = 0; i < 9; i++) { r[8][i] = true; r[i][8] = true; }
  for (let i = 0; i < 8; i++) { r[8][size - 1 - i] = true; r[size - 1 - i][8] = true; }
  if (version >= 7) {
    for (let a = 0; a < 6; a++) for (let b = 0; b < 3; b++) {
      r[a][size - 11 + b] = true;
      r[size - 11 + b][a] = true;
    }
  }
  const pos = ALIGN[version];
  for (const cy of pos) for (const cx of pos) {
    const corner = (cx === 6 && cy === 6) || (cx === 6 && cy === pos[pos.length - 1]) || (cy === 6 && cx === pos[pos.length - 1]);
    if (corner) continue;
    for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) r[cy + dy][cx + dx] = true;
  }
  return r;
}

function maskBit(mask, x, y) {
  switch (mask) {
    case 0: return (x + y) % 2 === 0;
    case 1: return y % 2 === 0;
    case 2: return x % 3 === 0;
    case 3: return (x + y) % 3 === 0;
    case 4: return (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0;
    case 5: return ((x * y) % 2) + ((x * y) % 3) === 0;
    case 6: return (((x * y) % 2) + ((x * y) % 3)) % 2 === 0;
    default: return (((x + y) % 2) + ((x * y) % 3)) % 2 === 0;
  }
}

/** Декодирует матрицу: возвращает { text, mask, version } или бросает ошибку. */
function decode(matrix) {
  const { modules, size } = matrix;
  const version = (size - 17) / 4;
  const [c1, c2] = formatCells(size);
  const readWord = (cells) => cells.reduce((w, [x, y], i) => w | ((modules[y][x] ? 1 : 0) << i), 0);
  const w1 = readWord(c1);
  const w2 = readWord(c2);
  if (w1 !== w2) throw new Error('копии формата различаются');
  if (!FORMAT_TO_MASK.has(w1)) throw new Error('недопустимые биты формата ' + w1.toString(2));
  const mask = FORMAT_TO_MASK.get(w1);
  if (version >= 7) {
    const want = versionWord(version);
    let a = 0;
    let b = 0;
    for (let i = 0; i < 18; i++) {
      a |= (modules[Math.floor(i / 3)][size - 11 + (i % 3)] ? 1 : 0) << i;
      b |= (modules[size - 11 + (i % 3)][Math.floor(i / 3)] ? 1 : 0) << i;
    }
    if (a !== want || b !== want) throw new Error('неверные биты версии');
  }
  const reserved = reservedMap(version);
  // чтение битов змейкой с учётом маски
  const bits = [];
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const upward = ((right + 1) & 2) === 0;
    for (let vert = 0; vert < size; vert++) {
      const y = upward ? size - 1 - vert : vert;
      for (const x of [right, right - 1]) {
        if (reserved[y][x]) continue;
        bits.push(modules[y][x] !== maskBit(mask, x, y) ? 1 : 0);
      }
    }
  }
  const [total, eccLen, numBlocks] = CW[version];
  const bytes = [];
  for (let i = 0; i + 8 <= bits.length && bytes.length < total; i += 8) {
    let v = 0;
    for (let j = 0; j < 8; j++) v = (v << 1) | bits[i + j];
    bytes.push(v);
  }
  if (bytes.length !== total) throw new Error(`прочитано ${bytes.length} кодовых слов вместо ${total}`);
  // деинтерливинг
  const shortCount = numBlocks - (total % numBlocks);
  const shortLen = Math.floor(total / numBlocks);
  const blocks = Array.from({ length: numBlocks }, () => []);
  let p = 0;
  const dataLenOf = (b) => shortLen - eccLen + (b < shortCount ? 0 : 1);
  for (let i = 0; i < dataLenOf(numBlocks - 1); i++) for (let b = 0; b < numBlocks; b++) if (i < dataLenOf(b)) blocks[b].push(bytes[p++]);
  for (let i = 0; i < eccLen; i++) for (let b = 0; b < numBlocks; b++) blocks[b].push(bytes[p++]);
  if (p !== total) throw new Error('деинтерливинг: не все байты распределены');
  // синдромы: многочлен блока, вычисленный в корнях a^0..a^(ecc-1), должен быть нулевым
  for (const [bi, blk] of blocks.entries()) {
    for (let s = 0; s < eccLen; s++) {
      let acc = 0;
      for (const byte of blk) acc = gmul(acc, EXP[s]) ^ byte;
      if (acc !== 0) throw new Error(`ненулевой синдром ${s} в блоке ${bi}`);
    }
  }
  const data = [];
  for (let b = 0; b < numBlocks; b++) data.push(...blocks[b].slice(0, dataLenOf(b)));
  // разбор потока: режим 0100, длина, байты, терминатор, заполнение 0xEC/0x11
  const stream = data.flatMap((v) => Array.from({ length: 8 }, (_, k) => (v >> (7 - k)) & 1));
  let q = 0;
  const take = (n) => {
    let v = 0;
    for (let i = 0; i < n; i++) v = (v << 1) | stream[q++];
    return v;
  };
  if (take(4) !== 0b0100) throw new Error('режим не байтовый');
  const len = take(version <= 9 ? 8 : 16);
  const raw = [];
  for (let i = 0; i < len; i++) raw.push(take(8));
  const term = Math.min(4, stream.length - q);
  if (take(term) !== 0) throw new Error('терминатор не нулевой');
  while (q % 8 !== 0) if (take(1) !== 0) throw new Error('ненулевое выравнивание');
  for (let pad = 0xec; q < stream.length; pad ^= 0xec ^ 0x11) if (take(8) !== pad) throw new Error('неверные заполняющие байты');
  return { text: new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array(raw)), mask, version };
}

// ---------- 4. Структура версии 1-M ("HELLO WORLD") ----------
{
  const m = qr.encodeQr('HELLO WORLD');
  eq(m.version, 1, 'HELLO WORLD помещается в версию 1');
  eq(m.size, 21, 'размер версии 1');
  const M = m.modules;
  const finder = (ox, oy) => {
    for (let dy = 0; dy < 7; dy++) for (let dx = 0; dx < 7; dx++) {
      const dark = Math.max(Math.abs(dx - 3), Math.abs(dy - 3)) !== 2 && Math.max(Math.abs(dx - 3), Math.abs(dy - 3)) !== 4;
      ok(M[oy + dy][ox + dx] === dark, `поисковый шаблон (${ox},${oy}) модуль ${dx},${dy}`);
    }
  };
  finder(0, 0); finder(14, 0); finder(0, 14);
  for (let i = 8; i < 13; i++) {
    ok(M[6][i] === (i % 2 === 0), `синхронизация строки, x=${i}`);
    ok(M[i][6] === (i % 2 === 0), `синхронизация столбца, y=${i}`);
  }
  ok(M[13][8] === true, 'тёмный модуль (8, 4V+9)');
  // разделители светлые
  for (let i = 0; i < 8; i++) {
    ok(M[7][i] === false && M[i][7] === false, 'разделитель верхнего левого шаблона');
    ok(M[7][20 - i] === false && M[i][13] === false, 'разделитель верхнего правого шаблона');
    ok(M[13][i] === false && M[20 - i][7] === false, 'разделитель нижнего левого шаблона');
  }
  const d = decode(m);
  eq(d.text, 'HELLO WORLD', 'декодирование HELLO WORLD');
  eq(d.mask, m.mask, 'маска из формата совпадает с маской кодировщика');
}

// ---------- 5. Круговая проверка на разных длинах и версиях ----------
function pseudoText(len, seed, cyrillic = false) {
  let s = seed;
  let out = '';
  const rnd = () => {
    s = (s * 1103515245 + 12345) & 0x7fffffff;
    return s;
  };
  const alphabet = cyrillic ? 'абвгдеёжзийклмнопрстуфхцчшщъыьэюя ' : 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_+/=.:';
  while (new TextEncoder().encode(out).length < len) out += alphabet[rnd() % alphabet.length];
  // подрезаем до нужной длины в байтах (для ASCII точно)
  return cyrillic ? out : out.slice(0, len);
}

const seenVersions = new Set();
for (let v = 1; v <= 25; v++) {
  const cap = CAP_M[v - 1];
  const lens = new Set([cap, cap - 1, Math.max(1, Math.floor(cap / 2)), v === 1 ? 1 : CAP_M[v - 2] + 1]);
  for (const len of lens) {
    if (len < 1) continue;
    const text = pseudoText(len, v * 7919 + len);
    const m = qr.encodeQr(text);
    seenVersions.add(m.version);
    const d = decode(m);
    ok(d.text === text, `круговая проверка: длина ${len}, ожидалась версия ${m.version}`);
    ok(m.version === d.version, 'версия матрицы');
    eq(m.size, 21 + 4 * (m.version - 1), `размер ${m.version}`);
    if (len === cap) eq(m.version, v, `граничная длина ${cap} должна лечь ровно в версию ${v}`);
    if (v > 1 && len === CAP_M[v - 2] + 1) eq(m.version, v, `длина ${len} уже не помещается в версию ${v - 1}`);
    // повторяемость
    ok(JSON.stringify(qr.encodeQr(text).modules) === JSON.stringify(m.modules), 'повторное кодирование даёт ту же матрицу');
  }
}
eq([...seenVersions].length, 25, 'проверены все версии 1..25');

// Кириллица и эмодзи (UTF-8).
for (const text of ['Моя семья: дача, бабушка и дедушка', 'dpp://invite/абв', 'тест 🙂 ok']) {
  const d = decode(qr.encodeQr(text));
  eq(d.text, text, 'UTF-8 строка');
}

// Реалистичный код приглашения (около 600 символов, как у настоящего dpp://invite/<base64>.<ключ>).
{
  const payload = JSON.stringify({
    network_id: '3f2b8c1e-5a47-4e0d-9b6c-0a1d2e3f4a5b',
    network_name: 'Семья Ивановых',
    invite_secret: 'x'.repeat(43),
    url: 'http://192.168.0.245:4051',
    expires_at: 1800000000,
    invite_signature: 'y'.repeat(86),
  });
  const code = 'dpp://invite/' + Buffer.from(payload).toString('base64url') + '.' + Buffer.from('k'.repeat(32)).toString('base64');
  const m = qr.encodeQr(code);
  console.log(`код приглашения: ${new TextEncoder().encode(code).length} байт, версия QR ${m.version}, маска ${m.mask}`);
  ok(m.version <= 25, 'код приглашения влезает в версию 25');
  eq(decode(m).text, code, 'код приглашения декодируется');
  ok(qr.fitsInQr(code), 'fitsInQr для кода приглашения');
}

// ---------- 6. Маска имеет минимальный штраф ----------
for (const text of ['HELLO WORLD', 'dpp://invite/' + 'Ab9_'.repeat(40), 'Привет, семья! '.repeat(6)]) {
  const m = qr.encodeQr(text);
  const size = m.size;
  const reserved = reservedMap(m.version);
  const [c1, c2] = formatCells(size);
  const scores = [];
  for (let cand = 0; cand < 8; cand++) {
    const copy = m.modules.map((row, y) => row.map((v, x) => (reserved[y][x] ? v : v !== maskBit(m.mask, x, y) !== maskBit(cand, x, y))));
    // v !== a !== b вычисляется слева направо: (v xor a) xor b
    const w = formatWord(cand);
    for (const cells of [c1, c2]) cells.forEach(([x, y], i) => { copy[y][x] = ((w >>> i) & 1) === 1; });
    scores.push(qr.penaltyScore(copy));
  }
  const min = Math.min(...scores);
  ok(scores[m.mask] === min, `маска ${m.mask} должна иметь минимальный штраф, штрафы: ${scores.join(',')}`);
  ok(scores.indexOf(min) === m.mask, 'при равенстве штрафов выбирается меньший номер маски');
}

// ---------- 7. Границы ----------
{
  let threw = false;
  try { qr.encodeQr('a'.repeat(998)); } catch { threw = true; }
  ok(threw, '998 байт не помещаются в версию 25-M: должна быть ошибка');
  ok(!qr.fitsInQr('a'.repeat(998)) && qr.fitsInQr('a'.repeat(997)), 'fitsInQr на границе 997/998');
  eq(decode(qr.encodeQr('a'.repeat(997))).text, 'a'.repeat(997), '997 байт — версия 25, декодируется');
  const e = qr.encodeQr('');
  eq(decode(e).text, '', 'пустая строка');
  const svg = qr.qrToSvg(qr.encodeQr('HELLO WORLD'));
  ok(svg.startsWith('<svg') && svg.includes('viewBox="0 0 29 29"') && svg.includes('<path'), 'SVG: размер 21 + тихая зона 2×4 = 29');
}

// Для ручной сверки сторонним декодером: DUMP=1 node qr.selfcheck.mjs > matrix.json
if (process.env.DUMP) {
  const text = process.env.DUMP === '1' ? 'dpp://invite/' + 'Ab9_'.repeat(150) + '.' + 'K'.repeat(43) : process.env.DUMP;
  const m = qr.encodeQr(text);
  console.log(JSON.stringify({ text, version: m.version, mask: m.mask, rows: m.modules.map((r) => r.map((v) => (v ? 1 : 0)).join('')) }));
}

if (failures) {
  console.error(`\nПровалено проверок: ${failures} из ${checks}`);
  process.exit(1);
}
console.log(`QR: все проверки пройдены (${checks}).`);
