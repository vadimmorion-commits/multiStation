import React, { useEffect, useState } from 'react';
import { fetchAudioInfo, fetchAudioStatus, NativeAudioInfo, NativeAudioStatus } from '../api';
import { Lang, AppSettings } from '../types';

// Расширенные настройки звука для своего проигрывателя на ПК (WASAPI). Там, где его нет (Android), блока нет.
const khz = (rate: number) => `${+(rate / 1000).toFixed(1)}`;

export function NativeAudioSettings({
  lang,
  settings,
  onUpdate,
  open,
}: {
  lang: Lang;
  settings: AppSettings;
  onUpdate: (patch: Partial<AppSettings>) => void;
  open?: boolean;
}) {
  const ru = lang === 'ru';
  const [info, setInfo] = useState<NativeAudioInfo | null>(null);
  const [status, setStatus] = useState<NativeAudioStatus | null>(null);
  const device = settings.nativeAudioDevice ?? '';

  useEffect(() => {
    fetchAudioInfo().then(setInfo).catch(() => {});
  }, []);

  useEffect(() => {
    if (!device) return;
    let cancelled = false;
    (async () => {
      while (!cancelled) {
        try {
          const st = await fetchAudioStatus(true);
          if (!cancelled) setStatus(st);
        } catch {
          return;
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [device]);

  if (!info?.supported) return null;
  const known = !device || device === 'default' || info.devices.some((d) => d.id === device);
  const out = status?.state === 'playing' ? status.output : null;
  const src = status?.source;

  return (
    <details className="space-y-2 text-xs" data-testid="native-audio" open={open}>
      <summary className="font-medium text-[var(--text-secondary)] cursor-pointer">
        {ru ? 'Расширенные настройки звука' : 'Advanced audio settings'}
      </summary>
      <label className="block space-y-1">
        <span className="text-[var(--text-secondary)]">{ru ? 'Вывод музыки' : 'Music output'}</span>
        <select
          className="ms-select text-xs w-full"
          data-testid="native-audio-device"
          value={device}
          onChange={(e) => onUpdate({ nativeAudioDevice: e.target.value })}
        >
          <option value="">{ru ? 'Обычный (через окно программы)' : 'Standard (app window)'}</option>
          <option value="default">{ru ? 'Напрямую: устройство Windows по умолчанию' : 'Direct: Windows default device'}</option>
          {info.devices.map((d) => (
            <option key={d.id} value={d.id}>
              {(ru ? 'Напрямую: ' : 'Direct: ') + d.name}
            </option>
          ))}
          {!known && <option value={device}>{ru ? 'Отключённое устройство' : 'Disconnected device'}</option>}
        </select>
      </label>
      <label className="flex items-start gap-2 cursor-pointer">
        <input
          type="checkbox"
          data-testid="native-audio-exclusive"
          disabled={!device}
          checked={!!settings.nativeAudioExclusive}
          onChange={(e) => onUpdate({ nativeAudioExclusive: e.target.checked })}
        />
        <span>
          {ru
            ? 'Монопольный режим (WASAPI exclusive): без пересчёта звука, другие программы на это время замолкают'
            : 'WASAPI exclusive: no resampling, other programs are silent meanwhile'}
        </span>
      </label>
      {out && src && (
        <p className="text-[var(--text-muted)]" data-testid="native-audio-format">
          {`${src.codec} ${src.bits} ${ru ? 'бит' : 'bit'} / ${khz(src.rate)} ${ru ? 'кГц' : 'kHz'} → ${out.device}: ${out.bits} ${ru ? 'бит' : 'bit'} / ${khz(out.rate)} ${ru ? 'кГц' : 'kHz'}, `}
          {out.exclusive ? (ru ? 'монопольно' : 'exclusive') : ru ? 'через микшер Windows' : 'Windows mixer'}
          {status!.bit_perfect ? ' · bit-perfect' : ''}
          {out.fallback === 'busy' && (ru ? ' (устройство занято, монопольный режим не открылся)' : ' (device busy, exclusive refused)')}
          {out.fallback === 'format' && (ru ? ' (устройство не принимает этот формат монопольно)' : ' (format not accepted in exclusive mode)')}
        </p>
      )}
      <p className="text-[var(--text-muted)]">
        {info.ffmpeg
          ? ru ? 'Найден ffmpeg: WMA, APE, WavPack, DSD и Opus играют напрямую.' : 'ffmpeg found: WMA, APE, WavPack, DSD and Opus play directly.'
          : ru ? 'Для WMA, APE, WavPack, DSD и Opus установите ffmpeg.' : 'Install ffmpeg for WMA, APE, WavPack, DSD and Opus.'}{' '}
        {ru ? 'Побитовая передача — при громкости 100 %. ASIO пока нет.' : 'Bit-perfect needs 100% volume. No ASIO yet.'}
      </p>
    </details>
  );
}
