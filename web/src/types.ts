export type Lang = 'ru' | 'en';

export type ThemeId =
  | 'dark-obsidian'
  | 'dark-forest'
  | 'dark-espresso'
  | 'dark-nord'
  | 'dark-amethyst'
  | 'dark-oled'
  | 'light-meadow'
  | 'light-sky'
  | 'light-amber'
  | 'light-paper'
  | 'light-lavender'
  | 'light-rose';

export type FontFamilyId =
  | 'system'
  | 'inter'
  | 'roboto'
  | 'pt-sans'
  | 'nunito'
  | 'montserrat'
  | 'ibm-plex-sans'
  | 'pt-serif'
  | 'lora'
  | 'merriweather'
  | 'comfortaa'
  | 'jetbrains-mono'
  // значения прежних сборок: system, pt-serif, jetbrains-mono
  | 'sans'
  | 'serif'
  | 'mono';
export type ScaleMode = 'compact' | 'normal' | 'large';
export type UiScalePercent = 100 | 125 | 150 | 175;
export type UiDensityMode = 'comfortable' | 'normal' | 'compact';
export type WorkspaceWidthMode = 'normal' | 'wide';
export type MobileNavLabelsMode = 'auto' | 'show' | 'icons';
/** «Простой вид»: 'auto' включает его на телефоне при 150 % и крупнее. */
export type SimpleViewOverride = 'auto' | 'on' | 'off';

export type AmbientThemeId =
  | 'tech'
  | 'botanical'
  | 'slavic'
  | 'celtic'
  | 'runes'
  | 'winter'
  | 'march8'
  | 'autumn'
  | 'halloween'
  | 'sea'
  | 'christmas';
export type AmbientStyleMode = 'off' | 'engraving' | 'ornament' | 'atmosphere' | 'masterpiece';
export type AmbientMotionMode = 'static' | 'gentle' | 'interactive';
export type ChristmasGarlandMode = 'twinkle' | 'chase' | 'alternate' | 'pulse' | 'warm' | 'steady';

export type UiShell = 'classic' | 'dock' | 'launcher';

export type SectionId =
  | 'home'
  | 'overview'
  | 'chats'
  | 'media'
  | 'cinema'
  | 'files'
  | 'explorer'
  | 'workspace'
  | 'network'
  | 'devices'
  | 'backups'
  | 'settings'
  | 'help';

export type MediaTab = 'photos' | 'video' | 'music' | 'streams' | 'plugins';

export type NetworkCondition = 'normal' | 'restricted' | 'lan_only' | 'offline';
export type PayloadType = 'text' | 'photo' | 'video' | 'call';

export type TransportId =
  | 'lan_http'
  | 'webrtc_p2p'
  | 'https_direct'
  | 'yggdrasil'
  | 'tor_onion'
  | 'proxy_tunnel'
  | 'local_mesh_ble'
  | 'offline_bundle';

export interface ThemeMeta {
  id: ThemeId;
  mode: 'light' | 'dark';
  nameRu: string;
  nameEn: string;
  canvas: string;
  surface: string;
  accent: string;
}

export type AudioDeviceKind = 'audiooutput' | 'audioinput' | 'videoinput';

export interface AudioDeviceOption {
  id: string;
  kind: AudioDeviceKind;
  label: string;
  category: 'default' | 'headphones' | 'headset' | 'speakers' | 'mic' | 'camera';
  connection: string;
  isSystemDetected?: boolean;
}

/** Тени и подъём карточек. */
export type UiDepthMode = 'flat' | 'elevated' | 'expressive';
/** Тон и контраст гаммы темы. */
export type ThemeTone = 'soft' | 'balanced' | 'rich';
export type GlassMode = 'solid' | 'frosted' | 'liquid';

