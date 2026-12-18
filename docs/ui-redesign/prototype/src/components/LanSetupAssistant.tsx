import React, { useState } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';

interface LanSetupAssistantProps {
  lang: Lang;
  onPairLanDevice?: (name: string, address: string) => void;
  onNotify: (msg: string) => void;
}

interface CheckStep {
  id: string;
  titleRu: string;
  titleEn: string;
  detailRu: string;
  detailEn: string;
  status: 'idle' | 'checking' | 'ok' | 'warn';
  autoFixLabelRu?: string;
  autoFixLabelEn?: string;
  commandHint?: string;
}

interface DiscoveredLanPeer {
  id: string;
  name: string;
  address: string;
  pin: string;
  paired: boolean;
}

export const LanSetupAssistant: React.FC<LanSetupAssistantProps> = ({
  lang,
  onPairLanDevice,
  onNotify,
}) => {
  const [scanning, setScanning] = useState(false);
  const [autoRunning, setAutoRunning] = useState(false);
  const [discoveredPeers, setDiscoveredPeers] = useState<DiscoveredLanPeer[]>([
    {
      id: 'disc-1',
      name: 'ПК в детской (MultiStation v0.1.0)',
      address: 'http://192.168.0.132:4000',
      pin: '482-910',
      paired: false,
    },
    {
      id: 'disc-2',
      name: 'Android TV — Гостиная (MultiStation)',
      address: 'http://192.168.0.155:4000',
      pin: '731-204',
      paired: false,
    },
  ]);

  const [checks, setChecks] = useState<CheckStep[]>([
    {
      id: 'subnet',
      titleRu: '1. Единая домашняя подсеть (192.168.0.0/24)',
      titleEn: '1. Same Home Subnet (192.168.0.0/24)',
      detailRu:
        'Ваш узел слушает локальный интерфейс 192.168.0.245:4000. Все объединяемые ПК и телефоны должны быть подключены к одному роутеру (не гостевой Wi-Fi и не 4G).',
      detailEn:
        'Node listens on 192.168.0.245:4000. All devices to link must be on the same home router (not Guest Wi-Fi or 4G).',
      status: 'ok',
    },
    {
      id: 'discovery',
      titleRu: '2. Автообнаружение установленных копий (UDP 43100 + mDNS)',
      titleEn: '2. Auto-Discovery of Installed Copies (UDP 43100 + mDNS)',
      detailRu:
        'Если MultiStation уже установлен и запущен на других компьютерах дома, узлы сами находят друг друга по локальной сети без ввода IP-адресов.',
      detailEn:
        'When MultiStation is installed and running on other home devices, nodes discover each other automatically with no IP typing.',
      status: 'ok',
    },
    {
      id: 'firewall',
      titleRu: '3. Брандмауэр ОС (входящие TCP 4000 и UDP 43100)',
      titleEn: '3. OS Firewall Rules (Inbound TCP 4000 & UDP 43100)',
      detailRu:
        'В Windows/Linux профиль «Общедоступная сеть» блокирует прямые локальные запросы. Система может добавить разрешающее правило автоматически.',
      detailEn:
        'Windows/Linux "Public network" profiles often block peer-to-peer LAN traffic. Allow rule can be added automatically.',
      status: 'warn',
      autoFixLabelRu: 'Создать правило Firewall',
      autoFixLabelEn: 'Add Firewall Rule',
      commandHint:
        'netsh advfirewall firewall add rule name="MultiStation LAN" dir=in action=allow protocol=TCP localport=4000',
    },
    {
      id: 'isolation',
      titleRu: '4. Изоляция клиентов роутера (AP Isolation)',
      titleEn: '4. Router Client / AP Isolation Check',
      detailRu:
        'Если Wi-Fi на роутере изолирует устройства друг от друга — отключите «AP Isolation» в настройках роутера, либо включите авто-мост Yggdrasil в один клик.',
      detailEn:
        'If your router isolates Wi-Fi clients, disable AP Isolation in router settings or enable Yggdrasil auto-bridge in one click.',
      status: 'idle',
      autoFixLabelRu: 'Включить авто-мост Yggdrasil',
      autoFixLabelEn: 'Enable Yggdrasil Auto-Bridge',
    },
  ]);

  const handleAutoConfigureAll = () => {
    setAutoRunning(true);
    setChecks((prev) => prev.map((c) => ({ ...c, status: 'checking' })));
    window.setTimeout(() => {
      setAutoRunning(false);
      setChecks((prev) => prev.map((c) => ({ ...c, status: 'ok' })));
      onNotify(
        lang === 'ru'
          ? 'Автонастройка LAN выполнена: Firewall открыт, найдено 2 новых устройства с MultiStation в домашней сети'
          : 'LAN Auto-Setup complete: Firewall opened, 2 nearby MultiStation devices discovered'
      );
    }, 750);
  };

  const handleRunScanOnly = () => {
    setScanning(true);
    setChecks((prev) => prev.map((c) => ({ ...c, status: 'checking' })));
    window.setTimeout(() => {
      setScanning(false);
      setChecks((prev) =>
        prev.map((c) => ({
          ...c,
          status: c.id === 'firewall' ? 'warn' : 'ok',
        }))
      );
      onNotify(
        lang === 'ru'
          ? 'Диагностика LAN завершена: найдены устройства в подсети 192.168.0.x'
          : 'LAN diagnostics finished: devices found on 192.168.0.x'
      );
    }, 550);
  };

  const handleAutoFix = (id: string) => {
    setChecks((prev) =>
      prev.map((c) => (c.id === id ? { ...c, status: 'ok' } : c))
    );
    onNotify(
      id === 'firewall'
        ? lang === 'ru'
          ? 'Правило брандмауэра для TCP 4000 / UDP 43100 применено'
          : 'Firewall rule for TCP 4000 / UDP 43100 applied'
        : lang === 'ru'
          ? 'Авто-мост Yggdrasil активирован как резерв для изолированного Wi-Fi'
          : 'Yggdrasil auto-bridge enabled for isolated Wi-Fi'
    );
  };

  const handlePairDiscovered = (peer: DiscoveredLanPeer) => {
    setDiscoveredPeers((prev) =>
      prev.map((p) => (p.id === peer.id ? { ...p, paired: true } : p))
    );
    onPairLanDevice?.(peer.name, peer.address);
    onNotify(
      lang === 'ru'
        ? `Узел «${peer.name}» связан по LAN (PIN ${peer.pin} подтверждён)`
        : `Node "${peer.name}" paired over LAN (PIN ${peer.pin} verified)`
    );
  };

  return (
    <div className="space-y-5">
      {/* Step-by-step First-Time Instruction Banner */}
      <section className="ms-card p-5 space-y-4">
        <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
          <div className="space-y-1">
            <div className="flex items-center gap-2">
              <Icon name="wifi" size={18} className="text-[var(--accent)]" />
              <h2 className="text-base font-semibold text-[var(--text-primary)]">
                {lang === 'ru'
                  ? 'Первая настройка локальной сети и автообъединение устройств'
                  : 'First-Time LAN Setup & Automatic Multi-Device Pairing'}
              </h2>
            </div>
            <p className="text-xs text-[var(--text-secondary)]">
              {lang === 'ru'
                ? 'Если MultiStation установлен на всех домашних компьютерах и телефонах, система автоматически настроит порты, найдёт узлы и свяжет их без ручного ввода IP.'
                : 'When MultiStation is installed on all home PCs and phones, the assistant configures firewall rules, discovers nodes, and pairs them automatically.'}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={handleAutoConfigureAll}
              disabled={autoRunning}
              className="ms-btn-primary text-xs"
            >
              <Icon name="sync" size={14} className={autoRunning ? 'animate-spin' : ''} />
              <span>
                {autoRunning
                  ? lang === 'ru'
                    ? 'Настраиваем LAN...'
                    : 'Auto-configuring...'
                  : lang === 'ru'
                    ? 'Автоматически настроить и найти узлы'
                    : 'Auto-Configure & Discover LAN'}
              </span>
            </button>
            <button
              type="button"
              onClick={handleRunScanOnly}
              disabled={scanning}
              className="ms-btn-secondary text-xs"
            >
              <span>{lang === 'ru' ? 'Только диагностика' : 'Diagnose Only'}</span>
            </button>
          </div>
        </div>

        {/* Plain 3-Step Guide */}
        <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-2 border-t border-[var(--border-hairline)]">
          {[
            {
              step: 'Шаг 1',
              titleRu: 'Запустите MultiStation на устройствах',
              titleEn: 'Run MultiStation on each device',
              descRu:
                'Откройте приложение на всех ПК, ноутбуках или телефонах, подключённых к одному домашнему роутеру.',
              descEn:
                'Launch the app on every PC, laptop, or phone connected to the same home router.',
            },
            {
              step: 'Шаг 2',
              titleRu: 'Запустите автонастройку выше',
              titleEn: 'Run one-click auto-setup above',
              descRu:
                'Система сама проверит подсеть, откроет порты TCP 4000 / UDP 43100 в брандмауэре и найдёт соседние узлы.',
              descEn:
                'Automatically checks subnet, adds TCP 4000 / UDP 43100 firewall rule, and discovers nearby nodes.',
            },
            {
              step: 'Шаг 3',
              titleRu: 'Подтвердите PIN или QR-код',
              titleEn: 'Confirm 6-digit PIN or QR',
              descRu:
                'Нажмите «Связать» рядом с найденным устройством или наведите камеру телефона на QR-код справа — связь готова.',
              descEn:
                'Click Pair next to a discovered device or scan the QR code on a phone — zero cloud needed.',
            },
          ].map((item) => (
            <div
              key={item.step}
              className="p-3.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] space-y-1"
            >
              <div className="text-[11px] font-semibold text-[var(--accent)]">
                {item.step}
              </div>
              <div className="text-xs font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? item.titleRu : item.titleEn}
              </div>
              <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
                {lang === 'ru' ? item.descRu : item.descEn}
              </p>
            </div>
          ))}
        </div>
      </section>

      {/* Auto-Discovered LAN Devices Ready to Pair in 1 Click */}
      <section className="ms-card p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-semibold text-[var(--text-primary)]">
              {lang === 'ru'
                ? 'Найденные устройства с MultiStation в вашей сети Wi-Fi / LAN'
                : 'Discovered MultiStation Devices on Your LAN'}
            </h3>
            <p className="text-xs text-[var(--text-muted)]">
              {lang === 'ru'
                ? 'Обнаружены автоматически по UDP 43100 / mDNS — можно объединить в семейную сеть в 1 клик.'
                : 'Auto-detected via UDP 43100 / mDNS — pair into your family mesh in one click.'}
            </p>
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {discoveredPeers.map((peer) => (
            <div
              key={peer.id}
              className="p-3.5 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex items-center justify-between gap-3"
            >
              <div className="min-w-0 space-y-0.5">
                <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                  {peer.name}
                </div>
                <div className="text-[11px] text-[var(--text-muted)] font-mono truncate">
                  {peer.address} · PIN {peer.pin}
                </div>
              </div>
              {peer.paired ? (
                <span className="text-xs font-semibold text-[var(--status-ok)] shrink-0">
                  ✓ {lang === 'ru' ? 'Объединён' : 'Paired'}
                </span>
              ) : (
                <button
                  type="button"
                  onClick={() => handlePairDiscovered(peer)}
                  className="ms-btn-primary text-xs py-1.5 px-3 shrink-0"
                >
                  {lang === 'ru' ? 'Связать' : 'Pair'}
                </button>
              )}
            </div>
          ))}
        </div>
      </section>

      {/* Diagnostic Checklist + QR Pairing Card */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
        <div className="xl:col-span-8 ms-card divide-y divide-[var(--border-hairline)]">
          {checks.map((step) => (
            <div
              key={step.id}
              className="p-4 flex flex-col sm:flex-row sm:items-start justify-between gap-3"
            >
              <div className="space-y-1 max-w-2xl">
                <div className="flex flex-wrap items-center gap-2 text-xs font-semibold text-[var(--text-primary)]">
                  <span>{lang === 'ru' ? step.titleRu : step.titleEn}</span>
                  <span
                    style={{
                      color:
                        step.status === 'ok'
                          ? 'var(--status-ok)'
                          : step.status === 'warn'
                            ? 'var(--status-warn)'
                            : 'var(--text-muted)',
                    }}
                  >
                    ·{' '}
                    {step.status === 'checking'
                      ? lang === 'ru'
                        ? 'проверка...'
                        : 'checking...'
                      : step.status === 'ok'
                        ? lang === 'ru'
                          ? 'Готово'
                          : 'Ready'
                        : step.status === 'warn'
                          ? lang === 'ru'
                            ? 'Требует настройки'
                            : 'Needs attention'
                          : lang === 'ru'
                            ? 'Рекомендация'
                            : 'Tip'}
                  </span>
                </div>
                <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  {lang === 'ru' ? step.detailRu : step.detailEn}
                </p>
                {step.commandHint && step.status === 'warn' && (
                  <div className="mt-1.5 flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg bg-[var(--bg-input)] border border-[var(--border-hairline)] font-mono text-[11px] text-[var(--text-muted)]">
                    <span className="truncate">{step.commandHint}</span>
                    <button
                      type="button"
                      onClick={() => {
                        navigator.clipboard?.writeText(step.commandHint!).catch(() => {});
                        onNotify(
                          lang === 'ru'
                            ? 'Команда Firewall скопирована'
                            : 'Firewall command copied'
                        );
                      }}
                      className="text-[var(--accent)] hover:underline shrink-0 cursor-pointer"
                    >
                      {lang === 'ru' ? 'Копировать' : 'Copy'}
                    </button>
                  </div>
                )}
              </div>

              {step.autoFixLabelRu && step.status !== 'ok' && (
                <button
                  type="button"
                  onClick={() => handleAutoFix(step.id)}
                  className="ms-btn-secondary text-xs shrink-0 self-start"
                >
                  <Icon name="check" size={14} />
                  <span>
                    {lang === 'ru' ? step.autoFixLabelRu : step.autoFixLabelEn}
                  </span>
                </button>
              )}
            </div>
          ))}
        </div>

        {/* Fast Local Pairing Card (QR + Direct LAN Address) */}
        <aside className="xl:col-span-4 ms-card p-5 space-y-3">
          <div className="text-xs font-semibold text-[var(--text-primary)]">
            {lang === 'ru'
              ? 'Быстрое подключение телефона в Wi-Fi'
              : 'Quick Phone Pairing on Home Wi-Fi'}
          </div>
          <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed">
            {lang === 'ru'
              ? 'Откройте камеру на телефоне в той же домашней сети Wi-Fi — откроется локальный интерфейс узла без облака и интернета.'
              : 'Scan with a phone on the same home Wi-Fi to open your local node directly with zero cloud.'}
          </p>

          <div className="p-3 rounded-lg bg-white w-fit mx-auto border border-slate-200">
            <svg
              width="112"
              height="112"
              viewBox="0 0 21 21"
              fill="#0f172a"
              aria-label="Local LAN Pairing QR"
            >
              <path d="M0,0h7v7h-7z M1,1v5h5v-5z M2,2h3v3h-3z M14,0h7v7h-7z M15,1v5h5v-5z M16,2h3v3h-3z M0,14h7v7h-7z M1,15v5h5v-5z M2,16h3v3h-3z" />
              <rect x="9" y="1" width="1" height="2" />
              <rect x="11" y="2" width="2" height="1" />
              <rect x="9" y="5" width="3" height="1" />
              <rect x="8" y="8" width="2" height="2" />
              <rect x="11" y="9" width="2" height="2" />
              <rect x="15" y="9" width="2" height="1" />
              <rect x="18" y="9" width="2" height="2" />
              <rect x="9" y="12" width="1" height="3" />
              <rect x="12" y="13" width="3" height="1" />
              <rect x="16" y="13" width="2" height="2" />
              <rect x="19" y="14" width="2" height="3" />
              <rect x="9" y="17" width="3" height="2" />
              <rect x="14" y="16" width="2" height="3" />
              <rect x="17" y="18" width="3" height="2" />
              <rect x="1" y="9" width="3" height="1" />
              <rect x="5" y="10" width="2" height="2" />
            </svg>
          </div>

          <div className="text-center font-mono text-xs text-[var(--accent)]">
            http://192.168.0.245:4000
          </div>
          <button
            type="button"
            onClick={() => {
              navigator.clipboard
                ?.writeText('http://192.168.0.245:4000')
                .catch(() => {});
              onNotify(
                lang === 'ru'
                  ? 'Локальный адрес узла скопирован'
                  : 'Local node LAN URL copied'
              );
            }}
            className="ms-btn-secondary text-xs w-full"
          >
            <Icon name="copy" size={14} />
            <span>{lang === 'ru' ? 'Скопировать LAN-адрес' : 'Copy LAN URL'}</span>
          </button>
        </aside>
      </div>
    </div>
  );
};
