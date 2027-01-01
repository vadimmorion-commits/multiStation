import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { errorText } from '../lib/humanError';
import { Lang, VideoItem } from '../types';
import { ChildModeNotice } from './ChildModeNotice';
import { CinemaShowcase } from './cinema/CinemaShowcase';
import { useRemoteNav } from './cinema/remoteNav';
import { TorrentPanel } from './cinema/TorrentPanel';
import { TvSlot } from './cinema/tvPlayer';
import { Icon } from './Icons';
import { IptvPanel } from './IptvPanel';
import { SoftNotice } from './SoftNotice';

type Tab = 'video' | 'tv' | 'torrent' | 'sources';
const TAB_KEY = 'multistation_cinema_tab';

interface VideoSource {
  id: number;
  name: string;
  url: string;
}

interface SourcesState {
  sources: VideoSource[];
  active_id: number | null;
}

/** Мост приложения Android: сам спрашивает подтверждение и открывает ссылку в другой программе. */
type MediaBridge = { openExternal?: (url: string) => boolean; openPortal?: (url: string) => boolean };
const bridge = () => (window as unknown as { __dppMedia?: MediaBridge }).__dppMedia;

/**
 * Что можно проиграть прямо здесь: файл по https с известным расширением. Остальное (плейлисты, потоки, порталы,
 * http) защита страницы не пропускает или программа пока не читает: такие адреса открываются в другой программе.
 */
function isDirectMedia(url: string): boolean {
  try {
    const u = new URL(url);
    return u.protocol === 'https:' && /\.(mp4|m4v|webm|ogv|m4a|mp3)$/i.test(u.pathname);
  } catch {
    return false;
  }
}

/** Похоже на портал Media Station X: один домен, файл `.json` или ссылка веб-версии. Точно это проверяет узел. */
function isPortalAddress(url: string): boolean {
  try {
    const u = new URL(url);
    if (u.host === 'msx.benzac.de') return true;
    return (u.pathname === '/' && !u.search) || /\.json$/i.test(u.pathname);
  } catch {
    return false;
  }
}

/** Только имя сервера: в самом адресе могут быть пароль или ключ доступа. */
function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return '—';
  }
}

interface CinemaSectionProps {
  lang: Lang;
  onOpenSources: () => void;
  onNotify: (msg: string) => void;
  /** Видео медиатеки этого устройства — для витрины. */
  videos: VideoItem[];
  videoPosition: (video: VideoItem) => number;
  onPlayVideo: (id: string, fromStart?: boolean) => void;
}

