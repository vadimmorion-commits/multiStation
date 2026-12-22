// Компактный кодировщик QR-кода (ISO/IEC 18004): байтовый режим, уровень коррекции M, версии 1–25.
// Без внешних библиотек. Проверка: `node web/src/lib/qr.selfcheck.mjs`.
//
// Состав: таблицы блоков коррекции, арифметика GF(256) и код Рида-Соломона, раскладка данных
// (чередование блоков), функциональные шаблоны (поисковые, выравнивающие, синхронизация,
// формат и версия), 8 масок и выбор маски по штрафам N1–N4.

export const QR_MIN_VERSION = 1;
export const QR_MAX_VERSION = 25;

/** Число байт коррекции на один блок, уровень M (индекс = версия). */
const ECC_PER_BLOCK_M = [
  -1, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28,
];
/** Общее число блоков, уровень M (индекс = версия). */
const NUM_BLOCKS_M = [-1, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21];

export interface QrMatrix {
  version: number;
  size: number;
  mask: number;
  /** modules[y][x] === true для тёмного модуля. Тихая зона не входит. */
  modules: boolean[][];
}

function sizeOf(version: number): number {
  return version * 4 + 17;
}

/** Модулей, доступных для данных и коррекции (без функциональных шаблонов). */
function numRawDataModules(ver: number): number {
  let result = (16 * ver + 128) * ver + 64;
  if (ver >= 2) {
    const numAlign = Math.floor(ver / 7) + 2;
    result -= (25 * numAlign - 10) * numAlign - 55;
    if (ver >= 7) result -= 36;
  }
  return result;
}

function numDataCodewords(ver: number): number {
  return Math.floor(numRawDataModules(ver) / 8) - ECC_PER_BLOCK_M[ver] * NUM_BLOCKS_M[ver];
}

/** Сколько байт текста помещается в данной версии (уровень M, байтовый режим). */
export function qrByteCapacity(version: number): number {
  const countBits = version <= 9 ? 8 : 16;
  return Math.floor((numDataCodewords(version) * 8 - 4 - countBits) / 8);
}

function alignmentPositions(ver: number): number[] {
  if (ver === 1) return [];
  const numAlign = Math.floor(ver / 7) + 2;
  const step = Math.ceil((ver * 4 + 4) / (numAlign * 2 - 2)) * 2;
  const result = [6];
  for (let pos = sizeOf(ver) - 7; result.length < numAlign; pos -= step) result.splice(1, 0, pos);
  return result;
}

// ---------- GF(256), полином 0x11D ----------

function gfMultiply(x: number, y: number): number {
  let z = 0;
  for (let i = 7; i >= 0; i--) {
    z = (z << 1) ^ ((z >>> 7) * 0x11d);
    z ^= ((y >>> i) & 1) * x;
  }
  return z & 0xff;
}

function rsDivisor(degree: number): number[] {
  const result: number[] = new Array(degree).fill(0);
  result[degree - 1] = 1;
  let root = 1;
  for (let i = 0; i < degree; i++) {
    for (let j = 0; j < degree; j++) {
      result[j] = gfMultiply(result[j], root);
      if (j + 1 < degree) result[j] ^= result[j + 1];
    }
    root = gfMultiply(root, 0x02);
  }
  return result;
}

/** Байты коррекции Рида-Соломона для блока данных. */
export function reedSolomonRemainder(data: number[], degree: number): number[] {
  const divisor = rsDivisor(degree);
  const result: number[] = new Array(degree).fill(0);
  for (const b of data) {
    const factor = b ^ (result.shift() as number);
    result.push(0);
    divisor.forEach((coef, i) => {
      result[i] ^= gfMultiply(coef, factor);
    });
  }
  return result;
}

// ---------- Данные ----------

function utf8(text: string): number[] {
  return Array.from(new TextEncoder().encode(text));
}

