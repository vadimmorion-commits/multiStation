import { isPhone } from '../lib/nativeAccess';
import React, { useState } from 'react';
import {
  ActiveCallState,
  IncomingCallEvent,
  IncomingMessageAlert,
  Lang,
  MediaResumePrompt,
  MusicRepeatMode,
  MusicTrack,
} from '../types';
import { Icon } from './Icons';

interface GlobalMiniPlayerProps {
  lang: Lang;
  track: MusicTrack;
  visible: boolean;
  isPlaying: boolean;
  progressSec: number;
  shuffle: boolean;
  repeat: MusicRepeatMode;
  volume: number;
  muted: boolean;
  eqPreset: string;
  queue: MusicTrack[];
  callState: ActiveCallState;
  incomingCall: IncomingCallEvent | null;
  incomingAlert: IncomingMessageAlert | null;
  interruptedReason: 'call' | 'message' | null;
  resumePrompt: MediaResumePrompt | null;
  onOpenMusic: () => void;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onSeek: (sec: number) => void;
  onToggleShuffle: () => void;
  onCycleRepeat: () => void;
  onToggleMute: () => void;
  onChangeVolume: (vol: number) => void;
  onSelectTrack: (trackId: string) => void;
  onClose: () => void;
  onResumeAfterInterrupt: () => void;
  onDismissResumePrompt: () => void;
}

