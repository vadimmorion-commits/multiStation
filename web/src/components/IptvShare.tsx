import React, { useEffect, useRef, useState } from 'react';
import { nodeApi } from '../api';
import { errorText } from '../lib/humanError';
import { Lang } from '../types';
import { Icon } from './Icons';
import { SoftNotice } from './SoftNotice';

interface State {
  on: boolean;
  family: boolean;
  iptv: boolean;
  torrent: boolean;
}

interface Offer {
  device_id: string;
  name: string;
  playlists: number;
  channels: number;
}

interface Loaded {
  playlists: number;
  channels: number;
  sources: number;
  refused: number;
  torrent: boolean;
  engine_closed: boolean;
}

const ERRORS: Record<string, [string, string]> = {
  share_unreachable: ['Устройство не ответило. Проверьте, что программа на нём запущена.', 'The device did not answer. Check that the app runs on it.'],
  share_off: ['На том устройстве «Поделиться» выключено.', 'Sharing is turned off on that device.'],
  share_too_large: ['Списки слишком большие.', 'The lists are too large.'],
  share_bad_file: ['Это не файл списков ТВ из MultiStation. Плейлист M3U добавляется кнопкой «Добавить плейлист».', 'This is not a TV lists file from MultiStation. Add an M3U playlist with “Add playlist”.'],
};

