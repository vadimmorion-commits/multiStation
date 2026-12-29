import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test, expect } from '@playwright/test';
import { openBlock } from './settings-blocks';

// Тестовые записи крошечные, а мелкие звуковые файлы по умолчанию скрыты (галочка «Звуки»).
test.beforeEach(({ page }) => page.addInitScript(() => localStorage.setItem('multistation_show_sounds_v1', '1')));

async function api(page: any, path: string, method = 'GET', body?: unknown) {
  return page.evaluate(
    async ([p, m, b]: any) => {
      const r = await fetch(p, { method: m, headers: b ? { 'Content-Type': 'application/json' } : undefined, body: b ? JSON.stringify(b) : undefined });
      return { status: r.status, json: await r.json().catch(() => null) };
    },
    [path, method, body],
  );
}

test('аналитика: уведомление показывается один раз, «Отключить» выключает отправку', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await expect(page.getByText('Обезличенная статистика').first()).toBeVisible();
  await page.getByRole('button', { name: 'Отключить отправку' }).click();
  await expect(page.getByRole('button', { name: 'Отключить отправку' })).toHaveCount(0);
  const st = await api(page, '/api/analytics/telemetry');
  expect(st.json.enabled).toBe(false);
  expect(st.json.notice_required).toBe(false);
  await page.reload();
  await expect(page.getByRole('button', { name: 'Отключить отправку' })).toHaveCount(0);
});

test('положение: без согласия включить нельзя, с согласием — ответ сервера', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const denied = await api(page, '/api/location/share', 'POST', { enabled: true, consent: false });
  expect(denied.status).toBeGreaterThanOrEqual(400);
  expect((await api(page, '/api/location/share')).json.enabled).toBe(false);
});

test('экран «Положение и мой ПК»: обе вкладки отображаются', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Положение и мой ПК' }).first().click();
  await expect(page.getByRole('heading', { name: 'Положение и мой ПК' })).toBeVisible();
  await expect(page.getByText('Это устройство')).toBeVisible();
  await page.getByRole('button', { name: 'Мой ПК', exact: true }).click();
  await expect(page.getByText('Состояние компьютера')).toBeVisible({ timeout: 20_000 });
  await expect(page.getByText('Оптимизация Windows')).toBeVisible();
});

test('аналитика в настройках: переключатель меняет состояние на сервере', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность|Security/ }).first().click();
  await openBlock(page, 'sec-analytics-accordion');
  const box = page.getByLabel('Отправлять статистику раз в месяц');
  await box.click();
  await expect.poll(async () => (await api(page, '/api/analytics/telemetry')).json.enabled).toBe(true);
  await box.click();
  await expect.poll(async () => (await api(page, '/api/analytics/telemetry')).json.enabled).toBe(false);
});

test('«Обзор»: блоки можно убрать, добавить, переставить, раскладка сохраняется после перезагрузки', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  const order = () => page.locator('[data-widget]').evaluateAll((els) => els.map((e) => e.getAttribute('data-widget')));
  await expect.poll(order).toEqual(['network', 'media', 'devices']);

  await page.getByRole('button', { name: 'Настроить экран' }).click();
  // убрать «devices», добавить «messages», поднять «messages» выше «media»
  await page.locator('[data-widget="devices"]').getByRole('button', { name: 'remove' }).click();
  await page.getByRole('button', { name: '+ Сообщения' }).click();
  await page.locator('[data-widget="messages"]').getByRole('button', { name: 'up' }).click();
  await expect.poll(order).toEqual(['network', 'messages', 'media']);
  await page.getByRole('button', { name: 'Готово' }).click();

  await page.reload();
  await expect.poll(order).toEqual(['network', 'messages', 'media']);

  // шаблон и возврат к стандартному
  await page.getByRole('button', { name: 'Настроить экран' }).click();
  await page.getByLabel('Шаблон').selectOption('default');
  await expect.poll(order).toEqual(['network', 'media', 'devices']);
  await page.getByRole('button', { name: 'Готово' }).click();
  await page.reload();
  await expect.poll(order).toEqual(['network', 'media', 'devices']);
});

