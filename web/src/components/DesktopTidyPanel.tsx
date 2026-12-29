import React, { useCallback, useEffect, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { localDateTime } from '../lib/dates';
import { errorText } from '../lib/humanError';
import { useModal } from '../lib/useModal';
import { Icon } from './Icons';

interface TidyItem {
  id: string;
  name: string;
  kind: string;
  size: number;
  modified: string;
  action: 'move' | 'remove' | 'none';
  locked: 'public' | 'folder' | 'cloud' | 'link' | 'self' | null;
  folder: string | null;
  target: string | null;
  duplicate_of: string | null;
  has_shortcut: boolean;
}

interface TidyBatch {
  id: string;
  created_at: string;
  dest: string;
  state: 'running' | 'applied' | 'partial' | 'undone';
  moved: number;
  total: number;
  problems: { name: string; error: string }[];
}

interface TidyScan {
  supported: boolean;
  desktop?: string;
  documents?: string;
  root_name?: string;
  items: TidyItem[];
  batches: TidyBatch[];
}

interface TidyPlan {
  plan_id: string;
  dest: string;
  bytes: number;
  ops: { name: string; action: string; from: string; to: string }[];
}

type Text = [string, string];

const GROUPS: { kind: string; title: Text; why: Text }[] = [
  { kind: 'broken', title: ['Нерабочие ярлыки', 'Broken shortcuts'], why: ['Файла, на который ведёт ярлык, больше нет', 'The file this shortcut points to is gone'] },
  { kind: 'duplicate', title: ['Повторяющиеся ярлыки', 'Duplicate shortcuts'], why: ['Открывает то же самое, что и другой ярлык', 'Opens the same thing as another shortcut'] },
  { kind: 'shortcut', title: ['Остальные ярлыки', 'Other shortcuts'], why: ['Рабочий ярлык: убирайте, только если он вам не нужен', 'A working shortcut: remove it only if you do not need it'] },
  { kind: 'installer', title: ['Установщики', 'Installers'], why: ['Файл установки: после установки программы обычно не нужен', 'Setup file: usually not needed once the program is installed'] },
  { kind: 'document', title: ['Документы', 'Documents'], why: ['Документ', 'Document'] },
  { kind: 'spreadsheet', title: ['Таблицы', 'Spreadsheets'], why: ['Таблица', 'Spreadsheet'] },
  { kind: 'presentation', title: ['Презентации', 'Presentations'], why: ['Презентация', 'Presentation'] },
  { kind: 'picture', title: ['Картинки', 'Pictures'], why: ['Картинка', 'Picture'] },
  { kind: 'video', title: ['Видео', 'Videos'], why: ['Видео', 'Video'] },
  { kind: 'archive', title: ['Архивы', 'Archives'], why: ['Архив', 'Archive'] },
  { kind: 'other', title: ['Прочие файлы', 'Other files'], why: ['Тип не распознан', 'Unrecognised type'] },
  { kind: 'folder', title: ['Папки', 'Folders'], why: ['Папка', 'Folder'] },
];

const LOCKED: Record<string, Text> = {
  public: ['Общий рабочий стол всех пользователей: только просмотр', 'Shared desktop of all users: view only'],
  folder: ['Папки не переносятся', 'Folders are not moved'],
  cloud: ['Файл только в облаке: не трогаем', 'Cloud-only file: left alone'],
  link: ['Ссылка на другое место: не трогаем', 'Link to another place: left alone'],
  self: ['Это сама программа MultiStation', 'This is MultiStation itself'],
};

const PROBLEMS: Record<string, Text> = {
  changed: ['файл изменился после разбора', 'the file changed after the scan'],
  busy: ['файл открыт в другой программе', 'the file is open in another program'],
  missing: ['файл не найден в папке назначения', 'the file is no longer in the destination folder'],
  no_space: ['не хватает места', 'not enough free space'],
};

const DEST_ERRORS: Record<string, string> = {
  'Такой папки нет': 'There is no such folder',
  'В эту папку переносить нельзя': 'Files cannot be moved to this folder',
  'Папка назначения не может быть на рабочем столе': 'The destination cannot be on the desktop',
  'Это служебная папка программ': 'This folder belongs to programs',
};

function size(n: number, ru: boolean): string {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(1)} ${ru ? 'ГБ' : 'GB'}`;
  if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)} ${ru ? 'МБ' : 'MB'}`;
  return `${Math.max(1, Math.round(n / 1024))} ${ru ? 'КБ' : 'KB'}`;
}