function buildDataCodewords(bytes: number[], version: number): number[] {
  const capacityBits = numDataCodewords(version) * 8;
  const bits: number[] = [];
  const push = (value: number, len: number) => {
    for (let i = len - 1; i >= 0; i--) bits.push((value >>> i) & 1);
  };
  push(0b0100, 4); // байтовый режим
  push(bytes.length, version <= 9 ? 8 : 16);
  for (const b of bytes) push(b, 8);
  push(0, Math.min(4, capacityBits - bits.length)); // терминатор
  while (bits.length % 8 !== 0) bits.push(0);
  const out: number[] = [];
  for (let i = 0; i < bits.length; i += 8) {
    let v = 0;
    for (let j = 0; j < 8; j++) v = (v << 1) | bits[i + j];
    out.push(v);
  }
  for (let pad = 0xec; out.length < numDataCodewords(version); pad ^= 0xec ^ 0x11) out.push(pad);
  return out;
}

/** Делит данные на блоки, добавляет коррекцию и чередует байты блоков. */
function addEccAndInterleave(data: number[], version: number): number[] {
  const numBlocks = NUM_BLOCKS_M[version];
  const eccLen = ECC_PER_BLOCK_M[version];
  const rawCodewords = Math.floor(numRawDataModules(version) / 8);
  const numShortBlocks = numBlocks - (rawCodewords % numBlocks);
  const shortBlockLen = Math.floor(rawCodewords / numBlocks);
  const blocks: number[][] = [];
  let k = 0;
  for (let i = 0; i < numBlocks; i++) {
    const dat = data.slice(k, k + shortBlockLen - eccLen + (i < numShortBlocks ? 0 : 1));
    k += dat.length;
    const ecc = reedSolomonRemainder(dat, eccLen);
    if (i < numShortBlocks) dat.push(0); // заполнитель, в выход не попадает
    blocks.push(dat.concat(ecc));
  }
  const result: number[] = [];
  for (let i = 0; i < blocks[0].length; i++) {
    blocks.forEach((block, j) => {
      if (i !== shortBlockLen - eccLen || j >= numShortBlocks) result.push(block[i]);
    });
  }
  return result;
}

// ---------- Матрица ----------

const getBit = (x: number, i: number) => ((x >>> i) & 1) !== 0;

class Builder {
  readonly size: number;
  readonly modules: boolean[][];
  readonly isFunction: boolean[][];
  readonly version: number;

  constructor(version: number) {
    this.version = version;
    this.size = sizeOf(version);
    this.modules = Array.from({ length: this.size }, () => new Array<boolean>(this.size).fill(false));
    this.isFunction = Array.from({ length: this.size }, () => new Array<boolean>(this.size).fill(false));
    this.drawFunctionPatterns();
  }

  private setFunction(x: number, y: number, dark: boolean) {
    this.modules[y][x] = dark;
    this.isFunction[y][x] = true;
  }

  private drawFunctionPatterns() {
    const { size } = this;
    for (let i = 0; i < size; i++) {
      this.setFunction(6, i, i % 2 === 0);
      this.setFunction(i, 6, i % 2 === 0);
    }
    this.drawFinder(3, 3);
    this.drawFinder(size - 4, 3);
    this.drawFinder(3, size - 4);
    const pos = alignmentPositions(this.version);
    const last = pos.length - 1;
    pos.forEach((px, i) =>
      pos.forEach((py, j) => {
        if ((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0)) return;
        this.drawAlignment(px, py);
      }),
    );
    this.drawFormat(0); // резерв под формат, значение перепишется после выбора маски
    this.drawVersion();
  }

  private drawFinder(cx: number, cy: number) {
    for (let dy = -4; dy <= 4; dy++) {
      for (let dx = -4; dx <= 4; dx++) {
        const dist = Math.max(Math.abs(dx), Math.abs(dy));
        const x = cx + dx;
        const y = cy + dy;
        if (x >= 0 && x < this.size && y >= 0 && y < this.size) this.setFunction(x, y, dist !== 2 && dist !== 4);
      }
    }
  }

