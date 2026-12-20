import { readFileSync, rmSync } from 'node:fs';
import { execSync } from 'node:child_process';
import { STATE } from './global-setup';

export default async function globalTeardown() {
  try {
    const { pid, dataDir } = JSON.parse(readFileSync(STATE, 'utf8'));
    try {
      execSync(`taskkill /PID ${pid} /T /F`, { stdio: 'ignore' });
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
    rmSync(dataDir, { recursive: true, force: true });
    rmSync(STATE, { force: true });
  } catch {}
}
