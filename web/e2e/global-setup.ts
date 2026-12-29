import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Для e2e нужна сборка с фичей разработчика: cargo build --release --features dev-unofficial
// (в ней разрешены роли без официальной подписи; релизный exe такой возможности не содержит).
const EXE = path.resolve(process.cwd(), '../target/release/dpp.exe');
export const STATE = path.join(tmpdir(), 'dpp-e2e-state.json');

export default async function globalSetup() {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-'));
  // Поиск фото, музыки, видео, документов и книг идёт только по этим образцам, а не по дискам владельца.
  const scanDir = path.join(dataDir, 'scan');
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWpkIQAAAABJRU5ErkJggg==', 'base64');
  const samples: Record<string, string | Buffer> = {
    'Pictures/Отпуск/sea.png': png,
    'Music/song.mp3': 'x',
    'Videos/clip.mp4': 'x',
    'Книги/roman.pdf': '%PDF-1.4 << /Type /Pages /Count 3 >>',
    'Downloads/story.epub': 'x',
    'Documents/contract.pdf': '%PDF-1.4 << /Type /Pages /Count 2 >>',
    'Documents/letter.docx': 'x',
    'Downloads/big-scan.pdf': '%PDF-1.4 << /Type /Pages /Count 300 >>',
  };
  for (const [name, body] of Object.entries(samples)) {
    const file = path.join(scanDir, name);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, body);
  }
  const child = spawn(
    process.env.DPP_EXE || EXE,
    ['serve', '--data-dir', dataDir, '--port', '3951', '--peer-port', '4051', '--name', 'E2E', '--advertise-url', 'http://127.0.0.1:4051'],
    { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1', DPP_SCAN_ROOTS: scanDir, DPP_IPTV_ALLOW_LOCAL: '1', DPP_REMOTE_FAKE: '1' } },
  );
  const url = await new Promise<string>((resolve, reject) => {
    let buf = '';
    const timer = setTimeout(() => reject(new Error('узел не запустился: ' + buf)), 20_000);
    child.stdout.on('data', (d) => {
      buf += d.toString();
      const m = buf.match(/http:\/\/127\.0\.0\.1:\d+\/\?t=[A-Za-z0-9_-]+/);
      if (m) {
        clearTimeout(timer);
        resolve(m[0]);
      }
    });
    child.on('exit', (c) => reject(new Error('узел завершился: ' + c + ' ' + buf)));
  });
  writeFileSync(STATE, JSON.stringify({ pid: child.pid, dataDir, url }));
  process.env.DPP_URL = url;
}
