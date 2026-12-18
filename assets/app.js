'use strict';

// Темы оформления (палитры — в style.css, [data-theme="..."]).
const THEMES = [
  { id: 'dark-obsidian', ru: 'Тёмная: обсидиан', en: 'Dark: Obsidian' },
  { id: 'dark-forest', ru: 'Тёмная: лесная', en: 'Dark: Forest' },
  { id: 'dark-espresso', ru: 'Тёмная: эспрессо', en: 'Dark: Espresso' },
  { id: 'dark-nord', ru: 'Тёмная: полярный сланец', en: 'Dark: Nordic Frost' },
  { id: 'dark-amethyst', ru: 'Тёмная: ночной аметист', en: 'Dark: Midnight Amethyst' },
  { id: 'dark-oled', ru: 'Тёмная: OLED-графит', en: 'Dark: True OLED Ruby' },
  { id: 'light-meadow', ru: 'Светлая: луговая', en: 'Light: Meadow' },
  { id: 'light-sky', ru: 'Светлая: небо', en: 'Light: Sky' },
  { id: 'light-amber', ru: 'Светлая: янтарно-коричневая', en: 'Light: Warm Amber' },
  { id: 'light-paper', ru: 'Светлая: тёплая бумага', en: 'Light: Warm Paper' },
  { id: 'light-lavender', ru: 'Светлая: утренняя лаванда', en: 'Light: Soft Lavender' },
  { id: 'light-rose', ru: 'Светлая: пыльная роза', en: 'Light: Dusty Rose' },
];

function getTheme() {
  const saved = localStorage.getItem('dpp_theme');
  return THEMES.some((th) => th.id === saved) ? saved : 'dark-obsidian';
}

function applyTheme(id) {
  document.documentElement.dataset.theme = THEMES.some((th) => th.id === id) ? id : 'dark-obsidian';
}

function setTheme(id) {
  const theme = THEMES.some((th) => th.id === id) ? id : 'dark-obsidian';
  localStorage.setItem('dpp_theme', theme);
  applyTheme(theme);
}

applyTheme(getTheme());

const FONTS = ['sans', 'serif', 'mono'];
const SCALES = ['compact', 'normal', 'large'];

function getFont() {
  const saved = localStorage.getItem('dpp_font');
  return FONTS.includes(saved) ? saved : 'sans';
}
function applyFont(id) {
  document.documentElement.dataset.font = FONTS.includes(id) ? id : 'sans';
}
function setFont(id) {
  localStorage.setItem('dpp_font', FONTS.includes(id) ? id : 'sans');
  applyFont(getFont());
}
function getScale() {
  const saved = localStorage.getItem('dpp_scale');
  return SCALES.includes(saved) ? saved : 'normal';
}
function applyScale(id) {
  document.documentElement.dataset.scale = SCALES.includes(id) ? id : 'normal';
}
function setScale(id) {
  localStorage.setItem('dpp_scale', SCALES.includes(id) ? id : 'normal');
  applyScale(getScale());
}
applyFont(getFont());
applyScale(getScale());

function toggleLightDark() {
  const current = getTheme();
  setTheme(current.startsWith('dark-') ? 'light-paper' : 'dark-obsidian');
  const btn = document.getElementById('theme-toggle');
  if (btn) btn.querySelector('use')?.setAttribute('href', getTheme().startsWith('dark-') ? '#i-moon' : '#i-sun');
  if (S.section === 'security') refreshCurrentSection(true);
}

const S = {
  status: null,
  section: 'dashboard',
  chats: [],
  currentChat: null,
  messages: [],
  notes: [],
  conflicts: [],
  tasks: [],
  library: [],
  devices: [],
  files: [],
  notifications: [],
  media: [],
  backups: [],
  security: null,
};

const TITLES = {
  dashboard: ['dashboard', 'Состояние узла и сети|Node and network status'],
  chats: ['chats', 'Офлайн-очередь и доставка после синхронизации|Offline queue and delivery after sync'],
  notes: ['notes', 'Общие заметки с сохранением конфликтов|Shared notes with conflict preservation'],
  tasks: ['tasks', 'Личные и семейные задачи|Personal and family tasks'],
  library: ['library', 'Книги, фильмы и другие материалы|Books, movies and other items'],
  files: ['files', 'Чанки, реплики и проверка целостности|Chunks, replicas and integrity checks'],
  media: ['media', 'Внешние источники и потоковое воспроизведение|External sources and streaming playback'],
  devices: ['devices', 'Приглашения, доверенные устройства, синхронизация|Invites, trusted devices, sync'],
  search: ['search', 'Полнотекстовый поиск по данным узла|Full-text search across node data'],
  backups: ['backups', 'Снимки базы, проверка и восстановление|Database snapshots, verify and restore'],
  security: ['settings', 'Оформление, язык, пароль, двухфакторное подтверждение|Appearance, language, password, 2FA'],
  calendar: ['calendar', 'Напоминания и события|Reminders and events'],
  projects: ['projects', 'Проекты и документы|Projects and documents'],
  help: ['help', 'Как пользоваться приложением: по шагам и по разделам|How to use the app: step by step and by section'],
};

function sectionTitle(section) {
  const entry = TITLES[section] || [section, ''];
  const key = entry[0];
  // Подзаголовок хранится как 'ru|en' — берём по текущему языку, при отсутствии EN — русский.
  const subs = String(entry[1] || '').split('|');
  const sub = LANG === 'en' ? (subs[1] || subs[0]) : subs[0];
  return [t(key), sub];
}

