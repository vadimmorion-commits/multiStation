import React, { useEffect, useRef, useState } from 'react';
import { AppSettings, AudioDeviceOption } from '../types';
import { tr } from '../i18n';
import { Icon, IconName } from './Icons';
import { NativeAudioSettings } from './NativeAudioSettings';

interface AudioDevicesPanelProps {
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  eqBands: number[];
  eqPreset: string;
  bassBoost: boolean;
  normalizeAudio: boolean;
  onChangeEqBand: (index: number, value: number) => void;
  onSelectEqPreset: (preset: string) => void;
  onToggleBassBoost: () => void;
  onToggleNormalize: () => void;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onScanDevices: () => void;
  onTestSpeaker: (deviceId: string) => void;
  onNotify: (msg: string) => void;
}

const EQ_FREQS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];

function deviceIcon(cat: AudioDeviceOption['category']): IconName {
  if (cat === 'headphones' || cat === 'headset') return 'headphones';
  if (cat === 'speakers') return 'speaker';
  if (cat === 'mic') return 'mic';
  if (cat === 'camera') return 'video';
  return 'volume';
}

export const AudioDevicesPanel: React.FC<AudioDevicesPanelProps> = ({
  settings,
  audioDevices,
  eqBands,
  eqPreset,
  bassBoost,
  normalizeAudio,
  onChangeEqBand,
  onSelectEqPreset,
  onToggleBassBoost,
  onToggleNormalize,
  onUpdate,
  onScanDevices,
  onTestSpeaker,
  onNotify,
}) => {
  const { lang } = settings;
  const outputs = audioDevices.filter((d) => d.kind === 'audiooutput');
  const inputs = audioDevices.filter((d) => d.kind === 'audioinput');
  const cameras = audioDevices.filter((d) => d.kind === 'videoinput');

  const [testingMic, setTestingMic] = useState(false);
  const [micLevel, setMicLevel] = useState(0);
  const [micModeNote, setMicModeNote] = useState<string>('');
  const streamRef = useRef<MediaStream | null>(null);
  const rafRef = useRef<number | null>(null);
  const simTimerRef = useRef<number | null>(null);

  const stopMicTest = () => {
    setTestingMic(false);
    setMicLevel(0);
    setMicModeNote('');
    if (rafRef.current) cancelAnimationFrame(rafRef.current);
    if (simTimerRef.current) window.clearInterval(simTimerRef.current);
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
  };

  useEffect(() => {
    return () => stopMicTest();
  }, []);

  const handleToggleMicTest = async () => {
    if (testingMic) {
      stopMicTest();
      return;
    }
    setTestingMic(true);

    // Try real browser microphone stream first; gracefully fall back to test waveform
    try {
      if (navigator.mediaDevices?.getUserMedia) {
        const stream = await navigator.mediaDevices.getUserMedia({
          audio: {
            noiseSuppression: settings.noiseSuppression,
            echoCancellation: settings.echoCancellation,
            autoGainControl: settings.autoGainControl,
          },
        });
        streamRef.current = stream;
        setMicModeNote(
          lang === 'ru'
            ? 'Идёт живой замер с микрофона браузера'
            : 'Live microphone input active'
        );
        const AudioCtx =
          window.AudioContext ||
          (window as unknown as { webkitAudioContext: typeof AudioContext })
            .webkitAudioContext;
        const ctx = new AudioCtx();
        const src = ctx.createMediaStreamSource(stream);
        const analyser = ctx.createAnalyser();
        analyser.fftSize = 256;
        src.connect(analyser);
        const data = new Uint8Array(analyser.frequencyBinCount);
        const tick = () => {
          analyser.getByteTimeDomainData(data);
          let sum = 0;
          for (let i = 0; i < data.length; i++) {
            const v = (data[i] - 128) / 128;
            sum += v * v;
          }
          const rms = Math.sqrt(sum / data.length);
          const scaled = Math.min(100, Math.round(rms * 280 * (settings.micGain / 80)));
          setMicLevel(scaled);
          rafRef.current = requestAnimationFrame(tick);
        };
        tick();
        return;
      }
    } catch {
      // Permission declined or sandbox iframe — run smooth local meter preview
    }

    setMicModeNote(
      lang === 'ru'
        ? 'Демо-индикатор уровня (в десктоп-узле подключается напрямую к устройству ОС)'
        : 'Preview level meter (connects directly to OS hardware on desktop node)'
    );
    simTimerRef.current = window.setInterval(() => {
      const base = 24 + Math.random() * 52;
      setMicLevel(Math.min(100, Math.round(base * (settings.micGain / 80))));
    }, 140);
  };

  const activeMediaOut =
    outputs.find((o) => o.id === settings.outputDeviceId) ?? outputs[0];
  const activeCallOut = settings.separateCallOutput
    ? outputs.find((o) => o.id === settings.callOutputDeviceId) ?? activeMediaOut
    : activeMediaOut;

  return (
    <div className="space-y-5">
      {/* Routing Summary + Scan OS Devices */}
      <section className="ms-card p-5 flex flex-col md:flex-row md:items-center justify-between gap-4">
        <div className="space-y-1">
          <div className="text-sm font-semibold text-[var(--text-primary)]">
            {lang === 'ru'
              ? 'Единый центр устройств звука и видео'
              : 'Unified Audio & Video Device Hub'}
          </div>
          <div className="text-xs text-[var(--text-secondary)]">
            {lang === 'ru' ? (
              <>
                Видео и музыка → <strong className="text-[var(--text-primary)]">{activeMediaOut?.label}</strong>
                {' · '}
                Звонки → <strong className="text-[var(--text-primary)]">{activeCallOut?.label}</strong>
              </>
            ) : (
              <>
                Video & Music → <strong className="text-[var(--text-primary)]">{activeMediaOut?.label}</strong>
                {' · '}
                Calls → <strong className="text-[var(--text-primary)]">{activeCallOut?.label}</strong>
              </>
            )}
          </div>
        </div>
        <button
          type="button"
          onClick={onScanDevices}
          className="ms-btn-secondary text-xs self-start md:self-auto"
        >
          <Icon name="sync" size={14} />
          <span>{tr(lang, 'refreshDevices')}</span>
        </button>
      </section>

      {/* Output Device Selection (Shared across Video, Music, and Calls) */}
      <section className="ms-card p-6 space-y-5">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'audioOutTitle')}
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              {tr(lang, 'audioOutHint')}
            </p>
          </div>
          <button
            type="button"
            onClick={() => onTestSpeaker(settings.outputDeviceId)}
            className="ms-btn-secondary text-xs self-start sm:self-auto"
          >
            <Icon name="volume" size={15} />
            <span>{tr(lang, 'testSpeaker')}</span>
          </button>
        </div>

        {/* Visual Output Device Cards */}
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
          {outputs.length === 0 && (
            <div className="text-xs text-[var(--text-muted)] py-2">
              {lang === 'ru'
                ? 'Устройства появятся после первого воспроизведения или разрешения доступа к ним'
                : 'Devices will appear after the first playback or granting access'}
            </div>
          )}
          {outputs.map((dev) => {
            const active = settings.outputDeviceId === dev.id;
            return (
              <button
                key={dev.id}
                type="button"
                onClick={() => {
                  onUpdate({ outputDeviceId: dev.id });
                  onNotify(
                    lang === 'ru'
                      ? `Вывод звука: ${dev.label} (применено к медиа и связи)`
                      : `Audio output set to ${dev.label} (synced with media & calls)`
                  );
                }}
                className={`p-3.5 rounded-xl border text-left transition-colors cursor-pointer flex items-start gap-3 ${
                  active
                    ? 'bg-[var(--bg-active)] border-[var(--accent)]'
                    : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                }`}
              >
                <div
                  className="w-9 h-9 rounded-lg flex items-center justify-center shrink-0"
                  style={{
                    backgroundColor: active ? 'var(--accent)' : 'var(--bg-subtle)',
                    color: active ? 'var(--accent-ink)' : 'var(--text-secondary)',
                  }}
                >
                  <Icon name={deviceIcon(dev.category)} size={17} />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-semibold text-[var(--text-primary)] leading-snug">
                    {dev.label}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)] mt-0.5">
                    {dev.connection}
                    {dev.isSystemDetected
                      ? lang === 'ru'
                        ? ' · Найдено в ОС'
                        : ' · OS Detected'
                      : ''}
                  </div>
                </div>
              </button>
            );
          })}
        </div>

        {/* Master Output Volume */}
        <div className="pt-2 space-y-2 max-w-md">
          <div className="flex justify-between text-xs">
            <span className="font-medium text-[var(--text-secondary)]">
              {lang === 'ru' ? 'Общая громкость вывода' : 'Master Output Volume'}
            </span>
            <span className="font-semibold text-[var(--accent)] tabular-nums">
              {settings.outputVolume}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={settings.outputVolume}
            onChange={(e) => onUpdate({ outputVolume: Number(e.target.value) })}
            className="ms-range w-full"
          />
        </div>

        <NativeAudioSettings lang={lang} settings={settings} onUpdate={onUpdate} open />

        {/* Optional Separate Call Output (Headset for calls, Speakers for movies/music) */}
        <div className="pt-4 border-t border-[var(--border-hairline)] space-y-3">
          <label className="flex items-start gap-2.5 cursor-pointer text-xs text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={settings.separateCallOutput}
              onChange={(e) =>
                onUpdate({ separateCallOutput: e.target.checked })
              }
              className="mt-0.5 accent-[var(--accent)] w-4 h-4"
            />
            <span>{tr(lang, 'separateCallOut')}</span>
          </label>

          {settings.separateCallOutput && (
            <div className="flex flex-col sm:flex-row sm:items-end gap-3 max-w-xl">
              <div className="flex-1 space-y-1">
                <label className="text-[11px] text-[var(--text-muted)] block">
                  {tr(lang, 'callOutLabel')}
                </label>
                <select
                  value={settings.callOutputDeviceId}
                  onChange={(e) =>
                    onUpdate({ callOutputDeviceId: e.target.value })
                  }
                  className="ms-select text-xs w-full"
                >
                  {outputs.length === 0 && <option value={settings.callOutputDeviceId}>{lang === 'ru' ? 'Устройство по умолчанию' : 'Default device'}</option>}
                  {outputs.map((dev) => (
                    <option key={dev.id} value={dev.id}>
                      {dev.label} ({dev.connection})
                    </option>
                  ))}
                </select>
              </div>
              <button
                type="button"
                onClick={() => onTestSpeaker(settings.callOutputDeviceId)}
                className="ms-btn-secondary text-xs self-start sm:self-auto shrink-0"
              >
                <Icon name="headphones" size={14} />
                <span>{lang === 'ru' ? 'Тест гарнитуры' : 'Test Headset'}</span>
              </button>
            </div>
          )}
        </div>
      </section>

      {/* Global 10-Band Equalizer (shared across Music & Video) */}
      <section className="ms-card p-6 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'eqTitle')}
            </h2>
            <p className="text-xs text-[var(--text-muted)] mt-0.5">
              {lang === 'ru'
                ? 'Применяется ко всему звуку в музыкальном и видеоплеере без перегрузки интерфейса плеера.'
                : 'Applies globally to Music and Video playback while keeping the player interface clean.'}
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-1 p-1 rounded-lg bg-[var(--bg-subtle)]">
            {['Flat', 'Bass', 'Vocal', 'Cinema'].map((preset) => (
              <button
                key={preset}
                type="button"
                onClick={() => onSelectEqPreset(preset)}
                className={`px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer transition-colors ${
                  eqPreset === preset
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                }`}
              >
                {preset}
              </button>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-5 sm:grid-cols-10 gap-x-1 gap-y-4 sm:gap-2 pt-2">
          {eqBands.map((val, idx) => (
            <div key={EQ_FREQS[idx]} className="flex flex-col items-center gap-1.5 min-w-0">
              <span className="text-[11px] font-mono tabular-nums text-[var(--text-muted)]">
                {val > 0 ? `+${val}` : val}
              </span>
              <div className="relative w-7 h-24 flex items-center justify-center">
                <input
                  type="range"
                  min={-12}
                  max={12}
                  step={1}
                  value={val}
                  onChange={(e) => onChangeEqBand(idx, Number(e.target.value))}
                  className="ms-range w-20 -rotate-90 absolute"
                  aria-label={`${EQ_FREQS[idx]} Hz`}
                />
              </div>
              <span className="text-[11px] text-[var(--text-secondary)] tabular-nums">
                {EQ_FREQS[idx]}
              </span>
            </div>
          ))}
        </div>

        <div className="pt-2 border-t border-[var(--border-hairline)] flex flex-wrap items-center gap-5">
          <label className="inline-flex items-center gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
            <input
              type="checkbox"
              checked={bassBoost}
              onChange={onToggleBassBoost}
              className="accent-[var(--accent)] w-4 h-4"
            />
            <span>{tr(lang, 'bassBoost')}</span>
          </label>
          <label className="inline-flex items-center gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
            <input
              type="checkbox"
              checked={normalizeAudio}
              onChange={onToggleNormalize}
              className="accent-[var(--accent)] w-4 h-4"
            />
            <span>{tr(lang, 'normalize')}</span>
          </label>
        </div>
      </section>

      {/* Microphone & Camera 2-Column Split */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
        {/* Microphone (Input) */}
        <section className="lg:col-span-7 ms-card p-6 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'micInTitle')}
            </h2>
            <button
              type="button"
              onClick={handleToggleMicTest}
              className={
                testingMic ? 'ms-btn-primary text-xs' : 'ms-btn-secondary text-xs'
              }
            >
              <Icon name="mic" size={14} />
              <span>
                {testingMic
                  ? tr(lang, 'testMicStop')
                  : tr(lang, 'testMicStart')}
              </span>
            </button>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs text-[var(--text-secondary)] block">
              {lang === 'ru' ? 'Активный микрофон' : 'Active Microphone'}
            </label>
            <select
              value={settings.inputDeviceId}
              onChange={(e) => onUpdate({ inputDeviceId: e.target.value })}
              className="ms-select text-sm"
            >
              {inputs.map((dev) => (
                <option key={dev.id} value={dev.id}>
                  {dev.label} — {dev.connection}
                </option>
              ))}
            </select>
          </div>

          {/* Segmented VU Level Meter */}
          <div className="space-y-1.5">
            <div className="flex justify-between text-xs">
              <span className="text-[var(--text-secondary)]">
                {lang === 'ru' ? 'Чувствительность микрофона' : 'Microphone Gain'}
              </span>
              <span className="font-semibold text-[var(--accent)] tabular-nums">
                {settings.micGain}%
              </span>
            </div>
            <input
              type="range"
              min={10}
              max={100}
              value={settings.micGain}
              onChange={(e) => onUpdate({ micGain: Number(e.target.value) })}
              className="ms-range w-full"
            />
            <div className="pt-2 flex items-center gap-1 h-4" aria-label="Mic level meter">
              {Array.from({ length: 24 }, (_, idx) => {
                const threshold = ((idx + 1) / 24) * 100;
                const lit = testingMic && micLevel >= threshold;
                const segColor =
                  idx > 19
                    ? 'var(--status-danger)'
                    : idx > 14
                      ? 'var(--status-warn)'
                      : 'var(--status-ok)';
                return (
                  <span
                    key={idx}
                    className="flex-1 h-2.5 rounded-sm transition-colors duration-75"
                    style={{
                      backgroundColor: lit ? segColor : 'var(--bg-subtle)',
                    }}
                  />
                );
              })}
            </div>
            {micModeNote && (
              <div className="text-[11px] text-[var(--text-muted)]">{micModeNote}</div>
            )}
          </div>

          {/* Speech Processing Toggles */}
          <div className="pt-3 border-t border-[var(--border-hairline)] space-y-2.5">
            <label className="flex items-center gap-2.5 text-xs text-[var(--text-primary)] cursor-pointer">
              <input
                type="checkbox"
                checked={settings.noiseSuppression}
                onChange={(e) =>
                  onUpdate({ noiseSuppression: e.target.checked })
                }
                className="accent-[var(--accent)] w-4 h-4"
              />
              <span>{tr(lang, 'noiseSuppression')}</span>
            </label>
            <label className="flex items-center gap-2.5 text-xs text-[var(--text-primary)] cursor-pointer">
              <input
                type="checkbox"
                checked={settings.echoCancellation}
                onChange={(e) =>
                  onUpdate({ echoCancellation: e.target.checked })
                }
                className="accent-[var(--accent)] w-4 h-4"
              />
              <span>{tr(lang, 'echoCancellation')}</span>
            </label>
            <label className="flex items-center gap-2.5 text-xs text-[var(--text-primary)] cursor-pointer">
              <input
                type="checkbox"
                checked={settings.autoGainControl}
                onChange={(e) =>
                  onUpdate({ autoGainControl: e.target.checked })
                }
                className="accent-[var(--accent)] w-4 h-4"
              />
              <span>{tr(lang, 'autoGainControl')}</span>
            </label>
          </div>
        </section>

        {/* Camera (Video Input) */}
        <section className="lg:col-span-5 ms-card p-6 space-y-4">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">
            {tr(lang, 'camTitle')}
          </h2>

          <div className="space-y-1.5">
            <label className="text-xs text-[var(--text-secondary)] block">
              {lang === 'ru' ? 'Выбранная камера' : 'Selected Camera'}
            </label>
            <select
              value={settings.cameraDeviceId}
              onChange={(e) => onUpdate({ cameraDeviceId: e.target.value })}
              className="ms-select text-sm"
            >
              {cameras.map((cam) => (
                <option key={cam.id} value={cam.id}>
                  {cam.label} ({cam.connection})
                </option>
              ))}
            </select>
          </div>

          <div className="rounded-xl overflow-hidden border border-[var(--border-hairline)] bg-[var(--bg-input)] aspect-[16/10] flex flex-col items-center justify-center p-4 text-center space-y-2">
            <div className="w-11 h-11 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center">
              <Icon name="video" size={20} />
            </div>
            <div className="text-xs font-medium text-[var(--text-primary)]">
              {cameras.find((c) => c.id === settings.cameraDeviceId)?.label}
            </div>
            <div className="text-[11px] text-[var(--text-muted)]">
              {lang === 'ru'
                ? 'Камера включается только во время видеозвонка WebRTC'
                : 'Camera activates only during WebRTC video calls'}
            </div>
          </div>
        </section>
      </div>
    </div>
  );
};
