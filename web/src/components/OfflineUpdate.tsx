import React, { useEffect, useState } from 'react';
import { nodeApi, stageUpdateFile, ApiError, Lang } from '../api';
import { errorText, techDetailsOn } from '../lib/humanError';
import { notifyError } from '../lib/notify';
import { SoftNotice } from './SoftNotice';
import { FilePick } from './FilePick';

type Kind = 'asset' | 'manifest' | 'signature';

/** Определяет роль файла по имени: подпись, манифест или сама программа. */
function kindOf(name: string): Kind | null {
  const n = name.toLowerCase();
  if (n.endsWith('.sig.json')) return 'signature';
  if (n.endsWith('.json')) return 'manifest';
  if (n.endsWith('.exe') || n.endsWith('.apk')) return 'asset';
  return null;
}

const stage = (kind: Kind, file: File): Promise<void> => stageUpdateFile(kind, file);

/** Понятная причина отказа обновления вместо английского текста сервера (код и текст видны только с техническими подробностями). */
export function updateError(e: unknown, ru: boolean, ctx: 'update' | 'install' = 'update'): string {
  const raw = e instanceof ApiError ? e.serverText : '';
  let text: string | null = null;
  if (e instanceof ApiError && e.code === 'installer_required') {
    text = ru
      ? 'Программа установлена в Program Files: для обновления принесите установщик MultiStation-Setup-<версия>.exe (вместо файла программы), манифест и подпись.'
      : 'The program is installed in Program Files: bring the installer MultiStation-Setup-<version>.exe (instead of the program file), the manifest and the signature.';
  } else if (/not newer/i.test(raw)) {
    text = ru ? 'Эта версия не новее установленной: обновление не нужно.' : 'This version is not newer than the installed one: no update needed.';
  } else if (/not match|mismatch|hash|sha-?256|signature|signed|подпис/i.test(raw)) {
    text = ru
      ? 'Файлы обновления не прошли проверку подлинности. Получите их заново из надёжного источника.'
      : 'The update files failed the authenticity check. Get them again from a trusted source.';
  } else if (e instanceof ApiError && e.status === 400 && /https?|url|mirror|адрес|зеркал/i.test(raw)) {
    text = ru ? 'Адрес зеркала должен начинаться с http:// или https://' : 'A mirror address must start with http:// or https://';
  }
  if (!text) return errorText(e, ctx);
  return techDetailsOn() && raw ? `${text} (${raw})` : text;
}

