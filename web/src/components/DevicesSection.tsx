import React, { useCallback, useEffect, useState } from 'react';
import { AppSettings } from '../types';
import { nodeApi } from '../api';

interface Props {
  settings: AppSettings;
  onNotify: (msg: string) => void;
}

const fmtSize = (n: number) => {
  const u = ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v.toFixed(v >= 10 || i === 0 ? 0 : 1)} ${u[i]}`;
};
const fmtAge = (secs?: number | null) => {
  if (secs == null) return '—';
  if (secs < 90) return 'только что';
  if (secs < 5400) return `${Math.round(secs / 60)} мин назад`;
  if (secs < 129600) return `${Math.round(secs / 3600)} ч назад`;
  return `${Math.round(secs / 86400)} дн назад`;
};
const errText = (e: any) => String((e && e.message) || e);

// ---------------------------------------------------------------- Положение

const LocationPanel: React.FC<{ onNotify: (m: string) => void }> = ({ onNotify }) => {
  const [share, setShare] = useState<any>(null);
  const [items, setItems] = useState<any[]>([]);
  const [cfg, setCfg] = useState<any>(null);
  const [error, setError] = useState('');
  const [consent, setConsent] = useState(false);
  const [places, setPlaces] = useState<{ id: string; items: any[] } | null>(null);

  const load = useCallback(() => {
    nodeApi('/api/location/share').then(setShare).catch((e) => setError(errText(e)));
    nodeApi('/api/location/settings').then(setCfg).catch(() => {});
    nodeApi('/api/location')
      .then((r) => {
        setItems(r.items || []);
        setError('');
      })
      .catch((e) => setError(errText(e)));
  }, []);
  useEffect(load, [load]);

  const setSharing = (enabled: boolean) =>
    nodeApi('/api/location/share', 'POST', {
      enabled,
      consent: share?.role !== 'child' && consent,
      guardian_consent: share?.role === 'child' && consent,
    })
      .then(() => {
        onNotify(enabled ? 'Передача положения включена' : 'Передача положения выключена');
        load();
      })
      .catch((e) => onNotify(errText(e)));

  const report = () => {
    if (!navigator.geolocation) return onNotify('Браузер не даёт определить положение');
    navigator.geolocation.getCurrentPosition(
      (p) =>
        nodeApi('/api/location/report', 'POST', {
          lat: p.coords.latitude,
          lon: p.coords.longitude,
          accuracy_m: p.coords.accuracy,
        })
          .then(() => {
            onNotify('Положение отправлено');
            load();
          })
          .catch((e) => onNotify(errText(e))),
      () => onNotify('Не удалось определить положение'),
    );
  };

  const find = (id: string) =>
    nodeApi('/api/location/find', 'POST', { device_id: id })
      .then(() => {
        onNotify('Запрос «найти устройство» отправлен');
        load();
      })
      .catch((e) => onNotify(errText(e)));

  const showPlaces = (id: string) =>
    nodeApi(`/api/location/places?device_id=${encodeURIComponent(id)}`)
      .then((r) => setPlaces({ id, items: r.items || [] }))
      .catch((e) => onNotify(errText(e)));

  const saveCfg = (patch: any) =>
    nodeApi('/api/location/settings', 'PUT', patch)
      .then((r) => {
        setCfg(r);
        onNotify('Сохранено');
      })
      .catch((e) => onNotify(errText(e)));

  return (
    <div className="space-y-5">
      {error && <p className="text-xs text-red-400">{error}</p>}
      {share && (
        <section className="ms-card p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">Это устройство</h2>
          <p className="text-xs text-[var(--text-secondary)]">
            Передача положения: <b>{share.enabled ? 'включена' : 'выключена'}</b>. Видят только члены семьи. Нужен
            включённый TLS между узлами{share.tls_enabled ? ' (включён)' : ' (сейчас выключен)'}.
          </p>
          <label className="flex items-center gap-2 text-xs text-[var(--text-primary)]">
            <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} />
            {share.role === 'child' ? 'Согласие родителя на передачу положения' : 'Я согласен(на) делиться положением'}
          </label>
          <div className="flex flex-wrap gap-2">
            <button type="button" className="ms-btn-primary" onClick={() => setSharing(!share.enabled)}>
              {share.enabled ? 'Выключить' : 'Включить'}
            </button>
            {share.enabled && (
              <button type="button" className="ms-btn-secondary" onClick={report}>
                Отправить положение сейчас
              </button>
            )}
          </div>
        </section>
      )}

      <section className="ms-card p-5 space-y-3">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">Устройства семьи</h2>
        {items.length === 0 && <p className="text-xs text-[var(--text-secondary)]">Пока никто не делится положением.</p>}
        <ul className="space-y-2">
          {items.map((it) => (
            <li key={it.device_id} className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <div className="min-w-0">
                <div className="text-[var(--text-primary)] font-medium truncate">{it.name}</div>
                <div className="text-[var(--text-secondary)]">
                  {it.lat != null && it.lon != null
                    ? `${Number(it.lat).toFixed(4)}, ${Number(it.lon).toFixed(4)} · ${fmtAge(it.age_secs)}`
                    : 'точка ещё не получена'}
                  {it.find_requested && ' · запрошен поиск'}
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
                    Карта
                  </a>
                )}
                <button type="button" className="ms-btn-ghost" onClick={() => showPlaces(it.device_id)}>
                  Места
                </button>
                <button type="button" className="ms-btn-secondary" onClick={() => find(it.device_id)}>
                  Найти
                </button>
              </div>
            </li>
          ))}
        </ul>
        {places && (
          <div className="pt-2 border-t border-[var(--border)] text-xs text-[var(--text-secondary)] space-y-1">
            <div className="text-[var(--text-primary)]">Частые места ({places.items.length})</div>
            {places.items.slice(0, 20).map((p) => (
              <div key={p.cell}>
                {Number(p.lat).toFixed(2)}, {Number(p.lon).toFixed(2)} — был {p.visits} раз
              </div>
            ))}
          </div>
        )}
      </section>

      {cfg && (
        <section className="ms-card p-5 space-y-3">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">История маршрутов</h2>
          <div className="flex flex-wrap items-center gap-3 text-xs text-[var(--text-primary)]">
            <label className="flex items-center gap-2">
              Хранить
              <select className="ms-input" value={cfg.history} onChange={(e) => saveCfg({ history: e.target.value })}>
                <option value="off">не хранить</option>
                <option value="week">неделю</option>
                <option value="month">месяц</option>
              </select>
            </label>
            <label className="flex items-center gap-2">
              Точки не дольше (часов)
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
            Подробный маршрут хранится только в этот срок; дольше остаются лишь обобщённые места («был N раз»).
          </p>
        </section>
      )}
    </div>
  );
};

// ------------------------------------------------------------------ Мой ПК

const RISK: Record<string, string> = { low: 'низкий', medium: 'средний', high: 'высокий' };

const PcPanel: React.FC<{ onNotify: (m: string) => void }> = ({ onNotify }) => {
  const [status, setStatus] = useState<any>(null);
  const [catalog, setCatalog] = useState<any>(null);
  const [journal, setJournal] = useState<any[]>([]);
  const [drivers, setDrivers] = useState<any[] | null>(null);
  const [disk, setDisk] = useState<any>(null);
  const [changes, setChanges] = useState<any>(null);
  const [period, setPeriod] = useState('week');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const load = useCallback(() => {
    nodeApi('/api/syshelp/status')
      .then((s) => {
        setStatus(s);
        setError('');
      })
      .catch((e) => setError(errText(e)));
    nodeApi('/api/syshelp/catalog').then(setCatalog).catch(() => {});
    nodeApi('/api/syshelp/journal').then((j) => setJournal(j.items || [])).catch(() => {});
  }, []);
  useEffect(load, [load]);

  /** Вызов с подтверждением риска батареи: на 409 спрашиваем и повторяем. */
  const guarded = async (path: string, body: any, okMsg: string) => {
    setBusy(true);
    try {
      try {
        await nodeApi(path, 'POST', body);
      } catch (e) {
        const msg = errText(e);
        if (!/батаре|battery/i.test(msg) || !window.confirm(`${msg}\n\nВсё равно продолжить?`)) throw e;
        await nodeApi(path, 'POST', { ...body, confirm_battery: true });
      }
      onNotify(okMsg);
      load();
    } catch (e) {
      onNotify(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const applied = new Set(
    journal.filter((j) => j.action === 'apply' && !j.rolled_back).map((j) => j.tweak_id as string),
  );

  const scan = () => {
    setBusy(true);
    nodeApi('/api/syshelp/disk/scan', 'POST', {})
      .then(setDisk)
      .catch((e) => onNotify(errText(e)))
      .finally(() => setBusy(false));
  };
  const snapshot = () =>
    guarded('/api/syshelp/disk/snapshot', {}, 'Снимок размеров сохранён');
  const loadChanges = (p: string) => {
    setPeriod(p);
    nodeApi(`/api/syshelp/disk/changes?period=${p}&root=`)
      .then(setChanges)
      .catch((e) => {
        setChanges(null);
        onNotify(errText(e));
      });
  };
  const loadDrivers = () =>
    nodeApi('/api/syshelp/drivers')
      .then((r) => setDrivers(r.items || []))
      .catch((e) => onNotify(errText(e)));

  if (error)
    return (
      <section className="ms-card p-5">
        <p className="text-xs text-red-400">{error}</p>
        <p className="text-xs text-[var(--text-secondary)] mt-2">Раздел доступен только взрослым устройствам.</p>
      </section>
    );

  const p = status?.power;
  return (
    <div className="space-y-5">
      {status && (
        <section className="ms-card p-5 space-y-1 text-xs text-[var(--text-secondary)]">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">Состояние компьютера</h2>
          <div>
            Питание:{' '}
            {p?.source === 'battery' ? `батарея ${p.percent ?? '?'}%` : p?.source === 'ac' ? 'от сети' : 'неизвестно'}
            {p?.health_percent != null && ` · износ: ёмкость ${Math.round(p.health_percent)}% от новой`}
            {p?.worn && ' · батарея изношена'}
            {p?.own_estimate_min != null && ` · по замеру хватит ~${Math.round(p.own_estimate_min)} мин`}
          </div>
          <div>
            Применено твиков: {status.tweaks_applied} · снимков диска: {status.snapshots}
            {!status.system_changes_available && ' · изменения системы доступны только в Windows'}
          </div>
        </section>
      )}

      {catalog && catalog.system_changes_available && (
        <section className="ms-card p-5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-[var(--text-primary)]">Оптимизация Windows</h2>
            <button
              type="button"
              className="ms-btn-secondary"
              disabled={busy}
              onClick={() => guarded('/api/syshelp/tweaks/package/apply', {}, 'Пакет для слабого ПК применён')}
            >
              Пакет для слабого ПК
            </button>
          </div>
          <p className="text-xs text-[var(--text-secondary)]">
            Каждое изменение можно откатить. Применяются только твики из этого списка.
          </p>
          <ul className="space-y-3">
            {catalog.tweaks.map((t: any) => (
              <li key={t.id} className="text-xs space-y-1">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-[var(--text-primary)] font-medium">
                    {t.title} <span className="text-[var(--text-secondary)]">· риск: {RISK[t.risk] || t.risk}</span>
                  </div>
                  {applied.has(t.id) ? (
                    <button
                      type="button"
                      className="ms-btn-secondary"
                      disabled={busy}
                      onClick={() => guarded('/api/syshelp/tweaks/rollback', { id: t.id }, 'Откат выполнен')}
                    >
                      Откатить
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="ms-btn-primary"
                      disabled={busy}
                      onClick={() => guarded('/api/syshelp/tweaks/apply', { id: t.id }, 'Твик применён')}
                    >
                      Применить
                    </button>
                  )}
                </div>
                <div className="text-[var(--text-secondary)]">{t.description}</div>
                {t.risk_note && <div className="text-[var(--text-secondary)]">⚠ {t.risk_note}</div>}
              </li>
            ))}
          </ul>
        </section>
      )}

      <section className="ms-card p-5 space-y-3">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">Диск: большие файлы и рост по времени</h2>
        <div className="flex flex-wrap gap-2">
          <button type="button" className="ms-btn-primary" disabled={busy} onClick={scan}>
            Найти большие файлы
          </button>
          <button type="button" className="ms-btn-secondary" disabled={busy} onClick={snapshot}>
            Сохранить снимок размеров
          </button>
          <button type="button" className="ms-btn-ghost" onClick={() => loadChanges('week')}>
            Что изменилось за неделю
          </button>
          <button type="button" className="ms-btn-ghost" onClick={() => loadChanges('month')}>
            за месяц
          </button>
        </div>
        <p className="text-xs text-[var(--text-secondary)]">Только анализ: ничего не удаляется и не переносится.</p>
        {disk && (
          <div className="text-xs space-y-1">
            <div className="text-[var(--text-primary)]">
              Просмотрено файлов: {disk.files} ({disk.root})
            </div>
            {(disk.largest || []).slice(0, 15).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">{f.path}</span>
                <span className="shrink-0">{fmtSize(f.size)}</span>
              </div>
            ))}
            {(disk.duplicates || []).length > 0 && (
              <div className="pt-2 text-[var(--text-primary)]">
                Дубли: {disk.duplicates.length} групп, можно освободить{' '}
                {fmtSize(disk.duplicates.reduce((a: number, g: any) => a + g.wasted, 0))}
              </div>
            )}
          </div>
        )}
        {changes && (
          <div className="text-xs space-y-1">
            <div className="text-[var(--text-primary)]">
              За {period === 'week' ? 'неделю' : 'месяц'}: новых {changes.new.length}, выросло {changes.grown.length},
              удалено {changes.removed_count}
            </div>
            {changes.grown.slice(0, 10).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">{f.path}</span>
                <span className="shrink-0">+{fmtSize(f.delta)}</span>
              </div>
            ))}
            {changes.new.slice(0, 10).map((f: any) => (
              <div key={f.path} className="flex justify-between gap-3 text-[var(--text-secondary)]">
                <span className="truncate">новый: {f.path}</span>
                <span className="shrink-0">{fmtSize(f.size)}</span>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="ms-card p-5 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">Драйверы</h2>
          <button type="button" className="ms-btn-secondary" onClick={loadDrivers}>
            Проверить устройства
          </button>
        </div>
        {drivers && drivers.length === 0 && <p className="text-xs text-[var(--text-secondary)]">Проблемных устройств нет.</p>}
        {drivers?.map((d) => (
          <div key={d.instance_id} className="text-xs text-[var(--text-secondary)]">
            <b className="text-[var(--text-primary)]">{d.device}</b> — {d.recommendation}
          </div>
        ))}
        <p className="text-xs text-[var(--text-secondary)]">Только рекомендации: драйверы не ставятся автоматически.</p>
      </section>

      {journal.length > 0 && (
        <section className="ms-card p-5 space-y-2">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">Журнал изменений</h2>
          {journal.slice(0, 20).map((j) => (
            <div key={j.id} className="text-xs text-[var(--text-secondary)]">
              {new Date(j.applied_at * 1000).toLocaleString()} · {j.action === 'apply' ? 'применено' : 'откат'} ·{' '}
              {j.tweak_id}
              {j.rolled_back && ' (откачено)'}
            </div>
          ))}
        </section>
      )}
    </div>
  );
};

export const DevicesSection: React.FC<Props> = ({ onNotify }) => {
  const [tab, setTab] = useState<'location' | 'pc'>('location');
  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">Положение и мой ПК</h1>
        <p className="text-sm text-[var(--text-secondary)]">
          Где устройства семьи и помощь с компьютером на Windows.
        </p>
      </div>
      <div className="flex gap-2">
        <button type="button" className={tab === 'location' ? 'ms-btn-primary' : 'ms-btn-secondary'} onClick={() => setTab('location')}>
          Положение
        </button>
        <button type="button" className={tab === 'pc' ? 'ms-btn-primary' : 'ms-btn-secondary'} onClick={() => setTab('pc')}>
          Мой ПК
        </button>
      </div>
      {tab === 'location' ? <LocationPanel onNotify={onNotify} /> : <PcPanel onNotify={onNotify} />}
    </div>
  );
};
