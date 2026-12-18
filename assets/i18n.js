'use strict';

// Двуязычность RU/EN. Язык выбирается при первом запуске, хранится локально,
// переключается в шапке. Ключи добавляются в I18N.en / I18N.ru по мере перевода разделов.

const I18N = {
  en: {
    brandSub: 'personal station',
    navGroupMain: 'Main', navGroupMedia: 'Media', navGroupPersonal: 'Personal', navGroupSystem: 'System',
    settings: 'Settings',
    paletteTrigger: 'Go to section…', palettePlaceholder: 'Section or action…', paletteEmpty: 'Nothing found',
    fontFamily: 'Font', fontSans: 'Sans-serif', fontSerif: 'Serif', fontMono: 'Monospace',
    uiScale: 'Element scale', scaleCompact: 'Compact', scaleNormal: 'Normal', scaleLarge: 'Large',
    appearanceHint: 'Font, scale and theme apply immediately and are stored on this device only.',
    lightDark: 'Light / dark theme', themeLight: 'Light theme', themeDark: 'Dark theme',
    navLabel: 'Workspace',
    dashboard: 'Overview', chats: 'Chats', notes: 'Notes', tasks: 'Tasks',
    library: 'Library', files: 'Files', media: 'Media', devices: 'Devices & network',
    search: 'Search', backups: 'Backups', security: 'Security', help: 'Guide', calendar: 'Calendar', projects: 'Projects',
    loading: 'loading…', sync: 'Sync now', noNetwork: 'no network', localNode: 'Local node',
    close: 'Close',
    nodeLocked: 'Node locked',
    lockedHint: 'Enter the password and confirmation code to continue.',
    password: 'Password', totpCode: 'Code from the app (or a recovery code)',
    totpPlaceholder: '123456 or XXXX-XXXX', unlock: 'Unlock',
    watch: 'Watch', listen: 'Listen', delete: 'Delete', add: 'Add', save: 'Save', cancel: 'Cancel',
    addExternalSource: 'Add external source',
    titleOptional: 'Title (optional)',
    urlPlaceholder: 'https://example.com/stream/video.mp4',
    externalHint: 'Direct stream link (MP4, WebM, MP3, M4A, OGG). For HLS (.m3u8) the browser must support it natively. Links are stored locally on this node.',
    sources: 'Sources', noSources: 'No external sources yet.',
    sourceAdded: 'Source added', sourceDeleted: 'Source deleted',
    enterUrl: 'Enter a stream URL',
    hlsHint: 'HLS stream: the browser may not support m3u8 natively. Try MP4/WebM or install an HLS extension.',
    kindVideo: 'video', kindAudio: 'audio',
    language: 'Language', chooseLanguage: 'Choose language', continue: 'Continue',
    interfaceSettings: 'Interface settings',
    languageHint: 'Interface language on this device. Applies immediately; the choice is stored locally.',
    pluginsTitle: 'Installed components',
    pluginsHint: 'Codecs and players are installed on demand into data/plugins/. Files are verified by SHA-256; signed ones by the registry key.',
    pluginInstalled: 'installed', pluginAvailable: 'available', pluginPlanned: 'planned',
    pluginInstall: 'Install', pluginRemove: 'Remove', pluginEnable: 'Enable', pluginDisable: 'Disable',
    pluginSoon: 'Coming soon', pluginInstalledToast: 'Component installed', pluginRemovedToast: 'Component removed',
    theme: 'Theme', themeHint: 'Dark or light palette for this device. Applies immediately and is stored locally.',
  },
  ru: {
    brandSub: 'личная станция',
    navGroupMain: 'Основное', navGroupMedia: 'Медиа', navGroupPersonal: 'Личное', navGroupSystem: 'Система',
    settings: 'Настройки',
    paletteTrigger: 'Перейти к разделу…', palettePlaceholder: 'Раздел или действие…', paletteEmpty: 'Ничего не найдено',
    fontFamily: 'Шрифт', fontSans: 'Без засечек', fontSerif: 'С засечками', fontMono: 'Моноширинный',
    uiScale: 'Масштаб элементов', scaleCompact: 'Компактно', scaleNormal: 'Обычно', scaleLarge: 'Крупно',
    appearanceHint: 'Шрифт, масштаб и тема применяются сразу и хранятся только на этом устройстве.',
    lightDark: 'Светлая / тёмная тема', themeLight: 'Светлая тема', themeDark: 'Тёмная тема',
    navLabel: 'Пространство',
    dashboard: 'Обзор', chats: 'Чаты', notes: 'Заметки', tasks: 'Задачи',
    library: 'Библиотека', files: 'Файлы', media: 'Медиа', devices: 'Устройства и сеть',
    search: 'Поиск', backups: 'Резервные копии', security: 'Безопасность', help: 'Справка', calendar: 'Календарь', projects: 'Проекты',
    loading: 'загрузка…', sync: 'Синхронизировать', noNetwork: 'нет сети', localNode: 'Локальный узел',
    close: 'Закрыть',
    nodeLocked: 'Узел заблокирован',
    lockedHint: 'Введите пароль и код подтверждения, чтобы продолжить.',
    password: 'Пароль', totpCode: 'Код из приложения (или код восстановления)',
    totpPlaceholder: '123456 или XXXX-XXXX', unlock: 'Разблокировать',
    watch: 'Смотреть', listen: 'Слушать', delete: 'Удалить', add: 'Добавить', save: 'Сохранить', cancel: 'Отмена',
    addExternalSource: 'Добавить внешний источник',
    titleOptional: 'Название (необязательно)',
    urlPlaceholder: 'https://example.com/stream/video.mp4',
    externalHint: 'Прямая ссылка на поток (MP4, WebM, MP3, M4A, OGG). Для HLS (.m3u8) нужно встроенное воспроизведение в браузере. Ссылки хранятся локально на этом узле.',
    sources: 'Источники', noSources: 'Внешних источников пока нет.',
    sourceAdded: 'Источник добавлен', sourceDeleted: 'Источник удалён',
    enterUrl: 'Укажите ссылку на поток',
    hlsHint: 'HLS-поток: браузер может не поддерживать m3u8 напрямую. Попробуйте MP4/WebM или установите расширение HLS.',
    kindVideo: 'видео', kindAudio: 'аудио',
    language: 'Язык', chooseLanguage: 'Выберите язык', continue: 'Продолжить',
    interfaceSettings: 'Настройки интерфейса',
    languageHint: 'Язык интерфейса этого устройства. Применяется сразу, выбор хранится локально.',
    pluginsTitle: 'Установленные компоненты',
    pluginsHint: 'Кодеки и плееры ставятся по мере надобности в каталог data/plugins/. Файлы проверяются по SHA-256, подписанные — по ключу реестра.',
    pluginInstalled: 'установлен', pluginAvailable: 'доступен', pluginPlanned: 'запланирован',
    pluginInstall: 'Установить', pluginRemove: 'Удалить', pluginEnable: 'Включить', pluginDisable: 'Отключить',
    pluginSoon: 'Скоро', pluginInstalledToast: 'Компонент установлен', pluginRemovedToast: 'Компонент удалён',
    theme: 'Тема оформления', themeHint: 'Тёмная или светлая палитра этого устройства. Применяется сразу, выбор хранится локально.',
  },
};

