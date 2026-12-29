import React, { useState } from 'react';
import { nodeApi } from '../api';
import { notifyError } from '../lib/notify';
import type { Lang } from '../types';
import { OpenButton } from './PcCare';
import { SoftNotice } from './SoftNotice';

// «Мой ПК»: что это за компьютер, для чего он и какой набор ему подходит. Сами по себе блоки ничего не меняют:
// настройки набора идут через тот же предпросмотр и пакет, остальное — переход к разделу, окно Windows или совет.

type Any = any;
type T = (ru: string, en: string) => string;

const PURPOSES: [string, string, string][] = [
  ['home', 'Дом и интернет', 'Home and internet'],
  ['office', 'Учёба и офис', 'Study and office'],
  ['games', 'Игры', 'Games'],
  ['child', 'Ребёнок', 'Child'],
];

const EFFECT: Record<string, [string, string]> = {
  noticeable: ['польза: заметно', 'benefit: noticeable'],
  some: ['польза: немного', 'benefit: some'],
  almost_none: ['польза: почти ноль', 'benefit: almost none'],
  varies: ['польза: по ситуации', 'benefit: depends'],
  not_speed: ['не про скорость', 'not about speed'],
};

/** Что предлагают другие «ускорители» и почему этого здесь нет. */
const NOT_DONE: [string, string, string, string][] = [
  ['Чистка реестра', 'Скорости не даёт, а Windows после неё можно сломать. Microsoft такие программы не поддерживает.', 'Registry cleaning', 'No speed gain and it can break Windows. Microsoft does not support such tools.'],
  ['Отключить Защитник, брандмауэр, SmartScreen или UAC', 'Платой будет безопасность семьи.', 'Turning off Defender, the firewall, SmartScreen or UAC', 'The price is your family’s safety.'],
  ['Отключить обновления Windows', 'Компьютер останется с известными дырами.', 'Turning off Windows updates', 'The computer is left with known holes.'],
  ['Отключить целостность памяти', 'Немного кадров в играх в обмен на защиту от вирусов.', 'Turning off Memory Integrity', 'A few frames in games in exchange for protection.'],
  ['Исключения для Защитника', 'Там и спрячется вирус.', 'Defender exclusions', 'That is where malware hides.'],
  ['Отключить SysMain (Superfetch) или поиск Windows целиком', 'Windows медленнее открывает программы, ломается поиск в «Пуске» и почте.', 'Turning off SysMain or Windows Search', 'Programs open slower; search in Start and mail breaks.'],
  ['Списки «50 лишних служб»', 'Почти все они спят и ничего не тратят, а сломать можно печать, Bluetooth или вход.', 'Lists of “50 useless services”', 'Most of them sleep and cost nothing, while printing, Bluetooth or sign-in can break.'],
  ['Отключить файл подкачки', 'Когда память кончится, программы начнут падать.', 'Turning off the page file', 'Programs crash once memory runs out.'],
  ['Кнопка «освободить память»', 'Цифра растёт на минуту, потом Windows читает всё заново.', 'A “free memory” button', 'The number goes up for a minute, then Windows reads everything again.'],
  ['Чистить Prefetch', 'Файлы появятся снова, а первые запуски станут медленнее.', 'Cleaning Prefetch', 'The files come back and first launches get slower.'],
  ['Сетевые «ускорители», правки bcdedit, таймеров и приоритетов', 'Без доказанной пользы, а загрузку Windows можно сломать.', 'Network “boosters”, bcdedit, timer and priority tweaks', 'No proven benefit and Windows may stop booting.'],
  ['Удалять встроенные приложения пачкой и ставить драйверы самим', 'Трудно вернуть; неверный драйвер даёт синий экран.', 'Mass-removing built-in apps or installing drivers automatically', 'Hard to undo; a wrong driver means a blue screen.'],
];