export interface AppSettings {
  lang: Lang;
  theme: ThemeId;
  fontFamily: FontFamilyId;
  fontSize: number; // 13..18
  lineHeight: number; // 1.4 | 1.55 | 1.75
  scale: ScaleMode;
  /** Размер интерфейса (хранится на этом устройстве). Не задан у тех, кто его не выбирал: действует `scale`. */
  uiScale?: UiScalePercent;
  simpleViewOverride?: SimpleViewOverride;
  /** Компоновка (хранится на этом устройстве). */
  uiDensity?: UiDensityMode;
  /** Объём; не задано — «приподнято». */
  uiDepth?: UiDepthMode;
  /** Тон гаммы; не задано — «средний». */
  themeTone?: ThemeTone;
  /** Матовое стекло карточек поверх декора; не задано — выключено. */
  cardBlur?: boolean;
  glassMode?: GlassMode;
  /** Сила стекла, 20..100. */
  glassIntensity?: number;
  workspaceWidth?: WorkspaceWidthMode;
  /** Боковое меню свёрнуто в полосу значков (оболочка «Классика»). */
  sidebarCollapsed?: boolean;
  /** Подписи нижнего меню телефона; 'auto' прячет их на экране уже 375 px. */
  mobileNavLabels?: MobileNavLabelsMode;
  mediaOpenMode: 'internal' | 'external' | 'ask';
  speedLimitMbps: number; // 0 = unlimited
  notificationsEnabled: boolean;
  advancedMode: boolean;
  showTechDetails: boolean;
  hiddenSections: SectionId[];
  proxyUrl: string;
  passwordEnabled: boolean;
  twoFactorEnabled: boolean;
  backupIntervalHours: number;
  // Audio & Communication Devices (shared across Calls, Video, and Music)
  outputDeviceId: string;
  /** Свой проигрыватель на ПК: '' — музыка играет в окне программы, 'default' или id устройства — напрямую. */
  nativeAudioDevice?: string;
  nativeAudioExclusive?: boolean;
  separateCallOutput: boolean;
  callOutputDeviceId: string;
  inputDeviceId: string;
  cameraDeviceId: string;
  outputVolume: number; // 0..100
  micGain: number; // 0..100
  noiseSuppression: boolean;
  echoCancellation: boolean;
  autoGainControl: boolean;
  // Smart Local Organizer & Duplicate Protection
  organizerTemplate: 'by_year' | 'by_topic' | 'combined' | 'virtual_links';
  organizerAutoMode: 'preview' | 'auto_new';
  duplicatePolicy: 'notify_only' | 'suggest_action' | 'silent';
  quarantineDays: number;
  // Mobile Wi-Fi Media Sync & Server Thumbnail Cache
  phoneWifiAutoBackup: boolean;
  thumbnailCacheEnabled: boolean;
  // Оболочка: боковое меню или домашний экран из плиток (хранится на этом устройстве)
  uiShell: UiShell;
  /** Ширина окна меньше 1024px. */
  mobileUiShell: Exclude<UiShell, 'dock'> | 'same';

  // User Activity / Presence Mode
  presenceMode: PresenceMode;
  autoAwayMinutes: number; // 0 = off, 1 | 5 | 15
  // Декор фона (хранится на этом устройстве)
  ambientStyle: AmbientStyleMode;
  ambientTheme: AmbientThemeId;
  /** Не задано, пока человек не выбрал сам: «плавно», на слабых устройствах «статика». */
  ambientMotion?: AmbientMotionMode;
  ambientOpacity: number; // 5..100
  ambientSpeed: number; // 0.2..2.5
  ambientDensity: number; // 0..2.5
  /** Плавность летящих украшений, кадров в секунду; не задано — 60. */
  ambientFps?: 30 | 60;
  /** Плавающая кнопка быстрого выбора декора. */
  ambientPanelEnabled: boolean;
  /** Акцент кнопок в тон декора. */
  accentFromDecor: boolean;
  christmasGarlandMode: ChristmasGarlandMode;
  /** Нажатие по краю экрана переключает режим гирлянды. */
  garlandEdgeClicks: boolean;
  /** Подсказка перед праздником. */
  ambientHolidayHints: boolean;
  /** Ключ праздника, на подсказку о котором уже ответили. */
  ambientHintSeen: string;
}

export type PresenceMode =
  | 'active_interrupt'
  | 'notify_only'
  | 'dnd'
  | 'in_call'
  | 'away';

/** 'unknown': присутствие собеседника неизвестно (серверные чаты семьи не знают, кто сейчас в сети). */
export type PeerPresenceStatus = 'online' | 'in_call' | 'away' | 'dnd' | 'offline' | 'unknown';

export interface IncomingCallEvent {
  id: string;
  chatId: string;
  peerName: string;
  peerDevice: string;
  mode: 'video' | 'audio';
  interruptMedia: boolean;
}

