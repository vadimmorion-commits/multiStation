import React, { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Lang, PresenceMode } from '../types';
import { Icon } from './Icons';
import { tr } from '../i18n';
import { SHOW_CALLS } from '../lib/hiddenFeatures';

interface PresenceMenuProps {
  /** Только точка статуса и стрелка (размер интерфейса 150 % и крупнее). */
  compact?: boolean;
  lang: Lang;
  effectiveMode: PresenceMode;
  configuredMode: PresenceMode;
  autoAwayMinutes: number;
  isAutoAwayActive: boolean;
  isInLiveCall: boolean;
  onSelectMode: (mode: PresenceMode) => void;
  onChangeAutoAway: (minutes: number) => void;
  onSimulateIncomingCall: () => void;
  onSimulateIncomingMessage: () => void;
  /** Демо-проверки (симуляция звонка/сообщения) показываются только в режиме технических деталей. */
  showDemo?: boolean;
}

export function getPresenceMeta(mode: PresenceMode, lang: Lang) {
  const map: Record<
    PresenceMode,
    { labelRu: string; labelEn: string; descRu: string; descEn: string; badgeBg: string; badgeRing: string; badgeHalo: string }
  > = {
    notify_only: {
      labelRu: 'Уведомления',
      labelEn: 'Notify Only',
      descRu:
        'Звонок показан пока идёт вызов, сообщение — 5 сек. Музыка и видео не прерываются.',
      descEn:
        'Call alert lasts while ringing, message alert 5s. Music & video keep playing.',
      badgeBg: '#2563eb',
      badgeRing: 'rgba(37, 99, 235, 0.26)',
      badgeHalo: 'rgba(37, 99, 235, 0.14)',
    },
    active_interrupt: {
      labelRu: 'Приоритет связи',
      labelEn: 'Interrupt Media',
      descRu:
        'При входящем звонке или сообщении музыка и видео сразу ставятся на паузу.',
      descEn:
        'Incoming calls or messages immediately pause active music and video playback.',
      badgeBg: '#15803d',
      badgeRing: 'rgba(21, 128, 61, 0.26)',
      badgeHalo: 'rgba(21, 128, 61, 0.14)',
    },
    dnd: {
      labelRu: 'Не беспокоить',
      labelEn: 'Do Not Disturb',
      descRu:
        'Без звонков, звука и всплывающих окон. Всё тихо копится в чатах, медиа не прерывается.',
      descEn:
        'Zero rings or popups. Everything silently collects in Chats without interrupting media.',
      badgeBg: '#dc2626',
      badgeRing: 'rgba(220, 38, 38, 0.26)',
      badgeHalo: 'rgba(220, 38, 38, 0.14)',
    },
    in_call: {
      labelRu: 'В звонке (занят)',
      labelEn: 'In a Call (Busy)',
      descRu:
        'Другие видят, что вы разговариваете; второй входящий звонок вежливо отклоняется.',
      descEn:
        'Peers see you are on a call; incoming calls receive an automatic busy notice.',
      badgeBg: '#7c3aed',
      badgeRing: 'rgba(124, 58, 237, 0.26)',
      badgeHalo: 'rgba(124, 58, 237, 0.14)',
    },
    away: {
      labelRu: 'Отошёл',
      labelEn: 'Away',
      descRu:
        'Включается автоматически, когда устройство свободно, либо вручную.',
      descEn:
        'Activates automatically during inactivity or when toggled manually.',
      badgeBg: '#b45309',
      badgeRing: 'rgba(180, 83, 9, 0.26)',
      badgeHalo: 'rgba(180, 83, 9, 0.14)',
    },
  };
  return {
    ...map[mode],
    label: lang === 'ru' ? map[mode].labelRu : map[mode].labelEn,
    desc: lang === 'ru' ? map[mode].descRu : map[mode].descEn,
  };
}

