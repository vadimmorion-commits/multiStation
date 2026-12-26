import React, { useState } from 'react';
import { ActiveCallState, AppSettings, AudioDeviceOption } from '../types';
import { Icon } from './Icons';

interface CallOverlayProps {
  call: ActiveCallState;
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onToggleMute: () => void;
  onToggleCam: () => void;
  onToggleScreen: () => void;
  onHangup: () => void;
}

function formatTimer(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export const CallOverlay: React.FC<CallOverlayProps> = ({
  call,
  settings,
  audioDevices,
  onUpdateSettings,
  onToggleMute,
  onToggleCam,
  onToggleScreen,
  onHangup,
}) => {
  const [showDevices, setShowDevices] = useState(false);
  const [showCallChat, setShowCallChat] = useState(false);
  const [minimized, setMinimized] = useState(false);
  const [lowBandwidth, setLowBandwidth] = useState(false);
  const [callDraft, setCallDraft] = useState('');
  const [callMessages, setCallMessages] = useState<
    { id: string; sender: string; text: string; time: string }[]
  >([
    {
      id: 'cm-1',
      sender: call.peerName || 'Елена',
      text: 'Слышно отлично! Скинь сюда ссылку на тот документ, если удобно.',
      time: 'Сейчас',
    },
  ]);

  if (!call.active) return null;

  const { lang } = settings;
  const outputs = audioDevices.filter((d) => d.kind === 'audiooutput');
  const inputs = audioDevices.filter((d) => d.kind === 'audioinput');
  const cameras = audioDevices.filter((d) => d.kind === 'videoinput');

  const activeOutId = settings.separateCallOutput
    ? settings.callOutputDeviceId
    : settings.outputDeviceId;
  const activeOutLabel =
    outputs.find((o) => o.id === activeOutId)?.label ?? outputs[0]?.label;
  const activeMicLabel =
    inputs.find((i) => i.id === settings.inputDeviceId)?.label ?? inputs[0]?.label;

  const effectiveCamOff = call.camOff || lowBandwidth;

  const handleSendCallMsg = (e: React.FormEvent) => {
    e.preventDefault();
    if (!callDraft.trim()) return;
    const now = new Date();
    const time = `${String(now.getHours()).padStart(2, '0')}:${String(
      now.getMinutes()
    ).padStart(2, '0')}`;
    setCallMessages((prev) => [
      ...prev,
      {
        id: `cm-${Date.now()}`,
        sender: lang === 'ru' ? 'Вы' : 'You',
        text: callDraft.trim(),
        time,
      },
    ]);
    setCallDraft('');
  };

  // Minimized Picture-in-Picture Floating Bar (lets user browse Files/Photos during call)
  if (minimized) {
    return (
      <div
        role="region"
        aria-label={lang === 'ru' ? 'Свёрнутый звонок' : 'Minimized Call'}
        className="fixed bottom-[calc(4rem+var(--safe-bottom))] lg:bottom-[calc(1.25rem+var(--safe-bottom)+var(--dock-space))] inset-x-3 sm:inset-x-auto sm:right-5 sm:w-80 z-50 ms-card p-3.5 shadow-2xl border-[var(--accent)]/50 space-y-2.5"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5 min-w-0">
            <span className="w-2.5 h-2.5 rounded-full bg-[var(--status-ok)] animate-pulse shrink-0" />
            <div className="min-w-0">
              <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                {call.peerName}
              </div>
              <div className="text-[11px] text-[var(--text-muted)] tabular-nums truncate">
                {formatTimer(call.durationSec)} ·{' '}
                {lowBandwidth ? 'Opus 48k' : call.transport}
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setMinimized(false)}
            className="ms-btn-secondary text-[11px] py-1 px-2 shrink-0"
          >
            {lang === 'ru' ? 'Развернуть' : 'Expand'}
          </button>
        </div>

        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={onToggleMute}
            className={`ms-btn-secondary text-[11px] py-1.5 px-2.5 flex-1 ${
              call.muted ? 'border-[var(--status-warn)] text-[var(--status-warn)]' : ''
            }`}
          >
            <Icon name={call.muted ? 'mic-off' : 'mic'} size={13} />
            <span>{call.muted ? (lang === 'ru' ? 'Вкл.' : 'Unmute') : lang === 'ru' ? 'Микрофон' : 'Mute'}</span>
          </button>
          <button
            type="button"
            onClick={onHangup}
            className="px-3 py-1.5 rounded-lg bg-[var(--status-danger)] text-white text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer"
          >
            <Icon name="phone-off" size={13} />
            <span>{lang === 'ru' ? 'Сброс' : 'End'}</span>
          </button>
        </div>
      </div>
    );
  }

  return (
    <div
      id="call-box"
      role="dialog"
      aria-label={lang === 'ru' ? 'Активный звонок WebRTC' : 'Active WebRTC Call'}
      className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-2.5 sm:p-4"
    >
      <div className="ms-card w-full max-w-4xl max-h-[92dvh] overflow-y-auto shadow-2xl">
        {/* Top call metadata + Quality + Minimize (PiP) */}
        <div className="px-5 py-3.5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="font-semibold text-sm text-[var(--text-primary)] truncate">
              {call.peerName}
            </div>
            <div className="text-xs text-[var(--text-muted)] tabular-nums truncate">
              {call.status === 'ringing'
                ? lang === 'ru'
                  ? 'Вызов по WebRTC...'
                  : 'Calling via WebRTC...'
                : `${formatTimer(call.durationSec)} · ${call.transport} · ${
                    lowBandwidth
                      ? lang === 'ru'
                        ? 'Эконом · 48 кбит/с'
                        : 'Low-data · 48 kbps'
                      : '24 ms · 1.8 Мбит/с'
                  } · ${activeOutLabel}`}
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <span className="text-xs font-medium text-[var(--status-ok)] hidden sm:inline">
              {lang === 'ru' ? 'Сквозное шифрование' : 'E2EE'}
            </span>
            <button
              type="button"
              onClick={() => setMinimized(true)}
              className="ms-btn-secondary text-xs py-1 px-2.5"
              title={
                lang === 'ru'
                  ? 'Свернуть в угол (картинка в картинке)'
                  : 'Minimize to floating corner bar'
              }
            >
              <span>{lang === 'ru' ? 'Свернуть (PiP)' : 'Minimize'}</span>
            </button>
          </div>
        </div>

        {/* Main stage + Optional In-Call Side Chat */}
        <div className="grid grid-cols-1 lg:grid-cols-12">
          <div
            className={`${
              showCallChat ? 'lg:col-span-8' : 'lg:col-span-12'
            } relative aspect-[16/9] bg-[#0b1017] overflow-hidden flex items-center justify-center`}
          >
            {call.screenSharing ? (
              <div className="w-full h-full p-6 flex flex-col justify-between bg-[var(--bg-canvas)]">
                <div className="text-xs font-medium text-[var(--accent)]">
                  {lang === 'ru'
                    ? 'Вы демонстрируете экран: MultiStation — Семейный архив'
                    : 'You are sharing your screen: MultiStation — Family Archive'}
                </div>
                <img
                  src="/src/assets/images/photo_mountain_lake_1797595160167.jpg"
                  alt="Shared screen preview"
                  referrerPolicy="no-referrer"
                  className="w-full h-56 object-cover rounded-xl border border-[var(--border-hairline)]"
                />
                <div className="text-xs text-[var(--text-muted)]">
                  1920 × 1080 · 30 fps · VP9 Hardware
                </div>
              </div>
            ) : call.mode === 'video' && !effectiveCamOff ? (
              <>
                <img
                  src="/src/assets/images/photo_autumn_forest_1797595161392.jpg"
                  alt={call.peerName}
                  referrerPolicy="no-referrer"
                  className="w-full h-full object-cover opacity-85"
                />
                <div className="absolute inset-0 bg-gradient-to-t from-black/75 via-transparent to-black/25" />
                <div className="absolute bottom-2.5 left-3 sm:bottom-4 sm:left-4 text-white max-w-[55%]">
                  <div className="text-xs sm:text-sm font-semibold truncate">{call.peerName}</div>
                  <div className="text-[11px] sm:text-xs text-slate-300 truncate">{call.peerDevice}</div>
                </div>
                <div className="absolute bottom-2.5 right-2.5 sm:bottom-4 sm:right-4 w-24 sm:w-36 aspect-[16/10] rounded-lg overflow-hidden border border-white/25 bg-slate-900 flex items-center justify-center text-[10px] sm:text-xs text-slate-300 text-center px-1.5">
                  {lang === 'ru' ? 'Вы (камера вкл.)' : 'You (camera on)'}
                </div>
              </>
            ) : (
              <div className="text-center space-y-3 p-8">
                <div className="w-20 h-20 mx-auto rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center">
                  <Icon name={call.mode === 'video' ? 'cam-off' : 'phone'} size={34} />
                </div>
                <div className="text-lg font-semibold text-white">{call.peerName}</div>
                <div className="text-xs text-slate-400">
                  {lowBandwidth
                    ? lang === 'ru'
                      ? 'Режим слабого интернета: видео отключено, голос Opus 48 кбит/с'
                      : 'Low-bandwidth mode: video paused, Opus 48 kbps voice'
                    : call.muted
                      ? lang === 'ru'
                        ? 'Ваш микрофон выключен'
                        : 'Your microphone is muted'
                      : `${activeMicLabel} · Opus 48 kHz`}
                </div>
              </div>
            )}
          </div>

          {/* In-Call Side Quick Chat */}
          {showCallChat && (
            <aside className="lg:col-span-4 border-t lg:border-t-0 lg:border-l border-[var(--border-hairline)] bg-[var(--bg-surface)] flex flex-col max-h-[360px] lg:max-h-none">
              <div className="px-4 py-2.5 border-b border-[var(--border-hairline)] flex items-center justify-between text-xs font-semibold text-[var(--text-primary)]">
                <span>{lang === 'ru' ? 'Чат во время звонка' : 'In-Call Chat'}</span>
                <button
                  type="button"
                  onClick={() => setShowCallChat(false)}
                  className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  <Icon name="x" size={14} />
                </button>
              </div>

              <div className="flex-1 overflow-y-auto p-3 space-y-2.5">
                {callMessages.map((m) => (
                  <div
                    key={m.id}
                    className="p-2.5 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)] space-y-0.5 text-xs"
                  >
                    <div className="flex justify-between text-[10px] text-[var(--text-muted)]">
                      <span className="font-semibold text-[var(--accent)]">
                        {m.sender}
                      </span>
                      <span className="tabular-nums">{m.time}</span>
                    </div>
                    <p className="text-[var(--text-primary)]">{m.text}</p>
                  </div>
                ))}
              </div>

              <form
                onSubmit={handleSendCallMsg}
                className="p-2.5 border-t border-[var(--border-hairline)] flex gap-1.5"
              >
                <input
                  type="text"
                  value={callDraft}
                  onChange={(e) => setCallDraft(e.target.value)}
                  placeholder={
                    lang === 'ru' ? 'Ссылка или текст...' : 'Link or note...'
                  }
                  className="ms-input py-1.5 text-xs"
                />
                <button type="submit" className="ms-btn-primary py-1.5 px-2.5">
                  <Icon name="send" size={13} />
                </button>
              </form>
            </aside>
          )}
        </div>

        {/* In-Call Audio/Video Device Switcher Drawer */}
        {showDevices && (
          <div className="px-5 py-4 border-t border-[var(--border-hairline)] bg-[var(--bg-elevated)] grid grid-cols-1 md:grid-cols-3 gap-3">
            <div className="space-y-1">
              <label className="text-[11px] font-medium text-[var(--text-secondary)] block">
                {lang === 'ru' ? 'Наушники / Колонки' : 'Speakers / Headset'}
              </label>
              <select
                value={activeOutId}
                onChange={(e) =>
                  onUpdateSettings(
                    settings.separateCallOutput
                      ? { callOutputDeviceId: e.target.value }
                      : { outputDeviceId: e.target.value }
                  )
                }
                className="ms-select text-xs"
              >
                {outputs.map((dev) => (
                  <option key={dev.id} value={dev.id}>
                    {dev.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] font-medium text-[var(--text-secondary)] block">
                {lang === 'ru' ? 'Микрофон' : 'Microphone'}
              </label>
              <select
                value={settings.inputDeviceId}
                onChange={(e) =>
                  onUpdateSettings({ inputDeviceId: e.target.value })
                }
                className="ms-select text-xs"
              >
                {inputs.map((dev) => (
                  <option key={dev.id} value={dev.id}>
                    {dev.label}
                  </option>
                ))}
              </select>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] font-medium text-[var(--text-secondary)] block">
                {lang === 'ru' ? 'Камера' : 'Camera'}
              </label>
              <select
                value={settings.cameraDeviceId}
                onChange={(e) =>
                  onUpdateSettings({ cameraDeviceId: e.target.value })
                }
                className="ms-select text-xs"
              >
                {cameras.map((cam) => (
                  <option key={cam.id} value={cam.id}>
                    {cam.label}
                  </option>
                ))}
              </select>
            </div>
          </div>
        )}

        {/* Call controls */}
        <div className="p-4 flex flex-wrap items-center justify-center gap-2 bg-[var(--bg-surface)] border-t border-[var(--border-hairline)]">
          <button
            type="button"
            onClick={onToggleMute}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              call.muted ? 'border-[var(--status-warn)] text-[var(--status-warn)]' : ''
            }`}
          >
            <Icon name={call.muted ? 'mic-off' : 'mic'} size={15} />
            <span>
              {call.muted
                ? lang === 'ru'
                  ? 'Вкл. микрофон'
                  : 'Unmute'
                : lang === 'ru'
                  ? 'Микрофон'
                  : 'Mute'}
            </span>
          </button>

          <button
            type="button"
            onClick={onToggleCam}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              effectiveCamOff ? 'border-[var(--status-warn)] text-[var(--status-warn)]' : ''
            }`}
          >
            <Icon name={effectiveCamOff ? 'cam-off' : 'video'} size={15} />
            <span>
              {effectiveCamOff
                ? lang === 'ru'
                  ? 'Вкл. камеру'
                  : 'Camera On'
                : lang === 'ru'
                  ? 'Камера'
                  : 'Camera Off'}
            </span>
          </button>

          <button
            type="button"
            onClick={onToggleScreen}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              call.screenSharing ? 'border-[var(--accent)] text-[var(--accent)]' : ''
            }`}
          >
            <Icon name="screen-share" size={15} />
            <span>
              {call.screenSharing
                ? lang === 'ru'
                  ? 'Стоп экран'
                  : 'Stop Share'
                : lang === 'ru'
                  ? 'Экран'
                  : 'Share'}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setLowBandwidth((v) => !v)}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              lowBandwidth ? 'border-[var(--accent)] text-[var(--accent)]' : ''
            }`}
            title={
              lang === 'ru'
                ? 'Снизить трафик при слабом или ограниченном интернете'
                : 'Reduce bandwidth for weak connections'
            }
          >
            <Icon name="wifi" size={15} />
            <span>{lang === 'ru' ? 'Эконом-связь' : 'Low Data'}</span>
          </button>

          <button
            type="button"
            onClick={() => setShowCallChat((v) => !v)}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              showCallChat ? 'border-[var(--accent)] text-[var(--accent)]' : ''
            }`}
          >
            <Icon name="chat" size={15} />
            <span>{lang === 'ru' ? 'Чат' : 'Chat'}</span>
          </button>

          <button
            type="button"
            onClick={() => setShowDevices((v) => !v)}
            className={`ms-btn-secondary text-xs py-2 px-3 ${
              showDevices ? 'border-[var(--accent)] text-[var(--accent)]' : ''
            }`}
          >
            <Icon name="headphones" size={15} />
            <span>{lang === 'ru' ? 'Устройства' : 'Devices'}</span>
          </button>

          <button
            type="button"
            onClick={onHangup}
            className="px-4 py-2 rounded-lg text-xs font-semibold text-white bg-[var(--status-danger)] hover:opacity-90 inline-flex items-center gap-2 cursor-pointer"
          >
            <Icon name="phone-off" size={15} />
            <span>{lang === 'ru' ? 'Завершить' : 'End Call'}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
