import { PcDisk, PcDrivers } from './PcScan';
import { themeColors } from '../lib/themeColors';
import { PcCleanup, PcHealth, PcStartup } from './PcCare';
import React, { useCallback, useEffect, useState } from 'react';
import { AppSettings } from '../types';
import { nodeApi, ApiError } from '../api';
import type { Lang } from '../types';
import { errorText, ErrorContext } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';
import { notifyError } from '../lib/notify';
import { ElevatedStrip, PcCareTweaks } from './PcCareTweaks';
import { StyledSelect } from './StyledSelect';

interface Props {
  settings: AppSettings;
  onNotify: (msg: string) => void;
}

const fmtSize = (n: number, ru = true) => {
  const u = ru ? ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v.toFixed(v >= 10 || i === 0 ? 0 : 1)} ${u[i]}`;
};
const fmtAge = (secs: number | null | undefined, ru = true) => {
  if (secs == null) return '—';
  if (secs < 90) return ru ? 'только что' : 'just now';
  if (secs < 5400) return ru ? `${Math.round(secs / 60)} мин назад` : `${Math.round(secs / 60)} min ago`;
  if (secs < 129600) return ru ? `${Math.round(secs / 3600)} ч назад` : `${Math.round(secs / 3600)} h ago`;
  return ru ? `${Math.round(secs / 86400)} дн назад` : `${Math.round(secs / 86400)} d ago`;
};
/** Спокойный текст вместо кода и сообщения сервера. */
const errText = (e: any, ctx: ErrorContext = 'generic') => errorText(e, ctx);

// ---------------------------------------------------------------- Положение

const LocationPanel: React.FC<{ onNotify: (m: string) => void; lang: Lang }> = ({ onNotify, lang }) => {
  const ru = lang !== 'en';
  const [share, setShare] = useState<any>(null);
  const [items, setItems] = useState<any[]>([]);
  const [cfg, setCfg] = useState<any>(null);
  const [error, setError] = useState('');
  const [consent, setConsent] = useState(false);
  const [places, setPlaces] = useState<{ id: string; items: any[] } | null>(null);

  const load = useCallback(() => {
    nodeApi('/api/location/share').then(setShare).catch((e) => setError(errText(e, 'load')));
    nodeApi('/api/location/settings').then(setCfg).catch(() => {});
    nodeApi('/api/location')
      .then((r) => {
        setItems(r.items || []);
        setError('');
      })
      .catch((e) => setError(errText(e, 'load')));
  }, []);
  useEffect(load, [load]);

  const setSharing = (enabled: boolean) =>
    nodeApi('/api/location/share', 'POST', {
      enabled,
      consent: share?.role !== 'child' && consent,
      guardian_consent: share?.role === 'child' && consent,
    })
      .then(() => {
        onNotify(
          enabled
            ? ru ? 'Передача положения включена' : 'Location sharing turned on'
            : ru ? 'Передача положения выключена' : 'Location sharing turned off',
        );
        load();
      })
      .catch((e) => notifyError(e, 'save'));

  const report = () => {
    if (!navigator.geolocation) return onNotify(ru ? 'Браузер не даёт определить положение' : 'The browser cannot determine the location');
    navigator.geolocation.getCurrentPosition(
      (p) =>
        nodeApi('/api/location/report', 'POST', {
          lat: p.coords.latitude,
          lon: p.coords.longitude,
          accuracy_m: p.coords.accuracy,
        })
          .then(() => {
            onNotify(ru ? 'Положение отправлено' : 'Location sent');
            load();
          })
          .catch((e) => notifyError(e, 'send')),
      () =>
        onNotify(
          ru
            ? 'Не получилось определить положение. Разрешите доступ к геолокации в браузере'
            : 'Could not determine the location. Allow location access in the browser',
        ),
    );
  };

  const find = (id: string) =>
    nodeApi('/api/location/find', 'POST', { device_id: id })
      .then(() => {
        onNotify(ru ? 'Запрос «найти устройство» отправлен' : 'The "find device" request was sent');
        load();
      })
      .catch((e) => notifyError(e, 'send'));

  const showPlaces = (id: string) =>
    nodeApi(`/api/location/places?device_id=${encodeURIComponent(id)}`)
      .then((r) => setPlaces({ id, items: r.items || [] }))
      .catch((e) => notifyError(e, 'load'));

  const saveCfg = (patch: any) =>
    nodeApi('/api/location/settings', 'PUT', patch)
      .then((r) => {
        setCfg(r);
        onNotify(ru ? 'Сохранено' : 'Saved');
      })
      .catch((e) => notifyError(e, 'save'));

  return (
    <div className="space-y-4">
      {error && <SoftNotice>{error}</SoftNotice>}
      {share && (
        <section className="ms-card p-4 sm:p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Это устройство' : 'This device'}</h2>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Передача положения: ' : 'Location sharing: '}
            <b>{share.enabled ? (ru ? 'включена' : 'on') : ru ? 'выключена' : 'off'}</b>.{' '}
            {ru ? 'Видят только члены семьи. Нужно включённое шифрование TLS между устройствами' : 'Only family members can see it. TLS between nodes is required'}
            {share.tls_enabled ? (ru ? ' (включён)' : ' (enabled)') : ru ? ' (сейчас выключен)' : ' (currently off)'}.
          </p>
          <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
            <input type="checkbox" className="accent-[var(--accent)]" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
            {share.role === 'child'
              ? ru ? 'Согласие родителя на передачу положения' : 'Parent consent to share the location'
              : ru ? 'Я согласен(на) делиться положением' : 'I agree to share my location'}
          </label>
          <div className="flex flex-wrap gap-2">
            <button type="button" className="ms-btn-primary" onClick={() => setSharing(!share.enabled)}>
              {share.enabled ? (ru ? 'Выключить' : 'Turn off') : ru ? 'Включить' : 'Turn on'}
            </button>
            {share.enabled && (
              <button type="button" className="ms-btn-secondary" onClick={report}>
                {ru ? 'Отправить положение сейчас' : 'Send location now'}
              </button>
            )}
          </div>
        </section>
      )}

      <section className="ms-card p-4 sm:p-5 space-y-3">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Устройства семьи' : 'Family devices'}</h2>
        {items.length === 0 && (
          <p className="text-xs text-[var(--text-secondary)]">{ru ? 'Пока никто не делится положением.' : 'Nobody is sharing a location yet.'}</p>
        )}
        <ul className="space-y-2">
          {items.map((it) => (
            <li key={it.device_id} className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="min-w-0">
                <div className="text-[var(--text-primary)] font-medium truncate">{it.name}</div>
                <div className="text-[var(--text-secondary)]">
                  {it.lat != null && it.lon != null
                    ? `${Number(it.lat).toFixed(4)}, ${Number(it.lon).toFixed(4)} · ${fmtAge(it.age_secs, ru)}`
                    : ru ? 'точка ещё не получена' : 'no point received yet'}
                  {it.find_requested && (ru ? ' · запрошен поиск' : ' · search requested')}
                </div>
              </div>
              <div className="flex gap-2">
                {it.lat != null && (
                  <a
                    className="ms-btn-ghost"
                    target="_blank"
                    rel="noreferrer noopener"
                    href={`https://www.openstreetmap.org/?mlat=${it.lat}&mlon=${it.lon}#map=16/${it.lat}/${it.lon}`}
                  >
                    {ru ? 'Карта' : 'Map'}
                  </a>
                )}
                <button type="button" className="ms-btn-ghost" onClick={() => showPlaces(it.device_id)}>
                  {ru ? 'Места' : 'Places'}
                </button>
                <button type="button" className="ms-btn-secondary" onClick={() => find(it.device_id)}>
                  {ru ? 'Найти' : 'Find'}
                </button>
              </div>
            </li>
          ))}
        </ul>
        {places && (
          <div className="pt-2 border-t border-[var(--border-hairline)] text-xs text-[var(--text-secondary)] space-y-1">
            <div className="text-[var(--text-primary)]">
              {ru ? 'Частые места' : 'Frequent places'} ({places.items.length})
            </div>
            {places.items.slice(0, 20).map((p) => (
              <div key={p.cell}>
                {Number(p.lat).toFixed(2)}, {Number(p.lon).toFixed(2)} — {ru ? `был ${p.visits} раз` : `visited ${p.visits} times`}
              </div>
            ))}
          </div>
        )}
      </section>

      {cfg && (
        <section className="ms-card p-4 sm:p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'История маршрутов' : 'Route history'}</h2>
          <div className="flex flex-wrap items-center gap-3 text-xs text-[var(--text-primary)]">
            <div className="flex items-center gap-2">
              <span>{ru ? 'Хранить' : 'Keep'}</span>
              <StyledSelect
                compact
                ariaLabel={ru ? 'Хранить историю маршрутов' : 'Keep route history'}
                value={cfg.history}
                onChange={(v) => saveCfg({ history: v })}
                options={[
                  { value: 'off', label: ru ? 'не хранить' : 'do not keep' },
                  { value: 'week', label: ru ? 'неделю' : 'a week' },
                  { value: 'month', label: ru ? 'месяц' : 'a month' },
                ]}
              />
            </div>
            <label className="flex items-center gap-2">
              {ru ? 'Точки не дольше (часов)' : 'Keep points for (hours)'}
              <input
                type="number"
                min={1}
                max={168}
                className="ms-input w-24"
                defaultValue={cfg.retention_hours}
                onBlur={(e) => saveCfg({ retention_hours: Number(e.target.value) })}
              />
            </label>
          </div>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru
              ? 'Подробный маршрут хранится только в этот срок; дольше остаются лишь обобщённые места («был N раз»).'
              : 'The detailed route is kept only for this period; after that only summarized places remain ("visited N times").'}
          </p>
        </section>
      )}
    </div>
  );
};