/** «Кинотеатр»: свои источники видео этого устройства. Ни каналов, ни готовых адресов программа не добавляет. */
export const CinemaSection: React.FC<CinemaSectionProps> = ({ lang, onOpenSources, onNotify, videos, videoPosition, onPlayVideo }) => {
  const child = useDeviceRole().child;
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);

  const [data, setData] = useState<SourcesState | null>(null);
  const [loadError, setLoadError] = useState('');
  const [query, setQuery] = useState('');
  const [playingId, setPlayingId] = useState<number | null>(null);
  const [failed, setFailed] = useState(false);
  const [confirmId, setConfirmId] = useState<number | null>(null);
  /** Пока вкладку не выбирали: свои видео, если они есть, иначе каналы. */
  const [chosen, setChosen] = useState(() => localStorage.getItem(TAB_KEY) as Tab | null);
  const [torrent, setTorrent] = useState(false);
  const readEngine = () => {
    if (!child) nodeApi('/api/engine').then((c: { enabled: boolean }) => setTorrent(c.enabled), () => {});
  };
  useEffect(() => {
    setTorrent(false);
    readEngine();
    // Списки с другого устройства или из файла приносят настройки движка и свои ресурсы (IptvShare).
    const loaded = () => {
      readEngine();
      if (!child) load();
    };
    window.addEventListener('tv-lists-loaded', loaded);
    return () => window.removeEventListener('tv-lists-loaded', loaded);
  }, [child]);
  const playerRef = useRef<HTMLDivElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  useRemoteNav(rootRef);
  /** Растёт, когда каналы или отметки изменились: витрина перечитывает полки. */
  const [marks, setMarks] = useState(0);
  const changed = () => setMarks((v) => v + 1);
  const [launchingId, setLaunchingId] = useState<number | null>(null);
  const [portal, setPortal] = useState<{ id: number; url?: string; error?: string } | null>(null);

  const load = () => {
    setLoadError('');
    nodeApi('/api/video-sources')
      .then((d: SourcesState) => setData(d))
      .catch((e) => setLoadError(errorText(e, 'load')));
  };

  useEffect(() => {
    setData(null);
    setPlayingId(null);
    if (!child) load();
  }, [child]);

  const header = (
    <div>
      <h1 className="text-xl font-semibold text-[var(--text-primary)]">{t('Кинотеатр', 'Cinema')}</h1>
      <p className="text-sm text-[var(--text-secondary)]">
        {t(
          'Ваши источники видео. Программа не добавляет свои каналы и адреса.',
          'Your own video sources. The app adds no channels or addresses of its own.',
        )}
      </p>
    </div>
  );

  const showcase = (part: 'video' | 'tv') => (
    <CinemaShowcase
      key={part}
      part={part}
      lang={lang}
      child={child}
      videos={videos}
      position={videoPosition}
      onPlayVideo={onPlayVideo}
      version={marks}
      onCleared={changed}
    />
  );

  if (child) {
    // Ребёнок видит только каналы, отмеченные взрослым; нет ни одного — раздел закрыт.
    return (
      <div ref={rootRef} className="space-y-5" data-testid="cinema">
        {header}
        <TvSlot />
        {showcase('tv')}
        <IptvPanel key="child" lang={lang} child onNotify={onNotify} emptyForChild={<ChildModeNotice lang={lang} place="cinema" />} />
      </div>
    );
  }

  const open = (s: VideoSource) => {
    setConfirmId(null);
    const android = bridge()?.openExternal;
    if (android) {
      if (!bridge()!.openExternal!(s.url)) onNotify(t('Не получилось открыть этот адрес.', 'Could not open this address.'));
      return;
    }
    window.open(s.url, '_blank', 'noopener,noreferrer');
  };

  /** В приложении Android подтверждение показывает само приложение, в остальных случаях спрашиваем здесь. */
  const askOpen = (s: VideoSource) => (bridge()?.openExternal ? open(s) : setConfirmId(s.id));

  /** Узел проверяет адрес и открывает отдельное окно; в браузере и на Android окно открывает интерфейс. */
  const launch = async (s: VideoSource) => {
    setPortal(null);
    setConfirmId(null);
    setLaunchingId(s.id);
    try {
      const android = !!bridge()?.openPortal;
      const window_ = !android && (await nodeApi('/api/app/tray').then((r) => !!r?.supported, () => false));
      const res: { url: string; opened: boolean } = await nodeApi(`/api/video-sources/${s.id}/launch`, 'POST', { window: window_ });
      if (res.opened) return;
      if (android) {
        if (!bridge()!.openPortal!(res.url)) onNotify(t('Не получилось открыть этот адрес.', 'Could not open this address.'));
        return;
      }
      setPortal({ id: s.id, url: res.url });
    } catch (e: any) {
      const error =
        e?.code === 'video_not_msx'
          ? t('Это не портал Media Station X: по адресу нет настроечного файла.', 'This is not a Media Station X portal: there is no start file at the address.')
          : e?.code === 'video_msx_unreachable'
            ? t('Портал не отвечает. Проверьте адрес и интернет.', 'The portal does not answer. Check the address and the internet.')
            : errorText(e, 'load');
      setPortal({ id: s.id, error });
    } finally {
      setLaunchingId(null);
    }
  };

  const play = (s: VideoSource) => {
    setFailed(false);
    setConfirmId(null);
    setPlayingId(s.id);
    requestAnimationFrame(() => playerRef.current?.scrollIntoView({ block: 'nearest' }));
  };

  const playing = data?.sources.find((s) => s.id === playingId) ?? null;
  const q = query.trim().toLowerCase();
  // Выбранный в Настройках источник — первым.
  const list = (data?.sources ?? [])
    .filter((s) => !q || s.name.toLowerCase().includes(q) || hostOf(s.url).toLowerCase().includes(q))
    .sort((a, b) => Number(b.id === data?.active_id) - Number(a.id === data?.active_id));

  const tabs: [Tab, string][] = [
    ['video', t('Моё видео', 'My videos')],
    ['tv', t('Телеканалы', 'TV channels')],
    ...(torrent ? [['torrent', t('Торрент-ТВ', 'Torrent TV')] as [Tab, string]] : []),
    ['sources', t('Ресурсы', 'Resources')],
  ];
  const tab: Tab = chosen && tabs.some(([id]) => id === chosen) ? chosen : videos.length ? 'video' : 'tv';

  return (
    <div ref={rootRef} className="space-y-5" data-testid="cinema">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        {header}
        <div className="flex flex-wrap gap-2 self-start">
          <button type="button" onClick={onOpenSources} className="ms-btn-secondary text-xs" data-testid="cinema-manage">
            <Icon name="settings" size={15} />
            <span>{t('Источники', 'Sources')}</span>
          </button>
        </div>
      </div>

      {/* Единый сегментированный переключатель вкладок (в стиле «Положение и мой ПК») */}
      <div
        role="tablist"
        aria-label={t('Разделы кинотеатра', 'Cinema tabs')}
        className="ms-scroll-wrap inline-flex max-w-full overflow-x-auto no-scrollbar rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-1 gap-1"
      >
        {tabs.map(([id, name]) => {
          const active = tab === id;
          return (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => {
                setChosen(id);
                localStorage.setItem(TAB_KEY, id);
              }}
              className={`rounded-lg px-3.5 py-2 text-xs font-medium shrink-0 transition-colors ${
                active
                  ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                  : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
              }`}
              data-testid={id === 'tv' ? 'cinema-tv' : `cinema-tab-${id}`}
            >
              {name}
            </button>
          );
        })}
      </div>

      <TvSlot />

      {(tab === 'video' || tab === 'tv') && showcase(tab)}
      {tab === 'video' && videos.length === 0 && (
        <div className="ms-card p-6 text-center text-xs text-[var(--text-muted)] border border-dashed border-[var(--border-strong)]" data-testid="cinema-no-videos">
          {t('Здесь появятся видео из вашей медиатеки.', 'Videos from your media library appear here.')}
        </div>
      )}
      {/* Вкладки прячутся, а не снимаются: набранная ссылка, поиск и открытый торрент не теряются. */}
      {torrent && (
        <div hidden={tab !== 'torrent'}>
          <TorrentPanel lang={lang} />
        </div>
      )}
      <div hidden={tab !== 'tv'}>
        <IptvPanel key="adult" lang={lang} child={false} onNotify={onNotify} emptyForChild={null} onChanged={changed} />
      </div>
      <div hidden={tab !== 'sources'} className="space-y-4">
        {playing && (
          <div ref={playerRef} className="ms-card ms-player-root overflow-hidden relative z-[60] bg-[var(--bg-surface)]" data-testid="cinema-player" data-player>
            <div className="p-3 flex items-center justify-between gap-3 border-b border-[var(--border-hairline)]">
              <div className="text-sm font-semibold text-[var(--text-primary)] min-w-0 break-words">{playing.name}</div>
              <button type="button" onClick={() => setPlayingId(null)} className="ms-btn-ghost p-2 shrink-0" aria-label={t('Закрыть плеер', 'Close player')}>
                <Icon name="x" size={16} />
              </button>
            </div>
            <video
              key={playing.id}
              src={playing.url}
              controls
              autoPlay
              playsInline
              onPlay={(e) => document.querySelectorAll('audio,video').forEach((m) => m !== e.currentTarget && (m as HTMLMediaElement).pause())}
              onError={() => setFailed(true)}
              className="w-full max-h-[70vh] bg-black"
            />
            {failed && (
              <div className="p-3 space-y-2">
                <SoftNotice testId="cinema-play-error">
                  {t(
                    'Не получилось воспроизвести здесь: сервер не отвечает или формат не поддерживается. Попробуйте открыть отдельно.',
                    'Could not play it here: the server does not answer or the format is not supported. Try opening it separately.',
                  )}
                </SoftNotice>
              </div>
            )}
          </div>
        )}

        {loadError && (
          <SoftNotice>
            {loadError}{' '}
            <button type="button" onClick={load} className="underline cursor-pointer">
              {t('Повторить', 'Retry')}
            </button>
          </SoftNotice>
        )}
        {!data && !loadError && <p className="text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>}

        {data && data.sources.length === 0 && (
          <div className="ms-card p-6 sm:p-10 text-center space-y-4 max-w-xl mx-auto" data-testid="cinema-empty">
            <span className="mx-auto w-14 h-14 rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center" aria-hidden="true">
              <Icon name="tv" size={26} />
            </span>
            <div className="space-y-1">
              <h2 className="text-lg font-semibold text-[var(--text-primary)]">{t('Источников пока нет', 'No sources yet')}</h2>
              <p className="text-sm text-[var(--text-secondary)]">
                {t('Добавьте свой адрес видео, потока или плейлиста.', 'Add your own video, stream or playlist address.')}
              </p>
            </div>
            <button type="button" onClick={onOpenSources} className="ms-btn-primary text-xs mx-auto">
              <Icon name="plus" size={14} />
              <span>{t('Добавить источник', 'Add source')}</span>
            </button>
          </div>
        )}

        {data && data.sources.length > 0 && (
          <>
            {data.sources.length > 6 && (
              <div className="relative max-w-sm">
                <Icon name="search" className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
                <input
                  type="search"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={t('Найти источник…', 'Find a source…')}
                  className="ms-input text-sm w-full pl-9"
                />
              </div>
            )}
            {list.length === 0 && <p className="text-xs text-[var(--text-muted)]">{t('Ничего не найдено', 'Nothing found')}</p>}
            <ul className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
              {list.map((s) => {
                const direct = isDirectMedia(s.url);
                const isPortal = !direct && isPortalAddress(s.url);
                return (
                  <li key={s.id} data-testid="cinema-source" className="ms-card p-4 flex flex-col gap-3 min-w-0 border border-[var(--border-hairline)]">
                    <div className="flex items-start gap-3 min-w-0">
                      <span className="w-10 h-10 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0" aria-hidden="true">
                        <Icon name={direct ? 'film' : 'tv'} size={19} />
                      </span>
                      <div className="min-w-0 space-y-0.5">
                        <div className="text-sm font-semibold text-[var(--text-primary)] break-words">{s.name}</div>
                        <div className="text-xs text-[var(--text-muted)] break-all">{hostOf(s.url)}</div>
                        <div className="text-[11px] text-[var(--text-secondary)]">
                          {direct
                            ? t('Видео или звук по прямой ссылке', 'Direct video or audio link')
                            : isPortal
                              ? t('Портал Media Station X', 'Media Station X portal')
                              : t('Открывается в другой программе', 'Opens in another app')}
                          {s.id === data.active_id ? t(' · выбран', ' · selected') : ''}
                        </div>
                      </div>
                    </div>
                    {confirmId === s.id ? (
                      <div className="mt-auto space-y-2" role="group" aria-label={t('Подтверждение', 'Confirmation')}>
                        <p className="text-xs text-[var(--text-secondary)] break-words">
                          {t(`Открыть адрес на ${hostOf(s.url)} вне этого окна?`, `Open the address at ${hostOf(s.url)} outside this window?`)}
                        </p>
                        <div className="flex flex-wrap gap-2">
                          <button type="button" onClick={() => open(s)} className="ms-btn-primary text-xs">
                            {t('Открыть', 'Open')}
                          </button>
                          <button type="button" onClick={() => setConfirmId(null)} className="ms-btn-ghost text-xs">
                            {t('Отмена', 'Cancel')}
                          </button>
                        </div>
                      </div>
                    ) : (
                      <div className="mt-auto flex flex-wrap gap-2">
                        {direct && (
                          <button type="button" onClick={() => play(s)} className="ms-btn-primary text-xs">
                            <Icon name="play" size={14} />
                            <span>{t('Смотреть', 'Play')}</span>
                          </button>
                        )}
                        {isPortal && (
                          <button type="button" disabled={launchingId !== null} onClick={() => launch(s)} className="ms-btn-primary text-xs disabled:opacity-50">
                            <Icon name="play" size={14} />
                            <span>{launchingId === s.id ? t('Открываю…', 'Opening…') : t('Смотреть', 'Play')}</span>
                          </button>
                        )}
                        <button type="button" onClick={() => askOpen(s)} className="ms-btn-secondary text-xs">
                          <Icon name="external-link" size={14} />
                          <span>{t('Открыть отдельно', 'Open separately')}</span>
                        </button>
                      </div>
                    )}
                    {portal?.id === s.id && portal.error && <SoftNotice testId="cinema-portal-error">{portal.error}</SoftNotice>}
                    {portal?.id === s.id && portal.url && (
                      <a href={portal.url} target="_blank" rel="noopener noreferrer" className="ms-btn-primary text-xs self-start" data-testid="cinema-portal-link" onClick={() => setPortal(null)}>
                        {t('Открыть портал в новой вкладке', 'Open the portal in a new tab')}
                      </a>
                    )}
                  </li>
                );
              })}
            </ul>
          </>
        )}
      </div>
    </div>
  );
};