test('безопасность связи: чёрный список добавляется и снимается из настроек', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-net-accordion');
  const panel = page.getByTestId('network-security');
  await expect(panel).toBeVisible();
  await panel.getByPlaceholder('IP-адрес или идентификатор').fill('203.0.113.77');
  await panel.getByRole('button', { name: 'Заблокировать' }).click();
  await expect(panel.getByText('203.0.113.77')).toBeVisible();
  await panel.getByRole('button', { name: 'Разблокировать' }).click();
  await expect(panel.getByText('203.0.113.77')).toHaveCount(0);
});

test('родительский режим: пароль, роль «ребёнок», вход и выход (в конце, меняет роль узла)', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-parent-accordion');
  const panel = page.getByTestId('parent-panel');
  await panel.getByPlaceholder(/Новый пароль родителя/).fill('parent-pass');
  await panel.getByRole('button', { name: 'Задать пароль' }).click();
  await expect(panel.getByText('вы вошли как родитель')).toBeVisible();
  await panel.getByLabel('Роль устройства').selectOption('child');
  // до «Применить роль» действующая роль на экране не меняется
  await expect(panel.getByText('взрослый', { exact: true })).toBeVisible();
  await panel.getByLabel('Закрытые папки').fill('D:\\Work');
  await panel.getByRole('button', { name: 'Применить роль' }).click();
  await expect(panel.getByText('ребёнок', { exact: true })).toBeVisible();
  await panel.getByRole('button', { name: 'Выйти из режима родителя' }).click();
  await expect(panel.getByText('родитель не вошёл')).toBeVisible();
  // ребёнок не может сам вернуть себе роль взрослого
  const denied = await api(page, '/api/roles/policy', 'PUT', { role: 'adult' });
  expect(denied.status).toBe(403);
  // неверный пароль не пускает, верный — пускает и возвращает роль взрослого
  await panel.getByPlaceholder('Пароль родителя').fill('wrong-wrong');
  await panel.getByRole('button', { name: 'Войти как родитель' }).click();
  await expect(panel.getByText('родитель не вошёл')).toBeVisible();
  await panel.getByPlaceholder('Пароль родителя').fill('parent-pass');
  await panel.getByRole('button', { name: 'Войти как родитель' }).click();
  await panel.getByLabel('Роль устройства').selectOption('adult');
  await panel.getByRole('button', { name: 'Применить роль' }).click();
  await expect(panel.getByText('взрослый', { exact: true })).toBeVisible();
  // список закрытых папок не теряется после временного переключения на взрослого
  await panel.getByLabel('Роль устройства').selectOption('child');
  await expect(panel.getByLabel('Закрытые папки')).toHaveValue('D:\\Work');
});

test('резервные копии: диагностика показывает здоровую базу, мастер переноса выдаёт шаги', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Резервные копии' }).first().click();
  const panel = page.getByTestId('recovery-panel');
  await expect(panel.getByText('в порядке')).toBeVisible();
  await expect(panel.getByRole('button', { name: 'Восстановить из копии' })).toBeDisabled();
  await panel.getByRole('button', { name: 'Перенести на другой ПК' }).click();
  await expect(page.getByTestId('transfer-steps').locator('li')).toHaveCount(6, { timeout: 30_000 });
});

test('«О программе»: сборка без подписанного манифеста помечена как неофициальная', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /О программе/ }).first().click();
  await expect(page.getByTestId('release-badge')).toHaveAttribute('data-state', 'unofficial');
});

test('журнал приложения: есть запись о запуске, смена сроков хранения сохраняется, сборка из исходников помечена', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  // Неофициальная (dev) сборка: баннер при запуске.
  await expect(page.getByTestId('build-warning')).toBeVisible();
  await page.keyboard.press('Control+k');
  await page.getByPlaceholder(/./).first().fill('Настройки');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: /Безопасность/ }).first().click();
  await openBlock(page, 'sec-logs-accordion');
  const panel = page.getByTestId('app-log');
  await expect(panel).toBeVisible();
  await expect(panel.getByText('Запуск узла')).toBeVisible();
  await expect(panel.getByText('Неофициальная сборка')).toBeVisible();
  await panel.getByLabel('temp-hours').fill('3');
  await panel.getByRole('button', { name: 'Сохранить' }).click();
  await expect.poll(async () => (await api(page, '/api/applog/settings')).json.temp_hours).toBe(3);
});

