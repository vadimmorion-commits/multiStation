import React, { useState } from 'react';
import { nodeApi } from '../api';
import { notifyError } from '../lib/notify';
import type { Lang } from '../types';
import { Icon } from './Icons';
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
  noticeable: ['заметная польза', 'noticeable benefit'],
  some: ['немного пользы', 'some benefit'],
  almost_none: ['почти без разницы', 'almost none'],
  varies: ['по ситуации', 'depends'],
  not_speed: ['не про скорость', 'not about speed'],
};

const EFFECT_TONE: Record<string, string> = {
  noticeable: 'bg-[var(--status-ok-soft)] text-[var(--status-ok)]',
  some: 'bg-[var(--bg-hover)] text-[var(--text-primary)]',
  almost_none: 'bg-[var(--bg-hover)] text-[var(--text-muted)]',
  varies: 'bg-[var(--status-warn-soft)] text-[var(--status-warn)]',
  not_speed: 'bg-[var(--bg-hover)] text-[var(--text-secondary)]',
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

const show = (testId: string, onOpenSection?: (testId: string) => void) => {
  if (onOpenSection) onOpenSection(testId);
  requestAnimationFrame(() =>
    requestAnimationFrame(() =>
      document.querySelector(`[data-testid="${testId}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'start' }),
    ),
  );
};

interface Props {
  lang: Lang;
  /** Ответ `/api/syshelp/profile`; `null` — ещё читается. */
  profile: Any;
  busy: boolean;
  onReload: (refresh?: boolean) => void;
  onPreviewSet: () => void;
  /** Переключение вкладки внутри «Мой ПК» перед прокруткой к блоку. */
  onOpenSection?: (testId: string) => void;
  /** Не дублировать плашку «только показ», если её уже вывел родитель `PcPanel`. */
  hideViewOnlyNotice?: boolean;
  /** Компактный режим: паспорт уже показан в верхней сводке `PcPanel`. */
  hidePassport?: boolean;
}

export const PcSets: React.FC<Props> = ({
  lang,
  profile,
  busy,
  onReload,
  onPreviewSet,
  onOpenSection,
  hideViewOnlyNotice = false,
  hidePassport = false,
}) => {
  const t: T = (ru, en) => (lang === 'en' ? en : ru);
  const loc = (o: Any, key: string): string => (lang === 'en' ? o?.[`${key}_en`] : o?.[key]) || '';
  const [saving, setSaving] = useState(false);

  if (!profile)
    return (
      <section className="ms-card p-4 text-xs text-[var(--text-secondary)] flex items-center gap-2" data-testid="pc-profile-loading" role="status">
        <span className="inline-block w-2 h-2 rounded-full bg-[var(--accent)] animate-pulse" aria-hidden="true" />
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
    <section className="ms-card p-4 sm:p-5 space-y-3 text-xs min-w-0" data-testid="pc-sets">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">{t('Подбор настроек под компьютер', 'Settings tailored to this PC')}</h2>
          {!hidePassport && (
            <div className="text-[var(--text-secondary)] break-words mt-0.5" data-testid="pc-passport">
              {loc(profile.passport, 'summary')}
            </div>
          )}
        </div>
        <button type="button" data-testid="pc-profile-refresh" className="ms-btn-secondary text-xs shrink-0" onClick={() => onReload(true)}>
          {t('Проверить заново', 'Check again')}
        </button>
      </div>

      {profile.support?.text && (
        <SoftNotice kind={profile.support.expired ? 'warn' : 'info'} testId="pc-support">
          {loc(profile.support, 'text')}
        </SoftNotice>
      )}

      {viewOnly ? (
        !hideViewOnlyNotice && (
          <SoftNotice kind="warn" testId="pc-org-view-only">
            <b className="text-[var(--text-primary)]">{t('Только показ.', 'View only.')}</b> {loc(viewOnly, 'reason')}
          </SoftNotice>
        )
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <div className="space-y-1.5 min-w-0">
              <div className="text-[var(--text-secondary)] font-medium" id="pc-purpose-question">
                {t('Для чего этот компьютер?', 'What is this computer used for?')}
              </div>
              <div className="flex flex-wrap gap-1.5" role="group" aria-labelledby="pc-purpose-question">
                {PURPOSES.map(([id, ru, en]) => (
                  <button
                    key={id}
                    type="button"
                    data-testid={`pc-purpose-${id}`}
                    aria-pressed={profile.purpose === id}
                    disabled={saving}
                    className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-colors border ${
                      profile.purpose === id
                        ? 'bg-[var(--accent)] text-[var(--accent-ink)] border-[var(--accent)]'
                        : 'bg-[var(--bg-hover)] text-[var(--text-primary)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                    }`}
                    onClick={() => choose(id)}
                  >
                    {t(ru, en)}
                  </button>
                ))}
              </div>
            </div>

            {tweakIds.length > 0 && (
              <div className="flex flex-col sm:items-end gap-1">
                <button type="button" data-testid="pc-set-preview" className="ms-btn-primary text-xs" disabled={busy} onClick={onPreviewSet}>
                  {t('Предпросмотр набора', 'Preview the set')} ({tweakIds.length})
                </button>
                <div className="text-[11px] text-[var(--text-muted)]">
                  {t('Сначала предпросмотр → применить → можно откатить', 'Preview first → apply → roll back anytime')}
                </div>
              </div>
            )}
          </div>

          {loc(profile, 'recommendation') && (
            <div className="rounded-lg bg-[var(--bg-subtle)] px-3 py-2 text-[var(--text-primary)] break-words" data-testid="pc-recommendation">
              {loc(profile, 'recommendation')}
            </div>
          )}

          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
            {groups.map((g) => (
              <details
                key={g.id}
                data-testid={`pc-set-group-${g.id}`}
                className="ms-details rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)]/60 overflow-hidden"
              >
                <summary className="flex items-center justify-between gap-2 px-3 py-2.5 text-[var(--text-primary)] font-medium hover:bg-[var(--bg-hover)] transition-colors">
                  <span className="flex items-center gap-1.5 min-w-0">
                    <Icon name="chevron-right" className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)] transition-transform ms-details-chevron" />
                    <span className="truncate">{loc(g, 'title')}</span>
                  </span>
                  <span className="shrink-0 rounded-md bg-[var(--bg-subtle)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)] tabular-nums">
                    {g.items.length}
                  </span>
                </summary>
                <div className="px-3 pb-3 pt-1 space-y-2 border-t border-[var(--border-hairline)]">
                  {loc(g, 'reason') && <div className="text-[var(--text-muted)]">{loc(g, 'reason')}</div>}
                  <ul className="space-y-2">
                    {g.items.map((i: Any) => (
                      <li key={i.id} data-testid={`pc-set-item-${i.id}`} className="rounded-md bg-[var(--bg-subtle)]/70 p-2 space-y-1 text-[var(--text-secondary)] break-words">
                        <div className="flex flex-wrap items-center justify-between gap-1.5">
                          <b className="text-[var(--text-primary)]">{loc(i, 'title')}</b>
                          {EFFECT[i.effect] && (
                            <span className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${EFFECT_TONE[i.effect] || ''}`}>
                              {t(...EFFECT[i.effect])}
                            </span>
                          )}
                        </div>
                        {loc(i, 'note') && <div>{loc(i, 'note')}</div>}
                        {i.kind === 'tweak' && (
                          <div className="text-[11px] text-[var(--text-muted)]">
                            {t('Входит в предпросмотр набора.', 'Part of the set preview.')}
                          </div>
                        )}
                        {i.kind === 'window' && (
                          <OpenButton target={i.target}>{t('Открыть окно Windows', 'Open the Windows window')}</OpenButton>
                        )}
                        {i.kind === 'section' && (
                          <button type="button" className="ms-btn-secondary text-xs" onClick={() => show(i.target, onOpenSection)}>
                            {t('Показать на этом экране', 'Show on this screen')}
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                </div>
              </details>
            ))}
          </div>
        </>
      )}

      <details data-testid="pc-not-done" className="ms-details rounded-lg border border-[var(--border-hairline)]">
        <summary className="flex items-center justify-between gap-2 px-3 py-2 text-[var(--text-secondary)] font-medium hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition-colors">
          <span className="flex items-center gap-1.5">
            <Icon name="chevron-right" className="w-3.5 h-3.5 text-[var(--text-muted)] transition-transform ms-details-chevron" />
            {t('Почему мы этого не делаем', 'What we deliberately do not do')}
          </span>
          <span className="text-[11px] text-[var(--text-muted)] tabular-nums">{NOT_DONE.length}</span>
        </summary>
        <ul className="grid grid-cols-1 md:grid-cols-2 gap-x-4 gap-y-1.5 px-3 pb-3 pt-2 border-t border-[var(--border-hairline)] text-[var(--text-secondary)]">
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