// ------------------------------------------------------------------ Мой ПК

type PcTab = 'tweaks' | 'health' | 'startup' | 'cleanup' | 'disk' | 'drivers';

const TESTID_TO_TAB: Record<string, PcTab> = {
  'pc-sets': 'tweaks',
  'pc-tweaks': 'tweaks',
  'pc-history': 'tweaks',
  'pc-health': 'health',
  'pc-startup': 'startup',
  'pc-cleanup': 'cleanup',
  'pc-disk': 'disk',
  'pc-drivers': 'drivers',
};

const PcPanel: React.FC<{ onNotify: (m: string) => void; lang: Lang }> = ({ onNotify, lang }) => {
  const ru = lang !== 'en';
  // На телефоне вместо разбора дисков Windows — экран Android «Рекомендации по месту».
  const advisorBridge = (window as unknown as { __dppMedia?: { openStorageAdvisor?: (theme: string) => void } }).__dppMedia;
  const advisor = advisorBridge?.openStorageAdvisor ? () => advisorBridge.openStorageAdvisor!(themeColors()) : null;
  const [status, setStatus] = useState<any>(null);
  const [catalog, setCatalog] = useState<any>(null);
  const [journal, setJournal] = useState<any[]>([]);
  const [profile, setProfile] = useState<any>(null);
  const [reverted, setReverted] = useState<any[]>([]);
  const [drives, setDrives] = useState<any[]>([]);
  const [error, setError] = useState('');
  const [adultOnly, setAdultOnly] = useState(false);

  const [pcTab, setPcTab] = useState<PcTab>('tweaks');
  const [healthSummary, setHealthSummary] = useState<{ findings: number; bad: number; totalEvents: number } | null>(null);
  const [cleanupSummary, setCleanupSummary] = useState<{ bytes: number; items: number } | null>(null);
  const [startupSummary, setStartupSummary] = useState<{ total: number; canDisable: number } | null>(null);
  const [driversSummary, setDriversSummary] = useState<{ updates: number; problems: number } | null>(null);

  const load = useCallback(() => {
    nodeApi('/api/syshelp/status')
      .then((s) => {
        setStatus(s);
        setError('');
        setAdultOnly(false);
      })
      .catch((e) => {
        if (e instanceof ApiError && e.status === 403) setAdultOnly(true);
        else setError(errText(e, 'load'));
      });
    nodeApi('/api/syshelp/catalog').then(setCatalog).catch(() => {});
    nodeApi('/api/syshelp/journal').then((j) => setJournal(j.items || [])).catch(() => {});
    // Только чтение: не вернула ли Windows что-то из применённого.
    nodeApi('/api/syshelp/recheck').then((r) => setReverted(r?.reverted || [])).catch(() => {});
    if (!advisor) {
      nodeApi('/api/pc/drives')
        .then((d: any) => setDrives(Array.isArray(d) ? d : []))
        .catch(() => {});
    }
  }, [advisor]);
  useEffect(load, [load]);

  // Паспорт читается несколько секунд, поэтому отдельно от остального: экран его не ждёт.
  const loadProfile = useCallback((refresh?: boolean) => {
    if (refresh) setProfile(null);
    nodeApi(refresh ? '/api/syshelp/profile?refresh=1' : '/api/syshelp/profile')
      .then(setProfile)
      .catch(() => setProfile({}));
  }, []);
  useEffect(() => loadProfile(), [loadProfile]);

  const showTweaks = Boolean(catalog && catalog.system_changes_available);
  useEffect(() => {
    if (catalog && !catalog.system_changes_available && !advisor && pcTab === 'tweaks') {
      setPcTab('health');
    }
  }, [catalog, advisor, pcTab]);

  if (adultOnly)
    return (
      <section className="ms-card p-5 space-y-2" data-testid="pc-adult-only">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Доступно взрослому' : 'Available to an adult'}</h2>
        <p className="text-xs text-[var(--text-secondary)]">
          {ru
            ? 'Настройки компьютера меняет только взрослый. Если нужна помощь с этим ПК, попросите взрослого члена семьи.'
            : 'Only an adult can change computer settings. If this PC needs help, ask an adult family member.'}
        </p>
      </section>
    );

  // Первая загрузка не удалась: показываем только сообщение.
  if (error && !status)
    return (
      <section className="ms-card p-5 space-y-2">
        <SoftNotice>{error}</SoftNotice>
        <button type="button" className="ms-btn-secondary" onClick={load}>
          {ru ? 'Попробовать снова' : 'Try again'}
        </button>
      </section>
    );

  const p = status?.power;
  const viewOnly: string = (ru ? profile?.view_only?.reason : profile?.view_only?.reason_en) || '';
  const passportText: string = (ru ? profile?.passport?.summary : profile?.passport?.summary_en) || '';
  const totalFree = drives.reduce((n, d) => n + (Number(d.free) || 0), 0);
  const totalDisk = drives.reduce((n, d) => n + (Number(d.total) || 0), 0);
  const usedPct = totalDisk > 0 ? Math.min(100, Math.round(((totalDisk - totalFree) / totalDisk) * 100)) : 0;

  const openSection = (testId: string) => {
    const target = TESTID_TO_TAB[testId];
    if (target) setPcTab(target);
  };

  const allTabs: { id: PcTab; label: string; badge?: string; warn?: boolean; show: boolean }[] = [
    {
      id: 'tweaks',
      label: ru ? 'Оптимизация Windows' : 'Windows tuning',
      badge: reverted.length > 0 ? String(reverted.length) : status?.tweaks_applied > 0 ? String(status.tweaks_applied) : undefined,
      warn: reverted.length > 0,
      show: showTweaks,
    },
    {
      id: 'health',
      label: ru ? 'Здоровье системы' : 'System health',
      badge: healthSummary && healthSummary.findings > 0 ? String(healthSummary.findings) : undefined,
      warn: Boolean(healthSummary && healthSummary.bad > 0),
      show: !advisor,
    },
    {
      id: 'startup',
      label: ru ? 'Автозагрузка и службы' : 'Startup & services',
      badge: startupSummary ? String(startupSummary.total) : undefined,
      show: !advisor,
    },
    {
      id: 'cleanup',
      label: ru ? 'Безопасная очистка' : 'Safe cleanup',
      badge: cleanupSummary && cleanupSummary.bytes > 0 ? fmtSize(cleanupSummary.bytes, ru) : undefined,
      show: !advisor,
    },
    {
      id: 'disk',
      label: ru ? 'Анализ диска' : 'Disk analysis',
      badge: drives.length > 0 ? `${usedPct}%` : undefined,
      warn: usedPct >= 90,
      show: !advisor,
    },
    {
      id: 'drivers',
      label: ru ? 'Драйверы' : 'Drivers',
      badge:
        driversSummary && (driversSummary.updates + driversSummary.problems > 0)
          ? String(driversSummary.updates + driversSummary.problems)
          : undefined,
      warn: Boolean(driversSummary && driversSummary.problems > 0),
      show: !advisor,
    },
  ];
  const tabItems = allTabs.filter((t) => t.show);

  const hasAttention =
    reverted.length > 0 ||
    (healthSummary && healthSummary.findings > 0) ||
    (cleanupSummary && cleanupSummary.bytes > 0) ||
    (driversSummary && (driversSummary.updates > 0 || driversSummary.problems > 0));

  return (
    <div className="space-y-4">
      {error && status && (
        <div className="flex flex-wrap items-start gap-2" data-testid="pc-refresh-error">
          <SoftNotice className="flex-1 min-w-0">{error}</SoftNotice>
          <button type="button" className="ms-btn-secondary text-xs" onClick={load}>
            {ru ? 'Обновить' : 'Refresh'}
          </button>
        </div>
      )}

      {/* Единое сообщение «только показ» для компьютера организации (не дублируется в дочерних блоках) */}
      {viewOnly && (
        <SoftNotice kind="warn" testId="pc-org-view-only">
          <b className="text-[var(--text-primary)]">{ru ? 'Только показ.' : 'View only.'}</b> {viewOnly}
        </SoftNotice>
      )}

      {/* На телефоне (Android) показываем отдельный лаконичный макет без блоков и терминов Windows */}
      {advisor ? (
        <section className="ms-card p-4 sm:p-5 space-y-2" data-testid="phone-status">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Состояние телефона' : 'Phone status'}</h2>
          <div className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Питание' : 'Power'}:{' '}
            {p?.source === 'battery'
              ? ru ? `батарея ${p.percent ?? '?'}%` : `battery ${p.percent ?? '?'}%`
              : p?.source === 'ac'
                ? ru ? 'заряжается' : 'charging'
                : ru ? 'неизвестно' : 'unknown'}
            {p?.health_percent != null && ` · ${ru ? 'ёмкость' : 'capacity'} ${Math.round(p.health_percent)}%`}
            {p?.worn && (ru ? ' · батарея изношена' : ' · battery is worn')}
            {p?.own_estimate_min != null && ` · ~${Math.round(p.own_estimate_min)} ${ru ? 'мин' : 'min'}`}
          </div>
        </section>
      ) : (
      /* Верхняя сводка: паспорт, диски, что требует внимания — строго по реальным данным */
      <section className="ms-card p-4 sm:p-5 space-y-3" data-testid="pc-summary">
        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          {/* Карточка 1: Компьютер и питание */}
          <div className="rounded-lg bg-[var(--bg-subtle)]/60 border border-[var(--border-hairline)] p-3 space-y-1 min-w-0">
            <div className="text-[11px] font-medium uppercase tracking-wide text-[var(--text-muted)]">
              {ru ? 'Компьютер' : 'Computer'}
            </div>
            <div className="text-xs font-semibold text-[var(--text-primary)] break-words" data-testid="pc-passport">
              {passportText || (profile === null ? (ru ? 'Определяю…' : 'Detecting…') : ru ? 'Данные Windows' : 'Windows PC')}
            </div>
            {status && (
              <div className="text-[11px] text-[var(--text-secondary)]">
                {ru ? 'Питание' : 'Power'}:{' '}
                {p?.source === 'battery'
                  ? ru ? `батарея ${p.percent ?? '?'}%` : `battery ${p.percent ?? '?'}%`
                  : p?.source === 'ac'
                    ? ru ? 'от сети' : 'AC power'
                    : ru ? 'неизвестно' : 'unknown'}
                {p?.health_percent != null && ` · ${ru ? 'ёмкость' : 'capacity'} ${Math.round(p.health_percent)}%`}
                {p?.worn && (ru ? ' · батарея изношена' : ' · battery is worn')}
                {p?.own_estimate_min != null && ` · ~${Math.round(p.own_estimate_min)} ${ru ? 'мин' : 'min'}`}
                {!status.system_changes_available && (ru ? ' · изменения только на Windows' : ' · changes on Windows only')}
              </div>
            )}
          </div>

          {/* Карточка 2: Место на диске */}
          <div className="rounded-lg bg-[var(--bg-subtle)]/60 border border-[var(--border-hairline)] p-3 space-y-1.5 min-w-0">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] font-medium uppercase tracking-wide text-[var(--text-muted)]">
                {ru ? 'Место на диске' : 'Disk space'}
              </span>
              {drives.length > 0 && (
                <span className="text-[11px] font-semibold tabular-nums text-[var(--text-primary)]">{usedPct}%</span>
              )}
            </div>
            {drives.length > 0 ? (
              <>
                <div className="h-2 rounded-full bg-[var(--bg-surface)] overflow-hidden">
                  <div
                    className={`h-full rounded-full ${usedPct >= 90 ? 'bg-[var(--status-warn)]' : 'bg-[var(--accent)]'}`}
                    style={{ width: `${usedPct}%` }}
                  />
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] tabular-nums">
                  {ru ? 'Свободно' : 'Free'}: <b className="text-[var(--text-primary)]">{fmtSize(totalFree, ru)}</b> {ru ? 'из' : 'of'} {fmtSize(totalDisk, ru)}
                  {drives.length > 1 && ` · ${drives.length} ${ru ? 'диска' : 'drives'}`}
                </div>
              </>
            ) : (
              <div className="text-xs text-[var(--text-secondary)]">
                {advisor
                  ? ru ? 'Управляется в настройках памяти Android' : 'Managed in Android storage advice'
                  : ru ? 'Откройте «Анализ диска» для проверки' : 'Open Disk analysis to inspect'}
              </div>
            )}
          </div>

          {/* Карточка 3: Требует внимания */}
          <div className="rounded-lg bg-[var(--bg-subtle)]/60 border border-[var(--border-hairline)] p-3 space-y-1.5 min-w-0">
            <div className="text-[11px] font-medium uppercase tracking-wide text-[var(--text-muted)]">
              {ru ? 'Требует внимания' : 'Needs attention'}
            </div>
            {hasAttention ? (
              <div className="flex flex-wrap gap-1.5">
                {reverted.length > 0 && (
                  <button type="button" onClick={() => setPcTab('tweaks')} className="rounded-md bg-[var(--status-warn-soft)] text-[var(--status-warn)] px-2 py-0.5 text-[11px] font-medium">
                    {ru ? `Вернулось: ${reverted.length}` : `Turned back: ${reverted.length}`}
                  </button>
                )}
                {healthSummary && healthSummary.findings > 0 && (
                  <button type="button" onClick={() => setPcTab('health')} className="rounded-md bg-[var(--status-warn-soft)] text-[var(--status-warn)] px-2 py-0.5 text-[11px] font-medium">
                    {ru ? `Событий: ${healthSummary.totalEvents}` : `Events: ${healthSummary.totalEvents}`}
                  </button>
                )}
                {cleanupSummary && cleanupSummary.bytes > 0 && (
                  <button type="button" onClick={() => setPcTab('cleanup')} className="rounded-md bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-primary)] px-2 py-0.5 text-[11px] font-medium tabular-nums">
                    {ru ? `Можно очистить: ${fmtSize(cleanupSummary.bytes, ru)}` : `Cleanup: ${fmtSize(cleanupSummary.bytes, ru)}`}
                  </button>
                )}
                {driversSummary && (driversSummary.updates > 0 || driversSummary.problems > 0) && (
                  <button type="button" onClick={() => setPcTab('drivers')} className="rounded-md bg-[var(--status-warn-soft)] text-[var(--status-warn)] px-2 py-0.5 text-[11px] font-medium">
                    {ru
                      ? `Драйверы: ${driversSummary.updates + driversSummary.problems}`
                      : `Drivers: ${driversSummary.updates + driversSummary.problems}`}
                  </button>
                )}
              </div>
            ) : (
              <div className="text-xs text-[var(--text-secondary)]">
                {status
                  ? ru
                    ? `Применено твиков: ${status.tweaks_applied}. Проверки запускаются по кнопке внутри вкладок.`
                    : `Tweaks applied: ${status.tweaks_applied}. Checks run on demand inside tabs.`
                  : '—'}
              </div>
            )}
          </div>
        </div>

        {showTweaks && (
          <ElevatedStrip
            elevated={catalog?.elevated ?? status?.elevated}
            helper={status?.helper}
            canStart={status?.helper_can_start}
            viewOnly={!!profile?.view_only}
            lang={lang}
            onChanged={load}
          />
        )}
      </section>
      )}

      {advisor ? (
        <section className="ms-card p-4 sm:p-5 space-y-2.5 text-xs" data-testid="phone-storage">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Память и место' : 'Storage & space'}</h2>
          <p className="text-[var(--text-secondary)] leading-relaxed">
            {ru
              ? 'Отчёт о занятом месте, давно не открывавшиеся приложения и дубли — с советами, что сделать, и переходом к приложению в настройках. Сама программа ничего не удаляет.'
              : 'Storage report, unused apps and duplicates, with advice and a jump to the app in system settings. Nothing is deleted by itself.'}
          </p>
          <button type="button" className="ms-btn-primary w-full sm:w-auto" onClick={() => advisor()}>
            {ru ? 'Открыть рекомендации по месту' : 'Open storage advice'}
          </button>
        </section>
      ) : (
        <>
          {/* Навигация по подразделам «Мой ПК» */}
          <div
            role="tablist"
            aria-label={ru ? 'Разделы обслуживания ПК' : 'PC maintenance sections'}
            className="ms-pc-tabs ms-scroll-wrap flex items-center gap-1.5 overflow-x-auto pb-1"
          >
            {tabItems.map((t) => {
              const active = pcTab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  data-testid={`pc-tab-${t.id}`}
                  onClick={() => setPcTab(t.id)}
                  className={`shrink-0 inline-flex items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium transition-colors border ${
                    active
                      ? 'bg-[var(--accent)] text-[var(--accent-ink)] border-[var(--accent)]'
                      : 'bg-[var(--bg-surface)] text-[var(--text-secondary)] border-[var(--border-hairline)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
                  }`}
                >
                  <span className="whitespace-nowrap">{t.label}</span>
                  {t.badge && (
                    <span
                      className={`rounded-md px-1.5 py-0.5 text-[10px] font-semibold tabular-nums ${
                        active
                          ? 'bg-black/15 text-current'
                          : t.warn
                            ? 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]'
                            : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {t.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </div>

          {showTweaks && (
          <div hidden={pcTab !== 'tweaks'}>
            <PcCareTweaks
              lang={lang}
              catalog={catalog}
              status={status}
              journal={journal}
              reload={load}
              onNotify={onNotify}
              profile={profile}
              reverted={reverted}
              reloadProfile={loadProfile}
              onOpenSection={openSection}
              hideViewOnlyNotice={Boolean(viewOnly)}
              hidePassport
            />
          </div>
          )}
          <div hidden={pcTab !== 'health'}>
            <PcHealth lang={lang} onSummary={setHealthSummary} />
          </div>
          <div hidden={pcTab !== 'startup'}>
            <PcStartup
              lang={lang}
              journal={journal}
              reload={load}
              viewOnly={viewOnly}
              hideViewOnlyNotice={Boolean(viewOnly)}
              onSummary={setStartupSummary}
            />
          </div>
          <div hidden={pcTab !== 'cleanup'}>
            <PcCleanup
              lang={lang}
              viewOnly={viewOnly}
              hideViewOnlyNotice={Boolean(viewOnly)}
              onSummary={setCleanupSummary}
            />
          </div>
          <div hidden={pcTab !== 'disk'}>
            <PcDisk ru={ru} onError={(e) => notifyError(e as any, 'scan')} onDrivesLoaded={setDrives} />
          </div>
          <div hidden={pcTab !== 'drivers'}>
            <PcDrivers ru={ru} onError={(e) => notifyError(e as any, 'load')} onSummary={setDriversSummary} />
          </div>
        </>
      )}
    </div>
  );
};

export const DevicesSection: React.FC<Props> = ({ settings, onNotify }) => {
  const ru = settings.lang !== 'en';
  const [tab, setTab] = useState<'location' | 'pc'>('location');
  const isPhone = typeof window !== 'undefined' && typeof (window as unknown as { __dppMedia?: { openStorageAdvisor?: () => void } }).__dppMedia?.openStorageAdvisor === 'function';
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {isPhone
              ? ru ? 'Положение и телефон' : 'Location and phone'
              : ru ? 'Положение и мой ПК' : 'Location and my PC'}
          </h1>
          <p className="text-sm text-[var(--text-secondary)]">
            {isPhone
              ? ru ? 'Устройства семьи, заряд и место на телефоне.' : 'Family devices, battery and phone storage.'
              : ru ? 'Где устройства семьи и помощь с компьютером на Windows.' : 'Where your family devices are, and help with a Windows computer.'}
          </p>
        </div>
        <div className="inline-flex rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-1 gap-1">
          <button
            type="button"
            className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition-colors ${
              tab === 'location'
                ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
            }`}
            onClick={() => setTab('location')}
          >
            {ru ? 'Положение' : 'Location'}
          </button>
          <button
            type="button"
            className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition-colors ${
              tab === 'pc'
                ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
            }`}
            onClick={() => setTab('pc')}
          >
            {isPhone ? (ru ? 'Телефон' : 'Phone') : ru ? 'Мой ПК' : 'My PC'}
          </button>
        </div>
      </div>
      {tab === 'location' ? <LocationPanel onNotify={onNotify} lang={settings.lang} /> : <PcPanel onNotify={onNotify} lang={settings.lang} />}
    </div>
  );
};
