import React, { useEffect, useMemo, useState } from 'react';
import { AccessRequest, AppSettings, SharedFileItem } from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { DeviceDocsPanel } from './DeviceDocsPanel';
import { DesktopTidyPanel } from './DesktopTidyPanel';
import { useDeviceRole } from '../lib/deviceRole';
import { isPhone } from '../lib/nativeAccess';
import { ScrollTabs } from './ScrollTabs';
import { FilePreview, isImageName } from './FilePreview';
import { localDateTime } from '../lib/dates';
import { FolderTreePanel, buildFolderTreeKey, matchesFolderPrefix } from './FolderTreePanel';
import {
  SHOW_ACCESS_REQUESTS,
  SHOW_FAKE_ADD_FILE,
  SHOW_FILE_DELETE,
} from '../lib/hiddenFeatures';
import { ChatConfirmDialog } from './ChatConfirmDialog';

const FILES_PREFS_KEY = 'multistation_files_prefs_v1';

type FilesViewMode = 'list' | 'table';
type FilesGroupMode = 'flat' | 'folder' | 'tree';
type FilesSortBy = 'name' | 'folder' | 'size' | 'updated';

interface FilesPrefs {
  viewMode: FilesViewMode;
  groupMode: FilesGroupMode;
  sortBy: FilesSortBy;
  sortDir: 'asc' | 'desc';
}

const DEFAULT_FILES_PREFS: FilesPrefs = {
  viewMode: 'table',
  groupMode: 'flat',
  sortBy: 'name',
  sortDir: 'asc',
};

function loadFilesPrefs(): FilesPrefs {
  try {
    const raw = localStorage.getItem(FILES_PREFS_KEY);
    if (!raw) return DEFAULT_FILES_PREFS;
    const parsed = JSON.parse(raw) as Partial<FilesPrefs>;
    return {
      viewMode: parsed.viewMode === 'list' ? 'list' : 'table',
      groupMode:
        parsed.groupMode === 'folder' || parsed.groupMode === 'tree'
          ? parsed.groupMode
          : 'flat',
      sortBy:
        parsed.sortBy === 'folder' ||
        parsed.sortBy === 'size' ||
        parsed.sortBy === 'updated'
          ? parsed.sortBy
          : 'name',
      sortDir: parsed.sortDir === 'desc' ? 'desc' : 'asc',
    };
  } catch {
    return DEFAULT_FILES_PREFS;
  }
}


interface FilesSectionProps {
  settings: AppSettings;
  files: SharedFileItem[];
  accessRequests: AccessRequest[];
  onAddFile: (name: string, sizeLabel: string, folder: string, shared: boolean) => void;
  onUploadFile: (file: File, shared: boolean) => void;
  onDeleteFile: (id: string) => void;
  myDeviceId: string | null;
  onTogglePolicy: (id: string) => void;
  onCycleScope: (id: string) => void;
  onBoostSwarm: (id: string) => void;
  onResolveRequest: (id: string, decision: 'approved' | 'denied') => void;
  onOpenOrganizer: (domain: 'media' | 'documents') => void;
  onNotify: (msg: string) => void;
}

type FilesTab = 'all' | 'recent' | 'documents' | 'desktop' | 'projects' | 'swarm' | 'approvals';

