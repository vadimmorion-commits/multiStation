import type { Page } from '@playwright/test';

/** Разворачивает свёрнутый блок настроек (по умолчанию все закрыты). */
export async function openBlock(page: Page, testId: string) {
  await page.getByTestId(testId).locator('button[aria-expanded="false"]').first().click();
}
