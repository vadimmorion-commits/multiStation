import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { errorText } from '../lib/humanError';
import { Lang } from '../types';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { Icon } from './Icons';
import { iptvItem, useTv } from './cinema/tvPlayer';
import { SoftNotice } from './SoftNotice';
import { FilePick } from './FilePick';
import { IptvShare } from './IptvShare';
import { LetterArt, parseChannelMeta } from './cinema/CinemaShowcase';
import { StyledSelect, type StyledSelectOption } from './StyledSelect';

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

  // Аккуратные подписи плейлистов с нумерацией дублирующихся имён (например, два «raw.githubusercontent.com»)
  const playlistOptions: StyledSelectOption[] = useMemo(() => {
    const list = playlists ?? [];
    const counts = new Map<string, number>();
    list.forEach((p) => counts.set(p.name, (counts.get(p.name) ?? 0) + 1));
    const seen = new Map<string, number>();
    const opts: StyledSelectOption[] = [
      { value: '', label: t('Все плейлисты', 'All playlists') },
    ];
    list.forEach((p) => {
      const dup = (counts.get(p.name) ?? 0) > 1;
      const idx = (seen.get(p.name) ?? 0) + 1;
      seen.set(p.name, idx);
      const isHostOnly = /^[a-z0-9.-]+\.[a-z]{2,}$/i.test(p.name.trim());
      opts.push({
        value: String(p.id),
        label: dup ? `${p.name} #${idx}` : p.name,
        sublabel: isHostOnly
          ? t(p.from_url ? 'Список по ссылке' : 'Из файла', p.from_url ? 'Remote playlist' : 'Local file')
          : undefined,
        badge: String(p.channels),
      });
    });
    return opts;
  }, [playlists, ru]);

  const groupOptions: StyledSelectOption[] = useMemo(
    () => [
      { value: 'all', label: t('Все группы', 'All groups') },
      ...groups.map((g) => ({
        value: `g:${g.name}`,
        label: g.name || t('Без группы', 'No group'),
        badge: String(g.count),
      })),
    ],
    [groups, ru],
  );

  const hasPlaylists = child || !!playlists?.length;
  const nothingForChild = child && page !== null && page.total === 0 && !search && group === null && !onlyFavorite;
  if (nothingForChild) return <>{emptyForChild}</>;
  const selected = playlists?.find((p) => p.id === playlist) ?? null;

  return (
    <section className="space-y-4 scroll-mt-20" data-testid="iptv">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Все каналы', 'All channels')}</h2>
          {page && (
            <span className="rounded-md bg-[var(--bg-subtle)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] tabular-nums">
              {page.total}
            </span>
          )}
        </div>
        {!child && (
          <button type="button" onClick={() => setAdding((v) => !v)} className="ms-btn-secondary text-xs" data-testid="iptv-add-open">
            <Icon name="plus" size={14} />
            <span>{t('Добавить плейлист', 'Add playlist')}</span>
          </button>
        )}
      </div>

      {adding && !child && (
        <form onSubmit={add} className="ms-card p-4 space-y-3 border border-[var(--accent)]/35" data-testid="iptv-add">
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

      {!child && (
        <IptvShare
          lang={lang}
          version={version}
          onNotify={onNotify}
          onLoaded={() => {
            setPlaylist(null);
            setGroup(null);
            reload();
          }}
        />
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
        <div className="ms-card p-6 text-center space-y-2 border border-dashed border-[var(--border-strong)]" data-testid="iptv-empty">
          <p className="text-xs text-[var(--text-secondary)]">
            {t('Плейлистов пока нет. Программа не добавляет свои каналы.', 'No playlists yet. The app adds no channels of its own.')}
          </p>
        </div>
      )}

      {hasPlaylists && (
        <>
          {/* Единая панель фильтров со стилизованными списками StyledSelect вместо системных <select> */}
          <div className="ms-card p-3 flex flex-wrap items-center gap-2 border border-[var(--border-hairline)]">
            {!child && playlists!.length > 0 && (
              <StyledSelect
                compact
                ariaLabel={t('Плейлист', 'Playlist')}
                value={playlist === null ? '' : String(playlist)}
                onChange={(v) => {
                  setPlaylist(v ? Number(v) : null);
                  setGroup(null);
                }}
                options={playlistOptions}
                className="min-w-[170px] max-w-full sm:max-w-[240px]"
              />
            )}
            <StyledSelect
              compact
              ariaLabel={t('Группа', 'Group')}
              value={group === null ? 'all' : `g:${group}`}
              onChange={(v) => setGroup(v === 'all' ? null : v.slice(2))}
              options={groupOptions}
              searchable={groups.length > 8}
              searchPlaceholder={t('Поиск группы…', 'Find group…')}
              className="min-w-[155px] max-w-full sm:max-w-[220px]"
            />
            <div className="relative flex-1 min-w-[180px] sm:max-w-[260px]">
              <Icon name="search" className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t('Найти канал…', 'Find a channel…')}
                aria-label={t('Найти канал', 'Find a channel')}
                className="ms-input text-xs w-full pl-8 min-h-[34px]"
              />
            </div>
            <label
              className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-medium cursor-pointer transition-colors min-h-[34px] ${
                onlyFavorite
                  ? 'border-[var(--accent)] bg-[var(--accent)]/15 text-[var(--accent)]'
                  : 'border-[var(--border-hairline)] bg-[var(--bg-hover)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
              }`}
            >
              <input
                type="checkbox"
                checked={onlyFavorite}
                onChange={(e) => setOnlyFavorite(e.target.checked)}
                className="accent-[var(--accent)]"
              />
              <span>{t('Только избранные', 'Favourites only')}</span>
            </label>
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
          </div>

          {page && page.total === 0 && (
            <div className="ms-card p-6 text-center text-xs text-[var(--text-muted)]">
              {t('Ничего не найдено', 'Nothing found')}
            </div>
          )}

          <ul className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-6 gap-3">
            {page?.channels.map((c) => {
              const parsed = parseChannelMeta(c.name);
              const sub = c.dead
                ? t('не отвечает', 'not responding')
                : [c.group, c.addresses > 1 ? t(`адресов: ${c.addresses}`, `addresses: ${c.addresses}`) : '']
                    .filter(Boolean)
                    .join(' · ');
              return (
                <li
                  key={c.id}
                  data-testid="iptv-channel"
                  className="ms-card ms-interactive-card overflow-hidden flex flex-col min-w-0 border border-[var(--border-hairline)] hover:border-[var(--border-strong)] transition-colors"
                >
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
                      <LetterArt name={parsed.cleanName} className="text-2xl sm:text-3xl" />
                      {parsed.tags.length > 0 && (
                        <span className="absolute left-1.5 top-1.5 flex flex-wrap gap-1 max-w-[calc(100%-12px)]">
                          {parsed.tags.slice(0, 2).map((tag) => (
                            <span
                              key={tag}
                              className="rounded-md bg-black/55 px-1.5 py-0.5 text-[10px] font-medium text-white/90 truncate max-w-[84px]"
                            >
                              {tag}
                            </span>
                          ))}
                        </span>
                      )}
                      <span className="absolute right-1.5 bottom-1.5 w-8 h-8 rounded-full bg-black/60 text-white flex items-center justify-center group-hover:bg-[var(--accent)] group-hover:text-[var(--accent-ink)] transition-colors" aria-hidden="true">
                        <Icon name="play" size={14} />
                      </span>
                    </span>
                    <span className="block px-2.5 pt-2.5 pb-1">
                      <span className="text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-4 break-words h-8">{parsed.cleanName}</span>
                      <span className="block h-4 mt-0.5 text-[11px] text-[var(--text-muted)] truncate">{sub || ' '}</span>
                    </span>
                  </button>
                  {!child && (
                    <div className="mt-auto flex items-center justify-between gap-1 px-2 pb-2 pt-0.5">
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
              );
            })}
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
