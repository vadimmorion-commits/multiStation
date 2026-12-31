// Один плеер телеканалов на всё приложение: в «Кинотеатре» он стоит на странице, в других разделах — маленьким
// окном в углу. Элемент <video> не пересоздаётся: переносится весь контейнер плеера, поэтому поток не прерывается.
import React, { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { nodeApi } from '../../api';
import { copyText } from '../../lib/clipboard';
import { errorText } from '../../lib/humanError';
import { useFloatingBox } from '../../lib/floatingBox';
import { Lang } from '../../types';
import { IptvPlayer } from '../IptvPlayer';

export type TvItem =
  | { key: string; title: string; kind: 'iptv'; channel: number; addresses: number }
  /** Поток внешнего движка: `live` — непрерывный канал, иначе файл с перемоткой. */
  | { key: string; title: string; kind: 'engine'; session: string; file: number; play: 'ts' | 'hls' | 'file'; live: boolean };

export const iptvItem = (c: { id: number; name: string; addresses: number }): TvItem => ({
  key: `iptv:${c.id}`,
  title: c.name,
  kind: 'iptv',
  channel: c.id,
  addresses: c.addresses,
});

type MediaBridge = { openExternal?: (url: string) => boolean };
const bridge = () => (window as unknown as { __dppMedia?: MediaBridge }).__dppMedia;

/** Отдать адрес другой программе: приложение Android открывает само, в остальных случаях адрес копируется. */
export async function openElsewhere(addressPath: string, lang: Lang, onNotify: (msg: string) => void) {
  const t = (r: string, e: string) => (lang === 'ru' ? r : e);
  try {
    const { url } = await nodeApi(addressPath);
    const android = bridge();
    if (android?.openExternal) {
      if (!android.openExternal(url)) onNotify(t('Не получилось открыть этот адрес.', 'Could not open this address.'));
      return;
    }
    onNotify(
      (await copyText(url))
        ? t('Адрес скопирован: вставьте его в другой проигрыватель.', 'Address copied: paste it into another player.')
        : t('Не получилось скопировать адрес.', 'Could not copy the address.'),
    );
  } catch (e) {
    onNotify(errorText(e, 'load'));
  }
}

interface Tv {
  item: TvItem | null;
  play: (item: TvItem) => void;
  close: () => void;
  /** Канал перестал или снова начал отвечать. */
  dead: { channel: number; dead: boolean } | null;
  /** Растёт после каждого удачного подключения: пора обновить «Недавние». */
  watched: number;
  attachSlot: (el: HTMLElement) => () => void;
  setDock: (el: HTMLElement | null) => void;
}

const TvContext = createContext<Tv | null>(null);

export function useTv(): Tv {
  const tv = useContext(TvContext);
  if (!tv) throw new Error('TvProvider is missing');
  return tv;
}

interface ProviderProps {
  lang: Lang;
  child: boolean;
  onNotify: (msg: string) => void;
  onOpenCinema: () => void;
  /** Телеканал заиграл: остановить музыку и видео приложения. */
  onStart: () => void;
  onPlayingChange: (playing: boolean) => void;
  /** Играет музыка или идёт звонок: телеканал ставится на паузу. */
  otherPlaying: boolean;
  /** Открыто видео медиатеки: плеер видео один, телеканал закрывается. */
  videoOpen: boolean;
  children: React.ReactNode;
}

export const TvProvider: React.FC<ProviderProps> = ({ lang, child, onNotify, onOpenCinema, onStart, onPlayingChange, otherPlaying, videoOpen, children }) => {
  const [item, setItem] = useState<TvItem | null>(null);
  const [inPage, setInPage] = useState(false);
  const [dead, setDeadState] = useState<Tv['dead']>(null);
  const [watched, setWatched] = useState(0);
  const [host] = useState(() => {
    const el = document.createElement('div');
    el.dataset.tvHost = '';
    el.style.display = 'contents';
    return el;
  });
  const slot = useRef<HTMLElement | null>(null);
  const dock = useRef<HTMLElement | null>(null);

  const attachSlot = useCallback(
    (el: HTMLElement) => {
      slot.current = el;
      el.appendChild(host);
      setInPage(true);
      return () => {
        if (slot.current !== el) return;
        slot.current = null;
        // Переносим до того, как страница уберёт своё место: иначе браузер остановит видео.
        dock.current?.appendChild(host);
        setInPage(false);
      };
    },
    [host],
  );
  const setDock = useCallback(
    (el: HTMLElement | null) => {
      dock.current = el;
      if (el && !slot.current) el.appendChild(host);
    },
    [host],
  );

  const play = useCallback((next: TvItem) => setItem(next), []);
  const close = useCallback(() => setItem(null), []);
  const setDead = useCallback((channel: number, value: boolean) => {
    setDeadState({ channel, dead: value });
    if (!value) setWatched((n) => n + 1);
  }, []);

  // Смена роли: что играло у взрослого, ребёнку не остаётся.
  useEffect(() => setItem(null), [child]);

  const video = () => host.querySelector('video');
  useEffect(() => {
    if (otherPlaying) video()?.pause();
  }, [otherPlaying]);
  useEffect(() => {
    if (videoOpen) setItem(null);
  }, [videoOpen]);

  const startRef = useRef(onStart);
  startRef.current = onStart;
  const playingRef = useRef(onPlayingChange);
  playingRef.current = onPlayingChange;
  // События media не всплывают, поэтому ловим их на погружении.
  useEffect(() => {
    const onPlay = (e: Event) => {
      const target = e.target as HTMLMediaElement;
      if (host.contains(target)) {
        playingRef.current(true);
        startRef.current();
      } else video()?.pause();
    };
    const onPause = (e: Event) => {
      if (host.contains(e.target as Node)) playingRef.current(false);
    };
    document.addEventListener('play', onPlay, true);
    document.addEventListener('pause', onPause, true);
    return () => {
      document.removeEventListener('play', onPlay, true);
      document.removeEventListener('pause', onPause, true);
    };
  }, [host]);
  useEffect(() => {
    if (!item) playingRef.current(false);
  }, [item]);

  return (
    <TvContext.Provider value={{ item, play, close, dead, watched, attachSlot, setDock }}>
      {children}
      {item &&
        createPortal(
          <IptvPlayer
            key={item.key}
            lang={lang}
            item={item}
            mini={!inPage}
            onClose={close}
            onExpand={onOpenCinema}
            onDead={setDead}
            onOpenElsewhere={
              child
                ? undefined
                : () =>
                    openElsewhere(
                      item.kind === 'iptv' ? `/api/iptv/channels/${item.channel}/address` : `/api/engine/session/${item.session}/address?file=${item.file}`,
                      lang,
                      onNotify,
                    )
            }
          />,
          host,
        )}
    </TvContext.Provider>
  );
};

/** Место плеера на странице «Кинотеатра». */
export const TvSlot: React.FC = () => {
  const { attachSlot } = useTv();
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => attachSlot(ref.current!), [attachSlot]);
  return <div ref={ref} className="empty:hidden" />;
};

