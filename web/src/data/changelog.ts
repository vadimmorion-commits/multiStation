// «Что нового» в программе, коротко и по-человечески; подробности — в CHANGELOG.md.
// Новый выпуск — новая запись СВЕРХУ. Тест tests/changelog.rs не даст выпустить версию без неё.
export interface ChangelogEntry {
  version: string;
  date: string;
  titleRu: string;
  titleEn: string;
  itemsRu: string[];
  itemsEn: string[];
}

export const CHANGELOG_ENTRIES: ChangelogEntry[] = [
  {
    version: '0.3.1',
    date: '31.12.2026',
    titleRu: 'Новый вид разделов и подробная справка',
    titleEn: 'A new look and detailed help',
    itemsRu: [
      '«Мой ПК» разложен по вкладкам, подробности раскрываются по нажатию.',
      'Обновлены «Кинотеатр», телеканалы и выбор источников.',
      'Три вида стекла карточек на выбор и уточнённые цвета тем.',
      'На телефоне экран «Рекомендации по месту» открывается в цветах вашей темы.',
      'В «Справке» — пошаговые инструкции: телеканалы и Торрент-ТВ, проводник и пароли, «Мой ПК».',
      'Программа запускается на чистой Windows: отдельная библиотека Visual C++ больше не нужна.',
    ],
    itemsEn: [
      '“My PC” is split into tabs; details open on demand.',
      'Updated Cinema, TV channels and source selection.',
      'Three card glass styles to choose from and refined theme colours.',
      'On the phone, the storage advice screen follows your theme.',
      'Help now has step-by-step guides: TV channels and Torrent TV, explorer and passwords, “My PC”.',
      'The program runs on a clean Windows: no separate Visual C++ library is needed.',
    ],
  },
  {
    version: '0.3.0',
    date: '30.12.2026',
    titleRu: 'Управление экраном, доступ из интернета, кинотеатр',
    titleEn: 'Screen control, access over the internet, cinema',
    itemsRu: [
      'Управление экраном: компьютером и телефоном своей семьи, только с паролем доступа; телефон спрашивает согласие каждый раз.',
      'Через интернет, не из дома (выключено, пока не включите): управление экраном и проводник, по паролю доступа.',
      'Показ своего экрана семье в домашней сети — только посмотреть.',
      'Проводник: файлы своих и открытых вам устройств; порядок на рабочем столе и «Мой ПК».',
      'Кинотеатр: витрина, телеканалы по своим плейлистам, канал в углу, внешний торрент-движок (выключен).',
      'Чаты: вложения и голосовые сообщения; контакты через Tor и Yggdrasil (по выбору).',
      'В «Кинотеатре» — кнопка «Телеканалы».',
      'Телеканал не открылся — пробуются одноимённые из того же списка, а причина видна прямо на окне видео.',
      'Украшения не показываются, пока на экране проигрыватель.',
      'Выбор файла — крупной кнопкой.',
      '«Кинотеатр» разложен по вкладкам, каналы — карточками.',
      'Торрент-ТВ: поиск движка в домашней сети и общий доступ к нему.',
      'Конвертер видео по желанию: для каналов, которые окно не показывает.',
      'Каналы acestream:// из плейлистов играют через ваш Ace Stream.',
      'Фильмы из плейлистов продолжаются с того же места.',
      'Оборвавшийся телеканал переподключается сам, а не сдаётся сразу.',
      'Ленты кинотеатра удобно листать; можно забыть один канал, перед этим программа переспрашивает.',
      'Торрент-ТВ: TorrServer ставится из программы (по вашему нажатию).',
      'Версия и время сборки в шапке; в полях пароля — кнопка «показать».',
    ],
    itemsEn: [
      'Screen control of your family computers and phones, only with an access password; a phone asks for consent every time.',
      'Over the internet, away from home (off until you turn it on): screen control and file explorer, by access password.',
      'Show your screen to the family on the home network, view only.',
      'Explorer for your own devices and folders shared with you; desktop tidy-up and “My PC”.',
      'Cinema: showcase, TV channels from your playlists, a channel in the corner, external torrent engine (off).',
      'Chats: attachments and voice messages; contacts through Tor and Yggdrasil (optional).',
      'A “TV channels” button in Cinema.',
      'If a TV channel fails, same-named ones from the list are tried, and the reason is shown on the video.',
      'No decorations while a player is on screen.',
      'A large button for choosing a file.',
      'Cinema is split into tabs, channels are cards.',
      'Torrent TV: find the engine in the home network and share it.',
      'An optional video converter for channels the window cannot show.',
      'acestream:// channels from playlists play through your Ace Stream.',
      'Films from playlists resume where you stopped.',
      'A TV channel that breaks off reconnects instead of giving up at once.',
      'Cinema shelves scroll comfortably; one channel can be forgotten, with a confirmation.',
      'Torrent TV: TorrServer can be installed from the app (when you ask).',
      'Version and build time in the header; a “show” button in password fields.',
    ],
  },
  {
    version: '0.2.9',
    date: '22.12.2026',
    titleRu: 'Связь между семьями',
    titleEn: 'Links between families',
    itemsRu: [
      'Фото можно отправить в «Документы».',
      'Запросы между семьями-контактами шифруются от устройства до устройства.',
      'Посредник из семьи, друзей и соседей и доступ снаружи по IPv6 и UPnP — выключены, пока не включите.',
    ],
    itemsEn: [
      'Photos can be sent to “Documents”.',
      'Requests between contact families are encrypted end to end.',
      'A relay among family, friends and neighbours, and outside access over IPv6 and UPnP, off until you turn them on.',
    ],
  },
  {
    version: '0.2.8',
    date: '21.12.2026',
    titleRu: 'Новый раздел «Медиа»',
    titleEn: 'New Media section',
    itemsRu: [
      'Вкладки, группировка, виды, сортировка, избранное и «Продолжить просмотр».',
      'Музыка играет на всех страницах, видео сворачивается в угол.',
      'Теги и обложки музыки.',
    ],
    itemsEn: [
      'Tabs, grouping, views, sorting, favourites and “Continue watching”.',
      'Music plays on every page, video shrinks into the corner.',
      'Music tags and covers.',
    ],
  },
  {
    version: '0.2.7',
    date: '20.12.2026',
    titleRu: 'Исправления обновления',
    titleEn: 'Update fixes',
    itemsRu: ['После обновления больше не появляется «Файлы программы изменены», новое окно не открывается поверх старого.'],
    itemsEn: ['No more “Program files modified” after an update, and the new window no longer opens over the old one.'],
  },
  {
    version: '0.2.6',
    date: '20.12.2026',
    titleRu: 'Папки в медиа и установщик',
    titleEn: 'Media folders and installer',
    itemsRu: [
      'Группировка по папкам, групповая отметка, удаление в корзину, «Поделиться».',
      'Закрытие окна закрывает программу; исправлены ярлык, значок и установка из скачанного файла.',
    ],
    itemsEn: [
      'Folder grouping, bulk selection, delete to the recycle bin, sharing.',
      'Closing the window closes the program; shortcut, icon and installing from the downloaded file fixed.',
    ],
  },
  {
    version: '0.1.0',
    date: '18.12.2026',
    titleRu: 'Первый выпуск',
    titleEn: 'First release',
    itemsRu: ['Чаты, файлы, медиа и заметки семьи на своих устройствах, без облака.'],
    itemsEn: ['Family chats, files, media and notes on your own devices, no cloud.'],
  },
];
