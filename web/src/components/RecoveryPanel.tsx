import React, { useCallback, useEffect, useState } from 'react';
import { nodeApi, Lang } from '../api';

/** Диагностика базы, ремонт на месте и мастер переноса на другой ПК. */
export const RecoveryPanel: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [diag, setDiag] = useState<any>(null);
  const [guide, setGuide] = useState<any>(null);
  const [busy, setBusy] = useState(false);

  const check = useCallback(() => {
    nodeApi('/api/backups/diagnostics').then(setDiag).catch((e) => onNotify(String(e.message || e)));
  }, [onNotify]);
  useEffect(check, [check]);

  const run = (p: Promise<any>, ok: (r: any) => string, after?: (r: any) => void) => {
    setBusy(true);
    p.then((r) => {
      onNotify(ok(r));
      after?.(r);
      check();
    })
      .catch((e) => onNotify(String(e.message || e)))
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
            <b className={diag.healthy ? 'text-[var(--status-ok,#22c55e)]' : 'text-red-400'}>
              {diag.healthy ? (ru ? 'в порядке' : 'healthy') : ru ? 'повреждена' : 'damaged'}
            </b>
            {' · '}
            {ru ? `сообщений: ${diag.messages}, файлов: ${diag.files}, копий: ${diag.backups}` : `messages: ${diag.messages}, files: ${diag.files}, backups: ${diag.backups}`}
          </div>
          {(diag.issues || []).map((i: string) => (
            <div key={i} className="text-red-400">{i}</div>
          ))}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" className="ms-btn-secondary text-xs" disabled={busy} onClick={check}>
          {ru ? 'Проверить базу' : 'Check database'}
        </button>
        <button
          type="button"
          className="ms-btn-secondary text-xs"
          disabled={busy || !diag || diag.healthy}
          onClick={() =>
            window.confirm(ru ? 'Восстановить базу из последней проверенной копии?' : 'Restore from the latest verified backup?') &&
            run(nodeApi('/api/backups/repair', 'POST', {}), (r) => (r.repaired ? (ru ? 'База восстановлена из копии' : 'Restored') : ru ? 'Ремонт не нужен' : 'No repair needed'))
          }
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
    </section>
  );
};
