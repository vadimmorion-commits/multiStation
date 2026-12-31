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
  const problems = {
    network: t('Не удалось скачать. Проверьте интернет и попробуйте снова.', 'Download failed. Check the internet and try again.'),
    disk: t('Не удалось записать файл: проверьте место на диске.', 'Could not write the file: check the free disk space.'),
    mismatch: t('Скачанный файл не совпал с ожидаемым и удалён.', 'The downloaded file did not match the expected one and was deleted.'),
    unpack: t('Не удалось распаковать. Возможно, файл остановил антивирус.', 'Could not unpack. An antivirus may have stopped the file.'),
  };

  return (
    <div className={`space-y-2 text-xs ${manage ? 'ms-card p-4' : 'max-w-md text-white'}`} data-testid="converter">
      {manage && <div className="text-sm font-medium text-[var(--text-primary)]">{t('Конвертер видео', 'Video converter')}</div>}
      <p className={manage ? 'text-[var(--text-secondary)]' : ''}>
        {t(
          `Нужен для каналов, картинку которых окно не разбирает. Это отдельная программа FFmpeg (GPL), скачивается с GitHub: ${mb} МБ. Пока идёт такой канал, она нагружает компьютер.`,
          `Needed for channels whose picture this window cannot decode. A separate program, FFmpeg (GPL), downloaded from GitHub: ${mb} MB. It loads the computer while such a channel plays.`,
        )}
      </p>
      {state.installing ? (
        <p role="status">{t(`Скачиваю: ${Math.round(state.received / 1_000_000)} из ${mb} МБ`, `Downloading: ${Math.round(state.received / 1_000_000)} of ${mb} MB`)}</p>
      ) : state.installed ? (
        <div className="flex flex-wrap items-center gap-2">
          <span>{t('Установлен.', 'Installed.')}</span>
          {manage && (
            <button type="button" className="ms-btn-secondary text-xs" onClick={() => act('DELETE')}>
              {t('Удалить', 'Remove')}
            </button>
          )}
        </div>
      ) : (
        <button type="button" className={`${manage ? 'ms-btn-secondary' : 'ms-btn-primary'} text-xs`} onClick={() => act('POST')}>
          {t(`Скачать конвертер (${mb} МБ)`, `Download the converter (${mb} MB)`)}
        </button>
      )}
      {(error || state.problem) && <p role="alert">{error || problems[state.problem!]}</p>}
    </div>
  );
};
