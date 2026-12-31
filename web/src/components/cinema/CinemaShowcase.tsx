// Витрина «Кинотеатра» — только из настоящего: видео медиатеки этого устройства и каналы своих плейлистов.
// Придуманного каталога, актёров и описаний нет; пустая полка не показывается.
import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../../api';
import { useModal } from '../../lib/useModal';
import { Lang, VideoItem } from '../../types';
import type { IptvChannel } from '../IptvPanel';
import { Icon } from '../Icons';
import { VideoThumb } from '../VideoThumb';
import { iptvItem, useTv } from './tvPlayer';

const CAROUSEL_KEY = 'multistation_cinema_carousel';
const SHELF = 12;
const FOLDER_SHELVES = 4;

const clock = (sec: number) => {
  const s = Math.max(0, Math.floor(sec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}` : `${m}:${String(s % 60).padStart(2, '0')}`;
};

export interface ParsedChannelMeta {
  /** Очищенное название канала для отображения (без служебных тегов плейлиста). */
  cleanName: string;
  /** Короткие теги, вынесенные из скобок: регион, качество, жанры (до 3 штук). */
  tags: string[];
}

/**
 * Разбирает служебный «мусор» из имён каналов M3U/IPTV плейлистов:
 *   «BCU TruMotion HD [RU] [ movies ]» → { cleanName: 'BCU TruMotion HD', tags: ['RU', 'movies'] }
 *   «Россия-24 (1080p) Ⓢ» → { cleanName: 'Россия-24', tags: ['1080p'] }
 *   «Название|2013|Жанр|Страна» → { cleanName: 'Название', tags: ['2013', 'Жанр'] }
 * Исходное поле `c.name` НЕ меняется и сохраняется в `title` / `aria-label`.
 */
export const parseChannelMeta = (raw: string): ParsedChannelMeta => {
  const tags: string[] = [];
  const pushTag = (v: string) => {
    const t = v.trim();
    if (!t || t.length > 22) return;
    if (!tags.some((x) => x.toLowerCase() === t.toLowerCase())) tags.push(t);
  };

  let s = raw
    .replace(/^\d+\.\s+/, '')
    .replace(/\s+\d{4}-\d\d-\d\d\s[\s\S]*$/, '')
    .replace(/[ⓈⓊⒽⒹ]+/gu, ' ')
    .trim();

  // «Название|2013|Жанр|Страна»
  if (s.includes('|')) {
    const parts = s.split('|').map((p) => p.trim()).filter(Boolean);
    if (parts.length > 1 && /\p{L}{2}/u.test(parts[0])) {
      s = parts[0];
      parts.slice(1, 3).forEach(pushTag);
    }
  }

  // Квадратные теги: [RU], [ movies; sport ], [Geo-blocked]
  s = s.replace(/\[([^\]]{1,48})\]/g, (_m, inner: string) => {
    inner.split(/[;,/|]/).forEach(pushTag);
    return ' ';
  });

  // Скобки с качеством / регионом / меткой потока: (1080p), (720p), (HD), (RU), (4K)
  s = s.replace(/\(([^)]{1,24})\)/g, (full, inner: string) => {
    const trimmed = inner.trim();
    if (/^(?:\d{3,4}p|4k|8k|hd|fhd|uhd|sd|hevc|h\.?26[45]|ru|en|ua|kz|by|geo[- ]?blocked|not 24\/7|adaptive|backup|alt)$/i.test(trimmed)) {
      pushTag(trimmed);
      return ' ';
    }
    return full;
  });

  // Чистим оборванные хвосты вида «[ movies» и двойные пробелы
  s = s.replace(/\s*\[[^\]]*$/g, '').replace(/\s{2,}/g, ' ').trim();

  const cleanName = (/\p{L}{2}|\p{N}{2}/u.test(s) ? s : raw).trim();
  return { cleanName, tags: tags.slice(0, 3) };
};

/** Название для показа: без номера в списке и служебных приписок плейлиста. Само имя канала не меняется. */
export const shownName = (name: string) => parseChannelMeta(name).cleanName;

/** Обложка-заглушка: буквы названия на спокойном градиенте, зависящем только от названия. */
export const LetterArt: React.FC<{ name: string; className?: string }> = ({ name, className = '' }) => {
  const words = name.replace(/[^\p{L}\p{N} ]+/gu, ' ').trim().split(/\s+/);
  const letters = (words.length > 1 ? words[0][0] + words[1][0] : (words[0] || '?').slice(0, 2)).toUpperCase();
  let hue = 0;
  for (const c of name) hue = (hue * 31 + c.codePointAt(0)!) % 360;
  return (
    <div
      aria-hidden="true"
      className={`w-full h-full flex items-center justify-center text-white/95 font-bold tracking-wider select-none relative overflow-hidden ${className}`}
      style={{
        background: `radial-gradient(90% 80% at 25% 20%, hsl(${hue} 48% 36%), transparent 72%), linear-gradient(135deg, hsl(${hue} 40% 24%), hsl(${(hue + 48) % 360} 44% 14%))`,
      }}
    >
      <span className="drop-shadow-sm">{letters}</span>
    </div>
  );
};

const Poster: React.FC<{ video: VideoItem; className?: string }> = ({ video, className = '' }) => {
  const [bad, setBad] = useState(false);
  if (video.poster && !bad)
    return <img src={video.poster} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => setBad(true)} className={`w-full h-full object-cover ${className}`} />;
  if (video.videoUrl) return <VideoThumb id={video.id} src={video.videoUrl} className={className} />;
  return <LetterArt name={video.title} className={className} />;
};

interface Props {
  lang: Lang;
  /** Вкладка «Кинотеатра»: свои видео или каналы. */
  part: 'video' | 'tv';
  child: boolean;
  videos: VideoItem[];
  /** Где остановились: по номеру видео, в секундах. */
  position: (video: VideoItem) => number;
  onPlayVideo: (id: string, fromStart?: boolean) => void;
  /** Растёт, когда каналы, отметки или «Недавние» изменились. */
  version: number;
  onCleared: () => void;
}

export const CinemaShowcase: React.FC<Props> = ({ lang, part, child, videos, position, onPlayVideo, version, onCleared }) => {
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const tv = useTv();
  const [recent, setRecent] = useState<IptvChannel[]>([]);
  const [favorite, setFavorite] = useState<IptvChannel[]>([]);
  const [details, setDetails] = useState<VideoItem | null>(null);
  const [carousel, setCarousel] = useState(() => localStorage.getItem(CAROUSEL_KEY) === '1');

  useEffect(() => {
    let cancelled = false;
    const get = (query: string, set: (list: IptvChannel[]) => void) =>
      nodeApi(`/api/iptv/channels?${query}`)
        .then((d: { channels: IptvChannel[] }) => !cancelled && set(d.channels.slice(0, SHELF)))
        // Без полки можно обойтись: ошибку узла покажет список каналов ниже.
        .catch(() => {});
    get('recent=true', setRecent);
    get('favorite=true', setFavorite);
    return () => {
      cancelled = true;
    };
  }, [child, version, tv.watched]);

  const library = child || part !== 'video' ? [] : videos;
  const seen = part === 'tv' ? recent : [];
  const liked = part === 'tv' ? favorite : [];
  const started = (v: VideoItem) => {
    const pos = position(v);
    return pos > 15 && (!v.durationSec || pos < v.durationSec - 10);
  };
  const watched = (v: VideoItem) => v.durationSec > 0 && position(v) >= v.durationSec - 10;
  const continued = library.filter(started).slice(0, SHELF);
  const newest = [...library].sort((a, b) => b.dateIso.localeCompare(a.dateIso)).slice(0, SHELF);
  const folders = new Map<string, VideoItem[]>();
  library.forEach((v) => v.folder && folders.set(v.folder, [...(folders.get(v.folder) ?? []), v]));
  const byFolder = [...folders]
    .filter(([, list]) => list.length > 1 && list.length < library.length)
    .sort((a, b) => b[1].length - a[1].length)
    .slice(0, FOLDER_SHELVES);

  /** Что собираются забыть: один канал или все. Без «да» ничего не происходит. */
  const [forgetting, setForgetting] = useState<IptvChannel | 'all' | null>(null);
  const forget = () => {
    const what = forgetting;
    if (!what) return;
    setForgetting(null);
    nodeApi(what === 'all' ? '/api/iptv/history' : `/api/iptv/channels/${what.id}/history`, 'DELETE').then(() => {
      setRecent((list) => (what === 'all' ? [] : list.filter((c) => c.id !== what.id)));
      onCleared();
    }, () => {});
  };

  const meta = (v: VideoItem) => [v.durationSec ? clock(v.durationSec) : '', v.folder, v.codec.toUpperCase()].filter(Boolean).join(' · ');

  const videoCard = (v: VideoItem) => (
    <li key={v.id} className="w-48 sm:w-60 shrink-0 snap-start">
      <button
        type="button"
        data-cinema-card
        data-testid="cinema-video"
        onClick={() => setDetails(v)}
        className="ms-card ms-interactive-card group w-full overflow-hidden text-left cursor-pointer border border-[var(--border-hairline)] hover:border-[var(--border-strong)] transition-colors"
      >
        <span className="ms-poster-sheen relative block aspect-video bg-black overflow-hidden">
          <Poster video={v} />
          {watched(v) && (
            <span className="absolute top-1.5 right-1.5 px-1.5 py-0.5 rounded-md bg-black/70 text-white text-[10px] font-medium">{t('Просмотрено', 'Watched')}</span>
          )}
          {started(v) && v.durationSec > 0 && (
            <span className="absolute bottom-0 inset-x-0 h-[3px] bg-white/30">
              <span className="block h-full bg-[var(--accent)]" style={{ width: `${Math.min(100, (position(v) / v.durationSec) * 100)}%` }} />
            </span>
          )}
        </span>
        <span className="block p-2.5">
          <span className="text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-4 break-words h-8">{v.title}</span>
          <span className="block h-4 mt-0.5 text-[11px] text-[var(--text-muted)] tabular-nums">{v.durationSec > 0 ? clock(v.durationSec) : ''}</span>
        </span>
      </button>
    </li>
  );

  const channelCard = (c: IptvChannel, forgettable = false) => {
    const parsed = parseChannelMeta(c.name);
    const subtitle = c.dead
      ? t('не отвечает', 'not responding')
      : [c.group, ...parsed.tags].filter(Boolean).join(' · ');
    return (
      <li key={c.id} className="relative w-40 sm:w-48 shrink-0 snap-start">
        {forgettable && !child && (
          <button
            type="button"
            onClick={() => setForgetting(c)}
            className="absolute top-1.5 right-1.5 z-10 w-7 h-7 rounded-full bg-black/65 text-white flex items-center justify-center cursor-pointer hover:bg-black/90 transition-colors"
            aria-label={`${t('Забыть', 'Forget')}: ${c.name}`}
            title={t('Убрать из «Продолжить смотреть»', 'Remove from “Continue watching”')}
            data-testid="cinema-forget"
          >
            <Icon name="x" size={13} />
          </button>
        )}
        <button
          type="button"
          data-cinema-card
          data-testid="cinema-channel"
          onClick={() => tv.play(iptvItem(c))}
          aria-label={`${t('Смотреть', 'Watch')}: ${c.name}`}
          aria-current={tv.item?.key === `iptv:${c.id}` ? 'true' : undefined}
          className="ms-card ms-interactive-card w-full overflow-hidden text-left cursor-pointer border border-[var(--border-hairline)] hover:border-[var(--border-strong)] transition-colors"
          title={c.name}
        >
          <span className={`ms-poster-sheen relative block aspect-video overflow-hidden ${c.dead ? 'opacity-50 grayscale' : ''}`}>
            <LetterArt name={parsed.cleanName} className="text-2xl" />
            <span className="absolute left-1.5 bottom-1.5 px-1.5 py-0.5 rounded-md bg-black/60 text-white text-[10px] font-medium">
              {t('ТВ', 'TV')}
            </span>
          </span>
          {/* Точка будущего подключения телепрограммы (EPG): строка под названием пока показывает группу/теги */}
          <span className="block p-2.5">
            <span className="text-xs font-semibold text-[var(--text-primary)] line-clamp-2 leading-4 break-words h-8">{parsed.cleanName}</span>
            <span className="block h-4 mt-0.5 text-[11px] text-[var(--text-muted)] truncate">{subtitle || ' '}</span>
          </span>
        </button>
      </li>
    );
  };

  // Крупный баннер: что продолжить, иначе что смотрели, иначе самое новое.
  const hero: { video?: VideoItem; channel?: IptvChannel } | null = continued[0]
    ? { video: continued[0] }
    : seen[0]
      ? { channel: seen[0] }
      : liked[0]
        ? { channel: liked[0] }
        : newest[0]
          ? { video: newest[0] }
          : null;

  const heroMeta = hero?.channel ? parseChannelMeta(hero.channel.name) : null;

  return (
    <div className="space-y-5 empty:hidden" data-testid="cinema-showcase">
      {hero && !tv.item && (
        <section
          className="ms-card overflow-hidden relative border border-[var(--border-hairline)]"
          data-testid="cinema-hero"
          aria-label={t('Сейчас', 'Featured')}
        >
          <div className="relative h-40 sm:h-52 lg:h-60 bg-black">
            {hero.video ? (
              <Poster video={hero.video} />
            ) : (
              <LetterArt name={heroMeta!.cleanName} className="text-7xl sm:text-8xl opacity-90" />
            )}
            <div className="absolute inset-0 bg-gradient-to-t from-black/85 via-black/35 to-black/10" />
            <div className="absolute inset-x-0 bottom-0 p-4 sm:p-5 flex flex-col sm:flex-row sm:items-end justify-between gap-3 text-white">
              <div className="min-w-0 space-y-1">
                <div className="inline-flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wider text-white/80">
                  <span>
                    {hero.video
                      ? started(hero.video)
                        ? t('Продолжить просмотр', 'Continue watching')
                        : t('Новое в медиатеке', 'New in your library')
                      : seen[0]
                        ? t('Вы смотрели', 'Recently watched')
                        : t('Избранный канал', 'Favourite channel')}
                  </span>
                </div>
                <h2
                  className="text-lg sm:text-2xl font-bold leading-tight line-clamp-2 break-words"
                  title={hero.video?.title ?? hero.channel!.name}
                >
                  {hero.video?.title ?? heroMeta!.cleanName}
                </h2>
                <div className="flex flex-wrap items-center gap-1.5 text-xs text-white/80">
                  {hero.video ? (
                    <span className="tabular-nums">{meta(hero.video)}</span>
                  ) : (
                    <>
                      {hero.channel!.group && <span>{hero.channel!.group}</span>}
                      {heroMeta!.tags.map((tag) => (
                        <span key={tag} className="rounded-md bg-white/15 px-1.5 py-0.5 text-[10px] font-medium">
                          {tag}
                        </span>
                      ))}
                    </>
                  )}
                </div>
              </div>
              <div className="flex flex-wrap gap-2 shrink-0">
                <button
                  type="button"
                  data-cinema-card
                  data-testid="cinema-hero-play"
                  onClick={() => (hero.video ? onPlayVideo(hero.video.id) : tv.play(iptvItem(hero.channel!)))}
                  className="ms-btn-primary text-xs"
                >
                  <Icon name="play" size={14} />
                  <span>{hero.video && started(hero.video) ? t(`Продолжить с ${clock(position(hero.video))}`, `Resume at ${clock(position(hero.video))}`) : t('Смотреть', 'Play')}</span>
                </button>
                {hero.video && (
                  <button type="button" data-cinema-card onClick={() => setDetails(hero.video!)} className="ms-btn-secondary text-xs">
                    <Icon name="info" size={14} />
                    <span>{t('Подробнее', 'Details')}</span>
                  </button>
                )}
              </div>
            </div>
          </div>
        </section>
      )}

      {(continued.length > 0 || seen.length > 0) && (
        <Shelf
          lang={lang}
          title={t('Продолжить смотреть', 'Continue watching')}
          testId="shelf-continue"
          action={
            !child && seen.length > 0 ? (
              <button type="button" onClick={() => setForgetting('all')} className="ms-btn-ghost text-[11px]" data-testid="cinema-clear-recent">
                {t('Забыть все', 'Forget all')}
              </button>
            ) : null
          }
        >
          {continued.map(videoCard)}
          {seen.map((c) => channelCard(c, true))}
        </Shelf>
      )}

      {liked.length > 0 && (
        <Shelf lang={lang} title={t('Избранные каналы', 'Favourite channels')} testId="shelf-favorite">
          {liked.map((c) => channelCard(c))}
        </Shelf>
      )}

      {newest.length > 0 &&
        (carousel ? (
          <Carousel
            lang={lang}
            title={t('Новое в медиатеке', 'New in your library')}
            videos={newest}
            onOpen={setDetails}
            toggle={<CarouselToggle lang={lang} on={carousel} onChange={setCarousel} />}
          />
        ) : (
          <Shelf lang={lang} title={t('Новое в медиатеке', 'New in your library')} testId="shelf-new" action={<CarouselToggle lang={lang} on={carousel} onChange={setCarousel} />}>
            {newest.map(videoCard)}
          </Shelf>
        ))}

      {byFolder.map(([folder, list]) => (
        <Shelf key={folder} lang={lang} title={`${t('Подборка', 'Collection')}: ${folder}`} testId="shelf-folder">
          {list.slice(0, SHELF).map(videoCard)}
        </Shelf>
      ))}

      {forgetting && (
        <Confirm
          lang={lang}
          title={
            forgetting === 'all'
              ? t('Забыть все недавние каналы?', 'Forget all recent channels?')
              : t(`Забыть канал «${forgetting.name}»?`, `Forget the channel “${forgetting.name}”?`)
          }
          text={t('Он исчезнет из «Продолжить смотреть». Плейлист и избранное не меняются.', 'It disappears from “Continue watching”. The playlist and favourites stay.')}
          ok={t('Забыть', 'Forget')}
          onCancel={() => setForgetting(null)}
          onConfirm={forget}
        />
      )}

      {details && (
        <VideoDetails
          lang={lang}
          video={details}
          position={position(details)}
          started={started(details)}
          watched={watched(details)}
          similar={library.filter((v) => v.id !== details.id && v.folder && v.folder === details.folder).slice(0, 4)}
          onOpen={setDetails}
          onPlay={(fromStart) => {
            setDetails(null);
            onPlayVideo(details.id, fromStart);
          }}
          onClose={() => setDetails(null)}
        />
      )}
    </div>
  );
};

/** Полка: стрелки по краям, колесо мыши и перетаскивание. Колесо листает страницу, когда полке листаться некуда. */
const Shelf: React.FC<{ lang: Lang; title: string; testId: string; action?: React.ReactNode; children: React.ReactNode }> = ({ lang, title, testId, action, children }) => {
  const track = useRef<HTMLUListElement>(null);
  const [can, setCan] = useState({ back: false, forward: false });
  const drag = useRef<{ x: number; left: number; moved: boolean } | null>(null);
  const measure = () => {
    const el = track.current;
    if (!el) return;
    const back = el.scrollLeft > 4;
    const forward = el.scrollLeft + el.clientWidth < el.scrollWidth - 4;
    setCan((now) => (now.back === back && now.forward === forward ? now : { back, forward }));
  };
  useEffect(() => {
    const el = track.current!;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    // Не через onWheel: там нельзя отменить прокрутку страницы.
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      const room = e.deltaY > 0 ? el.scrollWidth - el.clientWidth - el.scrollLeft : el.scrollLeft;
      if (room <= 4) return;
      e.preventDefault();
      el.scrollBy({ left: e.deltaY * 1.5 });
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => {
      observer.disconnect();
      el.removeEventListener('wheel', wheel);
    };
  }, [children]);
  const scroll = (dir: number) => track.current!.scrollBy({ left: dir * track.current!.clientWidth * 0.8, behavior: 'smooth' });
  const arrow = 'hidden sm:flex absolute top-1/2 -translate-y-1/2 z-20 w-10 h-10 rounded-full bg-black/75 border border-white/15 text-white items-center justify-center shadow-xl cursor-pointer hover:bg-black transition-colors';
  return (
    <section className="space-y-2" data-testid={testId}>
      <div className="flex items-center justify-between gap-2 min-h-8">
        <h2 className="text-base font-semibold text-[var(--text-primary)] min-w-0 truncate">{title}</h2>
        <div className="flex items-center gap-1 shrink-0">{action}</div>
      </div>
      <div className="relative">
        <ul
          ref={track}
          data-shelf-track
          className="flex gap-3 overflow-x-auto no-scrollbar snap-x py-1 -mx-1 px-1 select-none"
          onScroll={measure}
          onPointerDown={(e) => {
            // Палец листает сам; мышью — тащим.
            if (e.pointerType === 'mouse' && e.button === 0) drag.current = { x: e.clientX, left: e.currentTarget.scrollLeft, moved: false };
          }}
          onPointerMove={(e) => {
            const d = drag.current;
            if (!d || !(e.buttons & 1)) return;
            const dx = e.clientX - d.x;
            if (!d.moved && Math.abs(dx) < 6) return;
            if (!d.moved) {
              d.moved = true;
              e.currentTarget.style.scrollSnapType = 'none';
              e.currentTarget.setPointerCapture(e.pointerId);
            }
            e.currentTarget.scrollLeft = d.left - dx;
          }}
          onPointerUp={(e) => {
            e.currentTarget.style.scrollSnapType = '';
          }}
          onClickCapture={(e) => {
            // Отпускание после перетаскивания — не выбор карточки.
            if (drag.current?.moved) {
              e.preventDefault();
              e.stopPropagation();
            }
            drag.current = null;
          }}
        >
          {children}
        </ul>
        {can.back && (
          <button type="button" onClick={() => scroll(-1)} className={`${arrow} left-1`} aria-label={lang === 'ru' ? `Назад по полке «${title}»` : `Scroll “${title}” back`}>
            <Icon name="chevron-left" size={20} />
          </button>
        )}
        {can.forward && (
          <button type="button" onClick={() => scroll(1)} className={`${arrow} right-1`} aria-label={lang === 'ru' ? `Дальше по полке «${title}»` : `Scroll “${title}” forward`}>
            <Icon name="chevron-right" size={20} />
          </button>
        )}
      </div>
    </section>
  );
};

/** Вопрос перед тем, что нельзя вернуть. */
const Confirm: React.FC<{ lang: Lang; title: string; text: string; ok: string; onCancel: () => void; onConfirm: () => void }> = ({ lang, title, text, ok, onCancel, onConfirm }) => {
  const modal = useModal(onCancel, title);
  return (
    <div {...modal} onClick={onCancel} className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-center justify-center p-4 outline-none" data-testid="cinema-confirm">
      <div onClick={(e) => e.stopPropagation()} className="ms-card w-full max-w-sm p-5 space-y-4 shadow-2xl">
        <div className="space-y-1">
          <h3 className="text-sm font-semibold text-[var(--text-primary)] break-words">{title}</h3>
          <p className="text-xs text-[var(--text-secondary)]">{text}</p>
        </div>
        <div className="flex justify-end gap-2">
          <button type="button" data-autofocus onClick={onCancel} className="ms-btn-secondary text-xs">
            {lang === 'ru' ? 'Отмена' : 'Cancel'}
          </button>
          <button type="button" onClick={onConfirm} className="ms-btn-primary text-xs" data-testid="cinema-confirm-ok">
            {ok}
          </button>
        </div>
      </div>
    </div>
  );
};

const CarouselToggle: React.FC<{ lang: Lang; on: boolean; onChange: (on: boolean) => void }> = ({ lang, on, onChange }) => (
  <button
    type="button"
    aria-pressed={on}
    onClick={() => {
      localStorage.setItem(CAROUSEL_KEY, on ? '0' : '1');
      onChange(!on);
    }}
    className={`ms-btn-ghost text-[11px] ${on ? 'text-[var(--accent)]' : ''}`}
    data-testid="cinema-carousel-toggle"
  >
    {lang === 'ru' ? 'Карусель' : 'Carousel'}
  </button>
);

/** Объёмная карусель обложек: выбранная посередине, соседние повёрнуты. */
const Carousel: React.FC<{ lang: Lang; title: string; videos: VideoItem[]; onOpen: (v: VideoItem) => void; toggle: React.ReactNode }> = ({ lang, title, videos, onOpen, toggle }) => {
  // Начинаем с середины: обложки видны с обеих сторон.
  const [index, setIndex] = useState(() => Math.floor((videos.length - 1) / 2));
  const current = Math.min(index, videos.length - 1);
  const step = (dir: number) => setIndex(Math.max(0, Math.min(videos.length - 1, current + dir)));
  const ru = lang === 'ru';
  return (
    <section className="space-y-2" data-testid="shelf-carousel">
      <div className="flex items-center justify-between gap-2 min-h-8">
        <h2 className="text-base font-semibold text-[var(--text-primary)] truncate">{title}</h2>
        {toggle}
      </div>
      <div
        className="relative h-36 sm:h-48 overflow-hidden [perspective:900px]"
        onKeyDown={(e) => {
          if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
          e.preventDefault();
          step(e.key === 'ArrowLeft' ? -1 : 1);
        }}
      >
        {videos.map((v, i) => {
          const offset = i - current;
          if (Math.abs(offset) > 3) return null;
          return (
            <button
              key={v.id}
              type="button"
              tabIndex={offset ? -1 : 0}
              aria-label={v.title}
              onClick={() => (offset ? setIndex(i) : onOpen(v))}
              className="absolute left-1/2 top-2 w-52 sm:w-72 aspect-video rounded-xl overflow-hidden bg-black border border-[var(--border-strong)] shadow-xl cursor-pointer transition-[transform,opacity] duration-300 motion-reduce:transition-none"
              style={{
                transform: `translateX(calc(-50% + ${offset * 42}%)) rotateY(${offset ? (offset < 0 ? 38 : -38) : 0}deg) scale(${offset ? 0.78 : 1})`,
                zIndex: 10 - Math.abs(offset),
              }}
            >
              <Poster video={v} />
              {/* Дальние темнее, а не прозрачнее: сквозь обложку не должна просвечивать следующая. */}
              <span className="absolute inset-0 bg-black transition-opacity duration-300" style={{ opacity: Math.abs(offset) * 0.25 }} />
            </button>
          );
        })}
      </div>
      <div className="flex items-center justify-center gap-3">
        <button type="button" onClick={() => step(-1)} disabled={current === 0} className="ms-btn-ghost p-2 disabled:opacity-40" aria-label={ru ? 'Предыдущее' : 'Previous'}>
          <Icon name="chevron-left" size={16} />
        </button>
        <div className="text-xs text-[var(--text-primary)] text-center min-w-0 max-w-[60%] truncate">{videos[current]?.title}</div>
        <button type="button" onClick={() => step(1)} disabled={current === videos.length - 1} className="ms-btn-ghost p-2 disabled:opacity-40" aria-label={ru ? 'Следующее' : 'Next'}>
          <Icon name="chevron-right" size={16} />
        </button>
      </div>
    </section>
  );
};

interface DetailsProps {
  lang: Lang;
  video: VideoItem;
  position: number;
  started: boolean;
  watched: boolean;
  similar: VideoItem[];
  onOpen: (v: VideoItem) => void;
  onPlay: (fromStart: boolean) => void;
  onClose: () => void;
}

/** Карточка видео: только то, что известно о файле. */
const VideoDetails: React.FC<DetailsProps> = ({ lang, video, position, started, watched, similar, onOpen, onPlay, onClose }) => {
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const modal = useModal(onClose, video.title);
  const rows: [string, string][] = [
    [t('Папка', 'Folder'), video.folder],
    [t('Длительность', 'Duration'), video.durationSec ? clock(video.durationSec) : ''],
    [t('Формат', 'Format'), video.codec.toUpperCase()],
    [t('Качество', 'Quality'), video.resolution],
    [t('Размер', 'Size'), video.size],
    [t('Дата файла', 'File date'), video.dateIso.slice(0, 10)],
  ];
  return (
    <div {...modal} onClick={onClose} data-testid="cinema-details" className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-end sm:items-center justify-center p-3 sm:p-4 outline-none">
      <div onClick={(e) => e.stopPropagation()} className="ms-card w-full max-w-lg max-h-[88vh] overflow-y-auto shadow-2xl">
        <div className="relative aspect-video bg-black">
          <Poster video={video} />
          <button type="button" onClick={onClose} className="absolute top-2 right-2 w-9 h-9 rounded-full bg-black/65 text-white flex items-center justify-center cursor-pointer" aria-label={t('Закрыть', 'Close')}>
            <Icon name="x" size={16} />
          </button>
        </div>
        <div className="p-4 space-y-3">
          <div className="space-y-1">
            <h3 className="text-base font-semibold text-[var(--text-primary)] break-words">{video.title}</h3>
            {(watched || started) && (
              <p className="text-xs text-[var(--text-secondary)] tabular-nums">
                {watched ? t('Просмотрено', 'Watched') : t(`Остановились на ${clock(position)}`, `Stopped at ${clock(position)}`)}
              </p>
            )}
          </div>
          <div className="flex flex-wrap gap-2">
            <button type="button" data-autofocus onClick={() => onPlay(watched)} className="ms-btn-primary text-xs">
              <Icon name="play" size={14} />
              <span>{started ? t('Продолжить', 'Resume') : t('Смотреть', 'Play')}</span>
            </button>
            {started && (
              <button type="button" onClick={() => onPlay(true)} className="ms-btn-secondary text-xs">
                {t('С начала', 'From the start')}
              </button>
            )}
          </div>
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs">
            {rows
              .filter(([, value]) => value)
              .map(([name, value]) => (
                <React.Fragment key={name}>
                  <dt className="text-[var(--text-muted)]">{name}</dt>
                  <dd className="text-[var(--text-primary)] break-words">{value}</dd>
                </React.Fragment>
              ))}
          </dl>
          {similar.length > 0 && (
            <div className="space-y-2">
              <h4 className="text-xs font-semibold text-[var(--text-secondary)]">{t('Из той же папки', 'From the same folder')}</h4>
              <ul className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                {similar.map((v) => (
                  <li key={v.id}>
                    <button type="button" onClick={() => onOpen(v)} className="w-full text-left cursor-pointer space-y-1 rounded-lg">
                      <span className="block aspect-video rounded-lg overflow-hidden bg-black">
                        <Poster video={v} />
                      </span>
                      <span className="text-[11px] text-[var(--text-primary)] line-clamp-2 break-words">{v.title}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
