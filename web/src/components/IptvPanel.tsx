import React, { useCallback, useEffect, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { errorText } from '../lib/humanError';
import { Lang } from '../types';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { Icon } from './Icons';
import { iptvItem, useTv } from './cinema/tvPlayer';
import { SoftNotice } from './SoftNotice';
import { FilePick } from './FilePick';
import { LetterArt, shownName } from './cinema/CinemaShowcase';

interface Playlist {
  id: number;
  name: string;
  from_url: boolean;
  updated_at: number;
  channels: number;
}

export interface IptvChannel {
  id: number;
  name: string;
  group: string;
  favorite: boolean;
  child_allowed: boolean;
  dead: boolean;
  addresses: number;
  watched_at: number;
}

interface Page {
  channels: IptvChannel[];
  total: number;
  groups?: { name: string; count: number }[];
}

/** Плейлист по адресу старше суток обновляется сам при открытии раздела. */
const STALE_SECONDS = 24 * 3600;

const ERRORS: Record<string, [string, string]> = {
  iptv_bad_address: [
    'Нужен адрес в интернете (http или https). Адреса своей сети программа не открывает.',
    'A public internet address (http or https) is needed. Home network addresses are not opened.',
  ],
  iptv_unreachable: ['Адрес не отвечает. Проверьте его и интернет.', 'The address does not answer. Check it and the internet.'],
  iptv_too_large: ['Плейлист слишком большой.', 'The playlist is too large.'],
  iptv_no_channels: ['В файле не нашлось каналов.', 'No channels found in the file.'],
  iptv_is_stream: ['Это поток одного канала, а не список каналов.', 'This is a single stream, not a channel list.'],
  iptv_limit: ['Плейлистов уже слишком много: удалите ненужные.', 'Too many playlists: delete some.'],
};

interface IptvPanelProps {
  lang: Lang;
  child: boolean;
  onNotify: (msg: string) => void;
  /** Ребёнку без разрешённых каналов вместо пустого списка показывают это. */
  emptyForChild: React.ReactNode;
  /** Каналы, отметки или плейлисты изменились: полкам «Кинотеатра» пора перечитать их. */
  onChanged?: () => void;
}

/** Телеканалы из своих плейлистов. Программа не добавляет своих каналов и адресов. */
export const IptvPanel: React.FC<IptvPanelProps> = ({ lang, child, onNotify, emptyForChild, onChanged }) => {
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const message = (e: any) => {
    const known = ERRORS[e?.code as string];
    return known ? known[ru ? 0 : 1] : errorText(e, 'load');
  };

  const [playlists, setPlaylists] = useState<Playlist[] | null>(child ? [] : null);
  const [playlist, setPlaylist] = useState<number | null>(null);
  const [group, setGroup] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [search, setSearch] = useState('');
  const [onlyFavorite, setOnlyFavorite] = useState(false);
  const [page, setPage] = useState<Page | null>(null);
  const [groups, setGroups] = useState<{ name: string; count: number }[]>([]);
  const [error, setError] = useState('');
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [addError, setAddError] = useState('');
  const [removeAsk, setRemoveAsk] = useState<Playlist | null>(null);
  const tv = useTv();
  const [version, setVersion] = useState(0);
  const request = useRef(0);
  const refreshed = useRef(false);

  const reload = () => {
    setVersion((v) => v + 1);
    onChanged?.();
  };

  useEffect(() => {
    const timer = window.setTimeout(() => setSearch(query.trim()), 300);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => {
    if (child) return;
    let cancelled = false;
    nodeApi('/api/iptv/playlists')
      .then(async (d: { playlists: Playlist[] }) => {
        if (cancelled) return;
        setPlaylists(d.playlists);
        if (refreshed.current) return;
        refreshed.current = true;
        const old = Date.now() / 1000 - STALE_SECONDS;
        for (const p of d.playlists.filter((x) => x.from_url && x.updated_at < old)) {
          // Не вышло обновить — остаётся прежний список.
          await nodeApi(`/api/iptv/playlists/${p.id}/refresh`, 'POST').then(reload, () => {});
        }
      })
      .catch((e) => !cancelled && setError(message(e)));
    return () => {
      cancelled = true;
    };
  }, [child, version]);

  const pageUrl = useCallback(
    (offset: number) => {
      const params = new URLSearchParams({ offset: String(offset) });
      if (playlist !== null) params.set('playlist', String(playlist));
      if (group !== null) params.set('group', group);
      if (search) params.set('q', search);
      if (onlyFavorite) params.set('favorite', 'true');
      return `/api/iptv/channels?${params}`;
    },
    [playlist, group, search, onlyFavorite],
  );

  useEffect(() => {
    const id = ++request.current;
    nodeApi(pageUrl(0))
      .then((d: Page) => {
        if (id !== request.current) return;
        setPage(d);
        setGroups(d.groups ?? []);
        setError('');
      })
      .catch((e) => id === request.current && setError(message(e)));
  }, [pageUrl, version]);

  const more = () => {
    if (!page) return;
    const id = request.current;
    nodeApi(pageUrl(page.channels.length))
      .then((d: Page) => {
        if (id === request.current) setPage({ ...page, channels: [...page.channels, ...d.channels] });
      })
      .catch((e) => setError(message(e)));
  };

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    setAddError('');
    if (!file && !url.trim()) {
      setAddError(t('Укажите адрес плейлиста или выберите файл.', 'Give a playlist address or choose a file.'));
      return;
    }
    setBusy(true);
    try {
      const body = file
        ? { name: name.trim() || file.name.replace(/\.[^.]+$/, ''), content: await file.text() }
        : { name: name.trim(), url: url.trim() };
      const res: { added: number; skipped: number } = await nodeApi('/api/iptv/playlists', 'POST', body);
      onNotify(
        t(`Добавлено каналов: ${res.added}`, `Channels added: ${res.added}`) +
          (res.skipped ? t(`, пропущено неподдерживаемых: ${res.skipped}`, `, unsupported skipped: ${res.skipped}`) : ''),
      );
      setAdding(false);
      setName('');
      setUrl('');
      setFile(null);
      reload();
    } catch (err) {
      setAddError(message(err));
    } finally {
      setBusy(false);
    }
  };

  const refresh = (p: Playlist) => {
    setBusy(true);
    nodeApi(`/api/iptv/playlists/${p.id}/refresh`, 'POST')
      .then(() => {
        onNotify(t('Плейлист обновлён', 'Playlist updated'));
        reload();
      })
      .catch((e) => setError(message(e)))
      .finally(() => setBusy(false));
  };

  const remove = (p: Playlist) => {
    setRemoveAsk(null);
    nodeApi(`/api/iptv/playlists/${p.id}`, 'DELETE')
      .then(() => {
        setPlaylist(null);
        setGroup(null);
        if (tv.item?.kind === 'iptv') tv.close();
        reload();
      })
      .catch((e) => setError(message(e)));
  };

  const mark = (c: IptvChannel, patch: { favorite?: boolean; child_allowed?: boolean }) => {
    nodeApi(`/api/iptv/channels/${c.id}`, 'PUT', patch)
      .then(() => {
        setPage((p) => p && { ...p, channels: p.channels.map((x) => (x.id === c.id ? { ...x, ...patch } : x)) });
        onChanged?.();
      })
      .catch((e) => setError(message(e)));
  };

  // Плеер сообщает, отвечает ли канал.
  useEffect(() => {
    const d = tv.dead;
    if (d) setPage((p) => p && { ...p, channels: p.channels.map((x) => (x.id === d.channel ? { ...x, dead: d.dead } : x)) });
  }, [tv.dead]);

  const hasPlaylists = child || !!playlists?.length;
  const nothingForChild = child && page !== null && page.total === 0 && !search && group === null && !onlyFavorite;
  if (nothingForChild) return <>{emptyForChild}</>;
  const selected = playlists?.find((p) => p.id === playlist) ?? null;

  return (
    <section className="space-y-3 scroll-mt-20" data-testid="iptv">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Телеканалы', 'TV channels')}</h2>
        {!child && (
          <button type="button" onClick={() => setAdding((v) => !v)} className="ms-btn-secondary text-xs" data-testid="iptv-add-open">
            <Icon name="plus" size={14} />
            <span>{t('Добавить плейлист', 'Add playlist')}</span>
          </button>
        )}
      </div>

      {adding && !child && (
        <form onSubmit={add} className="ms-card p-4 space-y-3" data-testid="iptv-add">
          <p className="text-xs text-[var(--text-secondary)]">
            {t('Свой плейлист M3U или M3U8: адрес или файл.', 'Your own M3U or M3U8 playlist: an address or a file.')}
          </p>
          <label className="block space-y-1 text-xs">
            <span>{t('Название', 'Name')}</span>
            <input value={name} onChange={(e) => setName(e.target.value)} maxLength={100} className="ms-input text-sm w-full" />
          </label>
          <label className="block space-y-1 text-xs">
            <span>{t('Адрес плейлиста', 'Playlist address')}</span>
            <input value={url} onChange={(e) => setUrl(e.target.value)} disabled={!!file} placeholder="http://" className="ms-input text-sm w-full" />
          </label>
          <div className="space-y-1 text-xs">
            <span>{t('Или файл', 'Or a file')}</span>
            <FilePick lang={lang} accept=".m3u,.m3u8,audio/x-mpegurl,text/plain" chosen={file?.name} onPick={(files) => setFile(files?.[0] ?? null)} />
          </div>
          {addError && <SoftNotice testId="iptv-add-error">{addError}</SoftNotice>}
          <div className="flex gap-2">
            <button type="submit" disabled={busy} className="ms-btn-primary text-xs disabled:opacity-50">
              {busy ? t('Загружаю…', 'Loading…') : t('Добавить', 'Add')}
            </button>
            <button type="button" onClick={() => setAdding(false)} className="ms-btn-ghost text-xs">
              {t('Отмена', 'Cancel')}
            </button>
          </div>
        </form>
      )}

      {error && (
        <SoftNotice testId="iptv-error">
          {error}{' '}
          <button type="button" onClick={reload} className="underline cursor-pointer">
            {t('Повторить', 'Retry')}
          </button>
        </SoftNotice>
      )}

      {playlists && !playlists.length && !child && !adding && (
        <p className="text-xs text-[var(--text-muted)]" data-testid="iptv-empty">
          {t('Плейлистов пока нет. Программа не добавляет свои каналы.', 'No playlists yet. The app adds no channels of its own.')}
        </p>
      )}

      {hasPlaylists && (
        <>
          <div className="flex flex-wrap items-center gap-2">
            {!child && playlists!.length > 0 && (
              <select
                aria-label={t('Плейлист', 'Playlist')}
                value={playlist ?? ''}
                onChange={(e) => {
                  setPlaylist(e.target.value ? Number(e.target.value) : null);
                  setGroup(null);
                }}
                className="ms-select text-xs max-w-[14rem]"
              >
                <option value="">{t('Все плейлисты', 'All playlists')}</option>
                {playlists!.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.channels})
                  </option>
                ))}
              </select>
            )}
            {selected?.from_url && (
              <button type="button" disabled={busy} onClick={() => refresh(selected)} className="ms-btn-ghost text-xs" data-testid="iptv-refresh">
                <Icon name="sync" size={14} />
                <span>{t('Обновить', 'Refresh')}</span>
              </button>
            )}
            {selected && (
              <button type="button" onClick={() => setRemoveAsk(selected)} className="ms-btn-ghost text-xs" data-testid="iptv-remove">
                <Icon name="trash" size={14} />
                <span>{t('Удалить плейлист', 'Delete playlist')}</span>
              </button>
            )}
            <select
              aria-label={t('Группа', 'Group')}
              value={group === null ? 'all' : `g:${group}`}
              onChange={(e) => setGroup(e.target.value === 'all' ? null : e.target.value.slice(2))}
              className="ms-select text-xs max-w-[14rem]"
            >
              <option value="all">{t('Все группы', 'All groups')}</option>
              {groups.map((g) => (
                <option key={g.name} value={`g:${g.name}`}>
                  {g.name || t('Без группы', 'No group')} ({g.count})
                </option>
              ))}
            </select>
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t('Найти канал…', 'Find a channel…')}
              aria-label={t('Найти канал', 'Find a channel')}
              className="ms-input text-sm max-w-[16rem]"
            />
            <label className="flex items-center gap-1.5 text-xs cursor-pointer">
              <input type="checkbox" checked={onlyFavorite} onChange={(e) => setOnlyFavorite(e.target.checked)} className="accent-[var(--accent)]" />
              <span>{t('Только избранные', 'Favourites only')}</span>
            </label>
          </div>

          {page && page.total === 0 && <p className="text-xs text-[var(--text-muted)]">{t('Ничего не найдено', 'Nothing found')}</p>}
          <ul className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-6 gap-3">
            {page?.channels.map((c) => (
              <li key={c.id} data-testid="iptv-channel" className="ms-card ms-interactive-card overflow-hidden flex flex-col min-w-0">
                <button
                  type="button"
                  data-cinema-card
                  onClick={() => tv.play(iptvItem(c))}
                  className="group block w-full text-left cursor-pointer"
                  aria-label={`${t('Смотреть', 'Watch')}: ${c.name}`}
                  aria-current={tv.item?.key === `iptv:${c.id}` ? 'true' : undefined}
                  title={c.name}
                >
                  <span className={`ms-poster-sheen relative block aspect-video overflow-hidden ${c.dead ? 'opacity-50 grayscale' : ''}`}>
                    <LetterArt name={shownName(c.name)} className="text-3xl" />
                    <span className="absolute right-1.5 bottom-1.5 w-8 h-8 rounded-full bg-black/60 text-white flex items-center justify-center" aria-hidden="true">
                      <Icon name="play" size={14} />
                    </span>
                  </span>
                  <span className="block px-2 pt-2 min-h-[3.4rem]">
                    <span className="block text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-snug break-words">{shownName(c.name)}</span>
                    <span className="block text-[11px] text-[var(--text-muted)] truncate">
                      {c.dead ? t('не отвечает', 'not responding') : c.group}
                      {c.addresses > 1 ? t(` · адресов: ${c.addresses}`, ` · addresses: ${c.addresses}`) : ''}
                    </span>
                  </span>
                </button>
                {!child && (
                  <div className="mt-auto flex items-center justify-between gap-1 px-2 pb-1.5">
                    <button
                      type="button"
                      onClick={() => mark(c, { favorite: !c.favorite })}
                      aria-pressed={c.favorite}
                      title={t('Избранный', 'Favourite')}
                      aria-label={`${t('Избранный', 'Favourite')}: ${c.name}`}
                      className={`ms-btn-ghost p-1.5 shrink-0 ${c.favorite ? 'text-[var(--accent)]' : 'text-[var(--text-muted)]'}`}
                    >
                      <Icon name="star" size={15} />
                    </button>
                    <label className="flex items-center gap-1 text-[11px] text-[var(--text-muted)] shrink-0 cursor-pointer" title={t('Показывать этот канал в детском профиле', 'Show this channel in the child profile')}>
                      <input type="checkbox" checked={c.child_allowed} onChange={(e) => mark(c, { child_allowed: e.target.checked })} className="accent-[var(--accent)]" />
                      <span>{t('детям', 'kids')}</span>
                    </label>
                  </div>
                )}
              </li>
            ))}
          </ul>
          {page && page.channels.length < page.total && (
            <button type="button" onClick={more} className="ms-btn-secondary text-xs" data-testid="iptv-more">
              {t(`Показать ещё (${page.channels.length} из ${page.total})`, `Show more (${page.channels.length} of ${page.total})`)}
            </button>
          )}
        </>
      )}

      {removeAsk && (
        <ChatConfirmDialog
          title={t('Удалить плейлист?', 'Delete the playlist?')}
          text={t(`«${removeAsk.name}» и его отметки будут удалены.`, `“${removeAsk.name}” and its marks will be deleted.`)}
          choices={[{ id: 'iptv-remove-yes', label: t('Удалить', 'Delete'), danger: true, onSelect: () => remove(removeAsk) }]}
          cancelLabel={t('Отмена', 'Cancel')}
          onCancel={() => setRemoveAsk(null)}
          testId="iptv-remove-dialog"
        />
      )}
    </section>
  );
};