/** Передача списков ТВ: своим устройствам по сети или кому угодно файлом. Только для взрослого. */
export const IptvShare: React.FC<{ lang: Lang; version: number; onNotify: (msg: string) => void; onLoaded: () => void }> = ({
  lang,
  version,
  onNotify,
  onLoaded,
}) => {
  const ru = lang === 'ru';
  const t = (r: string, e: string) => (ru ? r : e);
  const message = (e: any) => ERRORS[e?.code as string]?.[ru ? 0 : 1] ?? errorText(e, 'load');

  const [state, setState] = useState<State | null>(null);
  const [offers, setOffers] = useState<Offer[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState('');
  const file = useRef<HTMLInputElement>(null);

  useEffect(() => {
    nodeApi('/api/iptv/share').then(setState, () => {});
  }, [version]);

  if (!state) return null;

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setNote('');
    try {
      await work();
    } catch (e) {
      setNote(message(e));
    } finally {
      setBusy(false);
    }
  };

  const done = (r: Loaded) => {
    setOffers(null);
    const parts = [
      t(`Загружено плейлистов: ${r.playlists}, каналов: ${r.channels}`, `Playlists loaded: ${r.playlists}, channels: ${r.channels}`),
      r.sources ? t(`ресурсов: ${r.sources}`, `resources: ${r.sources}`) : '',
      r.torrent ? t('Торрент-ТВ включён', 'Torrent TV is on') : '',
    ];
    onNotify(parts.filter(Boolean).join(', '));
    setNote(
      [
        r.refused ? t(`Не принято плейлистов: ${r.refused}.`, `Playlists not accepted: ${r.refused}.`) : '',
        r.engine_closed
          ? t(
              'Движок на том устройстве закрыт для домашней сети. Чтобы смотреть отсюда, отметьте там «Давать движок всем в локальной сети» и загрузите ещё раз.',
              'The engine on that device is closed to the home network. Tick the option to share it there and load again.',
            )
          : '',
      ]
        .filter(Boolean)
        .join(' '),
    );
    onLoaded();
    // Вкладка «Торрент-ТВ» и «Ресурсы» читают настройки при открытии раздела.
    window.dispatchEvent(new Event('tv-lists-loaded'));
  };

  const load = async (device_id: string) => done(await nodeApi('/api/iptv/share/load', 'POST', { device_id }));

  const find = () =>
    run(async () => {
      setOffers(null);
      const res: { offers: Offer[]; asked: number } = await nodeApi('/api/iptv/share/find', 'POST', {});
      // Делится одно устройство — грузим сразу, без лишнего вопроса.
      if (res.offers.length === 1) await load(res.offers[0].device_id);
      else if (res.offers.length) setOffers(res.offers);
      else setNote(t('Никто из семьи сейчас не делится. Нажмите «Поделиться» на том устройстве и держите программу открытой.', 'Nobody in the family is sharing. Press “Share” on that device and keep the app open.'));
    });

  const share = () =>
    run(async () => {
      const next: State = await nodeApi('/api/iptv/share', 'PUT', { on: !state.on });
      setState(next);
      if (next.on) onNotify(t('Теперь на других устройствах семьи нажмите «Загрузить у своих»', 'Now press “Load from family” on your other devices'));
    });

  const pick = (chosen: File | undefined) => {
    if (!chosen) return;
    run(async () => done(await nodeApi('/api/iptv/import', 'POST', { content: await chosen.text() })));
  };

  const exportLink = (kind: 'iptv' | 'torrent', label: string) =>
    state[kind] && (
      <a className="ms-btn-secondary text-xs" href={`/api/iptv/export?kind=${kind}`} download={`multistation-${kind === 'iptv' ? 'iptv' : 'torrent-tv'}.json`} data-testid={`iptv-export-${kind}`}>
        <Icon name="download" size={14} />
        <span>{label}</span>
      </a>
    );

  return (
    <div className="ms-card p-3 space-y-2 border border-[var(--border-hairline)]" data-testid="iptv-share">
      {state.family && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs font-medium text-[var(--text-secondary)] mr-1">{t('Своим устройствам', 'My devices')}</span>
          <button type="button" disabled={busy} onClick={share} aria-pressed={state.on} className={`${state.on ? 'ms-btn-primary' : 'ms-btn-secondary'} text-xs disabled:opacity-50`} data-testid="iptv-share-toggle">
            <Icon name="share" size={14} />
            <span>{state.on ? t('Делюсь — выключить', 'Sharing — turn off') : t('Поделиться', 'Share')}</span>
          </button>
          <button type="button" disabled={busy} onClick={find} className="ms-btn-secondary text-xs disabled:opacity-50" data-testid="iptv-share-load">
            <Icon name="sync" size={14} />
            <span>{busy ? t('Загружаю…', 'Loading…') : t('Загрузить у своих', 'Load from family')}</span>
          </button>
        </div>
      )}
      {offers && (
        <div className="flex flex-wrap gap-2">
          {offers.map((o) => (
            <button key={o.device_id} type="button" disabled={busy} onClick={() => run(() => load(o.device_id))} className="ms-btn-secondary text-xs disabled:opacity-50">
              {o.name}: {t(`плейлистов ${o.playlists}, каналов ${o.channels}`, `${o.playlists} playlists, ${o.channels} channels`)}
            </button>
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-xs font-medium text-[var(--text-secondary)] mr-1">{t('Файлом', 'As a file')}</span>
        {exportLink('iptv', t('Экспорт IPTV', 'Export IPTV'))}
        {exportLink('torrent', t('Экспорт Торрент-ТВ', 'Export Torrent TV'))}
        <button type="button" disabled={busy} onClick={() => file.current?.click()} className="ms-btn-secondary text-xs disabled:opacity-50" data-testid="iptv-import">
          <Icon name="folder" size={14} />
          <span>{t('Импорт из файла', 'Import from file')}</span>
        </button>
        <input
          ref={file}
          type="file"
          accept=".json,application/json"
          className="hidden"
          data-testid="iptv-import-file"
          onChange={(e) => {
            pick(e.target.files?.[0]);
            e.target.value = '';
          }}
        />
      </div>
      {(state.iptv || state.torrent) && (
        <p className="text-[11px] text-[var(--text-muted)]">
          {t('В адресах плейлистов может быть ваш личный логин или ключ: файл отдавайте только тем, кому доверяете.', 'Playlist addresses may hold your own login or key: give the file only to people you trust.')}
        </p>
      )}
      {note && <SoftNotice testId="iptv-share-note">{note}</SoftNotice>}
    </div>
  );
};
