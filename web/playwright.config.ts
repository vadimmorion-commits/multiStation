import { defineConfig } from '@playwright/test';

// E2E: настоящий узел `dpp serve` на временном каталоге данных (см. e2e/global-setup.ts).
export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  workers: 1,
  globalSetup: './e2e/global-setup.ts',
  globalTeardown: './e2e/global-teardown.ts',
  reporter: [['list']],
  use: { browserName: 'chromium', screenshot: 'only-on-failure' },
  outputDir: './e2e/.results',
});
