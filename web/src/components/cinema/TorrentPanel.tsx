// «Торрент-ТВ»: своя ссылка magnet: или acestream:// через внешний движок пользователя. Пока модуль выключен,
// здесь ничего не показывается. Ни поиска, ни каталогов, ни готовых ссылок нет.
import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../../api';
import { Lang } from '../../types';
import { Icon } from '../Icons';
import { SoftNotice } from '../SoftNotice';
import { engineError, type EngineConfig } from './engine';
import { useTv } from './tvPlayer';

interface FileItem {
  id: number;
  name: string;
  size: number;
  play: 'ts' | 'hls' | 'file';
}

interface Session {
  session: string;
  kind: 'torrserver' | 'acestream';
  title: string;
  ready: boolean;
  files: FileItem[];
}

/** Сколько раз переспрашиваем список файлов, пока движок ищет раздающих (раз в 2 секунды). */
const POLLS = 45;

const sizeText = (bytes: number, ru: boolean) =>
  bytes >= 2 ** 30 ? `${(bytes / 2 ** 30).toFixed(1)} ${ru ? 'ГБ' : 'GB'}` : bytes >= 2 ** 20 ? `${Math.round(bytes / 2 ** 20)} ${ru ? 'МБ' : 'MB'}` : '';

export const TorrentPanel: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const tv = useTv();
  const [config, setConfig] = useState<EngineConfig | null>(null);
  const [link, setLink] = useState('');
  const [session, setSession] = useState<Session | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [gaveUp, setGaveUp] = useState(false);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    // Не ответил — раздела просто нет; остальной «Кинотеатр» работает.
    nodeApi('/api/engine').then((c: EngineConfig) => alive.current && setConfig(c), () => {});
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    if (!session || session.ready) return;
    let count = 0;
    let stopped = false;
    let timer: number;
    const poll = () => {
      nodeApi(`/api/engine/session/${session.session}`).then(
        (next: Session) => {
          if (stopped) return;
          if (next.ready) setSession(next);
          else if (++count < POLLS) timer = window.setTimeout(poll, 2000);
          else setGaveUp(true);
        },
        (e) => !stopped && setError(engineError(e, lang)),
      );
    };
    timer = window.setTimeout(poll, 1500);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [session?.session, session?.ready]);

  if (!config?.enabled) return null;

  const close = () => {
    if (!session) return;
    if (tv.item?.kind === 'engine' && tv.item.session === session.session) tv.close();
    nodeApi(`/api/engine/session/${session.session}`, 'DELETE').catch(() => {});
    setSession(null);
  };

  const play = (s: Session, f: FileItem) =>
    tv.play({
      key: `engine:${s.session}:${f.id}`,
      title: s.kind === 'acestream' ? 'Ace Stream' : f.name,
      kind: 'engine',
      session: s.session,
      file: f.id,
      play: f.play,
      live: s.kind === 'acestream',
    });

  const open = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setGaveUp(false);
    setBusy(true);
    try {
      const next: Session = await nodeApi('/api/engine/open', 'POST', { link });
      if (!alive.current) return;
      close();
      setSession(next);
      setLink('');
      // Канал Ace Stream один: играем сразу.
      if (next.kind === 'acestream' && next.files[0]) play(next, next.files[0]);
    } catch (err) {
      setError(engineError(err, lang));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="space-y-3" data-testid="torrent-tv">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Торрент-ТВ', 'Torrent TV')}</h2>
      </div>
      <div className="ms-card p-4 space-y-3 border border-[var(--border-hairline)]">
        <form onSubmit={open} className="flex flex-col sm:flex-row gap-2">
          <input
            value={link}
            onChange={(e) => setLink(e.target.value)}
            placeholder={t('Ваша ссылка magnet: или acestream://', 'Your magnet: or acestream:// link')}
            aria-label={t('Ссылка magnet или acestream', 'Magnet or acestream link')}
            autoComplete="off"
            spellCheck={false}
            className="ms-input text-sm flex-1 min-w-0 font-mono"
          />
          <button type="submit" disabled={busy || !link.trim()} className="ms-btn-primary text-xs shrink-0 disabled:opacity-50">
            {busy ? t('Открываю…', 'Opening…') : t('Открыть', 'Open')}
          </button>
        </form>
        <p className="text-[11px] text-[var(--text-muted)]">
          {t(
            'Поток отдаёт ваш движок (TorrServer или Ace Stream), а не программа. Пока вы смотрите, он может раздавать эти данные другим.',
            'The stream comes from your own engine (TorrServer or Ace Stream), not from this app. While you watch, it may share the data with others.',
          )}
        </p>
        {error && <SoftNotice testId="torrent-error">{error}</SoftNotice>}
        {session && (
          <div className="rounded-lg bg-[var(--bg-subtle)]/50 border border-[var(--border-hairline)] p-3 space-y-2" data-testid="torrent-session">
            <div className="flex items-center justify-between gap-2">
              <div className="text-sm font-semibold text-[var(--text-primary)] min-w-0 break-words">{session.title || (session.kind === 'acestream' ? 'Ace Stream' : 'TorrServer')}</div>
              <button type="button" onClick={close} className="ms-btn-ghost text-xs shrink-0">
                {t('Убрать', 'Remove')}
              </button>
            </div>
            {!session.ready && (
              <p className="text-xs text-[var(--text-secondary)] flex items-center gap-2" role="status">
                {!gaveUp && <span className="inline-block w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" aria-hidden="true" />}
                {gaveUp
                  ? t('Движок так и не получил список файлов: возможно, никто не раздаёт.', 'The engine did not get the file list: possibly nobody is sharing it.')
                  : t('Движок получает список файлов…', 'The engine is getting the file list…')}
              </p>
            )}
            <ul className="divide-y divide-[var(--border-hairline)]">
              {session.files.map((f) => (
                <li key={f.id} className="py-1">
                  <button
                    type="button"
                    data-cinema-card
                    data-testid="torrent-file"
                    onClick={() => play(session, f)}
                    className="w-full flex items-center gap-2.5 py-1.5 px-1 text-left cursor-pointer rounded-lg hover:bg-[var(--bg-hover)] transition-colors"
                  >
                    <span className="w-8 h-8 rounded-lg bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0" aria-hidden="true">
                      <Icon name="play" size={14} />
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="block text-sm text-[var(--text-primary)] break-words">{f.name}</span>
                      <span className="block text-[11px] text-[var(--text-muted)]">
                        {[sizeText(f.size, ru), /\.(mkv|avi|wmv|flv|mov|mpe?g)$/i.test(f.name) ? t('здесь может не заиграть: есть «В другой программе»', 'may not play here: use “Another app”') : '']
                          .filter(Boolean)
                          .join(' · ')}
                      </span>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </section>
  );
};
