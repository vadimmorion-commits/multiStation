import React, { useState } from 'react';
import {
  AppSettings,
  DuplicateGroup,
  OrganizerPlanItem,
} from '../types';
import { Icon } from './Icons';

interface SmartOrganizerModalProps {
  open: boolean;
  initialDomain: 'media' | 'documents';
  settings: AppSettings;
  planItems: OrganizerPlanItem[];
  duplicates: DuplicateGroup[];
  onClose: () => void;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onApplyPlan: (domain: 'media' | 'documents', virtualOnly: boolean) => void;
  onUndoPlan: (domain: 'media' | 'documents') => void;
  onResolveDuplicateCopy: (
    groupId: string,
    copyId: string,
    action: 'linked' | 'quarantined' | 'active'
  ) => void;
  onRebuildIndex: () => void;
}

type OrgTab = 'plan' | 'lan_unified' | 'duplicates';

function computeTargetPath(
  item: OrganizerPlanItem,
  template: AppSettings['organizerTemplate']
): string {
  const root = item.domain === 'media' ? 'Медиа' : 'Документы';
  if (template === 'by_year') {
    return `${root}/${item.year}/${item.month}/${item.fileName}`;
  }
  if (template === 'by_topic') {
    return `${root}/${item.topic}/${item.fileName}`;
  }
  if (template === 'virtual_links') {
    return `[Ссылка в индексе] ${root}/${item.year}/${item.topic}/${item.fileName}`;
  }
  return `${root}/${item.year}/${item.topic}/${item.fileName}`;
}