function esc(value) {
  return String(value ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function fmtDate(iso) {
  if (!iso) return '—';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso);
  return d.toLocaleString('ru-RU', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

function fmtSize(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return n + ' Б';
  if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' КБ';
  return (n / 1024 / 1024).toFixed(2) + ' МБ';
}

function icon(name, cls) {
  return '<svg class="icon' + (cls ? ' ' + cls : '') + '" aria-hidden="true"><use href="#i-' + name + '"></use></svg>';
}

function toast(message, isError) {
  const el = document.getElementById('toast');
  el.innerHTML = icon(isError ? 'alert' : 'check') + '<span>' + esc(message) + '</span>';
  el.className = 'toast' + (isError ? ' err' : '');
  clearTimeout(toast._timer);
  toast._timer = setTimeout(() => el.classList.add('hidden'), 4200);
}

async function apiJson(path, method, body) {
  const opts = { method: method || 'GET', headers: {} };
  if (body !== undefined) {
    opts.headers['Content-Type'] = 'application/json';
    opts.body = JSON.stringify(body);
  }
  const res = await fetch(path, opts);
  let data = null;
  try { data = await res.json(); } catch (_) { /* empty */ }
  if (res.status === 403 && data && data.locked) {
    window.__sessionLocked = true;
    const overlay = document.getElementById('lock-overlay');
    if (overlay) overlay.classList.remove('hidden');
  }
  if (!res.ok) throw new Error((data && data.error) || ('Ошибка ' + res.status));
  return data;
}

async function withBusy(btn, fn) {
  const old = btn ? btn.disabled : false;
  if (btn) btn.disabled = true;
  try { return await fn(); }
  catch (e) { toast(e.message || String(e), true); }
  finally { if (btn) btn.disabled = old; }
}

// ---------- Navigation ----------

function navigate(section) {
  S.section = section;
  toggleNav(false);
  document.querySelectorAll('#nav button').forEach((b) => b.classList.toggle('active', b.dataset.section === section));
  document.querySelectorAll('.section').forEach((s) => s.classList.toggle('active', s.id === 'section-' + section));
  const tt = sectionTitle(section);
  document.getElementById('page-title').textContent = tt[0];
  document.getElementById('page-sub').textContent = tt[1];
  const loaders = {
    dashboard: loadDashboard, chats: loadChats, notes: loadNotes, tasks: loadTasks,
    library: loadLibrary, files: loadFiles, media: loadMedia, devices: loadDevices, backups: loadBackups,
    security: loadSecurity, help: renderHelp, calendar: loadCalendar, projects: loadProjects,
  };
  if (loaders[section]) loaders[section]().catch((e) => toast(e.message, true));
  if (section === 'search') renderSearch();
}

function renderNavLabels() {
  document.querySelectorAll('#nav button').forEach((b) => {
    const span = b.querySelector('span');
    if (span) span.textContent = t(b.dataset.label || b.dataset.section);
  });
}

function toggleNav(force) {
  const open = force === undefined ? !document.body.classList.contains('nav-open') : force;
  document.body.classList.toggle('nav-open', open);
}

// ---------- Командная палитра (Ctrl+K) ----------

const PALETTE_EXTRA = [
  { icon: 'sync', labelRu: 'Синхронизировать', labelEn: 'Sync now', run: () => syncNow(document.querySelector('.sync-btn')) },
  { icon: 'sun', labelRu: 'Переключить светлую / тёмную тему', labelEn: 'Toggle light / dark theme', run: () => toggleLightDark() },
  { icon: 'help', labelRu: 'Справка', labelEn: 'Help', section: 'help' },
];

function paletteEntries() {
  const entries = [];
  document.querySelectorAll('#nav button').forEach((b) => {
    const use = b.querySelector('use');
    const group = b.closest('.nav-group')?.querySelector('.nav-label')?.textContent || '';
    entries.push({
      section: b.dataset.section,
      icon: (use?.getAttribute('href') || '#i-home').replace('#i-', ''),
      label: b.querySelector('span')?.textContent || b.dataset.section,
      sub: group,
    });
  });
  PALETTE_EXTRA.forEach((e) => entries.push({
    ...e,
    icon: e.icon,
    label: LANG === 'en' ? e.labelEn : e.labelRu,
    sub: LANG === 'en' ? 'Action' : 'Действие',
  }));
  return entries;
}

function openPalette() {
  const ov = document.getElementById('palette-overlay');
  if (!ov) return;
  ov.classList.remove('hidden');
  const input = document.getElementById('palette-input');
  input.value = '';
  renderPalette('');
  setTimeout(() => input.focus(), 0);
}

function closePalette() {
  const ov = document.getElementById('palette-overlay');
  if (ov) ov.classList.add('hidden');
}

let paletteShown = [];

function renderPalette(query) {
  const q = String(query || '').trim().toLowerCase();
  const list = document.getElementById('palette-list');
  if (!list) return;
  paletteShown = paletteEntries().filter((e) => !q || (e.label + ' ' + e.sub).toLowerCase().includes(q));
  if (!paletteShown.length) {
    list.innerHTML = '<div class="palette-empty">' + esc(t('paletteEmpty')) + '</div>';
    return;
  }
  list.innerHTML = paletteShown.map((e, i) => `
    <button class="palette-item" data-idx="${i}" onclick="runPalette(this.dataset.idx)">
      <span class="pi-main">${icon(e.icon)}<span><span class="pi-label">${esc(e.label)}</span><br><span class="pi-sub">${esc(e.sub)}</span></span></span>
      ${icon('chevron-right')}
    </button>`).join('');
}

function runPalette(idx) {
  const e = paletteShown[Number(idx)];
  if (!e) return;
  closePalette();
  if (e.section) navigate(e.section);
  else if (e.run) e.run();
}

function paletteKey(ev) {
  if (ev.key === 'Escape') { closePalette(); return; }
  if (ev.key === 'Enter') {
    const first = document.querySelector('#palette-list .palette-item');
    if (first) runPalette(first.dataset.idx);
    return;
  }
  if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') {
    ev.preventDefault();
    const items = [...document.querySelectorAll('#palette-list .palette-item')];
    if (!items.length) return;
    const cur = items.indexOf(document.activeElement);
    const next = ev.key === 'ArrowDown' ? (cur + 1) % items.length : (cur - 1 + items.length) % items.length;
    items[next].focus();
  }
}

document.addEventListener('keydown', (ev) => {
  if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
    ev.preventDefault();
    openPalette();
  } else if (ev.key === 'Escape') {
    closePalette();
    toggleNav(false);
  }
});

function refreshCurrentSection(rerender) {
  const tt = sectionTitle(S.section);
  document.getElementById('page-title').textContent = tt[0];
  document.getElementById('page-sub').textContent = tt[1];
  const loaders = {
    dashboard: loadDashboard, chats: loadChats, notes: loadNotes, tasks: loadTasks,
    library: loadLibrary, files: loadFiles, media: loadMedia, devices: loadDevices, backups: loadBackups,
    security: loadSecurity, calendar: loadCalendar, projects: loadProjects,
  };
  if (rerender && loaders[S.section]) loaders[S.section]().catch(() => {});
  else if (S.section === 'search') renderSearch();
}

async function refreshStatus() {
  S.status = await apiJson('/api/status');
  S.devices = S.status.devices || [];
  const id = S.status.identity;
  document.getElementById('node-chip').innerHTML = '<span class="node-dot"></span><span><b>' + esc(id.name) + '</b><span class="node-id">' + esc(id.device_id.slice(0, 8)) + '…</span></span>';
  const badge = document.getElementById('net-badge');
  if (S.status.network) {
    badge.textContent = LANG === 'en' ? 'network: ' + S.status.network[1] : 'сеть: ' + S.status.network[1];
    badge.className = 'badge ok';
  } else {
    badge.textContent = LANG === 'en' ? 'no group yet' : 'группа ещё не создана';
    badge.className = 'badge warn';
  }
  return S.status;
}

// ---------- Security ----------

async function refreshLockUi() {
  try {
    S.security = await apiJson('/api/security/status');
  } catch (_) {
    S.security = null;
  }
  const overlay = document.getElementById('lock-overlay');
  const locked = S.security && (S.security.password_enabled || S.security.totp_enabled);
  if (locked && window.__sessionLocked) {
    overlay.classList.remove('hidden');
    const hasTotp = S.security.totp_enabled;
    document.getElementById('lock-password').parentElement.style.display = S.security.password_enabled ? '' : 'none';
    document.getElementById('lock-totp').parentElement.style.display = hasTotp ? '' : 'none';
  } else {
    overlay.classList.add('hidden');
  }
}

async function unlockUi(btn) {
  return withBusy(btn, async () => {
    const body = {};
    const pass = document.getElementById('lock-password').value;
    const code = document.getElementById('lock-totp').value.trim();
    if (pass) body.password = pass;
    if (code) {
      if (/^[0-9]{6}$/.test(code)) body.totp_code = code;
      else body.recovery_code = code;
    }
    await apiJson('/api/security/unlock', 'POST', body);
    window.__sessionLocked = false;
    document.getElementById('lock-password').value = '';
    document.getElementById('lock-totp').value = '';
    document.getElementById('lock-overlay').classList.add('hidden');
    toast('Узел разблокирован');
    navigate(S.section);
  });
}

function showRecoveryCodes(codes) {
  const box = document.getElementById('recovery-codes-box');
  if (!box) return;
  box.innerHTML = '<div class="code-list">' + codes.map((c) => `<code>${esc(c)}</code>`).join('') + '</div>' +
    '<div class="muted small">Каждый код работает один раз вместо кода из приложения. Сохраните их в надёжном месте — после закрытия страницы они не будут показаны снова.</div>';
  box.classList.remove('hidden');
}

async function loadSecurity() {
  S.security = await apiJson('/api/security/status');
  const s = S.security;
  const el = document.getElementById('section-security');
  const passBlock = s.password_enabled
    ? `<div class="info-row"><span class="k">Пароль</span><span class="v ok">включён</span></div>
       <div class="stack" style="margin-top:10px">
         <label class="field">Текущий пароль<input id="sec-cur-pass" type="password" autocomplete="current-password"></label>
         <label class="field">Новый пароль (мин. ${s.min_password_len} символов)<input id="sec-new-pass" type="password" autocomplete="new-password"></label>
         <div class="row">
           <button class="btn small" onclick="changePassword(this)">${icon('key')}Сменить пароль</button>
           <button class="btn small danger" onclick="disablePassword(this)">${icon('lock')}Отключить пароль</button>
         </div>
       </div>`
    : `<div class="info-row"><span class="k">Пароль</span><span class="v">не задан — доступ только с этого устройства по сессии</span></div>
       <div class="stack" style="margin-top:10px">
         <label class="field">Пароль (мин. ${s.min_password_len} символов)<input id="sec-new-pass" type="password" autocomplete="new-password"></label>
         <button class="btn small" onclick="setFirstPassword(this)">${icon('key')}Включить пароль</button>
       </div>`;
  const totpBlock = s.totp_enabled
    ? `<div class="info-row"><span class="k">Двухфакторное подтверждение</span><span class="v ok">включено (TOTP, 6 цифр, окно ±30 с)</span></div>
       <div class="info-row"><span class="k">Кодов восстановления осталось</span><span class="v">${s.recovery_codes_left}</span></div>
       <div class="row" style="margin-top:10px">
         <button class="btn small" onclick="regenerateRecovery(this)">${icon('refresh')}Новые коды восстановления</button>
         <button class="btn small danger" onclick="disableTotp(this)">${icon('trash')}Отключить 2FA</button>
       </div>`
    : `<div class="info-row"><span class="k">Двухфакторное подтверждение</span><span class="v">выключено</span></div>
       <div class="stack" style="margin-top:10px" id="totp-setup">
         <button class="btn small" onclick="startTotp(this)">${icon('shield')}Настроить 2FA</button>
         <div id="totp-secret-box" class="hidden"></div>
         <label class="field">Код из приложения для подтверждения<input id="totp-code" inputmode="numeric" placeholder="123456"></label>
         <button class="btn small primary" onclick="confirmTotp(this)">${icon('check')}Подтвердить и включить</button>
       </div>`;
  el.innerHTML = `
    <div class="card" id="settings-language">
      <h2>${icon('globe')}${t('interfaceSettings')}</h2>
      <div class="info-row"><span class="k">${t('language')}</span>
        <span class="v"><span class="lang-switch">
          <button class="btn small lang-btn ${LANG === 'ru' ? 'active' : ''}" data-lang="ru" onclick="setLang('ru')">Русский</button>
          <button class="btn small lang-btn ${LANG === 'en' ? 'active' : ''}" data-lang="en" onclick="setLang('en')">English</button>
        </span></span>
      </div>
      <div class="muted small" style="margin-top:8px">${t('languageHint')}</div>
      <div class="info-row" style="margin-top:10px"><span class="k">${t('theme')}</span>
        <span class="v"><select id="theme-select" onchange="setTheme(this.value)">
          ${THEMES.map((th) => `<option value="${th.id}" ${th.id === getTheme() ? 'selected' : ''}>${LANG === 'en' ? th.en : th.ru}</option>`).join('')}
        </select></span>
      </div>
      <div class="muted small" style="margin-top:8px">${t('themeHint')}</div>
      <div class="info-row" style="margin-top:10px"><span class="k">${t('fontFamily')}</span>
        <span class="v"><select id="font-select" onchange="setFont(this.value)">
          <option value="sans" ${getFont() === 'sans' ? 'selected' : ''}>${t('fontSans')}</option>
          <option value="serif" ${getFont() === 'serif' ? 'selected' : ''}>${t('fontSerif')}</option>
          <option value="mono" ${getFont() === 'mono' ? 'selected' : ''}>${t('fontMono')}</option>
        </select></span>
      </div>
      <div class="info-row" style="margin-top:10px"><span class="k">${t('uiScale')}</span>
        <span class="v"><select id="scale-select" onchange="setScale(this.value)">
          <option value="compact" ${getScale() === 'compact' ? 'selected' : ''}>${t('scaleCompact')}</option>
          <option value="normal" ${getScale() === 'normal' ? 'selected' : ''}>${t('scaleNormal')}</option>
          <option value="large" ${getScale() === 'large' ? 'selected' : ''}>${t('scaleLarge')}</option>
        </select></span>
      </div>
      <div class="info-row" style="margin-top:10px"><span class="k">${t('lightDark')}</span>
        <span class="v"><button class="btn small" onclick="toggleLightDark()">${icon(getTheme().startsWith('dark-') ? 'sun' : 'moon')}${getTheme().startsWith('dark-') ? t('themeLight') : t('themeDark')}</button></span>
      </div>
      <div class="muted small" style="margin-top:8px">${t('appearanceHint')}</div>
    </div>
    <div class="card">
      <h2>${icon('lock')}Вход на этом устройстве</h2>
      <div class="muted small" style="margin-bottom:10px">Пароль и двухфакторное подтверждение защищают локальный веб-интерфейс этого узла. Сетевые узлы продолжают общаться по подписанным запросам независимо от этих настроек. После включения пароля при перезапуске страницы узел попросит пароль заново.</div>
      ${passBlock}
    </div>
    <div class="card">
      <h2>${icon('shield')}Двухфакторное подтверждение</h2>
      ${totpBlock}
    </div>
    <div class="card ${'hidden'}" id="recovery-codes-box"></div>
    <div class="card">
      <h2>${icon('network')}Прокси для внешних подключений</h2>
      <div class="muted small" style="margin-bottom:8px">Если у вас есть свой VPN/прокси или Tor, укажите его здесь: адрес вида <code>socks5://127.0.0.1:1080</code> или <code>http://127.0.0.1:8080</code>. Пусто — напрямую.</div>
      <div class="row" style="flex-wrap:wrap">
        <input id="proxy-url" placeholder="socks5://127.0.0.1:1080" style="flex:1;min-width:220px">
        <button class="btn small primary" onclick="saveProxy(this)">Сохранить</button>
      </div>
    </div>
    <div class="card">
      <h2>${icon('backup')}Пакетный перенос (без сети)</h2>
      <div class="muted small" style="margin-bottom:8px">Экспорт всех событий в JSON-файл для переноса на USB/диск или импорт такого файла с другого устройства.</div>
      <div class="row" style="flex-wrap:wrap">
        <button class="btn small" onclick="exportBundle(this)">${icon('download')}Экспорт пакета</button>
        <label class="btn small">${icon('upload')}Импорт пакета<input type="file" accept="application/json" style="display:none" onchange="importBundle(this)"></label>
      </div>
    </div>`;
  if (!s.password_enabled) document.getElementById('sec-new-pass').focus();
  apiJson('/api/proxy').then((p) => {
    const inp = document.getElementById('proxy-url');
    if (inp) inp.value = p.proxy_url || '';
  }).catch(() => {});
}

async function saveProxy(btn) {
  await withBusy(btn, async () => {
    const url = (document.getElementById('proxy-url').value || '').trim();
    await apiJson('/api/proxy', 'POST', { url });
    toast(url ? 'Прокси сохранён' : 'Прокси отключён');
  });
}

async function exportBundle(btn) {
  await withBusy(btn, async () => {
    const data = await apiJson('/api/bundle/export');
    const blob = new Blob([JSON.stringify(data)], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = 'dpp-bundle-' + new Date().toISOString().slice(0, 10) + '.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    toast('Пакет сохранён: событий ' + (data.events || []).length);
  });
}

async function importBundle(input) {
  const file = input.files && input.files[0];
  if (!file) return;
  try {
    const data = JSON.parse(await file.text());
    const res = await apiJson('/api/bundle/import', 'POST', { events: data.events || [] });
    toast('Импорт: принято ' + res.accepted + ', уже было ' + res.duplicates + (res.errors.length ? ', ошибок ' + res.errors.length : ''));
  } catch (e) { toast('Не удалось импортировать: ' + e.message, true); }
  input.value = '';
}

async function setFirstPassword(btn) {
  return withBusy(btn, async () => {
    const new_password = document.getElementById('sec-new-pass').value;
    await apiJson('/api/security/password', 'POST', { new_password });
    toast('Пароль включён');
    await loadSecurity();
  });
}

async function changePassword(btn) {
  return withBusy(btn, async () => {
    const current_password = document.getElementById('sec-cur-pass').value;
    const new_password = document.getElementById('sec-new-pass').value;
    await apiJson('/api/security/password', 'POST', { current_password, new_password });
    toast('Пароль изменён, остальные сессии закрыты');
    await loadSecurity();
  });
}

async function disablePassword(btn) {
  if (!confirm('Отключить пароль? Локальный интерфейс перестанет требовать пароль.')) return;
  return withBusy(btn, async () => {
    const password = document.getElementById('sec-cur-pass') ? document.getElementById('sec-cur-pass').value : '';
    await apiJson('/api/security/password/disable', 'POST', { password });
    toast('Пароль отключён');
    await loadSecurity();
  });
}

async function startTotp(btn) {
  return withBusy(btn, async () => {
    const password = document.getElementById('sec-cur-pass') ? document.getElementById('sec-cur-pass').value : '';
    const res = await apiJson('/api/security/totp/setup', 'POST', password ? { password } : {});
    const box = document.getElementById('totp-secret-box');
    box.innerHTML = `<div class="info-row"><span class="k">Секрет (base32)</span><span class="v"><code>${esc(res.secret)}</code></span></div>
      <div class="muted small" style="word-break:break-all">Добавьте ключ в приложение-аутентификатор по ссылке: <code>${esc(res.otpauth_uri)}</code></div>`;
    box.classList.remove('hidden');
    toast('Секрет создан, введите код из приложения');
  });
}

async function confirmTotp(btn) {
  return withBusy(btn, async () => {
    const code = document.getElementById('totp-code').value;
    const res = await apiJson('/api/security/totp/enable', 'POST', { code });
    toast('Двухфакторное подтверждение включено');
    showRecoveryCodes(res.recovery_codes || []);
    await loadSecurity();
  });
}

async function disableTotp(btn) {
  if (!confirm('Отключить двухфакторное подтверждение?')) return;
  return withBusy(btn, async () => {
    const password = document.getElementById('sec-cur-pass') ? document.getElementById('sec-cur-pass').value : '';
    await apiJson('/api/security/totp/disable', 'POST', { password });
    toast('Двухфакторное подтверждение отключено');
    await loadSecurity();
  });
}

async function regenerateRecovery(btn) {
  return withBusy(btn, async () => {
    const password = document.getElementById('sec-cur-pass') ? document.getElementById('sec-cur-pass').value : '';
    const res = await apiJson('/api/security/recovery/regenerate', 'POST', { password });
    toast('Новые коды восстановления созданы');
    showRecoveryCodes(res.recovery_codes || []);
    await loadSecurity();
  });
}

async function syncNow(btn, peerId) {
  return withBusy(btn, async () => {
    const res = await apiJson('/api/sync/run', 'POST', peerId ? { peer_id: peerId } : {});
    const ok = (res.results || []).filter((r) => r.success).length;
    const bad = (res.results || []).filter((r) => !r.success);
    toast(bad.length ? ('Синхронизировано узлов: ' + ok + ', ошибок: ' + bad.length + ' — ' + bad[0].error) : ('Синхронизация завершена, узлов: ' + ok), bad.length > 0);
    await refreshStatus();
    navigate(S.section);
  });
}

// ---------- Dashboard ----------

async function loadDashboard() {
  await refreshStatus();
  const el = document.getElementById('section-dashboard');
  const st = S.status;
  if (!st.network) {
    el.innerHTML = `
      <div class="card onboarding">
        <div class="eyebrow">${icon('device')}MVP1 · локальный узел</div>
        <div class="hero">
          <div class="hero-icon">${icon('logo')}</div>
          <div>
            <h2 class="hero-title" style="margin:0">Начните с частной сети</h2>
            <p class="hero-sub">Узел работает локально. Создайте сеть на первом устройстве, затем подключите остальные по коду приглашения.</p>
          </div>
        </div>
        <div class="feature-list">
          <div class="feature">${icon('shield')}<span>Подписанный журнал событий и доверенные устройства</span></div>
          <div class="feature">${icon('sync')}<span>Офлайн-правки и сходимость узлов после синхронизации</span></div>
          <div class="feature">${icon('chat')}<span>Чаты с очередью доставки сообщений</span></div>
          <div class="feature">${icon('file')}<span>Файлы чанками по 256 КБ с проверкой SHA-256</span></div>
          <div class="feature">${icon('search')}<span>Полнотекстовый поиск FTS5 по данным узла</span></div>
          <div class="feature">${icon('backup')}<span>Резервные копии базы с проверкой целостности</span></div>
        </div>
        <div class="grid cols-2">
          <div class="stack">
            <label class="field">Название сети<input id="create-net-name" type="text" value="Моя сеть"></label>
            <button class="btn primary" onclick="createNetwork(this)">${icon('plus')}Создать сеть</button>
          </div>
          <div class="stack">
            <label class="field">Код приглашения<textarea id="join-invite-code" placeholder="dpp://invite/..."></textarea></label>
            <button class="btn" onclick="joinNetwork(this)">${icon('network')}Присоединиться</button>
          </div>
        </div>
      </div>`;
    return;
  }
  const c = st.stats;
  const cards = [
    ['activity', 'Событий в журнале', c.events, 'blue'],
    ['note', 'Заметок', c.notes, 'green'],
    ['task', 'Задач', c.tasks, 'violet'],
    ['library', 'Материалов', c.library_items, 'amber'],
    ['chat', 'Сообщений', c.messages, 'cyan'],
    ['file', 'Файлов', c.files, 'rose'],
  ];
  const activePeers = S.devices.filter((d) => d.device_id !== st.identity.device_id && d.status === 'active');
  el.innerHTML = `
    <div class="hero">
      <div class="hero-icon">${icon('activity')}</div>
      <div>
        <div class="eyebrow">${icon('network')}Сеть «${esc(st.network[1])}»</div>
        <h2 class="hero-title" style="margin:0">${esc(st.identity.name)}</h2>
        <p class="hero-sub">Узел запущен, журнал событий и локальные проекции в порядке.</p>
      </div>
    </div>
    <div class="grid cols-3" style="margin-bottom:14px">
      ${cards.map(([ic, l, n, tone]) => `<div class="stat tone-${tone}"><div class="stat-icon">${icon(ic)}</div><div><div class="stat-num">${esc(n)}</div><div class="stat-lbl">${esc(l)}</div></div></div>`).join('')}
    </div>
    <div class="grid cols-2">
      <div class="card">
        <h2>${icon('device')}Узел</h2>
        <div class="info-row"><span class="k">Имя</span><span class="v">${esc(st.identity.name)}</span></div>
        <div class="info-row"><span class="k">ID устройства</span><span class="v"><code>${esc(st.identity.device_id)}</code></span></div>
        <div class="info-row"><span class="k">Веб-интерфейс</span><span class="v">${esc(st.node.local_url)}</span></div>
        <div class="info-row"><span class="k">Адрес для узлов</span><span class="v">${esc(st.node.peer_url)}</span></div>
        <div class="info-row"><span class="k">Каталог данных</span><span class="v"><code>${esc(st.node.data_dir)}</code></span></div>
      </div>
      <div class="card">
        <h2>${icon('network')}Сеть «${esc(st.network[1])}»</h2>
        <div class="info-row"><span class="k">Участников</span><span class="v">${S.devices.filter((d) => d.status === 'active').length} (активных), ${S.devices.filter((d) => d.status !== 'active').length} отозвано</span></div>
        <div class="info-row"><span class="k">Других узлов в сети</span><span class="v">${activePeers.length}</span></div>
        <div class="info-row"><span class="k">Нераспространённых конфликтов заметок</span><span class="v">${c.conflicts}</span></div>
        <div class="row" style="margin-top:12px">
          <button class="btn primary small" onclick="syncNow(this)">${icon('sync')}Синхронизировать всё</button>
          <button class="btn small" onclick="navigate('devices')">${icon('key')}Пригласить устройство</button>
        </div>
      </div>
    </div>
    <div class="card">
      <h2>${icon('chevron')}Что можно делать</h2>
      <div class="feature-list">
        <div class="feature">${icon('chat')}<span><b>Чаты</b> — переписка между устройствами сети, офлайн-очередь, статусы «доставлено/прочитано». <button class="btn small" onclick="navigate('chats')">Открыть чаты</button></span></div>
        <div class="feature">${icon('file')}<span><b>Файлы</b> — передача фото, видео и документов частями по 256 КБ с проверкой SHA-256; открытие сети для чтения. <button class="btn small" onclick="navigate('files')">Открыть файлы</button></span></div>
        <div class="feature">${icon('play')}<span><b>Медиа</b> — просмотр видео и фото с узла и потоковое воспроизведение внешних ссылок (MP4/WebM/MP3/HLS) в одном плеере. <button class="btn small" onclick="navigate('media')">Открыть медиа</button></span></div>
        <div class="feature">${icon('network')}<span><b>Устройства и сеть</b> — приглашения, подтверждение новых устройств, LAN/удалённые каналы, синхронизация. <button class="btn small" onclick="navigate('devices')">Открыть сеть</button></span></div>
        <div class="feature">${icon('shield')}<span><b>Безопасность</b> — пароль, двухфакторный код, коды восстановления, язык интерфейса. <button class="btn small" onclick="navigate('security')">Открыть безопасность</button></span></div>
        <div class="feature">${icon('note')}<span><b>Заметки, задачи, библиотека, поиск</b> — общие данные сети с синхронизацией и разрешением конфликтов.</span></div>
        <div class="feature">${icon('activity')}<span><b>Видеосвязь и звонки</b> — в разработке (в LAN-канале возможность уже заложена).</span></div>
      </div>
    </div>`;
}

async function createNetwork(btn) {
  return withBusy(btn, async () => {
    const name = document.getElementById('create-net-name').value.trim() || 'Моя сеть';
    await apiJson('/api/network/create', 'POST', { name });
    toast('Сеть создана');
    await loadDashboard();
  });
}

async function joinNetwork(btn) {
  return withBusy(btn, async () => {
    const code = document.getElementById('join-invite-code').value.trim();
    if (!code) throw new Error('Вставьте код приглашения');
    const res = await apiJson('/api/network/join', 'POST', { invite_code: code });
    if (res.join && res.join.pending) {
      toast('Запрос на вступление отправлен. Владелец сети должен подтвердить устройство в разделе «Устройства и сеть», затем нажмите «Присоединиться» ещё раз.', true);
      return;
    }
    const sync = res.sync || [];
    const bad = sync.filter((r) => !r.success);
    toast(bad.length ? ('Вступили в сеть, но синхронизация с ошибкой: ' + bad[0].error) : 'Вступили в сеть и синхронизировались', bad.length > 0);
    await loadDashboard();
  });
}

// ---------- Notes ----------

async function loadNotes() {
  const [notes, conflicts] = await Promise.all([apiJson('/api/notes'), apiJson('/api/note-conflicts')]);
  S.notes = notes.notes;
  S.conflicts = conflicts.conflicts;
  renderNotes();
}

function renderNotes() {
  const el = document.getElementById('section-notes');
  const editing = S.notes.find((n) => n.note_id === S.editingNoteId);
  el.innerHTML = `
    <div class="card">
      <h2>${icon(editing ? 'edit' : 'note')}${editing ? 'Редактирование заметки' : 'Новая заметка'}</h2>
      <div class="stack">
        <label class="field">Заголовок<input id="note-title" type="text" value="${esc(editing ? editing.title : '')}" placeholder="Например, планы на выходные"></label>
        <label class="field">Текст<textarea id="note-body" placeholder="Текст заметки">${esc(editing ? editing.body : '')}</textarea></label>
        <div class="row">
          <button class="btn primary" onclick="saveNote(this)">${icon(editing ? 'check' : 'plus')}${editing ? 'Сохранить' : 'Создать'}</button>
          ${editing ? `<button class="btn" onclick="cancelNoteEdit()">${icon('chevron')}Отмена</button>` : ''}
        </div>
      </div>
    </div>
    <div class="card">
      <h2>${icon('note')}Заметки <span class="pill">${S.notes.length}</span></h2>
      <div class="list">
        ${S.notes.length ? S.notes.map((n) => `
          <div class="item">
            <div class="row between">
              <div class="title">${esc(n.title || 'Без названия')}</div>
              <div class="row">
                <button class="btn small" data-id="${esc(n.note_id)}" onclick="editNote(this.dataset.id)">${icon('edit')}Изменить</button>
                <button class="btn small danger" data-id="${esc(n.note_id)}" onclick="deleteNote(this.dataset.id)">${icon('trash')}Удалить</button>
              </div>
            </div>
            <div class="body">${esc(n.body)}</div>
            <div class="meta">${icon('clock')} изменено ${fmtDate(n.updated_at)} · ${esc(n.updated_by || '')}</div>
          </div>`).join('') : '<div class="empty">Заметок пока нет. Создайте первую — она попадёт в журнал событий и синхронизируется с другими узлами.</div>'}
      </div>
    </div>
    <div class="card">
      <h2>${icon('alert')}Конфликты заметок <span class="pill ${S.conflicts.length ? 'warn' : ''}">${S.conflicts.length}</span></h2>
      ${S.conflicts.length ? S.conflicts.map((c) => `
        <div class="item" style="margin-bottom:8px">
          <div class="title">Заметка ${esc(c.note_id.slice(0, 8))}…</div>
          <div class="meta">Обнаружен ${fmtDate(c.detected_at)}. Победа: ${esc(c.kept_device_id.slice(0, 8))}… (${fmtDate(c.kept_updated_at)}), альтернатива: ${esc(c.incoming_device_id.slice(0, 8))}… (${fmtDate(c.incoming_updated_at)}).</div>
          <div class="grid cols-2" style="margin-top:8px">
            <div class="card" style="margin:0"><h3>Сохранено: ${esc(c.kept_title)}</h3><div class="body">${esc(c.kept_body)}</div></div>
            <div class="card" style="margin:0"><h3>Отклонённая версия: ${esc(c.incoming_title)}</h3><div class="body">${esc(c.incoming_body)}</div></div>
          </div>
        </div>`).join('') : '<div class="empty">Конфликтов нет. Если два узла изменят одну заметку офлайн, обе версии сохранятся здесь.</div>'}
    </div>`;
}

function editNote(id) {
  S.editingNoteId = id;
  renderNotes();
  window.scrollTo({ top: 0, behavior: 'smooth' });
}
function cancelNoteEdit() { S.editingNoteId = null; renderNotes(); }

async function saveNote(btn) {
  return withBusy(btn, async () => {
    const title = document.getElementById('note-title').value.trim();
    const body = document.getElementById('note-body').value;
    if (!title) throw new Error('Введите заголовок заметки');
    if (S.editingNoteId) {
      await apiJson('/api/notes/' + encodeURIComponent(S.editingNoteId), 'PATCH', { title, body });
      S.editingNoteId = null;
    } else {
      await apiJson('/api/notes', 'POST', { title, body });
    }
    toast('Заметка сохранена');
    await loadNotes();
    await refreshStatus();
  });
}

async function deleteNote(id) {
  if (!confirm('Удалить заметку?')) return;
  try {
    await apiJson('/api/notes/' + encodeURIComponent(id), 'DELETE');
    toast('Заметка удалена');
    await loadNotes();
    await refreshStatus();
  } catch (e) { toast(e.message, true); }
}

// ---------- Tasks ----------

async function loadTasks() {
  S.tasks = (await apiJson('/api/tasks')).tasks;
  renderTasks();
}

function renderTasks() {
  const el = document.getElementById('section-tasks');
  const editing = S.tasks.find((t) => t.task_id === S.editingTaskId);
  el.innerHTML = `
    <div class="card">
      <h2>${icon(editing ? 'edit' : 'task')}${editing ? 'Редактирование задачи' : 'Новая задача'}</h2>
      <div class="grid cols-3">
        <label class="field" style="grid-column: span 2">Название<input id="task-title" type="text" value="${esc(editing ? editing.title : '')}"></label>
        <label class="field">Срок<input id="task-due" type="date" value="${esc(editing && editing.due_date ? editing.due_date.slice(0, 10) : '')}"></label>
      </div>
      <label class="field" style="margin-top:8px">Заметка<textarea id="task-notes" style="min-height:60px">${esc(editing ? editing.notes : '')}</textarea></label>
      <div class="row" style="margin-top:10px">
        <button class="btn primary" onclick="saveTask(this)">${icon(editing ? 'check' : 'plus')}${editing ? 'Сохранить' : 'Добавить'}</button>
        ${editing ? `<button class="btn" onclick="cancelTaskEdit()">${icon('chevron')}Отмена</button>` : ''}
      </div>
    </div>
    <div class="card">
      <h2>${icon('task')}Задачи <span class="pill">${S.tasks.length}</span></h2>
      <div class="list">
        ${S.tasks.length ? S.tasks.map((t) => `
          <div class="item">
            <div class="row between">
              <label class="row" style="cursor:pointer">
                <input type="checkbox" style="width:auto" ${t.done ? 'checked' : ''} data-id="${esc(t.task_id)}" onchange="toggleTask(this.dataset.id)">
                <span class="title" style="${t.done ? 'text-decoration:line-through;color:var(--muted)' : ''}">${esc(t.title)}</span>
              </label>
              <div class="row">
                <button class="btn small" data-id="${esc(t.task_id)}" onclick="editTask(this.dataset.id)">${icon('edit')}Изменить</button>
                <button class="btn small danger" data-id="${esc(t.task_id)}" onclick="deleteTask(this.dataset.id)">${icon('trash')}Удалить</button>
              </div>
            </div>
            ${t.notes ? `<div class="body">${esc(t.notes)}</div>` : ''}
            <div class="meta">${t.due_date ? icon('clock') + ' срок ' + esc(t.due_date.slice(0, 10)) + ' · ' : ''}изменено ${fmtDate(t.updated_at)}</div>
          </div>`).join('') : '<div class="empty">Задач нет.</div>'}
      </div>
    </div>`;
}

function editTask(id) { S.editingTaskId = id; renderTasks(); }
function cancelTaskEdit() { S.editingTaskId = null; renderTasks(); }

async function saveTask(btn) {
  return withBusy(btn, async () => {
    const title = document.getElementById('task-title').value.trim();
    if (!title) throw new Error('Введите название задачи');
    const dueRaw = document.getElementById('task-due').value;
    const notes = document.getElementById('task-notes').value;
    const editing = S.tasks.find((t) => t.task_id === S.editingTaskId);
    const payload = { title, done: editing ? editing.done : false, due_date: dueRaw || null, notes };
    if (editing) {
      await apiJson('/api/tasks/' + encodeURIComponent(editing.task_id), 'PATCH', payload);
      S.editingTaskId = null;
    } else {
      await apiJson('/api/tasks', 'POST', payload);
    }
    toast('Задача сохранена');
    await loadTasks();
  });
}

async function toggleTask(id) {
  const t = S.tasks.find((x) => x.task_id === id);
  if (!t) return;
  try {
    await apiJson('/api/tasks/' + encodeURIComponent(id), 'PATCH', { title: t.title, done: !t.done, due_date: t.due_date, notes: t.notes });
    await loadTasks();
  } catch (e) { toast(e.message, true); await loadTasks(); }
}

async function deleteTask(id) {
  if (!confirm('Удалить задачу?')) return;
  try {
    await apiJson('/api/tasks/' + encodeURIComponent(id), 'DELETE');
    toast('Задача удалена');
    await loadTasks();
  } catch (e) { toast(e.message, true); }
}

// ---------- Library ----------

const KIND_LABELS = { book: 'Книга', film: 'Фильм', series: 'Сериал', game: 'Игра', course: 'Курс', other: 'Другое' };
const STATUS_LABELS = { wishlist: 'Хочу', planned: 'В планах', in_progress: 'Изучаю', done: 'Готово' };
const PRIORITY_LABELS = { low: 'Низкий', normal: 'Обычный', high: 'Высокий' };

async function loadLibrary() {
  S.library = (await apiJson('/api/library')).items;
  renderLibrary();
}

function renderLibrary() {
  const el = document.getElementById('section-library');
  const editing = S.library.find((i) => i.item_id === S.editingItemId);
  const options = (map, current) => Object.entries(map).map(([k, v]) => `<option value="${k}" ${k === current ? 'selected' : ''}>${v}</option>`).join('');
  el.innerHTML = `
    <div class="card">
      <h2>${icon(editing ? 'edit' : 'library')}${editing ? 'Редактирование материала' : 'Добавить в библиотеку'}</h2>
      <div class="grid cols-4">
        <label class="field" style="grid-column: span 2">Название<input id="lib-title" type="text" value="${esc(editing ? editing.title : '')}"></label>
        <label class="field">Тип<select id="lib-kind">${options(KIND_LABELS, editing ? editing.kind : 'book')}</select></label>
        <label class="field">Статус<select id="lib-status">${options(STATUS_LABELS, editing ? editing.status : 'wishlist')}</select></label>
        <label class="field">Приоритет<select id="lib-priority">${options(PRIORITY_LABELS, editing ? editing.priority : 'normal')}</select></label>
        <label class="field">Оценка (1–10)<input id="lib-rating" type="number" min="0" max="10" value="${editing && editing.rating != null ? esc(editing.rating) : ''}"></label>
        <label class="field" style="grid-column: span 2">Заметка<input id="lib-notes" type="text" value="${esc(editing ? editing.notes : '')}"></label>
      </div>
      <div class="row" style="margin-top:10px">
        <button class="btn primary" onclick="saveLibrary(this)">${icon(editing ? 'check' : 'plus')}${editing ? 'Сохранить' : 'Добавить'}</button>
        ${editing ? `<button class="btn" onclick="cancelLibraryEdit()">${icon('chevron')}Отмена</button>` : ''}
      </div>
    </div>
    <div class="card">
      <h2>${icon('library')}Материалы <span class="pill">${S.library.length}</span></h2>
      <div class="list">
        ${S.library.length ? S.library.map((i) => `
          <div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(i.title)}</span>
                <span class="pill">${esc(KIND_LABELS[i.kind] || i.kind)}</span>
                <span class="pill ${i.status === 'done' ? 'ok' : i.status === 'wishlist' ? 'warn' : ''}">${esc(STATUS_LABELS[i.status] || i.status)}</span>
                <span class="pill">${esc(PRIORITY_LABELS[i.priority] || i.priority)}</span>
                ${i.rating != null ? `<span class="pill">★ ${esc(i.rating)}/10</span>` : ''}
              </div>
              <div class="row">
                <button class="btn small" data-id="${esc(i.item_id)}" onclick="editLibrary(this.dataset.id)">${icon('edit')}Изменить</button>
                <button class="btn small danger" data-id="${esc(i.item_id)}" onclick="deleteLibrary(this.dataset.id)">${icon('trash')}Удалить</button>
              </div>
            </div>
            ${i.notes ? `<div class="body">${esc(i.notes)}</div>` : ''}
            <div class="meta">${icon('clock')} изменено ${fmtDate(i.updated_at)} · ${esc(i.updated_by || '')}</div>
          </div>`).join('') : '<div class="empty">Библиотека пуста.</div>'}
      </div>
    </div>`;
}

function editLibrary(id) { S.editingItemId = id; renderLibrary(); window.scrollTo({ top: 0, behavior: 'smooth' }); }
function cancelLibraryEdit() { S.editingItemId = null; renderLibrary(); }

async function saveLibrary(btn) {
  return withBusy(btn, async () => {
    const title = document.getElementById('lib-title').value.trim();
    if (!title) throw new Error('Введите название');
    const ratingRaw = document.getElementById('lib-rating').value;
    const payload = {
      title,
      kind: document.getElementById('lib-kind').value,
      status: document.getElementById('lib-status').value,
      priority: document.getElementById('lib-priority').value,
      rating: ratingRaw === '' ? null : Number(ratingRaw),
      notes: document.getElementById('lib-notes').value,
    };
    if (S.editingItemId) {
      await apiJson('/api/library/' + encodeURIComponent(S.editingItemId), 'PATCH', payload);
      S.editingItemId = null;
    } else {
      await apiJson('/api/library', 'POST', payload);
    }
    toast('Сохранено');
    await loadLibrary();
  });
}

async function deleteLibrary(id) {
  if (!confirm('Удалить материал?')) return;
  try {
    await apiJson('/api/library/' + encodeURIComponent(id), 'DELETE');
    await loadLibrary();
  } catch (e) { toast(e.message, true); }
}

// ---------- Chats ----------

async function loadChats() {
  await refreshStatus();
  const res = await apiJson('/api/chats');
  S.chats = res.chats;
  if (!S.currentChat || !S.chats.some((c) => c.conversation_id === S.currentChat)) {
    S.currentChat = S.chats.length ? S.chats[0].conversation_id : null;
  }
  renderChatsShell();
  renderChatList();
  if (S.currentChat) await loadMessages(S.currentChat);
}

function renderChatsShell() {
  const el = document.getElementById('section-chats');
  if (!document.getElementById('chat-list')) {
    el.innerHTML = `
      <div class="chat-layout">
        <div class="stack">
          <div class="card" style="margin:0">
            <h2>${icon('chat')}Новый чат</h2>
            <div class="stack">
              <input id="chat-new-title" type="text" placeholder="Название чата">
              <button class="btn primary small" onclick="createChat(this)">${icon('plus')}Создать</button>
            </div>
          </div>
          <div id="chat-list" class="chat-list"></div>
        </div>
        <div class="card" style="margin:0">
          <div id="chat-head" class="row between" style="margin-bottom:10px"></div>
          <div id="messages" class="messages"></div>
          <div class="stack">
            <textarea id="message-body" placeholder="Сообщение…" style="min-height:64px" onkeydown="if(event.key==='Enter'&&(event.ctrlKey||event.metaKey))sendMessage(this)"></textarea>
            <div class="row between">
              <span class="muted small">Ctrl+Enter — отправить. Без сети сообщение остаётся в очереди до синхронизации.</span>
              <div class="row" style="gap:8px">
                <button class="btn small" id="voice-btn" onclick="toggleVoice(this)">${icon('activity')}Голосовое</button>
                <button class="btn primary" onclick="sendMessage(this)">${icon('send')}Отправить</button>
              </div>
            </div>
          </div>
        </div>
      </div>`;
  }
}

function renderChatList() {
  const list = document.getElementById('chat-list');
  if (!list) return;
  list.innerHTML = S.chats.length ? S.chats.map((c) => `
    <div class="item chat-item ${c.conversation_id === S.currentChat ? 'active' : ''}" data-id="${esc(c.conversation_id)}" onclick="selectChat(this.dataset.id)">
      <div class="row between"><span class="title">${esc(c.title)}</span><span class="pill">${esc(c.message_count)}</span></div>
      <div class="meta">${esc(c.last_body || 'Сообщений пока нет')}</div>
    </div>`).join('') : '<div class="empty">Чатов нет. Создайте первый.</div>';
}

function selectChat(id) {
  S.currentChat = id;
  renderChatList();
  loadMessages(id).catch((e) => toast(e.message, true));
}

async function loadMessages(chatId) {
  const res = await apiJson('/api/chats/' + encodeURIComponent(chatId) + '/messages');
  if (S.currentChat !== chatId) return;
  S.messages = res.messages;
  try { S.files = (await apiJson('/api/files')).files || S.files || []; } catch (_) { /* attachments optional */ }
  const chat = S.chats.find((c) => c.conversation_id === chatId);
  const head = document.getElementById('chat-head');
  if (head) head.innerHTML = `<div class="row" style="gap:8px">${icon('chat')}<b>${esc(chat ? chat.title : 'Чат')}</b></div><button class="btn small" onclick="refreshCurrentChat(this)">${icon('refresh')}Обновить</button>`;
  renderMessages();
  // Отмечаем входящие сообщения чата прочитанными (событие синхронизируется на другие узлы).
  if (S.messages.some((m) => m.sender_device_id !== S.status.identity.device_id && !m.read)) {
    apiJson('/api/chats/' + encodeURIComponent(chatId) + '/read', 'POST', {}).catch(() => {});
  }
}

function renderMessages() {
  const box = document.getElementById('messages');
  if (!box) return;
  const myId = S.status && S.status.identity ? S.status.identity.device_id : '';
  box.innerHTML = S.messages.length ? S.messages.map((m) => {
    const mine = m.sender_device_id === myId;
    return `<div class="msg ${mine ? 'mine' : ''}">
      <div class="who">${esc(m.sender_name)} · ${fmtDate(m.created_at)}</div>
      <div class="text">${esc(m.body)}</div>
      ${renderAttachment(m)}
      ${m.reactions ? '<div class="who">' + esc(m.reactions.split(',').map((r) => r.split(':').slice(1).join(':')).join(' ')) + '</div>' : ''}
      ${mine ? `<div class="delivery ${m.read ? 'ok' : m.delivery_status === 'delivered' ? 'ok' : ''}">${icon(m.read ? 'check' : m.delivery_status === 'delivered' ? 'check' : 'clock')}${m.read ? 'прочитано' : m.delivery_status === 'delivered' ? 'доставлено' : 'в очереди'}</div>` : ''}
      <div style="margin-top:4px"><button class="btn small" data-id="${esc(m.message_id)}" onclick="reactToMessage(this.dataset.id)">👍</button></div>
    </div>`;
  }).join('') : '<div class="empty">Сообщений нет. Напишите первое — оно уйдёт в журнал событий и синхронизируется.</div>';
  box.scrollTop = box.scrollHeight;
}

async function createChat(btn) {
  return withBusy(btn, async () => {
    const input = document.getElementById('chat-new-title');
    const title = input.value.trim();
    if (!title) throw new Error('Введите название чата');
    const res = await apiJson('/api/chats', 'POST', { title });
    input.value = '';
    S.currentChat = res.conversation_id;
    toast('Чат создан');
    await loadChats();
  });
}

async function sendMessage(btn) {
  return withBusy(btn, async () => {
    if (!S.currentChat) throw new Error('Сначала создайте чат');
    const box = document.getElementById('message-body');
    const body = box.value.trim();
    if (!body) throw new Error('Введите сообщение');
    await apiJson('/api/chats/' + encodeURIComponent(S.currentChat) + '/messages', 'POST', { body });
    box.value = '';
    const chats = await apiJson('/api/chats');
    S.chats = chats.chats;
    renderChatList();
    await loadMessages(S.currentChat);
  });
}

async function reactToMessage(id) {
  try {
    await apiJson('/api/messages/' + encodeURIComponent(id) + '/reactions', 'POST', { emoji: '👍' });
    await loadMessages(S.currentChat);
  } catch (e) { toast(e.message, true); }
}

async function refreshCurrentChat(btn) {
  return withBusy(btn, async () => {
    const res = await apiJson('/api/chats');
    S.chats = res.chats;
    renderChatList();
    if (S.currentChat) await loadMessages(S.currentChat);
  });
}

function renderAttachment(m) {
  if (!m.attachment_hash) return '';
  const f = (S.files || []).find((x) => x.hash === m.attachment_hash);
  if (!f) return `<div class="who">${icon('file')}Вложение недоступно локально</div>`;
  const url = '/api/files/' + encodeURIComponent(f.file_id) + '/download';
  const kind = m.attachment_kind || 'file';
  if (kind === 'voice' || kind === 'audio' || (f.mime || '').startsWith('audio/')) {
    return `<div style="margin-top:6px"><audio controls preload="none" src="${url}" style="max-width:100%"></audio></div>`;
  }
  if (kind === 'photo' || (f.mime || '').startsWith('image/')) {
    return `<div style="margin-top:6px"><a href="${url}" target="_blank" rel="noopener"><img src="${url}" alt="${esc(f.name)}" style="max-width:100%;max-height:280px;border-radius:8px"></a></div>`;
  }
  if (kind === 'video' || (f.mime || '').startsWith('video/')) {
    return `<div style="margin-top:6px"><video controls preload="metadata" src="${url}" style="max-width:100%;max-height:280px;border-radius:8px"></video></div>`;
  }
  return `<div style="margin-top:6px"><a class="btn small" href="${url}" target="_blank" rel="noopener">${icon('download')}${esc(f.name)}</a></div>`;
}

let voiceRecorder = null;
let voiceChunks = [];

async function toggleVoice(btn) {
  if (voiceRecorder && voiceRecorder.state === 'recording') {
    voiceRecorder.stop();
    return;
  }
  if (!S.currentChat) { toast('Сначала создайте чат', true); return; }
  if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia || typeof MediaRecorder === 'undefined') {
    toast('Запись голоса недоступна в этом браузере', true);
    return;
  }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    voiceChunks = [];
    voiceRecorder = new MediaRecorder(stream);
    const startedAt = Date.now();
    voiceRecorder.ondataavailable = (e) => { if (e.data && e.data.size) voiceChunks.push(e.data); };
    voiceRecorder.onstop = async () => {
      stream.getTracks().forEach((t) => t.stop());
      const label = document.getElementById('voice-btn');
      if (label) label.textContent = 'Голосовое';
      const blob = new Blob(voiceChunks, { type: voiceRecorder.mimeType || 'audio/webm' });
      voiceRecorder = null;
      if (!blob.size || Date.now() - startedAt < 400) return;
      try {
        const res = await fetch('/api/files?name=' + encodeURIComponent('voice-' + Date.now() + '.webm') + '&mime=' + encodeURIComponent(blob.type) + '&share=true', { method: 'POST', body: blob });
        const data = await res.json();
        if (!res.ok) throw new Error((data && data.error) || 'Ошибка загрузки');
        await apiJson('/api/chats/' + encodeURIComponent(S.currentChat) + '/messages', 'POST', { body: '', attachment_hash: data.hash, attachment_kind: 'voice' });
        await loadMessages(S.currentChat);
      } catch (e) { toast(e.message, true); }
    };
    voiceRecorder.start();
    if (btn) btn.textContent = '⏹ Остановить запись';
  } catch (e) {
    toast('Нет доступа к микрофону', true);
  }
}