export const FilesSection: React.FC<FilesSectionProps> = ({
  settings,
  files,
  accessRequests,
  onAddFile,
  onUploadFile,
  onDeleteFile,
  myDeviceId,
  onTogglePolicy,
  onCycleScope,
  onBoostSwarm,
  onResolveRequest,
  onOpenOrganizer,
  onNotify,
}) => {
  const { lang, showTechDetails } = settings;
  const child = useDeviceRole().child;
  const [tab, setTab] = useState<FilesTab>('all');
  const [query, setQuery] = useState('');
  const [confirmDelId, setConfirmDelId] = useState<string | null>(null);
  const [preview, setPreview] = useState<SharedFileItem | null>(null);
  const ru = lang === 'ru';
  const [savedPrefs, setPrefs] = useState<FilesPrefs>(() => loadFilesPrefs());
  // «Последние» — всегда новые сверху одним списком; сохранённые сортировка и группировка не меняются.
  const recent = tab === 'recent';
  const prefs: FilesPrefs = recent ? { ...savedPrefs, groupMode: 'flat', sortBy: 'updated', sortDir: 'desc' } : savedPrefs;
  const [selectedTreePath, setSelectedTreePath] = useState<string>('__all__');
  const [collapsedFolders, setCollapsedFolders] = useState<Record<string, boolean>>({});
  const [selectedFolder, setSelectedFolder] = useState<string>('all');
  const [newFileName, setNewFileName] = useState('');
  const [newFileFolder, setNewFileFolder] = useState('Общее');
  const [openToFamily, setOpenToFamily] = useState(true);
  const [isDragging, setIsDragging] = useState(false);
  const [pickedFile, setPickedFile] = useState<File | null>(null);

  const folders = Array.from(
    new Set(files.map((f) => f.projectFolder).filter(Boolean) as string[])
  );
  const pendingCount = accessRequests.filter((r) => r.status === 'pending').length;

  useEffect(() => {
    try {
      localStorage.setItem(FILES_PREFS_KEY, JSON.stringify(savedPrefs));
    } catch {
      // ignore storage errors
    }
  }, [savedPrefs]);

  const folderKey = (f: SharedFileItem) =>
    buildFolderTreeKey(f.projectFolder ?? '', undefined, false) || (ru ? 'Без папки' : 'Unfiled');

  const treePaths = useMemo(
    () => files.map((f) => folderKey(f)),
    [files, ru]
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = files.filter((f) => {
      if (tab === 'documents' && f.category !== 'document') return false;
      if (tab === 'projects' && selectedFolder !== 'all' && f.projectFolder !== selectedFolder) {
        return false;
      }
      if (
        prefs.groupMode === 'tree' &&
        selectedTreePath !== '__all__' &&
        !matchesFolderPrefix(
          folderKey(f),
          selectedTreePath
        )
      ) {
        return false;
      }
      if (!q) return true;
      return (
        f.name.toLowerCase().includes(q) ||
        (f.projectFolder ?? '').toLowerCase().includes(q)
      );
    });
    const dir = prefs.sortDir === 'asc' ? 1 : -1;
    return [...list].sort((a, b) => {
      if (prefs.sortBy === 'size') return (a.sizeBytes - b.sizeBytes) * dir;
      if (prefs.sortBy === 'folder') {
        return (a.projectFolder ?? '').localeCompare(b.projectFolder ?? '') * dir;
      }
      if (prefs.sortBy === 'updated') {
        return a.updatedAt.localeCompare(b.updatedAt) * dir;
      }
      return a.name.localeCompare(b.name) * dir;
    });
  }, [files, tab, selectedFolder, selectedTreePath, query, prefs.groupMode, prefs.sortBy, prefs.sortDir, ru]);

  const groupedFiles = useMemo(() => {
    if (prefs.groupMode !== 'folder') {
      return [{ key: '__flat__', label: '', items: filtered }];
    }
    const map = new Map<string, SharedFileItem[]>();
    filtered.forEach((f) => {
      const label = f.projectFolder?.trim() || (ru ? 'Без папки' : 'Unfiled');
      if (!map.has(label)) map.set(label, []);
      map.get(label)!.push(f);
    });
    return Array.from(map.entries())
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([label, items]) => ({ key: label, label, items }));
  }, [filtered, prefs.groupMode, ru]);

  const handleSort = (col: FilesSortBy) => {
    if (recent) return;
    setPrefs((prev) =>
      prev.sortBy === col
        ? { ...prev, sortDir: prev.sortDir === 'asc' ? 'desc' : 'asc' }
        : { ...prev, sortBy: col, sortDir: col === 'size' ? 'desc' : 'asc' }
    );
  };

  const toggleFolderCollapsed = (key: string) => {
    setCollapsedFolders((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const handleSimulatedUpload = (e: React.FormEvent) => {
    e.preventDefault();
    if (pickedFile) {
      onUploadFile(pickedFile, openToFamily);
      setPickedFile(null);
      return;
    }
    if (!SHOW_FAKE_ADD_FILE) return;
    const clean = newFileName.trim() || `Документ_${new Date().getHours()}${new Date().getMinutes()}.pdf`;
    onAddFile(clean, '2.4 МБ', newFileFolder, openToFamily);
    setNewFileName('');
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
    const dropped = e.dataTransfer.files?.[0];
    if (dropped) onUploadFile(dropped, openToFamily);
  };

  const scopeText = (scope: SharedFileItem['sharedScope']) => {
    if (scope === 'private') return lang === 'ru' ? 'Приватный' : 'Private';
    return lang === 'ru' ? 'Открыт сети' : 'Network read';
  };

  const fileUrl = (f: SharedFileItem, kind: 'download' | 'stream') => `/api/files/${encodeURIComponent(f.id)}/${kind}`;

  /** Клик по имени: картинка открывается здесь же, остальное сохраняется на устройство. */
  const renderName = (f: SharedFileItem) => {
    if (f.id.startsWith('f-')) return f.name;
    const cls = 'text-left font-medium break-words cursor-pointer hover:text-[var(--accent)]';
    const hint = (text: string) => <span className="block text-[11px] font-normal text-[var(--accent)]">{text}</span>;
    return isImageName(f.name) ? (
      <button type="button" className={cls} data-testid="file-open" onClick={() => setPreview(f)}>
        {f.name}
        {hint(ru ? 'Посмотреть' : 'View')}
      </button>
    ) : (
      <a href={fileUrl(f, 'download')} download={f.name} className={`block ${cls}`} data-testid="file-open">
        {f.name}
        {hint(ru ? 'Сохранить' : 'Save')}
      </a>
    );
  };

  const renderSortHeader = (col: FilesSortBy, label: string, alignRight = false) => {
    const active = prefs.sortBy === col;
    return (
      <th className={`py-2.5 px-3 ${alignRight ? 'text-right' : 'text-left'}`}>
        <button
          type="button"
          onClick={() => handleSort(col)}
          className={`inline-flex items-center gap-1 cursor-pointer hover:text-[var(--text-primary)] transition-colors ${
            active ? 'text-[var(--accent)] font-semibold' : ''
          }`}
        >
          <span>{label}</span>
          {active && <span className="text-[10px]">{prefs.sortDir === 'asc' ? '↑' : '↓'}</span>}
        </button>
      </th>
    );
  };

  const renderFileActions = (f: SharedFileItem) => (
    <div className="flex items-center justify-end gap-1">
      {!f.id.startsWith('f-') && (
        <a
          href={fileUrl(f, 'download')}
          download={f.name}
          className="ms-btn-ghost p-1.5"
          title={tr(lang, 'download')}
          aria-label={tr(lang, 'download')}
        >
          <Icon name="download" size={15} />
        </a>
      )}
      <button
        type="button"
        onClick={() => onCycleScope(f.id)}
        className="ms-btn-ghost p-1.5"
        title={
          f.sharedScope === 'private'
            ? tr(lang, 'share')
            : ru
              ? 'Закрыть доступ из сети'
              : 'Stop network sharing'
        }
        aria-label={
          f.sharedScope === 'private'
            ? tr(lang, 'share')
            : ru
              ? 'Закрыть доступ из сети'
              : 'Stop network sharing'
        }
      >
        <Icon name="share" size={15} />
      </button>
      {/* Удалить можно только файл этого устройства: чужие доступны для просмотра и скачивания. */}
      {SHOW_FILE_DELETE && (!myDeviceId || f.ownerDevice === myDeviceId) && (
        <button
          type="button"
          onClick={() => setConfirmDelId(f.id)}
          className="ms-btn-ghost p-1.5 hover:text-[var(--status-danger)]"
          title={tr(lang, 'delete')}
          aria-label={tr(lang, 'delete')}
        >
          <Icon name="trash" size={15} />
        </button>
      )}
    </div>
  );

  const renderTableRows = (items: SharedFileItem[]) => (
    <div className="overflow-x-auto">
      <table className="w-full text-left border-collapse">
        <thead>
          <tr className="border-b border-[var(--border-hairline)] text-[11px] font-medium text-[var(--text-muted)]">
            {renderSortHeader('name', ru ? 'Файл' : 'File')}
            {renderSortHeader('folder', ru ? 'Папка' : 'Folder')}
            {renderSortHeader('size', ru ? 'Размер' : 'Size', true)}
            {renderSortHeader('updated', ru ? 'Добавлен' : 'Added')}
            <th className="py-2.5 px-3">{ru ? 'Хранение' : 'Storage'}</th>
            <th className="py-2.5 px-3">{ru ? 'Доступ' : 'Access'}</th>
            <th className="py-2.5 px-4 text-right">{ru ? 'Действия' : 'Actions'}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--border-hairline)] text-sm">
          {items.map((f) => (
            <tr key={f.id} className="hover:bg-[var(--bg-hover)] transition-colors">
              <td className="py-3 px-3 min-w-[200px]">
                <div className="font-medium text-[var(--text-primary)]">{renderName(f)}</div>
                <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
                  {f.ownerDevice}
                  {showTechDetails ? ` · SHA-256 ${f.sha256.slice(0, 12)}` : ''}
                </div>
              </td>
              <td className="py-3 px-3 text-xs text-[var(--text-secondary)]">
                {f.projectFolder ?? '—'}
              </td>
              <td className="py-3 px-3 text-xs text-right tabular-nums text-[var(--text-primary)] whitespace-nowrap">
                {f.sizeLabel}
              </td>
              <td className="py-3 px-3 text-xs tabular-nums text-[var(--text-muted)] whitespace-nowrap">
                {localDateTime(f.updatedAt)}
              </td>
              <td className="py-3 px-3 text-xs">
                <button
                  type="button"
                  onClick={() => onTogglePolicy(f.id)}
                  className="text-[var(--text-secondary)] hover:text-[var(--accent)] cursor-pointer whitespace-nowrap"
                >
                  {f.storagePolicy === 'keep'
                    ? ru
                      ? 'Хранить локально'
                      : 'Keep locally'
                    : ru
                      ? 'По требованию'
                      : 'On demand'}
                </button>
              </td>
              <td className="py-3 px-3 text-xs">
                <button
                  type="button"
                  onClick={() => onCycleScope(f.id)}
                  className="font-medium cursor-pointer whitespace-nowrap"
                  style={{
                    color:
                      f.sharedScope === 'private'
                        ? 'var(--text-muted)'
                        : 'var(--status-ok)',
                  }}
                >
                  {scopeText(f.sharedScope)}
                </button>
              </td>
              <td className="py-3 px-4">{renderFileActions(f)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );

  const renderListRows = (items: SharedFileItem[]) => (
    <div className="divide-y divide-[var(--border-hairline)]">
      {items.map((f) => (
        <div
          key={f.id}
          className="px-4 py-3 flex flex-wrap items-center justify-between gap-3 hover:bg-[var(--bg-hover)] transition-colors"
        >
          <div className="min-w-0 flex-1 basis-56 space-y-0.5">
            <div className="text-sm font-medium text-[var(--text-primary)] break-words">{renderName(f)}</div>
            <div className="text-[11px] text-[var(--text-muted)] tabular-nums flex flex-wrap items-center gap-x-2 gap-y-0.5">
              <span>{f.projectFolder ?? (ru ? 'Без папки' : 'Unfiled')}</span>
              <span>· {f.sizeLabel}</span>
              <span>· {f.ownerDevice}</span>
              <span>· {localDateTime(f.updatedAt)}</span>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => onTogglePolicy(f.id)}
              className="text-xs text-[var(--text-secondary)] hover:text-[var(--accent)] cursor-pointer whitespace-nowrap"
            >
              {f.storagePolicy === 'keep'
                ? ru
                  ? 'Локально'
                  : 'Local'
                : ru
                  ? 'По требованию'
                  : 'On demand'}
            </button>
            <button
              type="button"
              onClick={() => onCycleScope(f.id)}
              className="text-xs font-medium cursor-pointer whitespace-nowrap"
              style={{
                color:
                  f.sharedScope === 'private'
                    ? 'var(--text-muted)'
                    : 'var(--status-ok)',
              }}
            >
              {scopeText(f.sharedScope)}
            </button>
            {renderFileActions(f)}
          </div>
        </div>
      ))}
    </div>
  );

  return (
    <div className="space-y-5">
      {confirmDelId && (
        <ChatConfirmDialog
          title={ru ? 'Удалить файл?' : 'Delete file?'}
          text={
            ru
              ? 'Файл удалится на всех устройствах семьи. Вернуть его будет нельзя.'
              : 'The file is removed from all family devices and cannot be restored.'
          }
          choices={[
            {
              id: 'delete-file',
              label: tr(lang, 'delete'),
              danger: true,
              onSelect: () => {
                setConfirmDelId(null);
                onDeleteFile(confirmDelId);
              },
            },
          ]}
          cancelLabel={tr(lang, 'cancel')}
          onCancel={() => setConfirmDelId(null)}
          testId="file-delete-dialog"
        />
      )}
      {preview && (
        <FilePreview
          src={fileUrl(preview, 'stream')}
          downloadUrl={fileUrl(preview, 'download')}
          name={preview.name}
          lang={lang}
          onClose={() => setPreview(null)}
        />
      )}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">
            {tr(lang, 'filesTitle')}
          </h1>
          <p className="text-sm text-[var(--text-secondary)]">
            {tr(lang, 'filesDesc')}
          </p>
        </div>
        <button
          type="button"
          data-testid="organizer-open"
          onClick={() => onOpenOrganizer('documents')}
          className="ms-btn-secondary text-xs self-start"
        >
          <Icon name="folder" size={15} />
          <span>{tr(lang, 'organizeBtn')}</span>
        </button>
      </div>

      {/* Sub-navigation Tabs */}
      <ScrollTabs lang={lang}>
        {(
          [
            { id: 'all', label: tr(lang, 'tabAllFiles') },
            { id: 'recent', label: ru ? 'Последние' : 'Recent' },
            { id: 'documents', label: tr(lang, 'tabDocuments') },
            // Рабочий стол компьютера: не для детского профиля и не для приложения на телефоне.
            ...(child || isPhone() ? [] : [{ id: 'desktop', label: ru ? 'Рабочий стол' : 'Desktop' }]),
            { id: 'projects', label: tr(lang, 'tabProjectsDocs') },
            { id: 'swarm', label: tr(lang, 'tabSwarm') },
            ...(SHOW_ACCESS_REQUESTS
              ? [
                  {
                    id: 'approvals',
                    label:
                      pendingCount > 0
                        ? `${tr(lang, 'tabApprovals')} (${pendingCount})`
                        : tr(lang, 'tabApprovals'),
                  },
                ]
              : []),
          ] as { id: FilesTab; label: string }[]
        ).map((t) => (
          <button
            key={t.id}
            type="button"
            data-active={tab === t.id}
            onClick={() => setTab(t.id)}
            className={`px-3.5 py-2 rounded-lg text-xs font-medium transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              tab === t.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            {t.label}
          </button>
        ))}
      </ScrollTabs>

      {/* Upload Dropzone (visible in All & Projects tabs) */}
      {(tab === 'all' || tab === 'projects') && (
        <form
          onSubmit={handleSimulatedUpload}
          onDragOver={(e) => {
            e.preventDefault();
            setIsDragging(true);
          }}
          onDragLeave={() => setIsDragging(false)}
          onDrop={handleDrop}
          className={`ms-card p-5 transition-all ${
            isDragging ? 'border-[var(--accent)] bg-[var(--accent-soft)] shadow-lg scale-[1.005]' : ''
          }`}
        >
          <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
            <div className="flex items-start gap-3">
              <div className="w-10 h-10 rounded-xl bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
                <Icon name="upload" size={18} />
              </div>
              <div>
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {tr(lang, 'uploadDropTitle')}
                </div>
                <div className="text-xs text-[var(--text-muted)] mt-0.5">
                  {tr(lang, 'uploadDropSub')}
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              <label className="ms-btn-secondary text-xs cursor-pointer">
                <Icon name="upload" size={14} />
                <span className="max-w-32 truncate">
                  {pickedFile ? pickedFile.name : lang === 'ru' ? 'Выбрать файл' : 'Choose file'}
                </span>
                <input
                  type="file"
                  className="hidden"
                  onChange={(e) => setPickedFile(e.target.files?.[0] ?? null)}
                />
              </label>
              <input
                type="text"
                value={newFileName}
                onChange={(e) => setNewFileName(e.target.value)}
                placeholder={lang === 'ru' ? 'Имя файла (напр. Договор.pdf)' : 'File name (e.g. Plan.pdf)'}
                className="ms-input w-52 text-xs"
              />
              <select
                value={newFileFolder}
                onChange={(e) => setNewFileFolder(e.target.value)}
                className="ms-select w-40 text-xs"
              >
                {folders.map((f) => (
                  <option key={f} value={f}>
                    {f}
                  </option>
                ))}
              </select>
              <label className="inline-flex items-center gap-1.5 text-xs text-[var(--text-secondary)] cursor-pointer whitespace-nowrap">
                <input
                  type="checkbox"
                  checked={openToFamily}
                  onChange={(e) => setOpenToFamily(e.target.checked)}
                  className="accent-[var(--accent)]"
                />
                <span>{lang === 'ru' ? 'Открыть семье' : 'Share w/ family'}</span>
              </label>
              <button
                type="submit"
                disabled={!pickedFile && !SHOW_FAKE_ADD_FILE}
                className="ms-btn-primary text-xs disabled:opacity-50 disabled:cursor-not-allowed"
              >
                <Icon name="plus" size={14} />
                <span>{tr(lang, 'uploadBtn')}</span>
              </button>
            </div>
          </div>
        </form>
      )}

      {/* Projects / Docs Rationale & Folder Switcher */}
      {tab === 'projects' && (
        <div className="space-y-4">
          <div className="ms-card p-4 flex items-start gap-3 bg-[var(--bg-elevated)]">
            <Icon name="info" size={18} className="text-[var(--accent)] mt-0.5" />
            <div className="text-xs text-[var(--text-secondary)] leading-relaxed">
              <strong className="text-[var(--text-primary)]">
                {tr(lang, 'projectsNoteTitle')}:{' '}
              </strong>
              {tr(lang, 'projectsNoteText')}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => setSelectedFolder('all')}
              className={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer ${
                selectedFolder === 'all'
                  ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                  : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
              }`}
            >
              {lang === 'ru' ? 'Все папки' : 'All Folders'}
            </button>
            {folders.map((folder) => (
              <button
                key={folder}
                type="button"
                onClick={() => setSelectedFolder(folder)}
                className={`px-3 py-1.5 rounded-lg text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer ${
                  selectedFolder === folder
                    ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                    : 'bg-[var(--bg-surface)] border border-[var(--border-hairline)] text-[var(--text-secondary)]'
                }`}
              >
                <Icon name="folder" size={13} />
                <span>{folder}</span>
              </button>
            ))}
          </div>
        </div>
      )}

      {tab === 'documents' && <DeviceDocsPanel lang={lang} kind="document" />}
      {tab === 'desktop' && !child && <DesktopTidyPanel lang={lang} />}

      {/* FILES TABLE / LIST / FOLDER TREE */}
      {(tab === 'all' || tab === 'recent' || tab === 'projects' || tab === 'documents') && (
        <div className="flex flex-col lg:flex-row gap-4 items-start">
          {prefs.groupMode === 'tree' && (
            <div className="w-full lg:w-64 shrink-0">
              <FolderTreePanel
                lang={lang}
                paths={treePaths}
                selectedPath={selectedTreePath}
                onSelectPath={setSelectedTreePath}
                totalCount={treePaths.length}
              />
            </div>
          )}

          <div className="ms-card overflow-hidden flex-1 w-full min-w-0">
            <div className="p-3.5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2.5">
              <div className="relative flex-1 min-w-[180px] max-w-sm">
                <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
                  <Icon name="search" size={14} />
                </span>
                <input
                  type="search"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={ru ? 'Фильтр файлов и папок...' : 'Filter files & folders...'}
                  className="ms-input pl-9 py-1.5 text-xs"
                />
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {/* В списке нет заголовков колонок: сортировка выбирается здесь */}
                {prefs.viewMode === 'list' && !recent && (
                  <div className="flex items-center gap-1">
                    <select
                      data-testid="files-sort"
                      aria-label={ru ? 'Сортировка' : 'Sort by'}
                      value={prefs.sortBy}
                      onChange={(e) => setPrefs((prev) => ({ ...prev, sortBy: e.target.value as FilesSortBy }))}
                      className="ms-select w-32 py-1 text-xs"
                    >
                      <option value="name">{ru ? 'По имени' : 'Name'}</option>
                      <option value="folder">{ru ? 'По папке' : 'Folder'}</option>
                      <option value="size">{ru ? 'По размеру' : 'Size'}</option>
                      <option value="updated">{ru ? 'По дате' : 'Added'}</option>
                    </select>
                    <button
                      type="button"
                      onClick={() => setPrefs((prev) => ({ ...prev, sortDir: prev.sortDir === 'asc' ? 'desc' : 'asc' }))}
                      aria-label={prefs.sortDir === 'asc' ? (ru ? 'По возрастанию' : 'Ascending') : ru ? 'По убыванию' : 'Descending'}
                      className="ms-btn-ghost px-2 py-1 text-xs"
                    >
                      {prefs.sortDir === 'asc' ? '↑' : '↓'}
                    </button>
                  </div>
                )}

                {/* Grouping switcher: flat / folders / tree */}
                {!recent && <div
                  className="flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]"
                  role="group"
                  aria-label={ru ? 'Группировка' : 'Grouping'}
                >
                  {(
                    [
                      { id: 'flat', icon: 'list', label: ru ? 'Все' : 'Flat' },
                      { id: 'folder', icon: 'folder', label: ru ? 'Папки' : 'Folders' },
                      { id: 'tree', icon: 'folder-tree', label: ru ? 'Дерево' : 'Tree' },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setPrefs((prev) => ({ ...prev, groupMode: opt.id }))}
                      aria-pressed={prefs.groupMode === opt.id}
                      title={opt.label}
                      aria-label={opt.label}
                      className={`px-2 py-1 rounded-md text-xs inline-flex items-center gap-1 cursor-pointer transition-colors ${
                        prefs.groupMode === opt.id
                          ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-sm'
                          : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                      }`}
                    >
                      <Icon name={opt.icon} size={13} />
                      <span className="hidden sm:inline">{opt.label}</span>
                    </button>
                  ))}
                </div>}

                {/* View switcher: list / table */}
                <div
                  className="flex items-center gap-0.5 p-0.5 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]"
                  role="group"
                  aria-label={ru ? 'Вид списка' : 'View mode'}
                >
                  <button
                    type="button"
                    onClick={() => setPrefs((prev) => ({ ...prev, viewMode: 'list' }))}
                    aria-pressed={prefs.viewMode === 'list'}
                    title={ru ? 'Простой список' : 'Simple list'}
                    aria-label={ru ? 'Простой список' : 'Simple list'}
                    className={`p-1.5 rounded-md cursor-pointer ${
                      prefs.viewMode === 'list'
                        ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                        : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    <Icon name="list" size={14} />
                  </button>
                  <button
                    type="button"
                    onClick={() => setPrefs((prev) => ({ ...prev, viewMode: 'table' }))}
                    aria-pressed={prefs.viewMode === 'table'}
                    title={ru ? 'Таблица' : 'Table'}
                    aria-label={ru ? 'Таблица' : 'Table'}
                    className={`p-1.5 rounded-md cursor-pointer ${
                      prefs.viewMode === 'table'
                        ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                        : 'text-[var(--text-muted)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    <Icon name="table" size={14} />
                  </button>
                </div>
              </div>
            </div>

            {filtered.length === 0 ? (
              <div className="p-8 text-center text-xs text-[var(--text-muted)]">
                {ru ? 'Файлы не найдены' : 'No files found'}
              </div>
            ) : prefs.groupMode === 'folder' ? (
              <div className="divide-y divide-[var(--border-hairline)]">
                {groupedFiles.map((group) => {
                  const collapsed = Boolean(collapsedFolders[group.key]);
                  return (
                    <div key={group.key}>
                      <button
                        type="button"
                        onClick={() => toggleFolderCollapsed(group.key)}
                        className="w-full px-4 py-2.5 flex items-center justify-between gap-2 bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] text-xs font-semibold text-[var(--text-primary)] cursor-pointer transition-colors"
                      >
                        <span className="inline-flex items-center gap-2">
                          <Icon name={collapsed ? 'chevron-right' : 'chevron-down'} size={14} />
                          <Icon name="folder" size={14} className="text-[var(--accent)]" />
                          <span>{group.label}</span>
                        </span>
                        <span className="text-[11px] font-normal text-[var(--text-muted)] tabular-nums">
                          {group.items.length}
                        </span>
                      </button>
                      {!collapsed &&
                        (prefs.viewMode === 'table'
                          ? renderTableRows(group.items)
                          : renderListRows(group.items))}
                    </div>
                  );
                })}
              </div>
            ) : prefs.viewMode === 'table' ? (
              renderTableRows(filtered)
            ) : (
              renderListRows(filtered)
            )}
          </div>
        </div>
      )}

      {/* SWARM 256 KB CHUNK TRANSFER */}
      {tab === 'swarm' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
          {files.length === 0 && (
            <div className="p-8 text-center text-xs text-[var(--text-muted)]">{ru ? 'Нет файлов для докачки' : 'No files available'}</div>
          )}
          {files.map((f) => {
            const hasChunkInfo = f.chunksTotal > 0;
            const pct = hasChunkInfo ? Math.round((f.chunksSynced / f.chunksTotal) * 100) : 0;
            return (
              <div key={f.id} className="p-5 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {f.name}
                    </div>
                    <div className="text-xs text-[var(--text-muted)] tabular-nums">
                      {hasChunkInfo
                        ? `${f.chunksSynced} / ${f.chunksTotal} ${ru ? 'частей по 256 КБ · SHA-256' : 'chunks × 256 KB · SHA-256'}`
                        : ru
                          ? 'Данные о частях появятся при передаче'
                          : 'Chunk info appears during transfer'}
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <span className="text-xs font-semibold tabular-nums text-[var(--text-primary)]">
                      {hasChunkInfo ? `${pct}%` : '—'}
                    </span>
                    {!hasChunkInfo ? null : pct < 100 ? (
                      <button
                        type="button"
                        onClick={() => onBoostSwarm(f.id)}
                        className="ms-btn-primary text-xs py-1.5 px-3"
                      >
                        <Icon name="sync" size={14} />
                        <span>{lang === 'ru' ? 'Докачать роем' : 'Swarm Sync'}</span>
                      </button>
                    ) : (
                      <span className="text-xs font-medium text-[var(--status-ok)]">
                        {lang === 'ru' ? 'Целостность подтверждена' : 'Verified'}
                      </span>
                    )}
                  </div>
                </div>
                <div className="h-2 rounded-full bg-[var(--bg-subtle)] overflow-hidden">
                  <div
                    className="h-full bg-[var(--accent)] transition-all duration-300"
                    style={{ width: `${pct}%` }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* APPROVAL-GATED ACCESS REQUESTS */}
      {SHOW_ACCESS_REQUESTS && tab === 'approvals' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
          {accessRequests.length === 0 && (
            <div className="p-8 text-center text-xs text-[var(--text-muted)]">{ru ? 'Запросов доступа пока нет' : 'No access requests yet'}</div>
          )}
          {accessRequests.map((req) => (
            <div
              key={req.id}
              className="p-5 flex flex-col md:flex-row md:items-center justify-between gap-4"
            >
              <div className="space-y-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold text-[var(--text-primary)]">
                    {req.requesterName}
                  </span>
                  <span className="text-xs text-[var(--text-muted)]">
                    · {req.requesterFamily} · {req.transportHint}
                  </span>
                </div>
                <div className="text-sm text-[var(--text-secondary)]">
                  {req.resourceName}
                </div>
                <div className="text-xs text-[var(--text-muted)] tabular-nums">
                  {req.requestedAt} ·{' '}
                  {req.mode === 'stream'
                    ? lang === 'ru'
                      ? 'Прямой просмотр (стриминг)'
                      : 'Direct streaming'
                    : lang === 'ru'
                      ? 'Прямое скачивание файла'
                      : 'Direct file download'}{' '}
                  · {lang === 'ru' ? `Срок: ${req.expiresIn}` : `TTL: ${req.expiresIn}`}
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                {req.status === 'pending' ? (
                  <>
                    <button
                      type="button"
                      onClick={() => onResolveRequest(req.id, 'approved')}
                      className="ms-btn-primary text-xs"
                    >
                      <Icon name="check" size={14} />
                      <span>{tr(lang, 'approve')}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onResolveRequest(req.id, 'denied')}
                      className="ms-btn-secondary text-xs"
                    >
                      <Icon name="x" size={14} />
                      <span>{tr(lang, 'deny')}</span>
                    </button>
                  </>
                ) : (
                  <span
                    className="text-xs font-semibold"
                    style={{
                      color:
                        req.status === 'approved'
                          ? 'var(--status-ok)'
                          : 'var(--status-danger)',
                    }}
                  >
                    {req.status === 'approved' ? tr(lang, 'approved') : tr(lang, 'denied')}
                  </span>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
