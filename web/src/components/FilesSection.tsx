import React, { useState } from 'react';
import { AccessRequest, AppSettings, SharedFileItem } from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';

interface FilesSectionProps {
  settings: AppSettings;
  files: SharedFileItem[];
  accessRequests: AccessRequest[];
  onAddFile: (name: string, sizeLabel: string, folder: string, shared: boolean) => void;
  onUploadFile: (file: File, shared: boolean) => void;
  onDeleteFile: (id: string) => void;
  onTogglePolicy: (id: string) => void;
  onCycleScope: (id: string) => void;
  onBoostSwarm: (id: string) => void;
  onResolveRequest: (id: string, decision: 'approved' | 'denied') => void;
  onOpenOrganizer: (domain: 'media' | 'documents') => void;
  onNotify: (msg: string) => void;
}

type FilesTab = 'all' | 'documents' | 'projects' | 'swarm' | 'approvals';

export const FilesSection: React.FC<FilesSectionProps> = ({
  settings,
  files,
  accessRequests,
  onAddFile,
  onUploadFile,
  onDeleteFile,
  onTogglePolicy,
  onCycleScope,
  onBoostSwarm,
  onResolveRequest,
  onOpenOrganizer,
  onNotify,
}) => {
  const { lang, showTechDetails } = settings;
  const [tab, setTab] = useState<FilesTab>('all');
  const [query, setQuery] = useState('');
  const [confirmDelId, setConfirmDelId] = useState<string | null>(null);
  const [sortBy, setSortBy] = useState<'name' | 'size'>('name');
  const [selectedFolder, setSelectedFolder] = useState<string>('all');
  const [newFileName, setNewFileName] = useState('');
  const [newFileFolder, setNewFileFolder] = useState('Ремонт дачи');
  const [openToFamily, setOpenToFamily] = useState(true);
  const [isDragging, setIsDragging] = useState(false);
  const [pickedFile, setPickedFile] = useState<File | null>(null);

  const folders = Array.from(
    new Set(files.map((f) => f.projectFolder).filter(Boolean) as string[])
  );
  const pendingCount = accessRequests.filter((r) => r.status === 'pending').length;

  const filtered = files
    .filter((f) => {
      if (tab === 'documents' && f.category !== 'document') return false;
      if (tab === 'projects' && selectedFolder !== 'all' && f.projectFolder !== selectedFolder) {
        return false;
      }
      if (!query.trim()) return true;
      return (
        f.name.toLowerCase().includes(query.toLowerCase()) ||
        (f.projectFolder ?? '').toLowerCase().includes(query.toLowerCase())
      );
    })
    .sort((a, b) =>
      sortBy === 'name' ? a.name.localeCompare(b.name) : b.sizeBytes - a.sizeBytes
    );

  const handleSimulatedUpload = (e: React.FormEvent) => {
    e.preventDefault();
    if (pickedFile) {
      onUploadFile(pickedFile, openToFamily);
      setPickedFile(null);
      return;
    }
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
    if (scope === 'family') return lang === 'ru' ? 'Семья' : 'Family';
    return lang === 'ru' ? 'По подтверждению' : 'Approved guests';
  };

  return (
    <div className="space-y-5">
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
            { id: 'documents', label: tr(lang, 'tabDocuments') },
            { id: 'projects', label: tr(lang, 'tabProjectsDocs') },
            { id: 'swarm', label: tr(lang, 'tabSwarm') },
            {
              id: 'approvals',
              label:
                pendingCount > 0
                  ? `${tr(lang, 'tabApprovals')} (${pendingCount})`
                  : tr(lang, 'tabApprovals'),
            },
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
          className={`ms-card p-5 transition-colors ${
            isDragging ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : ''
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
              <button type="submit" className="ms-btn-primary text-xs">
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

      {/* FILES TABLE (All & Projects) */}
      {(tab === 'all' || tab === 'projects' || tab === 'documents') && (
        <div className="ms-card overflow-hidden">
          <div className="p-3.5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-3">
            <div className="relative flex-1 min-w-[200px] max-w-sm">
              <span className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]">
                <Icon name="search" size={14} />
              </span>
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={lang === 'ru' ? 'Фильтр файлов и папок...' : 'Filter files & folders...'}
                className="ms-input pl-9 py-1.5 text-xs"
              />
            </div>

            <div className="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
              <span>{lang === 'ru' ? 'Сортировка:' : 'Sort:'}</span>
              <button
                type="button"
                onClick={() => setSortBy('name')}
                className={`px-2 py-1 rounded cursor-pointer ${
                  sortBy === 'name'
                    ? 'text-[var(--accent)] font-semibold'
                    : 'hover:text-[var(--text-primary)]'
                }`}
              >
                {lang === 'ru' ? 'По имени' : 'Name'}
              </button>
              <button
                type="button"
                onClick={() => setSortBy('size')}
                className={`px-2 py-1 rounded cursor-pointer ${
                  sortBy === 'size'
                    ? 'text-[var(--accent)] font-semibold'
                    : 'hover:text-[var(--text-primary)]'
                }`}
              >
                {lang === 'ru' ? 'По размеру' : 'Size'}
              </button>
            </div>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-[var(--border-hairline)] text-[11px] font-medium text-[var(--text-muted)]">
                  <th className="py-2.5 px-4">{lang === 'ru' ? 'Файл' : 'File'}</th>
                  <th className="py-2.5 px-3">{lang === 'ru' ? 'Папка' : 'Folder'}</th>
                  <th className="py-2.5 px-3 text-right">{lang === 'ru' ? 'Размер' : 'Size'}</th>
                  <th className="py-2.5 px-3">{lang === 'ru' ? 'Хранение' : 'Storage'}</th>
                  <th className="py-2.5 px-3">{lang === 'ru' ? 'Доступ' : 'Access'}</th>
                  <th className="py-2.5 px-4 text-right">{lang === 'ru' ? 'Действия' : 'Actions'}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--border-hairline)] text-sm">
                {filtered.map((f) => (
                  <tr key={f.id} className="hover:bg-[var(--bg-hover)] transition-colors">
                    <td className="py-3 px-4">
                      <div className="font-medium text-[var(--text-primary)]">{f.name}</div>
                      <div className="text-[11px] text-[var(--text-muted)] tabular-nums">
                        {f.ownerDevice} · {f.updatedAt}
                        {showTechDetails ? ` · SHA-256 ${f.sha256.slice(0, 12)}` : ''}
                      </div>
                    </td>
                    <td className="py-3 px-3 text-xs text-[var(--text-secondary)]">
                      {f.projectFolder ?? '—'}
                    </td>
                    <td className="py-3 px-3 text-xs text-right tabular-nums text-[var(--text-primary)]">
                      {f.sizeLabel}
                    </td>
                    <td className="py-3 px-3 text-xs">
                      <button
                        type="button"
                        onClick={() => onTogglePolicy(f.id)}
                        className="text-[var(--text-secondary)] hover:text-[var(--accent)] cursor-pointer whitespace-nowrap"
                      >
                        {f.storagePolicy === 'keep'
                          ? lang === 'ru'
                            ? 'Хранить локально'
                            : 'Keep locally'
                          : lang === 'ru'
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
                              : f.sharedScope === 'family'
                                ? 'var(--status-ok)'
                                : 'var(--accent)',
                        }}
                      >
                        {scopeText(f.sharedScope)}
                      </button>
                    </td>
                    <td className="py-3 px-4">
                      <div className="flex items-center justify-end gap-1">
                        <button
                          type="button"
                          onClick={() =>
                            onNotify(
                              lang === 'ru'
                                ? `Загрузка файла «${f.name}» по локальному каналу`
                                : `Downloading "${f.name}" over local transport`
                            )
                          }
                          className="ms-btn-ghost p-1.5"
                          title={tr(lang, 'download')}
                        >
                          <Icon name="download" size={15} />
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            onNotify(
                              lang === 'ru'
                                ? `Ссылка-приглашение для «${f.name}» скопирована`
                                : `Share link copied for "${f.name}"`
                            )
                          }
                          className="ms-btn-ghost p-1.5"
                          title={tr(lang, 'share')}
                        >
                          <Icon name="share" size={15} />
                        </button>
                        {confirmDelId === f.id ? (
                          <span className="inline-flex items-center gap-1 text-[11px] text-[var(--text-secondary)]" role="group" aria-label={tr(lang, 'msg_confirm_delete')}>
                            {tr(lang, 'msg_confirm_delete')}
                            <button
                              type="button"
                              onClick={() => {
                                setConfirmDelId(null);
                                onDeleteFile(f.id);
                              }}
                              className="ms-btn-ghost p-1 text-[var(--status-danger)]"
                              aria-label={tr(lang, 'msg_confirm_yes')}
                              title={tr(lang, 'msg_confirm_yes')}
                            >
                              <Icon name="check" size={14} />
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmDelId(null)}
                              className="ms-btn-ghost p-1"
                              aria-label={tr(lang, 'msg_confirm_no')}
                              title={tr(lang, 'msg_confirm_no')}
                            >
                              <Icon name="x" size={14} />
                            </button>
                          </span>
                        ) : (
                          <button
                            type="button"
                            onClick={() => setConfirmDelId(f.id)}
                            className="ms-btn-ghost p-1.5 hover:text-[var(--status-danger)]"
                            title={tr(lang, 'delete')}
                          >
                            <Icon name="trash" size={15} />
                          </button>
                        )}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* SWARM 256 KB CHUNK TRANSFER */}
      {tab === 'swarm' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
          {files.map((f) => {
            const pct = Math.round((f.chunksSynced / f.chunksTotal) * 100);
            return (
              <div key={f.id} className="p-5 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="text-sm font-semibold text-[var(--text-primary)]">
                      {f.name}
                    </div>
                    <div className="text-xs text-[var(--text-muted)] tabular-nums">
                      {f.chunksSynced} / {f.chunksTotal}{' '}
                      {lang === 'ru' ? 'чанков по 256 КБ · SHA-256' : 'chunks × 256 KB · SHA-256'}
                    </div>
                  </div>
                  <div className="flex items-center gap-3">
                    <span className="text-xs font-semibold tabular-nums text-[var(--text-primary)]">
                      {pct}%
                    </span>
                    {pct < 100 ? (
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
      {tab === 'approvals' && (
        <div className="ms-card divide-y divide-[var(--border-hairline)]">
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