// ---------- Notifications ----------

async function refreshNotifications() {
  try {
    const res = await apiJson('/api/notifications');
    const badge = document.getElementById('notif-count');
    if (badge) {
      badge.textContent = res.unread > 99 ? '99+' : String(res.unread);
      badge.classList.toggle('hidden', !res.unread);
    }
    S.notifications = res.notifications || [];
    const panel = document.getElementById('notif-panel');
    if (panel && !panel.classList.contains('hidden')) renderNotifications();
  } catch (_) { /* silent */ }
}

function renderNotifications() {
  const panel = document.getElementById('notif-panel');
  if (!panel) return;
  const items = S.notifications || [];
  panel.innerHTML = `<div class="row between" style="margin-bottom:8px"><b>Уведомления</b><button class="btn small" onclick="markAllNotifications()">Прочитать все</button></div>` +
    (items.length ? items.map((n) => `<div class="item ${n.read_at ? '' : 'active'}" onclick="markNotificationRead('${esc(n.notification_id)}')">
      <div class="title">${esc(n.title)}</div><div class="meta">${esc(n.body)} · ${fmtDate(n.created_at)}</div></div>`).join('')
      : '<div class="empty">Уведомлений пока нет.</div>');
}

function toggleNotifications() {
  const panel = document.getElementById('notif-panel');
  if (!panel) return;
  panel.classList.toggle('hidden');
  if (!panel.classList.contains('hidden')) {
    apiJson('/api/notifications').then((res) => { S.notifications = res.notifications || []; renderNotifications(); }).catch((e) => toast(e.message, true));
  }
}