/** Distinct, high-contrast status emblem readable by both silhouette and hue. */
export const PresenceBadge: React.FC<{
  mode: PresenceMode;
  size?: number;
  pulse?: boolean;
  halo?: boolean;
}> = ({ mode, size = 18, pulse = false, halo = false }) => {
  const { badgeBg: bg, badgeRing: ring } = getPresenceMeta(mode, 'ru');

  return (
    <span
      data-presence-badge={mode}
      className="relative inline-flex items-center justify-center rounded-full shrink-0"
      style={{
        width: size,
        height: size,
        boxShadow: halo ? `0 0 0 3px ${ring}` : '0 1px 2px rgba(15, 23, 42, 0.18)',
      }}
      aria-hidden="true"
    >
      {pulse && (
        <span
          className="absolute inset-0 rounded-full opacity-55 animate-ping motion-reduce:animate-none"
          style={{ backgroundColor: bg }}
        />
      )}
      <svg
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        className="relative block"
      >
        <circle cx="12" cy="12" r="11" fill={bg} stroke="rgba(255,255,255,0.85)" strokeWidth="1.2" />
        {mode === 'notify_only' && (
          <>
            <path
              d="M12 6a4 4 0 0 0-4 4v2.6c0 .5-.2 1-.6 1.4l-.8.9c-.3.3-.1.9.4.9h10c.5 0 .7-.6.4-.9l-.8-.9a2 2 0 0 1-.6-1.4V10a4 4 0 0 0-4-4Z"
              fill="#ffffff"
            />
            <path d="M10.4 17.2a1.7 1.7 0 0 0 3.2 0" stroke="#ffffff" strokeWidth="1.5" strokeLinecap="round" />
            <circle cx="16.5" cy="7.5" r="2.2" fill="#93c5fd" stroke={bg} strokeWidth="1" />
          </>
        )}
        {mode === 'active_interrupt' && (
          <path
            d="M7.3 12.3 10.4 15.4 16.9 8.7"
            stroke="#ffffff"
            strokeWidth="2.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        )}
        {mode === 'dnd' && (
          <rect x="6.5" y="10.2" width="11" height="3.6" rx="1.8" fill="#ffffff" />
        )}
        {mode === 'in_call' && (
          <path
            d="M9.6 6.8c.4 0 .8.2 1 .6l.9 1.9c.2.4.1.9-.2 1.2l-1 1a8.5 8.5 0 0 0 2.2 2.2l1-1c.3-.3.8-.4 1.2-.2l1.9.9c.4.2.6.6.6 1v1.7c0 .8-.7 1.4-1.5 1.3-5.2-.6-9.3-4.7-9.9-9.9-.1-.8.5-1.5 1.3-1.5h2.5Z"
            fill="#ffffff"
          />
        )}
        {mode === 'away' && (
          <>
            <circle cx="12" cy="12" r="5.6" stroke="#ffffff" strokeWidth="2.1" />
            <path
              d="M12 8.7v3.6l2.4 1.5"
              stroke="#ffffff"
              strokeWidth="2.1"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </>
        )}
      </svg>
    </span>
  );
};

export const PresenceMenu: React.FC<PresenceMenuProps> = ({
  lang,
  effectiveMode,
  configuredMode,
  autoAwayMinutes,
  isAutoAwayActive,
  isInLiveCall,
  onSelectMode,
  onChangeAutoAway,
  onSimulateIncomingCall,
  onSimulateIncomingMessage,
  showDemo = false,
  compact = false,
}) => {
  const [open, setOpen] = useState(false);
  const current = getPresenceMeta(effectiveMode, lang);

  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);

  // Окно вынесено в document.body: фокус переводим в него сами, а при закрытии возвращаем на кнопку.
  useEffect(() => {
    if (!open) return;
    const trigger = triggerRef.current;
    dialogRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
      const box = dialogRef.current;
      if (e.key !== 'Tab' || !box) return;
      const items = box.querySelectorAll<HTMLButtonElement>('button:not([disabled])');
      const first = items[0];
      const last = items[items.length - 1];
      const at = document.activeElement;
      if (e.shiftKey && (at === first || at === box)) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && at === last) {
        e.preventDefault();
        first?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      const at = document.activeElement;
      if (!at || at === document.body || dialogRef.current?.contains(at)) trigger?.focus();
    };
  }, [open]);

  const modes: PresenceMode[] = [
    'notify_only',
    'active_interrupt',
    'dnd',
    'in_call',
    'away',
  ];

  return (
    <div className="relative">
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="ms-btn-secondary ms-header-btn text-xs gap-2"
        title={
          lang === 'ru'
            ? 'Режим активности и уведомлений'
            : 'Activity & notification mode'
        }
      >
        <PresenceBadge mode={effectiveMode} size={compact ? 20 : 18} pulse={effectiveMode === 'in_call' && isInLiveCall} />
        {!compact && <span className="hidden md:inline max-w-[130px] truncate">{current.label}</span>}
        <Icon name="chevron-down" size={13} className="text-[var(--text-muted)]" />
      </button>

      {open &&
        createPortal(
          <>
            <div
              data-testid="presence-scrim"
              className="fixed inset-0 z-[45] bg-black/45 sm:bg-transparent"
              onClick={() => setOpen(false)}
            />
            {/* на телефоне — лист снизу, шире — окно под шапкой */}
            <div
              ref={dialogRef}
              tabIndex={-1}
              role="dialog"
              aria-label={lang === 'ru' ? 'Режим активности' : 'Activity Mode'}
              className="fixed inset-x-0 bottom-0 sm:inset-x-auto sm:bottom-auto sm:right-4 sm:top-14 sm:w-[356px] max-h-[82dvh] sm:max-h-[calc(100dvh-5rem)] overflow-y-auto overscroll-contain z-[46] ms-card rounded-b-none rounded-t-2xl sm:rounded-xl p-4 pb-[calc(1rem+var(--safe-bottom))] sm:p-3.5 shadow-2xl space-y-3 outline-none"
            >
              <div className="sm:hidden w-10 h-1 rounded-full bg-[var(--border-strong)] mx-auto" aria-hidden="true" />
              <div className="flex items-center justify-between gap-2 pb-2 border-b border-[var(--border-hairline)]">
                <div className="min-w-0">
                  <div className="text-xs font-semibold text-[var(--text-primary)]">
                    {lang === 'ru' ? 'Режим активности' : 'Activity Mode'}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {isInLiveCall
                      ? lang === 'ru'
                        ? 'Идёт звонок — статус «В звонке» активен автоматически'
                        : 'Active call — In-Call status applied automatically'
                      : isAutoAwayActive
                        ? lang === 'ru'
                          ? 'Авто-переход в «Отошёл» из-за простоя'
                          : 'Auto-away active due to idle'
                        : lang === 'ru'
                          ? 'Управляет поведением звонков, чатов и медиа'
                          : 'Controls calls, alerts & media behavior'}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setOpen(false)}
                  className="text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer p-1 shrink-0"
                  aria-label={tr(lang, 'close')}
                >
                  <Icon name="x" size={14} />
                </button>
              </div>

              {/* 5 Activity Mode Options */}
              <div className="space-y-1.5">
                {modes.map((m) => {
                  const meta = getPresenceMeta(m, lang);
                  const selected = effectiveMode === m;
                  const isBase = configuredMode === m && effectiveMode !== m;
                  return (
                    <button
                      key={m}
                      type="button"
                      onClick={() => {
                        onSelectMode(m);
                        setOpen(false);
                      }}
                      className={`w-full text-left p-2.5 rounded-lg border transition-colors cursor-pointer flex items-start gap-2.5 ${
                        selected
                          ? 'border-[var(--accent)]/50'
                          : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                      }`}
                      style={selected ? { borderColor: meta.badgeBg, backgroundColor: meta.badgeHalo } : undefined}
                    >
                      <span className="pt-0.5 shrink-0">
                        <PresenceBadge mode={m} size={28} halo={selected} pulse={m === 'in_call' && isInLiveCall} />
                      </span>
                      <div className="min-w-0 flex-1 space-y-0.5">
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-xs font-semibold text-[var(--text-primary)]">
                            {meta.label}
                          </span>
                          {selected && (
                            <span className="shrink-0 text-[var(--text-primary)]">
                              <Icon name="check" size={14} />
                            </span>
                          )}
                          {isBase && (
                            <span className="text-[10px] text-[var(--text-muted)] shrink-0">
                              {lang === 'ru' ? 'базовый' : 'base'}
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-[var(--text-secondary)] leading-snug">
                          {meta.desc}
                        </p>
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Auto-Away Idle Timer */}
              <div className="pt-2 border-t border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2">
                <span className="text-[11px] text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Авто-«Отошёл» при простое:' : 'Auto-Away idle:'}
                </span>
                <div className="flex items-center gap-1">
                  {[1, 5, 15, 0].map((mins) => (
                    <button
                      key={mins}
                      type="button"
                      onClick={() => onChangeAutoAway(mins)}
                      className={`px-2 py-0.5 rounded text-[11px] font-medium cursor-pointer transition-colors ${
                        autoAwayMinutes === mins
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                      }`}
                    >
                      {mins === 0
                        ? lang === 'ru'
                          ? 'Выкл'
                          : 'Off'
                        : lang === 'ru'
                          ? `${mins} м`
                          : `${mins}m`}
                    </button>
                  ))}
                </div>
              </div>

              {/* Instant Mode Verification Actions */}
              {showDemo && (
              <div className="pt-2 border-t border-[var(--border-hairline)] space-y-1.5">
                <div className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru' ? '(демо) ' : '(demo) '}
                  {lang === 'ru'
                    ? 'Проверить реакцию режима (в т.ч. при музыке/видео):'
                    : 'Test current mode behavior (even while media plays):'}
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {SHOW_CALLS && (
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onSimulateIncomingCall();
                    }}
                    className="ms-btn-secondary text-[11px] py-1.5 px-2"
                  >
                    <Icon name="phone" size={13} />
                    <span>{lang === 'ru' ? 'Тест звонка' : 'Test Call'}</span>
                  </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      onSimulateIncomingMessage();
                    }}
                    className="ms-btn-secondary text-[11px] py-1.5 px-2"
                  >
                    <Icon name="chat" size={13} />
                    <span>{lang === 'ru' ? 'Тест сообщения' : 'Test Msg'}</span>
                  </button>
                </div>
              </div>
              )}
            </div>
          </>,
          document.body,
      )}
    </div>
  );
};
