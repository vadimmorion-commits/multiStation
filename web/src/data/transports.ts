import { NetworkCondition, PayloadType, TransportId } from '../types';
import { IconName } from '../components/Icons';

export interface TransportSpec {
  id: TransportId;
  icon: IconName;
  nameRu: string;
  nameEn: string;
  layerRu: string;
  layerEn: string;
  protocolDetail: string;
  bandwidthLabel: string;
  latencyLabel: string;
  worksIn: NetworkCondition[];
  suitableFor: PayloadType[];
  summaryRu: string;
  summaryEn: string;
  implementationNoteRu: string;
  implementationNoteEn: string;
}

/**
 * Full 8-layer communication architecture extending MultiStation's `src/transport.rs`:
 * Covers everything from Gigabit LAN & HTTP/HTTPS to Yggdrasil, Tor, Proxy/Pluggable
 * Transports, Near-Field Bluetooth/Wi-Fi Direct/LoRa Mesh, and zero-network USB Bundles.
 */
export const TRANSPORT_SPECS: TransportSpec[] = [
  {
    id: 'lan_http',
    icon: 'wifi',
    nameRu: 'LAN Прямой (HTTP Range + UDP 43100)',
    nameEn: 'Direct LAN (HTTP Range + UDP 43100)',
    layerRu: 'Уровень 1 · Локальная сеть',
    layerEn: 'Layer 1 · Local Network',
    protocolDetail: 'UDP Broadcast :43100 + HTTP/1.1 Range',
    bandwidthLabel: 'до 1 Гбит/с',
    latencyLabel: '< 2 мс',
    worksIn: ['normal', 'restricted', 'lan_only'],
    suitableFor: ['text', 'photo', 'video', 'call'],
    summaryRu: 'Мгновенный поиск устройств в домашнем Wi-Fi/Ethernet, стриминг 4K видео и звонки вообще без выхода в интернет.',
    summaryEn: 'Instant local peer discovery over home Wi-Fi/Ethernet, 4K streaming and calls with zero internet required.',
    implementationNoteRu: 'Уже в ядре DPP: discovery.rs (UDP 43100) + Axum HTTP Range streaming.',
    implementationNoteEn: 'Already in DPP core: discovery.rs (UDP 43100) + Axum HTTP Range streaming.',
  },
  {
    id: 'webrtc_p2p',
    icon: 'video',
    nameRu: 'WebRTC P2P (ICE / DataChannel)',
    nameEn: 'WebRTC P2P (ICE / DataChannel)',
    layerRu: 'Уровень 2 · Прямой P2P',
    layerEn: 'Layer 2 · Direct P2P',
    protocolDetail: 'DTLS-SRTP + SCTP DataChannel + STUN/TURN/LAN ICE',
    bandwidthLabel: '10–250 Мбит/с',
    latencyLabel: '15–45 мс',
    worksIn: ['normal', 'lan_only'],
    suitableFor: ['text', 'photo', 'video', 'call'],
    summaryRu: 'Аудио- и видеозвонки, демонстрация экрана и прямая пересылка файлов точка-точка через NAT.',
    summaryEn: 'End-to-end encrypted audio/video calls, screen sharing, and direct peer-to-peer file transfer across NAT.',
    implementationNoteRu: 'Сигнализация идёт через подписанный журнал событий узла (не нужен центральный сервер).',
    implementationNoteEn: 'Signaling runs over signed node events—no centralized signaling server required.',
  },
  {
    id: 'https_direct',
    icon: 'globe',
    nameRu: 'Прямой HTTPS / HTTP3 (TLS 1.3)',
    nameEn: 'Direct HTTPS / HTTP3 (TLS 1.3)',
    layerRu: 'Уровень 3 · Интернет напрямую',
    layerEn: 'Layer 3 · Direct Internet',
    protocolDetail: 'TLS 1.3 + Ed25519 Signed Requests + Swarm 256 KB chunks',
    bandwidthLabel: '50–500 Мбит/с',
    latencyLabel: '25–70 мс',
    worksIn: ['normal'],
    suitableFor: ['text', 'photo', 'video', 'call'],
    summaryRu: 'Высокоскоростной канал между домашними узлами разных семей при открытом интернете или белом IP.',
    summaryEn: 'High-speed encrypted connection between family hubs across open internet or reverse-proxied domains.',
    implementationNoteRu: 'Поддерживает рой-докачку блоков по 256 КБ с проверкой целостности SHA-256.',
    implementationNoteEn: 'Supports parallel 256 KB swarm chunk downloads with SHA-256 integrity checks.',
  },
  {
    id: 'yggdrasil',
    icon: 'network',
    nameRu: 'Yggdrasil Encrypted Mesh (IPv6)',
    nameEn: 'Yggdrasil Encrypted Mesh (IPv6)',
    layerRu: 'Уровень 4 · Шифрованная Mesh-сеть',
    layerEn: 'Layer 4 · Encrypted Overlay Mesh',
    protocolDetail: 'IPv6 200::/7 · Curve25519 E2E · Self-healing routing',
    bandwidthLabel: '5–80 Мбит/с',
    latencyLabel: '40–120 мс',
    worksIn: ['normal', 'restricted'],
    suitableFor: ['text', 'photo'],
    summaryRu: 'Сторонняя сеть без проброса портов: Yggdrasil ставит пользователь. Для связи с контактами, только текст и небольшие файлы.',
    summaryEn: 'A third-party network without port forwarding: you install Yggdrasil yourself. For contacts, text and small files only.',
    implementationNoteRu: 'Выключено по умолчанию: адрес сообщается контактам после кнопки «Использовать».',
    implementationNoteEn: 'Off by default: the address is told to contacts after you press “Use it”.',
  },
  {
    id: 'proxy_tunnel',
    icon: 'plug',
    nameRu: 'Прокси и обфускация (SOCKS5h / obfs4 / VLESS)',
    nameEn: 'Proxy & Pluggable Transports (SOCKS5h / obfs4)',
    layerRu: 'Уровень 5 · Обход DPI',
    layerEn: 'Layer 5 · DPI Circumvention',
    protocolDetail: 'socks5h:// + TLS-masked pluggable transport bridges',
    bandwidthLabel: '5–60 Мбит/с',
    latencyLabel: '60–160 мс',
    worksIn: ['normal', 'restricted'],
    suitableFor: ['text', 'photo', 'video', 'call'],
    summaryRu: 'Замысел: маскировка трафика под обычный HTTPS при фильтрации DPI. Сейчас не работает.',
    summaryEn: 'Planned: traffic obfuscation as regular HTTPS under DPI filtering. Not working yet.',
    implementationNoteRu: 'Подготовлено на будущее, пока не используется: адрес прокси в настройках сохраняется, но узел его не применяет.',
    implementationNoteEn: 'Prepared for the future and not used yet: the proxy address is saved in settings, but the node does not apply it.',
  },
  {
    id: 'tor_onion',
    icon: 'shield',
    nameRu: 'Tor Onion v3',
    nameEn: 'Tor Onion v3',
    layerRu: 'Уровень 6 · Резерв при блокировках',
    layerEn: 'Layer 6 · Reserve under blocking',
    protocolDetail: '.onion v3 Hidden Service · external Tor',
    bandwidthLabel: '0.5–4 Мбит/с',
    latencyLabel: '250–800 мс',
    worksIn: ['normal', 'restricted'],
    suitableFor: ['text', 'photo'],
    summaryRu: 'Сторонняя сеть: Tor ставит пользователь, анонимность не обещаем. Для контактов, до которых не достучаться напрямую: текст и файлы до 10 МБ.',
    summaryEn: 'A third-party network: you install Tor yourself, no anonymity is promised. For contacts that cannot be reached directly: text and files up to 10 MB.',
    implementationNoteRu: 'Выключено по умолчанию, только связь с контактами; мосты программа не содержит, их вписывают в torrc.',
    implementationNoteEn: 'Off by default, contacts only; the program ships no bridges, add them to torrc yourself.',
  },
  {
    id: 'local_mesh_ble',
    icon: 'bluetooth',
    nameRu: 'Ближний Mesh (Wi-Fi Direct / BLE / LoRa DTN)',
    nameEn: 'Near-Field Mesh (Wi-Fi Direct / BLE / LoRa DTN)',
    layerRu: 'Уровень 7 · Без роутера и сотовой связи',
    layerEn: 'Layer 7 · Zero-Infrastructure Off-Grid',
    protocolDetail: 'Wi-Fi Direct / Bluetooth LE Gossip / LoRa Delay-Tolerant',
    bandwidthLabel: '10 Кбит/с – 40 Мбит/с',
    latencyLabel: 'DTN store-and-forward',
    worksIn: ['normal', 'restricted', 'lan_only', 'offline'],
    suitableFor: ['text', 'photo'],
    summaryRu: 'Передача зашифрованных сообщений «от телефона к телефону» в походе, подвале или при полном отключении связи.',
    summaryEn: 'Store-and-forward encrypted message hopping device-to-device during outages or off-grid travel.',
    implementationNoteRu: 'Архитектурное расширение для мобильных узлов MultiStation поверх единого журнала событий.',
    implementationNoteEn: 'Planned mobile node extension built atop MultiStation’s append-only signed event log.',
  },
  {
    id: 'offline_bundle',
    icon: 'usb',
    nameRu: 'Офлайн-пакет (.dpp-bundle / USB / SD / QR)',
    nameEn: 'Offline Bundle (.dpp-bundle / USB / SD / QR)',
    layerRu: 'Уровень 8 · Гарантированный перенос без сети',
    layerEn: 'Layer 8 · Air-Gapped Sneakernet',
    protocolDetail: 'Signed Encrypted Archive + Delta Event Log + QR chunks',
    bandwidthLabel: 'Скорость USB (до 400 МБ/с)',
    latencyLabel: 'Физическая доставка',
    worksIn: ['normal', 'restricted', 'lan_only', 'offline'],
    suitableFor: ['text', 'photo', 'video'],
    summaryRu: 'Абсолютно автономный обмен: выгрузите подписанный пакет на флешку или карту памяти и передайте близким при встрече.',
    summaryEn: 'Completely air-gapped sync: export a signed encrypted bundle to USB/SD card and import on another node.',
    implementationNoteRu: 'Уже в ядре DPP: пакетный перенос (bundle) синхронизирует чаты, файлы и заметки без единого байта интернета.',
    implementationNoteEn: 'Already in DPP core: bundle export/import merges chats, files, and notes with zero network.',
  },
];

