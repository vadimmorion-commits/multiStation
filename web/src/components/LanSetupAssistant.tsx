import React, { useEffect, useState } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';
import { fetchLanInfo, LanInfo } from '../api';
import { copyText } from '../lib/clipboard';

interface LanSetupAssistantProps {
  lang: Lang;
  onNotify: (msg: string) => void;
  /** Переход на вкладку «Семья и устройства», где вводится код приглашения. */
  onOpenFamily?: () => void;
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
  paired: boolean;
}

function buildChecks(info: LanInfo, lang: Lang, scanning: boolean): CheckStep[] {
  const ip = info.lan_ip;
  const subnet = ip ? `${ip.split('.').slice(0, 3).join('.')}.0/24` : '—';
  const peers = info.peers || [];
  const check = (id: string, base: CheckStep): CheckStep =>
    scanning ? { ...base, id, status: 'checking' } : base;
  const result: CheckStep[] = [
    {
      id: 'subnet',
      titleRu: `1. Единая домашняя подсеть (${subnet})`,
      titleEn: `1. Same Home Subnet (${subnet})`,
      detailRu: info.advertised_on_lan
        ? `Ваш узел объявлен в локальной сети как ${info.advertise_url}. Все устройства должны быть подключены к одному роутеру (не гостевой Wi-Fi и не 4G).`
        : `Узел объявлен как ${info.advertise_url} — это не адрес локальной сети${ip ? ` (ваш LAN IP: ${ip})` : ''}. Другие устройства в сети не смогут к нему подключиться: запустите приложение с адресом http://${ip || '<LAN IP>'}:${info.peer_port} или без --advertise-url.`,
      detailEn: info.advertised_on_lan
        ? `Node is advertised on the LAN as ${info.advertise_url}. All devices must be on the same router (not Guest Wi-Fi or 4G).`
        : `Node is advertised as ${info.advertise_url}, which is not a LAN address${ip ? ` (your LAN IP: ${ip})` : ''}. Other devices cannot reach it: start with http://${ip || '<LAN IP>'}:${info.peer_port} or without --advertise-url.`,
      status: info.advertised_on_lan ? 'ok' : 'warn',
    },
    {
      id: 'discovery',
      titleRu: `2. Автообнаружение (UDP ${info.discovery_port})`,
      titleEn: `2. Auto-Discovery (UDP ${info.discovery_port})`,
      detailRu: peers.length
        ? `Найдено устройств: ${peers.length}. Узлы сами находят друг друга по локальной сети без ввода IP-адресов.`
        : 'Пока никто не отвечает. Запустите MultiStation на других устройствах той же сети — они появятся здесь автоматически.',
      detailEn: peers.length
        ? `Discovered devices: ${peers.length}. Nodes find each other on the LAN with no IP typing.`
        : 'No peers yet. Start MultiStation on other devices on the same network — they will appear here automatically.',
      status: 'ok',
    },
    {
      id: 'firewall',
      titleRu: `3. Брандмауэр ОС (входящие TCP ${info.peer_port} и UDP ${info.discovery_port})`,
      titleEn: `3. OS Firewall Rules (Inbound TCP ${info.peer_port} & UDP ${info.discovery_port})`,
      detailRu:
        'В Windows профиль «Общедоступная сеть» блокирует входящие подключения. Скопируйте команду и выполните её в PowerShell от имени администратора.',
      detailEn:
        'On Windows the Public network profile blocks inbound connections. Copy the command and run it in an elevated PowerShell.',
      status: 'warn',
      autoFixLabelRu: 'Скопировать команду Firewall',
      autoFixLabelEn: 'Copy Firewall Command',
      commandHint: info.firewall_command,
    },
    {
      id: 'isolation',
      titleRu: '4. Изоляция клиентов роутера (AP Isolation)',
      titleEn: '4. Router Client / AP Isolation Check',
      detailRu: peers.length
        ? 'Устройства в сети видят друг друга — изоляции клиентов нет.'
        : 'Если устройства не видны друг другу даже в одной Wi-Fi сети — отключите «AP Isolation» в настройках роутера.',
      detailEn: peers.length
        ? 'Devices on the network see each other — no client isolation.'
        : 'If devices cannot see each other even on the same Wi-Fi — disable "AP Isolation" in the router settings.',
      status: peers.length ? 'ok' : 'idle',
    },
  ];
  return scanning ? result.map((c) => (c.id === 'firewall' ? { ...c, status: 'checking' } : c)) : result;
}