/** Окно в углу, пока открыт другой раздел. Стоит в корне приложения, чтобы действовали отступы оболочки. */
export const TvDock: React.FC<{ raised: boolean }> = ({ raised }) => {
  const { item, setDock } = useTv();
  const [away, setAway] = useState(false);
  // Окно не должно закрывать шапку, нижнее меню и полосу музыки.
  const win = useFloatingBox('multistation_tv_corner_v1', () => ({
    top: 56,
    bottom: (window.innerWidth < 1024 ? 56 : 0) + (raised ? 80 : 0),
  }));
  const content = useRef<HTMLDivElement>(null);
  const startDrag = useRef(win.startDrag);
  startDrag.current = win.startDrag;

  useLayoutEffect(() => {
    const el = content.current!;
    setDock(el);
    // Плеер переехал сюда или обратно: пустое окно не показываем.
    const check = () => setAway(el.childElementCount > 0);
    const observer = new MutationObserver(check);
    observer.observe(el, { childList: true });
    check();
    // Плеер живёт вне этого дерева React, поэтому перетаскивание слушаем обычным обработчиком.
    const down = (e: PointerEvent) => {
      if ((e.target as HTMLElement).closest('[data-tv-drag]')) startDrag.current(e as unknown as React.PointerEvent);
    };
    el.addEventListener('pointerdown', down);
    return () => {
      observer.disconnect();
      el.removeEventListener('pointerdown', down);
      setDock(null);
    };
  }, [setDock]);

  return (
    <div
      ref={win.ref}
      style={win.style}
      data-testid="tv-dock"
      hidden={!item || !away}
      className={`fixed right-3 sm:right-4 z-[60] w-[260px] sm:w-[360px] rounded-2xl shadow-2xl ${
        raised
          ? 'bottom-[calc(9.25rem+var(--safe-bottom))] lg:bottom-[calc(5.75rem+var(--safe-bottom)+var(--dock-space))]'
          : 'bottom-[calc(4.25rem+var(--safe-bottom))] lg:bottom-[calc(1rem+var(--safe-bottom)+var(--dock-space))]'
      }`}
    >
      <div ref={content} />
    </div>
  );
};
