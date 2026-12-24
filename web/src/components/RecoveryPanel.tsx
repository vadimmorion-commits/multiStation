import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';
import { notifyError } from '../lib/notify';
import { techDetailsOn } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';
import { ChatConfirmDialog } from './ChatConfirmDialog';
import { useDeviceRole } from '../lib/deviceRole';

/** Диагностика базы, ремонт на месте и мастер переноса на другой ПК. */
export const RecoveryPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  /** Ремонт из копии и перенос на другой ПК узел разрешает только взрослому. */
  const childProfile = useDeviceRole().child;
  const [diag, setDiag] = useState<any>(null);
  const [guide, setGuide] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  const [confirmRepair, setConfirmRepair] = useState(false);

  const check = useCallback(() => {
    // Проверка при открытии экрана идёт молча: если узел недоступен, панель просто остаётся пустой.
    nodeApi('/api/backups/diagnostics').then(setDiag).catch(() => {});
  }, []);
  useEffect(check, [check]);

  const run = (p: Promise<any>, ok: (r: any) => string, after?: (r: any) => void) => {
    setBusy(true);
    p.then((r) => {
      onNotify(ok(r));
      after?.(r);
      check();
    })
      .catch((e) => notifyError(e, 'restore'))
      .finally(() => setBusy(false));
  };

  return (
    <section className="ms-card p-6 space-y-4" data-testid="recovery-panel">
      <h2 className="text-base font-semibold text-[var(--text-primary)]">
        {ru ? 'Здоровье данных и перенос' : 'Data health & transfer'}
      </h2>
      {diag && (
        <div className="text-xs text-[var(--text-secondary)] space-y-1">
          <div>
            {ru ? 'База: ' : 'Database: '}
            <b className={diag.healthy ? 'text-[var(--status-ok)]' : 'text-[var(--status-warn)]'}>
              {diag.healthy ? (ru ? 'в порядке' : 'healthy') : ru ? 'нужна проверка' : 'needs a check'}
            </b>
            {' · '}
            {ru ? `сообщений: ${diag.messages}, файлов: ${diag.files}, копий: ${diag.backups}` : `messages: ${diag.messages}, files: ${diag.files}, backups: ${diag.backups}`}
          </div>
          {!diag.healthy && (
            <SoftNotice kind="warn">
              {childProfile
                ? ru
                  ? 'Нашли неполадки в базе. Покажите это взрослому: он восстановит данные из копии.'
                  : 'We found problems in the database. Show this to an adult: they can restore the data from a backup.'
                : ru
                ? 'Нашли неполадки в базе. Нажмите «Восстановить из копии» — данные вернутся из последней проверенной копии.'
                : 'We found problems in the database. Press "Repair from backup" to restore from the latest verified copy.'}
              {techDetailsOn() && (diag.issues || []).length > 0 && (
                <span className="block mt-1 font-mono text-[11px] text-[var(--text-muted)]">{(diag.issues || []).join('; ')}</span>
              )}
            </SoftNotice>
          )}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" className="ms-btn-secondary text-xs" disabled={busy} onClick={check}>
          {ru ? 'Проверить базу' : 'Check database'}
        </button>
        {!childProfile && <>
        <button
          type="button"
          className="ms-btn-secondary text-xs"
          disabled={busy || !diag || diag.healthy}
          data-testid="recovery-repair"
          onClick={() => setConfirmRepair(true)}
        >
          {ru ? 'Восстановить из копии' : 'Repair from backup'}
        </button>
        <button
          type="button"
          className="ms-btn-primary text-xs"
          disabled={busy}
          onClick={() => run(nodeApi('/api/transfer/guide', 'POST', {}), () => (ru ? 'Копия для переноса создана и проверена' : 'Transfer backup created'), setGuide)}
        >
          {ru ? 'Перенести на другой ПК' : 'Move to another PC'}
        </button>
        </>}
      </div>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Если база повреждена и копий нет, но другие устройства семьи доступны, новый узел подключается к сети и получает журнал событий с них автоматически.'
          : 'If the database is damaged and there are no backups, a fresh node rejoins the network and receives the event log from your other devices.'}
      </p>
      {guide && (
        <ol className="text-xs text-[var(--text-secondary)] list-decimal ps-5 space-y-1" data-testid="transfer-steps">
          {guide.steps.map((s: string) => (
            <li key={s}>{guide.notes[s]}</li>
          ))}
          <li className="font-mono break-all">{guide.backup_id}</li>
        </ol>
      )}
      {confirmRepair && (
        <ChatConfirmDialog
          testId="recovery-repair-dialog"
          title={ru ? 'Восстановить базу из копии?' : 'Restore the database from a backup?'}
          text={
            ru
              ? 'Текущая база на этом устройстве будет заменена последней проверенной копией. Сообщения и файлы, появившиеся после создания копии, здесь пропадут; часть из них может вернуться с других устройств семьи при синхронизации. Отменить это действие нельзя.'
              : 'The current database on this device will be replaced by the latest verified backup. Messages and files added after the backup was made will disappear here; some may come back from your other family devices at the next sync. This cannot be undone.'
          }
          choices={[
            {
              id: 'repair-confirm',
              label: ru ? 'Да, восстановить из копии' : 'Yes, restore from backup',
              danger: true,
              onSelect: () => {
                setConfirmRepair(false);
                run(nodeApi('/api/backups/repair', 'POST', {}), (r) =>
                  r.repaired ? (ru ? 'База восстановлена из копии' : 'Restored') : ru ? 'Ремонт не нужен' : 'No repair needed'
                );
              },
            },
          ]}
          cancelLabel={ru ? 'Отмена' : 'Cancel'}
          onCancel={() => setConfirmRepair(false)}
        />
      )}
    </section>
  );
};