/** Установка обновления из файла: без интернета, подлинность определяет только подпись владельца. */
export const OfflineUpdate: React.FC<{ lang: Lang; onNotify: (m: string) => void }> = ({ lang, onNotify }) => {
  const ru = lang === 'ru';
  const [busy, setBusy] = useState(false);
  const [verified, setVerified] = useState<{ version: string } | null>(null);
  const [error, setError] = useState('');
  const [names, setNames] = useState<string[]>([]);
  const [offers, setOffers] = useState<any[] | null>(null);
  const [share, setShare] = useState<{ family: boolean; contacts: boolean } | null>(null);
  const [mirrorText, setMirrorText] = useState('');
  const [manifestMirrors, setManifestMirrors] = useState<string[]>([]);
  const [probe, setProbe] = useState<any | null>(null);
  const [rel, setRel] = useState<any | null>(null);
  const [carry, setCarry] = useState<any | null>(null);

  useEffect(() => {
    nodeApi('/api/update/carry').then(setCarry).catch(() => {});
  }, []);

  const carryAction = async (method: 'POST' | 'DELETE') => {
    setBusy(true);
    setError('');
    try {
      setCarry(await nodeApi(method === 'POST' ? '/api/update/carry/fetch' : '/api/update/carry', method, method === 'POST' ? {} : undefined));
    } catch (e: any) {
      setError(
        e instanceof ApiError && e.status === 404
          ? ru ? 'Подписанной версии для других устройств не найдено: нужен интернет или своё устройство с такой версией рядом.' : 'No signed release for the other devices was found: you need the internet or your own device with it nearby.'
          : updateError(e, ru)
      );
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    nodeApi('/api/update/status').then(setRel).catch(() => {});
  }, []);

  const refreshStatus = async () => {
    setBusy(true);
    setError('');
    try {
      setRel(await nodeApi('/api/update/status/refresh', 'POST', {}));
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    nodeApi('/api/update/mirrors')
      .then((r) => {
        setMirrorText((r.custom || []).join('\n'));
        setManifestMirrors(r.from_manifest || []);
      })
      .catch(() => {});
  }, []);

  const saveMirrors = () => {
    setError('');
    const custom = mirrorText.split('\n').map((x) => x.trim()).filter(Boolean);
    return nodeApi('/api/update/mirrors', 'PUT', { custom })
      .then((r) => {
        setMirrorText((r.custom || []).join('\n'));
        onNotify(ru ? 'Список зеркал сохранён' : 'Mirror list saved');
      })
      .catch((e) => setError(updateError(e, ru)));
  };

  const checkMirrors = async () => {
    setVerified(null);
    setError('');
    setBusy(true);
    try {
      setProbe(await nodeApi('/api/update/mirrors/check', 'POST', {}));
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

  const fetchMirror = async (source: string) => {
    setBusy(true);
    setError('');
    try {
      const r = await nodeApi('/api/update/mirrors/fetch', 'POST', { source });
      setVerified({ version: r.version });
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    nodeApi('/api/update/share-settings').then(setShare).catch(() => {});
  }, []);

  const saveShare = (patch: Partial<{ family: boolean; contacts: boolean }>) =>
    nodeApi('/api/update/share-settings', 'PUT', patch).then(setShare).catch((e) => notifyError(e, 'save'));

  const findPeers = async () => {
    setVerified(null);
    setError('');
    setBusy(true);
    try {
      const r = await nodeApi('/api/update/peers/check', 'POST', {});
      setOffers(r.offers || []);
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

  const fetchFrom = async (o: any) => {
    setBusy(true);
    setError('');
    try {
      const r = await nodeApi('/api/update/peers/fetch', 'POST', { kind: o.kind, id: o.id });
      setVerified({ version: r.version });
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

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
      setError(ru ? 'Нужны три файла: программа (dpp-windows-x64.exe, MultiStation-Setup-….exe или MultiStation-…-android.apk), release-manifest.json и release-manifest.sig.json.' : 'Three files are required: the program (dpp-windows-x64.exe, MultiStation-Setup-….exe or the .apk), release-manifest.json and release-manifest.sig.json.');
      return;
    }
    setBusy(true);
    try {
      await nodeApi('/api/update/staged', 'DELETE');
      for (const [k, f] of byKind) await stage(k, f);
      const r = await nodeApi('/api/update/verify-staged', 'POST', {});
      setVerified({ version: r.version });
    } catch (e: any) {
      setError(updateError(e, ru));
    } finally {
      setBusy(false);
    }
  };

  const install = async () => {
    setBusy(true);
    try {
      const r = await nodeApi('/api/update/install-staged', 'POST', {});
      if (r && r.installer) {
        onNotify(
          ru
            ? 'Запущен установщик: подтвердите запрос Windows. Когда начнётся установка, приложение закроется'
            : 'The installer started: confirm the Windows prompt. The app closes when the installation starts'
        );
        setBusy(false);
        return;
      }
      onNotify(ru ? 'Обновление устанавливается, приложение перезапустится' : 'Installing, the app will restart');
    } catch (e: any) {
      setError(updateError(e, ru));
      setBusy(false);
    }
  };

  return (
    <div className="space-y-2 border-t border-[var(--border-hairline)] pt-4" data-testid="offline-update">
      <h3 className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Обновление из файла (без интернета)' : 'Update from files (offline)'}</h3>
      <p className="text-xs text-[var(--text-secondary)]">
        {ru
          ? 'Выберите сразу три файла релиза: программу, манифест и подпись. Если программа установлена в Program Files, вместо файла программы нужен установщик MultiStation-Setup-<версия>.exe. Их можно принести на флешке или получить в мессенджере. Установится только релиз с подписью владельца и более новой версии.'
          : 'Select the three release files together: the program, the manifest and the signature. If the program is installed in Program Files, bring the installer MultiStation-Setup-<version>.exe instead of the program file. Only a release signed by the owner and newer than the installed one is accepted.'}
      </p>
      <div className="space-y-1">
        <button type="button" className="ms-btn-primary text-xs" onClick={findPeers} disabled={busy}>
          {ru ? 'Найти обновление у моих устройств и контактов' : 'Look for an update on my devices and contacts'}
        </button>
        {offers && offers.length === 0 && (
          <div className="text-xs text-[var(--text-secondary)]" data-testid="peer-offers-empty">
            {ru ? 'Более новой версии у других узлов не найдено.' : 'No newer version found on other nodes.'}
          </div>
        )}
        {offers && offers.map((o) => (
          <div key={`${o.kind}-${o.id}`} className="flex items-center gap-2 text-xs text-[var(--text-primary)]" data-testid="peer-offer">
            <span>{o.name}: v{o.version} ({o.kind === 'contact' ? (ru ? 'контакт' : 'contact') : (ru ? 'устройство семьи' : 'family device')})</span>
            <button type="button" className="ms-btn-primary text-xs" onClick={() => fetchFrom(o)} disabled={busy}>{ru ? 'Получить' : 'Get'}</button>
          </div>
        ))}
      </div>
      {carry && (
        <div className="space-y-1" data-testid="carry-update">
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" className="ms-btn-primary text-xs" onClick={() => carryAction('POST')} disabled={busy}>
              {carry.target === 'windows'
                ? ru ? 'Взять обновление для компьютеров' : 'Take an update for computers'
                : ru ? 'Взять обновление для телефонов' : 'Take an update for phones'}
            </button>
            {carry.have && (
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => carryAction('DELETE')} disabled={busy}>{ru ? 'Удалить' : 'Delete'}</button>
            )}
          </div>
          <div className="text-[11px] text-[var(--text-secondary)]" data-testid="carry-state">
            {carry.have
              ? ru
                ? `Лежит версия ${carry.have.version} (${Math.ceil(carry.have.size / 1048576)} МБ). Ваши ${carry.target === 'windows' ? 'компьютеры' : 'телефоны'} получат её по локальной сети кнопкой «Найти обновление у моих устройств».`
                : `Version ${carry.have.version} is stored (${Math.ceil(carry.have.size / 1048576)} MB). Your other devices get it over the local network with “Look for an update on my devices”.`
              : ru
                ? 'Возьмите, пока есть интернет: потом это устройство раздаст обновление своим по Wi-Fi.'
                : 'Take it while you have the internet: this device will then share it over Wi-Fi.'}
          </div>
        </div>
      )}
      <div className="space-y-1" data-testid="release-status">
        <div className="text-xs font-semibold text-[var(--text-primary)]">{ru ? 'Статус релизов' : 'Release status'}</div>
        {rel && (
          <div
            className={`text-xs ${rel.state === 'revoked' ? 'text-[var(--status-danger)] font-semibold rounded-lg bg-[var(--status-danger-soft)] px-3 py-2' : 'text-[var(--text-secondary)]'}`}
            data-state={rel.state}
            role={rel.state === 'revoked' ? 'alert' : undefined}
          >
            {rel.state === 'revoked' && (ru ? `Версия ${rel.current} отозвана владельцем: пользоваться ею небезопасно. Обновитесь как можно скорее.${rel.message ? ' Причина: ' + rel.message : ''}` : `Version ${rel.current} was revoked by its owner: it is not safe to keep using. Update as soon as possible.${rel.message ? ' Reason: ' + rel.message : ''}`)}
            {rel.state === 'ok' && (ru ? `Отзывов нет. Последняя версия: ${rel.latest}.` : `No revocations. Latest version: ${rel.latest}.`)}
            {rel.state === 'stale' && (ru ? `Статус устарел (последняя версия ${rel.latest}). Обновите проверку.` : `Status is out of date (latest ${rel.latest}). Check again.`)}
            {rel.state === 'unknown' && (ru ? 'Статус неизвестен: источники недоступны. Это не мешает работе программы.' : 'Status unknown: sources unreachable. The app keeps working.')}
          </div>
        )}
        <button type="button" className="ms-btn-primary text-xs" onClick={refreshStatus} disabled={busy}>{ru ? 'Проверить статус релизов' : 'Check release status'}</button>
      </div>
      <div className="space-y-2" data-testid="mirrors">
        <div className="text-xs font-semibold text-[var(--text-primary)]">{ru ? 'Зеркала обновлений' : 'Update mirrors'}</div>
        <p className="text-[11px] text-[var(--text-secondary)]">
          {ru
            ? 'Если GitHub недоступен, добавьте адрес зеркала (по одному в строке). Подлинность проверяется подписью, поэтому зеркалу доверять не нужно.'
            : 'If GitHub is blocked, add a mirror address (one per line). Authenticity is checked by the signature, so the mirror needs no trust.'}
        </p>
        <textarea value={mirrorText} onChange={(e) => setMirrorText(e.target.value)} rows={3} className="ms-input w-full text-xs font-mono" aria-label="mirror-list" placeholder="https://example.org/dpp" />
        {manifestMirrors.length > 0 && (
          <div className="text-[11px] text-[var(--text-secondary)]">{ru ? 'Из подписанного релиза: ' : 'From the signed release: '}{manifestMirrors.join(', ')}</div>
        )}
        <div className="flex flex-wrap gap-2">
          <button type="button" className="ms-btn-primary text-xs" onClick={saveMirrors} disabled={busy}>{ru ? 'Сохранить зеркала' : 'Save mirrors'}</button>
          <button type="button" className="ms-btn-primary text-xs" onClick={checkMirrors} disabled={busy}>{ru ? 'Проверить зеркала' : 'Check mirrors'}</button>
        </div>
        {probe && (
          <ul className="space-y-1 text-xs" data-testid="mirror-status">
            {probe.sources.length === 0 && <li className="text-[var(--text-secondary)]">{ru ? 'Источников нет' : 'No sources'}</li>}
            {probe.sources.map((p: any) => (
              <li key={p.source} className="flex flex-wrap items-center gap-2" data-status={p.status}>
                <span className="font-mono text-[var(--text-primary)]">{p.source}</span>
                <span className={p.status === 'ok' ? 'text-[var(--status-ok)]' : 'text-[var(--text-secondary)]'}>
                  {{ ok: ru ? `новая версия ${p.version}` : `new version ${p.version}`, not_newer: ru ? `версия ${p.version}, не новее` : `version ${p.version}, not newer`, unavailable: ru ? 'недоступно' : 'unavailable', invalid_signature: ru ? 'не прошло проверку подлинности' : 'failed the authenticity check' }[p.status as string] || p.status}
                </span>
                {p.status === 'ok' && (
                  <button type="button" className="ms-btn-primary text-xs" onClick={() => fetchMirror(p.source)} disabled={busy}>{ru ? 'Получить' : 'Get'}</button>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
      {share && (
        <div className="flex flex-wrap gap-4 text-xs text-[var(--text-primary)]">
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={share.family} onChange={(e) => saveShare({ family: e.target.checked })} aria-label="share-family" />
            {ru ? 'Раздавать обновления устройствам семьи' : 'Share updates with family devices'}
          </label>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={share.contacts} onChange={(e) => saveShare({ contacts: e.target.checked })} aria-label="share-contacts" />
            {ru ? 'Раздавать друзьям и соседям' : 'Share with friends and neighbours'}
          </label>
        </div>
      )}
      <FilePick lang={lang} multiple accept=".exe,.apk,.json" onPick={pick} aria-label="update-files" disabled={busy} />
      {names.length > 0 && <div className="text-[11px] text-[var(--text-secondary)]">{names.join(', ')}</div>}
      {verified && (
        <div className="space-y-2">
          <div className="text-xs text-[var(--status-ok)]" data-testid="update-verified">
            {ru ? `Подпись верна. Версия ${verified.version} готова к установке.` : `Signature valid. Version ${verified.version} is ready.`}
          </div>
          <button type="button" className="ms-btn-primary text-xs" onClick={install} disabled={busy}>
            {ru ? 'Установить и перезапустить' : 'Install and restart'}
          </button>
        </div>
      )}
      {error && <SoftNotice testId="update-error">{error}</SoftNotice>}
    </div>
  );
};