export const LanSetupAssistant: React.FC<LanSetupAssistantProps> = ({
  lang,
  onNotify,
  onOpenFamily,
}) => {
  const [scanning, setScanning] = useState(false);
  const [autoRunning, setAutoRunning] = useState(false);
  const [info, setInfo] = useState<LanInfo | null>(null);

  const load = async () => {
    try {
      setInfo(await fetchLanInfo());
    } catch {
      setInfo(null);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const discoveredPeers: DiscoveredLanPeer[] = (info?.peers || []).map((p) => ({
    id: p.device_id,
    name: p.name,
    address: p.peer_url,
    paired: p.same_network,
  }));

  const checks: CheckStep[] = info ? buildChecks(info, lang, scanning) : [];

  const reload = async (label: 'auto' | 'scan') => {
    setScanning(true);
    await load();
    await new Promise((r) => window.setTimeout(r, 400));
    setScanning(false);
    const fresh = await fetchLanInfo().catch(() => info);
    const count = fresh?.peers?.length || 0;
    onNotify(
      label === 'auto'
        ? lang === 'ru'
          ? `Диагностика LAN выполнена. Найдено устройств в сети: ${count}`
          : `LAN diagnostics complete. Devices found on the network: ${count}`
        : lang === 'ru'
          ? `Диагностика LAN завершена: найдено устройств: ${count}`
          : `LAN diagnostics finished: devices found: ${count}`
    );
  };

  const handleAutoConfigureAll = async () => {
    setAutoRunning(true);
    try {
      await reload('auto');
    } finally {
      setAutoRunning(false);
    }
  };

  const handleRunScanOnly = async () => {
    try {
      await reload('scan');
    } finally {
      setScanning(false);
    }
  };

  const copyWithNotice = async (text: string, okRu: string, okEn: string) => {
    const ok = await copyText(text);
    onNotify(
      ok
        ? lang === 'ru' ? okRu : okEn
        : lang === 'ru'
          ? 'Не получилось скопировать, выделите текст вручную'
          : 'Could not copy, please select the text and copy it manually'
    );
  };

  const handleAutoFix = (id: string) => {
    if (id !== 'firewall' || !info) return;
    void copyWithNotice(
      info.firewall_command,
      'Команда Firewall скопирована — выполните её в PowerShell от имени администратора',
      'Firewall command copied — run it in an elevated PowerShell'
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
                  ? 'Первая настройка локальной сети и поиск устройств'
                  : 'First-Time LAN Setup & Device Discovery'}
              </h2>
            </div>
            <p className="text-xs text-[var(--text-secondary)]">
              {lang === 'ru'
                ? 'Если MultiStation установлен на всех домашних компьютерах и телефонах, система проверит сеть, подскажет настройку брандмауэра и найдёт узлы без ручного ввода IP. Добавить устройство в семью можно кодом приглашения.'
                : 'When MultiStation is installed on all home PCs and phones, the assistant checks the network, shows the firewall setup and discovers nodes with no IP typing. Add a device to your family with an invite code.'}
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
                    ? 'Проверить сеть и найти узлы'
                    : 'Check network & find nodes'}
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
                'Система проверит подсеть, подготовит команду для брандмауэра (порты TCP 4000 / UDP 43100) и найдёт соседние узлы.',
              descEn:
                'Checks the subnet, prepares the firewall command (TCP 4000 / UDP 43100) and discovers nearby nodes.',
            },
            {
              step: 'Шаг 3',
              titleRu: 'Введите код приглашения',
              titleEn: 'Enter the invite code',
              descRu:
                'На вкладке «Семья и устройства» создайте код приглашения и введите его на новом устройстве. Либо откройте LAN-адрес справа в браузере телефона в той же Wi-Fi сети.',
              descEn:
                'On the "Family & devices" tab create an invite code and enter it on the new device. Or open the LAN URL on the right in a phone browser on the same Wi-Fi.',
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
                ? 'Найдены автоматически по локальной сети. Чтобы добавить устройство в семью, введите на нём код приглашения.'
                : 'Found automatically on the local network. To add a device to your family, enter an invite code on it.'}
            </p>
          </div>
        </div>

        {discoveredPeers.some((p) => !p.paired) && (
          <p className="text-xs text-[var(--text-secondary)] flex flex-wrap items-center gap-x-1.5">
            <span>
              {lang === 'ru'
                ? 'Введите код приглашения на вкладке «Семья и устройства».'
                : 'Enter the invite code on the "Family & devices" tab.'}
            </span>
            {onOpenFamily && (
              <button
                type="button"
                data-testid="lan-open-family"
                onClick={onOpenFamily}
                className="text-[var(--accent)] hover:underline cursor-pointer font-medium"
              >
                {lang === 'ru' ? 'Открыть вкладку' : 'Open the tab'}
              </button>
            )}
          </p>
        )}

        {discoveredPeers.length === 0 ? (
          <p className="text-xs text-[var(--text-muted)]">
            {info
              ? lang === 'ru'
                ? 'В локальной сети пока не найдено других запущенных копий MultiStation.'
                : 'No other running MultiStation copies were found on the LAN yet.'
              : lang === 'ru'
                ? 'Проверка сети...'
                : 'Checking the network...'}
          </p>
        ) : (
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
                    {peer.address}
                  </div>
                </div>
                {peer.paired ? (
                  <span className="text-xs font-semibold text-[var(--status-ok)] shrink-0">
                    ✓ {lang === 'ru' ? 'Объединён' : 'Paired'}
                  </span>
                ) : (
                  <span className="text-[11px] text-[var(--text-muted)] shrink-0 max-w-[9rem] text-right leading-snug">
                    {lang === 'ru' ? 'Ещё не в семье' : 'Not in your family yet'}
                  </span>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Diagnostic Checklist + QR Pairing Card */}
      <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
        <div className="xl:col-span-8 min-w-0 ms-card divide-y divide-[var(--border-hairline)]">
          {checks.map((step) => (
            <div
              key={step.id}
              className="p-4 flex flex-col sm:flex-row sm:flex-wrap sm:items-start justify-between gap-3"
            >
              <div className="space-y-1 max-w-2xl min-w-0 flex-1">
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
                      onClick={() => void copyWithNotice(step.commandHint!, 'Команда Firewall скопирована', 'Firewall command copied')}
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
                  className="ms-btn-secondary text-xs self-start max-w-full whitespace-normal text-left"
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
              ? 'Откройте этот адрес в браузере телефона, подключённого к той же домашней сети Wi-Fi: откроется локальный интерфейс узла без облака и интернета.'
              : 'Open this address in the browser of a phone on the same home Wi-Fi: it opens your local node directly with zero cloud.'}
          </p>

          <div className="p-3 rounded-lg bg-[var(--bg-input)] border border-[var(--border-hairline)] text-center font-mono text-xs text-[var(--accent)] break-all">
            {info ? info.advertise_url : '…'}
          </div>
          {info?.lan_ip && (
            <div className="text-center text-[11px] text-[var(--text-muted)] font-mono">
              {lang === 'ru' ? 'IP этого устройства в сети' : 'This device LAN IP'}: {info.lan_ip}:{info.peer_port}
            </div>
          )}
          <button
            type="button"
            disabled={!info}
            onClick={() => {
              if (!info) return;
              void copyWithNotice(info.advertise_url, 'Локальный адрес узла скопирован', 'Local node LAN URL copied');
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
