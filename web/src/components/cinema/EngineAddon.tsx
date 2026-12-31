// Дополнение «Торрент-ТВ»: поставить TorrServer из программы. Сначала сказано, что это и чем грозит, скачивание — только
// после «Установить».
import React, { useEffect, useState } from 'react';
import { nodeApi } from '../../api';
import { Lang } from '../../types';
import { SoftNotice } from '../SoftNotice';
import { engineError } from './engine';

interface Addon {
  supported: boolean;
  installed: boolean;
  running: boolean;
  installing: boolean;
  received: number;
  size: number;
  version: string;
  lan: boolean;
  lan_address: string | null;
  problem: 'network' | 'disk' | 'mismatch' | 'start' | null;
}

export const EngineAddon: React.FC<{ lang: Lang; onChanged: () => void }> = ({ lang, onChanged }) => {
  const t = (r: string, e: string) => (lang === 'ru' ? r : e);
  const [addon, setAddon] = useState<Addon | null>(null);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState('');

  const load = () =>
    nodeApi('/api/engine/addon').then(
      (a: Addon) => setAddon(a),
      (e) => setError(engineError(e, lang)),
    );
  useEffect(() => {
    void load();
  }, []);
  useEffect(() => {
    if (!addon?.installing) return;
    const timer = window.setTimeout(load, 1000);
    return () => window.clearTimeout(timer);
  }, [addon]);
  useEffect(() => {
    if (addon?.installed && !addon.installing) onChanged();
  }, [addon?.installed, addon?.installing]);

  const act = async (method: 'POST' | 'DELETE') => {
    setError('');
    setAsking(false);
    try {
      setAddon(await nodeApi('/api/engine/addon', method));
    } catch (e) {
      setError(engineError(e, lang));
    }
  };

  if (!addon?.supported) return null;
  const mb = (bytes: number) => Math.round(bytes / 1_000_000);
  const pct = addon.size > 0 ? Math.min(100, Math.round((addon.received / addon.size) * 100)) : 0;
  const problems = {
    network: t('Не удалось скачать. Проверьте интернет и попробуйте снова.', 'Download failed. Check the internet and try again.'),
    disk: t('Не удалось записать файл: проверьте место на диске.', 'Could not write the file: check the free disk space.'),
    mismatch: t('Скачанный файл не совпал с ожидаемым и удалён.', 'The downloaded file did not match the expected one and was deleted.'),
    start: t('TorrServer не запустился. Возможно, его остановил антивирус.', 'TorrServer did not start. An antivirus may have stopped it.'),
  };

  return (
    <div className="space-y-2.5 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 p-3.5" data-testid="engine-addon">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          <span className="text-sm font-medium text-[var(--text-primary)]">{t('TorrServer из программы', 'TorrServer from the app')}</span>
          <span
            className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
              addon.installed
                ? 'bg-[var(--status-ok-soft)] text-[var(--status-ok)]'
                : 'bg-[var(--bg-surface)] text-[var(--text-secondary)] border border-[var(--border-hairline)]'
            }`}
          >
            {addon.installing
              ? `${pct}%`
              : addon.installed
                ? t(`установлен · ${addon.version}`, `installed · ${addon.version}`)
                : t('не установлен', 'not installed')}
          </span>
        </div>
        {addon.installed ? (
          <button type="button" onClick={() => act('DELETE')} className="ms-btn-secondary text-xs shrink-0" data-testid="addon-remove">
            {t('Удалить', 'Remove')}
          </button>
        ) : (
          <button type="button" onClick={() => setAsking(true)} disabled={addon.installing || asking} className="ms-btn-secondary text-xs shrink-0 disabled:opacity-50" data-testid="addon-open">
            {t('Установить…', 'Install…')}
          </button>
        )}
      </div>

      {addon.installing && (
        <div className="space-y-1" role="status">
          <progress className="block w-full accent-[var(--accent)]" max={100} value={pct} />
          <p className="text-[11px] text-[var(--text-muted)] tabular-nums">
            {t(`Скачиваю: ${mb(addon.received)} из ${mb(addon.size)} МБ`, `Downloading: ${mb(addon.received)} of ${mb(addon.size)} MB`)}
          </p>
        </div>
      )}

      {!addon.installing && addon.installed && (
        <div className="space-y-1.5 pt-0.5">
          <label className="flex items-center gap-2.5 cursor-pointer text-xs text-[var(--text-primary)]">
            <input
              type="checkbox"
              checked={addon.lan}
              onChange={async (e) => {
                setError('');
                try {
                  setAddon(await nodeApi('/api/engine/addon', 'PUT', { on: e.target.checked }));
                } catch (err) {
                  setError(engineError(err, lang));
                }
              }}
              className="accent-[var(--accent)] w-4 h-4"
              data-testid="addon-lan"
            />
            <span>{t('Давать движок всем в локальной сети', 'Share the engine with everyone in the local network')}</span>
          </label>
          <p className="text-[11px] text-[var(--text-muted)] pl-6">
            {addon.lan
              ? t(
                  `Адрес для других устройств: ${addon.lan_address ?? 'сеть не найдена'}. Пароля нет: пользоваться сможет любой в этой сети. Если Windows спросит про доступ, разрешите только частные сети.`,
                  `Address for other devices: ${addon.lan_address ?? 'no network'}. There is no password: anyone on this network can use it. If Windows asks, allow private networks only.`,
                )
              : t('Сейчас движок отвечает только этому компьютеру. Запускается сам при открытии ссылки.', 'Answers this computer only. Starts automatically when you open a link.')}
          </p>
        </div>
      )}

      {asking && !addon.installed && (
        <div className="space-y-2 rounded-lg border border-[var(--status-warn)]/35 bg-[var(--status-warn-soft)] p-3" data-testid="addon-confirm">
          <p className="text-xs text-[var(--text-secondary)]">
            {t(
              `Будет скачано ${mb(addon.size)} МБ: TorrServer ${addon.version} с github.com/YouROK/TorrServer (сторонняя программа, GPL-3.0). Сначала он отвечает только этому компьютеру и закрывается вместе с программой.`,
              `${mb(addon.size)} MB will be downloaded: TorrServer ${addon.version} from github.com/YouROK/TorrServer (third-party, GPL-3.0). At first it answers this computer only; it closes with the app.`,
            )}
          </p>
          <p className="text-xs font-semibold text-[var(--status-warn)]">
            {t(
              'Важно: пока вы смотрите через торрент, ваш компьютер одновременно раздаёт этот фильм другим людям, и они видят ваш адрес в интернете.',
              'Important: while you watch over a torrent your computer also uploads the film to other people, and they see your internet address.',
            )}
          </p>
          <div className="flex flex-wrap gap-2">
            <button type="button" onClick={() => act('POST')} className="ms-btn-primary text-xs" data-testid="addon-install">
              {t('Установить', 'Install')}
            </button>
            <button type="button" onClick={() => setAsking(false)} className="ms-btn-ghost text-xs">
              {t('Отмена', 'Cancel')}
            </button>
          </div>
        </div>
      )}

      {addon.problem && !addon.installing && <SoftNotice>{problems[addon.problem]}</SoftNotice>}
      {error && <SoftNotice>{error}</SoftNotice>}
    </div>
  );
};
