// Конвертер видео (FFmpeg): отдельная программа, в сборку не входит. Показывает объём и скачивает только по нажатию.
import React, { useEffect, useState } from 'react';
import { nodeApi } from '../../api';
import { errorText } from '../../lib/humanError';
import { Lang } from '../../types';

interface State {
  supported: boolean;
  installed: boolean;
  installing: boolean;
  received: number;
  size: number;
  problem: 'network' | 'disk' | 'mismatch' | 'unpack' | null;
}

/** `manage` — карточка в настройках (с удалением); без него — предложение прямо на окне видео. */
export const ConverterOffer: React.FC<{ lang: Lang; manage?: boolean; onInstalled?: () => void }> = ({ lang, manage, onInstalled }) => {
  const t = (r: string, e: string) => (lang === 'ru' ? r : e);
  const [state, setState] = useState<State | null>(null);
  const [error, setError] = useState('');
  const [started, setStarted] = useState(false);

  // Ребёнку сервер отвечает отказом: тогда просто ничего не показываем.
  const load = () => nodeApi('/api/converter').then(setState, () => {});
  useEffect(() => {
    void load();
  }, []);
  useEffect(() => {
    if (!state?.installing) return;
    const timer = window.setTimeout(load, 1000);
    return () => window.clearTimeout(timer);
  }, [state]);
  useEffect(() => {
    if (started && state?.installed && !state.installing) onInstalled?.();
  }, [started, state?.installed, state?.installing]);

  const act = async (method: 'POST' | 'DELETE') => {
    setError('');
    try {
      setStarted(method === 'POST');
      setState(await nodeApi('/api/converter', method));
    } catch (e) {
      setError(errorText(e, 'save'));
    }
  };

  if (!state?.supported || (!manage && state.installed && !started)) return null;
  const mb = Math.round(state.size / 1_000_000);
  const pct = state.size > 0 ? Math.min(100, Math.round((state.received / state.size) * 100)) : 0;
  const problems = {
    network: t('Не удалось скачать. Проверьте интернет и попробуйте снова.', 'Download failed. Check the internet and try again.'),
    disk: t('Не удалось записать файл: проверьте место на диске.', 'Could not write the file: check the free disk space.'),
    mismatch: t('Скачанный файл не совпал с ожидаемым и удалён.', 'The downloaded file did not match the expected one and was deleted.'),
    unpack: t('Не удалось распаковать. Возможно, файл остановил антивирус.', 'Could not unpack. An antivirus may have stopped the file.'),
  };

  if (manage) {
    return (
      <section className="ms-card p-4 sm:p-5 space-y-2.5 text-xs border border-[var(--border-hairline)]" data-testid="converter">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="space-y-0.5 min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-base font-semibold text-[var(--text-primary)]">{t('Конвертер видео', 'Video converter')}</h2>
              <span
                className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
                  state.installed
                    ? 'bg-[var(--status-ok-soft)] text-[var(--status-ok)]'
                    : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                }`}
              >
                {state.installing ? `${pct}%` : state.installed ? t('установлен', 'installed') : t('не установлен', 'not installed')}
              </span>
            </div>
            <p className="text-[var(--text-secondary)]">
              {t(
                `Отдельная программа FFmpeg (GPL), ${mb} МБ с GitHub. Нужна для каналов с форматом, который окно не разбирает (нагружает ПК во время показа).`,
                `Separate FFmpeg program (GPL), ${mb} MB from GitHub. Needed for channels this window cannot decode (uses CPU while playing).`,
              )}
            </p>
          </div>
          <div className="shrink-0">
            {state.installing ? null : state.installed ? (
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => act('DELETE')}>
                {t('Удалить', 'Remove')}
              </button>
            ) : (
              <button type="button" className="ms-btn-secondary text-xs" onClick={() => act('POST')}>
                {t(`Скачать (${mb} МБ)`, `Download (${mb} MB)`)}
              </button>
            )}
          </div>
        </div>
        {state.installing && (
          <div className="space-y-1" role="status">
            <progress className="block w-full accent-[var(--accent)]" max={100} value={pct} />
            <p className="text-[11px] text-[var(--text-muted)] tabular-nums">
              {t(`Скачиваю: ${Math.round(state.received / 1_000_000)} из ${mb} МБ`, `Downloading: ${Math.round(state.received / 1_000_000)} of ${mb} MB`)}
            </p>
          </div>
        )}
        {(error || state.problem) && <p role="alert" className="text-[var(--status-warn)]">{error || problems[state.problem!]}</p>}
      </section>
    );
  }

  return (
    <div className="space-y-2 text-xs max-w-md text-white rounded-xl bg-white/10 border border-white/15 p-3" data-testid="converter">
      <p>
        {t(
          `Нужен для каналов, картинку которых окно не разбирает. Это отдельная программа FFmpeg (GPL), скачивается с GitHub: ${mb} МБ. Пока идёт такой канал, она нагружает компьютер.`,
          `Needed for channels whose picture this window cannot decode. A separate program, FFmpeg (GPL), downloaded from GitHub: ${mb} MB. It loads the computer while such a channel plays.`,
        )}
      </p>
      {state.installing ? (
        <div className="space-y-1" role="status">
          <progress className="block w-full accent-[var(--accent)]" max={100} value={pct} />
          <p className="tabular-nums">{t(`Скачиваю: ${Math.round(state.received / 1_000_000)} из ${mb} МБ`, `Downloading: ${Math.round(state.received / 1_000_000)} of ${mb} MB`)}</p>
        </div>
      ) : state.installed ? (
        <span>{t('Установлен.', 'Installed.')}</span>
      ) : (
        <button type="button" className="ms-btn-primary text-xs" onClick={() => act('POST')}>
          {t(`Скачать конвертер (${mb} МБ)`, `Download the converter (${mb} MB)`)}
        </button>
      )}
      {(error || state.problem) && <p role="alert">{error || problems[state.problem!]}</p>}
    </div>
  );
};
