// Настройки → Видео: необязательный модуль внешнего торрент-движка. По умолчанию выключен.
import React, { useEffect, useState } from 'react';
import { nodeApi } from '../../api';
import { useDeviceRole } from '../../lib/deviceRole';
import { Lang } from '../../types';
import { Icon } from '../Icons';
import { SoftNotice } from '../SoftNotice';
import { engineError, type EngineConfig } from './engine';
import { EngineAddon } from './EngineAddon';

type Kind = 'torrserver' | 'acestream';
const ENGINES: { kind: Kind; name: string; field: 'torrserver_url' | 'acestream_url'; links: string }[] = [
  { kind: 'torrserver', name: 'TorrServer', field: 'torrserver_url', links: 'magnet:' },
  { kind: 'acestream', name: 'Ace Stream', field: 'acestream_url', links: 'acestream://' },
];

export const EngineSettings: React.FC<{ lang: Lang }> = ({ lang }) => {
  const child = useDeviceRole().child;
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const [saved, setSaved] = useState<EngineConfig | null>(null);
  const [draft, setDraft] = useState<EngineConfig | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [checks, setChecks] = useState<Partial<Record<Kind, { ok: boolean; text: string }>>>({});

  useEffect(() => {
    if (child) return;
    nodeApi('/api/engine').then(
      (c: EngineConfig) => {
        setSaved(c);
        setDraft(c);
      },
      (e) => setError(engineError(e, lang)),
    );
  }, [child]);

  if (child) return null;

  const store = async (next: EngineConfig) => {
    setBusy(true);
    setError('');
    try {
      const c: EngineConfig = await nodeApi('/api/engine', 'PUT', next);
      setSaved(c);
      setDraft(c);
    } catch (e) {
      setError(engineError(e, lang));
    } finally {
      setBusy(false);
    }
  };

  const check = async (kind: Kind, url: string) => {
    setChecks((c) => ({ ...c, [kind]: undefined }));
    try {
      const r: { version: string } = await nodeApi('/api/engine/check', 'POST', { kind, url });
      setChecks((c) => ({ ...c, [kind]: { ok: true, text: t(`Отвечает, версия ${r.version}`, `Answers, version ${r.version}`) } }));
    } catch (e) {
      setChecks((c) => ({ ...c, [kind]: { ok: false, text: engineError(e, lang) } }));
    }
  };

  /** Найденное в сети; `null` — поиск ещё не запускали. */
  const [found, setFound] = useState<{ kind: 'torrserver' | 'acestream'; url: string; version: string }[] | null>(null);
  const [searching, setSearching] = useState(false);
  const discover = async () => {
    setSearching(true);
    setFound(null);
    try {
      setFound((await nodeApi('/api/engine/discover', 'POST', {})).found);
    } catch (e) {
      setError(engineError(e, lang));
    } finally {
      setSearching(false);
    }
  };

  const changed = !!saved && !!draft && ENGINES.some((e) => saved[e.field] !== draft[e.field]);
  const configuredCount = saved ? ENGINES.filter((e) => !!saved[e.field]?.trim()).length : 0;

  return (
    <section className="ms-card p-4 sm:p-5 space-y-3 border border-[var(--border-hairline)]" data-testid="engine-settings">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-0.5 min-w-0 flex-1">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Торрент-ТВ: внешний движок', 'Torrent TV: external engine')}</h2>
          <p className="text-xs text-[var(--text-secondary)]">
            {t(
              'Необязательный модуль без встроенного поиска и готовых ссылок. TorrServer ставится кнопкой, Ace Stream — отдельно.',
              'Optional module without built-in search or bundled links. TorrServer installs with a button; Ace Stream separately.',
            )}
          </p>
        </div>
        {saved && (
          <label className="inline-flex items-center gap-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/60 px-3 py-1.5 cursor-pointer text-xs font-medium text-[var(--text-primary)] shrink-0">
            <input
              type="checkbox"
              checked={saved.enabled}
              disabled={busy}
              onChange={(e) => store({ ...saved, enabled: e.target.checked })}
              className="accent-[var(--accent)] w-4 h-4"
              data-testid="engine-enabled"
            />
            <span>{saved.enabled ? t('Включён', 'Enabled') : t('Выключен', 'Disabled')}</span>
          </label>
        )}
      </div>

      {error && <SoftNotice>{error}</SoftNotice>}

      {draft && saved && saved.enabled && (
        <div className="space-y-3 pt-1">
          <EngineAddon
            lang={lang}
            onChanged={() => {
              nodeApi('/api/engine').then((c: EngineConfig) => {
                setSaved(c);
                setDraft(c);
              });
            }}
          />

          {/* Редко нужное — адреса движков и поиск в домашней сети — свёрнуты по умолчанию */}
          <details className="ms-details rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/35 overflow-hidden">
            <summary className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-xs font-medium text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors">
              <span className="flex items-center gap-1.5">
                <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                <span>{t('Адреса движков и поиск в домашней сети', 'Engine addresses & home network discovery')}</span>
              </span>
              <span className="rounded-md bg-[var(--bg-surface)] border border-[var(--border-hairline)] px-1.5 py-0.5 text-[11px] font-normal text-[var(--text-secondary)] tabular-nums">
                {configuredCount > 0
                  ? t(`задано: ${configuredCount}`, `configured: ${configuredCount}`)
                  : t('не заданы', 'not set')}
              </span>
            </summary>

            <form
              className="p-3.5 border-t border-[var(--border-hairline)] space-y-4"
              onSubmit={(e) => {
                e.preventDefault();
                void store(draft);
              }}
            >
              <div className="space-y-1.5" data-testid="engine-discover">
                <button type="button" onClick={discover} disabled={searching} className="ms-btn-secondary text-xs disabled:opacity-50">
                  {searching ? t('Ищу в сети…', 'Searching…') : t('Найти в моей сети', 'Find in my network')}
                </button>
                <p className="text-[11px] text-[var(--text-muted)]">
                  {t(
                    'Только для домашней сети. На работе и с включённым VPN не нажимайте: перебор адресов там могут принять за атаку.',
                    'For your home network only. Do not use at work or with a VPN on: scanning addresses may be taken for an attack there.',
                  )}
                </p>
                {found?.length === 0 && <p className="text-xs text-[var(--text-secondary)]">{t('Движков не нашлось.', 'No engines found.')}</p>}
                {found?.map((f) => (
                  <div key={f.url} className="flex flex-wrap items-center gap-2 text-xs text-[var(--text-primary)]" data-testid="engine-found">
                    <span className="font-mono break-all">{f.url}</span>
                    <span className="text-[var(--text-muted)]">{ENGINES.find((e) => e.kind === f.kind)?.name} {f.version}</span>
                    <button
                      type="button"
                      className="ms-btn-ghost text-xs"
                      onClick={() => setDraft({ ...draft, [f.kind === 'acestream' ? 'acestream_url' : 'torrserver_url']: f.url })}
                    >
                      {t('Взять этот адрес', 'Use this address')}
                    </button>
                  </div>
                ))}
              </div>

              <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
                {ENGINES.map((engine) => (
                  <div key={engine.kind} className="space-y-1.5">
                    <label className="block text-xs font-medium text-[var(--text-secondary)]" htmlFor={`engine-${engine.kind}`}>
                      {t(`Адрес ${engine.name} (ссылки ${engine.links})`, `${engine.name} address (${engine.links} links)`)}
                    </label>
                    <div className="flex gap-2">
                      <input
                        id={`engine-${engine.kind}`}
                        value={draft[engine.field]}
                        onChange={(e) => setDraft({ ...draft, [engine.field]: e.target.value })}
                        placeholder={t('не используется', 'not used')}
                        autoComplete="off"
                        spellCheck={false}
                        className="ms-input text-xs font-mono flex-1 min-w-0"
                      />
                      <button type="button" onClick={() => check(engine.kind, draft[engine.field])} disabled={!draft[engine.field].trim()} className="ms-btn-secondary text-xs shrink-0 disabled:opacity-50">
                        {t('Проверить', 'Check')}
                      </button>
                    </div>
                    {checks[engine.kind] && (
                      <p className={`text-[11px] ${checks[engine.kind]!.ok ? 'text-[var(--status-ok)]' : 'text-[var(--status-warn)]'}`} role="status" data-testid={`engine-check-${engine.kind}`}>
                        {checks[engine.kind]!.text}
                      </p>
                    )}
                  </div>
                ))}
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-[11px] text-[var(--text-muted)]">
                  {t('Только этот компьютер или домашняя сеть. Пустое поле — движок не используется.', 'Only this computer or home network. Empty field means not used.')}
                </p>
                <button type="submit" disabled={busy || !changed} className="ms-btn-primary text-xs shrink-0 disabled:opacity-50">
                  {t('Сохранить адреса', 'Save addresses')}
                </button>
              </div>
            </form>
          </details>
        </div>
      )}
    </section>
  );
};
