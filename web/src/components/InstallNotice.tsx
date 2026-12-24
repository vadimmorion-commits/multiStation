import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, fetchInstallInfo, fetchInstallerRun, InstallInfo, InstallerRun, installApp, installNoticeSeen, Lang } from '../api';
import { errorText, techDetailsOn } from '../lib/humanError';
import { SoftNotice } from './SoftNotice';
import { useDeviceRole } from '../lib/deviceRole';

/** Режим установки (блок 28): установлена в Program Files, прежняя установка 0.2.x или запуск без установки. */
function useInstallInfo() {
  const [info, setInfo] = useState<InstallInfo | null>(null);
  const reload = useCallback(() => {
    fetchInstallInfo()
      .then(setInfo)
      .catch(() => setInfo(null));
  }, []);
  useEffect(reload, [reload]);
  return { info, reload, setInfo };
}

/** Состояние запущенного установщика: пока он ждёт подтверждения в окне Windows, опрашиваем узел. */
export function useInstallerRun() {
  const [run, setRun] = useState<InstallerRun | null>(null);
  const timer = useRef<number | null>(null);
  const stop = () => {
    if (timer.current !== null) window.clearInterval(timer.current);
    timer.current = null;
  };
  const watch = useCallback(() => {
    stop();
    const tick = () =>
      fetchInstallerRun()
        .then((r) => {
          setRun(r);
          if (r.state !== 'waiting') stop();
        })
        // Узел закрылся на время установки: дальше спрашивать некого.
        .catch(() => stop());
    tick();
    timer.current = window.setInterval(tick, 2000);
  }, []);
  // После повторного открытия раздела ожидание установщика продолжает показываться (кнопки остаются неактивными).
  useEffect(() => {
    fetchInstallerRun()
      .then((r) => {
        if (r.state === 'waiting' || r.state === 'installing') watch();
      })
      .catch(() => {});
    return stop;
  }, [watch]);
  return { run, watch };
}

/** Спокойный текст о ходе установки (или null, если показывать нечего). */
export function installerRunText(run: InstallerRun | null, ru: boolean): string | null {
  if (!run) return null;
  switch (run.state) {
    case 'waiting':
      // Не тихий запуск (из portable и прежней установки) — это мастер: сам он программу заново не открывает.
      if (run.silent === false) {
        return ru
          ? 'Подтвердите запрос Windows (он может мигать на панели задач) и пройдите шаги мастера. Когда начнётся установка, эта копия закроется; в конце мастера можно открыть установленную программу.'
          : 'Confirm the Windows prompt (it may be blinking on the taskbar) and follow the setup wizard. This copy closes when the installation starts; at the end of the wizard you can open the installed program.';
      }
      return ru
        ? 'Подтвердите установку в окне Windows (оно может мигать на панели задач). На время установки приложение закроется и потом откроется снова.'
        : 'Confirm the installation in the Windows prompt (it may be blinking on the taskbar). The app closes during the installation and opens again afterwards.';
    case 'installing':
      return ru ? 'Идёт установка, приложение закрывается…' : 'Installing, the app is closing…';
    case 'cancelled':
      return ru
        ? 'Установка отменена. Программа продолжает работать как раньше.'
        : 'The installation was cancelled. The program keeps working as before.';
    case 'failed':
      return ru
        ? 'Установщик завершился с ошибкой. Попробуйте ещё раз позже.'
        : 'The installer stopped with an error. Please try again later.';
    default:
      return null;
  }
}

/** Понятная причина, почему не удалось начать установку. */
export function installErrorText(e: unknown, ru: boolean): string {
  const raw = e instanceof ApiError ? e.serverText : '';
  let text: string | null = null;
  if (e instanceof ApiError && e.status === 403 && /adult/i.test(raw)) {
    text = ru ? 'Установить программу может только взрослый.' : 'Only an adult can install the program.';
  } else if (e instanceof ApiError && e.code === 'no_installer') {
    text = ru
      ? 'В последнем релизе нет установщика. Скачайте его со страницы релизов, когда он появится.'
      : 'The latest release has no installer yet. Download it from the releases page when it appears.';
  } else if (/not match|signature|signed|manifest/i.test(raw)) {
    text = ru
      ? 'Установщик не прошёл проверку подлинности, установка отменена.'
      : 'The installer failed the authenticity check, installation refused.';
  }
  if (!text) return errorText(e, 'install');
  return techDetailsOn() && raw ? `${text} (${raw})` : text;
}