async function markNotificationRead(id) {
  try {
    await apiJson('/api/notifications/' + encodeURIComponent(id) + '/read', 'POST', {});
    await refreshNotifications();
    renderNotifications();
  } catch (e) { toast(e.message, true); }
}

async function markAllNotifications() {
  try {
    await apiJson('/api/notifications/read-all', 'POST', {});
    await refreshNotifications();
    renderNotifications();
  } catch (e) { toast(e.message, true); }
}

// ---------- Files ----------

async function loadFiles() {
  await refreshStatus();
  S.files = (await apiJson('/api/files')).files;
  renderFiles();
}

function mediaKind(name) {
  const ext = (name || '').split('.').pop().toLowerCase();
  if (['mp4', 'm4v', 'webm', 'mov', 'ogv', 'mkv'].includes(ext)) return 'video';
  if (['mp3', 'wav', 'ogg', 'oga', 'm4a', 'flac', 'aac', 'opus'].includes(ext)) return 'audio';
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'avif'].includes(ext)) return 'image';
  return '';
}

function openPlayer(id, name) {
  const kind = mediaKind(name);
  if (!kind) return;
  const mode = mediaMode(kind);
  if (mode === 'external') return openExternal(id, name, kind);
  if (mode === 'ask') return showMediaMenu({ preventDefault() {}, clientX: innerWidth / 2, clientY: innerHeight / 2 }, id, name, kind);
  openPlayerUrl('/api/files/' + encodeURIComponent(id) + '/stream', name, kind);
}

// Настройки плеера: как открывать медиа (внутренний/внешний/спрашивать).
function mediaPrefs() {
  try { return JSON.parse(localStorage.getItem('dpp-player') || '{}'); } catch (_) { return {}; }
}
function saveMediaPrefs(p) { localStorage.setItem('dpp-player', JSON.stringify(p)); }
function mediaMode(kind) {
  const p = mediaPrefs();
  return (p.byType && p.byType[kind]) || p.mode || 'internal';
}
function openExternal(id, name, kind) {
  const url = id && !/^[a-z]+:\/\//i.test(id)
    ? location.origin + '/api/files/' + encodeURIComponent(id) + '/stream'
    : id;
  window.open(url, '_blank', 'noopener');
  rememberMode(kind, 'external');
}
function rememberMode(kind, mode) {
  const p = mediaPrefs();
  p.byType = p.byType || {};
  p.byType[kind] = mode;
  saveMediaPrefs(p);
}

// Контекстное меню (правый клик) для файла/источника.
function showMediaMenu(ev, id, name, kind) {
  ev.preventDefault();
  document.getElementById('media-menu')?.remove();
  const isStream = /^[a-z]+:\/\//i.test(id || '');
  const src = isStream ? id : location.origin + '/api/files/' + encodeURIComponent(id) + '/stream';
  const menu = document.createElement('div');
  menu.id = 'media-menu';
  menu.style.cssText = 'position:fixed;z-index:1000;background:var(--panel,#181d27);border:1px solid var(--line,#2a3140);border-radius:8px;padding:4px;box-shadow:0 4px 16px rgba(0,0,0,.4);min-width:190px';
  const item = (label, fn) => {
    const b = document.createElement('button');
    b.className = 'btn small';
    b.style.cssText = 'display:block;width:100%;text-align:left;border:none;background:none;color:inherit';
    b.textContent = label;
    b.onclick = () => { menu.remove(); fn(); };
    menu.appendChild(b);
  };
  const playInternal = () => (isStream ? openPlayerUrl(src, name, kind) : openPlayerUrl('/api/files/' + encodeURIComponent(id) + '/stream', name, kind));
  item('▶ ' + (kind === 'audio' ? 'Слушать' : 'Смотреть') + ' (внутри)', playInternal);
  item('⧉ Открыть во внешнем плеере', () => { window.open(src, '_blank', 'noopener'); rememberMode(kind, 'external'); });
  item('⧉ Всегда во внешнем для ' + (kind === 'audio' ? 'аудио' : kind === 'video' ? 'видео' : 'фото'), () => { rememberMode(kind, 'external'); window.open(src, '_blank', 'noopener'); });
  if (!isStream) item('⤓ Скачать', () => { location.href = '/api/files/' + encodeURIComponent(id) + '/download'; });
  item('🔗 Копировать ссылку', () => { navigator.clipboard?.writeText(src); toast('Ссылка скопирована'); });
  document.body.appendChild(menu);
  const w = 220, h = menu.offsetHeight || 160;
  menu.style.left = Math.min(ev.clientX, innerWidth - w - 8) + 'px';
  menu.style.top = Math.min(ev.clientY, innerHeight - h - 8) + 'px';
  setTimeout(() => document.addEventListener('click', () => menu.remove(), { once: true }), 0);
}

function openPlayerUrl(src, name, kind) {
  needPluginFor(name);
  const title = document.getElementById('player-title');
  title.textContent = name;
  const body = document.getElementById('player-body');
  PLAYER.ctx?.close?.().catch(() => {});
  PLAYER = { src, name, kind, ctx: null };
  if (kind === 'image') {
    body.innerHTML = `<div id="photo-stage" style="position:relative;overflow:hidden;touch-action:none;display:flex;justify-content:center;align-items:center;max-height:70vh">
      <img id="photo-img" alt="${esc(name)}" draggable="false" src="${esc(src)}" style="max-width:100%;max-height:70vh;border-radius:12px;transition:transform .12s;cursor:zoom-in"
        onerror="this.outerHTML='<div class=&quot;empty&quot;>Не удалось загрузить изображение: файл недоступен на этом узле или формат не поддерживается браузером.</div>'">
    </div>
    <div class="row" style="justify-content:center;gap:6px;margin-top:8px">
      <button class="btn small" onclick="photoZoom(-0.25)">−</button>
      <button class="btn small" onclick="photoZoom(0.25)">+</button>
      <button class="btn small" onclick="photoReset()">100%</button>
      <span class="meta" id="photo-scale">100%</span>
      <button class="btn small" onclick="photoStep(-1)">‹</button>
      <button class="btn small" onclick="photoStep(1)">›</button>
    </div>`;
    bindPhotoGestures();
  } else if (kind === 'audio') {
    body.innerHTML = `<audio controls autoplay preload="metadata" src="${esc(src)}" style="width:100%"></audio>`;
    body.insertAdjacentHTML('beforeend', playerSettingsHtml(false));
    bindPlayerSettings(false);
  } else {
    body.innerHTML = `<video controls autoplay playsinline preload="metadata" src="${esc(src)}"
      onerror="this.insertAdjacentHTML('afterend','<div class=&quot;empty&quot;>Формат видео не поддерживается браузером (например, MKV/MOV) или файл недоступен. Скачайте файл и откройте в плеере.</div>')"></video>`;
    body.insertAdjacentHTML('beforeend', playerSettingsHtml(true));
    bindPlayerSettings(true);
  }
  const media = document.querySelector('#player-body video, #player-body audio');
  if (kind === 'hls' && media && !media.canPlayType('application/vnd.apple.mpegurl')) {
    toast(t('hlsHint'), true);
  }
  const mediaId = arguments.length > 3 ? arguments[3] : null;
  if (media && mediaId) {
    let lastSaved = 0;
    apiJson('/api/media/' + encodeURIComponent(mediaId) + '/position').then((p) => {
      if (p && p.position > 5) {
        media.addEventListener('loadedmetadata', () => { try { media.currentTime = Math.min(p.position, (media.duration || p.position) - 1); } catch (_) { /* ignore */ } }, { once: true });
      }
    }).catch(() => {});
    media.addEventListener('timeupdate', () => {
      if (Math.abs(media.currentTime - lastSaved) < 5) return;
      lastSaved = media.currentTime;
      apiJson('/api/media/' + encodeURIComponent(mediaId) + '/position', 'POST', { position: media.currentTime }).catch(() => {});
    });
  }
  document.getElementById('player-overlay').classList.remove('hidden');
}

// ---------- Настройки плеера: субтитры, скорость, дорожки, качество, эквалайзер ----------
let PLAYER = {};
const EQ_PRESETS = {
  flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  bass: [7, 6, 4, 2, 0, 0, 0, 0, 0, 0],
  vocal: [-2, -1, 0, 2, 4, 4, 3, 2, 1, 0],
  cinema: [4, 3, 1, 0, -1, 1, 2, 3, 4, 4],
};
const EQ_FREQS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

function playerSettingsHtml(isVideo) {
  const p = mediaPrefs();
  const eq = p.eq || { enabled: false, preset: 'flat', bands: EQ_PRESETS.flat.slice(), bass: 0 };
  return `<div id="player-settings" style="margin-top:10px;border-top:1px solid var(--line,#2a3140);padding-top:8px;display:flex;flex-wrap:wrap;gap:10px;align-items:center">
    <label class="muted small">Скорость <select id="pl-speed">
      ${[0.5, 0.75, 1, 1.25, 1.5, 2].map((s) => `<option value="${s}" ${(p.speed || 1) == s ? 'selected' : ''}>${s}×</option>`).join('')}
    </select></label>
    ${isVideo ? `<label class="muted small">Качество <select id="pl-quality">
      ${['auto', 'original', '1080', '720', '480'].map((q) => `<option value="${q}" ${(p.quality || 'auto') === q ? 'selected' : ''}>${q === 'original' ? 'оригинал' : q}</option>`).join('')}
    </select></label>
    <label class="muted small">Аудиодорожка <select id="pl-audio-track"><option value="auto">авто</option></select></label>` : ''}
    <label class="muted small">Субтитры <input type="file" id="pl-subs" accept=".srt,.vtt" style="max-width:170px"></label>
    <label class="muted small">Размер субтитров <select id="pl-sub-size">
      ${['sm', 'md', 'lg'].map((s) => `<option value="${s}" ${(p.subSize || 'md') === s ? 'selected' : ''}>${s === 'sm' ? 'мелкий' : s === 'md' ? 'средний' : 'крупный'}</option>`).join('')}
    </select></label>
    <label class="muted small"><input type="checkbox" id="pl-eq-on" ${eq.enabled ? 'checked' : ''}> Эквалайзер</label>
    <select id="pl-eq-preset" class="small">${Object.keys(EQ_PRESETS).map((k) => `<option value="${k}" ${eq.preset === k ? 'selected' : ''}>${k}</option>`).join('')}</select>
    <label class="muted small">Bass boost <input type="range" id="pl-bass" min="0" max="100" value="${eq.bass || 0}" style="width:90px"></label>
  </div>`;
}

