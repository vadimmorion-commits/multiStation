import React, { useEffect, useRef, useState } from 'react';
import { Lang } from '../types';
import { Icon } from './Icons';
import {
  applyFirewallRuleElevated,
  applyFirewallRuleViaHelper,
  fetchFirewallElevatedInfo,
  fetchLanInfo,
  FirewallElevatedInfo,
  LanInfo,
  nodeApi,
} from '../api';
import { copyText } from '../lib/clipboard';
import { NetworkCheckPanel } from './NetworkCheckPanel';
import { useDeviceRole } from '../lib/deviceRole';
import { safeServerHint } from '../lib/humanError';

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
  status: 'idle' | 'checking' | 'ok' | 'warn' | 'unknown';
  /** Своя подпись статуса вместо стандартной (например, «Пока никого не нашли»). */
  statusLabelRu?: string;
  statusLabelEn?: string;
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

function buildChecks(info: LanInfo, scanning: boolean, showCommand: boolean): CheckStep[] {
  const ip = info.lan_ip;
  const subnet = ip ? `${ip.split('.').slice(0, 3).join('.')}.0/24` : '—';
  const peers = info.peers || [];
  const thirdParty = info.third_party_firewall || [];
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
      status: peers.length ? 'ok' : 'idle',
      statusLabelRu: peers.length ? undefined : 'Пока никого не нашли',
      statusLabelEn: peers.length ? undefined : 'Nobody found yet',
    },
    {
      id: 'firewall',
      titleRu: `3. Брандмауэр ОС (входящие TCP ${info.peer_port} и UDP ${info.discovery_port})`,
      titleEn: `3. OS Firewall Rules (Inbound TCP ${info.peer_port} & UDP ${info.discovery_port})`,
      // Сторонний брандмауэр (ESET и подобные): правила Windows на него не действуют, и проверить его мы не можем.
      detailRu: thirdParty.length
        ? `На компьютере есть сторонний брандмауэр: ${thirdParty.join(', ')}. Правила брандмауэра Windows на него не действуют: разрешите MultiStation (и входящие порты TCP ${info.peer_port} и UDP ${info.discovery_port}) в самом этом брандмауэре. Мы его только видим и ничего в нём не меняем.`
        : showCommand
          ? 'Если соседние устройства не видят этот ПК, выполните команду ниже. Правило действует только для сетей с профилем «Частная» и «Домен». Если Windows считает вашу сеть «Общедоступной», сначала переключите её на «Частная» (Параметры Windows → Сеть и Интернет → свойства подключения), затем запустите команду в PowerShell от имени администратора. Если раньше вы закрыли окно запроса брандмауэра Windows, система могла создать блокирующее правило, а запрет сильнее разрешения: удалите его в «Брандмауэр Защитника Windows → Правила для входящих подключений».'
          : 'На этом устройстве команда для брандмауэра Windows не нужна. Если соседние устройства не видят этот узел, проверьте в настройках брандмауэра вашей системы, что входящие подключения на эти порты разрешены.',
      detailEn: thirdParty.length
        ? `A third-party firewall is installed: ${thirdParty.join(', ')}. Windows Firewall rules do not apply to it: allow MultiStation (and inbound TCP ${info.peer_port} and UDP ${info.discovery_port}) in that firewall itself. We only see it and change nothing in it.`
        : showCommand
          ? 'If nearby devices cannot see this PC, run the command below. The rule only applies to the Private and Domain network profiles. If Windows treats your network as Public, first switch it to Private (Windows Settings → Network & Internet → connection properties), then run the command in an elevated PowerShell. If you closed the Windows Firewall prompt earlier, Windows may have created a blocking rule, and a block beats an allow: remove it in Windows Defender Firewall → Inbound Rules.'
          : 'This device does not need the Windows firewall command. If nearby devices cannot see this node, check that your system firewall allows inbound connections on these ports.',
      status: thirdParty.length ? 'warn' : showCommand ? 'unknown' : 'idle',
      autoFixLabelRu: showCommand ? 'Скопировать команду брандмауэра' : undefined,
      autoFixLabelEn: showCommand ? 'Copy Firewall Command' : undefined,
      commandHint: showCommand ? info.firewall_command || undefined : undefined,
    },
    {
      id: 'isolation',
      titleRu: '4. Изоляция клиентов роутера (AP Isolation)',
      titleEn: '4. Router Client / AP Isolation Check',
      detailRu: peers.length
        ? 'Устройства в сети видят друг друга — изоляции клиентов нет.'
        : 'Проверить нельзя: в сети пока никто не отвечает. Если устройства не видны друг другу даже в одной Wi-Fi сети — отключите «AP Isolation» в настройках роутера.',
      detailEn: peers.length
        ? 'Devices on the network see each other — no client isolation.'
        : 'Cannot check yet: nobody answers on the network. If devices cannot see each other even on the same Wi-Fi — disable "AP Isolation" in the router settings.',
      status: peers.length ? 'ok' : 'idle',
    },
  ];
  // «Проверяются» только шаги, которые реально зависят от свежего списка найденных узлов.
  return scanning
    ? result.map((c) => (c.id === 'discovery' || c.id === 'isolation' ? { ...c, status: 'checking' } : c))
    : result;
}

