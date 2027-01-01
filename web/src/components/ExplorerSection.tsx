// «Проводник» (макет 31.12): две панели и узкая колонка действий между ними; на узком экране — одна панель и окно
// «Куда скопировать?». Всё проверяет узел (src/explorer/). Отличия от макета — docs/design-deviations.md.
import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Lang } from '../types';
import * as ex from '../lib/explorer';
import { useDeviceRole } from '../lib/deviceRole';
import { accessState, isPhone, prepareScan } from '../lib/nativeAccess';
import { useModal } from '../lib/useModal';
import { ChatConfirmDialog, ChatDialogChoice } from './ChatConfirmDialog';
import { ChildModeNotice } from './ChildModeNotice';
import { ExplorerAccessDialog } from './ExplorerAccessDialog';
import { ExplorerPassword } from './ExplorerPassword';
import { EntriesView, Sort, SortKey, sortEntries, useExplorerView, ViewSwitch } from './ExplorerViews';
import { Icon, IconName } from './Icons';

type Side = 'left' | 'right';
/** «sheet» — выбор места назначения на узком экране. */
type PanelKey = Side | 'sheet';

interface Props {
  lang: Lang;
  onNotify: (message: string) => void;
}

/** Где стояли панели: раздел переключают, а место не теряется. */
const memory: Partial<Record<PanelKey, ex.Place>> = {};
/** Больше строк за раз не рисуется: в папке могут быть тысячи файлов. */
const PAGE = 500;

