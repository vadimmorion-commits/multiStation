import React, { useCallback, useEffect, useState } from 'react';
import { AppSettings } from '../types';
import { nodeApi, ApiError } from '../api';
import type { Lang } from '../types';
import { errorText, ErrorContext } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';
import { notifyError } from '../lib/notify';
import { BatteryConfirm, ElevatedStrip, PcCareTweaks, isBatteryConflict } from './PcCareTweaks';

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
            : ru ? 'Передача положения выключена' : 'Location sharing turned off'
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
            : 'Could not determine the location. Allow location access in the browser'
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
    <div className="space-y-5">
      {error && <SoftNotice>{error}</SoftNotice>}
      {share && (
        <section className="ms-card p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Это устройство' : 'This device'}</h2>
          <p className="text-xs text-[var(--text-secondary)]">
            {ru ? 'Передача положения: ' : 'Location sharing: '}
            <b>{share.enabled ? (ru ? 'включена' : 'on') : ru ? 'выключена' : 'off'}</b>.{' '}
            {ru ? 'Видят только члены семьи. Нужно включённое шифрование TLS между устройствами' : 'Only family members can see it. TLS between nodes is required'}
            {share.tls_enabled ? (ru ? ' (включён)' : ' (enabled)') : ru ? ' (сейчас выключен)' : ' (currently off)'}.
          </p>
          <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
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

      <section className="ms-card p-5 space-y-3">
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
        <section className="ms-card p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'История маршрутов' : 'Route history'}</h2>
          <div className="flex flex-wrap items-center gap-3 text-xs text-[var(--text-primary)]">
            <label className="flex items-center gap-2">
              {ru ? 'Хранить' : 'Keep'}
              <select className="ms-input" value={cfg.history} onChange={(e) => saveCfg({ history: e.target.value })}>
                <option value="off">{ru ? 'не хранить' : 'do not keep'}</option>
                <option value="week">{ru ? 'неделю' : 'a week'}</option>
                <option value="month">{ru ? 'месяц' : 'a month'}</option>
              </select>
            </label>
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

const PcPanel: React.FC<{ onNotify: (m: string) => void; lang: Lang }> = ({ onNotify, lang }) => {
  const ru = lang !== 'en';
  const [status, setStatus] = useState<any>(null);
  const [catalog, setCatalog] = useState<any>(null);
  const [journal, setJournal] = useState<any[]>([]);
  const [drivers, setDrivers] = useState<any[] | null>(null);
  const [disk, setDisk] = useState<any>(null);
  const [changes, setChanges] = useState<any>(null);
  const [period, setPeriod] = useState('week');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [adultOnly, setAdultOnly] = useState(false);
  const [snapAsk, setSnapAsk] = useState<'snap' | 'scan' | null>(null);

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
  }, []);
  useEffect(load, [load]);

  const scan = async (confirmBattery = false) => {
    setBusy(true);
    try {
      setDisk(await nodeApi('/api/syshelp/disk/scan', 'POST', confirmBattery ? { force: true } : {}));
      setSnapAsk(null);
    } catch (e) {
      if (!confirmBattery && isBatteryConflict(e)) setSnapAsk('scan');
      else {
        setSnapAsk(null);
        notifyError(e, 'scan');
      }
    } finally {
      setBusy(false);
    }
  };
  /** Снимок размеров; если компьютер на батарее, спрашиваем подтверждение внутри приложения. */
  const snapshot = async (confirmBattery = false) => {
    setBusy(true);
    try {
      await nodeApi('/api/syshelp/disk/snapshot', 'POST', confirmBattery ? { force: true } : {});
      setSnapAsk(null);
      onNotify(ru ? 'Снимок размеров сохранён' : 'Size snapshot saved');
      load();
    } catch (e) {
      if (!confirmBattery && isBatteryConflict(e)) setSnapAsk('snap');
      else {
        setSnapAsk(null);
        notifyError(e, 'generic');
      }
    } finally {
      setBusy(false);
    }
  };
  const loadChanges = (p: string) => {
    setPeriod(p);
    nodeApi(`/api/syshelp/disk/changes?period=${p}&root=`)
      .then(setChanges)
      .catch((e) => {
        setChanges(null);
        notifyError(e, 'load');
      });
  };
  const loadDrivers = () =>
    nodeApi('/api/syshelp/drivers')
      .then((r) => setDrivers(r.items || []))
      .catch((e) => notifyError(e, 'load'));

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

  // Первая загрузка не удалась: показываем только сообщение. Если панель уже была на экране, единичный сбой
  // обновления не должен её размонтировать (иначе пропадают результаты твиков и «Откатить всю сессию»).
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
  const showTweaks = catalog && catalog.system_changes_available;
  return (
    <div className="space-y-5">
      {error && status && (
        <div className="flex flex-wrap items-start gap-2" data-testid="pc-refresh-error">
          <SoftNotice className="flex-1 min-w-0">{error}</SoftNotice>
          <button type="button" className="ms-btn-secondary text-xs" onClick={load}>
            {ru ? 'Обновить' : 'Refresh'}
          </button>
        </div>
      )}
      {showTweaks && <ElevatedStrip elevated={catalog?.elevated ?? status?.elevated} lang={lang} />}
      {status && (
        <section className="ms-card p-5 space-y-1 text-xs text-[var(--text-secondary)]">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Состояние компьютера' : 'Computer status'}</h2>
          <div>
            {ru ? 'Питание:' : 'Power:'}{' '}
            {p?.source === 'battery'
              ? ru ? `батарея ${p.percent ?? '?'}%` : `battery ${p.percent ?? '?'}%`
              : p?.source === 'ac'
                ? ru ? 'от сети' : 'on AC power'
                : ru ? 'неизвестно' : 'unknown'}
            {p?.health_percent != null &&
              (ru ? ` · износ: ёмкость ${Math.round(p.health_percent)}% от новой` : ` · wear: capacity is ${Math.round(p.health_percent)}% of new`)}
            {p?.worn && (ru ? ' · батарея изношена' : ' · battery is worn')}
            {p?.own_estimate_min != null &&
              (ru ? ` · по замеру хватит ~${Math.round(p.own_estimate_min)} мин` : ` · measured to last ~${Math.round(p.own_estimate_min)} min`)}
          </div>
          <div>
            {ru ? 'Применено твиков' : 'Tweaks applied'}: {status.tweaks_applied} · {ru ? 'снимков диска' : 'disk snapshots'}: {status.snapshots}
            {!status.system_changes_available && (ru ? ' · изменения системы доступны только в Windows' : ' · system changes are available on Windows only')}
          </div>
        </section>
      )}

      {showTweaks && (
        <PcCareTweaks lang={lang} catalog={catalog} status={status} journal={journal} reload={load} onNotify={onNotify} />
      )}

      <section className="ms-card p-5 space-y-3">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">
          {ru ? 'Диск: большие файлы и рост по времени' : 'Disk: large files and growth over time'}
        </h2>
        <div className="flex flex-wrap gap-2">
          <button type="button" className="ms-btn-primary" disabled={busy} onClick={() => scan()}>
            {ru ? 'Найти большие файлы' : 'Find large files'}
          </button>
          <button type="button" className="ms-btn-secondary" disabled={busy} onClick={() => snapshot()}>
            {ru ? 'Сохранить снимок размеров' : 'Save a size snapshot'}
          </button>
          <button type="button" className="ms-btn-ghost" onClick={() => loadChanges('week')}>
            {ru ? 'Что изменилось за неделю' : 'What changed this week'}
          </button>
          <button type="button" className="ms-btn-ghost" onClick={() => loadChanges('month')}>
            {ru ? 'за месяц' : 'this month'}
          </button>
        </div>
        {snapAsk && (
          <BatteryConfirm
            lang={lang}
            busy={busy}
            onContinue={() => (snapAsk === 'scan' ? scan(true) : snapshot(true))}
            onCancel={() => setSnapAsk(null)}
          />
        )}
        <p className="text-xs text-[var(--text-secondary)]">
          {ru ? 'Только анализ: ничего не удаляется и не переносится.' : 'Analysis only: nothing is deleted or moved.'}
        </p>
        {disk && (
          <div className="text-xs space-y-1">
            <div className="text-[var(--text-primary)]">
              {ru ? 'Просмотрено файлов' : 'Files scanned'}: {disk.files} ({disk.root})
            </div>
            {(disk.largest || []).slice(0, 15).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">{f.path}</span>
                <span className="shrink-0">{fmtSize(f.size, ru)}</span>
              </div>
            ))}
            {(disk.duplicates || []).length > 0 && (
              <div className="pt-2 text-[var(--text-primary)]">
                {ru ? 'Дубли' : 'Duplicates'}: {disk.duplicates.length} {ru ? 'групп, можно освободить' : 'groups, can free'}{' '}
                {fmtSize(disk.duplicates.reduce((a: number, g: any) => a + g.wasted, 0), ru)}
              </div>
            )}
          </div>
        )}
        {changes && (
          <div className="text-xs space-y-1">
            <div className="text-[var(--text-primary)]">
              {ru
                ? `За ${period === 'week' ? 'неделю' : 'месяц'}: новых ${changes.new.length}, выросло ${changes.grown.length}, удалено ${changes.removed_count}`
                : `Over the last ${period === 'week' ? 'week' : 'month'}: ${changes.new.length} new, ${changes.grown.length} grew, ${changes.removed_count} removed`}
            </div>
            {changes.grown.slice(0, 10).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">{f.path}</span>
                <span className="shrink-0">+{fmtSize(f.delta, ru)}</span>
              </div>
            ))}
            {changes.new.slice(0, 10).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">{ru ? 'новый' : 'new'}: {f.path}</span>
                <span className="shrink-0">{fmtSize(f.size, ru)}</span>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="ms-card p-5 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Драйверы' : 'Drivers'}</h2>
          <button type="button" className="ms-btn-secondary" onClick={loadDrivers}>
            {ru ? 'Проверить устройства' : 'Check devices'}
          </button>
        </div>
        {drivers && drivers.length === 0 && (
          <p className="text-xs text-[var(--text-secondary)]">{ru ? 'Проблемных устройств нет.' : 'No problem devices.'}</p>
        )}
        {drivers?.map((d) => (
          <div key={d.instance_id} className="text-xs text-[var(--text-secondary)]">
            <b className="text-[var(--text-primary)]">{d.device}</b> — {d.recommendation}
          </div>
        ))}
        <p className="text-xs text-[var(--text-secondary)]">
          {ru ? 'Только рекомендации: драйверы не ставятся автоматически.' : 'Recommendations only: drivers are never installed automatically.'}
        </p>
      </section>

    </div>
  );
};

export const DevicesSection: React.FC<Props> = ({ settings, onNotify }) => {
  const ru = settings.lang !== 'en';
  const [tab, setTab] = useState<'location' | 'pc'>('location');
  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">{ru ? 'Положение и мой ПК' : 'Location and my PC'}</h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {ru ? 'Где устройства семьи и помощь с компьютером на Windows.' : 'Where your family devices are, and help with a Windows computer.'}
        </p>
      </div>
      <div className="flex gap-2">
        <button type="button" className={tab === 'location' ? 'ms-btn-primary' : 'ms-btn-secondary'} onClick={() => setTab('location')}>
          {ru ? 'Положение' : 'Location'}
        </button>
        <button type="button" className={tab === 'pc' ? 'ms-btn-primary' : 'ms-btn-secondary'} onClick={() => setTab('pc')}>
          {ru ? 'Мой ПК' : 'My PC'}
        </button>
      </div>
      {tab === 'location' ? <LocationPanel onNotify={onNotify} lang={settings.lang} /> : <PcPanel onNotify={onNotify} lang={settings.lang} />}
    </div>
  );
};
