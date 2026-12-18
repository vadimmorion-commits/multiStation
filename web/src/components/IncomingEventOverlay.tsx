import React, { useEffect, useState } from 'react';
import { IncomingCallEvent, IncomingMessageAlert, Lang } from '../types';
import { Icon } from './Icons';

interface IncomingEventOverlayProps {
  lang: Lang;
  incomingCall: IncomingCallEvent | null;
  incomingAlert: IncomingMessageAlert | null;
  onAcceptCall: (mode: 'video' | 'audio') => void;
  onDeclineCall: () => void;
  onOpenChatFromAlert: (chatId: string) => void;
  onDismissAlert: () => void;
}

export const IncomingEventOverlay: React.FC<IncomingEventOverlayProps> = ({
  lang,
  incomingCall,
  incomingAlert,
  onAcceptCall,
  onDeclineCall,
  onOpenChatFromAlert,
  onDismissAlert,
}) => {
  const [remainingSec, setRemainingSec] = useState<number>(5);

  useEffect(() => {
    if (!incomingAlert?.autoCloseMs) return;
    const totalSec = Math.ceil(incomingAlert.autoCloseMs / 1000);
    setRemainingSec(totalSec);

    const tick = window.setInterval(() => {
      setRemainingSec((s) => (s > 1 ? s - 1 : 0));
    }, 1000);

    const closeTimer = window.setTimeout(() => {
      onDismissAlert();
    }, incomingAlert.autoCloseMs);

    return () => {
      window.clearInterval(tick);
      window.clearTimeout(closeTimer);
    };
  }, [incomingAlert?.id, incomingAlert?.autoCloseMs, onDismissAlert]);

  return (
    <>
      {/* FULL-FOCUS INCOMING CALL (when mode === 'active_interrupt' paused media) */}
      {incomingCall && incomingCall.interruptMedia && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
        >
          <div className="ms-card w-full max-w-md p-6 text-center space-y-5 shadow-2xl border-[var(--accent)]/40">
            <div className="w-16 h-16 mx-auto rounded-2xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center animate-pulse">
              <Icon name={incomingCall.mode === 'video' ? 'video' : 'phone'} size={28} />
            </div>

            <div className="space-y-1">
              <div className="text-xs font-medium text-[var(--accent)]">
                {incomingCall.mode === 'video'
                  ? lang === 'ru'
                    ? 'Входящий видеозвонок · Медиа на паузе'
                    : 'Incoming Video Call · Media Paused'
                  : lang === 'ru'
                    ? 'Входящий аудиозвонок · Медиа на паузе'
                    : 'Incoming Audio Call · Media Paused'}
              </div>
              <h2 className="text-xl font-semibold text-[var(--text-primary)]">
                {incomingCall.peerName}
              </h2>
              <div className="text-xs text-[var(--text-muted)]">
                {incomingCall.peerDevice}
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-center gap-2.5 pt-1">
              <button
                type="button"
                onClick={onDeclineCall}
                className="px-4 py-2.5 rounded-xl bg-[var(--status-danger)] text-white text-xs font-semibold inline-flex items-center gap-2 cursor-pointer"
              >
                <Icon name="phone-off" size={16} />
                <span>{lang === 'ru' ? 'Отклонить' : 'Decline'}</span>
              </button>
              <button
                type="button"
                onClick={() => onAcceptCall('audio')}
                className="ms-btn-secondary text-xs py-2.5 px-4"
              >
                <Icon name="phone" size={15} />
                <span>{lang === 'ru' ? 'Только голос' : 'Audio'}</span>
              </button>
              <button
                type="button"
                onClick={() => onAcceptCall('video')}
                className="ms-btn-primary text-xs py-2.5 px-4"
              >
                <Icon name="video" size={15} />
                <span>{lang === 'ru' ? 'Принять' : 'Accept'}</span>
              </button>
            </div>
          </div>
        </div>
      )}

      {/* NON-BLOCKING FLOATING RINGING CALL BANNER (mode === 'notify_only' or 'away' — media keeps playing!) */}
      {incomingCall && !incomingCall.interruptMedia && (
        <div
          role="alert"
          className="fixed top-16 inset-x-3 sm:inset-x-auto sm:right-4 sm:w-80 z-50 ms-card p-4 shadow-2xl border-[var(--accent)]/50 space-y-3"
        >
          <div className="flex items-start justify-between gap-2">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-9 h-9 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0 animate-pulse">
                <Icon name={incomingCall.mode === 'video' ? 'video' : 'phone'} size={18} />
              </div>
              <div className="min-w-0">
                <div className="text-xs font-semibold text-[var(--text-primary)] truncate">
                  {incomingCall.peerName}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)]">
                  {lang === 'ru'
                    ? 'Идёт звонок · музыка/видео не прерваны'
                    : 'Ringing · music/video uninterrupted'}
                </div>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => onAcceptCall(incomingCall.mode)}
              className="ms-btn-primary text-xs py-1.5 px-3 flex-1"
            >
              <Icon name="phone" size={13} />
              <span>{lang === 'ru' ? 'Ответить' : 'Answer'}</span>
            </button>
            <button
              type="button"
              onClick={onDeclineCall}
              className="px-3 py-1.5 rounded-lg bg-[var(--status-danger-soft)] text-[var(--status-danger)] text-xs font-semibold cursor-pointer"
            >
              {lang === 'ru' ? 'Сбросить' : 'Dismiss'}
            </button>
          </div>
        </div>
      )}

      {/* INCOMING MESSAGE NOTIFICATION (5 sec auto-hide in notify_only, or media-paused alert in active_interrupt) */}
      {incomingAlert && (
        <div
          role="status"
          className="fixed top-16 inset-x-3 sm:inset-x-auto sm:right-4 sm:w-80 z-40 ms-card p-3.5 shadow-2xl border-[var(--accent)]/40 space-y-2"
          style={{ top: incomingCall && !incomingCall.interruptMedia ? '11rem' : '4rem' }}
        >
          <div className="flex items-start justify-between gap-2">
            <button
              type="button"
              onClick={() => onOpenChatFromAlert(incomingAlert.chatId)}
              className="text-left min-w-0 flex-1 space-y-0.5 cursor-pointer"
            >
              <div className="flex items-center gap-1.5">
                <Icon name="chat" size={13} className="text-[var(--accent)] shrink-0" />
                <span className="text-xs font-semibold text-[var(--text-primary)] truncate">
                  {incomingAlert.senderName}
                </span>
                {incomingAlert.autoCloseMs && (
                  <span className="text-[10px] tabular-nums text-[var(--text-muted)] ml-auto">
                    {remainingSec}с
                  </span>
                )}
              </div>
              <p className="text-xs text-[var(--text-secondary)] line-clamp-2">
                {incomingAlert.preview}
              </p>
              <div className="text-[10px] text-[var(--text-muted)]">
                {incomingAlert.interruptMedia
                  ? lang === 'ru'
                    ? 'Воспроизведение медиа поставлено на паузу'
                    : 'Media playback paused'
                  : lang === 'ru'
                    ? 'Музыка и видео продолжают играть · скроется через 5 сек'
                    : 'Media uninterrupted · hides in 5s'}
              </div>
            </button>
            <button
              type="button"
              onClick={onDismissAlert}
              className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer p-0.5"
              aria-label="Close"
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        </div>
      )}
    </>
  );
};