function bindPlayerSettings(isVideo) {
  const media = document.querySelector('#player-body video, #player-body audio');
  if (!media) return;
  const p = mediaPrefs();
  media.playbackRate = p.speed || 1;
  document.getElementById('pl-speed').onchange = (e) => {
    media.playbackRate = parseFloat(e.target.value);
    const q = mediaPrefs(); q.speed = parseFloat(e.target.value); saveMediaPrefs(q);
  };
  const qEl = document.getElementById('pl-quality');
  if (qEl) qEl.onchange = (e) => {
    const q = mediaPrefs(); q.quality = e.target.value; saveMediaPrefs(q);
    toast(e.target.value === 'auto' || e.target.value === 'original' ? 'Качество: ' + e.target.value : 'Качество сохранено; для HLS/DASH применится при следующем открытии');
  };
  if (isVideo && media.audioTracks && media.audioTracks.length > 1) {
    const sel = document.getElementById('pl-audio-track');
    for (let i = 0; i < media.audioTracks.length; i++) {
      const o = document.createElement('option'); o.value = i; o.textContent = media.audioTracks[i].label || ('дорожка ' + (i + 1)); sel.appendChild(o);
    }
    sel.onchange = () => { for (let i = 0; i < media.audioTracks.length; i++) media.audioTracks[i].enabled = String(i) === sel.value; };
  }
  document.getElementById('pl-subs').onchange = async (e) => {
    const f = e.target.files[0];
    if (!f) return;
    let text = await f.text();
    if (/\.srt$/i.test(f.name) || !/^WEBVTT/.test(text.trim())) text = srtToVtt(text);
    media.querySelectorAll('track').forEach((tr) => tr.remove());
    const track = document.createElement('track');
    track.kind = 'subtitles'; track.label = f.name; track.srclang = 'ru'; track.default = true;
    track.src = URL.createObjectURL(new Blob([text], { type: 'text/vtt' }));
    media.appendChild(track);
    track.addEventListener('load', () => { if (media.textTracks[0]) media.textTracks[0].mode = 'showing'; });
    applySubSize();
  };
  document.getElementById('pl-sub-size').onchange = (e) => {
    const q = mediaPrefs(); q.subSize = e.target.value; saveMediaPrefs(q); applySubSize();
  };
  applySubSize();
  const eqOn = document.getElementById('pl-eq-on');
  const eqPreset = document.getElementById('pl-eq-preset');
  const bass = document.getElementById('pl-bass');
  const setupEq = () => {
    if (!eqOn.checked) { qSet('enabled', false); if (PLAYER.ctx) { PLAYER.ctx.close().catch(() => {}); PLAYER.ctx = null; } return; }
    if (!PLAYER.ctx) {
      try {
        const AC = window.AudioContext || window.webkitAudioContext;
        const ctx = new AC();
        const srcNode = ctx.createMediaElementSource(media);
        const filters = EQ_FREQS.map((f) => { const b = ctx.createBiquadFilter(); b.type = 'peaking'; b.frequency.value = f; b.Q.value = 1; return b; });
        const bassFilter = ctx.createBiquadFilter(); bassFilter.type = 'lowshelf'; bassFilter.frequency.value = 120;
        let node = srcNode;
        filters.forEach((f) => { node.connect(f); node = f; });
        node.connect(bassFilter); bassFilter.connect(ctx.destination);
        PLAYER.ctx = ctx; PLAYER.filters = filters; PLAYER.bassFilter = bassFilter; PLAYER.srcNode = srcNode;
      } catch (err) { toast('Эквалайзер недоступен: ' + err.message, true); return; }
    }
    PLAYER.ctx.resume?.();
    applyEq();
  };
  const applyEq = () => {
    const q = mediaPrefs();
    const preset = eqPreset.value;
    const bands = EQ_PRESETS[preset] || EQ_PRESETS.flat;
    q.eq = { enabled: eqOn.checked, preset, bands, bass: parseInt(bass.value, 10) || 0 };
    saveMediaPrefs(q);
    if (!PLAYER.filters) return;
    PLAYER.filters.forEach((f, i) => { f.gain.value = bands[i] || 0; });
    PLAYER.bassFilter.gain.value = (q.eq.bass / 100) * 12;
  };
  eqOn.onchange = setupEq;
  eqPreset.onchange = applyEq;
  bass.oninput = applyEq;
  if (eqOn.checked) setupEq();
}

function qSet(key, value) { const q = mediaPrefs(); q.eq = q.eq || {}; q.eq[key] = value; saveMediaPrefs(q); }
function applySubSize() {
  const size = { sm: '16px', md: '20px', lg: '26px' }[mediaPrefs().subSize || 'md'];
  let st = document.getElementById('sub-style');
  if (!st) { st = document.createElement('style'); st.id = 'sub-style'; document.head.appendChild(st); }
  st.textContent = `video::cue { font-size: ${size}; background: rgba(0,0,0,.65); color: #fff; }`;
}
function srtToVtt(srt) {
  return 'WEBVTT\n\n' + srt.replace(/\r/g, '').replace(/^\d+\s*$/gm, '')
    .replace(/(\d{2}:\d{2}:\d{2}),(\d{3})/g, '$1.$2').trim() + '\n';
}

// ---------- Фото: зум, панорамирование, свайпы, соседние фото ----------
const PHOTO = { scale: 1, x: 0, y: 0, drag: null, touchX: null };
function applyPhotoTransform() {
  const img = document.getElementById('photo-img');
  if (!img) return;
  img.style.transform = `translate(${PHOTO.x}px, ${PHOTO.y}px) scale(${PHOTO.scale})`;
  img.style.cursor = PHOTO.scale > 1 ? 'grab' : 'zoom-in';
  const el = document.getElementById('photo-scale');
  if (el) el.textContent = Math.round(PHOTO.scale * 100) + '%';
}
function photoZoom(delta) {
  PHOTO.scale = Math.min(6, Math.max(1, Math.round((PHOTO.scale + delta) * 100) / 100));
  if (PHOTO.scale === 1) { PHOTO.x = 0; PHOTO.y = 0; }
  applyPhotoTransform();
}
function photoReset() { PHOTO.scale = 1; PHOTO.x = 0; PHOTO.y = 0; applyPhotoTransform(); }
function bindPhotoGestures() {
  const stage = document.getElementById('photo-stage');
  if (!stage) return;
  stage.onwheel = (e) => { e.preventDefault(); photoZoom(e.deltaY < 0 ? 0.25 : -0.25); };
  stage.onpointerdown = (e) => {
    if (PHOTO.scale <= 1) return;
    PHOTO.drag = { x: e.clientX - PHOTO.x, y: e.clientY - PHOTO.y };
    stage.setPointerCapture(e.pointerId);
  };
  stage.onpointermove = (e) => {
    if (!PHOTO.drag) return;
    PHOTO.x = e.clientX - PHOTO.drag.x; PHOTO.y = e.clientY - PHOTO.drag.y;
    applyPhotoTransform();
  };
  stage.onpointerup = () => { PHOTO.drag = null; };
  stage.ontouchstart = (e) => { PHOTO.touchX = e.touches[0].clientX; };
  stage.ontouchend = (e) => {
    if (PHOTO.scale > 1 || PHOTO.touchX === null) return;
    const dx = e.changedTouches[0].clientX - PHOTO.touchX;
    if (Math.abs(dx) > 50) photoStep(dx < 0 ? 1 : -1);
    PHOTO.touchX = null;
  };
  photoReset();
}
function photoStep(dir) {
  const imgs = (S.files || []).filter((f) => mediaKind(f.name) === 'image');
  const cur = imgs.findIndex((f) => (PLAYER.src || '').includes(encodeURIComponent(f.file_id)));
  if (cur < 0 || !imgs.length) return;
  const next = imgs[(cur + dir + imgs.length) % imgs.length];
  openPlayer(next.file_id, next.name);
}

async function loadMedia() {
  S.media = (await apiJson('/api/media')).sources || [];
  renderMedia();
}

function renderMedia() {
  const el = document.getElementById('section-media');
  el.innerHTML = `
    <div class="card">
      <h2>${icon('plus')}${t('addExternalSource')}</h2>
      <div class="row">
        <input id="media-title" class="grow" placeholder="${esc(t('titleOptional'))}">
        <input id="media-url" class="grow" placeholder="${esc(t('urlPlaceholder'))}">
        <button class="btn primary" onclick="addMedia(this)">${icon('plus')}${t('add')}</button>
      </div>
      <div class="muted small" style="margin-top:8px">${esc(t('externalHint'))}</div>
    </div>
    <div class="card">
      <h2>${icon('play')}${t('sources')} <span class="pill">${S.media.length}</span></h2>
      <div class="row between" style="margin-bottom:8px;flex-wrap:wrap;gap:6px">
        <label class="muted small">Открывать медиа:
          <select onchange="(p=>{p.mode=this.value;saveMediaPrefs(p)})(mediaPrefs());toast('Сохранено')">
            ${['internal', 'external', 'ask'].map((m) => `<option value="${m}" ${mediaPrefs().mode === m || (!mediaPrefs().mode && m === 'internal') ? 'selected' : ''}>${m === 'internal' ? 'внутренним плеером' : m === 'external' ? 'внешним плеером' : 'спрашивать (правый клик)'}</option>`).join('')}
          </select>
        </label>
      </div>
      <div class="list">
        ${S.media.length ? S.media.map((m) => {
          const label = m.kind === 'audio' ? t('listen') : t('watch');
          const kindLabel = m.kind === 'hls' ? 'HLS' : (m.kind === 'audio' ? t('kindAudio') : t('kindVideo'));
          return `<div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(m.title)}</span>
                <span class="pill">${esc(kindLabel)}</span>
              </div>
              <div class="row">
                <button class="btn small primary" data-url="${esc(m.url)}" data-name="${esc(m.title)}" data-kind="${esc(m.kind)}" data-mid="${esc(m.source_id)}" onclick="openPlayerUrl(this.dataset.url, this.dataset.name, this.dataset.kind, this.dataset.mid)" oncontextmenu="showMediaMenu(event, this.dataset.url, this.dataset.name, this.dataset.kind)">${icon('play')}${label}</button>
                <button class="btn small" data-id="${esc(m.source_id)}" onclick="deleteMedia(this)">${icon('trash')}${t('delete')}</button>
              </div>
            </div>
            <div class="meta"><code>${esc(m.url)}</code></div>
          </div>`;
        }).join('') : `<div class="empty">${esc(t('noSources'))}</div>`}
      </div>
    </div>
    <div class="card">
      <h2>${icon('play')}Плейлисты</h2>
      <div class="row" style="margin-bottom:10px;flex-wrap:wrap">
        <input id="pl-name" placeholder="Название плейлиста" style="flex:1;min-width:180px">
        <button class="btn small primary" onclick="createPlaylist(this)">${icon('plus')}Создать</button>
      </div>
      <div id="playlists-box" class="list"><div class="empty">загрузка…</div></div>
    </div>
    <div class="card">
      <h2>${icon('plus')}${t('pluginsTitle')}</h2>
      <div class="muted small" style="margin-bottom:8px">${t('pluginsHint')}</div>
      <div id="plugins-box" class="list"><div class="empty">загрузка…</div></div>
    </div>`;
  loadPlaylistsUI();
  loadPluginsUI();
}

async function loadPluginsUI() {
  const box = document.getElementById('plugins-box');
  if (!box) return;
  try {
    const res = await apiJson('/api/plugins');
    const list = res.plugins || [];
    box.innerHTML = list.length ? list.map((p) => {
      const st = p.status === 'installed' ? `<span class="pill">${t('pluginInstalled')}</span>`
        : p.status === 'available' ? `<span class="pill">${t('pluginAvailable')}</span>`
        : `<span class="pill">${t('pluginPlanned')}</span>`;
      const exts = (p.exts || []).slice(0, 8).join(', ');
      const actions = p.status === 'installed'
        ? `<button class="btn small" onclick="togglePlugin(this, ${p.installed && p.installed.enabled ? 'false' : 'true'})">${p.installed && p.installed.enabled ? t('pluginDisable') : t('pluginEnable')}</button>
           <button class="btn small" onclick="removePlugin(this)">${icon('trash')}${t('pluginRemove')}</button>`
        : p.status === 'available'
          ? `<button class="btn small primary" onclick="installPlugin(this)">${icon('plus')}${t('pluginInstall')}</button>`
          : `<button class="btn small" disabled title="Компонент ещё не опубликован в реестре">${t('pluginSoon')}</button>`;
      return `<div class="item" data-id="${esc(p.id)}">
        <div class="row between">
          <div>
            <span class="title">${esc(p.title || p.id)}</span> ${st}
            <div class="meta">${esc(p.description || '')}</div>
            <div class="meta">ID: <code>${esc(p.id)}</code> · v${esc(p.version || '?')}${exts ? ' · ' + esc(exts) : ''}</div>
          </div>
          <div class="row">${actions}</div>
        </div>
      </div>`;
    }).join('') : '<div class="empty">Каталог пуст</div>';
  } catch (e) {
    box.innerHTML = `<div class="empty">${esc(e.message || 'ошибка загрузки')}</div>`;
  }
}

async function installPlugin(btn) {
  const id = btn.closest('.item')?.dataset.id;
  if (!id) return;
  btn.disabled = true;
  const old = btn.innerHTML;
  btn.textContent = 'Установка…';
  try {
    await apiJson('/api/plugins/install', 'POST', { id });
    toast(t('pluginInstalledToast'));
  } catch (e) {
    toast(e.message || 'не удалось установить');
  } finally {
    btn.disabled = false;
    btn.innerHTML = old;
    loadPluginsUI();
  }
}

async function removePlugin(btn) {
  const id = btn.closest('.item')?.dataset.id;
  if (!id || !confirm('Удалить компонент ' + id + '?')) return;
  try {
    const res = await fetch('/api/plugins/' + encodeURIComponent(id), { method: 'DELETE' });
    if (!res.ok) { let d = null; try { d = await res.json(); } catch (_) {} throw new Error((d && d.error) || ('Ошибка ' + res.status)); }
    toast(t('pluginRemovedToast'));
  } catch (e) {
    toast(e.message || 'не удалось удалить');
  }
  loadPluginsUI();
}

async function togglePlugin(btn, enabled) {
  const id = btn.closest('.item')?.dataset.id;
  if (!id) return;
  try {
    await apiJson('/api/plugins/' + encodeURIComponent(id) + '/toggle', 'POST', { enabled });
  } catch (e) {
    toast(e.message || 'ошибка');
  }
  loadPluginsUI();
}

// Если браузер формат не тянет — предлагаем поставить недостающий компонент.
async function needPluginFor(name) {
  const ext = (name || '').split('.').pop().toLowerCase();
  try {
    const r = await apiJson('/api/plugins/resolve?name=' + encodeURIComponent(name || ''));
    if (r.native || !r.plugin) return;
    const p = r.plugin;
    if (p.status === 'installed') return;
    if (p.status === 'planned') {
      toast('Формат ' + ext.toUpperCase() + ' пока не поддерживается: компонент «' + p.title + '» ещё не опубликован');
      return;
    }
    if (confirm('Формат ' + ext.toUpperCase() + ' браузер не проигрывает. Установить компонент «' + p.title + '»?')) {
      await apiJson('/api/plugins/install', 'POST', { id: p.id });
      toast('Компонент «' + p.title + '» установлен');
      loadPluginsUI();
    }
  } catch (_) { /* проверка необязательна */ }
}

let S_PLAYLIST = null;

