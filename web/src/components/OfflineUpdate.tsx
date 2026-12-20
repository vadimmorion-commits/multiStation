import React, { useState } from 'react';
import { nodeApi, Lang } from '../api';

type Kind = 'asset' | 'manifest' | 'signature';

/** Определяет роль файла по имени: подпись, манифест или сама программа. */
function kindOf(name: string): Kind | null {
  const n = name.toLowerCase();
  if (n.endsWith('.sig.json')) return 'signature';
  if (n.endsWith('.json')) return 'manifest';
  if (n.endsWith('.exe')) return 'asset';
  return null;
}

async function stage(kind: Kind, file: File): Promise<void> {
  const res = await fetch(`/api/update/stage?kind=${kind}`, { method: 'POST', body: file });
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error((data && data.error) || `HTTP ${res.status}`);
}

/** Установка обновления из файла: без интернета, подлинность определяет только подпись владельца. */
export const OfflineUpdate: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [busy, setBusy] = useState(false);
  const [verified, setVerified] = useState<{ version: string } | null>(null);
  const [error, setError] = useState('');
  const [names, setNames] = useState<string[]>([]);

  const pick = async (files: FileList | null) => {
    setVerified(null);
    setError('');
    if (!files || files.length === 0) return;
    const list = Array.from(files);
    const byKind = new Map<Kind, File>();
    for (const f of list) {
      const k = kindOf(f.name);
      if (k) byKind.set(k, f);
    }
    setNames(list.map((f) => f.name));
    if (byKind.size < 3) {
      setError(ru ? 'Нужны три файла: dpp-windows-x64.exe, release-manifest.json и release-manifest.sig.json.' : 'Three files are required: the .exe, release-manifest.json and release-manifest.sig.json.');
      return;
    }
    setBusy(true);
    try {
      await nodeApi('/api/update/staged', 'DELETE');
      for (const [k, f] of byKind) await stage(k, f);
      const r = await nodeApi('/api/update/verify-staged', 'POST', {});
      setVerified({ version: r.version });
    } catch (e: any) {
      setError(String(e.message || e));
    } finally {
      setBusy(false);
    }
  };

  const install = async () => {
    setBusy(true);
    try {
      await nodeApi('/api/update/install-staged', 'POST', {});
      onNotify(ru ? 'Обновление устанавливается, приложение перезапустится' : 'Installing, the app will restart');
    } catch (e: any) {
      setError(String(e.message || e));
      setBusy(false);
    }
  };

  return (
    <div className="space-y-2 border-t border-[var(--border)] pt-4" data-testid="offline-update">
      <h3 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Обновление из файла (без интернета)' : 'Update from files (offline)'}</h3>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Выберите сразу три файла релиза: программу, манифест и подпись. Их можно принести на флешке или получить в мессенджере. Установится только релиз с подписью владельца и более новой версии.'
          : 'Select the three release files together: the program, the manifest and the signature. Only a release signed by the owner and newer than the installed one is accepted.'}
      </p>
      <input type="file" multiple accept=".exe,.json" onChange={(e) => pick(e.target.files)} aria-label="update-files" className="text-xs text-[var(--text-primary)]" disabled={busy} />
      {names.length > 0 && <div className="text-[11px] text-[var(--text-secondary)]">{names.join(', ')}</div>}
      {verified && (
        <div className="space-y-2">
          <div className="text-xs text-emerald-400" data-testid="update-verified">
            {ru ? `Подпись верна. Версия ${verified.version} готова к установке.` : `Signature valid. Version ${verified.version} is ready.`}
          </div>
          <button type="button" className="ms-btn-primary text-xs" onClick={install} disabled={busy}>
            {ru ? 'Установить и перезапустить' : 'Install and restart'}
          </button>
        </div>
      )}
      {error && <div role="alert" className="text-xs text-red-400" data-testid="update-error">{error}</div>}
    </div>
  );
};