function usePanel(side: PanelKey) {
  const [place, setPlace] = useState<ex.Place>(() => memory[side] ?? { device: 'local', root: '', parts: [] });
  const [roots, setRoots] = useState<ex.Root[] | null>(null);
  const [access, setAccess] = useState<'full' | 'shares' | 'none'>('full');
  const [link, setLink] = useState<ex.Link>('local');
  const [listing, setListing] = useState<ex.Listing | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [limit, setLimit] = useState(PAGE);
  const [tick, setTick] = useState(0);
  const rootsFor = useRef('');

  useEffect(() => {
    memory[side] = place;
  }, [side, place]);

  useEffect(() => {
    let live = true;
    // При обновлении того же устройства прежние корни остаются на экране.
    if (rootsFor.current !== place.device) {
      rootsFor.current = '';
      setRoots(null);
      setLink('local');
    }
    setError(null);
    ex.fetchRoots(place.device)
      .then((reply) => {
        if (!live) return;
        rootsFor.current = place.device;
        setRoots(reply.roots);
        setAccess(reply.access);
        setLink(reply.link);
        setPlace((p) => {
          if (p.device !== place.device || reply.roots.some((r) => r.id === p.root)) return p;
          return { device: p.device, root: reply.roots[0]?.id ?? '', parts: [] };
        });
      })
      .catch((e) => live && setError(e));
    return () => {
      live = false;
    };
  }, [place.device, tick]);

  const key = `${place.device}/${place.root}/${place.parts.join('/')}`;
  useEffect(() => {
    let live = true;
    setSelected([]);
    setListing(null);
    setLimit(PAGE);
    if (!roots || rootsFor.current !== place.device || !roots.some((r) => r.id === place.root)) return;
    setError(null);
    ex.fetchListing(place)
      .then((l) => live && setListing(l))
      .catch((e) => live && setError(e));
    return () => {
      live = false;
    };
    // `place` целиком описан ключом.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, roots]);

  const go = useCallback((next: Partial<ex.Place>) => setPlace((p) => ({ ...p, ...next })), []);
  const open = useCallback(
    (device: string) => setPlace((p) => (p.device === device ? p : { device, root: '', parts: [] })),
    [],
  );
  /** Заново: и корни (доступ могли изменить), и список. */
  const reload = useCallback(() => setTick((n) => n + 1), []);

  return {
    side,
    place,
    roots,
    root: roots?.find((r) => r.id === place.root) ?? null,
    access,
    link,
    listing,
    selected,
    setSelected,
    error,
    limit,
    more: () => setLimit((n) => n + PAGE),
    go,
    open,
    reload,
  };
}

type Panel = ReturnType<typeof usePanel>;

export const ExplorerSection: React.FC<Props> = ({ lang, onNotify }) => {
  const role = useDeviceRole();
  const ru = lang === 'ru';
  if (role.child) {
    return (
      <div className="space-y-3">
        <ChildModeNotice lang={lang} place="explorer" />
      </div>
    );
  }
  return <Explorer ru={ru} onNotify={onNotify} />;
};

interface Ask {
  title: string;
  text: string;
  choices: ChatDialogChoice[];
}

const Explorer: React.FC<{ ru: boolean; onNotify: (message: string) => void }> = ({ ru, onNotify }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const [me, setMe] = useState<ex.ExplorerDevice>({ device_id: 'local', name: '' });
  const [others, setOthers] = useState<ex.ExplorerDevice[] | null>(null);
  const [restored] = useState(() => Boolean(memory.right));
  const left = usePanel('left');
  const right = usePanel('right');
  const [active, setActive] = useState<Side>('left');
  const [ask, setAsk] = useState<Ask | null>(null);
  const [folderName, setFolderName] = useState<string | null>(null);
  const [showAccess, setShowAccess] = useState(false);
  const [busy, setBusy] = useState(false);
  const [jobs, setJobs] = useState<ex.Job[]>([]);
  const [jobsTick, setJobsTick] = useState(0);
  const running = useRef<Set<string>>(new Set());
  const panels = { left, right };
  const dragged = useRef<{ side: Side; names: string[] } | null>(null);
  const [sheet, setSheet] = useState<{ move: boolean } | null>(null);
  const [hidden, setHidden] = useState<string[]>([]);
  const [shares, setShares] = useState<ex.Share[]>([]);
  const loadShares = useCallback(() => {
    ex.fetchAccess().then(
      (a) => setShares(a.shares),
      () => {},
    );
  }, []);
  useEffect(loadShares, [loadShares]);
  const [layout, setLayoutState] = useState<'dual' | 'single'>(() => (localStorage.getItem('dpp_explorer_layout') === 'single' ? 'single' : 'dual'));
  const setLayout = (next: 'dual' | 'single') => {
    localStorage.setItem('dpp_explorer_layout', next);
    setLayoutState(next);
  };
  const frame = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(true);
  useLayoutEffect(() => {
    const box = frame.current;
    if (!box) return;
    const watch = new ResizeObserver(() => setWide(box.clientWidth >= 768));
    watch.observe(box);
    return () => watch.disconnect();
  }, []);
  const dual = wide && layout === 'dual';
  const source = panels[active];
  const target = panels[active === 'left' ? 'right' : 'left'];

  useEffect(() => {
    let live = true;
    const load = () =>
      ex
        .fetchDevices()
        .then((d) => {
          if (!live) return;
          setMe(d.me);
          setOthers(d.devices);
        })
        .catch(() => live && setOthers((o) => o ?? []));
    void load();
    const timer = window.setInterval(load, 15000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, []);

  // В первый раз справа — другое устройство семьи, если оно есть.
  const openRight = right.open;
  useEffect(() => {
    if (!restored && others && others.length > 0) openRight(others[0].device_id);
    // только когда список устройств появился
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [others === null]);

  const reloadLeft = left.reload;
  const reloadRight = right.reload;
  useEffect(() => {
    let live = true;
    let timer = 0;
    const poll = () =>
      ex
        .fetchJobs()
        .then(({ jobs: list }) => {
          if (!live) return;
          setJobs(list);
          const now = new Set(list.filter((j) => j.state === 'running').map((j) => j.id));
          if ([...running.current].some((id) => !now.has(id))) {
            reloadLeft();
            reloadRight();
          }
          running.current = now;
          if (now.size) timer = window.setTimeout(poll, 700);
        })
        .catch(() => {
          if (live && running.current.size) timer = window.setTimeout(poll, 2000);
        });
    void poll();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [jobsTick, reloadLeft, reloadRight]);

  const deviceName = (id: string) =>
    id === 'local' || id === me.device_id ? me.name || t('Это устройство', 'This device') : others?.find((d) => d.device_id === id)?.name ?? t('Устройство', 'Device');

  const whereText = (panel: Panel) =>
    [deviceName(panel.place.device), panel.root ? ex.rootName(panel.root, ru) : '', ...panel.place.parts].filter(Boolean).join(' / ');

  const namesText = (names: string[]) =>
    names.length === 1 ? `«${names[0]}»` : `${names.slice(0, 3).map((n) => `«${n}»`).join(', ')}${names.length > 3 ? t(` и ещё ${names.length - 3}`, ` and ${names.length - 3} more`) : ''}`;

  const canCopy = source.selected.length > 0 && !!target.root?.write && !!target.listing;
  const canMove = canCopy && !!source.root?.trash;
  const canDelete = source.selected.length > 0 && !!source.root?.trash;
  const canMkdir = !!source.root?.write && !!source.listing;

  // Неактивная кнопка молчит, поэтому причину пишем рядом.
  const targetName = deviceName(target.place.device);
  const whyNoCopy = canCopy
    ? ''
    : ex.errorCode(target.error) === 'explorer_password'
      ? t(`Сначала введите пароль доступа «${targetName}».`, `First enter the access password of “${targetName}”.`)
    : !target.root || !target.listing
      ? t(
          `Копировать пока некуда: на «${targetName}» не открыта ни одна папка. Откройте проводник на том устройстве и в «Доступ к этому устройству» отметьте этот компьютер.`,
          `Nowhere to copy yet: no folder is open on “${targetName}”. Open the explorer on that device and allow this computer in “Access to this device”.`,
        )
      : !target.root.write
        ? t(`В эту папку на «${targetName}» можно только смотреть, добавлять файлы нельзя.`, `This folder on “${targetName}” is read only.`)
        : t('Отметьте галочкой файлы или папки для копирования.', 'Tick the files or folders to copy.');

  const fail = (e: unknown) => onNotify(ex.errorText(e, ru));

  const begin = async (transfer: ex.Transfer) => {
    setAsk(null);
    try {
      const { id } = await ex.startCopy(transfer);
      // Копирование могло закончиться до первого опроса: всё равно обновить панели.
      running.current.add(id);
      source.setSelected([]);
      setJobsTick((n) => n + 1);
    } catch (e) {
      fail(e);
    }
  };

  const transfer = async (move: boolean, origin: Panel = source, destination: Panel = target, names: string[] = origin.selected) => {
    if (!names.length || !destination.root?.write || !destination.listing || (move && !origin.root?.trash)) return;
    const request: ex.Transfer = { from: origin.place, to: destination.place, names, move };
    const from = whereText(origin);
    const to = whereText(destination);
    setBusy(true);
    try {
      const plan = await ex.fetchPlan(request);
      const summary = t(
        `Файлов: ${plan.files}, папок: ${plan.folders}, всего ${ex.sizeText(plan.bytes, ru)}.`,
        `Files: ${plan.files}, folders: ${plan.folders}, ${ex.sizeText(plan.bytes, ru)} in total.`,
      );
      const lines = [t(`Из: ${from}`, `From: ${from}`), t(`В: ${to}`, `To: ${to}`), summary];
      if (plan.free !== null && plan.bytes > plan.free) lines.push(t('Внимание: в приёмнике может не хватить места.', 'Warning: there may not be enough space.'));
      if (plan.link === 'relay') lines.push(t('Связь идёт через сервер-посредник: большие файлы копируются долго. Копирование можно отменить в любой момент.', 'The connection goes through a relay server: large files take long. You can cancel at any time.'));
      if (plan.links) lines.push(t('Ссылки на папки не копируются.', 'Folder links are not copied.'));
      if (move)
        lines.push(
          t(
            'После копирования исходное отправится в корзину там, откуда переносите. Что не скопировалось, останется на месте.',
            'After copying, the originals go to the recycle bin. Anything not copied stays where it is.',
          ),
        );
      const verb = move ? t('Перенести', 'Move') : t('Копировать', 'Copy');
      const choices: ChatDialogChoice[] = [];
      if (plan.conflicts_total === 0) {
        choices.push({ id: 'go', label: verb, onSelect: () => void begin(request) });
      } else {
        lines.push(
          t(
            `Уже есть с таким именем (${plan.conflicts_total}): ${plan.conflicts.slice(0, 5).join(', ')}${plan.conflicts_total > 5 ? ' …' : ''}`,
            `Already exist (${plan.conflicts_total}): ${plan.conflicts.slice(0, 5).join(', ')}${plan.conflicts_total > 5 ? ' …' : ''}`,
          ),
        );
        choices.push({
          id: 'rename',
          label: t('Сохранить оба', 'Keep both'),
          hint: t('Новые файлы получат имя с номером.', 'New files get a numbered name.'),
          onSelect: () => void begin({ ...request, conflicts: 'rename' }),
        });
        choices.push({
          id: 'skip',
          label: t('Пропустить такие', 'Skip those'),
          onSelect: () => void begin({ ...request, conflicts: 'skip' }),
        });
        if (plan.can_replace)
          choices.push({
            id: 'overwrite',
            label: t('Заменить', 'Replace'),
            hint: t('Файлы в приёмнике будут заменены.', 'Files at the destination are replaced.'),
            danger: true,
            onSelect: () => void begin({ ...request, conflicts: 'overwrite' }),
          });
      }
      setAsk({ title: `${verb} ${namesText(request.names)}?`, text: lines.join('\n'), choices });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  const remove = () => {
    if (!canDelete) return;
    const names = source.selected;
    const place = source.place;
    const panel = source;
    setAsk({
      title: t(`Удалить в корзину ${namesText(names)}?`, `Move ${namesText(names)} to the recycle bin?`),
      text: t(`Откуда: ${whereText(source)}. Файлы попадут в корзину того устройства.`, `From: ${whereText(source)}. They go to that device's recycle bin.`),
      choices: [
        {
          id: 'delete',
          label: t('В корзину', 'To recycle bin'),
          danger: true,
          onSelect: () => {
            setAsk(null);
            ex.trashItems(place, names)
              .then((r) => {
                onNotify(
                  r.problems.length
                    ? `${t(`Удалено: ${r.removed} из ${names.length}.`, `Removed ${r.removed} of ${names.length}.`)} ${ex.reasonText(r.problems[0].code, ru)}`
                    : t(`В корзине: ${r.removed}`, `In the recycle bin: ${r.removed}`),
                );
                panel.reload();
              })
              .catch(fail);
          },
        },
      ],
    });
  };

  const createFolder = async (name: string) => {
    setFolderName(null);
    try {
      await ex.makeFolder({ ...source.place, parts: [...source.place.parts, name.trim()] });
      source.reload();
    } catch (e) {
      fail(e);
    }
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (e.target instanceof HTMLSelectElement) return;
    const actions: Record<string, () => void> = {
      F5: () => void transfer(false),
      F6: () => void transfer(true),
      F7: () => canMkdir && setFolderName(''),
      F8: remove,
      Delete: remove,
      Backspace: () => source.place.parts.length && source.go({ parts: source.place.parts.slice(0, -1) }),
    };
    if (actions[e.key]) {
      e.preventDefault();
      actions[e.key]();
    }
  };

  // Что предложить открыть: отмеченную галочкой папку этого компьютера, иначе ту, в которую зашли.
  const local = [source, target].filter((p) => p.place.device === 'local' && p.root && p.listing);
  const ticked = local.find((p) => p.selected.length === 1 && p.listing!.entries.some((e) => e.dir && e.name === p.selected[0]));
  const entered = local.find((p) => p.place.parts.length > 0 || !['drive', 'home'].includes(p.root!.kind));
  const ownPanel = ticked ?? entered;
  const ownParts = ownPanel ? (ownPanel === ticked ? [...ownPanel.place.parts, ownPanel.selected[0]] : ownPanel.place.parts) : [];

  const count = source.selected.length;
  const bytes = (source.listing?.entries ?? []).reduce((sum, e) => sum + (source.selected.includes(e.name) ? e.size : 0), 0);
  const canShare = source.place.device === 'local' && ticked === source;
  const other: Side = active === 'left' ? 'right' : 'left';
  const sharedText = shares.length
    ? `${t('Открыто', 'Shared')}: ${shares.slice(0, 2).map((s) => `«${s.name}»`).join(', ')}${shares.length > 2 ? t(` и ещё ${shares.length - 2}`, ` and ${shares.length - 2} more`) : ''}`
    : t('Папки не открыты', 'No folders shared');
  const swap = () => {
    const a = left.place;
    left.go(right.place);
    right.go(a);
  };
  // Перетащили из другой панели: копирование с тем же подтверждением, что и кнопкой.
  const drop = (side: Side) => {
    const d = dragged.current;
    dragged.current = null;
    if (d && d.side !== side) void transfer(false, panels[d.side], panels[side], d.names);
  };
  const barButton = 'ms-btn-secondary !py-1 !px-2.5 !text-xs !rounded-lg disabled:opacity-45';
  const railButton = 'relative w-9 h-9 rounded-lg border border-[var(--border-hairline)] flex items-center justify-center cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed';

  return (
    <div ref={frame} className="flex flex-col gap-2 min-h-0 lg:h-[calc(100dvh-9rem)] lg:min-h-[34rem]" data-testid="explorer" onKeyDown={onKey}>
      <div className="shrink-0 flex flex-wrap items-center gap-x-2.5 gap-y-1.5" data-testid="explorer-shares-bar">
        <h1 className="text-base sm:text-lg font-bold tracking-tight text-[var(--text-primary)]">{t('Проводник', 'Explorer')}</h1>
        <span className="inline-flex items-center gap-1.5 min-w-0 flex-1 text-xs text-[var(--text-secondary)]">
          <Icon name="share" size={13} className={shares.length ? 'text-[var(--accent)] shrink-0' : 'opacity-60 shrink-0'} />
          <span className="truncate">{sharedText}</span>
        </span>
        <button type="button" data-testid="explorer-open-access" className={barButton} onClick={() => setShowAccess(true)}>
          <Icon name="shield" size={13} />
          <span>{t('Доступ', 'Access')}</span>
        </button>
        {wide && (
          <div role="group" aria-label={t('Режим панелей', 'Panel layout')} className="inline-flex p-0.5 rounded-lg border border-[var(--border-hairline)]">
            {([['dual', t('Две', 'Dual')], ['single', t('Одна', 'Single')]] as const).map(([id, label]) => (
              <button
                key={id}
                type="button"
                data-testid={`explorer-layout-${id}`}
                aria-pressed={layout === id}
                onClick={() => setLayout(id)}
                className={`px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer ${layout === id ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'text-[var(--text-secondary)]'}`}
              >
                {label}
              </button>
            ))}
          </div>
        )}
      </div>

      {jobs.length > 0 && (
        <div className="shrink-0 space-y-1.5 max-h-48 overflow-y-auto" aria-live="polite">
          {[...jobs]
            .reverse()
            .filter((job) => !hidden.includes(job.id))
            .slice(0, 4)
            .map((job) => (
              <JobView key={job.id} job={job} ru={ru} deviceName={deviceName} onClose={() => setHidden((list) => [...list, job.id])} onCancel={() => void ex.cancelJob(job.id).then(() => setJobsTick((n) => n + 1)).catch(fail)} />
            ))}
        </div>
      )}

      {/* Высота строки постоянна: панель становится активной по нажатию, и если бы от этого что-то появлялось или
          пропадало выше списка, нажатие уходило бы мимо. */}
      <div className={`shrink-0 flex items-center gap-2 ${dual ? 'h-11' : 'min-h-11 flex-wrap'}`}>
          {count > 0 && (
            <div data-testid="explorer-selection-bar" className="shrink-0 flex flex-wrap items-center gap-1.5 rounded-xl border border-[var(--accent)]/45 bg-[var(--accent-soft)] px-2 py-1">
              <button type="button" aria-label={t('Снять выбор', 'Clear selection')} onClick={() => source.setSelected([])} className="w-8 h-8 md:w-6 md:h-6 rounded-md flex items-center justify-center cursor-pointer hover:bg-[var(--bg-hover)]">
                <Icon name="x" size={13} />
              </button>
              <span className="text-xs font-semibold tabular-nums mr-1">
                {count} {t('выбр.', 'sel.')}
                {bytes > 0 && <span className="hidden sm:inline font-normal text-[var(--text-secondary)]"> · {ex.sizeText(bytes, ru)}</span>}
              </span>
              {dual ? (
                <>
                  <button type="button" data-testid="explorer-bar-copy" className={barButton} disabled={!canCopy || busy} onClick={() => void transfer(false)} title="F5">
                    <Icon name="copy" size={13} />
                    <span>{t('Копировать', 'Copy')}</span>
                  </button>
                  <button type="button" data-testid="explorer-bar-move" className={barButton} disabled={!canMove || busy} onClick={() => void transfer(true)} title="F6">
                    {t('Перенести', 'Move')}
                  </button>
                </>
              ) : (
                <>
                  <button type="button" data-testid="explorer-bar-copy" className={barButton} disabled={busy} onClick={() => setSheet({ move: false })}>
                    <Icon name="copy" size={13} />
                    <span>{t('Копировать…', 'Copy…')}</span>
                  </button>
                  <button type="button" data-testid="explorer-bar-move" className={barButton} disabled={busy || !source.root?.trash} onClick={() => setSheet({ move: true })}>
                    {t('Перенести…', 'Move…')}
                  </button>
                </>
              )}
              <button type="button" data-testid="explorer-delete" className={`${barButton} !text-[var(--status-danger)]`} disabled={!canDelete} onClick={remove} title={t('В корзину (F8)', 'To recycle bin (F8)')} aria-label={t('В корзину', 'To recycle bin')}>
                <Icon name="trash" size={13} />
              </button>
              {canShare && (
                <button type="button" data-testid="explorer-bar-share" className={barButton} onClick={() => setShowAccess(true)} title={t('Открыть доступ', 'Share')} aria-label={t('Открыть доступ', 'Share')}>
                  <Icon name="share" size={13} />
                </button>
              )}
            </div>
          )}
        <p data-testid="explorer-why" role="status" title={dual ? whyNoCopy : ''} className="min-w-0 flex-1 text-[11px] leading-snug text-[var(--text-secondary)] line-clamp-2">
          {dual ? whyNoCopy : ''}
        </p>
      </div>

      <div className={`flex-1 min-h-0 grid gap-2 items-stretch ${dual ? 'grid-cols-[minmax(0,1fr)_46px_minmax(0,1fr)]' : 'grid-cols-1'}`}>
        {(['left', 'right'] as Side[]).map((side) => (
          <React.Fragment key={side}>
            {side === 'right' && dual && (
              <div className="ms-card !p-1 flex flex-col items-center justify-center gap-1.5">
                <button type="button" data-testid="explorer-swap" className={railButton} onClick={swap} title={t('Поменять панели местами', 'Swap panels')} aria-label={t('Поменять панели местами', 'Swap panels')}>
                  <Icon name="sync" size={15} />
                </button>
                <button type="button" data-testid="explorer-copy" className={`${railButton} !border-[var(--accent)] bg-[var(--accent)] text-[var(--accent-ink)]`} disabled={!canCopy || busy} onClick={() => void transfer(false)} title={`${t('Копировать на', 'Copy to')} «${targetName}» (F5)`} aria-label={`${t('Копировать на', 'Copy to')} ${targetName}`}>
                  <Icon name={other === 'right' ? 'chevron-right' : 'chevron-left'} size={18} />
                  {count > 0 && <span className="absolute -top-1.5 -right-1.5 min-w-[17px] h-[17px] px-1 rounded-full bg-[var(--text-primary)] text-[var(--bg-canvas)] text-[10px] font-bold flex items-center justify-center">{count}</span>}
                </button>
                <button type="button" data-testid="explorer-move" className={railButton} disabled={!canMove || busy} onClick={() => void transfer(true)} title={`${t('Перенести на', 'Move to')} «${targetName}» (F6)`} aria-label={`${t('Перенести на', 'Move to')} ${targetName}`}>
                  <Icon name="copy" size={14} />
                </button>
              </div>
            )}
            <PanelView
              ru={ru}
              panel={panels[side]}
              visible={dual || active === side}
              direction={dual ? (active === side ? 'from' : 'to') : null}
              onActivate={() => setActive(side)}
              me={me}
              others={others ?? []}
              onDrag={(name) => {
                const p = panels[side];
                dragged.current = name === null ? null : { side, names: p.selected.includes(name) ? p.selected : [name] };
              }}
              incoming={() => (dragged.current && dragged.current.side !== side ? dragged.current.names.length : 0)}
              onDrop={() => drop(side)}
              onMkdir={() => {
                setActive(side);
                setFolderName('');
              }}
            />
          </React.Fragment>
        ))}
      </div>

      {sheet && (
        <TargetSheet
          ru={ru}
          move={sheet.move}
          count={count}
          me={me}
          others={others ?? []}
          start={target.place}
          onClose={() => setSheet(null)}
          onConfirm={(panel) => {
            setSheet(null);
            void transfer(sheet.move, source, panel, source.selected);
          }}
        />
      )}
      {ask && (
        <ChatConfirmDialog testId="explorer-confirm" title={ask.title} text={ask.text} choices={ask.choices} cancelLabel={t('Отмена', 'Cancel')} onCancel={() => setAsk(null)} />
      )}
      {folderName !== null && <NameDialog ru={ru} value={folderName} onChange={setFolderName} onCancel={() => setFolderName(null)} onDone={(name) => void createFolder(name)} />}
      {showAccess && (
        <ExplorerAccessDialog
          ru={ru}
          folder={ownPanel ? { root: ownPanel.place.root, parts: ownParts, label: [whereText(ownPanel), ...(ownPanel === ticked ? [ownPanel.selected[0]] : [])].join(' / ') } : null}
          onClose={() => {
            setShowAccess(false);
            loadShares();
            left.reload();
            right.reload();
          }}
          onNotify={onNotify}
        />
      )}
    </div>
  );
};

const ONE_TAP_KEY = 'dpp_explorer_one_tap';
const RECENT_KEY = 'dpp_explorer_recent';

/** Недавние папки этого окна: быстрый возврат рядом с дисками. */
function recentPlaces(): ex.Place[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(list) ? list.filter((p) => p && typeof p.device === 'string' && typeof p.root === 'string' && Array.isArray(p.parts)) : [];
  } catch {
    return [];
  }
}

function remember(place: ex.Place) {
  const key = JSON.stringify([place.device, place.root, place.parts]);
  const rest = recentPlaces().filter((p) => JSON.stringify([p.device, p.root, p.parts]) !== key);
  localStorage.setItem(RECENT_KEY, JSON.stringify([place, ...rest].slice(0, 12)));
}

const ROOT_ICON: Record<ex.Root['kind'], IconName> = {
  drive: 'device',
  photos: 'photo',
  camera: 'photo',
  documents: 'files',
  downloads: 'download',
  desktop: 'home',
  home: 'home',
  folder: 'folder',
  share: 'share',
};

const PanelView: React.FC<{
  ru: boolean;
  panel: Panel;
  visible: boolean;
  direction: 'from' | 'to' | null;
  onActivate: () => void;
  me: ex.ExplorerDevice;
  others: ex.ExplorerDevice[];
  onDrag: (name: string | null) => void;
  /** Сколько перетаскивают сюда из другой панели; 0 — бросать нечего. */
  incoming: () => number;
  onDrop: () => void;
  onMkdir: () => void;
}> = ({ ru, panel, visible, direction, onActivate, me, others, onDrag, incoming, onDrop, onMkdir }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const { place, roots, root, listing, selected, side } = panel;
  const local = place.device === 'local';
  const needsPhoneAccess = local && isPhone() && accessState()?.files === false;
  const [sort, setSort] = useState<Sort>({ key: 'name', dir: 1 });
  const [over, setOver] = useState(0);
  const entries = useMemo(() => sortEntries(listing?.entries ?? [], sort), [listing, sort]);
  const chosen = entries.filter((e) => selected.includes(e.name));
  const size = chosen.reduce((sum, e) => sum + e.size, 0);
  const toggle = (name: string) => panel.setSelected(selected.includes(name) ? selected.filter((n) => n !== name) : [...selected, name]);
  // Мышью — как в проводнике Windows: щелчок отмечает, двойной открывает. На сенсорном экране по умолчанию
  // открывает одно нажатие; это меняется галочкой и запоминается на устройстве.
  const [oneTap, setOneTap] = useState(() => {
    const saved = localStorage.getItem(ONE_TAP_KEY);
    return saved ? saved === '1' : window.matchMedia('(pointer: coarse)').matches;
  });
  const anchor = useRef('');
  const [view, setView] = useExplorerView(side);
  const enter = (name: string) => {
    const parts = [...place.parts, name];
    remember({ device: place.device, root: place.root, parts });
    panel.go({ parts });
  };
  const pick = (name: string, dir: boolean, event: React.MouseEvent) => {
    // detail 0 — это Enter с клавиатуры: он открывает, как и в проводнике.
    if (dir && (oneTap || event.detail === 0)) return enter(name);
    if (event.shiftKey && anchor.current) {
      const names = entries.map((e) => e.name);
      const [a, b] = [names.indexOf(anchor.current), names.indexOf(name)].sort((x, y) => x - y);
      if (a >= 0) return panel.setSelected(names.slice(a, b + 1));
    }
    anchor.current = name;
    if (event.ctrlKey || event.metaKey || oneTap) return toggle(name);
    panel.setSelected([name]);
  };
  // «Выбрать всё» отмечает только то, что показано: дальше первой порции файлов не видно, и молча брать их с собой
  // нельзя. Все — отдельной кнопкой, с числом.
  const shown = entries.slice(0, panel.limit);
  const all = shown.length > 0 && shown.every((e) => selected.includes(e.name));
  const unseen = entries.length - shown.length;
  const recents = recentPlaces()
    .filter((p) => p.device === place.device && roots?.some((r) => r.id === p.root))
    .slice(0, 3);
  const here = place.parts.join('/');
  const chip = (active: boolean) =>
    `shrink-0 whitespace-nowrap h-8 md:h-7 px-2 rounded-lg text-xs inline-flex items-center gap-1 cursor-pointer border ${
      active ? 'border-[var(--accent)]/60 bg-[var(--accent-soft)] text-[var(--accent)]' : 'border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]'
    }`;
  const tool = 'w-8 h-8 md:w-7 md:h-7 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex items-center justify-center cursor-pointer shrink-0 disabled:opacity-35 disabled:cursor-not-allowed';

  return (
    <section
      data-testid={`explorer-panel-${side}`}
      aria-label={t(side === 'left' ? 'Панель 1' : 'Панель 2', side === 'left' ? 'Panel 1' : 'Panel 2')}
      onPointerDownCapture={onActivate}
      onFocusCapture={onActivate}
      onDragOver={(e) => {
        if (!root?.write || !incoming()) return;
        e.preventDefault();
        setOver(incoming());
      }}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOver(0)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(0);
        onDrop();
      }}
      className={`relative ms-card !p-0 min-w-0 min-h-0 flex-col overflow-hidden ${visible ? 'flex' : 'hidden'} ${direction === 'from' ? '!border-[var(--accent)]/70' : ''} ${over ? 'ring-2 ring-[var(--accent)]' : ''}`}
    >
      {over > 0 && (
        <div className="pointer-events-none absolute inset-0 z-20 flex items-center justify-center bg-[var(--accent-soft)] border-2 border-dashed border-[var(--accent)] rounded-[inherit]">
          <span className="px-3.5 py-2 rounded-xl bg-[var(--bg-elevated)] border border-[var(--accent)] text-sm font-semibold text-[var(--accent)] flex items-center gap-2">
            <Icon name="upload" size={16} />
            {t(`Скопировать сюда (${over})`, `Copy here (${over})`)}
          </span>
        </div>
      )}
      <header className="px-2.5 py-2 space-y-1.5 border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)]/35">
        <div className="flex items-center gap-1.5 min-w-0">
          {direction && (
            <span className={`px-1.5 py-0.5 rounded-md text-[10px] font-bold uppercase tracking-wider shrink-0 ${direction === 'from' ? 'bg-[var(--accent-soft)] text-[var(--accent)]' : 'bg-[var(--bg-elevated)] text-[var(--text-muted)]'}`}>
              {direction === 'from' ? t('Откуда', 'From') : t('Куда', 'To')}
            </span>
          )}
          <Icon name="device" size={14} className="text-[var(--accent)] shrink-0" />
          <select
            data-testid={`explorer-device-${side}`}
            aria-label={t('Устройство', 'Device')}
            value={place.device}
            onChange={(e) => panel.open(e.target.value)}
            className="ms-select !w-auto min-w-0 max-w-[11rem] h-9 md:h-7 !py-0 text-[13px] md:text-xs font-semibold truncate"
          >
            <option value="local">
              {me.name || t('Это устройство', 'This device')} {t('(это устройство)', '(this device)')}
            </option>
            {others.map((d) => (
              <option key={d.device_id} value={d.device_id}>
                {d.name}
              </option>
            ))}
          </select>
          <div className="flex flex-nowrap items-center gap-1 overflow-x-auto no-scrollbar flex-1 min-w-0" onWheel={(e) => (e.currentTarget.scrollLeft += e.deltaY)}>
            {roots?.map((r) => (
              <button key={r.id} type="button" data-testid="explorer-root" aria-pressed={r.id === place.root} onClick={() => panel.go({ root: r.id, parts: [] })} className={chip(r.id === place.root && !here)}>
                <Icon name={ROOT_ICON[r.kind]} size={12} className="shrink-0 opacity-85" />
                <span>{ex.rootName(r, ru)}</span>
              </button>
            ))}
            {recents.map((p) => (
              <button key={`${p.root}/${p.parts.join('/')}`} type="button" onClick={() => panel.go({ root: p.root, parts: p.parts })} className={chip(p.root === place.root && p.parts.join('/') === here)}>
                <Icon name="clock" size={11} className="shrink-0" />
                <span>{p.parts[p.parts.length - 1]}</span>
              </button>
            ))}
          </div>
          <button type="button" className={`${tool} ml-auto`} aria-label={t('Обновить', 'Refresh')} title={t('Обновить', 'Refresh')} onClick={panel.reload}>
            <Icon name="sync" size={14} />
          </button>
        </div>
        {root && (
          <div className="flex flex-wrap items-center gap-1.5 min-w-0">
            <button type="button" className={tool} disabled={place.parts.length === 0} aria-label={t('Наверх', 'Up')} title={t('Наверх (Backspace)', 'Up (Backspace)')} data-testid="explorer-up" onClick={() => panel.go({ parts: place.parts.slice(0, -1) })}>
              <Icon name="arrow-up" size={14} />
            </button>
            <nav aria-label={t('Путь', 'Path')} className="flex flex-nowrap items-center gap-0.5 overflow-x-auto no-scrollbar min-w-[5rem] flex-1 text-xs">
              <button type="button" className="shrink-0 whitespace-nowrap px-1.5 py-1 rounded-md font-semibold hover:bg-[var(--bg-hover)] cursor-pointer" onClick={() => panel.go({ parts: [] })}>
                {ex.rootName(root, ru)}
              </button>
              {place.parts.map((part, i) => (
                <React.Fragment key={`${i}-${part}`}>
                  <span aria-hidden="true" className="text-[var(--text-muted)] shrink-0">/</span>
                  <button type="button" className={`shrink-0 whitespace-nowrap px-1.5 py-1 rounded-md hover:bg-[var(--bg-hover)] cursor-pointer ${i === place.parts.length - 1 ? 'font-semibold text-[var(--accent)]' : 'text-[var(--text-secondary)]'}`} onClick={() => panel.go({ parts: place.parts.slice(0, i + 1) })}>
                    {part}
                  </button>
                </React.Fragment>
              ))}
              {!root.write && <span className="ml-1 shrink-0 text-[var(--text-muted)]">{t('· только чтение', '· read only')}</span>}
            </nav>
            {root.write && (
              <button type="button" data-testid={`explorer-mkdir-${side}`} className={tool} disabled={!listing} aria-label={t('Новая папка', 'New folder')} title={t('Новая папка (F7)', 'New folder (F7)')} onClick={onMkdir}>
                <Icon name="plus" size={14} />
              </button>
            )}
            <ViewSwitch ru={ru} side={side} view={view} onChange={setView} />
          </div>
        )}
      </header>

      {needsPhoneAccess && (
        <div className="p-2.5 space-y-2 text-xs border-b border-[var(--border-hairline)]">
          <p>{t('Чтобы видеть и копировать файлы телефона, разрешите доступ ко всем файлам.', 'Allow access to all files to see and copy phone files.')}</p>
          <button type="button" className="ms-btn-primary text-xs" onClick={() => void prepareScan('files').then(panel.reload)}>
            {t('Разрешить', 'Allow')}
          </button>
        </div>
      )}

      <div className="flex-1 min-h-[18rem] lg:min-h-0 max-h-[60dvh] lg:max-h-none overflow-auto">
        {ex.errorCode(panel.error) === 'explorer_password' ? (
          <ExplorerPassword key={place.device} ru={ru} device={place.device} onOpened={panel.reload} />
        ) : panel.error ? (
          <div className="p-4 space-y-2 text-xs" role="alert" data-testid="explorer-error">
            <p>{ex.errorText(panel.error, ru)}</p>
            <button type="button" className="ms-btn-secondary text-xs" onClick={panel.reload}>
              {t('Повторить', 'Try again')}
            </button>
          </div>
        ) : !roots ? (
          <p className="p-4 text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>
        ) : roots.length === 0 ? (
          <EmptyState icon="lock" testId="explorer-nothing" title={local ? t('Здесь нет доступных папок.', 'No folders are available here.') : t('Нет доступа', 'No access')}>
            {local
              ? ''
              : t(
                  'Это устройство ничего вам не открыло. Откройте проводник на нём, нажмите «Доступ» и отметьте ваше устройство или откройте папку.',
                  'This device has not opened anything to you. Open the explorer there, press “Access” and check your device or open a folder.',
                )}
          </EmptyState>
        ) : !listing ? (
          <p className="p-4 text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>
        ) : (
          <div className="p-1">
            {unseen > 0 && all && chosen.length < entries.length && (
              <div className="flex flex-wrap items-center gap-2 px-2 py-1 text-[11px] text-[var(--status-warn)]" data-testid={`explorer-only-shown-${side}`}>
                <span>{t(`Отмечены только показанные: ${chosen.length} из ${entries.length}.`, `Only the shown ones are selected: ${chosen.length} of ${entries.length}.`)}</span>
                <button type="button" className="ms-btn-secondary text-[11px] py-0.5 px-2" onClick={() => panel.setSelected(entries.map((e) => e.name))}>
                  {t(`Отметить все ${entries.length}`, `Select all ${entries.length}`)}
                </button>
              </div>
            )}
            {entries.length === 0 ? (
              <EmptyState icon="folder" title={t('Папка пуста.', 'The folder is empty.')} />
            ) : (
              <EntriesView
                ru={ru}
                view={view}
                place={place}
                entries={shown}
                selected={selected}
                all={all}
                onAll={() => panel.setSelected(all ? [] : shown.map((e) => e.name))}
                onToggle={toggle}
                onPick={pick}
                onDoubleClick={(e) => e.dir && !oneTap && enter(e.name)}
                sort={sort}
                onSort={(key: SortKey) => setSort((s) => ({ key, dir: s.key === key && s.dir === 1 ? -1 : 1 }))}
                onDrag={onDrag}
              />
            )}
            {entries.length > panel.limit && (
              <button type="button" className="ms-btn-secondary text-xs m-2" onClick={panel.more}>
                {t(`Показать ещё (${entries.length - panel.limit})`, `Show more (${entries.length - panel.limit})`)}
              </button>
            )}
            {listing.truncated && <p className="p-2 text-[11px] text-[var(--status-warn)]">{t('Показаны не все файлы: их слишком много.', 'Not all files are shown: there are too many.')}</p>}
          </div>
        )}
      </div>

      <footer className="shrink-0 flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-1 border-t border-[var(--border-hairline)] bg-[var(--bg-subtle)]/25 text-[11px] text-[var(--text-muted)] tabular-nums">
        <span>
          {chosen.length
            ? t(
                `Выбрано: ${chosen.length}${unseen > 0 ? ` из ${entries.length}` : ''}${size ? `, ${ex.sizeText(size, ru)}` : ''}`,
                `Selected: ${chosen.length}${unseen > 0 ? ` of ${entries.length}` : ''}${size ? `, ${ex.sizeText(size, ru)}` : ''}`,
              )
            : listing
              ? t(`Всего: ${entries.length}`, `Items: ${entries.length}`)
              : ''}
          {listing?.free != null && ` · ${t(`Свободно ${ex.sizeText(listing.free, ru)}`, `${ex.sizeText(listing.free, ru)} free`)}`}
        </span>
        {ex.linkText(panel.link, ru) && (
          <span data-testid="explorer-link">
            {t('Связь: ', 'Connection: ')}
            {ex.linkText(panel.link, ru)}
          </span>
        )}
        <label className="flex items-center gap-1.5 cursor-pointer">
          <input
            type="checkbox"
            data-testid={`explorer-one-tap-${side}`}
            checked={oneTap}
            onChange={(event) => {
              localStorage.setItem(ONE_TAP_KEY, event.target.checked ? '1' : '0');
              setOneTap(event.target.checked);
            }}
          />
          {t('Открывать папку одним нажатием', 'Open a folder with one tap')}
        </label>
      </footer>
    </section>
  );
};

const EmptyState: React.FC<{ icon: IconName; title: string; testId?: string; children?: React.ReactNode }> = ({ icon, title, testId, children }) => (
  <div data-testid={testId} className="h-full min-h-[16rem] flex flex-col items-center justify-center text-center px-5 py-8 gap-3">
    <div className="w-12 h-12 rounded-2xl border border-[var(--border-hairline)] bg-[var(--bg-subtle)] flex items-center justify-center text-[var(--text-secondary)]">
      <Icon name={icon} size={22} />
    </div>
    <h3 className="text-sm font-semibold text-[var(--text-primary)]">{title}</h3>
    {children && <p className="max-w-xs text-xs leading-relaxed text-[var(--text-secondary)]">{children}</p>}
  </div>
);

/** Узкий экран (или одна панель): куда копировать — отдельным окном снизу. */
const TargetSheet: React.FC<{
  ru: boolean;
  move: boolean;
  count: number;
  me: ex.ExplorerDevice;
  others: ex.ExplorerDevice[];
  start: ex.Place;
  onClose: () => void;
  onConfirm: (panel: Panel) => void;
}> = ({ ru, move, count, me, others, start, onClose, onConfirm }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const title = move ? t('Куда перенести?', 'Move where?') : t('Куда скопировать?', 'Copy where?');
  const modal = useModal(onClose, title);
  const panel = usePanel('sheet');
  const { place, roots, root, listing } = panel;
  // Начинаем с того, что стоит во второй панели, а без семьи — с этого устройства.
  const go = panel.go;
  useEffect(() => {
    go(start);
    // только при открытии
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const devices = [{ device_id: 'local', name: `${me.name || t('Это устройство', 'This device')} ${t('(это устройство)', '(this device)')}` }, ...others];
  const big = (active: boolean) =>
    `min-h-[42px] px-3 rounded-xl border text-sm flex items-center gap-2 cursor-pointer text-left ${active ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)]'}`;

  return createPortal(
    <div {...modal} data-testid="explorer-target-sheet" className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-end sm:items-center justify-center p-2.5 sm:p-4 outline-none">
      <div className="ms-card ms-card-rise !p-0 w-full max-w-md max-h-[84dvh] flex flex-col overflow-hidden shadow-2xl">
        <div className="flex items-center justify-between gap-2 px-4 pt-3.5 pb-2 shrink-0">
          <h3 className="text-base font-semibold text-[var(--text-primary)]">{title}</h3>
          <button type="button" aria-label={t('Закрыть', 'Close')} onClick={onClose} className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-[var(--bg-hover)] cursor-pointer">
            <Icon name="x" size={18} />
          </button>
        </div>
        <div className="overflow-y-auto px-4 pb-3 space-y-3 flex-1">
          <div className="grid gap-1.5">
            <div className="text-xs font-semibold text-[var(--text-secondary)]">{t('1. Устройство', '1. Device')}</div>
            {devices.map((d) => (
              <button key={d.device_id} type="button" data-testid="explorer-target-device" aria-pressed={place.device === d.device_id} onClick={() => panel.open(d.device_id)} className={big(place.device === d.device_id)}>
                <Icon name="device" size={16} className="text-[var(--accent)]" />
                <span className="min-w-0 break-words">{d.name}</span>
              </button>
            ))}
          </div>
          <div className="space-y-1.5">
            <div className="text-xs font-semibold text-[var(--text-secondary)]">{t('2. Папка', '2. Folder')}</div>
            {ex.errorCode(panel.error) === 'explorer_password' ? (
              <ExplorerPassword key={place.device} ru={ru} device={place.device} onOpened={panel.reload} />
            ) : panel.error ? (
              <p className="text-xs text-[var(--status-danger)]">{ex.errorText(panel.error, ru)}</p>
            ) : roots && roots.length === 0 ? (
              <p className="text-xs text-[var(--text-secondary)]">{t('На этом устройстве вам ничего не открыто.', 'Nothing is opened to you on this device.')}</p>
            ) : (
              <>
                <div className="flex gap-1.5 overflow-x-auto no-scrollbar">
                  {roots?.map((r) => (
                    <button key={r.id} type="button" onClick={() => panel.go({ root: r.id, parts: [] })} className={`${big(place.root === r.id)} shrink-0 !text-xs`}>
                      {ex.rootName(r, ru)}
                    </button>
                  ))}
                </div>
                {place.parts.length > 0 && (
                  <button type="button" onClick={() => panel.go({ parts: place.parts.slice(0, -1) })} className={`${big(false)} w-full !text-xs`}>
                    <Icon name="arrow-up" size={14} />
                    <span className="min-w-0 break-all">{place.parts.join(' / ')}</span>
                  </button>
                )}
                {listing?.entries
                  .filter((e) => e.dir)
                  .slice(0, PAGE)
                  .map((e) => (
                    <button key={e.name} type="button" data-testid="explorer-target-folder" onClick={() => panel.go({ parts: [...place.parts, e.name] })} className={`${big(false)} w-full !text-xs`}>
                      <Icon name="folder" size={15} className="text-[var(--status-warn)]" />
                      <span className="min-w-0 break-all flex-1">{e.name}</span>
                      <Icon name="chevron-right" size={14} className="text-[var(--text-secondary)]" />
                    </button>
                  ))}
                {root && !root.write && <p className="text-xs text-[var(--status-warn)]">{t('Сюда можно только смотреть.', 'This folder is read only.')}</p>}
              </>
            )}
          </div>
        </div>
        <div className="p-3.5 border-t border-[var(--border-hairline)] shrink-0">
          <button type="button" data-testid="explorer-target-confirm" disabled={!root?.write || !listing} onClick={() => onConfirm(panel)} className="ms-btn-primary w-full min-h-[46px] !rounded-xl text-sm font-semibold disabled:opacity-45">
            {move ? t(`Перенести сюда (${count})`, `Move here (${count})`) : t(`Копировать сюда (${count})`, `Copy here (${count})`)}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
};

const JobView: React.FC<{ job: ex.Job; ru: boolean; deviceName: (id: string) => string; onCancel: () => void; onClose: () => void }> = ({ job, ru, deviceName, onCancel, onClose }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const [details, setDetails] = useState(false);
  const percent = job.bytes_total ? Math.min(100, Math.round((job.bytes_done / job.bytes_total) * 100)) : job.state === 'done' ? 100 : 0;
  const left = job.state === 'running' && !job.waiting && job.speed > 0 ? Math.max(1, Math.round((job.bytes_total - job.bytes_done) / job.speed)) : 0;
  const verb = job.move ? t('Перенос', 'Move') : t('Копирование', 'Copy');
  const state = {
    running: `${percent}%`,
    done: job.problems_total ? t('закончено с ошибками', 'finished with errors') : t('готово', 'done'),
    failed: t('остановлено', 'stopped'),
    cancelled: t('отменено', 'cancelled'),
  }[job.state];
  return (
    <div className="ms-card !px-3 !py-1.5 space-y-1 text-xs" data-testid="explorer-job" data-state={job.state}>
      <div className="flex items-center gap-2.5">
        <div className="flex-1 min-w-0 space-y-1">
          <div className="flex items-center justify-between gap-2">
            <span className="font-semibold truncate">
              {verb} · {state}: {deviceName(job.from)} → {deviceName(job.to)}
            </span>
            <span className="text-[var(--text-secondary)] whitespace-nowrap tabular-nums">
              {left > 0 ? `${ex.sizeText(job.speed, ru)}${t('/с', '/s')} · ~${left} ${t('с', 's')}` : `${job.files_done}/${job.files_total}`}
            </span>
          </div>
          <div className="h-1.5 rounded-full bg-[var(--bg-subtle)] overflow-hidden" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
            <div className="h-full bg-[var(--accent)]" style={{ width: `${percent}%` }} />
          </div>
        </div>
        <button type="button" aria-expanded={details} aria-label={t('Подробности передачи', 'Transfer details')} onClick={() => setDetails(!details)} className="w-8 h-8 md:w-6 md:h-6 rounded-md flex items-center justify-center cursor-pointer hover:bg-[var(--bg-hover)]">
          <Icon name={details ? 'arrow-up' : 'arrow-down'} size={13} />
        </button>
        {job.state === 'running' ? (
          <button type="button" className="ms-btn-secondary text-[11px] shrink-0" data-testid="explorer-cancel" onClick={onCancel}>
            {t('Отменить', 'Cancel')}
          </button>
        ) : (
          <button type="button" aria-label={t('Закрыть', 'Close')} onClick={onClose} className="w-8 h-8 md:w-6 md:h-6 rounded-md flex items-center justify-center cursor-pointer hover:bg-[var(--bg-hover)]">
            <Icon name="x" size={14} />
          </button>
        )}
      </div>
      {details && (
        <div className="text-[var(--text-muted)] break-all">
          {t(`Файлов: ${job.files_done} из ${job.files_total}`, `Files: ${job.files_done} of ${job.files_total}`)} · {ex.sizeText(job.bytes_done, ru)} / {ex.sizeText(job.bytes_total, ru)}
          {job.skipped > 0 && t(` · пропущено: ${job.skipped}`, ` · skipped: ${job.skipped}`)}
          {job.state === 'running' && job.current && ` · ${job.current}`}
        </div>
      )}
      {job.state === 'running' && ex.linkText(job.link, ru) && (
        <div className="text-[var(--text-muted)]" data-testid="explorer-job-link">
          {t('Связь: ', 'Connection: ')}
          {ex.linkText(job.link, ru)}
        </div>
      )}
      {job.state === 'running' && job.waiting && (
        <div className="text-[var(--status-warn)]" data-testid="explorer-job-waiting">
          {t('Связь пропала. Как только вернётся, копирование продолжится с того же места.', 'The connection is lost. Copying will continue from the same place when it returns.')}
        </div>
      )}
      {job.error && <div className="text-[var(--status-danger)]">{ex.reasonText(job.error, ru)}</div>}
      {job.problems.slice(0, 5).map((p) => (
        <div key={p.path} className="text-[var(--status-warn)] break-all">
          {p.path}: {ex.reasonText(p.code, ru)}
        </div>
      ))}
      {job.problems_total > 5 && <div className="text-[var(--text-muted)]">{t(`Ещё ошибок: ${job.problems_total - 5}`, `More errors: ${job.problems_total - 5}`)}</div>}
    </div>
  );
};

const NameDialog: React.FC<{ ru: boolean; value: string; onChange: (v: string) => void; onCancel: () => void; onDone: (name: string) => void }> = ({
  ru,
  value,
  onChange,
  onCancel,
  onDone,
}) => {
  const title = ru ? 'Новая папка' : 'New folder';
  const modal = useModal(onCancel, title);
  return (
    <div {...modal} className="fixed inset-0 z-50 bg-black/65 flex items-center justify-center p-4 outline-none">
      <form
        className="ms-card p-4 space-y-3 w-full max-w-sm"
        onSubmit={(e) => {
          e.preventDefault();
          if (value.trim()) onDone(value);
        }}
      >
        <h3 className="text-sm font-semibold">{title}</h3>
        <input data-autofocus data-testid="explorer-folder-name" className="ms-input text-sm w-full" value={value} onChange={(e) => onChange(e.target.value)} placeholder={ru ? 'Название' : 'Name'} />
        <div className="flex gap-2 justify-end">
          <button type="button" className="ms-btn-secondary text-xs" onClick={onCancel}>
            {ru ? 'Отмена' : 'Cancel'}
          </button>
          <button type="submit" className="ms-btn-primary text-xs" data-testid="explorer-folder-ok" disabled={!value.trim()}>
            {ru ? 'Создать' : 'Create'}
          </button>
        </div>
      </form>
    </div>
  );
};
