// Настройки → Видео: необязательный модуль внешнего торрент-движка. По умолчанию выключен.
import React, { useEffect, useState } from 'react';
import { nodeApi } from '../../api';
import { useDeviceRole } from '../../lib/deviceRole';
import { Lang } from '../../types';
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

  return (
    <section className="ms-card p-5 sm:p-6 space-y-4" data-testid="engine-settings">
      <div className="space-y-1">
        <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Торрент-ТВ: внешний движок', 'Torrent TV: external engine')}</h2>
        <p className="text-xs text-[var(--text-secondary)]">
          {t(
            'Необязательный модуль. В программе нет торрент-движка, поиска и готовых ссылок: TorrServer можно поставить кнопкой ниже, Ace Stream ставится отдельно; вы вставляете свои ссылки в «Кинотеатре».',
            'An optional module. The app has no torrent engine, search or ready links: TorrServer can be installed with the button below, Ace Stream separately; you paste your own links in Cinema.',
          )}
        </p>
      </div>
      {error && <SoftNotice>{error}</SoftNotice>}
      {draft && saved && (
        <>
          <label className="flex items-center gap-3 cursor-pointer text-sm text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={saved.enabled}
              disabled={busy}
              onChange={(e) => store({ ...saved, enabled: e.target.checked })}
              className="accent-[var(--accent)] w-4 h-4"
              data-testid="engine-enabled"
            />
            <span>{t('Включить модуль', 'Turn the module on')}</span>
          </label>
          {saved.enabled && (
            <EngineAddon
              lang={lang}
              onChanged={() => {
                nodeApi('/api/engine').then((c: EngineConfig) => {
                  setSaved(c);
                  setDraft(c);
                });
              }}
            />
          )}
          {saved.enabled && (
            <form
              className="space-y-4"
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
                      className="ms-input text-sm font-mono flex-1 min-w-0"
                    />
                    <button type="button" onClick={() => check(engine.kind, draft[engine.field])} disabled={!draft[engine.field].trim()} className="ms-btn-secondary text-xs disabled:opacity-50">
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
              <button type="submit" disabled={busy || !changed} className="ms-btn-primary text-xs disabled:opacity-50">
                {t('Сохранить адреса', 'Save addresses')}
              </button>
              <p className="text-[11px] text-[var(--text-muted)]">
                {t('Адрес — только этот компьютер или домашняя сеть. Пустое поле — движок не используется.', 'Only this computer or the home network. An empty field means the engine is not used.')}
              </p>
            </form>
          )}
        </>
      )}
    </section>
  );
};
