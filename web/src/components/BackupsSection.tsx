import React, { useRef, useState } from 'react';
import { AppSettings, BackupSnapshot } from '../types';
import { tr } from '../i18n';
import { localDateTime } from '../lib/dates';
import { Icon } from './Icons';
import { RecoveryPanel } from './RecoveryPanel';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';
import { notifyError } from '../lib/notify';
import { importBundle, restoreBackup } from '../api';
import { PasswordInput } from './PasswordInput';

interface BackupsSectionProps {
  settings: AppSettings;
  backups: BackupSnapshot[];
  onCreateBackup: (passphrase: string, kind: 'snapshot' | 'bundle') => void;
  onUpdateInterval: (hours: number) => void;
  onNotify: (msg: string) => void;
}

export const BackupsSection: React.FC<BackupsSectionProps> = ({
  settings,
  backups,
  onCreateBackup,
  onUpdateInterval,
  onNotify,
}) => {
  const { lang } = settings;
  const [passphrase, setPassphrase] = useState('');
  /** Копии создаёт и восстанавливает только взрослый: ребёнку виден лишь список. */
  const childProfile = useDeviceRole().child;
  const [importFile, setImportFile] = useState<{ name: string; events: unknown[] } | null>(null);
  const [importBusy, setImportBusy] = useState(false);
  const [importResult, setImportResult] = useState<{
    accepted: number;
    duplicates: number;
    errors: string[];
  } | null>(null);
  const [restoreId, setRestoreId] = useState<string | null>(null);
  const [restoreBusy, setRestoreBusy] = useState(false);
  const bundleInputRef = useRef<HTMLInputElement | null>(null);

  const MAX_BUNDLE_BYTES = 50 * 1024 * 1024;

  const handleBundleFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setImportResult(null);
    if (file.size > MAX_BUNDLE_BYTES) {
      onNotify(
        lang === 'ru'
          ? 'Файл слишком большой для импорта (больше 50 МБ)'
          : 'File is too large to import (over 50 MB)'
      );
      return;
    }
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      const events = Array.isArray(parsed)
        ? parsed
        : parsed && typeof parsed === 'object' && Array.isArray(parsed.events)
          ? parsed.events
          : null;
      if (!events) {
        onNotify(
          lang === 'ru'
            ? 'Это не файл .dpp-bundle: в нём не найден список событий'
            : 'Not a .dpp-bundle file: no events list found'
        );
        return;
      }
      setImportFile({ name: file.name, events });
    } catch {
      onNotify(
        lang === 'ru'
          ? 'Не удалось прочитать файл: это не корректный JSON'
          : 'Could not read the file: invalid JSON'
      );
    }
  };

  const confirmImport = () => {
    if (!importFile || importBusy) return;
    setImportBusy(true);
    importBundle(importFile.events)
      .then((res) => {
        const result = {
          accepted: Number(res?.accepted) || 0,
          duplicates: Number(res?.duplicates) || 0,
          errors: Array.isArray(res?.errors) ? res.errors.map(String) : [],
        };
        setImportResult(result);
        setImportFile(null);
        onNotify(
          lang === 'ru'
            ? `Импорт завершён: принято ${result.accepted}, повторов ${result.duplicates}, ошибок ${result.errors.length}`
            : `Import finished: ${result.accepted} accepted, ${result.duplicates} duplicates, ${result.errors.length} errors`
        );
      })
      .catch((e) => notifyError(e, 'restore'))
      .finally(() => setImportBusy(false));
  };

  const doRestore = (bk: BackupSnapshot) => {
    if (restoreBusy) return;
    setRestoreBusy(true);
    restoreBackup(bk.id, passphrase || undefined)
      .then(() => {
        setRestoreId(null);
        onNotify(
          lang === 'ru'
            ? `База восстановлена из копии ${bk.id}. Страница будет перезагружена.`
            : `Database restored from ${bk.id}. The page will reload.`
        );
        window.setTimeout(() => window.location.reload(), 800);
      })
      .catch((e) => notifyError(e, 'restore'))
      .finally(() => setRestoreBusy(false));
  };

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">
          {tr(lang, 'bkTitle')}
        </h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {tr(lang, 'bkDesc')}
        </p>
      </div>

      <ChildModeNotice lang={lang} place="backups" />

      <RecoveryPanel lang={lang} onNotify={onNotify} />

      {!childProfile && (
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
        <section className="lg:col-span-7 ms-card p-6 space-y-4">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">
            {lang === 'ru' ? 'Создать резервную копию или офлайн-пакет' : 'Create Backup or Offline Bundle'}
          </h2>
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
            {lang === 'ru'
              ? 'Копия включает базу данных устройства (заметки, задачи, чаты, список файлов), настройки сети и ключи устройства. Укажите пароль для шифрования AES-256-GCM.'
              : 'A backup includes the device database (notes, tasks, chats, file list), network settings, and device keys. Add a passphrase for AES-256-GCM encryption.'}
          </p>

          <div className="space-y-1.5">
            <label className="text-xs text-[var(--text-secondary)] block">
              {lang === 'ru' ? 'Пароль шифрования (опционально)' : 'Encryption passphrase (optional)'}
            </label>
            <PasswordInput
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
              placeholder={lang === 'ru' ? 'Пусто — без дополнительного пароля' : 'Leave empty for standard key'}
              className="ms-input"
            />
          </div>

          <div className="flex flex-wrap gap-2.5 pt-1">
            <button
              type="button"
              onClick={() => {
                onCreateBackup(passphrase, 'snapshot');
                setPassphrase('');
              }}
              className="ms-btn-primary text-xs"
            >
              <Icon name="backup" size={15} />
              <span>{tr(lang, 'createSnapshot')}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                onCreateBackup(passphrase, 'bundle');
                setPassphrase('');
              }}
              className="ms-btn-secondary text-xs"
            >
              <Icon name="usb" size={15} />
              <span>{tr(lang, 'exportBundle')}</span>
            </button>

            <button
              type="button"
              onClick={() => bundleInputRef.current?.click()}
              className="ms-btn-secondary text-xs"
            >
              <Icon name="upload" size={15} />
              <span>{tr(lang, 'importBundle')}</span>
            </button>

            <input
              ref={bundleInputRef}
              type="file"
              accept=".json,.dpp-bundle,application/json"
              className="hidden"
              onChange={handleBundleFile}
            />
          </div>

          <p className="text-xs text-[var(--text-muted)] leading-relaxed">
            {lang === 'ru'
              ? 'Файл офлайн-пакета не зашифрован и содержит данные этого узла. Храните его как личный: не пересылайте посторонним и удаляйте после переноса.'
              : 'The offline bundle file is not encrypted and contains this node\'s data. Keep it private: do not share it and delete it after moving.'}
          </p>

          {importFile && (
            <div className="ms-card p-4 space-y-2 border border-[var(--border-hairline)]">
              <div className="text-sm font-medium text-[var(--text-primary)]">
                {lang === 'ru'
                  ? `Импортировать события из «${importFile.name}»?`
                  : `Import events from "${importFile.name}"?`}
              </div>
              <div className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru'
                  ? `В файле событий: ${importFile.events.length}. Повторы будут пропущены, новые события добавятся в журнал этого узла.`
                  : `Events in file: ${importFile.events.length}. Duplicates will be skipped, new events will be added to this node's log.`}
              </div>
              <div className="flex flex-wrap gap-2 pt-1">
                <button
                  type="button"
                  onClick={confirmImport}
                  disabled={importBusy}
                  className="ms-btn-primary text-xs disabled:opacity-50"
                >
                  {importBusy
                    ? lang === 'ru'
                      ? 'Импорт…'
                      : 'Importing…'
                    : lang === 'ru'
                      ? 'Импортировать'
                      : 'Import'}
                </button>
                <button
                  type="button"
                  onClick={() => setImportFile(null)}
                  disabled={importBusy}
                  className="ms-btn-secondary text-xs disabled:opacity-50"
                >
                  {lang === 'ru' ? 'Отмена' : 'Cancel'}
                </button>
              </div>
            </div>
          )}

          {importResult && (
            <div className="ms-card p-4 space-y-1 border border-[var(--border-hairline)]">
              <div className="text-sm font-medium text-[var(--text-primary)]">
                {lang === 'ru' ? 'Результат импорта' : 'Import result'}
              </div>
              <div className="text-xs text-[var(--text-secondary)] tabular-nums">
                {lang === 'ru' ? 'Принято' : 'Accepted'}: {importResult.accepted} ·{' '}
                {lang === 'ru' ? 'Повторов' : 'Duplicates'}: {importResult.duplicates} ·{' '}
                {lang === 'ru' ? 'Ошибок' : 'Errors'}: {importResult.errors.length}
              </div>
              {importResult.errors.length > 0 && (
                <ul className="text-xs text-[var(--status-danger)] list-disc pl-4 space-y-0.5 max-h-32 overflow-auto">
                  {importResult.errors.map((err, i) => (
                    <li key={i}>{err}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </section>

        <aside className="lg:col-span-5 ms-card p-6 space-y-4">
          <h2 className="text-base font-semibold text-[var(--text-primary)]">
            {lang === 'ru' ? 'Расписание авто-копий' : 'Auto-Backup Schedule'}
          </h2>
          <div className="space-y-1.5">
            <label className="text-xs text-[var(--text-secondary)] block">
              {tr(lang, 'scheduleLabel')}
            </label>
            <select
              value={settings.backupIntervalHours}
              onChange={(e) => onUpdateInterval(Number(e.target.value))}
              className="ms-select text-sm"
            >
              <option value={6}>6 {lang === 'ru' ? 'часов' : 'hours'}</option>
              <option value={12}>12 {lang === 'ru' ? 'часов' : 'hours'}</option>
              <option value={24}>24 {lang === 'ru' ? 'часа (рекомендуется)' : 'hours (recommended)'}</option>
              <option value={168}>168 {lang === 'ru' ? 'часов (раз в неделю)' : 'hours (weekly)'}</option>
            </select>
          </div>
          <div className="text-xs text-[var(--text-muted)]">
            {lang === 'ru'
              ? 'Копии сохраняются в локальный каталог data/backups/ с автоматической проверкой контрольной суммы.'
              : 'Backups are stored locally in data/backups/ with automatic checksum verification.'}
          </div>
        </aside>
      </div>
      )}

      {/* Existing Snapshots List */}
      <section className="ms-card divide-y divide-[var(--border-hairline)]">
        {backups.map((bk) => (
          <div
            key={bk.id}
            className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
          >
            <div className="space-y-0.5">
              <div className="text-sm font-semibold text-[var(--text-primary)] flex items-center gap-2">
                <Icon name={bk.kind === 'bundle' ? 'usb' : 'backup'} size={15} className="text-[var(--accent)]" />
                <span>{bk.id}</span>
                <span className="text-xs font-normal text-[var(--text-muted)]">
                  · {bk.kind === 'bundle' ? '.dpp-bundle' : lang === 'ru' ? 'Копия базы данных' : 'Database snapshot'}
                </span>
              </div>
              <div className="text-xs text-[var(--text-muted)] tabular-nums">
                {localDateTime(bk.createdAt)} · {bk.size} · {bk.eventsCount}{' '}
                {lang === 'ru' ? 'событий' : 'events'} ·{' '}
                {bk.encrypted ? 'AES-256-GCM' : lang === 'ru' ? 'Без шифрования' : 'Plain'}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              {bk.verified && (
                <span className="text-xs font-medium text-[var(--status-ok)]">
                  {lang === 'ru' ? 'Проверен' : 'Verified'}
                </span>
              )}
              {!childProfile && (
                <button
                  type="button"
                  onClick={() => setRestoreId(bk.id)}
                  className="ms-btn-secondary text-xs py-1.5 px-3"
                >
                  {lang === 'ru' ? 'Восстановить' : 'Restore'}
                </button>
              )}
              {!childProfile && restoreId === bk.id && (
                <ChatConfirmDialog
                  title={lang === 'ru' ? 'Восстановить данные из копии?' : 'Restore data from this backup?'}
                  text={
                    lang === 'ru'
                      ? 'Данные на этом устройстве будут заменены содержимым копии: заметки, задачи, чаты, список файлов, настройки сети и ключи устройства станут такими, какими были на момент копии. Всё, что появилось после неё, пропадёт. Сами файлы на диске и список копий останутся, страница перезагрузится.'
                      : 'Data on this device will be replaced by the contents of the backup: notes, tasks, chats, file list, network settings and device keys will be as they were when the backup was made. Anything added since then will be lost. Files on disk and the backup list stay; the page will reload.'
                  }
                  choices={[
                    {
                      id: 'restore',
                      label: restoreBusy
                        ? lang === 'ru'
                          ? 'Восстановление…'
                          : 'Restoring…'
                        : lang === 'ru'
                          ? 'Восстановить'
                          : 'Restore',
                      danger: true,
                      onSelect: () => doRestore(bk),
                    },
                  ]}
                  cancelLabel={lang === 'ru' ? 'Отмена' : 'Cancel'}
                  onCancel={() => {
                    if (!restoreBusy) setRestoreId(null);
                  }}
                  testId="backup-restore-dialog"
                />
              )}
            </div>
          </div>
        ))}
      </section>
    </div>
  );
};
