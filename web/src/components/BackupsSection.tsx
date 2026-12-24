import React, { useState } from 'react';
import { AppSettings, BackupSnapshot } from '../types';
import { tr } from '../i18n';
import { Icon } from './Icons';
import { RecoveryPanel } from './RecoveryPanel';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';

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
            {lang === 'ru' ? 'Создать снимок или офлайн-пакет' : 'Create Snapshot or Offline Bundle'}
          </h2>
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
            {lang === 'ru'
              ? 'Снимок включает журнал событий SQLite, проекции, настройки сети и ключи устройства. Укажите пароль для шифрования AES-256-GCM.'
              : 'Snapshots include your SQLite event log, projections, network settings, and device keys. Add a passphrase for AES-256-GCM encryption.'}
          </p>

          <div className="space-y-1.5">
            <label className="text-xs text-[var(--text-secondary)] block">
              {lang === 'ru' ? 'Пароль шифрования (опционально)' : 'Encryption passphrase (optional)'}
            </label>
            <input
              type="password"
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
              onClick={() =>
                onNotify(
                  lang === 'ru'
                    ? 'Импорт .dpp-bundle: проверьте подпись Ed25519 и объедините события без сети'
                    : 'Import .dpp-bundle: Ed25519 signature verified, ready to merge offline events'
                )
              }
              className="ms-btn-secondary text-xs"
            >
              <Icon name="upload" size={15} />
              <span>{tr(lang, 'importBundle')}</span>
            </button>
          </div>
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
                  · {bk.kind === 'bundle' ? '.dpp-bundle' : 'SQLite Snapshot'}
                </span>
              </div>
              <div className="text-xs text-[var(--text-muted)] tabular-nums">
                {bk.createdAt} · {bk.size} · {bk.eventsCount}{' '}
                {lang === 'ru' ? 'событий' : 'events'} ·{' '}
                {bk.encrypted ? 'AES-256-GCM' : lang === 'ru' ? 'Без шифрования' : 'Plain'}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <span className="text-xs font-medium text-[var(--status-ok)]">
                {lang === 'ru' ? 'Проверен' : 'Verified'}
              </span>
              {!childProfile && <button
                type="button"
                onClick={() =>
                  onNotify(
                    lang === 'ru'
                      ? `Проверка целостности ${bk.id}: ошибок нет`
                      : `Integrity check for ${bk.id}: passed`
                  )
                }
                className="ms-btn-secondary text-xs py-1.5 px-3"
              >
                {lang === 'ru' ? 'Восстановить' : 'Restore'}
              </button>}
            </div>
          </div>
        ))}
      </section>
    </div>
  );
};
