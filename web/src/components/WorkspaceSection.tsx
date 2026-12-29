import React, { useEffect, useRef, useState } from 'react';
import {
  AppSettings,
  CalendarEvent,
  LibraryEntry,
  NoteItem,
  TaskItem,
} from '../types';
import { tr } from '../i18n';
import { localDateTime } from '../lib/dates';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';
import { DeviceDocsPanel } from './DeviceDocsPanel';
import { ChatConfirmDialog } from './ChatConfirmDialog';

interface WorkspaceSectionProps {
  settings: AppSettings;
  notes: NoteItem[];
  tasks: TaskItem[];
  events: CalendarEvent[];
  library: LibraryEntry[];
  onSaveNote: (id: string, title: string, body: string) => Promise<string | null> | void;
  onCreateNote: () => void;
  onDeleteNote: (id: string) => void;
  onResolveConflict: (id: string, strategy: 'local' | 'remote' | 'merge') => void;
  onAddTask: (title: string, dueDate: string, priority: TaskItem['priority']) => void;
  onToggleTask: (id: string) => void;
  onAddEvent: (title: string, day: number, time: string, note: string, year: number, month: number) => void;
  onToggleEvent: (id: string) => void;
  onAddLibrary: (
    title: string,
    kind: LibraryEntry['kind'],
    status: LibraryEntry['status'],
    rating: number
  ) => void;
}

type WsTab = 'notes' | 'tasks' | 'calendar' | 'library';

const MONTHS_RU = [
  'Январь', 'Февраль', 'Март', 'Апрель', 'Май', 'Июнь',
  'Июль', 'Август', 'Сентябрь', 'Октябрь', 'Ноябрь', 'Декабрь',
];
const MONTHS_EN = [
  'January', 'February', 'March', 'April', 'May', 'June',
  'July', 'August', 'September', 'October', 'November', 'December',
];
const MONTHS_SHORT_RU = [
  'янв.', 'февр.', 'мар.', 'апр.', 'мая', 'июн.',
  'июл.', 'авг.', 'сент.', 'окт.', 'нояб.', 'дек.',
];
const MONTHS_SHORT_EN = [
  'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
  'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec',
];

const NOTE_SAVE_DELAY_MS = 800;