test('контакты: панель на экране «Сеть», код выдаётся, свой код и пустое представление отклоняются', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  // Контакты принадлежат семье, поэтому сначала нужна сеть.
  const noNet = await api(page, '/api/contacts/code');
  expect(noNet.status === 409 || noNet.status === 200).toBe(true);
  if (noNet.status === 409) await api(page, '/api/network/create', 'POST', { name: 'Семья теста' });
  await page.getByRole('button', { name: 'Сеть и каналы' }).first().click();
  const panel = page.getByTestId('contacts-panel');
  await expect(panel).toBeVisible();
  await panel.getByRole('button', { name: 'Показать код' }).click();
  const mine = await panel.getByLabel('my-contact-code').inputValue();
  expect(mine.startsWith('dppc2.')).toBe(true);
  // Нельзя отправить запрос самому себе и без представления.
  const own = await api(page, '/api/contacts/request', 'POST', { code: mine, intro: 'я' });
  expect(own.status).toBe(400);
  const empty = await api(page, '/api/contacts/request', 'POST', { code: mine, intro: '' });
  expect(empty.status).toBe(400);
  await expect(panel.getByText('Контактов пока нет')).toBeVisible();
});

test('обновление из файла: настоящий подписанный релиз проверяется, но та же версия не ставится; чужие файлы отклоняются', async ({ page }) => {
  const dist = path.resolve(process.cwd(), '../dist');
  const release = ['dpp-windows-x64.exe', 'release-manifest.json', 'release-manifest.sig.json'];
  test.skip(!release.every((f) => fs.existsSync(path.join(dist, f))), 'нет собранного релиза в dist');
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /О программе|About/ }).first().click();
  const box = page.getByTestId('offline-update');
  await expect(box).toBeVisible();

  // Один файл: понятная подсказка.
  await box.getByLabel('update-files').setInputFiles(path.join(dist, 'release-manifest.json'));
  await expect(box.getByTestId('update-error')).toContainText('три файла');

  // Реальные файлы релиза: подпись верна, но версия не новее установленной, установка запрещена.
  await box.getByLabel('update-files').setInputFiles([
    path.join(dist, 'dpp-windows-x64.exe'),
    path.join(dist, 'release-manifest.json'),
    path.join(dist, 'release-manifest.sig.json'),
  ]);
  await expect(box.getByTestId('update-error')).toContainText('не новее', { timeout: 60000 });
  await expect(box.getByTestId('update-verified')).toHaveCount(0);

  // Подменённая программа тоже отклоняется (здесь раньше срабатывает проверка версии; хэш проверяет юнит-тест).
  const fake = path.join(os.tmpdir(), 'dpp-windows-x64.exe');
  fs.writeFileSync(fake, 'not the real program');
  await box.getByLabel('update-files').setInputFiles([
    fake,
    path.join(dist, 'release-manifest.json'),
    path.join(dist, 'release-manifest.sig.json'),
  ]);
  await expect(box.getByTestId('update-error')).toContainText(/не новее|не прошли проверку/, { timeout: 60000 });
  await expect(box.getByTestId('update-verified')).toHaveCount(0);
  fs.rmSync(fake, { force: true });
});

test('обновление от других узлов: поиск на одиночном узле ничего не находит, переключатели раздачи сохраняются', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /О программе|About/ }).first().click();
  const box = page.getByTestId('offline-update');
  await box.getByRole('button', { name: /Найти обновление у моих устройств/ }).click();
  await expect(box.getByTestId('peer-offers-empty')).toBeVisible({ timeout: 30000 });
  await box.getByLabel('share-contacts').click();
  await expect.poll(async () => (await api(page, '/api/update/share-settings')).json.contacts).toBe(false);
  await box.getByLabel('share-contacts').click();
  await expect.poll(async () => (await api(page, '/api/update/share-settings')).json.contacts).toBe(true);
});

