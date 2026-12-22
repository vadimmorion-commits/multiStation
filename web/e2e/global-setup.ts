import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

// Для e2e нужна сборка с фичей разработчика: cargo build --release --features dev-unofficial
// (в ней разрешены роли без официальной подписи; релизный exe такой возможности не содержит).
const EXE = path.resolve(process.cwd(), '../target/release/dpp.exe');
export const STATE = path.join(tmpdir(), 'dpp-e2e-state.json');

export default async function globalSetup() {
  const dataDir = mkdtempSync(path.join(tmpdir(), 'dpp-e2e-'));
  const child = spawn(
    process.env.DPP_EXE || EXE,
    ['serve', '--data-dir', dataDir, '--port', '3951', '--peer-port', '4051', '--name', 'E2E', '--advertise-url', 'http://127.0.0.1:4051'],
    { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true, env: { ...process.env, DPP_ALLOW_UNOFFICIAL: '1' } },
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
