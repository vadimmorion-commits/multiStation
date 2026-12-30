// Поиск по настройкам: список мест, до которых можно перейти по словам.

export type SettingsTab = 'appearance' | 'devices' | 'typography' | 'security' | 'general' | 'video' | 'advanced' | 'about';

/** Свёрнутые блоки экрана настроек. */
export type SettingsBlock =
  | 'decor'
  | 'layoutExtra'
  | 'secParent'
  | 'secRemote'
  | 'secNet'
  | 'secAnalytics'
  | 'secLogs'
  | 'secPassword'
  | 'secTotp'
  | 'secProxy';

export interface SettingsSearchEntry {
  id: string;
  tab: SettingsTab;
  section?: SettingsBlock;
  titleRu: string;
  titleEn: string;
  keywords: string;
  /** Пункта нет в детском профиле. */
  adultOnly?: boolean;
  /** Пункт есть только в приложении Android. */
  androidOnly?: boolean;
}

export const SETTINGS_SEARCH_ENTRIES: SettingsSearchEntry[] = [
  { id: 'audio', tab: 'devices', titleRu: 'Аудиоустройства и эквалайзер', titleEn: 'Audio devices & equalizer', keywords: 'звук устройства микрофон динамики камера наушники громкость бас эквалайзер audio mic speaker camera eq bass normalize devices' },
  { id: 'video', tab: 'video', titleRu: 'Источники видео (Кинотеатр)', titleEn: 'Video sources (Cinema)', keywords: 'видео кино кинотеатр источники потоки iptv каналы плейлист video cinema sources streams' },
  { id: 'engine', tab: 'video', adultOnly: true, titleRu: 'Торрент-ТВ: внешний движок', titleEn: 'Torrent TV: external engine', keywords: 'торрент тв torrent tv torrserver ace stream acestream magnet движок модуль engine' },
  { id: 'shell', tab: 'appearance', titleRu: 'Оболочка, плотность и объём', titleEn: 'Shell, density & depth', keywords: 'оболочка интерфейс классика воздушная док домашний экран плитки плотность карточек объём тени shell classic dock launcher density depth' },
  { id: 'layout-extra', tab: 'appearance', section: 'layoutExtra', titleRu: 'Компоновка (телефон, ширина, панель)', titleEn: 'Layout extras (phone, width, rail)', keywords: 'телефон ширина рабочая область нижнее меню боковая панель иконки компактная phone mobile width sidebar rail nav labels' },
  { id: 'android', tab: 'appearance', androidOnly: true, titleRu: 'Настройки на этом телефоне', titleEn: 'Settings on this phone', keywords: 'android телефон батарея разрешения сканер автозапуск мобильная сеть папка копий permissions battery scanner' },
  { id: 'decor', tab: 'appearance', section: 'decor', titleRu: 'Декор фона', titleEn: 'Ambient decor', keywords: 'декор фон анимация гирлянда шедевр гравюра узоры атмосфера хэллоуин новый год зима осень 8 марта море техно ботаника руны славянский кельтский быстрая панель акцент праздники decor ambient masterpiece garland' },
  { id: 'lang', tab: 'appearance', titleRu: 'Язык интерфейса', titleEn: 'Interface language', keywords: 'язык русский english language locale ru en' },
  { id: 'tone', tab: 'appearance', titleRu: 'Тон гаммы и матовое стекло', titleEn: 'Palette tone & frosted glass', keywords: 'тон контраст гамма сочность мягкий контрастный светлее глубокий темнее чёткость матовое стекло размытие tone contrast deep soft rich blur glass' },
  { id: 'themes', tab: 'appearance', titleRu: 'Темы оформления', titleEn: 'Color themes', keywords: 'тема светлая тёмная палитра цвет theme light dark palette color' },
  { id: 'fonts', tab: 'typography', titleRu: 'Шрифты и масштаб интерфейса', titleEn: 'Fonts & interface scale', keywords: 'шрифт размер масштаб простой вид межстрочный интервал текст font size scale simple view line height typography' },
  { id: 'sec-parent', tab: 'security', section: 'secParent', titleRu: 'Родительский контроль', titleEn: 'Parental controls', keywords: 'родительский контроль режим детский профиль дети ограничения роль parent child' },
  { id: 'sec-remote', tab: 'security', section: 'secRemote', titleRu: 'Управление этим устройством', titleEn: 'Remote control of this device', keywords: 'удалённое управление компьютером телефоном экран мышь клавиатура доступ пароль через интернет посредник iroh remote control screen internet relay' },
  { id: 'sec-net', tab: 'security', section: 'secNet', titleRu: 'Сеть и безопасность', titleEn: 'Network & security', keywords: 'сеть безопасность доступ снаружи шифрование tls узлы блокировка адрес network security firewall' },
  { id: 'sec-analytics', tab: 'security', section: 'secAnalytics', titleRu: 'Аналитика и статистика', titleEn: 'Analytics & usage', keywords: 'аналитика статистика обезличенная отправка телеметрия analytics stats telemetry' },
  { id: 'sec-logs', tab: 'security', section: 'secLogs', titleRu: 'Журнал приложения', titleEn: 'Application log', keywords: 'журнал логи события ошибки log history events' },
  { id: 'sec-password', tab: 'security', section: 'secPassword', titleRu: 'Вход на этом устройстве (пароль)', titleEn: 'Local device password', keywords: 'пароль вход блокировка устройства password lock' },
  { id: 'sec-totp', tab: 'security', section: 'secTotp', titleRu: 'Двухфакторное подтверждение (2FA)', titleEn: 'Two-factor auth (2FA)', keywords: '2fa totp двухфакторное подтверждение код секрет резервные коды' },
  { id: 'sec-tips', tab: 'security', titleRu: 'Подсказки и рекомендации', titleEn: 'Tips & suggestions', keywords: 'подсказки советы рекомендации tips suggestions' },
  { id: 'sec-proxy', tab: 'security', section: 'secProxy', titleRu: 'Прокси для подключений', titleEn: 'External connection proxy', keywords: 'прокси proxy vpn url сервер внешние подключения' },
  { id: 'general', tab: 'general', titleRu: 'Запуск и работа в фоне', titleEn: 'Startup & background', keywords: 'общие автозапуск фон трей выход general startup background tray quit' },
  { id: 'desktop-shortcuts', tab: 'general', adultOnly: true, titleRu: 'Ярлыки на рабочем столе', titleEn: 'Desktop shortcuts', keywords: 'ярлыки рабочий стол windows фото видео чаты shortcuts desktop' },
  { id: 'chat-trash', tab: 'general', titleRu: 'Удалённые чаты (корзина)', titleEn: 'Deleted chats (trash)', keywords: 'удалённые чаты корзина восстановить trash restore chats' },
  { id: 'advanced', tab: 'advanced', titleRu: 'Технические детали и разделы', titleEn: 'Tech details & hidden sections', keywords: 'расширенные технические детали uuid sha-256 скрыть разделы меню advanced tech details hide sections' },
  { id: 'about', tab: 'about', titleRu: 'О программе и обновления', titleEn: 'About & updates', keywords: 'о программе версия обновления что нового релиз лицензия about version update changelog' },
];