export interface PlannedRouteStep {
  rank: number;
  spec: TransportSpec;
  reasonRu: string;
  reasonEn: string;
}

/**
 * Mirrors and extends `src/transport.rs::plan(payload, available)`
 */
export function planTransportRoute(
  payload: PayloadType,
  condition: NetworkCondition
): PlannedRouteStep[] {
  const candidates = TRANSPORT_SPECS.filter(
    (t) => t.worksIn.includes(condition) && t.suitableFor.includes(payload)
  );

  // Order priorities dynamically based on condition & payload
  const priorityOrder: Record<NetworkCondition, TransportId[]> = {
    normal: [
      'lan_http',
      'webrtc_p2p',
      'https_direct',
      'yggdrasil',
      'proxy_tunnel',
      'tor_onion',
      'local_mesh_ble',
      'offline_bundle',
    ],
    restricted: [
      'lan_http',
      'yggdrasil',
      'proxy_tunnel',
      'tor_onion',
      'local_mesh_ble',
      'offline_bundle',
    ],
    lan_only: ['lan_http', 'webrtc_p2p', 'local_mesh_ble', 'offline_bundle'],
    offline: ['local_mesh_ble', 'offline_bundle'],
  };

  const order = priorityOrder[condition];
  const sorted = [...candidates].sort(
    (a, b) => order.indexOf(a.id) - order.indexOf(b.id)
  );

  return sorted.map((spec, idx) => {
    let reasonRu = spec.summaryRu;
    let reasonEn = spec.summaryEn;
    if (idx === 0) {
      reasonRu = `Основной выбор · ${spec.bandwidthLabel} (${spec.latencyLabel})`;
      reasonEn = `Primary choice · ${spec.bandwidthLabel} (${spec.latencyLabel})`;
    } else if (spec.id === 'offline_bundle') {
      reasonRu = 'Гарантированный резерв при полном отсутствии каналов связи';
      reasonEn = 'Guaranteed fallback when all live radio/IP channels fail';
    } else {
      reasonRu = `Резерв #${idx + 1} · Автоматическое переключение при обрыве`;
      reasonEn = `Fallback #${idx + 1} · Automatic failover on drop`;
    }
    return { rank: idx + 1, spec, reasonRu, reasonEn };
  });
}