  private drawAlignment(cx: number, cy: number) {
    for (let dy = -2; dy <= 2; dy++) {
      for (let dx = -2; dx <= 2; dx++) {
        this.setFunction(cx + dx, cy + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
      }
    }
  }

  /** Биты формата: уровень M (00) + номер маски, BCH(15,5), XOR 0x5412. */
  drawFormat(mask: number) {
    const data = (0 << 3) | mask;
    let rem = data;
    for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
    const bits = ((data << 10) | rem) ^ 0x5412;
    const { size } = this;
    for (let i = 0; i <= 5; i++) this.setFunction(8, i, getBit(bits, i));
    this.setFunction(8, 7, getBit(bits, 6));
    this.setFunction(8, 8, getBit(bits, 7));
    this.setFunction(7, 8, getBit(bits, 8));
    for (let i = 9; i < 15; i++) this.setFunction(14 - i, 8, getBit(bits, i));
    for (let i = 0; i < 8; i++) this.setFunction(size - 1 - i, 8, getBit(bits, i));
    for (let i = 8; i < 15; i++) this.setFunction(8, size - 15 + i, getBit(bits, i));
    this.setFunction(8, size - 8, true); // всегда тёмный модуль
  }

  /** Биты версии (с 7-й версии): BCH(18,6). */
  private drawVersion() {
    if (this.version < 7) return;
    let rem = this.version;
    for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
    const bits = (this.version << 12) | rem;
    for (let i = 0; i < 18; i++) {
      const color = getBit(bits, i);
      const a = this.size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      this.setFunction(a, b, color);
      this.setFunction(b, a, color);
    }
  }

  drawCodewords(data: number[]) {
    const { size } = this;
    let i = 0;
    for (let right = size - 1; right >= 1; right -= 2) {
      if (right === 6) right = 5;
      for (let vert = 0; vert < size; vert++) {
        for (let j = 0; j < 2; j++) {
          const x = right - j;
          const upward = ((right + 1) & 2) === 0;
          const y = upward ? size - 1 - vert : vert;
          if (!this.isFunction[y][x] && i < data.length * 8) {
            this.modules[y][x] = getBit(data[i >>> 3], 7 - (i & 7));
            i++;
          }
        }
      }
    }
  }

  applyMask(mask: number) {
    for (let y = 0; y < this.size; y++) {
      for (let x = 0; x < this.size; x++) {
        let invert: boolean;
        switch (mask) {
          case 0: invert = (x + y) % 2 === 0; break;
          case 1: invert = y % 2 === 0; break;
          case 2: invert = x % 3 === 0; break;
          case 3: invert = (x + y) % 3 === 0; break;
          case 4: invert = (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0; break;
          case 5: invert = ((x * y) % 2) + ((x * y) % 3) === 0; break;
          case 6: invert = (((x * y) % 2) + ((x * y) % 3)) % 2 === 0; break;
          default: invert = (((x + y) % 2) + ((x * y) % 3)) % 2 === 0; break;
        }
        if (invert && !this.isFunction[y][x]) this.modules[y][x] = !this.modules[y][x];
      }
    }
  }
}

/** Штраф маски по правилам N1–N4 стандарта. */
export function penaltyScore(modules: boolean[][]): number {
  const size = modules.length;
  let score = 0;
  // N1: серии из 5 и более одноцветных модулей в строках и столбцах
  for (let a = 0; a < size; a++) {
    for (const horizontal of [true, false]) {
      let run = 1;
      for (let b = 1; b < size; b++) {
        const cur = horizontal ? modules[a][b] : modules[b][a];
        const prev = horizontal ? modules[a][b - 1] : modules[b - 1][a];
        if (cur === prev) {
          run++;
          if (run === 5) score += 3;
          else if (run > 5) score += 1;
        } else run = 1;
      }
    }
  }
  // N2: блоки 2x2 одного цвета
  for (let y = 0; y < size - 1; y++) {
    for (let x = 0; x < size - 1; x++) {
      const c = modules[y][x];
      if (c === modules[y][x + 1] && c === modules[y + 1][x] && c === modules[y + 1][x + 1]) score += 3;
    }
  }
  // N3: шаблон 1:1:3:1:1 с четырьмя светлыми модулями с одной из сторон
  const P1 = [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0];
  const P2 = [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1];
  for (let a = 0; a < size; a++) {
    for (const horizontal of [true, false]) {
      for (let b = 0; b + 11 <= size; b++) {
        let m1 = true;
        let m2 = true;
        for (let k = 0; k < 11; k++) {
          const v = (horizontal ? modules[a][b + k] : modules[b + k][a]) ? 1 : 0;
          if (v !== P1[k]) m1 = false;
          if (v !== P2[k]) m2 = false;
          if (!m1 && !m2) break;
        }
        if (m1) score += 40;
        if (m2) score += 40;
      }
    }
  }
  // N4: отклонение доли тёмных модулей от 50%
  let dark = 0;
  for (const row of modules) for (const m of row) if (m) dark++;
  const total = size * size;
  const k = Math.ceil(Math.abs(dark * 20 - total * 10) / total) - 1;
  score += k * 10;
  return score;
}

/** Кодирует строку (UTF-8) в QR-матрицу, уровень M. Бросает ошибку, если не помещается в версию 25. */
export function encodeQr(text: string): QrMatrix {
  const bytes = utf8(text);
  let version = QR_MIN_VERSION;
  while (version <= QR_MAX_VERSION && bytes.length > qrByteCapacity(version)) version++;
  if (version > QR_MAX_VERSION) {
    throw new Error(`QR: ${bytes.length} байт не помещается в версию ${QR_MAX_VERSION} (максимум ${qrByteCapacity(QR_MAX_VERSION)})`);
  }
  const codewords = addEccAndInterleave(buildDataCodewords(bytes, version), version);
  const b = new Builder(version);
  b.drawCodewords(codewords);
  let best = 0;
  let bestScore = Infinity;
  for (let mask = 0; mask < 8; mask++) {
    b.applyMask(mask);
    b.drawFormat(mask);
    const score = penaltyScore(b.modules);
    if (score < bestScore) {
      best = mask;
      bestScore = score;
    }
    b.applyMask(mask); // XOR-маска обратима
  }
  b.applyMask(best);
  b.drawFormat(best);
  return { version, size: b.size, mask: best, modules: b.modules };
}

/** Влезет ли текст в QR (версия до 25, уровень M). */
export function fitsInQr(text: string): boolean {
  return utf8(text).length <= qrByteCapacity(QR_MAX_VERSION);
}

/** Контур тёмных модулей одним SVG-путём (горизонтальные серии объединены). Включает тихую зону. */
export function qrSvgPath(matrix: QrMatrix, quiet = 4): { d: string; viewSize: number } {
  const parts: string[] = [];
  for (let y = 0; y < matrix.size; y++) {
    let x = 0;
    while (x < matrix.size) {
      if (!matrix.modules[y][x]) {
        x++;
        continue;
      }
      let run = 1;
      while (x + run < matrix.size && matrix.modules[y][x + run]) run++;
      parts.push(`M${x + quiet} ${y + quiet}h${run}v1h-${run}z`);
      x += run;
    }
  }
  return { d: parts.join(''), viewSize: matrix.size + quiet * 2 };
}

/** Готовая SVG-строка (чёрные модули на белом фоне: для сканирования нужен контраст в любой теме). */
export function qrToSvg(matrix: QrMatrix, quiet = 4): string {
  const { d, viewSize } = qrSvgPath(matrix, quiet);
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${viewSize} ${viewSize}" shape-rendering="crispEdges">` +
    `<rect width="${viewSize}" height="${viewSize}" fill="#fff"/><path d="${d}" fill="#000"/></svg>`
  );
}