export interface IncomingMessageAlert {
  id: string;
  chatId: string;
  senderName: string;
  preview: string;
  interruptMedia: boolean;
  autoCloseMs?: number; // e.g., 5000ms in notify_only mode
}

export interface OrganizerPlanItem {
  id: string;
  domain: 'media' | 'documents';
  fileName: string;
  sizeLabel: string;
  sourcePath: string;
  deviceName: string;
  year: string;
  month: string;
  topic: string;
  sha256: string;
  applied: boolean;
  linkedOnly?: boolean;
}

export interface DuplicateGroup {
  id: string;
  domain: 'media' | 'documents';
  fileName: string;
  sizeLabel: string;
  sha256: string;
  copies: {
    id: string;
    deviceName: string;
    path: string;
    isPrimary: boolean;
    status: 'active' | 'linked' | 'quarantined';
  }[];
}

export interface ChatReaction {
  label: string;
  count: number;
  reacted: boolean;
}

export interface ChatMessage {
  id: string;
  senderId: string;
  senderName: string;
  isMe: boolean;
  text: string;
  time: string;
  dateGroup: string;
  /** local: других активных устройств в семье нет, сообщение сохранено только на этом устройстве. */
  status: 'queued' | 'sent' | 'delivered' | 'read' | 'failed' | 'local';
  /** Для своих сообщений senderName пуст (isMe): подпись «Я» подставляется при показе на языке интерфейса. */
  replyTo?: { id?: string; senderName: string; preview: string; senderMine?: boolean };
  /** Имя автора исходного сообщения, если это пересланное сообщение. */
  forwardedFrom?: string;
  /** Удалено у всех: тело пустое, показывается серая строка. */
  deleted?: boolean;
  /** Время правки (ISO), если сообщение изменено. */
  editedAt?: string;
  /** В избранном у этого устройства. */
  starred?: boolean;
  /** Время создания, мс от эпохи (для «Отменить отправку»). */
  createdMs?: number;
  attachment?: {
    type: 'photo' | 'file' | 'voice';
    title: string;
    meta: string;
    imageSrc?: string;
    duration?: string;
    /** Настоящее вложение: хэш содержимого, размер, миниатюра (base64 JPEG) и есть ли оно на этом устройстве. */
    hash?: string;
    size?: number;
    thumb?: string;
    local?: boolean;
  };
  reactions: ChatReaction[];
  transportUsed?: string;
  isSystem?: boolean;
  edited?: boolean;
  /** У сообщения есть вложение, которое браузер пока не умеет показывать: рисуется серая заглушка «Вложение». */
  hasAttachment?: boolean;
  /** Тип вложения с сервера (photo, file, voice…), если указан. */
  attachmentKind?: string;
}

export interface ChatThread {
  id: string;
  /** Название чата; пусто, если у чата нет названия (тогда при показе подставляется «Чат» на языке интерфейса). */
  title: string;
  untitled?: boolean;
  kind: 'group' | 'direct';
  deviceLabel: string;
  online: boolean;
  peerStatus: PeerPresenceStatus;
  pinned: boolean;
  pinnedMessageId?: string;
  muted?: boolean;
  /** Заглушён до (мс от эпохи); без значения при muted — навсегда. */
  mutedUntil?: number;
  /** Узел отдаёт поле muted: кнопку «Заглушить» можно показывать. */
  muteSupported?: boolean;
  unread: number;
  missedCalls?: number;
  lastTime: string;
  members: string[];
  messages: ChatMessage[];
  /** Можно очистить историю и удалить чат у всех (создатель чата). */
  canModerate?: boolean;
  canDelete?: boolean;
  /** Последнее сообщение удалено у всех (для строки в списке). */
  lastDeleted?: boolean;
  /** Текст и автор последнего сообщения с сервера (для списка, пока сообщения чата не загружены). */
  lastBody?: string;
  lastSender?: string;
  /** Сообщения с сервера уже загружались (иначе пустой список означает «ещё не загружено»). */
  loaded?: boolean;
  /** Чат удалён у всех на другом устройстве. */
  chatDeleted?: boolean;
}

export type MediaSourceKind = 'local' | 'remote' | 'pc_file';
export type MusicRepeatMode = 'off' | 'all' | 'one';
export type MediaViewMode = 'list' | 'table' | 'grid';
export type MediaTileSize = 'sm' | 'md' | 'lg';
export type MediaGroupMode = 'flat' | 'folder' | 'tree' | 'date' | 'album' | 'artist';
export type MediaSortBy = 'name' | 'date' | 'size' | 'duration';