function formatDuration(sec: number): string {
  const safe = Math.max(0, Math.floor(sec || 0));
  const m = Math.floor(safe / 60);
  const s = safe % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export const GlobalMiniPlayer: React.FC<GlobalMiniPlayerProps> = ({
  lang,
  track,
  visible,
  isPlaying,
  progressSec,
  shuffle,
  repeat,
  volume,
  muted,
  eqPreset,
  queue,
  callState,
  incomingCall,
  incomingAlert,
  interruptedReason,
  resumePrompt,
  onOpenMusic,
  onTogglePlay,
  onPrev,
  onNext,
  onSeek,
  onToggleShuffle,
  onCycleRepeat,
  onToggleMute,
  onChangeVolume,
  onSelectTrack,
  onClose,
  onResumeAfterInterrupt,
  onDismissResumePrompt,
}) => {
  const [queueOpen, setQueueOpen] = useState(false);

  // Show compact post-call resume bar even if mini-player was closed
  const showResumeOnly = !visible && resumePrompt && resumePrompt.kind === 'music';

  if (!visible && !showResumeOnly) return null;

  // Determine the second explicit state: "during call or banner"
  const isPausedByInterrupt = Boolean(interruptedReason && !isPlaying);
  const isCallOrBannerActive =
    callState.active ||
    Boolean(incomingCall) ||
    Boolean(incomingAlert) ||
    isPausedByInterrupt ||
    Boolean(resumePrompt && resumePrompt.kind === 'music');

  const safeDuration = Math.max(1, track.durationSec || 1);
  const progressPct = Math.min(100, (progressSec / safeDuration) * 100);
  const displayArtist =
    track.artist.trim() ||
    track.folder ||
    (lang === 'ru' ? 'Без исполнителя' : 'Unknown artist');

  const statusTone = isPausedByInterrupt
    ? 'warn'
    : callState.active || incomingCall
      ? 'accent'
      : incomingAlert
        ? 'accent'
        : 'ok';

  const statusText = (() => {
    if (resumePrompt && resumePrompt.kind === 'music') {
      return lang === 'ru'
        ? `${resumePrompt.reason === 'call' ? 'Звонок завершён' : 'Прервано сообщением'} — продолжить «${resumePrompt.title}»?`
        : `${resumePrompt.reason === 'call' ? 'Call ended' : 'Interrupted'} — resume "${resumePrompt.title}"?`;
    }
    if (isPausedByInterrupt) {
      return interruptedReason === 'call'
        ? lang === 'ru'
          ? 'На паузе из-за звонка (активное прерывание)'
          : 'Paused for call (active interrupt)'
        : lang === 'ru'
          ? 'На паузе из-за сообщения (активное прерывание)'
          : 'Paused for message (active interrupt)';
    }
    if (callState.active) {
      return isPlaying
        ? lang === 'ru'
          ? `В звонке с ${callState.peerName} · музыка продолжается`
          : `In call with ${callState.peerName} · music continues`
        : lang === 'ru'
          ? `В звонке с ${callState.peerName} · музыка на паузе`
          : `In call with ${callState.peerName} · music paused`;
    }
    if (incomingCall) {
      return isPlaying
        ? lang === 'ru'
          ? 'Идёт вызов — музыка не прервана'
          : 'Incoming call — music uninterrupted'
        : lang === 'ru'
          ? 'Идёт вызов — музыка на паузе'
          : 'Incoming call — music paused';
    }
    if (incomingAlert) {
      return isPlaying
        ? lang === 'ru'
          ? 'Новое сообщение — воспроизведение продолжается'
          : 'New message — playback continues'
        : lang === 'ru'
          ? 'Новое сообщение — на паузе'
          : 'New message — paused';
    }
    return '';
  })();

  if (showResumeOnly && resumePrompt) {
    return (
      <div
        role="status"
        className="fixed bottom-[calc(4rem+var(--safe-bottom))] lg:bottom-[calc(1rem+var(--safe-bottom)+var(--dock-space))] inset-x-3 lg:left-[17rem] lg:right-5 z-30 ms-card px-4 py-3 shadow-2xl border-[var(--accent)]/50 flex flex-wrap items-center justify-between gap-3"
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-8 h-8 rounded-lg bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
            <Icon name="music" size={16} />
          </div>
          <div className="min-w-0">
            <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
              {statusText}
            </div>
            <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
              {lang === 'ru' ? 'Позиция сохранена:' : 'Saved position:'}{' '}
              {formatDuration(resumePrompt.positionSec)}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={onResumeAfterInterrupt}
            className="ms-btn-primary text-xs py-1.5 px-3"
          >
            <Icon name="play" size={13} />
            <span>{lang === 'ru' ? 'Продолжить' : 'Resume'}</span>
          </button>
          <button
            type="button"
            onClick={onDismissResumePrompt}
            className="ms-btn-ghost p-1.5"
            aria-label={lang === 'ru' ? 'Закрыть' : 'Dismiss'}
          >
            <Icon name="x" size={15} />
          </button>
        </div>
      </div>
    );
  }

  return (
    <div
      role="region"
      aria-label={lang === 'ru' ? 'Глобальный мини-плеер' : 'Global mini-player'}
      data-state={isCallOrBannerActive ? 'call-or-banner' : 'normal'}
      className={`fixed bottom-[calc(3.5rem+var(--safe-bottom))] lg:bottom-[calc(0.75rem+var(--safe-bottom)+var(--dock-space))] inset-x-0 lg:left-[16.75rem] lg:right-4 z-30 lg:rounded-2xl border-t lg:border bg-[var(--bg-surface)]/96 backdrop-blur-md shadow-[var(--shadow-popover)] transition-colors ${
        isCallOrBannerActive
          ? statusTone === 'warn'
            ? 'border-[var(--status-warn)]/60'
            : 'border-[var(--accent)]/60'
          : 'border-[var(--border-hairline)]'
      }`}
    >
      {/* Contextual status strip — State 2: Call / Banner / Paused-by-interrupt */}
      {isCallOrBannerActive && statusText && (
        <div
          className="px-3 sm:px-4 py-1.5 text-[11px] flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border-hairline)]"
          style={{
            backgroundColor:
              statusTone === 'warn' ? 'var(--status-warn-soft)' : 'var(--accent-soft)',
            color: statusTone === 'warn' ? 'var(--status-warn)' : 'var(--accent)',
          }}
        >
          <span className="inline-flex items-center gap-1.5 font-medium min-w-0 truncate">
            <Icon
              name={
                callState.active || incomingCall
                  ? 'phone'
                  : incomingAlert
                    ? 'chat'
                    : 'pause'
              }
              size={12}
            />
            <span className="truncate">{statusText}</span>
          </span>

          <div className="flex items-center gap-1.5 shrink-0">
            {(resumePrompt?.kind === 'music' || isPausedByInterrupt) && (
              <button
                type="button"
                onClick={onResumeAfterInterrupt}
                className="px-2 py-0.5 rounded-md bg-[var(--accent)] text-[var(--accent-ink)] text-[11px] font-semibold cursor-pointer inline-flex items-center gap-1"
              >
                <Icon name="play" size={10} />
                <span>{lang === 'ru' ? 'Продолжить' : 'Resume'}</span>
              </button>
            )}
            {resumePrompt?.kind === 'music' && (
              <button
                type="button"
                onClick={onDismissResumePrompt}
                className="p-0.5 opacity-80 hover:opacity-100 cursor-pointer"
                aria-label={lang === 'ru' ? 'Скрыть подсказку' : 'Dismiss'}
              >
                <Icon name="x" size={12} />
              </button>
            )}
          </div>
        </div>
      )}

      {/* Тонкая полоса сверху — только на узком экране, где ползунок времени спрятан. */}
      <div className="md:hidden relative h-1 w-full bg-[var(--bg-subtle)] lg:rounded-t-2xl overflow-hidden group">
        <div
          className="h-full bg-[var(--accent)] transition-[width] duration-300"
          style={{ width: `${progressPct}%` }}
        />
        <input
          type="range"
          min={0}
          max={safeDuration}
          value={Math.min(safeDuration, Math.floor(progressSec))}
          onChange={(e) => onSeek(Number(e.target.value))}
          aria-label={lang === 'ru' ? 'Перемотка трека' : 'Seek track'}
          className="absolute inset-0 w-full h-3 -top-1 opacity-0 cursor-pointer"
        />
      </div>

      {/* Main mini-player bar */}
      <div className="px-3 sm:px-4 py-2 flex items-center justify-between gap-2 sm:gap-4">
        {/* Track Info — click opens Media → Music on this exact track */}
        <button
          type="button"
          onClick={onOpenMusic}
          className="flex items-center gap-2.5 min-w-0 flex-1 max-w-[300px] text-left cursor-pointer group"
          title={
            lang === 'ru'
              ? 'Открыть «Медиа → Музыка» на этом треке'
              : 'Open Media → Music at this track'
          }
        >
          {track.cover ? (
            <img
              src={track.cover}
              alt={track.title}
              referrerPolicy="no-referrer"
              className="w-10 h-10 rounded-lg object-cover border border-[var(--border-hairline)] shrink-0"
            />
          ) : (
            <div className="w-10 h-10 rounded-lg bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex items-center justify-center text-[var(--text-muted)] shrink-0">
              <Icon name="music" size={18} />
            </div>
          )}
          <div className="min-w-0 flex-1">
            <div className="text-xs font-semibold text-[var(--text-primary)] truncate group-hover:text-[var(--accent)] transition-colors flex items-center gap-1.5">
              <span className="truncate">{track.title}</span>
              {track.sourceKind === 'remote' && (
                <span
                  className="text-[var(--text-muted)] shrink-0"
                  title={
                    track.sourceDevice
                      ? `${lang === 'ru' ? 'Устройство' : 'Peer'}: ${track.sourceDevice}`
                      : undefined
                  }
                >
                  <Icon name="cloud" size={11} />
                </span>
              )}
            </div>
            <div className="text-[11px] text-[var(--text-muted)] truncate tabular-nums">
              {displayArtist}
              {track.isLocalFile
                ? lang === 'ru'
                  ? isPhone() ? ' · На телефоне' : ' · Файл с ПК'
                  : isPhone() ? ' · On the phone' : ' · Local PC'
                : ` · EQ ${eqPreset}`}
            </div>
          </div>
        </button>

        {/* Center transport controls */}
        <div className="flex flex-col items-center gap-1 shrink-0">
          <div className="flex items-center gap-1 sm:gap-1.5">
            <button
              type="button"
              onClick={onToggleShuffle}
              className={`hidden sm:inline-flex p-1.5 rounded-lg cursor-pointer transition-colors ${
                shuffle
                  ? 'text-[var(--accent)] bg-[var(--accent-soft)]'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
              }`}
              aria-label={lang === 'ru' ? 'Случайный порядок' : 'Shuffle'}
              aria-pressed={shuffle}
            >
              <Icon name="shuffle" size={14} />
            </button>
            <button
              type="button"
              onClick={onPrev}
              className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
              aria-label={lang === 'ru' ? 'Предыдущий трек' : 'Previous track'}
            >
              <Icon name="skip-prev" size={16} />
            </button>
            <button
              type="button"
              onClick={onTogglePlay}
              className="w-9 h-9 rounded-xl bg-[var(--accent)] text-[var(--accent-ink)] flex items-center justify-center cursor-pointer hover:opacity-95 transition-opacity"
              aria-label={
                isPlaying
                  ? lang === 'ru'
                    ? 'Пауза'
                    : 'Pause'
                  : lang === 'ru'
                    ? 'Воспроизвести'
                    : 'Play'
              }
            >
              <Icon name={isPlaying ? 'pause' : 'play'} size={16} />
            </button>
            <button
              type="button"
              onClick={onNext}
              className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
              aria-label={lang === 'ru' ? 'Следующий трек' : 'Next track'}
            >
              <Icon name="skip-next" size={16} />
            </button>
            <button
              type="button"
              onClick={onCycleRepeat}
              className={`hidden sm:inline-flex p-1.5 rounded-lg cursor-pointer transition-colors ${
                repeat !== 'off'
                  ? 'text-[var(--accent)] bg-[var(--accent-soft)]'
                  : 'text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
              }`}
              aria-label={
                repeat === 'one'
                  ? lang === 'ru'
                    ? 'Повтор одного трека'
                    : 'Repeat one'
                  : repeat === 'all'
                    ? lang === 'ru'
                      ? 'Повтор списка'
                      : 'Repeat all'
                    : lang === 'ru'
                      ? 'Без повтора'
                      : 'Repeat off'
              }
            >
              <Icon name={repeat === 'one' ? 'repeat-one' : 'repeat'} size={14} />
            </button>
          </div>

          <div className="hidden md:flex items-center gap-2 text-[10px] text-[var(--text-muted)] tabular-nums">
            <span>{formatDuration(progressSec)}</span>
            <input
              type="range"
              min={0}
              max={safeDuration}
              value={Math.min(safeDuration, Math.floor(progressSec))}
              onChange={(e) => onSeek(Number(e.target.value))}
              className="ms-range w-44 h-1"
              aria-label={lang === 'ru' ? 'Позиция воспроизведения' : 'Playback position'}
            />
            <span>{formatDuration(safeDuration)}</span>
          </div>
        </div>

        {/* Right: Volume, Queue, Close */}
        <div className="flex items-center gap-1 sm:gap-1.5 shrink-0 relative">
          <div className="hidden xl:flex items-center gap-1.5 mr-1">
            <button
              type="button"
              onClick={onToggleMute}
              className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
              aria-label={muted ? (lang === 'ru' ? 'Включить звук' : 'Unmute') : lang === 'ru' ? 'Без звука' : 'Mute'}
            >
              <Icon name={muted || volume === 0 ? 'volume-mute' : 'volume'} size={15} />
            </button>
            <input
              type="range"
              min={0}
              max={100}
              value={muted ? 0 : volume}
              onChange={(e) => onChangeVolume(Number(e.target.value))}
              className="ms-range w-20"
              aria-label={lang === 'ru' ? 'Громкость' : 'Volume'}
            />
          </div>

          <button
            type="button"
            onClick={() => setQueueOpen((v) => !v)}
            className={`hidden sm:inline-flex p-1.5 rounded-lg cursor-pointer transition-colors ${
              queueOpen
                ? 'bg-[var(--accent-soft)] text-[var(--accent)]'
                : 'text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]'
            }`}
            aria-label={lang === 'ru' ? 'Очередь воспроизведения' : 'Playback queue'}
          >
            <Icon name="queue" size={16} />
          </button>

          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] cursor-pointer"
            aria-label={lang === 'ru' ? 'Остановить и закрыть плеер' : 'Stop and close player'}
            title={lang === 'ru' ? 'Закрыть и остановить' : 'Close & stop'}
          >
            <Icon name="x" size={16} />
          </button>

          {/* Quick Queue Popover */}
          {queueOpen && (
            <>
              <div
                className="fixed inset-0 z-40"
                onClick={() => setQueueOpen(false)}
              />
              <div className="fixed bottom-[calc(8rem+var(--safe-bottom))] lg:bottom-[calc(5rem+var(--safe-bottom)+var(--dock-space))] right-4 w-72 max-h-80 overflow-y-auto ms-card p-3 shadow-2xl z-50 space-y-2">
                <div className="flex items-center justify-between px-1">
                  <span className="text-xs font-semibold text-[var(--text-primary)]">
                    {lang === 'ru' ? 'Очередь' : 'Up Next'}
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      setQueueOpen(false);
                      onOpenMusic();
                    }}
                    className="text-[11px] text-[var(--accent)] hover:underline cursor-pointer"
                  >
                    {lang === 'ru' ? 'Открыть всё' : 'Open full'}
                  </button>
                </div>
                <div className="divide-y divide-[var(--border-hairline)]">
                  {queue.slice(0, 8).map((qItem) => {
                    const active = qItem.id === track.id;
                    return (
                      <button
                        key={qItem.id}
                        type="button"
                        onClick={() => {
                          onSelectTrack(qItem.id);
                          setQueueOpen(false);
                        }}
                        className={`w-full py-2 px-1.5 rounded-lg flex items-center justify-between gap-2 text-left cursor-pointer ${
                          active ? 'bg-[var(--bg-active)]' : 'hover:bg-[var(--bg-hover)]'
                        }`}
                      >
                        <div className="min-w-0">
                          <div
                            className={`text-xs font-medium truncate ${
                              active
                                ? 'text-[var(--accent)]'
                                : 'text-[var(--text-primary)]'
                            }`}
                          >
                            {qItem.title}
                          </div>
                          <div className="text-[10px] text-[var(--text-muted)] truncate">
                            {qItem.artist || qItem.folder || (lang === 'ru' ? 'Без исполнителя' : 'Unknown')}
                          </div>
                        </div>
                        <span className="text-[10px] text-[var(--text-muted)] tabular-nums shrink-0">
                          {formatDuration(qItem.durationSec)}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