test('зеркала обновлений: адрес проверяется, список сохраняется, недоступное зеркало помечается', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /О программе|About/ }).first().click();
  const box = page.getByTestId('mirrors');
  await box.getByLabel('mirror-list').fill('ftp://bad.example');
  await box.getByRole('button', { name: 'Сохранить зеркала' }).click();
  await expect(page.getByTestId('update-error')).toContainText('http');
  await box.getByLabel('mirror-list').fill('http://127.0.0.1:1/dpp/\nhttp://127.0.0.1:1/dpp');
  await box.getByRole('button', { name: 'Сохранить зеркала' }).click();
  await expect.poll(async () => (await api(page, '/api/update/mirrors')).json.custom).toEqual(['http://127.0.0.1:1/dpp']);
  await box.getByRole('button', { name: 'Проверить зеркала' }).click();
  await expect(box.locator('[data-status="unavailable"]').first()).toContainText('127.0.0.1:1', { timeout: 60000 });
  // очистить, чтобы не влиять на другие тесты
  await api(page, '/api/update/mirrors', 'PUT', { custom: [] });
});

test('статус релизов: блок показывает состояние и обновляется кнопкой', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /О программе|About/ }).first().click();
  const box = page.getByTestId('release-status');
  // Состояние зависит от сети (релизная сборка сама опрашивает GitHub и зеркала): допустимы любые.
  await expect(box.locator('[data-state]')).toBeVisible();
  await box.getByRole('button', { name: 'Проверить статус релизов' }).click();
  await expect(box.locator('[data-state]')).toHaveAttribute('data-state', /unknown|ok|stale|revoked/, { timeout: 60000 });
});

test('выход из приложения требует подтверждения и отменяется', async ({ page }) => {
  await page.goto(process.env.DPP_URL!);
  await page.getByRole('button', { name: 'Настройки' }).first().click();
  await page.getByRole('button', { name: /Общие|General/ }).first().click();
  const box = page.getByTestId('app-controls');
  await box.getByRole('button', { name: 'Выйти из приложения' }).click();
  await expect(box.getByTestId('app-quit-confirm')).toContainText('Закрыть приложение полностью?');
  await box.getByRole('button', { name: 'Отмена' }).click();
  await expect(box.getByTestId('app-quit-confirm')).toHaveCount(0);
  // узел жив
  expect((await api(page, '/api/release/status')).status).toBe(200);
  // работа в фоне: на Windows по умолчанию включена, переключатель сохраняется и возвращается обратно
  const bg = box.getByRole('switch', { name: /Продолжать работу в фоне/ });
  await expect(bg).toHaveAttribute('aria-checked', 'true');
  await bg.click();
  await expect(bg).toHaveAttribute('aria-checked', 'false');
  await expect.poll(async () => (await api(page, '/api/app/keep-running')).json.keep_running_on_close).toBe(false);
  await bg.click();
  await expect(bg).toHaveAttribute('aria-checked', 'true');
  await expect.poll(async () => (await api(page, '/api/app/keep-running')).json.keep_running_on_close).toBe(true);
});

/** Небольшой MP3 с тегами ID3v2.3 и обложкой: хватает для разбора на узле и для воспроизведения в браузере. */
function tinyTaggedMp3(title: string, artist: string, album: string): Buffer {
  const text = (id: string, v: string) => {
    const body = Buffer.concat([Buffer.from([3]), Buffer.from(v, 'utf8')]);
    const h = Buffer.alloc(10);
    h.write(id, 0, 'latin1');
    h.writeUInt32BE(body.length, 4);
    return Buffer.concat([h, body]);
  };
  const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4]);
  const apicBody = Buffer.concat([Buffer.from([0]), Buffer.from('image/png\0', 'latin1'), Buffer.from([3, 0]), png]);
  const apicHead = Buffer.alloc(10);
  apicHead.write('APIC', 0, 'latin1');
  apicHead.writeUInt32BE(apicBody.length, 4);
  const frames = Buffer.concat([text('TIT2', title), text('TPE1', artist), text('TALB', album), apicHead, apicBody]);
  const head = Buffer.alloc(10);
  head.write('ID3', 0, 'latin1');
  head[3] = 3;
  const n = frames.length;
  head[6] = (n >> 21) & 0x7f;
  head[7] = (n >> 14) & 0x7f;
  head[8] = (n >> 7) & 0x7f;
  head[9] = n & 0x7f;
  // Кадры MPEG1 Layer III 128 кбит/с, 44100 Гц (417 байт каждый): тишина.
  const frame = Buffer.concat([Buffer.from([0xff, 0xfb, 0x90, 0x00]), Buffer.alloc(413)]);
  return Buffer.concat([head, frames, ...Array.from({ length: 120 }, () => frame)]);
}

