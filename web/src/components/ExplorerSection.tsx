// «Проводник»: две панели (на узком экране — одна с переключателем), в каждой крупно видно устройство.
// Копирование и перенос идут из выбранной панели в другую; всё проверяет узел (src/explorer/).
import React, { useCallback, useEffect, useRef, useState } from 'react';
import type { Lang } from '../types';
import * as ex from '../lib/explorer';
import { useDeviceRole } from '../lib/deviceRole';
import { accessState, isPhone, prepareScan } from '../lib/nativeAccess';
import { useModal } from '../lib/useModal';
import { ChatConfirmDialog, ChatDialogChoice } from './ChatConfirmDialog';
import { ChildModeNotice } from './ChildModeNotice';
import { ExplorerAccessDialog } from './ExplorerAccessDialog';
import { ExplorerPassword } from './ExplorerPassword';
import { EntriesView, useExplorerView, ViewSwitch } from './ExplorerViews';
import { Icon } from './Icons';

type Side = 'left' | 'right';

interface Props {
  lang: Lang;
  onNotify: (message: string) => void;
}

/** Где стояли панели: раздел переключают, а место не теряется. */
const memory: Partial<Record<Side, ex.Place>> = {};
/** Больше строк за раз не рисуется: в папке могут быть тысячи файлов. */
const PAGE = 500;