export const WorkspaceSection: React.FC<WorkspaceSectionProps> = ({
  settings,
  notes,
  tasks,
  events,
  library,
  onSaveNote,
  onCreateNote,
  onDeleteNote,
  onResolveConflict,
  onAddTask,
  onToggleTask,
  onAddEvent,
  onToggleEvent,
  onAddLibrary,
}) => {
  const { lang } = settings;
  const [tab, setTab] = useState<WsTab>('notes');
  const [activeNoteId, setActiveNoteId] = useState(notes[0]?.id ?? '');
  const [deleteNoteOpen, setDeleteNoteOpen] = useState(false);

  // Task form
  const [taskTitle, setTaskTitle] = useState('');
  const [taskDue, setTaskDue] = useState('2026-12-22');
  const [taskPriority, setTaskPriority] = useState<TaskItem['priority']>('normal');

  // Calendar form
  const today = new Date();
  const [viewYear, setViewYear] = useState(today.getFullYear());
  const [viewMonth, setViewMonth] = useState(today.getMonth() + 1);
  const [selectedDay, setSelectedDay] = useState(today.getDate());
  const [evTitle, setEvTitle] = useState('');
  const [evTime, setEvTime] = useState('19:00');
  const [evNote, setEvNote] = useState('');

  // Library form
  const [libTitle, setLibTitle] = useState('');
  const [libKind, setLibKind] = useState<LibraryEntry['kind']>('book');
  const [libStatus, setLibStatus] = useState<LibraryEntry['status']>('want');
  const [libRating, setLibRating] = useState(9);

  const activeNote = notes.find((n) => n.id === activeNoteId) ?? notes[0];

  // Заметки: черновик в поле и одно отложенное сохранение на паузу в наборе или по выходу из поля.
  const [draft, setDraft] = useState<{ id: string; title: string; body: string } | null>(null);
  const draftRef = useRef<{ id: string; title: string; body: string } | null>(null);
  const dirtyRef = useRef(false);
  const savingRef = useRef(false);
  const pendingSnapshotRef = useRef<{ id: string; title: string; body: string } | null>(null);
  const timerRef = useRef<number | null>(null);
  const onSaveNoteRef = useRef(onSaveNote);
  onSaveNoteRef.current = onSaveNote;
  const saveNowRef = useRef<() => void>(() => {});
  const scheduleSaveRef = useRef<() => void>(() => {});

  const sendSnapshot = (snapshot: { id: string; title: string; body: string }) => {
    savingRef.current = true;
    Promise.resolve(onSaveNoteRef.current(snapshot.id, snapshot.title, snapshot.body))
      .then((savedId) => {
        if (!savedId || savedId === snapshot.id) return;
        const cur = draftRef.current;
        if (cur && cur.id === snapshot.id) {
          const next = { ...cur, id: savedId };
          draftRef.current = next;
          setDraft(next);
          setActiveNoteId(savedId);
        }
      })
      .catch(() => {
        // Ошибку показал App; при следующей правке попробуем сохранить снова.
      })
      .finally(() => {
        savingRef.current = false;
        if (pendingSnapshotRef.current) {
          const next = pendingSnapshotRef.current;
          pendingSnapshotRef.current = null;
          sendSnapshotRef.current(next);
        } else if (dirtyRef.current) {
          scheduleSaveRef.current();
        }
      });
  };
  const sendSnapshotRef = useRef(sendSnapshot);
  sendSnapshotRef.current = sendSnapshot;

  const saveNow = () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    let snapshot = pendingSnapshotRef.current;
    pendingSnapshotRef.current = null;
    if (!snapshot) {
      if (!dirtyRef.current || !draftRef.current) return;
      snapshot = draftRef.current;
      dirtyRef.current = false;
    }
    if (savingRef.current) {
      pendingSnapshotRef.current = snapshot;
      return;
    }
    sendSnapshotRef.current(snapshot);
  };

  const scheduleSave = () => {
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      saveNowRef.current();
    }, NOTE_SAVE_DELAY_MS);
  };

  saveNowRef.current = saveNow;
  scheduleSaveRef.current = scheduleSave;

  const updateDraft = (patch: { title?: string; body?: string }) => {
    const cur = draftRef.current;
    if (!cur) return;
    const next = { ...cur, ...patch };
    draftRef.current = next;
    setDraft(next);
    dirtyRef.current = true;
    scheduleSaveRef.current();
  };

  // Если выбранной заметки больше нет в списке (например, локальная n-… получила id узла), выбираем первую.
  useEffect(() => {
    if (notes.length && !notes.some((n) => n.id === activeNoteId)) {
      setActiveNoteId(notes[0].id);
    }
  }, [notes, activeNoteId]);

  // Синхронизация черновика с пришедшей заметкой; пока есть несохранённые правки, черновик не перетираем.
  useEffect(() => {
    if (!activeNote) {
      draftRef.current = null;
      setDraft(null);
      return;
    }
    const prev = draftRef.current;
    if (prev && prev.id === activeNote.id) {
      if (dirtyRef.current) return;
      if (prev.title !== activeNote.title || prev.body !== activeNote.body) {
        const next = { id: activeNote.id, title: activeNote.title, body: activeNote.body };
        draftRef.current = next;
        setDraft(next);
      }
      return;
    }
    if (prev && prev.id.startsWith('n-') && !activeNote.id.startsWith('n-')) {
      const next = dirtyRef.current
        ? { ...prev, id: activeNote.id }
        : { id: activeNote.id, title: activeNote.title, body: activeNote.body };
      draftRef.current = next;
      setDraft(next);
      if (dirtyRef.current) scheduleSaveRef.current();
      return;
    }
    const next = { id: activeNote.id, title: activeNote.title, body: activeNote.body };
    draftRef.current = next;
    setDraft(next);
  }, [activeNote?.id, activeNote?.title, activeNote?.body]);

  // При уходе с раздела досохраняем несохранённое.
  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      if (!dirtyRef.current || !draftRef.current) return;
      const snapshot = draftRef.current;
      dirtyRef.current = false;
      if (savingRef.current) {
        pendingSnapshotRef.current = snapshot;
      } else {
        Promise.resolve(onSaveNoteRef.current(snapshot.id, snapshot.title, snapshot.body)).catch(() => {});
      }
    },
    []
  );

  const monthNames = lang === 'ru' ? MONTHS_RU : MONTHS_EN;
  const monthShort = lang === 'ru' ? MONTHS_SHORT_RU : MONTHS_SHORT_EN;
  const daysInMonth = new Date(viewYear, viewMonth, 0).getDate();
  const firstWeekday = (new Date(viewYear, viewMonth - 1, 1).getDay() + 6) % 7;
  const currentYear = today.getFullYear();
  const currentMonth = today.getMonth() + 1;

  const shiftMonth = (delta: number) => {
    const d = new Date(viewYear, viewMonth - 1 + delta, 1);
    const y = d.getFullYear();
    const m = d.getMonth() + 1;
    setViewYear(y);
    setViewMonth(m);
    const dim = new Date(y, m, 0).getDate();
    setSelectedDay((prev) => Math.min(prev, dim));
  };

  const handleTaskSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!taskTitle.trim()) return;
    onAddTask(taskTitle.trim(), taskDue, taskPriority);
    setTaskTitle('');
  };

  const handleEventSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!evTitle.trim()) return;
    onAddEvent(evTitle.trim(), selectedDay, evTime, evNote.trim(), viewYear, viewMonth);
    setEvTitle('');
    setEvNote('');
  };

  const handleLibrarySubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!libTitle.trim()) return;
    onAddLibrary(libTitle.trim(), libKind, libStatus, libRating);
    setLibTitle('');
  };

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">
          {tr(lang, 'wsTitle')}
        </h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {tr(lang, 'wsDesc')}
        </p>
      </div>

      <ScrollTabs lang={lang}>
        {(
          [
            { id: 'notes', icon: 'note' as const, label: tr(lang, 'tabNotes') },
            { id: 'tasks', icon: 'check-square' as const, label: tr(lang, 'tabTasks') },
            { id: 'calendar', icon: 'calendar' as const, label: tr(lang, 'tabCalendar') },
            { id: 'library', icon: 'book' as const, label: tr(lang, 'tabLibrary') },
          ] as const
        ).map((t) => (
          <button
            key={t.id}
            type="button"
            data-active={tab === t.id}
            onClick={() => setTab(t.id)}
            className={`px-3.5 py-2 rounded-lg text-xs font-medium inline-flex items-center gap-2 transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              tab === t.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            <Icon name={t.icon} size={15} />
            <span>{t.label}</span>
          </button>
        ))}
      </ScrollTabs>

      {/* NOTES + CONFLICT RESOLVER */}
      {tab === 'notes' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
          <aside className="lg:col-span-4 ms-card overflow-hidden">
            <div className="p-3.5 border-b border-[var(--border-hairline)] flex items-center justify-between">
              <span className="text-xs font-semibold text-[var(--text-secondary)]">
                {tr(lang, 'tabNotes')} ({notes.length})
              </span>
              <button
                type="button"
                onClick={onCreateNote}
                className="ms-btn-secondary text-xs py-1 px-2.5"
              >
                <Icon name="plus" size={14} />
                <span>{lang === 'ru' ? 'Новая' : 'New'}</span>
              </button>
            </div>
            <div className="divide-y divide-[var(--border-hairline)]">
              {notes.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  onClick={() => {
                    if (dirtyRef.current) saveNowRef.current();
                    setActiveNoteId(n.id);
                  }}
                  className={`w-full text-left p-3.5 transition-colors cursor-pointer ${
                    activeNote?.id === n.id
                      ? 'bg-[var(--bg-active)]'
                      : 'hover:bg-[var(--bg-hover)]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-sm font-semibold text-[var(--text-primary)] truncate">
                      {n.title}
                    </span>
                    {n.conflictVersion && (
                      <span className="text-[11px] font-medium text-[var(--status-warn)] shrink-0">
                        {lang === 'ru' ? 'Конфликт' : 'Conflict'}
                      </span>
                    )}
                  </div>
                  <div className="mt-1 text-xs text-[var(--text-muted)] truncate">
                    {localDateTime(n.updatedAt)} · {n.authorDevice}
                  </div>
                </button>
              ))}
            </div>
          </aside>

          <section className="lg:col-span-8 space-y-4">
            {activeNote && (
              <>
                {activeNote.conflictVersion && (
                  <div className="ms-card p-5 space-y-3 border-[var(--status-warn)]/40 bg-[var(--status-warn-soft)]">
                    <div className="flex items-center gap-2 text-sm font-semibold text-[var(--status-warn)]">
                      <Icon name="alert" size={16} />
                      <span>{tr(lang, 'conflictDetected')}</span>
                    </div>
                    <p className="text-xs text-[var(--text-secondary)]">
                      {lang === 'ru'
                        ? `Два устройства отредактировали заметку офлайн. Версия с «${activeNote.conflictVersion.authorDevice}» (${localDateTime(activeNote.conflictVersion.updatedAt)}):`
                        : `Two devices edited this note offline. Version from "${activeNote.conflictVersion.authorDevice}" (${localDateTime(activeNote.conflictVersion.updatedAt)}):`}
                    </p>
                    <pre className="p-3 rounded-lg bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-xs whitespace-pre-wrap font-sans text-[var(--text-primary)]">
                      {activeNote.conflictVersion.body}
                    </pre>
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        onClick={() => onResolveConflict(activeNote.id, 'merge')}
                        className="ms-btn-primary text-xs"
                      >
                        {tr(lang, 'mergeBoth')}
                      </button>
                      <button
                        type="button"
                        onClick={() => onResolveConflict(activeNote.id, 'local')}
                        className="ms-btn-secondary text-xs"
                      >
                        {tr(lang, 'keepLocal')}
                      </button>
                      <button
                        type="button"
                        onClick={() => onResolveConflict(activeNote.id, 'remote')}
                        className="ms-btn-secondary text-xs"
                      >
                        {tr(lang, 'keepRemote')}
                      </button>
                    </div>
                  </div>
                )}

                <div className="ms-card p-5 space-y-3">
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      value={draft?.title ?? activeNote.title}
                      onChange={(e) => updateDraft({ title: e.target.value })}
                      onBlur={() => saveNowRef.current()}
                      className="ms-input text-base font-semibold"
                    />
                    <button
                      type="button"
                      onClick={() => setDeleteNoteOpen(true)}
                      className="ms-btn-ghost p-2 text-[var(--status-danger)] shrink-0"
                      aria-label={lang === 'ru' ? 'Удалить заметку' : 'Delete note'}
                      title={lang === 'ru' ? 'Удалить заметку' : 'Delete note'}
                      data-testid="note-delete"
                    >
                      <Icon name="trash" size={16} />
                    </button>
                  </div>
                  <textarea
                    rows={10}
                    value={draft?.body ?? activeNote.body}
                    onChange={(e) => updateDraft({ body: e.target.value })}
                    onBlur={() => saveNowRef.current()}
                    className="ms-textarea leading-relaxed"
                  />
                  <div className="text-xs text-[var(--text-muted)]">
                    {lang === 'ru'
                      ? `Автосохранение на этом устройстве · ${localDateTime(activeNote.updatedAt)}`
                      : `Auto-saved on this device · ${localDateTime(activeNote.updatedAt)}`}
                  </div>
                </div>
                {deleteNoteOpen && (
                  <ChatConfirmDialog
                    title={lang === 'ru' ? 'Удалить заметку?' : 'Delete this note?'}
                    text={
                      lang === 'ru'
                        ? `Заметка «${activeNote.title || 'Без названия'}» будет удалена на всех устройствах семьи.`
                        : `The note "${activeNote.title || 'Untitled'}" will be deleted on all family devices.`
                    }
                    choices={[
                      {
                        id: 'delete',
                        label: lang === 'ru' ? 'Удалить' : 'Delete',
                        danger: true,
                        onSelect: () => {
                          setDeleteNoteOpen(false);
                          onDeleteNote(activeNote.id);
                        },
                      },
                    ]}
                    cancelLabel={lang === 'ru' ? 'Отмена' : 'Cancel'}
                    onCancel={() => setDeleteNoteOpen(false)}
                    testId="note-delete-dialog"
                  />
                )}
              </>
            )}
          </section>
        </div>
      )}

      {/* TASKS */}
      {tab === 'tasks' && (
        <div className="space-y-4">
          <form
            onSubmit={handleTaskSubmit}
            className="ms-card p-4 grid grid-cols-1 md:grid-cols-12 gap-3"
          >
            <input
              type="text"
              value={taskTitle}
              onChange={(e) => setTaskTitle(e.target.value)}
              placeholder={lang === 'ru' ? 'Новая семейная или личная задача...' : 'New task...'}
              className="ms-input md:col-span-6"
            />
            <input
              type="date"
              value={taskDue}
              onChange={(e) => setTaskDue(e.target.value)}
              className="ms-input md:col-span-2"
            />
            <select
              value={taskPriority}
              onChange={(e) => setTaskPriority(e.target.value as TaskItem['priority'])}
              className="ms-select md:col-span-2"
            >
              <option value="high">{lang === 'ru' ? 'Высокий' : 'High'}</option>
              <option value="normal">{lang === 'ru' ? 'Обычный' : 'Normal'}</option>
              <option value="low">{lang === 'ru' ? 'Низкий' : 'Low'}</option>
            </select>
            <button type="submit" className="ms-btn-primary md:col-span-2 text-sm">
              <Icon name="plus" size={16} />
              <span>{lang === 'ru' ? 'Добавить' : 'Add'}</span>
            </button>
          </form>

          <div className="ms-card divide-y divide-[var(--border-hairline)]">
            {tasks.map((t) => (
              <label
                key={t.id}
                className="p-4 flex items-start justify-between gap-4 cursor-pointer hover:bg-[var(--bg-hover)] transition-colors"
              >
                <div className="flex items-start gap-3">
                  <input
                    type="checkbox"
                    checked={t.done}
                    onChange={() => onToggleTask(t.id)}
                    className="mt-1 accent-[var(--accent)] w-4 h-4 cursor-pointer"
                  />
                  <div>
                    <div
                      className={`text-sm font-medium ${
                        t.done
                          ? 'line-through text-[var(--text-muted)]'
                          : 'text-[var(--text-primary)]'
                      }`}
                    >
                      {t.title}
                    </div>
                    {t.note && (
                      <div className="text-xs text-[var(--text-secondary)] mt-0.5">
                        {t.note}
                      </div>
                    )}
                  </div>
                </div>
                <div className="text-right shrink-0 text-xs tabular-nums space-y-0.5">
                  <div
                    style={{
                      color:
                        t.priority === 'high'
                          ? 'var(--status-danger)'
                          : t.priority === 'normal'
                            ? 'var(--accent)'
                            : 'var(--text-muted)',
                    }}
                  >
                    {t.priority === 'high'
                      ? lang === 'ru'
                        ? 'Важно'
                        : 'High'
                      : t.priority === 'normal'
                        ? lang === 'ru'
                          ? 'Обычная'
                          : 'Normal'
                        : lang === 'ru'
                          ? 'Низкий'
                          : 'Low'}
                  </div>
                  <div className="text-[var(--text-muted)]">{t.dueDate}</div>
                </div>
              </label>
            ))}
          </div>
        </div>
      )}

      {/* CALENDAR */}
      {tab === 'calendar' && (
        <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
          {/* Interactive Month Grid */}
          <div className="xl:col-span-7 ms-card p-5 space-y-4">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => shiftMonth(-1)}
                  aria-label={lang === 'ru' ? 'Предыдущий месяц' : 'Previous month'}
                  className="ms-btn-ghost w-8 h-8 flex items-center justify-center"
                >
                  <Icon name="chevron-left" size={16} />
                </button>
                <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                  {monthNames[viewMonth - 1]} {viewYear}
                </h2>
                <button
                  type="button"
                  onClick={() => shiftMonth(1)}
                  aria-label={lang === 'ru' ? 'Следующий месяц' : 'Next month'}
                  className="ms-btn-ghost w-8 h-8 flex items-center justify-center"
                >
                  <Icon name="chevron-right" size={16} />
                </button>
              </div>
              <span className="text-xs text-[var(--text-muted)] tabular-nums">
                {lang === 'ru' ? `Выбран день: ${selectedDay}` : `Selected day: ${selectedDay}`}
              </span>
            </div>

            <div className="grid grid-cols-7 gap-1.5 text-center text-[11px] text-[var(--text-muted)]">
              {(lang === 'ru'
                ? ['Пн', 'Вт', 'Ср', 'Чт', 'Пт', 'Сб', 'Вс']
                : ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su']
              ).map((d) => (
                <div key={d} className="py-1 font-medium">
                  {d}
                </div>
              ))}
              {Array.from({ length: firstWeekday }, (_, i) => (
                <div key={`blank-${i}`} />
              ))}
              {Array.from({ length: daysInMonth }, (_, i) => i + 1).map((day) => {
                const dayEvents = events.filter(
                  (ev) =>
                    ev.day === day &&
                    (ev.month ?? currentMonth) === viewMonth &&
                    (ev.year ?? currentYear) === viewYear
                );
                const isSelected = selectedDay === day;
                const isToday =
                  day === today.getDate() &&
                  viewMonth === currentMonth &&
                  viewYear === currentYear;
                return (
                  <button
                    key={day}
                    type="button"
                    onClick={() => setSelectedDay(day)}
                    className={`h-11 rounded-lg text-xs tabular-nums flex flex-col items-center justify-center gap-0.5 transition-colors cursor-pointer border ${
                      isSelected
                        ? 'bg-[var(--accent)] text-[var(--accent-ink)] font-semibold border-transparent'
                        : isToday
                          ? 'bg-[var(--accent-soft)] text-[var(--accent)] border-[var(--accent)]/40 font-semibold'
                          : 'bg-[var(--bg-elevated)] text-[var(--text-primary)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                    }`}
                  >
                    <span>{day}</span>
                    {dayEvents.length > 0 && (
                      <span
                        className="w-1.5 h-1.5 rounded-full"
                        style={{
                          backgroundColor: isSelected
                            ? 'var(--accent-ink)'
                            : 'var(--accent)',
                        }}
                      />
                    )}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Add & List Reminders */}
          <div className="xl:col-span-5 space-y-4">
            <form onSubmit={handleEventSubmit} className="ms-card p-5 space-y-3">
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru'
                  ? `Новое событие (${selectedDay} ${monthShort[viewMonth - 1]})`
                  : `New Event (${monthShort[viewMonth - 1]} ${selectedDay})`}
              </div>
              <input
                type="text"
                value={evTitle}
                onChange={(e) => setEvTitle(e.target.value)}
                placeholder={lang === 'ru' ? 'Название события...' : 'Event title...'}
                className="ms-input text-sm"
              />
              <div className="grid grid-cols-2 gap-2.5">
                <input
                  type="time"
                  value={evTime}
                  onChange={(e) => setEvTime(e.target.value)}
                  className="ms-input text-sm"
                />
                <input
                  type="text"
                  value={evNote}
                  onChange={(e) => setEvNote(e.target.value)}
                  placeholder={lang === 'ru' ? 'Заметка' : 'Note'}
                  className="ms-input text-sm"
                />
              </div>
              <button type="submit" className="ms-btn-primary text-xs w-full">
                <Icon name="plus" size={14} />
                <span>{lang === 'ru' ? 'Добавить напоминание' : 'Add Reminder'}</span>
              </button>
            </form>

            <div className="ms-card divide-y divide-[var(--border-hairline)]">
              {events.map((ev) => (
                <label
                  key={ev.id}
                  className="p-4 flex items-start justify-between gap-3 cursor-pointer hover:bg-[var(--bg-hover)]"
                >
                  <div className="flex items-start gap-2.5">
                    <input
                      type="checkbox"
                      checked={ev.done}
                      onChange={() => onToggleEvent(ev.id)}
                      className="mt-1 accent-[var(--accent)]"
                    />
                    <div>
                      <div
                        className={`text-sm font-medium ${
                          ev.done
                            ? 'line-through text-[var(--text-muted)]'
                            : 'text-[var(--text-primary)]'
                        }`}
                      >
                        {ev.title}
                      </div>
                      <div className="text-xs text-[var(--text-muted)]">{ev.note}</div>
                    </div>
                  </div>
                  <span className="text-xs text-[var(--accent)] font-medium tabular-nums shrink-0">
                    {ev.day} {monthShort[(ev.month ?? currentMonth) - 1]}
                    {ev.year && ev.year !== currentYear ? ` ${ev.year}` : ''} · {ev.time}
                  </span>
                </label>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* LIBRARY */}
      {tab === 'library' && <DeviceDocsPanel lang={lang} kind="book" />}

      {tab === 'library' && (
        <div className="space-y-4">
          <form
            onSubmit={handleLibrarySubmit}
            className="ms-card p-4 grid grid-cols-1 md:grid-cols-12 gap-3"
          >
            <input
              type="text"
              value={libTitle}
              onChange={(e) => setLibTitle(e.target.value)}
              placeholder={lang === 'ru' ? 'Книга, фильм или статья...' : 'Book, film, or article...'}
              className="ms-input md:col-span-5"
            />
            <select
              value={libKind}
              onChange={(e) => setLibKind(e.target.value as LibraryEntry['kind'])}
              className="ms-select md:col-span-2"
            >
              <option value="book">{lang === 'ru' ? 'Книга' : 'Book'}</option>
              <option value="film">{lang === 'ru' ? 'Фильм' : 'Film'}</option>
              <option value="article">{lang === 'ru' ? 'Статья' : 'Article'}</option>
              <option value="course">{lang === 'ru' ? 'Курс' : 'Course'}</option>
            </select>
            <select
              value={libStatus}
              onChange={(e) => setLibStatus(e.target.value as LibraryEntry['status'])}
              className="ms-select md:col-span-2"
            >
              <option value="want">{lang === 'ru' ? 'Хочу' : 'Want'}</option>
              <option value="in_progress">{lang === 'ru' ? 'В процессе' : 'In progress'}</option>
              <option value="done">{lang === 'ru' ? 'Готово' : 'Done'}</option>
            </select>
            <input
              type="number"
              min={1}
              max={10}
              value={libRating}
              onChange={(e) => setLibRating(Number(e.target.value))}
              className="ms-input md:col-span-1 tabular-nums"
              title="1–10"
            />
            <button type="submit" className="ms-btn-primary md:col-span-2 text-sm">
              <Icon name="plus" size={15} />
              <span>{lang === 'ru' ? 'Добавить' : 'Add'}</span>
            </button>
          </form>

          <div className="ms-card divide-y divide-[var(--border-hairline)]">
            {library.map((item) => (
              <div
                key={item.id}
                className="p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-2"
              >
                <div>
                  <div className="text-sm font-semibold text-[var(--text-primary)]">
                    {item.title}
                  </div>
                  <div className="text-xs text-[var(--text-secondary)] mt-0.5">
                    {item.note || '—'}
                  </div>
                </div>
                <div className="text-xs text-[var(--text-muted)] tabular-nums shrink-0">
                  {item.kind} · {item.status} · <strong className="text-[var(--accent)]">{item.rating}/10</strong>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