const PreviewDialog: React.FC<{ plan: TidyPlan; ru: boolean; busy: boolean; onApply: () => void; onCancel: () => void }> = ({
  plan,
  ru,
  busy,
  onApply,
  onCancel,
}) => {
  const title = ru ? `Будет перенесено: ${plan.ops.length}` : `To be moved: ${plan.ops.length}`;
  const modal = useModal(onCancel, title);
  return (
    <div {...modal} data-testid="tidy-preview" className="fixed inset-0 z-50 bg-black/65 flex items-end sm:items-center justify-center p-3 outline-none">
      <div className="ms-card w-full max-w-2xl max-h-full flex flex-col p-4 gap-3 shadow-2xl">
        <h3 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h3>
        <p className="text-xs text-[var(--text-secondary)]">
          {ru
            ? 'Ничего не удаляется: всё переносится в указанные папки, убранные ярлыки тоже. Вернуть можно кнопкой «Отменить».'
            : 'Nothing is deleted: everything is moved to the folders below, removed shortcuts too. «Undo» brings it all back.'}
        </p>
        <ul className="overflow-y-auto min-h-0 space-y-2 text-[11px]">
          {plan.ops.map((op) => (
            <li key={op.from} className="border-b border-[var(--border-hairline)] pb-2 break-all">
              <div className="text-xs font-medium text-[var(--text-primary)]">{op.name}</div>
              <div className="text-[var(--text-muted)]">{op.from}</div>
              <div className="text-[var(--text-secondary)]">→ {op.to}</div>
            </li>
          ))}
        </ul>
        <div className="grid grid-cols-2 gap-3">
          <button type="button" data-autofocus data-testid="tidy-cancel" onClick={onCancel} className="ms-btn-secondary h-10 text-xs">
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button type="button" data-testid="tidy-apply" disabled={busy} onClick={onApply} className="ms-btn-primary h-10 text-xs">
            {busy ? (ru ? 'Переносим…' : 'Moving…') : ru ? 'Перенести' : 'Move'}
          </button>
        </div>
      </div>
    </div>
  );
};