async function loadPlaylistsUI() {
  const box = document.getElementById('playlists-box');
  if (!box) return;
  try {
    const res = await apiJson('/api/playlists');
    const pls = res.playlists || [];
    let items = [];
    if (S_PLAYLIST) {
      try { items = (await apiJson('/api/playlists/' + encodeURIComponent(S_PLAYLIST))).items || []; } catch (_) { items = []; }
    }
    box.innerHTML = (pls.length ? pls.map((p) => `<div class="item">
        <div class="row between">
          <span class="title" style="cursor:pointer" onclick="S_PLAYLIST='${esc(p.playlist_id)}';loadPlaylistsUI()">${esc(p.name)}</span>
          <span class="pill">${p.count}</span>
        </div>
        ${S_PLAYLIST === p.playlist_id ? `<div style="margin-top:8px">${items.length ? items.map((it) => `<div class="row between" style="padding:4px 0">
            <span>${esc(it.title || it.media_id)}</span>
            <span class="row" style="gap:6px">
              ${it.url ? `<button class="btn small primary" data-url="${esc(it.url)}" data-name="${esc(it.title)}" onclick="openPlayerUrl(this.dataset.url, this.dataset.name, mediaKind(this.dataset.name || this.dataset.url))">${icon('play')}</button>` : ''}
              <button class="btn small" onclick="removeFromPlaylist('${esc(p.playlist_id)}','${esc(it.media_id)}')">${icon('trash')}</button>
            </span>
          </div>`).join('') : '<div class="empty">В плейлисте пока пусто.</div>'}</div>` : ''}
      </div>`).join('') : '<div class="empty">Плейлистов пока нет.</div>') +
      (S_PLAYLIST ? `<div class="row" style="margin-top:8px"><button class="btn small" onclick="addMediaToPlaylist()">${icon('plus')}Добавить источник в плейлист</button></div>` : '');
  } catch (e) { box.innerHTML = '<div class="empty">' + esc(e.message) + '</div>'; }
}

async function createPlaylist(btn) {
  const name = (document.getElementById('pl-name').value || '').trim();
  if (!name) { toast('Введите название плейлиста', true); return; }
  await withBusy(btn, async () => {
    const res = await apiJson('/api/playlists', 'POST', { name });
    S_PLAYLIST = res.playlist_id;
    await loadPlaylistsUI();
  });
}

async function addMediaToPlaylist() {
  const media = (S.media || []).map((m, i) => (i + 1) + '. ' + m.title).join('\n');
  if (!media) { toast('Сначала добавьте источник медиа', true); return; }
  const pick = prompt('Номер источника для добавления:\n' + media, '1');
  const idx = parseInt(pick, 10) - 1;
  if (!Number.isInteger(idx) || !S.media[idx]) return;
  await apiJson('/api/playlists/' + encodeURIComponent(S_PLAYLIST) + '/items', 'POST', { media_id: S.media[idx].source_id });
  await loadPlaylistsUI();
}

async function removeFromPlaylist(pid, mid) {
  await apiJson('/api/playlists/' + encodeURIComponent(pid) + '/items/' + encodeURIComponent(mid), 'DELETE');
  await loadPlaylistsUI();
}

async function addMedia(btn) {
  return withBusy(btn, async () => {
    const url = document.getElementById('media-url').value.trim();
    const title = document.getElementById('media-title').value.trim();
    if (!url) throw new Error(t('enterUrl'));
    await apiJson('/api/media', 'POST', title ? { url, title } : { url });
    toast(t('sourceAdded'));
    await loadMedia();
  });
}

async function deleteMedia(btn) {
  return withBusy(btn, async () => {
    await apiJson('/api/media/' + encodeURIComponent(btn.dataset.id), 'DELETE');
    toast(t('sourceDeleted'));
    await loadMedia();
  });
}

function closePlayer() {
  document.getElementById('player-body').innerHTML = '';
  document.getElementById('player-overlay').classList.add('hidden');
}

function renderFiles() {
  const el = document.getElementById('section-files');
  const myId = S.status.identity.device_id;
  const peers = S.devices.filter((d) => d.device_id !== myId && d.status === 'active' && d.address);
  const peerOptions = peers.map((d) => `<option value="${esc(d.device_id)}">${esc(d.name)} (${esc(d.address)})</option>`).join('');
  el.innerHTML = `
    <div class="card">
      <h2>${icon('upload')}Загрузить файл</h2>
      <div class="row">
        <input id="file-input" type="file" class="grow">
        <label class="row small"><input id="file-share" type="checkbox" style="width:auto"> открыть сети для чтения</label>
        <button class="btn primary" onclick="uploadFile(this)">${icon('upload')}Загрузить</button>
      </div>
      <div class="muted small" style="margin-top:8px">Файл делится на чанки по 256 КБ и адресуется по SHA-256. Приватный файл не покидает узел, пока вы не откроете к нему доступ.</div>
    </div>
    <div class="card">
      <h2>${icon('file')}Файлы <span class="pill">${S.files.length}</span></h2>
      <div class="list">
        ${S.files.length ? S.files.map((f) => {
          const local = Number(f.local_chunks) >= Number(f.chunks);
          const locations = (f.locations || '').split(',').filter(Boolean);
          return `<div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(f.name)}</span>
                <span class="pill ${f.share_mode === 'network_read' ? 'ok' : ''}">${f.share_mode === 'network_read' ? 'открыт сети' : 'приватный'}</span>
                <span class="pill ${local ? 'ok' : 'warn'}">${local ? 'есть на узле' : 'нет на узле (' + f.local_chunks + '/' + f.chunks + ' чанков)'}</span>
              </div>
              <div class="row">
                ${local && mediaKind(f.name) ? `<button class="btn small primary" data-id="${esc(f.file_id)}" data-name="${esc(f.name)}" onclick="openPlayer(this.dataset.id, this.dataset.name)" oncontextmenu="showMediaMenu(event, this.dataset.id, this.dataset.name, mediaKind(this.dataset.name))">${icon(mediaKind(f.name) === 'image' ? 'photo' : mediaKind(f.name) === 'video' ? 'film' : mediaKind(f.name) === 'audio' ? 'music' : 'file')}${mediaKind(f.name) === 'video' ? 'Смотреть' : mediaKind(f.name) === 'audio' ? 'Слушать' : 'Открыть'}</button>` : ''}
                ${local ? `<a class="btn small" href="/api/files/${encodeURIComponent(f.file_id)}/download">${icon('download')}Скачать</a>` : ''}
                <button class="btn small" data-id="${esc(f.file_id)}" data-mode="${f.share_mode === 'network_read' ? 'private' : 'network_read'}" onclick="toggleShare(this)">${icon(f.share_mode === 'network_read' ? 'lock' : 'share')}${f.share_mode === 'network_read' ? 'Закрыть доступ' : 'Открыть сети'}</button>
                ${!local && peers.length ? `<button class="btn small primary" data-id="${esc(f.file_id)}" onclick="pullFile(this)">${icon('download')}Забрать с узла</button>` : ''}
                ${peers.length ? `<button class="btn small" data-id="${esc(f.file_id)}" onclick="swarmPull(this)" title="Рой-режим: недостающие блоки качаются параллельно с нескольких узлов, каждый блок проверяется по SHA-256">${icon('download')}Рой</button>` : ''}
              </div>
            </div>
            <div class="meta">${fmtSize(f.size)} · чанков: ${f.chunks} · SHA-256: <code>${esc(f.hash.slice(0, 16))}…</code></div>
            <div class="meta">Реплики (${locations.length}): ${locations.length ? locations.map((id) => esc(id === myId ? 'этот узел' : ((S.devices.find((d) => d.device_id === id) || {}).name || id.slice(0, 8)))).join(', ') : '—'}</div>
            ${!local && peers.length ? `<div class="row" style="margin-top:6px"><span class="muted small">Источник:</span><select class="file-peer-select" data-id="${esc(f.file_id)}" style="max-width:320px">${peerOptions}</select></div>` : ''}
          </div>`;
        }).join('') : '<div class="empty">Файлов нет.</div>'}
      </div>
    </div>`;
}

async function uploadFile(btn) {
  return withBusy(btn, async () => {
    const input = document.getElementById('file-input');
    if (!input.files || !input.files[0]) throw new Error('Выберите файл');
    const file = input.files[0];
    const share = document.getElementById('file-share').checked;
    const res = await fetch('/api/files?name=' + encodeURIComponent(file.name) + '&share=' + share, { method: 'POST', body: file });
    const data = await res.json();
    if (!res.ok) throw new Error(data.error || 'Ошибка загрузки');
    toast('Файл загружен: ' + data.chunks + ' чанк(ов)');
    await loadFiles();
  });
}

async function toggleShare(btn) {
  return withBusy(btn, async () => {
    await apiJson('/api/files/' + encodeURIComponent(btn.dataset.id) + '/share', 'POST', { share_mode: btn.dataset.mode });
    toast('Доступ обновлён');
    await loadFiles();
  });
}

async function swarmPull(btn) {
  return withBusy(btn, async () => {
    const res = await apiJson('/api/files/' + encodeURIComponent(btn.dataset.id) + '/swarm', 'POST', { concurrency: 4 });
    toast(res.complete
      ? 'Рой: файл собран целиком (' + res.fetched + ' блоков, источников: ' + res.sources.length + ')'
      : 'Рой: ' + res.have_chunks + ' из ' + res.total_chunks + ' блоков (докачано ' + res.fetched + ')');
    await loadFiles();
  });
}

async function pullFile(btn) {
  return withBusy(btn, async () => {
    const fileId = btn.dataset.id;
    const select = document.querySelector('.file-peer-select[data-id="' + CSS.escape(fileId) + '"]');
    const peerId = select ? select.value : '';
    if (!peerId) throw new Error('Выберите узел-источник');
    const res = await apiJson('/api/files/' + encodeURIComponent(fileId) + '/pull', 'POST', { peer_device_id: peerId });
    toast(res.complete ? 'Файл получен и проверен по SHA-256' : ('Получено чанков: ' + res.next_chunk + ' из ' + res.total_chunks + ' (можно продолжить)'));
    await loadFiles();
  });
}

// ---------- Devices / network ----------

async function loadDevices() {
  await refreshStatus();
  const el = document.getElementById('section-devices');
  if (!S.status.network) {
    el.innerHTML = `<div class="card"><h2>${icon('network')}Сеть ещё не создана</h2><div class="muted">Создайте сеть или присоединитесь по приглашению на вкладке «Обзор».</div></div>`;
    return;
  }
  const net = await apiJson('/api/network');
  let disc = { peers: [] };
  try { disc = await apiJson('/api/discovery'); } catch (_) { /* discovery optional */ }
  const myId = S.status.identity.device_id;
  const ownerCheck = S.status.network[2] === myId;
  let grants = [];
  let aliasMap = {};
  try { grants = (await apiJson('/api/grants')).grants || []; } catch (_) { /* grants optional */ }
  try {
    for (const a of (await apiJson('/api/aliases')).aliases || []) aliasMap[a.device_id] = a.alias;
  } catch (_) { /* aliases optional */ }
  const scopeLabel = { messenger: 'Сообщения', media: 'Медиа', disks: 'Файлы и диски', remote_control: 'Удалённое управление' };
  el.innerHTML = `
    <div class="grid cols-2">
      <div class="card">
        <h2>${icon('key')}Пригласить устройство</h2>
        <div class="muted small" style="margin-bottom:8px">Передайте код другому узлу. Он вступит в сеть «${esc(S.status.network[1])}» и получит ключи участников.</div>
        ${net.invite_code ? `<pre class="code" id="invite-code">${esc(net.invite_code)}</pre>
        <div class="row" style="margin-top:8px">
          <button class="btn small" onclick="copyInvite(this)">${icon('copy')}Скопировать код</button>
          <span class="muted small">Код действует 24 часа · адрес этого узла: ${esc(S.status.node.peer_url)}</span>
        </div>` : '<div class="empty">Код приглашения создаёт только владелец сети. Запросите новый код у устройства-владельца.</div>'}
      </div>
      <div class="card">
        <h2>${icon('network')}Присоединиться к другой сети</h2>
        <div class="muted small" style="margin-bottom:8px">Текущий узел уже в сети. Присоединение к другой сети перезапишет сетевые настройки — используйте чистый каталог данных для второго узла.</div>
        <label class="field">Код приглашения<textarea id="dev-join-code" placeholder="dpp://invite/..."></textarea></label>
        <button class="btn small" style="margin-top:8px" onclick="joinNetworkFromDevices(this)">${icon('network')}Присоединиться</button>
      </div>
    </div>
    <div class="card">
      <div class="row between">
        <h2 style="margin:0">${icon('network')}Узлы в локальной сети <span class="pill">${disc.peers.length}</span></h2>
        <button class="btn small" onclick="loadDevices()">${icon('refresh')}Обновить</button>
      </div>
      <div class="muted small" style="margin-bottom:8px">Узлы DPP поблизости находятся широковещательным запросом в LAN (UDP-порт ${43100}). Для синхронизации узел должен быть в той же сети.</div>
      <div class="list">
        ${disc.peers.length ? disc.peers.map((p) => {
          const known = S.devices.find((d) => d.device_id === p.device_id);
          const canUse = p.same_network && known && known.status === 'active' && p.device_id !== myId;
          return `<div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(p.name || 'Без имени')}</span>
                <span class="pill ${p.same_network ? 'ok' : ''}">${p.same_network ? 'ваша сеть' : 'другая сеть'}</span>
                ${known ? '<span class="pill">известное устройство</span>' : '<span class="pill">не в сети</span>'}
              </div>
              <div class="row">
                ${canUse ? `<button class="btn small primary" data-id="${esc(p.device_id)}" data-url="${esc(p.peer_url)}" onclick="useDiscoveryAddress(this)">${icon('check')}Указать адрес</button>` : ''}
              </div>
            </div>
            <div class="meta">ID: <code>${esc(p.device_id.slice(0, 8))}…</code> · адрес: ${esc(p.peer_url)} · виден ${esc(p.last_seen_secs_ago)} с назад</div>
          </div>`;
        }).join('') : '<div class="empty">Пока никого не видно. Запустите второй узел в этой же локальной сети и нажмите «Обновить».</div>'}
      </div>
    </div>
    <div class="card">
      <h2>${icon('device')}Устройства сети <span class="pill">${S.devices.length}</span></h2>
      <div class="list">
        ${S.devices.map((d) => `
          <div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(aliasMap[d.device_id] || d.name)}</span>
                ${aliasMap[d.device_id] ? `<span class="pill" title="Имя, которое устройство сообщает о себе">${esc(d.name)}</span>` : ''}
                ${d.device_id !== myId ? `<button class="btn small" data-id="${esc(d.device_id)}" data-name="${esc(d.name)}" onclick="setAlias(this)" title="Локальный псевдоним">✎</button>` : ''}
                ${d.device_id !== myId && d.status === 'active' ? `<button class="btn small" data-id="${esc(d.device_id)}" onclick="startCall(this.dataset.id)" title="Позвонить (видеосвязь WebRTC)">${icon('phone')}Позвонить</button>` : ''}
                ${d.device_id === myId ? '<span class="pill ok">этот узел</span>' : ''}
                ${d.device_id === S.status.network[2] ? '<span class="pill">владелец</span>' : ''}
                <span class="pill ${d.status === 'active' ? 'ok' : d.status === 'pending' ? 'warn' : 'bad'}">${d.status === 'active' ? 'активно' : d.status === 'pending' ? 'ожидает подтверждения' : 'отозвано'}</span>
                <span class="pill ${d.transport === 'lan' ? 'ok' : ''}" title="${esc((d.capabilities || []).join(', '))}">${d.transport === 'lan' ? 'LAN' : 'удалённо'}</span>
              </div>
              <div class="row">
                ${ownerCheck && d.status === 'pending' ? `<button class="btn small primary" data-id="${esc(d.device_id)}" onclick="approveDevice(this)">${icon('check')}Подтвердить</button>
                <button class="btn small danger" data-id="${esc(d.device_id)}" onclick="rejectDevice(this)">${icon('trash')}Отклонить</button>` : ''}
                ${d.device_id !== myId && d.status === 'active' && d.address ? `<button class="btn small" data-id="${esc(d.device_id)}" onclick="syncPeer(this)">${icon('sync')}Синхронизировать</button>` : ''}
                ${ownerCheck && d.device_id !== myId && d.status === 'active' ? `<button class="btn small danger" data-id="${esc(d.device_id)}" onclick="revokeDevice(this)">${icon('trash')}Отозвать</button>` : ''}
              </div>
            </div>
            <div class="meta">ID: <code>${esc(d.device_id)}</code></div>
            <div class="meta">Адрес: ${esc(d.address || 'неизвестен')} · присоединился ${fmtDate(d.joined_at)} · последняя синхронизация ${fmtDate(d.last_sync_at)}</div>
            ${d.last_sync_error ? `<div class="meta" style="color:var(--danger)">Ошибка: ${esc(d.last_sync_error)}</div>` : ''}
          </div>`).join('')}
      </div>
    </div>
    <div class="card">
      <h2>${icon('key')}Доступы для других семей <span class="pill">${grants.length}</span></h2>
      <div class="muted small" style="margin-bottom:8px">Участники вашей группы имеют доступ по умолчанию. Устройству или группе из другой семьи права выдаются явно, по одному разделу. Удалённое управление — только по отдельной выдаче.</div>
      ${ownerCheck ? `<div class="row" style="flex-wrap:wrap;margin-bottom:10px">
        <input id="grant-device" placeholder="ID устройства-получателя" style="min-width:220px">
        <select id="grant-scope">
          <option value="messenger">Сообщения</option>
          <option value="media">Медиа</option>
          <option value="disks">Файлы и диски</option>
          <option value="remote_control">Удалённое управление</option>
        </select>
        <button class="btn small primary" onclick="createGrant(this)">${icon('plus')}Выдать доступ</button>
      </div>` : '<div class="muted small" style="margin-bottom:10px">Выдавать доступы может только устройство-владелец группы.</div>'}
      <div class="list">
        ${grants.length ? grants.map((g) => `<div class="item">
          <div class="row between">
            <div>
              <span class="title">${esc(scopeLabel[g.scope] || g.scope)}</span>
              <span class="pill ${g.status === 'active' ? 'ok' : 'bad'}">${g.status === 'active' ? 'активен' : 'отозван'}</span>
              <span class="muted small">права: ${esc(g.perms)}${g.expires_at ? ' · до ' + fmtDate(g.expires_at) : ''}</span>
            </div>
            ${g.status === 'active' && g.granted_by === myId ? `<button class="btn small danger" data-id="${esc(g.grant_id)}" onclick="revokeGrant(this)">${icon('trash')}Отозвать</button>` : ''}
          </div>
          <div class="meta">Кому: ${g.grantee_device ? 'устройство <code>' + esc(g.grantee_device) + '</code>' : 'группа <code>' + esc(g.grantee_group) + '</code>'} · выдано ${fmtDate(g.created_at)}</div>
        </div>`).join('') : '<div class="empty">Явных выдач пока нет.</div>'}
      </div>
    </div>
    <div class="card">
      <h2>${icon('network')}Подбор канала связи</h2>
      <div class="muted small" style="margin-bottom:8px">Приложение предложит порядок транспортов для конкретного типа данных и при отказе перейдёт к следующему варианту.</div>
      <div class="row" style="flex-wrap:wrap;margin-bottom:10px">
        <select id="plan-device">
          ${(S.devices || []).filter((d) => d.device_id !== myId).map((d) => `<option value="${esc(d.device_id)}">${esc(aliasMap[d.device_id] || d.name)}</option>`).join('')}
        </select>
        <select id="plan-payload">
          <option value="text">Текст / сообщение</option>
          <option value="photo">Фото</option>
          <option value="video">Видео / файл</option>
          <option value="call">Звонок / видеосвязь</option>
        </select>
        <button class="btn small" onclick="showPlan()">План</button>
        <button class="btn small primary" onclick="probePlan(this)">${icon('check')}Проверить</button>
      </div>
      <div id="plan-result" class="muted small"></div>
    </div>`;
}

