import React, { useCallback, useEffect, useRef, useState } from 'react';
import { askProof } from './ProofDialog';
import { MainDevice } from './MainDevice';
import { FamilyPassportCard } from './FamilyPassportCard';
import { nodeApi, Lang } from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { errorText } from '../lib/humanError';
import { notifyError } from '../lib/notify';
import { copyText } from '../lib/clipboard';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';
import { RemoteControlButton } from './RemoteControl';
import { ScreenShareButton } from './ScreenShare';
import { fetchRemoteStatus } from '../lib/remote';
import { QrCode } from './QrCode';
import { fitsInQr, qrByteCapacity, QR_MAX_VERSION } from '../lib/qr';
import { ago, displayName, FamilyDevice, FamilyState, inviteAddress, isLoopbackAddress, isPrivateAddress, joinedDate, replacedBy } from '../lib/family';
import { SHOW_CALLS } from '../lib/hiddenFeatures';

type AndroidScan = { kind?: string; code?: string };
let consumedScan = '';

declare global {
  interface Window {
    __dppScanner?: { scan?: () => void; scanInvite?: () => void; openSettings?: () => void };
    __dppLastScan?: AndroidScan;
    __dppOnScan?: ((d: AndroidScan) => void) | null;
  }
}

interface FamilyPanelProps {
  lang: Lang;
  family: FamilyState;
  reload: () => Promise<void>;
  showTechDetails: boolean;
  onNotify: (msg: string) => void;
  onStartCall: (peerName: string, peerDevice: string, mode: 'video' | 'audio') => void;
  onOpenLanHelp: () => void;
  /** Состав семьи изменился (создана, одобрено, отключено): App может обновить свои списки. */
  onFamilyChanged?: () => void;
}

interface InviteInfo {
  code: string;
  expiresAt: number; // unix, секунды
}

const CAPABILITY_LABEL: Record<string, { ru: string; en: string }> = {
  messaging: { ru: 'Чаты', en: 'Chats' },
  file_transfer: { ru: 'Файлы', en: 'Files' },
  streaming: { ru: 'Видео и музыка', en: 'Video & music' },
  calls: { ru: 'Звонки', en: 'Calls' },
};

