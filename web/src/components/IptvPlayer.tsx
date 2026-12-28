import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { Lang } from '../types';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';

/** Запас перед началом показа и предел ожидания этого запаса. */
const START_BUFFER_SEC = 7;
const START_WAIT_MS = 10_000;
/** Картинка стоит дольше этого — переподключаемся. */
const STALL_MS = 15_000;
/** Столько раз пробуем тот же адрес, прежде чем перейти к следующему. */
const RETRIES = 2;

type Status = 'connecting' | 'buffering' | 'playing' | 'reconnecting' | 'failed';

interface Props {
  lang: Lang;
  channel: { id: number; name: string; addresses: number };
  onClose: () => void;
  onDead: (channel: number, dead: boolean) => void;
  onOpenElsewhere?: () => void;
}

/**
 * Подключает поток к `<video>`. Возвращает отключение. Библиотеки грузятся только здесь.
 * `onEnd` — источник закрыл непрерывный поток: уже полученное ещё нужно доиграть.
 */
async function attach(
  video: HTMLVideoElement,
  kind: string,
  url: string,
  onError: () => void,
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
      hls.on(Hls.Events.ERROR, (_e, data) => {
        if (!data.fatal) return;
        if (data.type === Hls.ErrorTypes.MEDIA_ERROR && !recovered) {
          recovered = true;
          hls.recoverMediaError();
          return;
        }
        onError();
      });
      hls.loadSource(url);
      hls.attachMedia(video);
      return () => hls.destroy();
    }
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
      player.on(mpegts.Events.ERROR, onError);
      player.on(mpegts.Events.LOADING_COMPLETE, onEnd);
      player.attachMediaElement(video);
      player.load();
      return () => player.destroy();
    }
  }
  video.addEventListener('error', onError);
  video.src = url;
  return () => {
    video.removeEventListener('error', onError);
    video.removeAttribute('src');
    video.load();
  };
}

export const IptvPlayer: React.FC<Props> = ({ lang, channel, onClose, onDead, onOpenElsewhere }) => {
  const t = (r: string, e: string) => (lang === 'ru' ? r : e);
  const videoRef = useRef<HTMLVideoElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<Status>('connecting');
  const [address, setAddress] = useState(1);
  const [run, setRun] = useState(0);

  useEffect(() => {
    boxRef.current?.scrollIntoView({ block: 'nearest' });
    const video = videoRef.current!;
    let stopped = false;
    let detach: (() => void) | null = null;
    let timer: number | undefined;
    let sources: number[] = [];
    let index = 0;
    let attempts = 0;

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
        setStatus('failed');
        return;
      }
      setStatus('reconnecting');
      timer = window.setTimeout(connect, 1000);
    };

    const connect = async () => {
      if (stopped) return;
      window.clearTimeout(timer);
      setAddress(index + 1);
      let info: { kind: string; url: string };
      try {
        info = await nodeApi(`/api/iptv/play/${sources[index]}`, 'POST');
      } catch {
        // Адрес не отвечает вовсе: повторять его незачем.
        attempts = RETRIES;
        next();
        return;
      }
      if (stopped) return;
      onDead(channel.id, false);
      setStatus('buffering');
      let failed = false;
      let over = false;
      const fail = () => {
        if (failed) return;
        failed = true;
        next();
      };
      const done = await attach(video, info.kind, info.url, fail, () => {
        over = true;
      });
      if (stopped || failed) {
        done();
        return;
      }
      detach = done;
      const since = Date.now();
      let started = false;
      let position = video.currentTime;
      let moved = Date.now();
      let smooth = 0;
      timer = window.setInterval(() => {
        const ranges = video.buffered;
        const end = ranges.length ? ranges.end(ranges.length - 1) : 0;
        if (!started) {
          // Канал копит запас в фоне, показ начинается после него.
          const begin = ranges.length ? Math.max(video.currentTime, ranges.start(0)) : 0;
          if (end - begin >= START_BUFFER_SEC || (end > begin && (over || Date.now() - since > START_WAIT_MS))) {
            started = true;
            if (video.currentTime < begin) video.currentTime = begin;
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
          setStatus('playing');
          // Полминуты без сбоев — счёт повторов начинается заново.
          if (++smooth > 30) attempts = 0;
        } else {
          smooth = 0;
          if (Date.now() - moved > 2000) setStatus('buffering');
          if (Date.now() - moved > STALL_MS) fail();
        }
      }, 1000);
    };

    setStatus('connecting');
    nodeApi(`/api/iptv/channels/${channel.id}/sources`)
      .then((d: { sources: number[] }) => {
        sources = d.sources;
        if (!sources.length) setStatus('failed');
        else void connect();
      })
      .catch(() => !stopped && setStatus('failed'));

    return () => {
      stopped = true;
      window.clearTimeout(timer);
      release();
    };
  }, [channel.id, run]);

  useEffect(() => {
    if (status === 'failed') onDead(channel.id, true);
  }, [status]);

  const label: Record<Status, string> = {
    connecting: t('Подключаюсь…', 'Connecting…'),
    buffering: t('Накапливаю запас…', 'Buffering…'),
    playing: '',
    reconnecting: t('Переподключаюсь…', 'Reconnecting…'),
    failed: '',
  };

  return (
    <div ref={boxRef} className="ms-card overflow-hidden" data-testid="iptv-player" data-status={status}>
      <div className="p-3 flex items-center justify-between gap-3 border-b border-[var(--border-hairline)]">
        <div className="min-w-0">
          <div className="text-sm font-semibold text-[var(--text-primary)] break-words">{channel.name}</div>
          <div className="text-[11px] text-[var(--text-muted)]" role="status">
            {label[status]}
            {channel.addresses > 1 ? t(` адрес ${address} из ${channel.addresses}`, ` address ${address} of ${channel.addresses}`) : ''}
          </div>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          {onOpenElsewhere && (
            <button type="button" onClick={onOpenElsewhere} className="ms-btn-ghost text-xs" data-testid="iptv-elsewhere">
              <Icon name="external-link" size={14} />
              <span>{t('В другой программе', 'Another app')}</span>
            </button>
          )}
          <button type="button" onClick={onClose} className="ms-btn-ghost p-2" aria-label={t('Закрыть плеер', 'Close player')}>
            <Icon name="x" size={16} />
          </button>
        </div>
      </div>
      <video
        ref={videoRef}
        controls
        playsInline
        onPlay={(e) => document.querySelectorAll('audio,video').forEach((m) => m !== e.currentTarget && (m as HTMLMediaElement).pause())}
        className="w-full max-h-[70vh] aspect-video bg-black"
      />
      {status === 'failed' && (
        <div className="p-3 space-y-2">
          <SoftNotice testId="iptv-failed">
            {t(
              'Канал не играет: сервер не отвечает или формат здесь не поддерживается (например, HEVC или звук AC3).',
              'The channel does not play: the server does not answer or the format is not supported here (for example HEVC or AC3 audio).',
            )}
          </SoftNotice>
          <button type="button" onClick={() => setRun((v) => v + 1)} className="ms-btn-secondary text-xs">
            {t('Попробовать ещё раз', 'Try again')}
          </button>
        </div>
      )}
    </div>
  );
};
