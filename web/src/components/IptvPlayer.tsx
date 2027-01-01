import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { Lang } from '../types';
import { Icon } from './Icons';
import type { TvItem } from './cinema/tvPlayer';
import { engineError } from './cinema/engine';
import { ConverterOffer } from './cinema/ConverterOffer';

/** Запас перед началом показа и предел ожидания этого запаса. */
const START_BUFFER_SEC = 7;
const START_WAIT_MS = 10_000;
/** Картинка стоит дольше этого — переподключаемся. */
const STALL_MS = 15_000;
/** Столько раз пробуем тот же адрес, прежде чем перейти к следующему. */
const RETRIES = 2;
/** Канал уже шёл и оборвался: серверы часто отказывают на полминуты, поэтому столько не сдаёмся. */
const PATIENCE_MS = 90_000;
/** Столько раз подряд плееру HLS просить сервер снова, не бросая уже накопленное. */
const HLS_RETRIES = 8;

/** Столько пауз на накопление — и подсказываем проверить сеть. */
const STUTTERS_HINT = 3;

/** Место в фильмах: по названию (номера каналов меняются при обновлении списка). У прямого эфира места нет. */
const PLACES_KEY = 'multistation_tv_places';
/** Адреса, картинку которых окно не разбирает: с конвертером они сразу идут через него. */
const CONVERT_KEY = 'multistation_tv_convert';
const needConvert = (): number[] => {
  try {
    return JSON.parse(localStorage.getItem(CONVERT_KEY) || '[]');
  } catch {
    return [];
  }
};
const keepConvert = (id: number) => localStorage.setItem(CONVERT_KEY, JSON.stringify([...needConvert().filter((x) => x !== id), id].slice(-500)));
/** Короче — это не фильм, а кусок эфира или ролик: запоминать нечего. */
const FILM_SEC = 600;
const places = (): Record<string, number> => {
  try {
    return JSON.parse(localStorage.getItem(PLACES_KEY) || '{}');
  } catch {
    return {};
  }
};
const keepPlace = (title: string, seconds: number | null) => {
  const all = places();
  delete all[title];
  // Последние 200: самые старые вытесняются.
  const rest = Object.entries(all).slice(-199);
  if (seconds !== null) rest.push([title, Math.floor(seconds)]);
  localStorage.setItem(PLACES_KEY, JSON.stringify(Object.fromEntries(rest)));
};
const clock = (s: number) => `${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

type Status = 'connecting' | 'buffering' | 'playing' | 'reconnecting' | 'failed';

/** Один адрес канала: проверяет его и говорит, чем играть. */
type Source = { id: number; open: () => Promise<{ kind: string; url: string }> };

/** Адреса, которые отвечают, но здесь не показываются (например, чересстрочные): в другой раз пробуем их последними. */
const BAD_KEY = 'multistation_tv_bad';
const badSources = (): number[] => {
  try {
    return JSON.parse(localStorage.getItem(BAD_KEY) || '[]');
  } catch {
    return [];
  }
};
const markBad = (id: number, bad: boolean) => {
  if (id < 0) return;
  const rest = badSources().filter((x) => x !== id);
  localStorage.setItem(BAD_KEY, JSON.stringify((bad ? [...rest, id] : rest).slice(-500)));
};

interface Props {
  lang: Lang;
  item: TvItem;
  /** Маленькое окно в углу поверх другого раздела. */
  mini: boolean;
  onClose: () => void;
  onExpand: () => void;
  onDead: (channel: number, dead: boolean) => void;
  onOpenElsewhere?: () => void;
}

async function sourcesOf(item: TvItem): Promise<Source[]> {
  if (item.kind === 'engine') {
    const url = `/api/engine/stream/${item.session}?file=${item.file}`;
    return [{ id: -1, open: async () => ({ kind: item.play, url }) }];
  }
  const d: { sources: number[] } = await nodeApi(`/api/iptv/channels/${item.channel}/sources`);
  const bad = new Set(badSources());
  return [...d.sources]
    .sort((a, b) => Number(bad.has(a)) - Number(bad.has(b)))
    .map((id) => ({ id, open: () => nodeApi(`/api/iptv/play/${id}${needConvert().includes(id) ? '?convert=1' : ''}`, 'POST') }));
}

/**
 * Подключает поток к `<video>`. Возвращает отключение. Библиотеки грузятся только здесь.
 * `onEnd` — источник закрыл непрерывный поток: уже полученное ещё нужно доиграть.
 */
async function attach(
  video: HTMLVideoElement,
  kind: string,
  url: string,
  onError: (format: boolean) => void,
  onEnd: () => void,
): Promise<() => void> {
  if (kind === 'hls') {
    const { default: Hls } = await import('hls.js');
    if (Hls.isSupported()) {
      const hls = new Hls({
        enableWorker: false,
        lowLatencyMode: false,
        liveSyncDuration: 8,
        liveMaxLatencyDuration: 45,
        maxBufferLength: 30,
        backBufferLength: 30,
      });
      let recovered = false;
      let parsed = false;
      let retries = 0;
      let later: number | undefined;
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        parsed = true;
      });
      // Фильм или эфир: у эфира длительность — только окно плейлиста.
      hls.on(Hls.Events.LEVEL_LOADED, (_e, data) => {
        video.dataset.vod = data.details.live ? '' : '1';
      });
      hls.on(Hls.Events.FRAG_BUFFERED, () => {
        retries = 0;
      });
      hls.on(Hls.Events.ERROR, (_e, data) => {
        if (!data.fatal) return;
        // Временный отказ сервера посреди передачи: просим снова, накопленное тем временем играет.
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR && parsed && retries < HLS_RETRIES) {
          retries += 1;
          window.clearTimeout(later);
          later = window.setTimeout(() => hls.startLoad(), 4000);
          return;
        }
        if (data.type === Hls.ErrorTypes.MEDIA_ERROR && !recovered) {
          recovered = true;
          hls.recoverMediaError();
          return;
        }
        onError(data.type === Hls.ErrorTypes.MEDIA_ERROR);
      });
      hls.loadSource(url);
      hls.attachMedia(video);
      return () => {
        window.clearTimeout(later);
        delete video.dataset.vod;
        hls.destroy();
      };
    }
  } else if (kind === 'dash') {
    const { MediaPlayer } = await import('dashjs');
    const player = MediaPlayer().create();
    // Часы по сторонним серверам не сверяем: программа никуда лишнего не обращается.
    player.updateSettings({ streaming: { utcSynchronization: { enabled: false }, buffer: { bufferTimeDefault: 20, bufferToKeep: 30 } } });
    player.on('error', () => onError(false));
    player.on('playbackError', () => onError(true));
    player.on('streamInitialized', () => {
      video.dataset.vod = player.isDynamic() ? '' : '1';
    });
    player.initialize(video, new URL(url, window.location.href).href, false);
    return () => {
      delete video.dataset.vod;
      player.destroy();
    };
  } else if (kind === 'ts') {
    const { default: mpegts } = await import('mpegts.js');
    if (mpegts.isSupported()) {
      const player = mpegts.createPlayer(
        { type: 'mpegts', isLive: true, url: new URL(url, window.location.href).href },
        {
          enableWorker: false,
          enableStashBuffer: true,
          stashInitialSize: 1024 * 1024,
          liveBufferLatencyChasing: false,
          lazyLoad: false,
          autoCleanupSourceBuffer: true,
        },
      );
      player.on(mpegts.Events.ERROR, (type: string) => onError(type === mpegts.ErrorTypes.MEDIA_ERROR));
      player.on(mpegts.Events.LOADING_COMPLETE, onEnd);
      player.attachMediaElement(video);
      player.load();
      return () => player.destroy();
    }
  }
  // 3 — не смог разобрать, 4 — такой формат не играет.
  const failed = () => onError((video.error?.code ?? 0) >= 3);
  video.addEventListener('error', failed);
  video.src = url;
  return () => {
    video.removeEventListener('error', failed);
    video.removeAttribute('src');
    video.load();
  };
}

export const IptvPlayer: React.FC<Props> = ({ lang, item, mini, onClose, onExpand, onDead, onOpenElsewhere }) => {
  const t = (r: string, e: string) => (lang === 'ru' ? r : e);
  const videoRef = useRef<HTMLVideoElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<Status>('connecting');
  const [address, setAddress] = useState(1);
  const [total, setTotal] = useState(1);
  /** Хоть один адрес ответил: тогда дело не в сервере, а в формате или обрыве. */
  const [answered, setAnswered] = useState(false);
  /** Канал Ace Stream не открылся из-за движка: что именно. */
  const [problem, setProblem] = useState('');
  /** Окно не разобрало картинку: тогда уместно предложить конвертер. */
  const [undecoded, setUndecoded] = useState(false);
  /** С какого места продолжили фильм. */
  const [resumed, setResumed] = useState(0);
  /** Канал успел показаться: тогда это обрыв, а не формат. */
  const [broke, setBroke] = useState(false);
  const [run, setRun] = useState(0);
  const [stutters, setStutters] = useState(0);
  /** Файл с перемоткой: переподключение начинало бы его сначала, поэтому играем как обычное видео. */
  const file = item.kind === 'engine' && !item.live;
  const channel = item.kind === 'iptv' ? item.channel : null;

  useEffect(() => {
    boxRef.current?.scrollIntoView({ block: 'nearest' });
  }, []);

  useEffect(() => {
    const video = videoRef.current!;
    let stopped = false;
    let detach: (() => void) | null = null;
    let timer: number | undefined;
    let sources: Source[] = [];
    let index = 0;
    let attempts = 0;
    /** Сеанс Ace Stream этого канала: закрываем, когда плеер закрыт. */
    let ace = '';
    /** Когда картинка шла последний раз. */
    let shown = 0;
    const patient = () => shown > 0 && Date.now() - shown < PATIENCE_MS;

    /** `hls` или `file` с конечной длиной — фильм: его можно продолжить. */
    let kind = '';
    const film = () =>
      Number.isFinite(video.duration) && video.duration > FILM_SEC && (kind === 'hls' || kind === 'dash' ? video.dataset.vod === '1' : kind === 'file');
    /** Пока не вернулись на сохранённое место, нынешнее (начало) не записываем. */
    let placed = false;
    let saved = 0;
    const resume = () => {
      if (placed || !film()) return;
      placed = true;
      const at = places()[item.title];
      if (at && at < video.duration - 60) {
        video.currentTime = at;
        setResumed(at);
      }
    };
    const remember = () => {
      if (!placed || !film() || video.currentTime < 30 || Math.abs(video.currentTime - saved) < 5) return;
      saved = video.currentTime;
      // Досмотренный до титров начинается сначала.
      keepPlace(item.title, saved < video.duration - 120 ? saved : null);
    };
    video.addEventListener('timeupdate', remember);
    video.addEventListener('playing', resume);

    const release = () => {
      window.clearInterval(timer);
      detach?.();
      detach = null;
    };

    const next = () => {
      if (stopped) return;
      release();
      attempts += 1;
      if (attempts > RETRIES) {
        index += 1;
        attempts = 0;
      }
      if (index >= sources.length) {
        if (!patient()) {
          setStatus('failed');
          return;
        }
        index = 0;
      }
      setStatus('reconnecting');
      timer = window.setTimeout(connect, shown ? 4000 : 1000);
    };

    const connect = async () => {
      if (stopped) return;
      window.clearTimeout(timer);
      setAddress(index + 1);
      let info: { kind: string; url: string; converter?: boolean };
      try {
        info = await sources[index].open();
      } catch (e: any) {
        if (String(e?.code).startsWith('engine_')) setProblem(engineError(e, lang));
        // Адрес не отвечает вовсе: повторять его незачем. Только что шедший — стоит спросить ещё.
        if (!patient()) attempts = RETRIES;
        next();
        return;
      }
      ace = (channel !== null && /(?:\/api\/engine\/stream\/|[?&]session=)([^?&]+)/.exec(info.url)?.[1]) || '';
      const drop = () => ace && nodeApi(`/api/engine/session/${ace}`, 'DELETE').catch(() => {});
      if (stopped) {
        drop();
        return;
      }
      setAnswered(true);
      kind = info.kind;
      placed = false;
      if (channel !== null) onDead(channel, false);
      setStatus('buffering');
      let failed = false;
      let over = false;
      const fail = (format = false) => {
        if (failed) return;
        failed = true;
        // Не разобрал картинку — тот же адрес не поможет: сразу следующий.
        if (!shown && (format || video.error)) {
          const id = sources[index].id;
          // Конвертер стоит, а этот адрес ещё шёл напрямую: пробуем его же через конвертер.
          if (info.converter && !needConvert().includes(id)) {
            keepConvert(id);
            release();
            setStatus('connecting');
            timer = window.setTimeout(connect, 500);
            return;
          }
          // Конвертер берётся только за MPEG-TS: для остального скачивать его незачем.
          if (info.kind === 'ts') setUndecoded(true);
          markBad(id, true);
          attempts = RETRIES;
        }
        if (file) setStatus('failed');
        else next();
      };
      const done = await attach(video, info.kind, info.url, fail, () => {
        over = true;
      });
      if (stopped || failed) {
        done();
        return;
      }
      detach = done;
      if (file) {
        const playing = () => setStatus('playing');
        const waiting = () => setStatus('buffering');
        video.addEventListener('playing', playing);
        video.addEventListener('waiting', waiting);
        detach = () => {
          video.removeEventListener('playing', playing);
          video.removeEventListener('waiting', waiting);
          done();
        };
        video.play().catch(() => setStatus('playing'));
        return;
      }
      const since = Date.now();
      let started = false;
      let position = video.currentTime;
      let moved = Date.now();
      let smooth = 0;
      let stalled = false;
      timer = window.setInterval(() => {
        const ranges = video.buffered;
        const end = ranges.length ? ranges.end(ranges.length - 1) : 0;
        if (!started) {
          // Канал копит запас в фоне, показ начинается после него.
          const begin = ranges.length ? Math.max(video.currentTime, ranges.start(0)) : 0;
          if (end - begin >= START_BUFFER_SEC || (end > begin && (over || Date.now() - since > START_WAIT_MS))) {
            started = true;
            if (video.currentTime < begin) video.currentTime = begin;
            resume();
            moved = Date.now();
            video.play().catch(() => setStatus('playing'));
          } else if (Date.now() - since > STALL_MS + START_WAIT_MS) {
            fail();
          }
          return;
        }
        if (video.paused) {
          moved = Date.now();
          return;
        }
        // Поток закрыт и всё полученное показано — подключаемся заново.
        if (over && end - video.currentTime < 0.5) {
          fail();
          return;
        }
        if (video.currentTime !== position) {
          position = video.currentTime;
          moved = Date.now();
          stalled = false;
          shown = Date.now();
          setBroke(true);
          setStatus('playing');
          // Полминуты без сбоев — счёт повторов начинается заново.
          if (++smooth > 30) {
            attempts = 0;
            markBad(sources[index].id, false);
          }
        } else {
          smooth = 0;
          if (Date.now() - moved > 2000) {
            if (!stalled) setStutters((n) => n + 1);
            stalled = true;
            setStatus('buffering');
          }
          if (Date.now() - moved > STALL_MS) fail();
        }
      }, 1000);
    };

    setStatus('connecting');
    setAnswered(false);
    setBroke(false);
    setResumed(0);
    setProblem('');
    setUndecoded(false);
    sourcesOf(item)
      .then((list) => {
        sources = list;
        setTotal(list.length);
        if (!sources.length) setStatus('failed');
        else void connect();
      })
      .catch(() => !stopped && setStatus('failed'));

    return () => {
      stopped = true;
      if (ace) nodeApi(`/api/engine/session/${ace}`, 'DELETE').catch(() => {});
      video.removeEventListener('timeupdate', remember);
      video.removeEventListener('playing', resume);
      window.clearTimeout(timer);
      release();
    };
  }, [item.key, run]);

  useEffect(() => {
    if (status === 'failed' && channel !== null) onDead(channel, true);
  }, [status]);

  const label: Record<Status, string> = {
    connecting: t('Подключаюсь…', 'Connecting…'),
    buffering: t('Накапливаю запас…', 'Buffering…'),
    playing: '',
    reconnecting: t('Переподключаюсь…', 'Reconnecting…'),
    failed: '',
  };

  return (
    <div
      ref={boxRef}
      className={`ms-card ms-player-root overflow-hidden relative z-[60] bg-[var(--bg-surface)] border border-[var(--border-hairline)] ${mini ? 'shadow-2xl' : 'ms-tv-glow'}`}
      data-testid="iptv-player"
      data-player
      data-status={status}
      data-mini={mini}
    >
      <div
        data-tv-drag={mini ? '' : undefined}
        className={`flex items-center justify-between gap-2 border-b border-[var(--border-hairline)] ${mini ? 'px-2.5 py-1.5 cursor-move touch-none select-none' : 'px-4 py-3'}`}
      >
        <div className="min-w-0">
          <div className={`font-semibold text-[var(--text-primary)] ${mini ? 'text-xs truncate' : 'text-sm break-words'}`}>{item.title}</div>
          <div className="text-[11px] text-[var(--text-muted)] empty:hidden" role="status">
            {label[status]}
            {total > 1 && !mini ? t(` адрес ${address} из ${total}`, ` address ${address} of ${total}`) : ''}
          </div>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {onOpenElsewhere && !mini && (
            <button type="button" onClick={onOpenElsewhere} className="ms-btn-ghost text-xs" data-testid="iptv-elsewhere">
              <Icon name="external-link" size={14} />
              <span>{t('В другой программе', 'Another app')}</span>
            </button>
          )}
          {mini && (
            <button
              type="button"
              onClick={onExpand}
              className="ms-btn-ghost p-1.5"
              data-testid="tv-expand"
              title={t('Открыть в «Кинотеатре»', 'Open in Cinema')}
              aria-label={t('Открыть в «Кинотеатре»', 'Open in Cinema')}
            >
              <Icon name="expand-window" size={14} />
            </button>
          )}
          <button type="button" onClick={onClose} className={`ms-btn-ghost ${mini ? 'p-1.5' : 'p-2'}`} aria-label={t('Закрыть плеер', 'Close player')}>
            <Icon name="x" size={mini ? 14 : 16} />
          </button>
        </div>
      </div>
      {resumed > 0 && !mini && status !== 'failed' && (
        <div className="px-4 py-2 flex flex-wrap items-center gap-2 text-xs text-[var(--text-secondary)] border-b border-[var(--border-hairline)]" data-testid="tv-resumed">
          <span className="tabular-nums">{t(`Продолжаю с ${clock(resumed)}`, `Resuming at ${clock(resumed)}`)}</span>
          <button
            type="button"
            className="ms-btn-ghost text-xs"
            onClick={() => {
              videoRef.current!.currentTime = 0;
              keepPlace(item.title, null);
              setResumed(0);
            }}
          >
            {t('С начала', 'From the start')}
          </button>
        </div>
      )}
      <div className="relative bg-black">
        <video
          ref={videoRef}
          controls
          playsInline
          onPlay={(e) => document.querySelectorAll('audio,video').forEach((m) => m !== e.currentTarget && (m as HTMLMediaElement).pause())}
          className="block w-full max-h-[70vh] aspect-video bg-black"
        />
        {/* Причина — прямо на окне видео: под большим окном её не видно. */}
        {status === 'failed' && (
          <div className={`absolute inset-0 flex flex-col items-center justify-center gap-3 overflow-y-auto bg-black text-center ${mini ? 'p-2' : 'p-4'}`} data-testid={mini ? 'iptv-failed-mini' : 'iptv-failed'}>
            <p className={`max-w-md text-white ${mini ? 'text-xs' : 'text-sm'}`}>
              {problem
                ? problem
                : broke
                  ? t('Передача оборвалась: сервер канала перестал отдавать поток. Попробуйте ещё раз через минуту.', 'The stream broke off: the channel server stopped sending it. Try again in a minute.')
                  : answered
                    ? t('Канал отвечает, но здесь не показывается: такой формат не поддерживается (например, HEVC, звук AC3, чересстрочная картинка или защита канала от копирования).', 'The channel answers but does not play here: unsupported format (for example HEVC, AC3 audio, interlaced picture or copy protection).')
                    : t('Не играет: сервер этого канала не отвечает.', 'It does not play: the server of this channel does not answer.')}
            </p>
            {undecoded && !mini && channel !== null && <ConverterOffer lang={lang} onInstalled={() => setRun((v) => v + 1)} />}
            <div className="flex flex-wrap justify-center gap-2">
              <button type="button" onClick={() => setRun((v) => v + 1)} className="ms-btn-secondary text-xs">
                {t('Попробовать ещё раз', 'Try again')}
              </button>
              {answered && onOpenElsewhere && !mini && (
                <button type="button" onClick={onOpenElsewhere} className="ms-btn-primary text-xs">
                  {t('Открыть в другой программе', 'Open in another app')}
                </button>
              )}
            </div>
          </div>
        )}
      </div>
      {stutters >= STUTTERS_HINT && status !== 'failed' && !mini && (
        <p className="px-4 py-2 text-[11px] text-[var(--text-secondary)] border-t border-[var(--border-hairline)]" data-testid="tv-stutter-hint">
          {t(
            'Картинка часто останавливается. Проверьте Wi‑Fi и интернет или выберите другой адрес канала.',
            'The picture stops often. Check Wi‑Fi and the internet, or pick another address for the channel.',
          )}
        </p>
      )}
    </div>
  );
};