export const LanSetupAssistant: React.FC<LanSetupAssistantProps> = ({
  lang,
  onNotify,
  onOpenFamily,
}) => {
  const [scanning, setScanning] = useState(false);
  const [autoRunning, setAutoRunning] = useState(false);
  const [helperBusy, setHelperBusy] = useState(false);
  /** Правило через помощника узел разрешает только взрослому. */
  const childProfile = useDeviceRole().child;
  const [info, setInfo] = useState<LanInfo | null>(null);
  const [elevation, setElevation] = useState<FirewallElevatedInfo | null>(null);
  /** Помощник отказал: предлагаем запуск напрямую, даже если он числился доступным. */
  const [helperFailed, setHelperFailed] = useState(false);
  /** Почему прямой запуск не удался (или успех): остаётся на экране, пока не нажмут снова. */
  const [elevatedResult, setElevatedResult] = useState<{ ok: boolean; text: string } | null>(null);
  // Запасной источник признака Windows, если узел не прислал is_windows в /api/network/lan-info.
  const [sysWindows, setSysWindows] = useState<boolean | null>(null);
  const sysAsked = useRef(false);

  const load = async () => {
    try {
      const next = await fetchLanInfo();
      setInfo(next);
      if (typeof next.is_windows !== 'boolean' && !sysAsked.current) {
        sysAsked.current = true;
        nodeApi('/api/syshelp/status')
          .then((s) => {
            if (typeof s?.is_windows === 'boolean') setSysWindows(s.is_windows);
          })
          .catch(() => {});
      }
    } catch {
      setInfo(null);
    }
  };

  useEffect(() => {
    void load();
    // Старый узел этого маршрута не знает: остаются кнопки помощника.
    fetchFirewallElevatedInfo()
      .then(setElevation)
      .catch(() => {});
  }, []);

  const discoveredPeers: DiscoveredLanPeer[] = (info?.peers || []).map((p) => ({
    id: p.device_id,
    name: p.name,
    address: p.peer_url,
    paired: p.same_network,
  }));

  // Команда нужна только на Windows. Пока признак неизвестен, команду показываем, скрываем только при явном «нет».
  const isWindows = info ? (typeof info.is_windows === 'boolean' ? info.is_windows : sysWindows) : null;
  const showCommand = !!info?.firewall_command && isWindows !== false;
  const checks: CheckStep[] = info ? buildChecks(info, scanning, showCommand) : [];
  /** Сторонние брандмауэры (ESET и подобные): нужны в проверке и отдельным предупреждением. */
  const thirdPartyFw: string[] = info?.third_party_firewall || [];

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

  // Правило брандмауэра руками помощника администратора: явное нажатие → одно окно UAC, если он ещё не запущен.
  const handleFirewallHelper = async (rule: 'lan' | 'external', enabled = true) => {
    setHelperBusy(true);
    try {
      const res = await applyFirewallRuleViaHelper(rule, enabled);
      // Помощник не запустился (например, программа лежит в папке, куда можно писать без прав администратора):
      // окна UAC не было — говорим настоящую причину и оставляем ручной путь (команда / запуск от администратора).
      if (res && res.ok === false) {
        const reason =
          (lang === 'ru' ? res.message : res.message_en) ||
          res.message ||
          (lang === 'ru'
            ? 'Помощник администратора не запустился.'
            : 'The administrator helper did not start.');
        setHelperFailed(true);
        setElevatedResult({ ok: false, text: reason });
        onNotify(reason);
        return;
      }
      onNotify(
        rule === 'lan'
          ? lang === 'ru'
            ? 'Правило брандмауэра создано через помощника администратора'
            : 'Firewall rule created via the administrator helper'
          : enabled
            ? lang === 'ru'
              ? 'Доступ снаружи открыт через помощника администратора'
              : 'Outside access opened via the administrator helper'
            : lang === 'ru'
              ? 'Правило доступа снаружи убрано через помощника администратора'
              : 'Outside access rule removed via the administrator helper'
      );
      await load();
    } catch (e: any) {
      // Отмена окна UAC и отказ помощника приходят как 400: общая фраза «проверьте введённые данные» тут неверна.
      const reason = safeServerHint(e?.serverText, lang);
      setHelperFailed(true);
      onNotify(
        lang === 'ru'
          ? `Правило брандмауэра не изменено. ${reason || 'Помощник не выполнил действие: выполните от имени администратора.'}`
          : 'The firewall rule was not changed. The helper did not do it: run it as administrator instead.'
      );
    } finally {
      setHelperBusy(false);
    }
  };

  // Без помощника: узел сам показывает запрос Windows. Успех — только если узел его подтвердил.
  const handleFirewallElevated = async (rule: 'lan' | 'external', enabled = true) => {
    setHelperBusy(true);
    setElevatedResult(null);
    try {
      const r = await applyFirewallRuleElevated(rule, enabled);
      const ok = r.ok === true && r.status === 'done';
      const text = (lang === 'ru' ? r.message : r.message_en) || (lang === 'ru' ? 'Узел не подтвердил изменение.' : 'The node did not confirm the change.');
      setElevatedResult({ ok, text });
      onNotify(text);
      if (ok) await load();
    } catch (e: any) {
      const text =
        e?.status === 409
          ? lang === 'ru' ? 'Запрос Windows уже открыт: ответьте на него.' : 'A Windows prompt is already open: answer it first.'
          : e?.status === 403
            ? lang === 'ru' ? 'Это может сделать только взрослый.' : 'Only an adult can do this.'
            : lang === 'ru'
              ? 'Ответ от узла не получен, поэтому неизвестно, изменено ли правило. Проверьте сеть ещё раз.'
              : 'No answer from the node, so it is unknown whether the rule changed. Check the network again.';
      setElevatedResult({ ok: false, text });
      onNotify(text);
    } finally {
      setHelperBusy(false);
    }
  };

  const handleAutoFix = (id: string) => {
    if (id !== 'firewall' || !info?.firewall_command) return;
    void copyWithNotice(
      info.firewall_command,
      'Команда Firewall скопирована — выполните её в PowerShell от имени администратора',
      'Firewall command copied — run it in an elevated PowerShell'
    );
  };

  // «Доступ из интернета»: блок только для Windows и только если узел прислал поле (старый узел поля не шлёт).
  const externalCmd = info?.firewall_command_external || null;
  const removeExternalCmd = info?.firewall_command_remove_external || null;
  const externalKnown = !!info && info.firewall_command_external !== undefined;
  /** Помощника нет (или он отказал): вместо него — запуск от имени администратора. */
  const direct = isWindows !== false && (elevation?.helper_available === false || helperFailed);
  const uacNote = (
    <p className="text-[11px] text-[var(--text-muted)] leading-relaxed w-full">
      {lang === 'ru'
        ? 'Появится запрос Windows «Разрешить изменения?» — нажмите «Да».'
        : 'Windows will ask to allow changes — choose "Yes".'}
    </p>
  );
  const elevatedButton = (testId: string, rule: 'lan' | 'external', enabled: boolean, ru: string, en: string) => (
    <button
      type="button"
      data-testid={testId}
      disabled={helperBusy}
      onClick={() => void handleFirewallElevated(rule, enabled)}
      className="ms-btn-primary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
    >
      <Icon name="shield" size={14} />
      <span>
        {helperBusy ? (lang === 'ru' ? 'Ждём ответа Windows...' : 'Waiting for Windows...') : lang === 'ru' ? ru : en}
      </span>
    </button>
  );
  const showExternalBlock = isWindows !== false && !!info && (!!externalCmd || (externalKnown && showCommand));

  const renderExternalAccess = () => (
    <div className="p-4 space-y-2" data-testid="lan-external-access">
      <div className="flex flex-wrap items-center gap-2 text-xs font-semibold text-[var(--text-primary)]">
        <span>{lang === 'ru' ? 'Доступ из интернета (отдельная команда)' : 'Access from the internet (separate command)'}</span>
        <span style={{ color: 'var(--text-muted)' }}>
          · {lang === 'ru' ? 'Необязательно' : 'Optional'}
        </span>
      </div>
      <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
        {lang === 'ru'
          ? 'Команда выше открывает порт только для устройств в вашей сети. Чтобы родственники подключались из интернета, нужна отдельная команда (открывает порт для всех адресов; включайте, только если вы включили «Доступ снаружи»).'
          : 'The command above opens the port only for devices in your network. For relatives to connect from the internet you need a separate command (it opens the port for all addresses; use it only if you turned on "Outside access").'}
      </p>
      {externalCmd ? (
        <>
          <div
            data-testid="lan-external-command"
            className="px-2.5 py-1.5 rounded-lg bg-[var(--bg-input)] border border-[var(--border-hairline)] font-mono text-[11px] text-[var(--text-muted)] break-all max-h-28 overflow-y-auto"
          >
            {externalCmd}
          </div>
          <p className="text-[11px] text-[var(--text-muted)] leading-relaxed">
            {lang === 'ru'
              ? 'Запускайте в PowerShell от имени администратора. Если «Доступ снаружи» выключить, правило лучше убрать командой отмены.'
              : 'Run it in an elevated PowerShell. If you turn "Outside access" off, remove the rule with the cancel command.'}
          </p>
          <div className="flex flex-col sm:flex-row flex-wrap gap-2">
            <button
              type="button"
              data-testid="lan-external-copy"
              onClick={() =>
                void copyWithNotice(
                  externalCmd,
                  'Команда для доступа из интернета скопирована — выполните её в PowerShell от имени администратора',
                  'Internet access command copied — run it in an elevated PowerShell'
                )
              }
              className="ms-btn-secondary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
            >
              <Icon name="copy" size={14} />
              <span>{lang === 'ru' ? 'Скопировать команду' : 'Copy command'}</span>
            </button>
            {removeExternalCmd && (
              <button
                type="button"
                data-testid="lan-external-remove-copy"
                onClick={() =>
                  void copyWithNotice(
                    removeExternalCmd,
                    'Команда отмены скопирована — выполните её в PowerShell от имени администратора',
                    'Cancel command copied — run it in an elevated PowerShell'
                  )
                }
                className="ms-btn-secondary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
              >
                <Icon name="copy" size={14} />
                <span>{lang === 'ru' ? 'Скопировать команду для отмены' : 'Copy cancel command'}</span>
              </button>
            )}
            {!childProfile && direct && elevatedButton('lan-external-elevated-open', 'external', true, 'Выполнить от имени администратора', 'Run as administrator')}
            {!childProfile && !direct && <button
              type="button"
              data-testid="lan-external-helper-open"
              disabled={helperBusy}
              onClick={() => void handleFirewallHelper('external', true)}
              className="ms-btn-primary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
            >
              <Icon name="check" size={14} />
              <span>
                {lang === 'ru' ? 'Открыть через помощника (UAC)' : 'Open via helper (UAC)'}
              </span>
            </button>}
            {!childProfile && direct && uacNote}
          </div>
        </>
      ) : (
        <>
          <p data-testid="lan-external-off" className="text-xs text-[var(--text-secondary)] leading-relaxed px-3 py-2 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)]">
            {lang === 'ru'
              ? 'Сейчас «Доступ снаружи» выключен, поэтому эта команда не нужна. Чтобы подключать родственников из интернета, включите его: Настройки → Безопасность → «Сеть и безопасность» → «Доступ снаружи без посредников». После включения здесь появится команда.'
              : 'Outside access is off now, so this command is not needed. To let relatives connect from the internet, turn it on: Settings → Security → "Network & security" → "Reachable from outside without intermediaries". The command will appear here afterwards.'}
          </p>
          {removeExternalCmd && (
            <div className="flex flex-col sm:flex-row flex-wrap gap-2">
              <button
                type="button"
                data-testid="lan-external-remove-copy"
                onClick={() =>
                  void copyWithNotice(
                    removeExternalCmd,
                    'Команда отмены скопирована — выполните её в PowerShell от имени администратора',
                    'Cancel command copied — run it in an elevated PowerShell'
                  )
                }
                className="ms-btn-secondary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
              >
                <Icon name="copy" size={14} />
                <span>{lang === 'ru' ? 'Скопировать команду для отмены' : 'Copy cancel command'}</span>
              </button>
              {!childProfile && direct && elevatedButton('lan-external-elevated-close', 'external', false, 'Убрать правило от имени администратора', 'Remove the rule as administrator')}
              {!childProfile && direct && uacNote}
              {!childProfile && !direct && <button
                type="button"
                data-testid="lan-external-helper-close"
                disabled={helperBusy}
                onClick={() => void handleFirewallHelper('external', false)}
                className="ms-btn-primary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left"
              >
                <Icon name="check" size={14} />
                <span>
                  {lang === 'ru' ? 'Убрать правило через помощника (UAC)' : 'Remove via helper (UAC)'}
                </span>
              </button>}
            </div>
          )}
        </>
      )}
    </div>
  );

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
                    ? 'Проверяем сеть...'
                    : 'Checking the network...'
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
              titleRu: 'Запустите проверку выше',
              titleEn: 'Run the check above',
              descRu:
                `Система проверит подсеть${showCommand ? ', подготовит команду для брандмауэра' : ''}${info ? ` (порты узла: TCP ${info.peer_port} / UDP ${info.discovery_port})` : ''} и найдёт соседние узлы.`,
              descEn:
                `Checks the subnet${showCommand ? ', prepares the firewall command' : ''}${info ? ` (node ports: TCP ${info.peer_port} / UDP ${info.discovery_port})` : ''} and discovers nearby nodes.`,
            },
            {
              step: 'Шаг 3',
              titleRu: 'Введите код приглашения',
              titleEn: 'Enter the invite code',
              descRu:
                'На вкладке «Семья и устройства» создайте код приглашения и введите его на новом устройстве в приложении MultiStation.',
              descEn:
                'On the "Family & devices" tab create an invite code and enter it on the new device in the MultiStation app.',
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

      {/* Проверка сети на узле: подключение, брандмауэр, доступ снаружи */}
      <NetworkCheckPanel lang={lang} />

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
            <React.Fragment key={step.id}>
            <div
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
                    {step.statusLabelRu
                      ? lang === 'ru'
                        ? step.statusLabelRu
                        : step.statusLabelEn
                      : step.status === 'checking'
                      ? lang === 'ru'
                        ? 'проверка...'
                        : 'checking...'
                      : step.status === 'unknown'
                      ? lang === 'ru'
                        ? 'Не проверено'
                        : 'Not checked'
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
                {step.commandHint && (
                  <div data-testid="lan-firewall-command" className="mt-1.5 flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg bg-[var(--bg-input)] border border-[var(--border-hairline)] font-mono text-[11px] text-[var(--text-muted)]">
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
                {step.id === 'firewall' && thirdPartyFw.length > 0 && (
                  <p data-testid="lan-third-party-firewall" className="text-xs leading-relaxed" style={{ color: 'var(--status-warn)' }}>
                    {lang === 'ru'
                      ? `На компьютере установлен сторонний брандмауэр: ${thirdPartyFw.join(', ')}. Проверить его правила программа не может и ничего в нём не меняет: если другие устройства не подключаются, разрешите MultiStation в этом брандмауэре.`
                      : `A third-party firewall is installed: ${thirdPartyFw.join(', ')}. The app cannot check its rules and changes nothing there: if other devices cannot connect, allow MultiStation in that firewall.`}
                  </p>
                )}
                {step.id === 'firewall' && showCommand && elevation?.network_public === true && (
                  <p data-testid="lan-network-public" className="text-xs text-[var(--status-warn)] leading-relaxed">
                    {lang === 'ru'
                      ? 'Windows считает эту сеть общедоступной: правило своей сети не подействует, пока сеть не станет частной (Параметры → Сеть и Интернет → свойства подключения → «Частная»). Программа тип сети не меняет.'
                      : 'Windows treats this network as Public: the home-network rule will not apply until the network is Private (Settings → Network & Internet → connection properties → Private). The app does not change it.'}
                  </p>
                )}
                {step.id === 'firewall' && showCommand && !childProfile && direct && (
                  <div className="flex flex-col sm:flex-row flex-wrap gap-2 mt-1.5">
                    {elevatedButton('lan-firewall-elevated', 'lan', true, 'Выполнить от имени администратора', 'Run as administrator')}
                    {uacNote}
                  </div>
                )}
                {step.id === 'firewall' && elevatedResult && (
                  <p
                    role="status"
                    data-testid="lan-elevated-result"
                    className="text-xs leading-relaxed"
                    style={{ color: elevatedResult.ok ? 'var(--status-ok)' : 'var(--status-warn)' }}
                  >
                    {elevatedResult.text}
                  </p>
                )}
                {step.id === 'firewall' && elevatedResult?.ok && (
                  <p data-testid="lan-other-firewall" className="text-[11px] text-[var(--text-muted)] leading-relaxed">
                    {lang === 'ru'
                      ? 'Изменён только брандмауэр Windows. Если стоит сторонний (например, ESET), разрешите программу и в нём.'
                      : 'Only Windows Firewall was changed. With a third-party firewall (for example ESET), allow the app there too.'}
                  </p>
                )}
                {step.id === 'firewall' && showCommand && !childProfile && !direct && (
                  <button
                    type="button"
                    data-testid="lan-firewall-helper"
                    disabled={helperBusy}
                    onClick={() => void handleFirewallHelper('lan')}
                    className="ms-btn-primary text-xs min-h-[44px] w-full sm:w-auto whitespace-normal text-left mt-1.5"
                  >
                    <Icon name="check" size={14} />
                    <span>
                      {helperBusy
                        ? lang === 'ru'
                          ? 'Ждём помощника...'
                          : 'Waiting for the helper...'
                        : lang === 'ru'
                          ? 'Применить через помощника (UAC)'
                          : 'Apply via helper (UAC)'}
                    </span>
                  </button>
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
            {step.id === 'firewall' && showExternalBlock && renderExternalAccess()}
            </React.Fragment>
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
              ? 'Этот адрес нужен, чтобы ввести его в приложении MultiStation или в приглашении на другом устройстве в той же сети Wi-Fi. В браузере он не открывается: этим портом пользуются только другие копии MultiStation.'
              : 'This address is for entering into the MultiStation app or an invite on another device on the same Wi-Fi. It does not open in a browser: this port is used only by other MultiStation copies.'}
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