export const SmartOrganizerModal: React.FC<SmartOrganizerModalProps> = ({
  open,
  initialDomain,
  settings,
  planItems,
  duplicates,
  onClose,
  onUpdateSettings,
  onApplyPlan,
  onUndoPlan,
  onResolveDuplicateCopy,
  onRebuildIndex,
}) => {
  const { lang } = settings;
  const [domain, setDomain] = useState<'media' | 'documents'>(initialDomain);
  const [tab, setTab] = useState<OrgTab>('plan');
  const [confirmedSafe, setConfirmedSafe] = useState(false);

  React.useEffect(() => {
    if (open) {
      setDomain(initialDomain);
      setConfirmedSafe(false);
    }
  }, [open, initialDomain]);

  if (!open) return null;

  const domainPlan = planItems.filter((p) => p.domain === domain);
  const domainDupes = duplicates.filter((d) => d.domain === domain);
  const hasApplied = domainPlan.some((p) => p.applied);
  const pendingCount = domainPlan.filter((p) => !p.applied).length;

  const templates: {
    id: AppSettings['organizerTemplate'];
    titleRu: string;
    titleEn: string;
    example: string;
  }[] = [
    {
      id: 'combined',
      titleRu: 'Комбинированный (год + тема)',
      titleEn: 'Combined (Year + Topic)',
      example: '2026 / Поездки / файл',
    },
    {
      id: 'by_year',
      titleRu: 'По годам и месяцам',
      titleEn: 'By Year & Month',
      example: '2026 / 12-Дек / файл',
    },
    {
      id: 'by_topic',
      titleRu: 'По темам и проектам',
      titleEn: 'By Topic & Project',
      example: 'Ремонт дачи / файл',
    },
    {
      id: 'virtual_links',
      titleRu: 'Только ссылки (не двигать файлы)',
      titleEn: 'Virtual Index Links Only',
      example: 'Исходные папки не меняются',
    },
  ];

  return (
    <div
      role="dialog"
      aria-label={lang === 'ru' ? 'Порядок и каталогизация' : 'Smart Organizer'}
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-3 sm:p-5"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="ms-card w-full max-w-4xl max-h-[90vh] flex flex-col overflow-hidden shadow-2xl"
      >
        {/* Modal Header */}
        <div className="px-5 py-4 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="text-base font-semibold text-[var(--text-primary)]">
              {lang === 'ru'
                ? 'Умная каталогизация и общий индекс (локально на ПК)'
                : 'Smart Local Organizer & Unified LAN Index'}
            </div>
            <div className="text-xs text-[var(--text-muted)] mt-0.5">
              {lang === 'ru'
                ? 'Анализирует разбросанные папки на вашем диске, показывает план «до → после» и защищает от случайных удалений.'
                : 'Analyzes scattered local folders, previews every change before applying, and guards against accidental deletion.'}
            </div>
          </div>

          <div className="flex items-center gap-2">
            {/* Domain Switch: Media vs Documents */}
            <div className="flex items-center gap-1 p-1 rounded-lg bg-[var(--bg-subtle)]">
              <button
                type="button"
                onClick={() => setDomain('media')}
                className={`px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer ${
                  domain === 'media'
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)]'
                }`}
              >
                {lang === 'ru' ? 'Фото и видео' : 'Photos & Video'}
              </button>
              <button
                type="button"
                onClick={() => setDomain('documents')}
                className={`px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer ${
                  domain === 'documents'
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)]'
                }`}
              >
                {lang === 'ru' ? 'Документы' : 'Documents'}
              </button>
            </div>

            <button
              type="button"
              onClick={onClose}
              className="ms-btn-ghost p-2"
              aria-label="Close"
            >
              <Icon name="x" size={16} />
            </button>
          </div>
        </div>

        {/* Sub-tabs */}
        <div className="px-5 py-2.5 border-b border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-1 p-1 rounded-lg bg-[var(--bg-subtle)]">
            <button
              type="button"
              onClick={() => setTab('plan')}
              className={`px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
                tab === 'plan'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)]'
              }`}
            >
              {lang === 'ru' ? 'Шаблоны и план разбора' : 'Templates & Preview'}
            </button>
            <button
              type="button"
              onClick={() => setTab('lan_unified')}
              className={`px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
                tab === 'lan_unified'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)]'
              }`}
            >
              {lang === 'ru' ? 'Общий вид в LAN (по узлам)' : 'Unified LAN Catalog'}
            </button>
            <button
              type="button"
              onClick={() => setTab('duplicates')}
              className={`px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
                tab === 'duplicates'
                  ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                  : 'text-[var(--text-secondary)]'
              }`}
            >
              {lang === 'ru'
                ? `Дубли по сети (${domainDupes.length})`
                : `Network Duplicates (${domainDupes.length})`}
            </button>
          </div>

          <button
            type="button"
            onClick={onRebuildIndex}
            className="ms-btn-secondary text-xs py-1.5 px-3"
          >
            <Icon name="sync" size={14} />
            <span>{lang === 'ru' ? 'Перестроить индекс ссылок' : 'Rebuild Index'}</span>
          </button>
        </div>

        {/* Scrollable Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {/* TAB 1: TEMPLATES + PREVIEW PLAN + DELETE PROTECTION */}
          {tab === 'plan' && (
            <>
              {/* Template Cards */}
              <div className="space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-[var(--text-primary)]">
                    {lang === 'ru'
                      ? 'Выберите шаблон каталогизации'
                      : 'Choose Cataloging Template'}
                  </span>
                  <div className="flex items-center gap-2 text-xs">
                    <span className="text-[var(--text-muted)]">
                      {lang === 'ru' ? 'Режим:' : 'Mode:'}
                    </span>
                    <select
                      value={settings.organizerAutoMode}
                      onChange={(e) =>
                        onUpdateSettings({
                          organizerAutoMode: e.target
                            .value as AppSettings['organizerAutoMode'],
                        })
                      }
                      className="ms-select py-1 text-xs w-auto"
                    >
                      <option value="preview">
                        {lang === 'ru'
                          ? 'Всегда показывать план перед разбором'
                          : 'Always preview plan first'}
                      </option>
                      <option value="auto_new">
                        {lang === 'ru'
                          ? 'Автоматически раскладывать новые файлы'
                          : 'Auto-organize newly added files'}
                      </option>
                    </select>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
                  {templates.map((tpl) => {
                    const active = settings.organizerTemplate === tpl.id;
                    return (
                      <button
                        key={tpl.id}
                        type="button"
                        onClick={() =>
                          onUpdateSettings({ organizerTemplate: tpl.id })
                        }
                        className={`p-3 rounded-xl border text-left transition-colors cursor-pointer space-y-1 ${
                          active
                            ? 'bg-[var(--bg-active)] border-[var(--accent)]'
                            : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                        }`}
                      >
                        <div className="text-xs font-semibold text-[var(--text-primary)]">
                          {lang === 'ru' ? tpl.titleRu : tpl.titleEn}
                        </div>
                        <div className="text-[11px] font-mono text-[var(--text-muted)] truncate">
                          {tpl.example}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Safety Guard Box */}
              <div className="p-4 rounded-xl border border-[var(--status-ok)]/35 bg-[var(--status-ok-soft)] flex items-start gap-3">
                <Icon name="shield" size={18} className="text-[var(--status-ok)] mt-0.5" />
                <div className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  <strong className="text-[var(--text-primary)]">
                    {lang === 'ru'
                      ? 'Защита от случайного удаления включена: '
                      : 'Accidental deletion guard active: '}
                  </strong>
                  {lang === 'ru'
                    ? `каталогизатор никогда не стирает файлы безвозвратно. Любое перемещение можно откатить в один клик, а заменённые копии хранятся в защищённом карантине ${settings.quarantineDays} дней.`
                    : `the organizer never permanently deletes files. Every move is 1-click reversible, and replaced copies remain in protected quarantine for ${settings.quarantineDays} days.`}
                </div>
              </div>

              {/* Dry-Run Preview Table: Source -> Proposed Target */}
              <div className="rounded-xl border border-[var(--border-hairline)] overflow-hidden">
                <div className="px-4 py-2.5 bg-[var(--bg-elevated)] border-b border-[var(--border-hairline)] flex items-center justify-between text-xs">
                  <span className="font-semibold text-[var(--text-primary)]">
                    {lang === 'ru'
                      ? `Предпросмотр изменений (${domainPlan.length})`
                      : `Preview of proposed changes (${domainPlan.length})`}
                  </span>
                  <span className="text-[var(--text-muted)]">
                    {settings.organizerTemplate === 'virtual_links'
                      ? lang === 'ru'
                        ? 'Режим ссылок — диски не трогаем'
                        : 'Virtual link mode — zero disk moves'
                      : lang === 'ru'
                        ? 'Будет создан индекс + аккуратные папки'
                        : 'Updates index + structured folders'}
                  </span>
                </div>

                <div className="divide-y divide-[var(--border-hairline)]">
                  {domainPlan.map((item) => {
                    const targetPath = computeTargetPath(
                      item,
                      settings.organizerTemplate
                    );
                    return (
                      <div
                        key={item.id}
                        className="p-3.5 flex flex-col md:flex-row md:items-center justify-between gap-2 text-xs"
                      >
                        <div className="min-w-0 space-y-1">
                          <div className="font-semibold text-[var(--text-primary)] flex items-center gap-2">
                            <span>{item.fileName}</span>
                            <span className="font-normal text-[var(--text-muted)] tabular-nums">
                              · {item.sizeLabel} · {item.deviceName}
                            </span>
                          </div>
                          <div className="font-mono text-[11px] text-[var(--text-muted)] truncate">
                            {item.sourcePath}
                          </div>
                          <div className="font-mono text-[11px] text-[var(--accent)] truncate">
                            → {targetPath}
                          </div>
                        </div>

                        <div className="shrink-0 font-medium">
                          {item.applied ? (
                            <span className="text-[var(--status-ok)]">
                              {item.linkedOnly
                                ? lang === 'ru'
                                  ? 'Индексирован ссылкой'
                                  : 'Indexed via link'
                                : lang === 'ru'
                                  ? 'Упорядочен'
                                  : 'Organized'}
                            </span>
                          ) : (
                            <span className="text-[var(--text-muted)]">
                              {lang === 'ru' ? 'Готов к разбору' : 'Ready'}
                            </span>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* Explicit Confirmation & Apply / Undo Controls */}
              <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 pt-1">
                <label className="inline-flex items-center gap-2 text-xs text-[var(--text-primary)] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={confirmedSafe}
                    onChange={(e) => setConfirmedSafe(e.target.checked)}
                    className="accent-[var(--accent)] w-4 h-4"
                  />
                  <span>
                    {lang === 'ru'
                      ? 'Я проверил(а) пути назначения и подтверждаю безопасное применение'
                      : 'I reviewed target paths and confirm safe organization'}
                  </span>
                </label>

                <div className="flex items-center gap-2 shrink-0">
                  {hasApplied && (
                    <button
                      type="button"
                      onClick={() => onUndoPlan(domain)}
                      className="ms-btn-secondary text-xs"
                    >
                      <Icon name="rotate" size={14} />
                      <span>{lang === 'ru' ? 'Откатить назад' : 'Undo'}</span>
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={!confirmedSafe || pendingCount === 0}
                    onClick={() =>
                      onApplyPlan(
                        domain,
                        settings.organizerTemplate === 'virtual_links'
                      )
                    }
                    className="ms-btn-primary text-xs disabled:opacity-45 disabled:cursor-not-allowed"
                  >
                    <Icon name="check" size={14} />
                    <span>
                      {settings.organizerTemplate === 'virtual_links'
                        ? lang === 'ru'
                          ? 'Создать виртуальные ссылки'
                          : 'Create Index Links'
                        : lang === 'ru'
                          ? `Применить план (${pendingCount})`
                          : `Apply Plan (${pendingCount})`}
                    </span>
                  </button>
                </div>
              </div>
            </>
          )}

          {/* TAB 2: UNIFIED LAN CATALOG VIEW (WHICH PC HOLDS WHICH FILE) */}
          {tab === 'lan_unified' && (
            <div className="space-y-4">
              <div className="text-xs text-[var(--text-secondary)] leading-relaxed">
                {lang === 'ru'
                  ? 'Общий каталог объединяет индексы всех доверенных узлов семьи в одну витрину, но вы всегда видите, на каком именно компьютере или телефоне физически хранится каждый файл.'
                  : 'The unified LAN catalog merges indexes from all trusted family nodes into one view while showing exactly which computer holds each file.'}
              </div>

              <div className="rounded-xl border border-[var(--border-hairline)] overflow-x-auto">
                <table className="w-full text-left border-collapse text-xs">
                  <thead>
                    <tr className="border-b border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-muted)]">
                      <th className="py-2.5 px-4">{lang === 'ru' ? 'Файл в общем каталоге' : 'Catalog File'}</th>
                      <th className="py-2.5 px-3">{lang === 'ru' ? 'Категория / Тема' : 'Topic'}</th>
                      <th className="py-2.5 px-3">{lang === 'ru' ? 'Физический узел' : 'Hosted On'}</th>
                      <th className="py-2.5 px-4 text-right">{lang === 'ru' ? 'Размер' : 'Size'}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-[var(--border-hairline)]">
                    {planItems.map((it) => (
                      <tr key={it.id} className="hover:bg-[var(--bg-hover)]">
                        <td className="py-3 px-4">
                          <div className="font-semibold text-[var(--text-primary)]">
                            {it.fileName}
                          </div>
                          <div className="text-[11px] font-mono text-[var(--text-muted)]">
                            {it.sourcePath}
                          </div>
                        </td>
                        <td className="py-3 px-3 text-[var(--text-secondary)]">
                          {it.year} · {it.topic}
                        </td>
                        <td className="py-3 px-3">
                          <span className="inline-flex items-center gap-1.5 font-medium text-[var(--accent)]">
                            <Icon name="device" size={13} />
                            <span>{it.deviceName}</span>
                          </span>
                        </td>
                        <td className="py-3 px-4 text-right tabular-nums text-[var(--text-primary)]">
                          {it.sizeLabel}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 3: CROSS-DEVICE DUPLICATES BY SHA-256 */}
          {tab === 'duplicates' && (
            <div className="space-y-4">
              {/* Configurable Duplicate Policy */}
              <div className="p-4 rounded-xl bg-[var(--bg-elevated)] border border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                <div>
                  <div className="text-xs font-semibold text-[var(--text-primary)]">
                    {lang === 'ru'
                      ? 'Поведение при обнаружении дублей (SHA-256)'
                      : 'Duplicate Detection Policy (SHA-256)'}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru'
                      ? 'Настройте, предлагать ли очистку/ссылки или просто информировать.'
                      : 'Choose whether to suggest link replacement / cleanup or notify only.'}
                  </div>
                </div>
                <select
                  value={settings.duplicatePolicy}
                  onChange={(e) =>
                    onUpdateSettings({
                      duplicatePolicy: e.target
                        .value as AppSettings['duplicatePolicy'],
                    })
                  }
                  className="ms-select text-xs sm:w-64"
                >
                  <option value="suggest_action">
                    {lang === 'ru'
                      ? 'Предлагать замену на ссылку / карантин'
                      : 'Suggest link replacement / quarantine'}
                  </option>
                  <option value="notify_only">
                    {lang === 'ru'
                      ? 'Только показывать дубли (без предложений)'
                      : 'Show duplicates only (no actions)'}
                  </option>
                  <option value="silent">
                    {lang === 'ru'
                      ? 'Не беспокоить уведомлениями о дублях'
                      : 'Silent (ignore duplicates)'}
                  </option>
                </select>
              </div>

              {domainDupes.map((group) => (
                <div
                  key={group.id}
                  className="rounded-xl border border-[var(--border-hairline)] overflow-hidden"
                >
                  <div className="px-4 py-3 bg-[var(--bg-elevated)] border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2 text-xs">
                    <div className="font-semibold text-[var(--text-primary)]">
                      {group.fileName}
                      <span className="font-normal text-[var(--text-muted)] ml-2 tabular-nums">
                        {group.sizeLabel} · {group.copies.length}{' '}
                        {lang === 'ru' ? 'копии' : 'copies'}
                      </span>
                    </div>
                    <span className="font-mono text-[11px] text-[var(--text-muted)]">
                      SHA-256: {group.sha256.slice(0, 14)}
                    </span>
                  </div>

                  <div className="divide-y divide-[var(--border-hairline)]">
                    {group.copies.map((cp) => (
                      <div
                        key={cp.id}
                        className="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3 text-xs"
                      >
                        <div className="min-w-0 space-y-0.5">
                          <div className="font-medium text-[var(--text-primary)] flex items-center gap-2">
                            <span>{cp.deviceName}</span>
                            {cp.isPrimary && (
                              <span className="text-[11px] text-[var(--status-ok)] font-semibold">
                                · {lang === 'ru' ? 'Основной оригинал' : 'Primary Original'}
                              </span>
                            )}
                            {cp.status === 'linked' && (
                              <span className="text-[11px] text-[var(--accent)] font-semibold">
                                · {lang === 'ru' ? 'Заменено на ссылку' : 'Replaced with link'}
                              </span>
                            )}
                            {cp.status === 'quarantined' && (
                              <span className="text-[11px] text-[var(--status-warn)] font-semibold">
                                · {lang === 'ru' ? 'В карантине (30 дн.)' : 'In Quarantine (30d)'}
                              </span>
                            )}
                          </div>
                          <div className="font-mono text-[11px] text-[var(--text-muted)] truncate">
                            {cp.path}
                          </div>
                        </div>

                        {!cp.isPrimary && settings.duplicatePolicy !== 'notify_only' && (
                          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                            {cp.status === 'active' ? (
                              <>
                                <button
                                  type="button"
                                  onClick={() =>
                                    onResolveDuplicateCopy(group.id, cp.id, 'linked')
                                  }
                                  className="ms-btn-secondary text-[11px] py-1 px-2.5"
                                >
                                  {lang === 'ru'
                                    ? 'Оставить ссылку'
                                    : 'Keep Link Only'}
                                </button>
                                <button
                                  type="button"
                                  onClick={() =>
                                    onResolveDuplicateCopy(
                                      group.id,
                                      cp.id,
                                      'quarantined'
                                    )
                                  }
                                  className="ms-btn-secondary text-[11px] py-1 px-2.5 text-[var(--status-warn)]"
                                >
                                  {lang === 'ru'
                                    ? 'В карантин (30 дн.)'
                                    : 'Quarantine (30d)'}
                                </button>
                              </>
                            ) : (
                              <button
                                type="button"
                                onClick={() =>
                                  onResolveDuplicateCopy(group.id, cp.id, 'active')
                                }
                                className="ms-btn-ghost text-[11px] py-1 px-2"
                              >
                                {lang === 'ru' ? 'Восстановить копию' : 'Restore copy'}
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