export interface MediaResumePrompt {
  kind: 'music' | 'video';
  itemId: string;
  title: string;
  reason: 'call' | 'message';
  positionSec: number;
}

export interface MediaSectionPrefs {
  viewMode: Record<'photos' | 'video' | 'music', MediaViewMode>;
  tileSize: Record<'photos' | 'video' | 'music', MediaTileSize>;
  groupMode: Record<'photos' | 'video' | 'music', MediaGroupMode>;
  sortBy: Record<'photos' | 'video' | 'music', MediaSortBy>;
  sortDir: 'asc' | 'desc';
  density: 'comfortable' | 'compact';
  showColumns: {
    folder: boolean;
    date: boolean;
    size: boolean;
    duration: boolean;
  };
  blockOrder: ('continue' | 'favorites' | 'library')[];
  hiddenBlocks: ('continue' | 'favorites' | 'library')[];
  /** Показывать в «Фото» сканы документов (с пометкой). */
  showDocScans: boolean;
}

export interface PhotoItem {
  id: string;
  title: string;
  album: string;
  folder: string;
  fullPath?: string;
  date: string;
  dateIso: string;
  size: string;
  sizeBytes: number;
  dimensions: string;
  camera: string;
  /** Уменьшенная копия для сетки (Android). */
  thumb?: string;
  src: string;
  sharedWithFamily: boolean;
  sha256: string;
  sourceKind?: MediaSourceKind;
  sourceDevice?: string;
  isLocalFile?: boolean;
  /** Фото отправлено в «Документы»: в списке показывается с пометкой. */
  isDocument?: boolean;
}

export interface VideoItem {
  id: string;
  title: string;
  subtitle: string;
  folder: string;
  fullPath?: string;
  dateIso: string;
  durationSec: number;
  progressSec: number;
  resolution: string;
  codec: string;
  size: string;
  sizeBytes: number;
  poster: string;
  videoUrl?: string;
  audioTracks: string[];
  subtitleTracks: { id: string; label: string; sampleLine: string }[];
  sourceDevice: string;
  sourceKind?: MediaSourceKind;
  isLocalFile?: boolean;
}

export interface MusicTrack {
  id: string;
  title: string;
  artist: string;
  album: string;
  folder: string;
  fullPath?: string;
  dateIso: string;
  size: string;
  sizeBytes: number;
  durationSec: number;
  format: string;
  bitrate: string;
  cover: string;
  audioUrl?: string;
  baseFreq: number;
  sourceDevice?: string;
  sourceKind?: MediaSourceKind;
  isLocalFile?: boolean;
}

export interface ExternalStream {
  id: string;
  title: string;
  url: string;
  format: string;
}

export interface CodecPlugin {
  id: string;
  title: string;
  descriptionRu: string;
  descriptionEn: string;
  version: string;
  formats: string;
  size: string;
  status: 'installed' | 'available';
  sha256: string;
}

export interface SharedFileItem {
  id: string;
  name: string;
  category: 'document' | 'archive' | 'project' | 'other';
  projectFolder?: string;
  sizeBytes: number;
  sizeLabel: string;
  updatedAt: string;
  ownerDevice: string;
  storagePolicy: 'keep' | 'on_demand';
  sharedScope: 'private' | 'family' | 'approved_guests' | 'network_read';
  chunksTotal: number;
  chunksSynced: number;
  sha256: string;
}

export interface AccessRequest {
  id: string;
  requesterName: string;
  requesterFamily: string;
  deviceId: string;
  resourceName: string;
  mode: 'stream' | 'download' | 'read_write';
  requestedAt: string;
  expiresIn: string;
  status: 'pending' | 'approved' | 'denied';
  transportHint: string;
}

export interface NoteItem {
  id: string;
  title: string;
  body: string;
  updatedAt: string;
  authorDevice: string;
  conflictVersion?: {
    authorDevice: string;
    updatedAt: string;
    body: string;
  };
}

export interface TaskItem {
  id: string;
  title: string;
  dueDate: string;
  priority: 'high' | 'normal' | 'low';
  done: boolean;
  note: string;
}