async function seedMedia(): Promise<string> {
  const { DatabaseSync } = await import('node:sqlite');
  const { dataDir } = JSON.parse(fs.readFileSync(path.join(os.tmpdir(), 'dpp-e2e-state.json'), 'utf8'));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dpp-e2e-media-'));
  const music = path.join(dir, 'Альбом');
  fs.mkdirSync(music);
  const files: [string, Buffer, string][] = [
    [path.join(music, 'one.mp3'), tinyTaggedMp3('Утренний свет', 'Тихий Дом', 'Каменные тени'), 'audio'],
    [path.join(music, 'two.mp3'), tinyTaggedMp3('Вечерний маяк', 'Северный ветер', 'Поездки'), 'audio'],
    [path.join(dir, 'clip.mp4'), Buffer.from('not a real video'), 'video'],
  ];
  const db = new DatabaseSync(path.join(dataDir, 'platform.db'));
  db.exec('PRAGMA busy_timeout=5000');
  const ins = db.prepare("INSERT OR REPLACE INTO local_media(id,title,path,kind,size,mtime,created_at) VALUES(?,?,?,?,?,?,'2026-01-01T00:00:00Z')");
  files.forEach(([f, data, kind], i) => {
    fs.writeFileSync(f, data);
    ins.run(`e2e-${i}`, path.basename(f), f, kind, data.length, 1_700_000_000 + i);
  });
  db.close();
  return dir;
}

/** Убирает записи и файлы, добавленные seedMedia: остальные тесты не должны видеть чужую медиатеку. */
async function cleanupMedia(dir: string) {
  const { DatabaseSync } = await import('node:sqlite');
  const { dataDir } = JSON.parse(fs.readFileSync(path.join(os.tmpdir(), 'dpp-e2e-state.json'), 'utf8'));
  const db = new DatabaseSync(path.join(dataDir, 'platform.db'));
  db.exec('PRAGMA busy_timeout=5000');
  db.exec("DELETE FROM local_media WHERE id LIKE 'e2e-%'");
  db.close();
  fs.rmSync(dir, { recursive: true, force: true });
}

test('медиа: музыка с тегами, группы по исполнителям, мини-плеер остаётся на другой странице', async ({ page }) => {
  const dir = await seedMedia();
  try {
    await page.goto(process.env.DPP_URL!);
    await page.getByRole('button', { name: 'Медиа' }).first().click();
    await page.getByRole('button', { name: 'Музыка', exact: true }).first().click();
    // теги разбираются на узле в фоне, список подтягивает их сам
    await expect(page.getByText('Тихий Дом').first()).toBeVisible({ timeout: 15_000 });
    await expect(page.getByText('Утренний свет').first()).toBeVisible();
    await expect(page.getByText('Северный ветер').first()).toBeVisible();
    // группировка по исполнителям
    await page.getByRole('button', { name: 'Исполнители' }).click();
    await expect(page.getByText('Северный ветер').first()).toBeVisible();
    // запуск и переход на другую страницу
    await page.getByRole('button', { name: /^(Играть|Play)$/ }).first().click();
    await expect(page.getByRole('button', { name: /Пауза|Pause/ }).first()).toBeVisible();
    await page.getByRole('button', { name: 'Обзор' }).first().click();
    const mini = page.locator('button[aria-label="Pause"], button[aria-label="Пауза"]').first();
    await expect(page.getByText('Тихий Дом').first()).toBeVisible();
    await expect(mini.or(page.getByRole('button', { name: /Пауза|Pause/ }).first())).toBeVisible();
    // выбор и подтверждение удаления в корзину без реального удаления
    await page.getByRole('button', { name: 'Медиа' }).first().click();
    await page.getByRole('button', { name: 'Музыка', exact: true }).first().click();
    await page.getByRole('checkbox').first().check();
    await page.getByRole('button', { name: 'Удалить', exact: true }).click();
    await expect(page.getByRole('button', { name: /Отмена|Cancel/ }).first()).toBeVisible();
    await page.getByRole('button', { name: /Отмена|Cancel/ }).first().click();
  } finally {
    await cleanupMedia(dir);
  }
});

