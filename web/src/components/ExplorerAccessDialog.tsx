// Кому что открыто на этом устройстве: свои устройства получают всё, остальные — только открытые папки.
import React, { useEffect, useState } from 'react';
import * as ex from '../lib/explorer';
import { useModal } from '../lib/useModal';
import { askProof } from './ProofDialog';
import { Icon } from './Icons';

interface Props {
  ru: boolean;
  /** Папка из панели этого компьютера, которую можно открыть. */
  folder: { root: string; parts: string[]; label: string } | null;
  onClose: () => void;
  onNotify: (message: string) => void;
}

interface Draft extends ex.ShareChange {
  key: string;
  label: string;
  path: string;
  available: boolean;
}

export const ExplorerAccessDialog: React.FC<Props> = ({ ru, folder, onClose, onNotify }) => {
  const t = (r: string, e: string) => (ru ? r : e);
  const title = t('Доступ к этому устройству по сети', 'Network access to this device');
  const modal = useModal(onClose, title);
  const [devices, setDevices] = useState<ex.AccessDevice[] | null>(null);
  const [shares, setShares] = useState<Draft[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  // Весь компьютер открывается только после отдельного «да»: одной галочки для этого мало.
  const [asking, setAsking] = useState('');

  useEffect(() => {
    ex.fetchAccess()
      .then((a) => {
        setDevices(a.devices);
        setShares(a.shares.map((s) => ({ ...s, key: s.id, label: s.name })));
      })
      .catch((e) => setError(ex.errorText(e, ru)));
  }, [ru]);

  const change = (key: string, patch: Partial<Draft>) =>
    setShares((list) => list.map((s) => (s.key === key ? { ...s, ...patch } : s)));

  const add = () => {
    if (!folder) return;
    setShares((list) => [
      ...list,
      {
        key: `new-${list.length}-${folder.label}`,
        label: folder.parts[folder.parts.length - 1] ?? folder.label,
        path: folder.label,
        place: { root: folder.root, parts: folder.parts },
        everyone: false,
        devices: [],
        write: false,
        available: true,
      },
    ]);
  };

  const save = async () => {
    if (!devices) return;
    setError('');
    const proof = await askProof();
    if (!proof) return;
    setBusy(true);
    try {
      await ex.saveAccess({
        own: devices.filter((d) => d.own).map((d) => d.device_id),
        shares: shares.map((s) => ({
          id: s.id,
          place: s.id ? undefined : s.place,
          everyone: s.everyone,
          devices: s.devices,
          write: s.write,
        })),
        ...proof,
      });
      onNotify(t('Доступ сохранён', 'Access saved'));
      onClose();
    } catch (e) {
      setError(ex.errorText(e, ru));
    } finally {
      setBusy(false);
    }
  };

  const others = devices?.filter((d) => !d.child) ?? [];

  return (
    <div {...modal} data-testid="explorer-access" className="fixed inset-0 z-50 bg-black/65 backdrop-blur-sm flex items-end sm:items-center justify-center p-2 sm:p-4 outline-none">
      <div className="ms-card ms-card-rise w-full max-w-xl max-h-[92dvh] overflow-y-auto p-4 sm:p-5 space-y-5 shadow-2xl">
        <div className="flex items-start justify-between gap-3">
          <div>
            <h3 className="text-base sm:text-lg font-semibold text-[var(--text-primary)]">{title}</h3>
            <p className="text-[13px] text-[var(--text-secondary)]">
              {t('По умолчанию открывайте только выбранные папки — полный доступ нужен только вашим устройствам.', 'Share selected folders by default — full access is only for your own devices.')}
            </p>
          </div>
          <button type="button" onClick={onClose} aria-label={t('Закрыть окно', 'Close window')} className="min-w-[44px] min-h-[44px] sm:min-w-[36px] sm:min-h-[36px] rounded-xl flex items-center justify-center text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] cursor-pointer shrink-0">
            <Icon name="x" size={18} />
          </button>
        </div>
        {!devices && !error && <p className="text-xs text-[var(--text-muted)]">{t('Загрузка…', 'Loading…')}</p>}
        {devices && (
          <>
            <section className="space-y-2">
              <div className="flex items-center justify-between gap-2">
                <h4 className="text-sm font-semibold text-[var(--text-primary)]">{t('Только выбранные папки', 'Selected folders only')}</h4>
                <span className="px-2 py-0.5 rounded-full text-[11px] font-semibold bg-[var(--accent-soft)] text-[var(--accent)]">{t('Рекомендуется', 'Recommended')}</span>
              </div>
              <p className="text-[11px] text-[var(--text-muted)]">
                {t(
                  'Устройства без полного доступа видят только эти папки. Заменять и удалять в них они не могут.',
                  'Devices without full access see only these folders. They cannot replace or delete there.',
                )}
              </p>
              {shares.length === 0 && <p className="text-xs text-[var(--text-secondary)]">{t('Ничего не открыто.', 'Nothing is opened.')}</p>}
              {shares.map((s) => (
                <div key={s.key} data-testid="explorer-share" className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-3.5 space-y-2.5">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="text-sm font-semibold text-[var(--text-primary)] break-words flex items-center gap-2">
                        <Icon name="folder" size={16} className="text-[var(--status-warn)] shrink-0" />
                        <span>{s.label}</span>
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)] break-all">{s.path}</div>
                      {!s.available && <div className="text-[11px] text-[var(--status-warn)]">{t('Папки больше нет или она закрыта', 'The folder is gone or closed')}</div>}
                    </div>
                    <button type="button" className="ms-btn-secondary min-h-[40px] sm:min-h-[34px] text-xs shrink-0 !text-[var(--status-danger)]" onClick={() => setShares((list) => list.filter((x) => x.key !== s.key))}>
                      {t('Отозвать', 'Revoke')}
                    </button>
                  </div>
                  <label className="flex items-center gap-2.5 text-[13px] min-h-[36px] cursor-pointer">
                    <input type="checkbox" data-testid="explorer-share-everyone" checked={s.everyone} onChange={(e) => change(s.key, { everyone: e.target.checked })} />
                    {t('Всем взрослым устройствам семьи', 'All adult family devices')}
                  </label>
                  {!s.everyone && (
                    <div className="flex flex-wrap gap-x-4 gap-y-1">
                      {others.map((d) => (
                        <label key={d.device_id} className={`min-h-[40px] px-3 rounded-xl border text-[13px] font-medium cursor-pointer inline-flex items-center gap-2 ${s.devices.includes(d.device_id) ? 'border-[var(--accent)] bg-[var(--accent-soft)]' : 'border-[var(--border-hairline)] text-[var(--text-secondary)]'}`}>
                          <input
                            type="checkbox"
                            checked={s.devices.includes(d.device_id)}
                            onChange={(e) =>
                              change(s.key, {
                                devices: e.target.checked ? [...s.devices, d.device_id] : s.devices.filter((id) => id !== d.device_id),
                              })
                            }
                          />
                          {d.name}
                        </label>
                      ))}
                    </div>
                  )}
                  <label className="flex items-center gap-2.5 text-[13px] min-h-[36px] cursor-pointer">
                    <input type="checkbox" data-testid="explorer-share-write" checked={s.write} onChange={(e) => change(s.key, { write: e.target.checked })} />
                    {t('Можно добавлять сюда файлы', 'They may add files here')}
                  </label>
                </div>
              ))}
              <button type="button" data-testid="explorer-share-add" className="ms-btn-secondary text-xs" disabled={!folder || shares.some((s) => !s.id && s.path === folder.label)} onClick={add}>
                {folder ? t(`Открыть папку «${folder.parts[folder.parts.length - 1] ?? folder.label}»`, `Open folder “${folder.parts[folder.parts.length - 1] ?? folder.label}”`) : t('Открыть папку', 'Open a folder')}
              </button>
              {!folder && (
                <p className="text-[11px] text-[var(--text-muted)]">
                  {t('Чтобы открыть папку, отметьте её галочкой в панели этого устройства и вернитесь сюда.', 'To open a folder, tick it in a panel of this device and come back.')}
                </p>
              )}
            </section>

            <section className="space-y-2">
              <h4 className="text-sm font-semibold text-[var(--text-primary)] pt-3 border-t border-[var(--border-hairline)]">{t('Весь компьютер — только своим устройствам', 'The whole computer — your own devices only')}</h4>
              <p className="text-[11px] text-[var(--text-muted)]">
                {t(
                  'Отмеченное устройство видит все диски этого устройства, кроме системных папок (на телефоне — только «Фото», «Камера», «Документы», «Загрузки»), и может добавлять, заменять и удалять в корзину. Отмечайте только свои.',
                  'A checked device sees all drives of this device except system folders (on a phone only Photos, Camera, Documents, Downloads) and can add, replace and move to the recycle bin. Check only your own devices.',
                )}
              </p>
              {devices.length === 0 && <p className="text-xs text-[var(--text-secondary)]">{t('Других устройств в семье пока нет.', 'No other devices in the family yet.')}</p>}
              {devices.map((d) => (
                <React.Fragment key={d.device_id}>
                <label className="flex items-center gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3.5 py-2.5 min-h-[48px] text-sm text-[var(--text-primary)] cursor-pointer">
                  <input
                    type="checkbox"
                    data-testid={`explorer-own-${d.device_id}`}
                    checked={d.own || asking === d.device_id}
                    disabled={d.child}
                    onChange={(e) => {
                      setAsking(e.target.checked ? d.device_id : '');
                      if (!e.target.checked) setDevices(devices.map((x) => (x.device_id === d.device_id ? { ...x, own: false } : x)));
                    }}
                  />
                  <span className="min-w-0 break-words">{d.name}</span>
                  {d.own && <span className="text-[11px] text-[var(--status-warn)]">{t('увидит все диски', 'will see all drives')}</span>}
                  {d.child && <span className="text-[11px] text-[var(--text-muted)]">{t('детское — доступа нет', 'child device — no access')}</span>}
                </label>
                {asking === d.device_id && (
                  <div data-testid="explorer-own-ask" className="rounded-xl border border-[var(--status-warn)] bg-[var(--status-warn)]/10 p-3.5 space-y-3 text-[13px]">
                    <p>{t(`«${d.name}» получит весь этот компьютер: все диски, с правом добавлять, заменять и удалять в корзину. Нужна только одна папка — нажмите «Нет» и откройте её в разделе выше.`, `“${d.name}” will get this whole computer: all drives, with adding, replacing and deleting. If you need one folder only, choose “No” and open it above.`)}</p>
                    <div className="flex gap-2">
                      <button type="button" data-testid="explorer-own-confirm" className="ms-btn-secondary text-xs" onClick={() => { setDevices(devices.map((x) => (x.device_id === d.device_id ? { ...x, own: true } : x))); setAsking(''); }}>
                        {t('Да, весь компьютер', 'Yes, the whole computer')}
                      </button>
                      <button type="button" className="ms-btn-primary text-xs" onClick={() => setAsking('')}>
                        {t('Нет', 'No')}
                      </button>
                    </div>
                  </div>
                )}
                </React.Fragment>
              ))}
            </section>
          </>
        )}
        {error && <p role="alert" className="text-xs text-[var(--status-danger)]">{error}</p>}
        <div className="flex gap-2 justify-end">
          <button type="button" data-autofocus className="ms-btn-secondary text-xs" onClick={onClose}>
            {t('Отмена', 'Cancel')}
          </button>
          <button type="button" data-testid="explorer-access-save" className="ms-btn-primary text-xs" disabled={!devices || busy} onClick={() => void save()}>
            {t('Сохранить', 'Save')}
          </button>
        </div>
      </div>
    </div>
  );
};