export interface CalendarEvent {
  id: string;
  title: string;
  day: number; // day of month (1..31)
  /** Месяц (1..12) и год события; у старых записей без даты берётся текущий месяц. */
  month?: number;
  year?: number;
  time: string;
  reminderMin: number;
  note: string;
  done: boolean;
}

export interface LibraryEntry {
  id: string;
  title: string;
  kind: 'book' | 'film' | 'article' | 'course';
  status: 'want' | 'in_progress' | 'done';
  rating: number;
  note: string;
}

export interface NetworkDevice {
  id: string;
  name: string;
  alias: string;
  role: 'owner' | 'family' | 'guest_hub';
  online: boolean;
  activeTransport: TransportId;
  latencyMs?: number;
  address: string;
  lastSync: string;
  /** Время последней синхронизации в ISO (с сервера), если известно. */
  lastSyncAt?: string;
  scopes: ('messenger' | 'media' | 'disks' | 'remote_control')[];
  isCurrent?: boolean;
}

export interface ConnectionKnock {
  id: string;
  peerId: string;
  displayName: string;
  relationHint: string;
  requestedAccess: string;
  transportHint: string;
  knockCount: number;
  lastKnockAt: string;
  status: 'pending' | 'approved' | 'rejected' | 'blocked';
}

export interface BlacklistEntry {
  id: string;
  peerId: string;
  displayName: string;
  reason: string;
  blockedAt: string;
  knocksBeforeBlock: number;
}

export interface BackupSnapshot {
  id: string;
  createdAt: string;
  size: string;
  encrypted: boolean;
  eventsCount: number;
  verified: boolean;
  kind: 'snapshot' | 'bundle';
}

export interface ActiveCallState {
  active: boolean;
  peerName: string;
  peerDevice: string;
  mode: 'video' | 'audio';
  status: 'ringing' | 'connected';
  muted: boolean;
  camOff: boolean;
  screenSharing: boolean;
  durationSec: number;
  transport: string;
}

// ---------- Диагностика сети и карта связи (GET /api/network/diagnose, /api/network/topology) ----------

export type DiagStatus = 'ok' | 'warn' | 'fail' | 'unknown';

export interface NetDiagCheck {
  /** Стабильный код проверки (peer_listener, firewall_rule, …). */
  code: string;
  status: DiagStatus;
  /** Стабильный код состояния внутри проверки: ключ для переводов. */
  reason: string;
  title: string;
  detail: string;
  fix_hint: string | null;
}

export interface NetDiagnosis {
  condition: DiagStatus;
  /** Состояние сети для интерфейса; null, если узел его не прислал (старый узел). */
  network_condition: NetworkCondition | null;
  checked_at: number;
  checks: NetDiagCheck[];
}

export type TopoVia = 'same_computer' | 'lan' | 'ipv6' | 'internet' | 'ygg' | 'onion' | 'relay' | 'none';
export type TopoEdgeStatus = 'ok' | 'stale' | 'failing' | 'never' | 'unknown';
export type TopoEdgeKind = 'family' | 'contact' | 'hub_link' | 'nearby';
/** `other` — вид узла, который эта версия не знает. */
export type TopoNodeKind = 'this' | 'family' | 'contact' | 'nearby' | 'other';

export interface TopoNode {
  id: string;
  kind: TopoNodeKind;
  name: string;
  short_id: string | null;
  roles: string[];
  /** true: на связи, false: последняя попытка не удалась, null: неизвестно. */
  online: boolean | null;
  address_kind: string;
  relation: string | null;
}

export interface TopoEdge {
  from: string;
  to: string;
  kind: TopoEdgeKind;
  via: TopoVia;
  status: TopoEdgeStatus;
  /** Секунды с любого признака связи; null — связи не было. */
  last_contact_ago: number | null;
  last_sync_ago: number | null;
  /** Секунды с последнего обращения самого устройства к нам (только семья; может отсутствовать). */
  last_inbound_ago?: number | null;
  seen_nearby: boolean;
  routes: TopoVia[];
  queued: number;
}

export interface NetTopology {
  checked_at: number;
  this: Record<string, unknown>;
  nodes: TopoNode[];
  edges: TopoEdge[];
  truncated: { family: number; contacts: number; nearby: number };
}

/** Ответ узла на новый маршрут: данные либо «недоступно на этом узле» (старый узел без маршрута). */
export type NodeFeature<T> = { state: 'ok'; data: T } | { state: 'unavailable' };