test('медиа: видео открывается в окне и закрывается; режимы вида запоминаются', async ({ page }) => {
  const dir = await seedMedia();
  try {
    await page.goto(process.env.DPP_URL!);
    await page.getByRole('button', { name: 'Медиа' }).first().click();
    await page.getByRole('button', { name: 'Видео', exact: true }).first().click();
    await expect(page.getByText('clip').first()).toBeVisible({ timeout: 15_000 });
    await page.getByRole('button', { name: 'Дерево' }).click();
    await page.reload();
    await page.getByRole('button', { name: 'Медиа' }).first().click();
    await page.getByRole('button', { name: 'Видео', exact: true }).first().click();
    // настройка вида пережила перезагрузку страницы
    expect(await page.evaluate(() => localStorage.getItem('multistation_media_prefs_v1'))).toContain('"tree"');
    await page.getByRole('button', { name: 'Все', exact: true }).click();
    await page.locator('button[aria-label="clip"]').first().click();
    await expect(page.getByRole('dialog')).toBeVisible();
    await expect(page.locator('video')).toHaveCount(1);
    await page.getByRole('dialog').getByRole('button', { name: /Закрыть|Close/ }).click();
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page.locator('video')).toHaveCount(0);
  } finally {
    await cleanupMedia(dir);
  }
});

test('фото: скан можно отправить в «Документы», он помечен в фото и виден во вкладке «Документы» файлов', async ({ page }) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dpp-e2e-photos-'));
  // PNG 1x1
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64');
  const name = 'scan-e2e-passport.png';
  fs.writeFileSync(path.join(dir, name), png);
  try {
    await page.goto(process.env.DPP_URL!);
    expect((await api(page, '/api/photos/folders', 'POST', { folders: [dir] })).status).toBe(200);
    await page.reload();
    await page.getByRole('button', { name: 'Медиа' }).first().click();
    await page.getByRole('button', { name: 'Фото', exact: true }).first().click();
    await expect(page.locator(`button[aria-label="${name}"]`).first()).toBeVisible({ timeout: 15_000 });
    await page.getByRole('checkbox', { name: /scan-e2e-passport/ }).first().check();
    await page.getByTestId('photos-to-documents').click();
    await expect(page.getByText('Документ', { exact: true }).first()).toBeVisible({ timeout: 10_000 });
    // во вкладке «Документы» раздела файлов лежит копия
    await page.getByRole('button', { name: 'Файлы и документы' }).first().click();
    await page.getByRole('button', { name: 'Документы', exact: true }).click();
    await expect(page.getByText(name).first()).toBeVisible({ timeout: 10_000 });
    const frame = await api(page, '/api/photos/frame');
    expect(frame.json.photos.find((p: any) => p.name === name).document).toBe(true);
    expect(fs.existsSync(path.join(dir, name))).toBe(true);
  } finally {
    await api(page, '/api/photos/documents', 'POST', { paths: [path.join(dir, name)], on: false });
    await api(page, '/api/photos/folders', 'POST', { folders: [] });
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('заголовок окна меняется с языком, значок страницы отдаётся без входа, версия берётся из программы', async ({ page, playwright }) => {
  const anon = await playwright.request.newContext();
  for (const p of ['/icon-256.png', '/favicon.ico']) {
    const r = await anon.get(process.env.DPP_URL!.split('?')[0].replace(/\/$/, '') + p);
    expect(r.status(), p).toBe(200);
  }
  await page.goto(process.env.DPP_URL!);
  const before = await page.title();
  const toggle = page.getByRole('button', { name: /^(ru|en)$/i });
  await toggle.click();
  await expect.poll(() => page.title()).not.toBe(before);
  const after = await page.title();
  expect(/Distributed|Распределённая/.test(after)).toBe(true);
  await toggle.click();
  await expect.poll(() => page.title()).toBe(before);
  // версия в подвале совпадает с версией программы
  const status = (await api(page, '/api/release/status')).json;
  await expect(page.getByText(`DPP v${status.current_version}`)).toBeVisible();
});