function usePanel(side: Side) {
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

  const transfer = async (move: boolean) => {
    if (move ? !canMove : !canCopy) return;
    const request: ex.Transfer = { from: source.place, to: target.place, names: source.selected, move };
    const from = whereText(source);
    const to = whereText(target);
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
  const arrow = (label: string) => (active === 'left' ? `${label} →` : `← ${label}`);

  return (
    <div className="@container space-y-3" data-testid="explorer">
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" data-testid="explorer-copy" className="ms-btn-primary text-xs" disabled={!canCopy || busy} onClick={() => void transfer(false)} title="F5">
          {arrow(t('Копировать', 'Copy'))}
        </button>
        <button type="button" data-testid="explorer-move" className="ms-btn-secondary text-xs" disabled={!canMove || busy} onClick={() => void transfer(true)} title="F6">
          {arrow(t('Перенести', 'Move'))}
        </button>
        <button type="button" data-testid="explorer-mkdir" className="ms-btn-secondary text-xs" disabled={!canMkdir} onClick={() => setFolderName('')} title="F7">
          {t('Новая папка', 'New folder')}
        </button>
        <button type="button" data-testid="explorer-delete" className="ms-btn-secondary text-xs" disabled={!canDelete} onClick={remove} title="F8">
          {t('В корзину', 'To recycle bin')}
        </button>
        <button type="button" data-testid="explorer-open-access" className="ms-btn-secondary text-xs @3xl:ml-auto" onClick={() => setShowAccess(true)}>
          <Icon name="shield" size={14} /> {t('Доступ к этому устройству', 'Access to this device')}
        </button>
      </div>

      {/* Место под строку занято всегда: иначе щелчок по файлу сдвигал бы список, и второй щелчок двойного
          открывал бы соседнюю папку. */}
      <p data-testid="explorer-why" role="status" className="min-h-8 text-xs text-[var(--text-secondary)]">
        {whyNoCopy}
      </p>

      <div className="grid grid-cols-2 gap-2 @3xl:hidden" role="tablist" aria-label={t('Панели', 'Panels')}>
        {(['left', 'right'] as Side[]).map((side, i) => (
          <button
            key={side}
            type="button"
            role="tab"
            aria-selected={active === side}
            data-testid={`explorer-tab-${side}`}
            onClick={() => setActive(side)}
            className={`min-w-0 rounded-[var(--radius-sm)] border px-2 py-1.5 text-left ${active === side ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border-hairline)]'}`}
          >
            <div className="text-[10px] text-[var(--text-muted)]">{t(`Панель ${i + 1}`, `Panel ${i + 1}`)}</div>
            <div className="text-xs font-semibold truncate">{deviceName(panels[side].place.device)}</div>
          </button>
        ))}
      </div>

      <div className="grid grid-cols-1 @3xl:grid-cols-2 gap-3" onKeyDown={onKey}>
        {(['left', 'right'] as Side[]).map((side) => (
          <PanelView
            key={side}
            ru={ru}
            panel={panels[side]}
            active={active === side}
            onActivate={() => setActive(side)}
            me={me}
            others={others ?? []}
          />
        ))}
      </div>

      {jobs.length > 0 && (
        <div className="space-y-2" aria-live="polite">
          {[...jobs].reverse().slice(0, 4).map((job) => (
            <JobView key={job.id} job={job} ru={ru} deviceName={deviceName} onCancel={() => void ex.cancelJob(job.id).then(() => setJobsTick((n) => n + 1)).catch(fail)} />
          ))}
        </div>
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

const PanelView: React.FC<{
  ru: boolean;
  panel: Panel;
  active: boolean;
  onActivate: () => void;
  me: ex.ExplorerDevice;
  others: ex.ExplorerDevice[];
}> = ({ ru, panel, active, onActivate, me, others }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const { place, roots, root, listing, selected, side } = panel;
  const local = place.device === 'local';
  const needsPhoneAccess = local && isPhone() && accessState()?.files === false;
  const entries = listing?.entries ?? [];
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
  const enter = (name: string) => panel.go({ parts: [...place.parts, name] });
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

  return (
    <section
      data-testid={`explorer-panel-${side}`}
      aria-label={t(side === 'left' ? 'Панель 1' : 'Панель 2', side === 'left' ? 'Panel 1' : 'Panel 2')}
      onPointerDownCapture={onActivate}
      onFocusCapture={onActivate}
      className={`ms-card min-w-0 flex-col overflow-hidden ${active ? 'flex !border-[var(--accent)]' : 'hidden @3xl:flex'}`}
    >
      <header className={`p-2.5 space-y-2 border-b border-[var(--border-hairline)] ${active ? 'bg-[var(--accent-soft)]' : ''}`}>
        <div className="flex items-center gap-2 min-w-0">
          <Icon name="device" size={20} className="shrink-0 text-[var(--accent)]" />
          <select
            data-testid={`explorer-device-${side}`}
            aria-label={t('Устройство', 'Device')}
            value={place.device}
            onChange={(e) => panel.open(e.target.value)}
            className="ms-select text-sm font-bold min-w-0 flex-1 py-1.5"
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
          <button type="button" className="ms-btn-secondary !px-2 !py-1.5 shrink-0" aria-label={t('Обновить', 'Refresh')} title={t('Обновить', 'Refresh')} onClick={panel.reload}>
            <Icon name="sync" size={14} />
          </button>
        </div>
        {ex.linkText(panel.link, ru) && (
          <div className="text-[11px] text-[var(--text-secondary)]" data-testid="explorer-link">
            {t('Связь: ', 'Connection: ')}
            {ex.linkText(panel.link, ru)}
          </div>
        )}
        {roots && roots.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {roots.map((r) => (
              <button
                key={r.id}
                type="button"
                data-testid="explorer-root"
                aria-pressed={r.id === place.root}
                onClick={() => panel.go({ root: r.id, parts: [] })}
                className={`rounded-[var(--radius-sm)] border px-2 py-1 text-[11px] max-w-full truncate ${
                  r.id === place.root ? 'border-[var(--accent)] text-[var(--accent)] font-semibold' : 'border-[var(--border-hairline)] text-[var(--text-secondary)]'
                }`}
              >
                {ex.rootName(r, ru)}
              </button>
            ))}
          </div>
        )}
        {root && (
          <nav aria-label={t('Путь', 'Path')} className="flex flex-wrap items-center gap-x-1 text-[11px] text-[var(--text-secondary)] min-w-0">
            <button type="button" className="hover:underline font-semibold" onClick={() => panel.go({ parts: [] })}>
              {ex.rootName(root, ru)}
            </button>
            {place.parts.map((part, i) => (
              <React.Fragment key={`${i}-${part}`}>
                <span aria-hidden="true">›</span>
                <button type="button" className="hover:underline break-all text-left" onClick={() => panel.go({ parts: place.parts.slice(0, i + 1) })}>
                  {part}
                </button>
              </React.Fragment>
            ))}
            {!root.write && <span className="ml-1 text-[var(--text-muted)]">{t('· только чтение', '· read only')}</span>}
          </nav>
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
        <p className="p-4 text-xs text-[var(--text-secondary)]" data-testid="explorer-nothing">
          {local
            ? t('Здесь нет доступных папок.', 'No folders are available here.')
            : t(
                'Это устройство ничего вам не открыло. Откройте проводник на нём, нажмите «Доступ к этому устройству» и отметьте ваше устройство или откройте папку.',
                'This device has not opened anything to you. Open the explorer there, press “Access to this device” and check your device or open a folder.',
              )}
        </p>
      ) : !listing ? (
        <p className="p-4 text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>
      ) : (
        <div className="overflow-auto h-[26rem] max-h-[55dvh] min-h-[14rem]">
          <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-2 py-1 text-[11px] text-[var(--text-muted)]">
            <label className="flex items-center gap-1.5">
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
            <ViewSwitch ru={ru} side={side} view={view} onChange={setView} />
          </div>
          {unseen > 0 && all && chosen.length < entries.length && (
            <div className="flex flex-wrap items-center gap-2 px-2 py-1 text-[11px] text-[var(--status-warn)]" data-testid={`explorer-only-shown-${side}`}>
              <span>
                {t(`Отмечены только показанные: ${chosen.length} из ${entries.length}.`, `Only the shown ones are selected: ${chosen.length} of ${entries.length}.`)}
              </span>
              <button type="button" className="ms-btn-secondary text-[11px] py-0.5 px-2" onClick={() => panel.setSelected(entries.map((e) => e.name))}>
                {t(`Отметить все ${entries.length}`, `Select all ${entries.length}`)}
              </button>
            </div>
          )}
          <EntriesView
            ru={ru}
            view={view}
            place={place}
            entries={shown}
            selected={selected}
            all={all}
            onAll={() => panel.setSelected(all ? [] : shown.map((e) => e.name))}
            onUp={place.parts.length > 0 ? () => panel.go({ parts: place.parts.slice(0, -1) }) : undefined}
            onToggle={toggle}
            onPick={pick}
            onDoubleClick={(e) => e.dir && !oneTap && enter(e.name)}
          />
          {entries.length === 0 && <p className="p-4 text-xs text-[var(--text-muted)]">{t('Папка пуста.', 'The folder is empty.')}</p>}
          {entries.length > panel.limit && (
            <button type="button" className="ms-btn-secondary text-xs m-2" onClick={panel.more}>
              {t(`Показать ещё (${entries.length - panel.limit})`, `Show more (${entries.length - panel.limit})`)}
            </button>
          )}
          {listing.truncated && <p className="p-2 text-[11px] text-[var(--status-warn)]">{t('Показаны не все файлы: их слишком много.', 'Not all files are shown: there are too many.')}</p>}
        </div>
      )}

      <footer className="flex flex-wrap justify-between gap-x-3 px-2.5 py-1.5 border-t border-[var(--border-hairline)] text-[11px] text-[var(--text-muted)]">
        <span>
          {chosen.length
            ? t(
                `Выбрано: ${chosen.length}${unseen > 0 ? ` из ${entries.length}` : ''}${size ? `, ${ex.sizeText(size, ru)}` : ''}`,
                `Selected: ${chosen.length}${unseen > 0 ? ` of ${entries.length}` : ''}${size ? `, ${ex.sizeText(size, ru)}` : ''}`,
              )
            : listing
              ? t(`Всего: ${entries.length}`, `Items: ${entries.length}`)
              : ''}
        </span>
        {listing?.free != null && <span>{t(`Свободно ${ex.sizeText(listing.free, ru)}`, `${ex.sizeText(listing.free, ru)} free`)}</span>}
      </footer>
    </section>
  );
};

const JobView: React.FC<{ job: ex.Job; ru: boolean; deviceName: (id: string) => string; onCancel: () => void }> = ({ job, ru, deviceName, onCancel }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const percent = job.bytes_total ? Math.min(100, Math.round((job.bytes_done / job.bytes_total) * 100)) : job.state === 'done' ? 100 : 0;
  const verb = job.move ? t('Перенос', 'Move') : t('Копирование', 'Copy');
  const state = {
    running: t('идёт', 'in progress'),
    done: job.problems_total ? t('закончено с ошибками', 'finished with errors') : t('готово', 'done'),
    failed: t('остановлено', 'stopped'),
    cancelled: t('отменено', 'cancelled'),
  }[job.state];
  return (
    <div className="ms-card p-3 space-y-1.5 text-xs" data-testid="explorer-job" data-state={job.state}>
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <span className="font-semibold">
            {verb}: {deviceName(job.from)} → {deviceName(job.to)}
          </span>{' '}
          <span className="text-[var(--text-muted)]">— {state}</span>
        </div>
        {job.state === 'running' && (
          <button type="button" className="ms-btn-secondary text-[11px] shrink-0" data-testid="explorer-cancel" onClick={onCancel}>
            {t('Отменить', 'Cancel')}
          </button>
        )}
      </div>
      <div className="h-1.5 rounded-full bg-[var(--bg-subtle)] overflow-hidden" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
        <div className="h-full bg-[var(--accent)]" style={{ width: `${percent}%` }} />
      </div>
      <div className="text-[var(--text-muted)] break-all">
        {t(`Файлов: ${job.files_done} из ${job.files_total}`, `Files: ${job.files_done} of ${job.files_total}`)} · {ex.sizeText(job.bytes_done, ru)} / {ex.sizeText(job.bytes_total, ru)}
        {job.skipped > 0 && t(` · пропущено: ${job.skipped}`, ` · skipped: ${job.skipped}`)}
        {job.state === 'running' && !job.waiting && job.speed > 0 && ` · ${ex.sizeText(job.speed, ru)}${t('/с', '/s')}`}
        {job.state === 'running' && job.current && ` · ${job.current}`}
      </div>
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