function expiryText(expiresAt: number, lang: Lang): string {
  const ru = lang === 'ru';
  const left = expiresAt * 1000 - Date.now();
  if (left <= 0) return ru ? 'Срок кода истёк, получите новый' : 'The code has expired, get a new one';
  const h = Math.floor(left / 3600000);
  const m = Math.floor((left % 3600000) / 60000);
  const until = new Date(expiresAt * 1000).toLocaleString(ru ? 'ru-RU' : 'en-GB', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
  return ru
    ? `Действует ещё ${h > 0 ? `${h} ч ` : ''}${m} мин (до ${until})`
    : `Valid for ${h > 0 ? `${h} h ` : ''}${m} min (until ${until})`;
}

const SectionTitle: React.FC<{ icon: React.ComponentProps<typeof Icon>['name']; title: string; hint?: string; badge?: number }> = ({
  icon,
  title,
  hint,
  badge,
}) => (
  <div className="flex items-start gap-3">
    <div className="w-9 h-9 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
      <Icon name={icon} size={18} />
    </div>
    <div className="space-y-0.5 min-w-0">
      <h2 className="text-base font-semibold text-[var(--text-primary)] flex flex-wrap items-center gap-2">
        {title}
        {badge ? (
          <span className="min-w-[18px] h-[18px] px-1 rounded bg-[var(--accent)] text-[var(--accent-ink)] text-[10px] font-bold inline-flex items-center justify-center tabular-nums">
            {badge}
          </span>
        ) : null}
      </h2>
      {hint && <p className="text-xs text-[var(--text-secondary)]">{hint}</p>}
    </div>
  </div>
);

export const FamilyPanel: React.FC<FamilyPanelProps> = ({
  lang,
  family,
  reload,
  showTechDetails,
  onNotify,
  onStartCall,
  onOpenLanHelp,
  onFamilyChanged,
}) => {
  const ru = lang === 'ru';
  const { network, isOwner, devices } = family;
  // Детский профиль: создать, вступить и отключить может только взрослый; приглашать и подтверждать — с разрешения.
  const role = useDeviceRole();
  const childProfile = role.child;
  // Управлять чужим экраном умеют Windows и Android (это решает узел).
  const [remoteSupported, setRemoteSupported] = useState(false);
  useEffect(() => {
    fetchRemoteStatus()
      .then((s) => setRemoteSupported(s.control))
      .catch(() => {});
  }, []);
  const mayAddDevices = role.restrictions.allowNewDevices;

  const [familyName, setFamilyName] = useState('');
  const [creating, setCreating] = useState(false);
  const [joinCode, setJoinCode] = useState('');
  const [joining, setJoining] = useState(false);
  const [joinPending, setJoinPending] = useState<string | null>(null);
  // Несколько неудачных опросов подряд: показываем спокойную подсказку, опрос при этом продолжается.
  const [joinLost, setJoinLost] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [canScanInvite, setCanScanInvite] = useState(false);
  // Код, с которым отправлен запрос: по нему вход завершается сам, когда владелец одобрит устройство.
  const pendingCodeRef = useRef('');

  const [invite, setInvite] = useState<InviteInfo | null>(null);
  const [inviteError, setInviteError] = useState('');
  const [inviteBusy, setInviteBusy] = useState(false);
  const codeRef = useRef<HTMLInputElement>(null);

  const [busyId, setBusyId] = useState<string | null>(null);
  const [confirmRevokeId, setConfirmRevokeId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [aliasDraft, setAliasDraft] = useState('');
  const [probe, setProbe] = useState<Record<string, { state: 'busy' | 'ok' | 'fail'; text: string }>>({});

  const changed = useCallback(async () => {
    await reload();
    onFamilyChanged?.();
  }, [reload, onFamilyChanged]);

  const loadInvite = useCallback(async () => {
    setInviteBusy(true);
    setInviteError('');
    try {
      const r = await nodeApi('/api/network/invite', 'POST', {});
      setInvite({ code: String(r.invite_code || ''), expiresAt: Number(r.expires_at) || 0 });
    } catch (e: any) {
      setInvite(null);
      setInviteError(errorText(e, 'load'));
    } finally {
      setInviteBusy(false);
    }
  }, []);

  // Настоящий код приглашения запрашивается у узла, когда этот компьютер — владелец семьи.
  const networkId = network?.id;
  useEffect(() => {
    setInvite(null);
    if (networkId && isOwner && mayAddDevices) void loadInvite();
  }, [networkId, isOwner, mayAddDevices, loadInvite]);

  // Android-обёртка: кнопка сканера и приём распознанного приглашения (событие dpp:scan, __dppOnScan, __dppLastScan).
  useEffect(() => {
    setCanScanInvite(typeof window.__dppScanner?.scanInvite === 'function');
    const apply = (d: AndroidScan | null | undefined) => {
      if (!d || d.kind !== 'invite' || !d.code) return;
      consumedScan = d.code;
      setJoinCode(d.code);
    };
    const onEvent = (e: Event) => apply((e as CustomEvent<AndroidScan>).detail);
    window.addEventListener('dpp:scan', onEvent);
    window.__dppOnScan = apply;
    const last = window.__dppLastScan;
    if (last && last.kind === 'invite' && last.code && last.code !== consumedScan) apply(last);
    return () => {
      window.removeEventListener('dpp:scan', onEvent);
      if (window.__dppOnScan === apply) window.__dppOnScan = null;
    };
  }, []);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = familyName.trim();
    if (!name) return;
    setCreating(true);
    try {
      await nodeApi('/api/network/create', 'POST', { name });
      setFamilyName('');
      onNotify(ru ? `Семья «${name}» создана` : `Family "${name}" created`);
      await changed();
    } catch (err: any) {
      notifyError(err, 'save');
    } finally {
      setCreating(false);
    }
  };

  // Владелец одобрил устройство, а вход завершается повторным запросом с тем же кодом (сервер на это отвечает идемпотентно).
  // Пока запрос «ждёт», раз в 5 секунд повторяем его сами; скрытая вкладка и уход с экрана опрос останавливают.
  const hasNetwork = !!network;
  const hasNetworkRef = useRef(hasNetwork);
  hasNetworkRef.current = hasNetwork;
  // Свежие значения для таймера: родитель передаёт новые функции на каждый рендер, а опрос не должен из-за этого перезапускаться.
  const latest = useRef({ onNotify, changed, ru });
  latest.current = { onNotify, changed, ru };
  useEffect(() => {
    if (joinPending === null) {
      setJoinLost(false);
      return;
    }
    if (hasNetwork) {
      setJoinPending(null);
      return;
    }
    let stopped = false;
    let inFlight = false;
    let fails = 0;
    const tick = async () => {
      if (stopped || inFlight || document.visibilityState === 'hidden') return;
      const code = pendingCodeRef.current;
      if (!code) return;
      inFlight = true;
      try {
        const r = await nodeApi('/api/network/join', 'POST', { invite_code: code });
        if (stopped) return;
        fails = 0;
        setJoinLost(false);
        if (!r?.join?.pending) {
          stopped = true;
          pendingCodeRef.current = '';
          setJoinPending(null);
          setJoinCode('');
          latest.current.onNotify(latest.current.ru ? 'Вы в семье' : 'You are in the family');
          await latest.current.changed();
        }
      } catch (err: any) {
        if (stopped) return;
        const status = typeof err?.status === 'number' ? err.status : 0;
        // Нет связи с владельцем или сбой на его стороне: ждём дальше. Остальное (код истёк, устройство отклонено) окончательно.
        if (status === 0 || status >= 500) {
          fails += 1;
          if (fails >= 3) setJoinLost(true);
          return;
        }
        // 409 здесь означает «у узла владельца ещё нет семьи» (повторный вход после одобрения отвечает 200).
        // На всякий случай обновляем состояние: если семья уже появилась, это не ошибка.
        if (status === 409) {
          try {
            await latest.current.changed();
          } catch {
            // состояние обновится при следующем обращении
          }
          await new Promise((res) => window.setTimeout(res, 60));
          if (stopped || hasNetworkRef.current) return;
        }
        stopped = true;
        pendingCodeRef.current = '';
        setJoinPending(null);
        notifyError(err, 'join');
      } finally {
        inFlight = false;
      }
    };
    const timer = window.setInterval(() => void tick(), 5000);
    // Вернулись на вкладку: проверяем сразу, не дожидаясь очередных 5 секунд.
    const onVisible = () => {
      if (document.visibilityState === 'visible') void tick();
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      stopped = true;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [joinPending, hasNetwork]);

  const handleJoin = async (e: React.FormEvent) => {
    e.preventDefault();
    const code = joinCode.trim();
    if (!code) return;
    setJoining(true);
    setJoinPending(null);
    setJoinLost(false);
    pendingCodeRef.current = '';
    try {
      const r = await nodeApi('/api/network/join', 'POST', { invite_code: code });
      const join = r?.join || {};
      if (join.pending) {
        pendingCodeRef.current = code;
        setJoinPending(String(join.network_name || ''));
        onNotify(ru ? 'Запрос отправлен владельцу семьи' : 'Request sent to the family owner');
      } else {
        setJoinCode('');
        onNotify(ru ? 'Вы в семье. Идёт первая синхронизация' : 'You joined the family. First sync is running');
        await changed();
      }
    } catch (err: any) {
      notifyError(err, 'join');
    } finally {
      setJoining(false);
    }
  };

  const handleCopy = async () => {
    if (!invite?.code) return;
    const done = await copyText(invite.code, codeRef.current);
    onNotify(
      done
        ? ru ? 'Код приглашения скопирован' : 'Invite code copied'
        : ru ? 'Не получилось скопировать: выделите код и скопируйте вручную' : 'Could not copy: select the code and copy it manually'
    );
  };

  const deviceAction = async (id: string, kind: 'approve' | 'reject' | 'revoke', okText: string) => {
    setBusyId(id);
    try {
      const proof = kind === 'revoke' ? await askProof() : {};
      if (!proof) return;
      await nodeApi(`/api/devices/${encodeURIComponent(id)}/${kind}`, 'POST', proof);
      onNotify(okText);
      setConfirmRevokeId(null);
      await changed();
    } catch (err: any) {
      notifyError(err, kind === 'revoke' ? 'password' : 'save');
    } finally {
      setBusyId(null);
    }
  };

  const saveAlias = async (d: FamilyDevice) => {
    const alias = aliasDraft.trim();
    try {
      await nodeApi('/api/aliases', 'POST', { device_id: d.id, alias });
      onNotify(ru ? 'Псевдоним сохранён' : 'Alias saved');
      setEditingId(null);
      await reload();
    } catch (err: any) {
      notifyError(err, 'save');
    }
  };

  const checkLink = async (d: FamilyDevice) => {
    setProbe((p) => ({ ...p, [d.id]: { state: 'busy', text: ru ? 'Проверяю…' : 'Checking…' } }));
    try {
      const r = await nodeApi(`/api/transport/probe?device_id=${encodeURIComponent(d.id)}&payload=text`);
      setProbe((p) => ({
        ...p,
        [d.id]: r.reachable
          ? { state: 'ok', text: ru ? `Отвечает за ${r.latency_ms} мс` : `Responds in ${r.latency_ms} ms` }
          : { state: 'fail', text: ru ? 'Не отвечает по известному адресу' : 'Not responding at its known address' },
      }));
    } catch (err: any) {
      setProbe((p) => ({ ...p, [d.id]: { state: 'fail', text: errorText(err, 'connect') } }));
    }
  };

  // ---------- Первый запрос не удался: не знаем, есть ли семья, поэтому «Создать семью» не предлагаем ----------
  if (family.loaded && family.failed && !network) {
    return (
      <div className="ms-card p-6 sm:p-8 text-center space-y-3" data-testid="family-offline" role="status">
        <div className="mx-auto w-10 h-10 rounded-xl bg-[var(--status-warn-soft)] text-[var(--status-warn)] flex items-center justify-center">
          <Icon name="alert" size={20} />
        </div>
        <div className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Нет связи с узлом' : 'No connection to the node'}</div>
        <p className="text-xs text-[var(--text-secondary)] max-w-sm mx-auto">
          {ru
            ? 'Не получилось узнать, создана ли семья. Проверьте, что приложение запущено, и повторите.'
            : 'Could not find out whether a family exists. Check that the app is running and try again.'}
        </p>
        <button
          type="button"
          data-testid="family-retry"
          disabled={retrying}
          onClick={async () => {
            setRetrying(true);
            try {
              await reload();
            } finally {
              setRetrying(false);
            }
          }}
          className="ms-btn-secondary text-xs disabled:opacity-60"
        >
          <Icon name="sync" size={14} className={retrying ? 'animate-spin' : ''} />
          <span>{ru ? 'Повторить' : 'Retry'}</span>
        </button>
      </div>
    );
  }

  // ---------- Сети ещё нет ----------
  if (family.loaded && !network && childProfile) {
    return (
      <div className="ms-card p-6 text-center text-xs text-[var(--text-secondary)]" data-testid="family-empty-child">
        {ru ? 'Семья ещё не создана. Это может сделать взрослый.' : 'There is no family yet. An adult can create one.'}
      </div>
    );
  }

  if (family.loaded && !network) {
    return (
      <div className="space-y-5" data-testid="family-empty">
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-5 items-start">
          <section className="ms-card p-4 sm:p-5 space-y-4" data-testid="family-create">
            <SectionTitle
              icon="plus"
              title={ru ? 'Создать семью' : 'Create a family'}
              hint={
                ru
                  ? 'Семья — это ваши устройства (компьютеры, телефоны), которые синхронизируют чаты, заметки и файлы напрямую, без облака. Этот компьютер станет владельцем: только он подтверждает новые устройства.'
                  : 'A family is your own devices (computers, phones) that sync chats, notes and files directly, with no cloud. This computer becomes the owner: only it confirms new devices.'
              }
            />
            <form onSubmit={handleCreate} className="space-y-3">
              <label className="block space-y-1 text-xs text-[var(--text-secondary)]">
                <span>{ru ? 'Название семьи' : 'Family name'}</span>
                <input
                  value={familyName}
                  onChange={(e) => setFamilyName(e.target.value)}
                  maxLength={40}
                  placeholder={ru ? 'Например, Семья Ивановых' : 'For example, The Smiths'}
                  className="ms-input text-sm"
                  aria-label={ru ? 'Название семьи' : 'Family name'}
                />
              </label>
              <button type="submit" disabled={!familyName.trim() || creating} className="ms-btn-primary text-sm disabled:opacity-50 disabled:cursor-not-allowed">
                <Icon name="plus" size={15} />
                <span>{creating ? (ru ? 'Создаю…' : 'Creating…') : ru ? 'Создать семью' : 'Create family'}</span>
              </button>
            </form>
          </section>

          <section className="ms-card p-4 sm:p-5 space-y-4" data-testid="family-join">
            <SectionTitle
              icon="key"
              title={ru ? 'Войти в существующую семью' : 'Join an existing family'}
              hint={
                ru
                  ? 'Попросите владельца семьи показать код приглашения на его компьютере и вставьте код сюда. Владелец подтвердит ваше устройство.'
                  : 'Ask the family owner to show the invite code on their computer and paste it here. The owner then confirms your device.'
              }
            />
            <form onSubmit={handleJoin} className="space-y-3">
              <input
                value={joinCode}
                onChange={(e) => setJoinCode(e.target.value)}
                placeholder="dpp://invite/…"
                className="ms-input text-xs font-mono"
                aria-label={ru ? 'Код приглашения' : 'Invite code'}
              />
              <div className="flex flex-wrap gap-2">
                <button type="submit" disabled={!joinCode.trim() || joining} className="ms-btn-secondary text-sm disabled:opacity-50 disabled:cursor-not-allowed">
                  <span>{joining ? (ru ? 'Подключаюсь…' : 'Joining…') : ru ? 'Присоединиться' : 'Join'}</span>
                </button>
                {canScanInvite && (
                  <button
                    type="button"
                    data-testid="family-scan"
                    onClick={() => window.__dppScanner?.scanInvite?.()}
                    className="ms-btn-secondary text-sm min-h-11"
                  >
                    <Icon name="expand-window" size={15} />
                    <span>{ru ? 'Сканировать QR-код' : 'Scan QR code'}</span>
                  </button>
                )}
              </div>
            </form>
            {joinPending !== null && (
              <div
                className="p-3.5 rounded-xl bg-[var(--status-warn-soft)] text-xs text-[var(--status-warn)] flex items-start gap-2.5"
                role="status"
                data-testid="join-pending"
              >
                <Icon name="sync" size={16} className="mt-0.5 animate-spin" />
                <div className="min-w-0 space-y-2">
                  <div>
                  {ru
                    ? `Запрос в семью${joinPending ? ` «${joinPending}»` : ''} отправлен. Ждём, пока владелец подтвердит устройство: вход завершится сам, оставьте это окно открытым (код действует 24 часа).`
                    : `Your request to join${joinPending ? ` "${joinPending}"` : ''} was sent. Waiting for the owner to confirm your device: joining finishes by itself, keep this window open (the code is valid for 24 hours).`}
                  </div>
                  {joinLost && (
                    <div data-testid="join-lost" className="text-[var(--text-secondary)]">
                      {ru ? 'Нет связи с владельцем, продолжаем пробовать.' : 'No contact with the owner yet, we keep trying.'}
                    </div>
                  )}
                  <button
                    type="button"
                    data-testid="join-cancel"
                    className="ms-btn-secondary text-xs min-h-11"
                    onClick={() => {
                      pendingCodeRef.current = '';
                      setJoinPending(null);
                      setJoinLost(false);
                    }}
                  >
                    {ru ? 'Отменить ожидание' : 'Stop waiting'}
                  </button>
                </div>
              </div>
            )}
          </section>
        </div>
      </div>
    );
  }

  if (!family.loaded) {
    return (
      <div className="ms-card p-8 text-center text-xs text-[var(--text-muted)]" role="status">
        {ru ? 'Загружаю данные семьи…' : 'Loading family data…'}
      </div>
    );
  }

  const active = devices.filter((d) => d.status === 'active');
  const pending = devices.filter((d) => d.status === 'pending');
  const revoked = devices.filter((d) => d.status === 'revoked');
  const qrFits = !!invite?.code && fitsInQr(invite.code);
  const inviteUrl = invite?.code ? inviteAddress(invite.code) : null;
  // Для localhost и 127.x подсказка про сеть не нужна: такой код всё равно не откроют с другого устройства.
  const lanOnly = !!inviteUrl && isPrivateAddress(inviteUrl) && !isLoopbackAddress(inviteUrl);

  return (
    <div className="space-y-5">
      {family.failed && (
        <div className="p-3.5 rounded-xl bg-[var(--status-warn-soft)] text-xs text-[var(--status-warn)] flex items-start gap-2.5" role="status">
          <Icon name="alert" size={16} className="mt-0.5" />
          <span>{ru ? 'Нет связи с узлом. Показано последнее известное состояние.' : 'No connection to the node. Showing the last known state.'}</span>
        </div>
      )}

      {/* Шапка семьи */}
      <section className="ms-card p-4 sm:p-5 flex flex-wrap items-center justify-between gap-3" data-testid="family-header">
        <div className="flex items-center gap-3 min-w-0">
          <div className="w-10 h-10 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
            <Icon name="network" size={20} />
          </div>
          <div className="min-w-0">
            <div className="text-base font-semibold text-[var(--text-primary)] break-words" data-testid="family-name">
              {network!.name}
            </div>
            <div className="text-xs text-[var(--text-secondary)]">
              {isOwner
                ? ru ? 'Вы владелец семьи: этот компьютер подтверждает новые устройства' : 'You are the family owner: this computer confirms new devices'
                : ru ? 'Вы участник семьи' : 'You are a family member'}
            </div>
          </div>
        </div>
        <div className="text-xs text-[var(--text-muted)] tabular-nums">
          {ru ? `Устройств: ${active.length}` : `Devices: ${active.length}`}
        </div>
      </section>

      {/* Приглашение */}
      <section className="ms-card p-4 sm:p-5 space-y-4" data-testid="family-invite">
        <SectionTitle
          icon="key"
          title={ru ? 'Пригласить устройство' : 'Invite a device'}
          hint={
            ru
              ? 'На новом устройстве откройте «Сеть и каналы» → «Войти в существующую семью» и вставьте код. После этого устройство появится ниже в списке «Ждут подключения».'
              : 'On the new device open “Network” → “Join an existing family” and paste the code. The device then appears below in “Waiting to connect”.'
          }
        />
        {!mayAddDevices ? (
          <p className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Пригласить новое устройство может взрослый.' : 'An adult can invite a new device.'}
          </p>
        ) : !isOwner ? (
          <p className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Приглашать новые устройства может владелец семьи.' : 'Only the family owner can invite new devices.'}
          </p>
        ) : inviteError ? (
          <div className="p-3.5 rounded-xl bg-[var(--status-warn-soft)] text-xs text-[var(--text-secondary)] flex flex-wrap items-center justify-between gap-2.5">
            <span className="min-w-0 break-words">{inviteError}</span>
            <button type="button" onClick={loadInvite} className="ms-btn-secondary text-xs">
              {ru ? 'Повторить' : 'Retry'}
            </button>
          </div>
        ) : !invite ? (
          <p className="text-xs text-[var(--text-muted)]" role="status">
            {ru ? 'Получаю код приглашения…' : 'Getting the invite code…'}
          </p>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-[minmax(0,1fr)_auto] gap-5 items-start">
            <div className="space-y-3 min-w-0">
              <div className="flex flex-wrap gap-2">
                <input
                  ref={codeRef}
                  readOnly
                  value={invite.code}
                  onFocus={(e) => e.currentTarget.select()}
                  aria-label={ru ? 'Код приглашения' : 'Invite code'}
                  data-testid="invite-code"
                  className="ms-input font-mono text-xs flex-1 min-w-[160px]"
                />
                <button type="button" onClick={handleCopy} className="ms-btn-secondary text-xs" data-testid="invite-copy">
                  <Icon name="copy" size={14} />
                  <span>{ru ? 'Копировать' : 'Copy'}</span>
                </button>
                <button type="button" onClick={loadInvite} disabled={inviteBusy} className="ms-btn-ghost text-xs disabled:opacity-50">
                  <Icon name="sync" size={14} className={inviteBusy ? 'animate-spin' : ''} />
                  <span>{ru ? 'Новый код' : 'New code'}</span>
                </button>
              </div>
              <p className="text-xs text-[var(--text-secondary)]">{expiryText(invite.expiresAt, lang)}</p>
              {lanOnly && (
                <SoftNotice kind="warn" testId="invite-lan-only">
                  <span>
                    {ru
                      ? 'Код работает, пока устройства в одной сети. Для связи через интернет понадобится доступ снаружи (см. помощь по сети).'
                      : 'The code works while the devices are on the same network. Connecting over the internet needs outside access (see the network help).'}{' '}
                    <button type="button" onClick={onOpenLanHelp} className="underline font-medium text-[var(--text-primary)]" data-testid="invite-lan-help">
                      {ru ? 'Помощь по сети' : 'Network help'}
                    </button>
                  </span>
                </SoftNotice>
              )}
              <p className="text-[11px] text-[var(--text-muted)]">
                {ru
                  ? 'Код содержит ключ шифрования семьи: передавайте его только тем, кому доверяете, не публикуйте в открытых чатах.'
                  : 'The code contains the family encryption key: share it only with people you trust, never in public chats.'}
              </p>
            </div>
            <div className="w-full md:w-[380px] space-y-1.5 justify-self-center md:justify-self-end">
              {qrFits ? (
                <>
                  <QrCode value={invite.code} testId="invite-qr" label={ru ? 'QR-код приглашения' : 'Invite QR code'} lang={lang} />
                </>
              ) : (
                <div className="p-3 rounded-xl bg-[var(--status-warn-soft)] text-[11px] text-[var(--status-warn)]" data-testid="invite-qr-too-long">
                  {ru
                    ? `Код слишком длинный для QR (максимум ${qrByteCapacity(QR_MAX_VERSION)} байт). Используйте копирование кода.`
                    : `The code is too long for a QR (max ${qrByteCapacity(QR_MAX_VERSION)} bytes). Use the copy button.`}
                </div>
              )}
            </div>
          </div>
        )}
      </section>

      {/* Ждут подключения */}
      <section className="ms-card p-4 sm:p-5 space-y-4" data-testid="family-pending">
        <SectionTitle
          icon="device"
          title={ru ? 'Ждут подключения' : 'Waiting to connect'}
          badge={pending.length}
          hint={
            ru
              ? 'Устройства, которые вошли по вашему коду и ждут подтверждения.'
              : 'Devices that used your code and are waiting for confirmation.'
          }
        />
        {pending.length === 0 ? (
          <div className="py-5 text-center text-xs text-[var(--text-muted)]" data-testid="pending-empty">
            {ru ? 'Сейчас никто не ждёт подтверждения.' : 'Nobody is waiting for confirmation right now.'}
          </div>
        ) : (
          <div className="divide-y divide-[var(--border-hairline)] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] overflow-hidden">
            {pending.map((d) => (
              <div key={d.id} className="p-3.5 flex flex-wrap items-center justify-between gap-3" data-testid="pending-device">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-sm font-semibold text-[var(--text-primary)] break-words">{d.name}</div>
                  <div className="text-[11px] text-[var(--text-muted)] break-all">
                    {d.address || (ru ? 'адрес не указан' : 'no address')}
                    {d.joinedAt ? ` · ${ru ? 'запрос' : 'requested'} ${ago(d.joinedAt, lang)}` : ''}
                    {showTechDetails ? ` · ID ${d.id.slice(0, 11)}` : ''}
                  </div>
                </div>
                {!mayAddDevices ? (
                  <span className="text-xs text-[var(--text-muted)]">{ru ? 'Подтвердить может взрослый' : 'An adult can confirm'}</span>
                ) : isOwner ? (
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      disabled={busyId === d.id}
                      onClick={() => deviceAction(d.id, 'approve', ru ? `«${d.name}» подключено к семье` : `"${d.name}" joined the family`)}
                      className="ms-btn-primary text-xs py-1.5 px-3 disabled:opacity-60"
                    >
                      <Icon name="check" size={14} />
                      <span>{ru ? 'Одобрить' : 'Approve'}</span>
                    </button>
                    <button
                      type="button"
                      disabled={busyId === d.id}
                      onClick={() => deviceAction(d.id, 'reject', ru ? `Запрос «${d.name}» отклонён` : `Request from "${d.name}" rejected`)}
                      className="ms-btn-secondary text-xs py-1.5 px-3 disabled:opacity-60"
                    >
                      <span>{ru ? 'Отклонить' : 'Reject'}</span>
                    </button>
                  </div>
                ) : (
                  <span className="text-xs text-[var(--text-muted)]">
                    {ru ? 'Подтвердить может владелец семьи' : 'Only the family owner can confirm'}
                  </span>
                )}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Устройства */}
      <section className="space-y-3" data-testid="family-devices">
        <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">
            {ru ? `Устройства семьи (${active.length})` : `Family devices (${active.length})`}
          </h2>
          <span className="text-xs text-[var(--text-muted)]">
            {ru ? 'Статус и время синхронизации взяты у узла' : 'Status and sync time come from the node'}
          </span>
        </div>

        <div className="grid grid-cols-1 xl:grid-cols-2 gap-4">
          {active.map((d) => {
            const editing = editingId === d.id;
            const confirming = confirmRevokeId === d.id;
            const p = probe[d.id];
            const canRevoke = isOwner && !childProfile && !d.isMe && !d.isOwner;
            const statusText =
              d.reach === 'self'
                ? ru ? 'Это устройство' : 'This device'
                : d.reach === 'online'
                  ? ru ? 'Недавно синхронизировалось' : 'Synced recently'
                  : d.reach === 'error'
                    ? ru ? 'Нет связи' : 'No connection'
                    : d.reach === 'stale'
                      ? ru ? 'Давно не синхронизировалось' : 'Not synced for a while'
                      : ru ? 'Ещё не синхронизировалось' : 'Not synced yet';
            const statusColor =
              d.reach === 'self' || d.reach === 'online'
                ? 'var(--status-ok)'
                : d.reach === 'error'
                  ? 'var(--status-warn)'
                  : 'var(--text-muted)';
            return (
              <div key={d.id} className="ms-card p-4 sm:p-5 space-y-3" data-testid="family-device">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="space-y-1 min-w-0">
                    {editing ? (
                      <form
                        className="flex flex-wrap items-center gap-2"
                        onSubmit={(e) => {
                          e.preventDefault();
                          void saveAlias(d);
                        }}
                      >
                        <input
                          value={aliasDraft}
                          onChange={(e) => setAliasDraft(e.target.value)}
                          maxLength={80}
                          autoFocus
                          className="ms-input py-1 text-xs w-48 max-w-full"
                          aria-label={ru ? 'Псевдоним устройства' : 'Device alias'}
                        />
                        <button type="submit" className="ms-btn-primary text-xs py-1 px-2.5">
                          {ru ? 'Сохранить' : 'Save'}
                        </button>
                        <button type="button" onClick={() => setEditingId(null)} className="ms-btn-ghost text-xs py-1 px-2">
                          {ru ? 'Отмена' : 'Cancel'}
                        </button>
                      </form>
                    ) : (
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="w-2 h-2 rounded-full shrink-0" style={{ backgroundColor: statusColor }} />
                        <span className="text-sm font-semibold text-[var(--text-primary)] break-words">{displayName(d)}</span>
                        <span className="text-xs text-[var(--text-muted)]">
                          · {d.isOwner ? (ru ? 'Владелец' : 'Owner') : ru ? 'Семья' : 'Family'}
                        </span>
                      </div>
                    )}
                    <div className="text-xs font-medium" style={{ color: statusColor }}>
                      {statusText}
                    </div>
                    <div className="text-xs text-[var(--text-muted)] break-all">
                      {d.alias && d.alias !== d.name ? `${d.name} · ` : ''}
                      {d.address || (ru ? 'адрес неизвестен' : 'address unknown')}
                      {!d.isMe ? ` · ${ru ? 'синхронизация' : 'synced'}: ${ago(d.lastSyncAt, lang)}` : ''}
                      {showTechDetails ? ` · ID ${d.id.slice(0, 11)}` : ''}
                    </div>
                    {!d.isMe && d.joinedAt && (
                      <div className="text-xs text-[var(--text-muted)]" data-testid="device-joined">
                        {ru ? 'Присоединено' : 'Joined'}: {joinedDate(d.joinedAt, lang)}
                      </div>
                    )}
                    {showTechDetails && d.lastSyncError && (
                      <div className="text-[11px] text-[var(--status-warn)] break-words">{d.lastSyncError}</div>
                    )}
                  </div>
                </div>

                {d.capabilities.length > 0 && (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-[11px] text-[var(--text-muted)]">{ru ? 'Канал позволяет:' : 'Link allows:'}</span>
                    {d.capabilities.map((c) => (
                      <span key={c} className="px-2 py-0.5 rounded-md text-[11px] font-medium bg-[var(--bg-subtle)] text-[var(--text-secondary)]">
                        {CAPABILITY_LABEL[c] ? (ru ? CAPABILITY_LABEL[c].ru : CAPABILITY_LABEL[c].en) : c}
                      </span>
                    ))}
                  </div>
                )}

                {!confirming && replacedBy(d, devices) && (
                  <div className="p-3 rounded-xl border border-[var(--status-warn)] flex flex-wrap items-center gap-2" role="status" data-testid="device-replaced">
                    <span className="text-xs text-[var(--text-primary)] flex-1 min-w-[12rem]">
                      {ru
                        ? `Похоже, это прежняя запись: то же устройство присоединили заново ${joinedDate(replacedBy(d, devices)!.joinedAt, lang)}. Старая запись больше не нужна.`
                        : `This looks like an old entry: the same device joined again on ${joinedDate(replacedBy(d, devices)!.joinedAt, lang)}. The old entry is not needed.`}
                    </span>
                    {canRevoke && (
                      <button type="button" onClick={() => setConfirmRevokeId(d.id)} className="ms-btn-secondary text-xs py-1.5 px-3">
                        {ru ? 'Убрать старую запись' : 'Remove the old entry'}
                      </button>
                    )}
                  </div>
                )}

                {confirming ? (
                  <div className="p-3.5 rounded-xl bg-[var(--status-danger-soft)] space-y-2.5" role="alertdialog" aria-label={ru ? 'Подтверждение отключения' : 'Confirm disconnect'}>
                    <div className="text-xs text-[var(--text-primary)]">
                      {ru
                        ? `Отключить «${displayName(d)}» от семьи? Устройство потеряет доступ, ключ контактов семьи будет заменён. Чтобы вернуть его, понадобится новое приглашение.`
                        : `Disconnect "${displayName(d)}" from the family? It will lose access and the family contacts key will be replaced. You will need a new invite to bring it back.`}
                    </div>
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        disabled={busyId === d.id}
                        onClick={() => deviceAction(d.id, 'revoke', ru ? `«${displayName(d)}» отключено` : `"${displayName(d)}" disconnected`)}
                        className="ms-btn-primary text-xs py-1.5 px-3 disabled:opacity-60"
                        style={{ backgroundColor: 'var(--status-danger)', color: 'var(--accent-ink)' }}
                      >
                        {ru ? 'Да, отключить' : 'Yes, disconnect'}
                      </button>
                      <button type="button" onClick={() => setConfirmRevokeId(null)} className="ms-btn-secondary text-xs py-1.5 px-3">
                        {ru ? 'Отмена' : 'Cancel'}
                      </button>
                    </div>
                  </div>
                ) : (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        setEditingId(d.id);
                        setAliasDraft(d.alias || d.name);
                      }}
                      className="ms-btn-ghost text-xs px-2 py-1"
                    >
                      {ru ? 'Псевдоним' : 'Alias'}
                    </button>
                    {!d.isMe && (
                      <button type="button" onClick={() => checkLink(d)} disabled={p?.state === 'busy'} className="ms-btn-secondary text-xs py-1 px-2.5 disabled:opacity-60">
                        <Icon name="sync" size={13} className={p?.state === 'busy' ? 'animate-spin' : ''} />
                        <span>{ru ? 'Проверить связь' : 'Check link'}</span>
                      </button>
                    )}
                    {!d.isMe && !childProfile && remoteSupported && (
                      <RemoteControlButton lang={lang} deviceId={d.id} deviceName={displayName(d)} />
                    )}
                    {!d.isMe && !childProfile && <ScreenShareButton lang={lang} deviceId={d.id} deviceName={displayName(d)} />}
                    {SHOW_CALLS && !d.isMe && (d.reach === 'online') && (
                      <button type="button" onClick={() => onStartCall(displayName(d), d.id, 'video')} className="ms-btn-secondary text-xs py-1 px-2.5">
                        <Icon name="video" size={14} />
                        <span>{ru ? 'Позвонить' : 'Call'}</span>
                      </button>
                    )}
                    {canRevoke && (
                      <button
                        type="button"
                        onClick={() => setConfirmRevokeId(d.id)}
                        className="ms-btn-ghost text-xs px-2 py-1 text-[var(--status-danger)]"
                      >
                        {ru ? 'Отключить устройство' : 'Disconnect device'}
                      </button>
                    )}
                  </div>
                )}
                {p && p.state !== 'busy' && (
                  <div className="text-[11px] font-medium" style={{ color: p.state === 'ok' ? 'var(--status-ok)' : 'var(--status-warn)' }} role="status">
                    {p.text}
                  </div>
                )}
              </div>
            );
          })}
        </div>

        {network && <MainDevice lang={lang} devices={devices} child={childProfile} onNotify={onNotify} reload={reload} />}
        {network && !childProfile && <FamilyPassportCard lang={lang} onNotify={onNotify} />}

        {revoked.length > 0 && (
          <div className="ms-card p-4 space-y-1.5" data-testid="family-revoked">
            <div className="text-xs font-semibold text-[var(--text-primary)]">
              {ru ? `Отключённые устройства (${revoked.length})` : `Disconnected devices (${revoked.length})`}
            </div>
            <ul className="text-xs text-[var(--text-secondary)] space-y-0.5">
              {revoked.map((d) => (
                <li key={d.id} className="break-words">
                  {displayName(d)}
                  <span className="text-[var(--text-muted)]">{showTechDetails ? ` · ID ${d.id.slice(0, 11)}` : ''}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>
    </div>
  );
};