const show = (testId: string) =>
  document.querySelector(`[data-testid="${testId}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'start' });

interface Props {
  lang: Lang;
  /** Ответ `/api/syshelp/profile`; `null` — ещё читается. */
  profile: Any;
  busy: boolean;
  onReload: (refresh?: boolean) => void;
  onPreviewSet: () => void;
}

export const PcSets: React.FC<Props> = ({ lang, profile, busy, onReload, onPreviewSet }) => {
  const t: T = (ru, en) => (lang === 'en' ? en : ru);
  const loc = (o: Any, key: string): string => (lang === 'en' ? o?.[`${key}_en`] : o?.[key]) || '';
  const [saving, setSaving] = useState(false);

  if (!profile)
    return (
      <section className="ms-card p-5 text-xs text-[var(--text-secondary)]" data-testid="pc-profile-loading" role="status">
        {t('Определяю, что это за компьютер…', 'Finding out what computer this is…')}
      </section>
    );
  if (!profile.passport) return null;

  const viewOnly = profile.view_only;
  const groups: Any[] = profile.groups || [];
  const tweakIds: string[] = profile.tweak_ids || [];

  const choose = async (purpose: string) => {
    setSaving(true);
    try {
      await nodeApi('/api/syshelp/purpose', 'PUT', { purpose });
      onReload();
    } catch (e) {
      notifyError(e, 'generic');
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="ms-card p-5 space-y-3 text-xs min-w-0" data-testid="pc-sets">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-[var(--text-primary)]">{t('Этот компьютер', 'This computer')}</h2>
        <button type="button" data-testid="pc-profile-refresh" className="ms-btn-secondary text-xs" onClick={() => onReload(true)}>
          {t('Проверить заново', 'Check again')}
        </button>
      </div>
      <div className="text-[var(--text-primary)] break-words" data-testid="pc-passport">
        {loc(profile.passport, 'summary')}
      </div>
      {profile.support?.text && (
        <SoftNotice kind={profile.support.expired ? 'warn' : 'info'} testId="pc-support">
          {loc(profile.support, 'text')}
        </SoftNotice>
      )}

      {viewOnly ? (
        <SoftNotice kind="warn" testId="pc-org-view-only">
          <b className="text-[var(--text-primary)]">{t('Только показ.', 'View only.')}</b> {loc(viewOnly, 'reason')}
        </SoftNotice>
      ) : (
        <>
          <div className="space-y-1">
            <div className="text-[var(--text-primary)] font-medium" id="pc-purpose-question">
              {t('Для чего этот компьютер?', 'What is this computer used for?')}
            </div>
            <div className="flex flex-wrap gap-2" role="group" aria-labelledby="pc-purpose-question">
              {PURPOSES.map(([id, ru, en]) => (
                <button
                  key={id}
                  type="button"
                  data-testid={`pc-purpose-${id}`}
                  aria-pressed={profile.purpose === id}
                  disabled={saving}
                  className={profile.purpose === id ? 'ms-btn-primary' : 'ms-btn-secondary'}
                  onClick={() => choose(id)}
                >
                  {t(ru, en)}
                </button>
              ))}
            </div>
          </div>

          {loc(profile, 'recommendation') && (
            <div className="text-[var(--text-primary)] break-words" data-testid="pc-recommendation">
              {loc(profile, 'recommendation')}
            </div>
          )}

          <div className="space-y-2">
            {groups.map((g) => (
              <details key={g.id} data-testid={`pc-set-group-${g.id}`} className="rounded-lg border border-[var(--border-hairline)] p-3">
                <summary className="cursor-pointer text-[var(--text-primary)] font-medium break-words">
                  {loc(g, 'title')} ({g.items.length})
                </summary>
                <div className="text-[var(--text-muted)] pt-1">{loc(g, 'reason')}</div>
                <ul className="space-y-2 pt-2">
                  {g.items.map((i: Any) => (
                    <li key={i.id} data-testid={`pc-set-item-${i.id}`} className="space-y-0.5 text-[var(--text-secondary)] break-words">
                      <div>
                        <b className="text-[var(--text-primary)]">{loc(i, 'title')}</b>
                        {EFFECT[i.effect] && <span> · {t(...EFFECT[i.effect])}</span>}
                      </div>
                      <div>{loc(i, 'note')}</div>
                      {i.kind === 'tweak' && <div className="text-[var(--text-muted)]">{t('Настройка: входит в предпросмотр набора.', 'A setting: part of the set preview.')}</div>}
                      {i.kind === 'window' && (
                        <OpenButton target={i.target}>{t('Открыть окно Windows', 'Open the Windows window')}</OpenButton>
                      )}
                      {i.kind === 'section' && (
                        <button type="button" className="ms-btn-secondary text-xs" onClick={() => show(i.target)}>
                          {t('Показать на этом экране', 'Show on this screen')}
                        </button>
                      )}
                    </li>
                  ))}
                </ul>
              </details>
            ))}
          </div>

          {tweakIds.length > 0 && (
            <div className="space-y-1">
              <button type="button" data-testid="pc-set-preview" className="ms-btn-primary" disabled={busy} onClick={onPreviewSet}>
                {t('Посмотреть настройки набора', 'Preview the settings of the set')} ({tweakIds.length})
              </button>
              <div className="text-[var(--text-muted)]">
                {t(
                  'Сначала предпросмотр. Ничего не применяется, пока вы не нажмёте «Применить выбранное»; всё можно откатить.',
                  'A preview comes first. Nothing is applied until you press Apply selected; everything can be rolled back.',
                )}
              </div>
            </div>
          )}
        </>
      )}

      <details data-testid="pc-not-done">
        <summary className="cursor-pointer text-[var(--text-primary)] font-medium">
          {t('Почему мы этого не делаем', 'What we deliberately do not do')}
        </summary>
        <ul className="space-y-1 pt-2 text-[var(--text-secondary)]">
          {NOT_DONE.map(([ru, ruWhy, en, enWhy]) => (
            <li key={ru} className="break-words">
              <b className="text-[var(--text-primary)]">{t(ru, en)}.</b> {t(ruWhy, enWhy)}
            </li>
          ))}
        </ul>
      </details>
    </section>
  );
};