const TRANSPORT_LABEL = { lan: 'LAN (локальная сеть)', ygg: 'Yggdrasil', onion: 'Tor (onion)', https: 'HTTPS', bundle: 'Пакетный перенос (USB/файл)' };

async function showPlan(probe) {
  const el = document.getElementById('plan-result');
  const device = document.getElementById('plan-device').value;
  const payload = document.getElementById('plan-payload').value;
  if (!device) { el.textContent = 'Нет других устройств.'; return; }
  const q = '?device_id=' + encodeURIComponent(device) + '&payload=' + encodeURIComponent(payload);
  if (probe) {
    const p = await apiJson('/api/transport/probe' + q);
    el.innerHTML = `<div>Текущий канал: <b>${esc(TRANSPORT_LABEL[p.current] || p.current)}</b> — ${p.reachable ? 'доступен, ' + p.latency_ms + ' мс' : 'не отвечает'}.</div>` +
      (p.next ? `<div>Следующая попытка: <b>${esc(TRANSPORT_LABEL[p.next.transport] || p.next.transport)}</b> — ${esc(p.next.reason)}</div>` : '<div>Больше вариантов для этого типа данных нет.</div>');
    return;
  }
  const r = await apiJson('/api/transport/plan' + q);
  el.innerHTML = (r.attempts || []).map((a) => `<div>${a.rank}. <b>${esc(TRANSPORT_LABEL[a.transport] || a.transport)}</b> — ${esc(a.reason)}${a.current ? ' <span class="pill ok">текущий адрес</span>' : ''}</div>`).join('') || 'Нет подходящих транспортов.';
}

async function probePlan(btn) {
  await withBusy(btn, () => showPlan(true));
}

// ---------- Help (guide) ----------

const HELP_TOPICS = [
  {
    id: 'about',
    ru: ['Что это за приложение', `<p><b>DPP — распределённая персональная платформа.</b> Это не монтажёр видео и не «сборщик композиций»: приложение не собирает и не компилирует видео. Оно хранит ваши данные на вашем устройстве и связывает устройства семьи в одну сеть.</p>
      <ul><li>Каждое устройство — равноправный узел со своим идентификатором и ключами.</li>
      <li>Данные (чаты, заметки, файлы) синхронизируются между вашими устройствами.</li>
      <li>Интернет не обязателен: в локальной сети всё работает без него.</li></ul>`],
    en: ['What this app is', `<p><b>DPP — a distributed personal platform.</b> It is not a video editor or a composition builder: the app does not assemble or compile videos. It keeps your data on your devices and links the family's devices into one network.</p>
      <ul><li>Every device is an equal node with its own ID and keys.</li>
      <li>Data (chats, notes, files) syncs between your devices.</li>
      <li>No internet required: on a local network everything works offline.</li></ul>`],
  },
  {
    id: 'start',
    ru: ['Быстрый старт', `<ul><li><b>Создать группу:</b> «Устройства и сеть» → «Создать сеть» — этот узел станет владельцем.</li>
      <li><b>Пригласить устройство:</b> там же — «Пригласить», скопируйте код приглашения и откройте его на втором устройстве.</li>
      <li><b>Подтвердить:</b> новое устройство появляется со статусом «ожидает», владелец нажимает «Принять».</li>
      <li><b>Пароль и коды:</b> раздел «Безопасность» — задайте пароль (и при желании 2FA) и сохраните коды восстановления.</li></ul>`],
    en: ['Quick start', `<ul><li><b>Create a group:</b> “Devices & network” → “Create network” — this node becomes the owner.</li>
      <li><b>Invite a device:</b> same section — “Invite”, copy the invite code and open it on the second device.</li>
      <li><b>Approve:</b> the new device appears as “pending”; the owner presses “Approve”.</li>
      <li><b>Password & codes:</b> the “Security” section — set a password (and 2FA if you like) and keep the recovery codes.</li></ul>`],
  },
  {
    id: 'chats',
    ru: ['Чаты', `<ul><li>Переписка между устройствами группы; сообщение уходит сразу, а если получатель офлайн — встаёт в очередь и доставится после синхронизации.</li>
      <li>«Прочитано» отмечается автоматически, когда получатель открывает чат.</li>
      <li>Вложения можно прикреплять из «Файлов».</li></ul>`],
    en: ['Chats', `<ul><li>Messaging between devices of the group; a message is sent at once, or queued offline and delivered after sync.</li>
      <li>“Read” is marked automatically when the recipient opens the chat.</li>
      <li>Attachments come from “Files”.</li></ul>`],
  },
  {
    id: 'files',
    ru: ['Файлы и рой-режим', `<ul><li>Файл делится на блоки по 256 КБ, у каждого — свой SHA-256, поэтому повреждение невозможно пропустить.</li>
      <li><b>«Забрать с узла»</b> — скачать файл с конкретного устройства.</li>
      <li><b>«Рой»</b> — недостающие блоки качаются параллельно с нескольких устройств сразу (как в торренте, но внутри вашей группы и с проверкой прав). Быстрее и надёжнее: если один узел офлайн, блоки придут с других.</li>
      <li>Чекбокс «отправить всем членам семьи» делится файлом с группой.</li></ul>`],
    en: ['Files and swarm mode', `<ul><li>A file is split into 256 KB chunks, each with its own SHA-256, so corruption cannot go unnoticed.</li>
      <li><b>“Pull from node”</b> — download a file from one specific device.</li>
      <li><b>“Swarm”</b> — missing chunks download in parallel from several devices at once (like a torrent, but inside your group and with access checks). Faster and more reliable: if one node is offline, chunks arrive from the others.</li>
      <li>The “share with family” checkbox shares the file with the group.</li></ul>`],
  },
  {
    id: 'media',
    ru: ['Медиа', `<ul><li>Ваши видео, фото и музыка — на вкладке «Медиа»; кнопки «Смотреть» / «Слушать» / «Открыть».</li>
      <li><b>Внешние источники:</b> можно добавить прямую ссылку на поток (MP4, WebM, аудио) — например, с другого сервера или из интернета. Ссылки хранятся локально.</li>
      <li>Форматы MKV/MOV браузер может не воспроизвести — подсказка появится автоматически.</li></ul>`],
    en: ['Media', `<ul><li>Your videos, photos and music are on the “Media” tab; buttons “Watch” / “Listen” / “Open”.</li>
      <li><b>External sources:</b> add a direct stream link (MP4, WebM, audio) — for example from another server or the internet. Links are stored locally.</li>
      <li>MKV/MOV may not play in the browser — a hint appears automatically.</li></ul>`],
  },
  {
    id: 'devices',
    ru: ['Устройства, семья и доступы', `<ul><li><b>Псевдоним</b> (кнопка ✎) — как <i>вы</i> называете чужое устройство («ПК сына»). Виден только вам.</li>
      <li><b>Группа (семья)</b> — владельцем создаётся через «Создать сеть»; участники имеют доступ по умолчанию.</li>
      <li><b>Доступы для других семей</b> — можно выдать устройству или целой группе извне права на: сообщения, медиа, файлы и диски, удалённое управление (последнее — только отдельной выдачей). Выдачу можно отозвать в любой момент.</li>
      <li><b>Транспорт</b> — LAN (дома), remote (через интернет) определяется автоматически.</li></ul>`],
    en: ['Devices, family and access', `<ul><li><b>Alias</b> (✎ button) — how <i>you</i> name someone else's device (“Son's PC”). Only you see it.</li>
      <li><b>Group (family)</b> — created by the owner via “Create network”; members have access by default.</li>
      <li><b>Access for other families</b> — grant a device or a whole outside group rights to: messaging, media, files & disks, remote control (the last one only via an explicit grant). Any grant can be revoked at any time.</li>
      <li><b>Transport</b> — LAN (at home) vs remote (via the internet) is detected automatically.</li></ul>`],
  },
  {
    id: 'security',
    ru: ['Безопасность', `<ul><li>Пароль блокирует интерфейс; 2FA-код — второй фактор.</li>
      <li>Коды восстановления — на случай потери телефона с 2FA: храните их распечатанными.</li>
      <li>Журнал входов — раздел «Безопасность», внизу: кто и когда пытался войти.</li>
      <li>От атак из сети: ограничение частоты запросов, блокировка IP после серии неверных паролей, шифрование событий между устройствами.</li></ul>`],
    en: ['Security', `<ul><li>A password locks the UI; a 2FA code is the second factor.</li>
      <li>Recovery codes — if you lose the 2FA phone: keep them printed.</li>
      <li>Login log — at the bottom of “Security”: who tried to sign in and when.</li>
      <li>Network attack protection: rate limiting, IP blocking after repeated wrong passwords, encrypted events between devices.</li></ul>`],
  },
  {
    id: 'network',
    ru: ['Сеть: LAN, Yggdrasil, Tor', `<ul><li><b>Дома:</b> устройства находят друг друга в локальной сети автоматически (mDNS).</li>
      <li><b>Между городами/странами:</b> планируется Yggdrasil — шифрованная mesh-сеть, устойчивая к блокировкам (основной канал для связи с родителями в Крыму), и Tor — работает даже при заблокированном IP, медленнее.</li>
      <li>Пока канал недоступен, сообщения и файлы копятся в офлайн-очереди и уйдут при первой связи.</li></ul>`],
    en: ['Network: LAN, Yggdrasil, Tor', `<ul><li><b>At home:</b> devices find each other on the local network automatically (mDNS).</li>
      <li><b>Across cities/countries:</b> Yggdrasil is planned — an encrypted mesh network resistant to blocking (the main channel for family in Crimea), and Tor — works even with a blocked IP, but slower.</li>
      <li>While no channel is available, messages and files wait in the offline queue and go out on first contact.</li></ul>`],
  },
];

let S_HELP_TOPIC = 'about';

function renderHelp() {
  const el = document.getElementById('section-help');
  if (!el) return;
  const topic = HELP_TOPICS.find((tp) => tp.id === S_HELP_TOPIC) || HELP_TOPICS[0];
  const data = LANG === 'en' ? topic.en : topic.ru;
  const list = HELP_TOPICS.map((tp) => {
    const title = (LANG === 'en' ? tp.en : tp.ru)[0];
    return `<button class="nav-btn${tp.id === topic.id ? ' active' : ''}" onclick="S_HELP_TOPIC='${tp.id}';renderHelp()">${esc(title)}</button>`;
  }).join('');
  el.innerHTML = `
    <div class="grid cols-2" style="grid-template-columns: 240px 1fr; align-items:start">
      <div class="card" style="padding:8px">
        <div class="nav-label" style="padding:6px 10px">${t('help')}</div>
        <div class="stack" style="gap:2px">${list}</div>
      </div>
      <div class="card">
        <h2>${esc(data[0])}</h2>
        <div class="help-body">${data[1]}</div>
      </div>
    </div>`;
}

function openHelp() { navigate('help'); }

async function setAlias(btn) {
  const id = btn.dataset.id;
  const current = btn.dataset.name || '';
  const alias = prompt('Псевдоним устройства (пусто — убрать псевдоним):', current);
  if (alias === null) return;
  await apiJson('/api/aliases', 'POST', { device_id: id, alias: alias.trim() });
  toast(alias.trim() ? 'Псевдоним сохранён' : 'Псевдоним убран');
  await loadDevices();
}

async function createGrant(btn) {
  const deviceId = (document.getElementById('grant-device').value || '').trim();
  const scope = document.getElementById('grant-scope').value;
  if (!deviceId) { toast('Укажите ID устройства-получателя', true); return; }
  await withBusy(btn, async () => {
    await apiJson('/api/grants', 'POST', { grantee_device: deviceId, scope });
    toast('Доступ выдан');
    await loadDevices();
  });
}

async function revokeGrant(btn) {
  await withBusy(btn, async () => {
    await apiJson('/api/grants/' + encodeURIComponent(btn.dataset.id) + '/revoke', 'POST', {});
    toast('Доступ отозван');
    await loadDevices();
  });
}

async function useDiscoveryAddress(btn) {
  return withBusy(btn, async () => {
    const deviceId = btn.dataset.id;
    const address = btn.dataset.url;
    await apiJson('/api/devices/' + encodeURIComponent(deviceId) + '/address', 'POST', { address });
    toast('Адрес устройства обновлён');
    await loadDevices();
  });
}

async function copyInvite(btn) {
  const codeEl = document.getElementById('invite-code');
  if (!codeEl) return;
  const text = codeEl.textContent;
  try {
    await navigator.clipboard.writeText(text);
    toast('Код скопирован');
  } catch (_) {
    const range = document.createRange();
    range.selectNodeContents(document.getElementById('invite-code'));
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
    toast('Код выделен — нажмите Ctrl+C');
  }
}

async function joinNetworkFromDevices(btn) {
  return withBusy(btn, async () => {
    const code = document.getElementById('dev-join-code').value.trim();
    if (!code) throw new Error('Вставьте код приглашения');
    await apiJson('/api/network/join', 'POST', { invite_code: code });
    toast('Вступили в сеть');
    await loadDevices();
  });
}

async function approveDevice(btn) {
  return withBusy(btn, async () => {
    await apiJson('/api/devices/' + encodeURIComponent(btn.dataset.id) + '/approve', 'POST', {});
    toast('Устройство подтверждено. Синхронизируйте сеть, чтобы передать событие остальным узлам.');
    await syncNow(null);
    await loadDevices();
  });
}

async function rejectDevice(btn) {
  return withBusy(btn, async () => {
    await apiJson('/api/devices/' + encodeURIComponent(btn.dataset.id) + '/reject', 'POST', {});
    toast('Запрос отклонён');
    await loadDevices();
  });
}

async function syncPeer(btn) {
  await syncNow(btn, btn.dataset.id);
}

async function revokeDevice(btn) {
  if (!confirm('Отозвать устройство? После синхронизации остальные узлы перестанут принимать его запросы.')) return;
  return withBusy(btn, async () => {
    await apiJson('/api/devices/' + encodeURIComponent(btn.dataset.id) + '/revoke', 'POST', {});
    toast('Устройство отозвано. Синхронизируйте сеть, чтобы передать отзыв остальным узлам.');
    await syncNow(null);
    await loadDevices();
  });
}

// ---------- Search ----------

function renderSearch() {
  const el = document.getElementById('section-search');
  el.innerHTML = `
    <div class="card">
      <div class="search-box">
        <div class="input-wrap">${icon('search')}<input id="search-q" type="text" placeholder="Искать по заметкам, задачам, сообщениям, файлам…" onkeydown="if(event.key==='Enter')runSearch()"></div>
        <button class="btn primary" onclick="runSearch(this)">${icon('search')}Найти</button>
      </div>
      <div class="muted small" style="margin-top:8px">Полнотекстовый поиск SQLite FTS5, префиксный по словам.</div>
    </div>
    <div id="search-results"></div>`;
}