function useInstallAction(ru: boolean) {
  const { run, watch } = useInstallerRun();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const start = () => {
    setBusy(true);
    setError('');
    installApp()
      .then(() => watch())
      .catch((e) => setError(installErrorText(e, ru)))
      .finally(() => setBusy(false));
  };
  const waiting = run?.state === 'waiting' || run?.state === 'installing';
  return { run, busy: busy || waiting, error, start };
}

/** Одноразовое спокойное предупреждение при запуске без установки (и в прежней установке 0.2.x). */
export const InstallNotice: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const { info, setInfo } = useInstallInfo();
  const { run, busy, error, start } = useInstallAction(ru);
  /** Установить программу может только взрослый. */
  const childProfile = useDeviceRole().child;
  if (!info || !info.notice) return null;
  const dismiss = () => {
    installNoticeSeen()
      .then(setInfo)
      .catch(() => setInfo({ ...info, notice: false }));
  };
  const runText = installerRunText(run, ru);
  return (
    <div className="ms-card p-4 mb-5 space-y-3" role="status" data-testid="install-notice" data-mode={info.mode}>
      <h2 className="text-sm font-semibold text-[var(--text-primary)]">
        {info.mode === 'legacy'
          ? ru ? 'Установите программу заново' : 'Reinstall the program'
          : ru ? 'Программа запущена без установки' : 'Running without installation'}
      </h2>
      <p className="text-xs text-[var(--text-secondary)] leading-relaxed">{ru ? info.message : info.message_en}</p>
      {runText && <SoftNotice kind="info">{runText}</SoftNotice>}
      {error && <SoftNotice>{error}</SoftNotice>}
      <div className="flex flex-wrap gap-2">
        {info.can_install && !childProfile && (
          <button type="button" className="ms-btn-primary" disabled={busy} onClick={start} data-testid="install-notice-install">
            {ru ? 'Установить (рекомендуется)' : 'Install (recommended)'}
          </button>
        )}
        <button type="button" className="ms-btn-secondary" disabled={busy} onClick={dismiss} data-testid="install-notice-dismiss">
          {info.mode === 'portable'
            ? ru ? 'Запустить без установки' : 'Run without installing'
            : ru ? 'Понятно' : 'Got it'}
        </button>
      </div>
    </div>
  );
};

/** Блок «Установка» в «Настройки → О программе»: режим, папка данных, кнопка установки. */
export const InstallStatus: React.FC<{ lang: Lang }> = ({ lang }) => {
  const ru = lang === 'ru';
  const { info } = useInstallInfo();
  const { run, busy, error, start } = useInstallAction(ru);
  const childProfile = useDeviceRole().child;
  if (!info || !info.windows || info.mode === 'other') return null;
  const title: Record<string, [string, string]> = {
    installed: ['Установлена для всех пользователей (Program Files)', 'Installed for all users (Program Files)'],
    legacy: ['Установлена по старой схеме (только для вас)', 'Installed the old way (for you only)'],
    portable: ['Запущена без установки (portable)', 'Running without installation (portable)'],
  };
  const [titleRu, titleEn] = title[info.mode] || [info.mode, info.mode];
  const runText = installerRunText(run, ru);
  return (
    <div className="p-4 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-2" data-testid="install-status" data-mode={info.mode}>
      <div className="text-sm font-semibold text-[var(--text-primary)]">{ru ? 'Установка' : 'Installation'}</div>
      <div className="text-xs text-[var(--text-secondary)]">{ru ? titleRu : titleEn}</div>
      {info.mode !== 'installed' && (
        <p className="text-xs text-[var(--text-secondary)] leading-relaxed">{ru ? info.message : info.message_en}</p>
      )}
      {info.mode === 'installed' && (
        <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
          {ru
            ? 'Обновление ставится подписанным установщиком: Windows попросит подтверждение (окно UAC), потом приложение откроется снова.'
            : 'Updates are installed by the signed installer: Windows asks for confirmation (UAC prompt), then the app opens again.'}
        </p>
      )}
      <div className="text-xs text-[var(--text-muted)] break-all">
        {ru ? 'Папка данных: ' : 'Data folder: '}
        {info.data_dir.replace(/^\\\\\?\\/, '')}
      </div>
      {runText && <SoftNotice kind="info">{runText}</SoftNotice>}
      {error && <SoftNotice>{error}</SoftNotice>}
      {info.can_install && !childProfile && (
        <button type="button" className="ms-btn-primary text-xs" disabled={busy} onClick={start} data-testid="install-status-install">
          {ru ? 'Установить программу' : 'Install the program'}
        </button>
      )}
    </div>
  );
};