/** «Порядок на рабочем столе» компьютера, на котором работает программа. Ничего не делает без подтверждения. */
export const DesktopTidyPanel: React.FC<{ lang: string }> = ({ lang }) => {
  const ru = lang === 'ru';
  const t = (x: Text) => (ru ? x[0] : x[1]);
  const [scan, setScan] = useState<TidyScan | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [dest, setDest] = useState('');
  const [plan, setPlan] = useState<TidyPlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');

  const load = useCallback(async () => {
    try {
      const data: TidyScan = await nodeApi(`/api/desktop-tidy?lang=${ru ? 'ru' : 'en'}`);
      setScan(data);
      // Ничего не отмечено заранее и после повторного разбора.
      setSelected(new Set());
    } catch (e) {
      setError(errorText(e, 'load'));
    }
  }, [ru]);

  useEffect(() => {
    void load();
  }, [load]);

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await work();
    } catch (e) {
      setPlan(null);
      if (e instanceof ApiError && e.code === 'bad_destination') {
        setError(ru ? e.serverText : DEST_ERRORS[e.serverText] || e.serverText);
      } else if (e instanceof ApiError && e.code === 'stale_scan') {
        setError(ru ? 'Список устарел. Отметьте нужное заново.' : 'The list was out of date. Select the items again.');
        await load();
      } else {
        setError(errorText(e, 'save'));
      }
    } finally {
      setBusy(false);
    }
  };

  const preview = () =>
    run(async () => {
      setPlan(await nodeApi('/api/desktop-tidy/preview', 'POST', { ids: [...selected], dest: dest.trim(), lang: ru ? 'ru' : 'en' }));
    });

  const apply = () =>
    run(async () => {
      const done: TidyBatch = await nodeApi('/api/desktop-tidy/apply', 'POST', { plan_id: plan!.plan_id, confirm: true });
      setPlan(null);
      setNotice(ru ? `Перенесено: ${done.moved} из ${done.total}.` : `Moved: ${done.moved} of ${done.total}.`);
      await load();
    });

  const undo = (id: string) =>
    run(async () => {
      const done: TidyBatch = await nodeApi('/api/desktop-tidy/undo', 'POST', { batch_id: id });
      setNotice(
        done.state === 'undone'
          ? ru
            ? 'Всё возвращено на рабочий стол.'
            : 'Everything is back on the desktop.'
          : ru
            ? 'Вернулось не всё: причины указаны ниже. Можно повторить.'
            : 'Not everything came back: see below. You can try again.',
      );
      await load();
    });

  const toggle = (ids: string[], on: boolean) =>
    setSelected((prev) => {
      const next = new Set(prev);
      ids.forEach((id) => (on ? next.add(id) : next.delete(id)));
      return next;
    });

  if (!scan) {
    return (
      <div className="ms-card p-4 text-xs text-[var(--text-secondary)]" role="status">
        {error || (ru ? 'Разбираем рабочий стол…' : 'Looking at the desktop…')}
      </div>
    );
  }
  if (!scan.supported) {
    return (
      <div className="ms-card p-4 text-xs text-[var(--text-secondary)]">
        {ru ? 'Порядок на рабочем столе доступен только на компьютере с Windows.' : 'Desktop tidying works only on a Windows computer.'}
      </div>
    );
  }

  return (
    <div className="space-y-4" data-testid="desktop-tidy">
      <div className="ms-card p-4 space-y-3">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <p className="text-xs text-[var(--text-secondary)] max-w-xl">
            {ru
              ? 'Разбор рабочего стола того компьютера, где работает программа. Отметьте, что убрать: сначала вы увидите список, и без подтверждения ничего не произойдёт.'
              : 'The desktop of the computer the program runs on. Tick what to move: you will see the list first, and nothing happens without your confirmation.'}
          </p>
          <button type="button" onClick={() => void run(load)} disabled={busy} className="ms-btn-secondary text-xs">
            {ru ? 'Разобрать заново' : 'Scan again'}
          </button>
        </div>
        <p className="text-[11px] text-[var(--text-muted)] break-all">{scan.desktop}</p>
        <label className="block space-y-1 text-xs text-[var(--text-primary)]">
          <span>{ru ? 'Куда переносить (пусто: «Документы»)' : 'Move to (empty: Documents)'}</span>
          <input
            data-testid="tidy-dest"
            value={dest}
            onChange={(e) => setDest(e.target.value)}
            placeholder={scan.documents}
            className="ms-input text-xs"
          />
        </label>
        <p className="text-[11px] text-[var(--text-muted)] break-all">
          {ru ? 'Внутри появится папка' : 'A folder will be created inside'} «{scan.root_name}» {ru ? 'с подпапками по типам.' : 'with a subfolder per type.'}
        </p>
        <p className="text-[11px] text-[var(--text-muted)]">
          {ru
            ? 'Какими ярлыками вы давно не пользовались, программа не определяет: надёжных сведений об этом в Windows нет.'
            : 'The program does not guess which shortcuts you no longer use: Windows keeps no reliable record of that.'}
        </p>
      </div>

      {error && (
        <div role="alert" className="ms-card p-3 text-xs text-[var(--status-danger)]">
          {error}
        </div>
      )}
      {notice && (
        <div role="status" data-testid="tidy-notice" className="ms-card p-3 text-xs text-[var(--text-primary)]">
          {notice}
        </div>
      )}

      {scan.items.length === 0 && (
        <div className="ms-card p-4 text-xs text-[var(--text-secondary)]">{ru ? 'На рабочем столе пусто.' : 'The desktop is empty.'}</div>
      )}

      {GROUPS.map((group) => {
        const items = scan.items.filter((i) => i.kind === group.kind);
        if (!items.length) return null;
        const free = items.filter((i) => !i.locked).map((i) => i.id);
        return (
          <section key={group.kind} data-testid={`tidy-group-${group.kind}`} className="ms-card overflow-hidden">
            <div className="p-3 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
              <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                {t(group.title)} <span className="text-[var(--text-muted)] font-normal">({items.length})</span>
              </h2>
              {free.length > 0 && (
                <label className="text-[11px] text-[var(--text-secondary)] inline-flex items-center gap-1.5 cursor-pointer">
                  <input type="checkbox" checked={free.every((id) => selected.has(id))} onChange={(e) => toggle(free, e.target.checked)} />
                  {ru ? 'Отметить все' : 'Select all'}
                </label>
              )}
            </div>
            <ul className="divide-y divide-[var(--border-hairline)]">
              {items.map((item) => (
                <li key={item.id}>
                  <label className={`flex items-start gap-3 p-3 ${item.locked ? 'opacity-70' : 'cursor-pointer'}`}>
                    <input
                      type="checkbox"
                      className="mt-0.5"
                      aria-label={item.name}
                      disabled={!!item.locked}
                      checked={selected.has(item.id)}
                      onChange={(e) => toggle([item.id], e.target.checked)}
                    />
                    <span className="min-w-0 flex-1 space-y-0.5">
                      <span className="block text-xs font-medium text-[var(--text-primary)] break-all">{item.name}</span>
                      <span className="block text-[11px] text-[var(--text-secondary)] break-all">
                        {item.locked ? t(LOCKED[item.locked]) : t(group.why)}
                        {item.duplicate_of && ` (${ru ? 'как' : 'same as'} «${item.duplicate_of}»)`}
                        {item.kind === 'broken' && item.target && `: ${item.target}`}
                      </span>
                      {item.has_shortcut && !item.locked && (
                        <span className="block text-[11px] text-[var(--status-danger)]">
                          {ru
                            ? 'На этот файл есть ярлык на рабочем столе: после переноса он перестанет открываться.'
                            : 'A desktop shortcut points to this file: it will stop working after the move.'}
                        </span>
                      )}
                      {item.folder && (
                        <span className="block text-[11px] text-[var(--text-muted)]">
                          → {scan.root_name} / {item.folder}
                        </span>
                      )}
                    </span>
                    <span className="shrink-0 text-right text-[11px] text-[var(--text-muted)]">
                      {item.kind !== 'folder' && <span className="block">{size(item.size, ru)}</span>}
                      <span className="block">{localDateTime(item.modified)}</span>
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          </section>
        );
      })}

      {selected.size > 0 && (
        <div className="sticky bottom-3 ms-card p-3 flex flex-wrap items-center justify-between gap-2 shadow-lg">
          <span className="text-xs text-[var(--text-primary)]">
            {ru ? 'Отмечено' : 'Selected'}: {selected.size}
          </span>
          <button type="button" data-testid="tidy-preview-open" disabled={busy} onClick={() => void preview()} className="ms-btn-primary text-xs">
            <Icon name="folder" size={14} />
            <span>{ru ? 'Посмотреть, что будет перенесено' : 'Show what will be moved'}</span>
          </button>
        </div>
      )}

      {scan.batches.length > 0 && (
        <section className="ms-card overflow-hidden" data-testid="tidy-history">
          <h2 className="p-3 border-b border-[var(--border-hairline)] text-sm font-semibold text-[var(--text-primary)]">
            {ru ? 'Что переносили' : 'Earlier moves'}
          </h2>
          <ul className="divide-y divide-[var(--border-hairline)]">
            {scan.batches.map((b) => (
              <li key={b.id} className="p-3 flex items-start justify-between gap-3">
                <div className="min-w-0 space-y-0.5">
                  <div className="text-xs text-[var(--text-primary)]">
                    {localDateTime(b.created_at)}
                    {' · '}
                    {b.state === 'undone'
                      ? ru
                        ? 'отменено, всё на месте'
                        : 'undone, everything is back'
                      : ru
                        ? `перенесено ${b.moved} из ${b.total}`
                        : `moved ${b.moved} of ${b.total}`}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)] break-all">{b.dest}</div>
                  {b.state !== 'undone' &&
                    b.problems.map((p) => (
                      <div key={p.name} className="text-[11px] text-[var(--status-danger)] break-all">
                        {p.name}: {t(PROBLEMS[p.error] || ['не получилось перенести', 'could not be moved'])}
                      </div>
                    ))}
                </div>
                {b.state !== 'undone' && (b.moved > 0 || b.state === 'running') && (
                  <button type="button" data-testid="tidy-undo" disabled={busy} onClick={() => void undo(b.id)} className="ms-btn-secondary text-xs shrink-0">
                    {ru ? 'Отменить' : 'Undo'}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {plan && <PreviewDialog plan={plan} ru={ru} busy={busy} onApply={() => void apply()} onCancel={() => setPlan(null)} />}
    </div>
  );
};