let LANG = 'ru';

function t(key) {
  return (I18N[LANG] && I18N[LANG][key]) || I18N.ru[key] || key;
}

function applyStaticI18n() {
  document.documentElement.lang = LANG;
  document.querySelectorAll('[data-i18n]').forEach((el) => { el.textContent = t(el.dataset.i18n); });
  document.querySelectorAll('[data-i18n-placeholder]').forEach((el) => { el.placeholder = t(el.dataset.i18nPlaceholder); });
  const title = document.querySelector('title');
  if (title) title.textContent = LANG === 'en'
    ? 'MultiStation — personal station' : 'MultiStation — личная станция';
}

function initLang() {
  const saved = localStorage.getItem('dpp_lang');
  if (saved === 'ru' || saved === 'en') {
    LANG = saved;
    applyStaticI18n();
    return;
  }
  // Первый запуск: сначала выбор языка в оверлее, затем автоопределение в подсказке.
  const guessed = (navigator.language || 'en').toLowerCase().startsWith('ru') ? 'ru' : 'en';
  setLang(guessed);
  const overlay = document.getElementById('lang-overlay');
  if (overlay) overlay.classList.remove('hidden');
}

function setLang(lang) {
  if (lang !== 'ru' && lang !== 'en') return;
  LANG = lang;
  localStorage.setItem('dpp_lang', lang);
  applyStaticI18n();
  document.querySelectorAll('.lang-btn').forEach((b) => b.classList.toggle('active', b.dataset.lang === lang));
  const overlay = document.getElementById('lang-overlay');
  if (overlay) overlay.classList.add('hidden');
  if (typeof renderNavLabels === 'function') renderNavLabels();
  if (typeof S !== 'undefined' && typeof refreshCurrentSection === 'function') refreshCurrentSection(true);
}
