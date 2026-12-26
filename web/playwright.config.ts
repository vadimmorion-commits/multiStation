import { defineConfig } from '@playwright/test';

// E2E: настоящий узел `dpp serve` на временном каталоге данных (см. e2e/global-setup.ts).
export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  workers: 1,
  globalSetup: './e2e/global-setup.ts',
  globalTeardown: './e2e/global-teardown.ts',
  reporter: [['list']],
  use: {
    browserName: 'chromium',
    screenshot: 'only-on-failure',
    // подсказка о размере интерфейса при первом запуске сдвигает страницу: в остальных тестах она уже отвечена
    storageState: { cookies: [], origins: [{ origin: 'http://127.0.0.1:3951', localStorage: [{ name: 'multistation_scale_chosen_v1', value: '1' }] }] },
  },
  outputDir: './e2e/.results',
});