async function runSearch(btn) {
  const q = document.getElementById('search-q').value.trim();
  const box = document.getElementById('search-results');
  if (!q) { box.innerHTML = ''; return; }
  return withBusy(btn, async () => {
    const res = await apiJson('/api/search?q=' + encodeURIComponent(q));
    const labels = { note: 'заметка', task: 'задача', library: 'библиотека', message: 'сообщение', conversation: 'чат', file: 'файл' };
    box.innerHTML = `<div class="card"><h2>${icon('search')}Результаты <span class="pill">${res.results.length}</span></h2><div class="list">${
      res.results.length ? res.results.map((r) => `<div class="item"><div><span class="pill">${esc(labels[r.entity_type] || r.entity_type)}</span> <span class="title">${esc(r.title || '(без заголовка)')}</span></div><div class="meta">${esc(r.snippet)}</div></div>`).join('') : '<div class="empty">Ничего не найдено.</div>'
    }</div></div>`;
  });
}

// ---------- Backups ----------

async function loadBackups() {
  S.backups = (await apiJson('/api/backups')).backups;
  renderBackups();
}

function renderBackups() {
  const el = document.getElementById('section-backups');
  el.innerHTML = `
    <div class="card">
      <div class="row between">
        <div><h2 style="margin:0">${icon('backup')}Снимки базы данных</h2><div class="muted small">Снимок включает журнал событий, проекции, настройки сети и ключ устройства. Хранится в каталоге data/backups. Укажите пароль, чтобы зашифровать снимок (AES-256-GCM), — тогда без пароля его нельзя ни проверить, ни восстановить.</div></div>
        <div class="row" style="align-items:flex-end">
          <label class="field" style="margin:0;min-width:200px">Пароль шифрования<input id="backup-passphrase" type="password" placeholder="Пусто — без шифрования"></label>
          <button class="btn primary" onclick="createBackup(this)">${icon('plus')}Создать копию</button>
        </div>
      </div>
    </div>
    <div class="card">
      <h2>${icon('backup')}Копии <span class="pill">${S.backups.length}</span></h2>
      <div class="list">
        ${S.backups.length ? S.backups.map((b) => `
          <div class="item">
            <div class="row between">
              <div>
                <span class="title">${esc(b.file_name)}</span>
                <span class="pill">${fmtSize(b.size)}</span>
                ${b.encrypted ? '<span class="pill ok">зашифрована</span>' : ''}
                <span class="pill ${b.verified_at ? 'ok' : ''}">${b.verified_at ? 'проверена ' + fmtDate(b.verified_at) : 'не проверялась'}</span>
              </div>
              <div class="row">
                <button class="btn small" data-id="${esc(b.backup_id)}" data-enc="${b.encrypted ? '1' : '0'}" onclick="verifyBackup(this)">${icon('shield')}Проверить</button>
                <button class="btn small danger" data-id="${esc(b.backup_id)}" data-enc="${b.encrypted ? '1' : '0'}" onclick="restoreBackup(this)">${icon('refresh')}Восстановить</button>
              </div>
            </div>
            <div class="meta">создана ${fmtDate(b.created_at)} · SHA-256 <code>${esc(b.sha256)}</code></div>
          </div>`).join('') : '<div class="empty">Копий пока нет.</div>'}
      </div>
    </div>`;
}

function backupPassphrase(required) {
  const field = document.getElementById('backup-passphrase');
  let pass = field ? field.value : '';
  if (!pass && required) pass = prompt('Введите пароль шифрования копии:') || '';
  if (!pass && required) throw new Error('Нужен пароль шифрования');
  return pass;
}

async function createBackup(btn) {
  return withBusy(btn, async () => {
    const passphrase = backupPassphrase(false);
    const res = await apiJson('/api/backups', 'POST', passphrase ? { passphrase } : {});
    toast('Копия создана: ' + res.file_name + (res.encrypted ? ' (зашифрована)' : ''));
    await loadBackups();
  });
}

async function verifyBackup(btn) {
  return withBusy(btn, async () => {
    const passphrase = backupPassphrase(btn.dataset.enc === '1');
    const res = await apiJson('/api/backups/' + encodeURIComponent(btn.dataset.id) + '/verify', 'POST', passphrase ? { passphrase } : {});
    toast('Целостность подтверждена: ' + (res.sha256 || '').slice(0, 16) + '…');
    await loadBackups();
  });
}

async function restoreBackup(btn) {
  if (!confirm('Восстановить базу из этой копии? Текущие данные будут заменены состоянием на момент снимка.')) return;
  const passphrase = backupPassphrase(btn.dataset.enc === '1');
  return withBusy(btn, async () => {
    await apiJson('/api/backups/' + encodeURIComponent(btn.dataset.id) + '/restore', 'POST', passphrase ? { passphrase } : {});
    toast('База восстановлена из копии');
    await refreshStatus();
    await loadBackups();
  });
}

// ---------- Boot ----------

document.querySelectorAll('#nav button').forEach((b) => b.addEventListener('click', () => navigate(b.dataset.section)));

(async function boot() {
  try {
    const tgl = document.getElementById('theme-toggle');
    if (tgl) tgl.querySelector('use')?.setAttribute('href', getTheme().startsWith('dark-') ? '#i-moon' : '#i-sun');
    initLang();
    await refreshStatus();
    await loadDashboard();
    await refreshLockUi();
    await refreshNotifications();
    setInterval(refreshNotifications, 15000);
  } catch (e) {
    toast('Не удалось связаться с узлом: ' + e.message, true);
  }
  setInterval(async () => {
    try {
      if (S.section === 'chats' && S.currentChat) {
        const res = await apiJson('/api/chats/' + encodeURIComponent(S.currentChat) + '/messages');
        if (res.messages.length !== S.messages.length) { S.messages = res.messages; renderMessages(); }
      }
    } catch (_) { /* ignore polling errors */ }
  }, 5000);
  startSignalPolling();
})();

// ---------- Calendar (reminders) ----------

async function loadCalendar() {
  const el = document.getElementById('section-calendar');
  const data = await apiJson('/api/calendar');
  const events = data.events || [];
  el.innerHTML = `
    <div class="card">
      <h2>${icon('plus')}Новое событие / напоминание</h2>
      <div class="row" style="flex-wrap:wrap;margin-bottom:10px">
        <input id="cal-title" placeholder="Название" style="min-width:200px">
        <input id="cal-start" type="datetime-local">
        <input id="cal-remind" type="number" min="0" value="15" style="width:90px" title="За сколько минут напомнить">
        <input id="cal-notes" placeholder="Заметка" style="min-width:180px">
        <button class="btn small primary" onclick="createCalendarEvent(this)">${icon('plus')}Добавить</button>
      </div>
    </div>
    <div class="card">
      <h2>${icon('task')}События <span class="pill">${events.length}</span></h2>
      <div class="list">
        ${events.length ? events.map((e) => `<div class="item ${e.done ? 'done' : ''}">
          <div class="row between">
            <div>
              <span class="title">${esc(e.title)}</span>
              ${e.done ? '<span class="pill ok">выполнено</span>' : ''}
              <div class="meta">${esc(e.starts_at)} · напомнить за ${e.remind_minutes} мин${e.notes ? ' · ' + esc(e.notes) : ''}</div>
            </div>
            <div class="row" style="gap:6px">
              <button class="btn small" data-id="${esc(e.event_id)}" data-done="${e.done ? '0' : '1'}" onclick="toggleCalendarEvent(this)">${e.done ? 'Вернуть' : 'Готово'}</button>
              <button class="btn small danger" data-id="${esc(e.event_id)}" onclick="deleteCalendarEvent(this)">${icon('trash')}</button>
            </div>
          </div>
        </div>`).join('') : '<div class="empty">Событий пока нет.</div>'}
      </div>
    </div>`;
}

async function createCalendarEvent(btn) {
  const title = (document.getElementById('cal-title').value || '').trim();
  const starts = document.getElementById('cal-start').value;
  if (!title || !starts) { toast('Нужны название и дата/время', true); return; }
  await withBusy(btn, async () => {
    await apiJson('/api/calendar', 'POST', {
      title, starts_at: starts,
      remind_minutes: parseInt(document.getElementById('cal-remind').value || '15', 10) || 0,
      notes: (document.getElementById('cal-notes').value || '').trim(),
    });
    toast('Событие добавлено');
    await loadCalendar();
  });
}

async function toggleCalendarEvent(btn) {
  await apiJson('/api/calendar/' + encodeURIComponent(btn.dataset.id), 'PATCH', { done: btn.dataset.done === '1' });
  await loadCalendar();
}

async function deleteCalendarEvent(btn) {
  await apiJson('/api/calendar/' + encodeURIComponent(btn.dataset.id), 'DELETE');
  await loadCalendar();
}

// ---------- Projects & documents ----------

let S_PROJECT = null;

async function loadProjects() {
  const el = document.getElementById('section-projects');
  const data = await apiJson('/api/projects');
  const projects = data.projects || [];
  let docs = [];
  if (S_PROJECT) {
    try { docs = (await apiJson('/api/projects/' + encodeURIComponent(S_PROJECT) + '/docs')).docs || []; } catch (_) { docs = []; }
  }
  el.innerHTML = `
    <div class="grid cols-2" style="grid-template-columns: 300px 1fr; align-items:start">
      <div class="card">
        <h2>${icon('plus')}Проект</h2>
        <div class="row" style="margin-bottom:8px"><input id="prj-name" placeholder="Название проекта" style="flex:1"></div>
        <div class="row" style="margin-bottom:8px"><input id="prj-desc" placeholder="Описание" style="flex:1"></div>
        <button class="btn small primary" onclick="createProject(this)">${icon('plus')}Создать</button>
        <div class="list" style="margin-top:12px">
          ${projects.length ? projects.map((p) => `<div class="item" style="cursor:pointer" onclick="S_PROJECT='${esc(p.project_id)}';loadProjects()">
            <span class="title">${esc(p.name)}</span> <span class="pill">${p.docs}</span>
            <div class="meta">${esc(p.description || '')}</div>
          </div>`).join('') : '<div class="empty">Проектов пока нет.</div>'}
        </div>
      </div>
      <div class="card">
        <h2>${icon('library')}Документы ${S_PROJECT ? '' : '<span class="muted small">— выберите проект</span>'}</h2>
        ${S_PROJECT ? `<div class="row" style="margin-bottom:10px;flex-wrap:wrap">
          <input id="doc-title" placeholder="Заголовок документа" style="flex:1;min-width:160px">
          <button class="btn small primary" onclick="createDoc(this)">${icon('plus')}Создать</button>
        </div>
        <div class="list">
          ${docs.length ? docs.map((d) => `<div class="item">
            <span class="title">${esc(d.title)}</span>
            <div class="meta" style="white-space:pre-wrap;margin-top:4px">${esc(d.body || '')}</div>
          </div>`).join('') : '<div class="empty">Документов пока нет.</div>'}
        </div>` : ''}
      </div>
    </div>`;
}

async function createProject(btn) {
  const name = (document.getElementById('prj-name').value || '').trim();
  if (!name) { toast('Введите название проекта', true); return; }
  await withBusy(btn, async () => {
    const res = await apiJson('/api/projects', 'POST', { name, description: (document.getElementById('prj-desc').value || '').trim() });
    S_PROJECT = res.project_id;
    await loadProjects();
  });
}

async function createDoc(btn) {
  const title = (document.getElementById('doc-title').value || '').trim();
  if (!title || !S_PROJECT) { toast('Введите заголовок', true); return; }
  await withBusy(btn, async () => {
    await apiJson('/api/projects/' + encodeURIComponent(S_PROJECT) + '/docs', 'POST', { title, body: '' });
    await loadProjects();
  });
}

// ---------- Phone calls (WebRTC, signaling via /api/calls/signal) ----------

const CALL = { pc: null, callId: null, peer: null, stream: null, seen: new Set(), timer: null };

function callStatus(text) {
  let box = document.getElementById('call-box');
  if (!box) {
    box = document.createElement('div');
    box.id = 'call-box';
    box.className = 'card';
    box.style.cssText = 'position:fixed;right:16px;bottom:16px;z-index:50;max-width:340px;width:calc(100vw - 32px);';
    document.body.appendChild(box);
  }
  box.innerHTML = `<div class="row between"><b>Звонок</b><span class="muted small">${esc(text || '')}</span></div>
    <div id="call-video" style="margin-top:8px"></div>
    <div class="row" style="margin-top:8px;gap:6px">
      <button class="btn small danger" onclick="endCall()">Завершить</button>
    </div>`;
}

async function startCall(peerId) {
  if (!navigator.mediaDevices || !window.RTCPeerConnection) { toast('Браузер не поддерживает WebRTC', true); return; }
  try {
    CALL.callId = 'call_' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    CALL.peer = peerId;
    CALL.stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: true });
    CALL.pc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] });
    CALL.stream.getTracks().forEach((t) => CALL.pc.addTrack(t, CALL.stream));
    CALL.pc.onicecandidate = (e) => { if (e.candidate) sendSignal(peerId, 'ice', e.candidate.toJSON()); };
    CALL.pc.ontrack = (e) => { const v = document.createElement('video'); v.autoplay = true; v.playsInline = true; v.srcObject = e.streams[0]; v.style.width = '100%'; document.getElementById('call-video').appendChild(v); };
    callStatus('вызов…');
    await sendSignal(peerId, 'ring', {});
    const offer = await CALL.pc.createOffer();
    await CALL.pc.setLocalDescription(offer);
    await sendSignal(peerId, 'offer', { sdp: offer.sdp, type: offer.type });
    startSignalPolling();
  } catch (e) { toast('Не удалось начать звонок: ' + e.message, true); endCall(); }
}

async function sendSignal(to, kind, data) {
  return apiJson('/api/calls/signal', 'POST', { to_device: to, call_id: CALL.callId, kind, data });
}

function startSignalPolling() {
  if (CALL.timer) clearInterval(CALL.timer);
  CALL.timer = setInterval(async () => {
    try {
      const res = await apiJson('/api/calls/signals');
      const myId = S.status?.identity?.device_id;
      const fresh = Date.now() - 90 * 1000;
      for (const s of (res.signals || [])) {
        if (CALL.seen.has(s.signal_id)) continue;
        CALL.seen.add(s.signal_id);
        if (s.from_device === myId || s.to_device !== myId) continue;
        if (Date.parse(s.created_at || '') < fresh) continue;
        if (!CALL.callId && s.kind === 'ring') { CALL.callId = s.call_id; CALL.peer = s.from_device; }
        if (s.call_id !== CALL.callId) continue;
        await handleSignal(s);
      }
    } catch (_) { /* polling */ }
  }, 3000);
}

async function handleSignal(s) {
  if (s.kind === 'hangup' || s.kind === 'decline') { callStatus(s.kind === 'decline' ? 'отклонён' : 'завершён'); setTimeout(endCall, 1500); return; }
  if (s.from_device === S.status?.identity?.device_id) return;
  if (!CALL.pc && s.kind === 'ring') {
    if (!confirm('Входящий звонок. Принять?')) { await apiJson('/api/calls/signal', 'POST', { to_device: s.from_device, call_id: s.call_id, kind: 'decline', data: {} }); CALL.callId = null; return; }
    try {
      CALL.callId = s.call_id;
      CALL.peer = s.from_device;
      CALL.stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: true });
      CALL.pc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] });
      CALL.stream.getTracks().forEach((t) => CALL.pc.addTrack(t, CALL.stream));
      CALL.pc.onicecandidate = (e) => { if (e.candidate) sendSignal(CALL.peer, 'ice', e.candidate.toJSON()); };
      CALL.pc.ontrack = (e) => { const v = document.createElement('video'); v.autoplay = true; v.playsInline = true; v.srcObject = e.streams[0]; v.style.width = '100%'; document.getElementById('call-video').appendChild(v); };
      callStatus('подключение…');
    } catch (e) { toast('Нет доступа к камере/микрофону: ' + e.message, true); return; }
  }
  if (!CALL.pc) return;
  if (s.kind === 'offer') {
    await CALL.pc.setRemoteDescription({ type: 'offer', sdp: s.data.sdp });
    const answer = await CALL.pc.createAnswer();
    await CALL.pc.setLocalDescription(answer);
    await sendSignal(s.from_device, 'answer', { sdp: answer.sdp, type: answer.type });
  } else if (s.kind === 'answer') {
    await CALL.pc.setRemoteDescription({ type: 'answer', sdp: s.data.sdp });
    callStatus('на связи');
  } else if (s.kind === 'ice' && s.data) {
    try { await CALL.pc.addIceCandidate(s.data); } catch (_) { /* late candidate */ }
  }
}

async function endCall() {
  if (CALL.timer) clearInterval(CALL.timer);
  if (CALL.peer && CALL.callId) { try { await sendSignal(CALL.peer, 'hangup', {}); } catch (_) { /* ignore */ } }
  if (CALL.pc) { try { CALL.pc.close(); } catch (_) { /* ignore */ } }
  if (CALL.stream) CALL.stream.getTracks().forEach((t) => t.stop());
  CALL.pc = null; CALL.callId = null; CALL.peer = null; CALL.stream = null; CALL.timer = null;
  const box = document.getElementById('call-box');
  if (box) box.remove();
}

