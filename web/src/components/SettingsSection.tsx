import { AnalyticsPanel } from './AnalyticsPanel';
import { AppLogPanel } from './AppLogPanel';
import { ReleaseBadge } from './ReleaseBadge';
import { OfflineUpdate, updateError as updateErrorText } from './OfflineUpdate';
import { InstallStatus, installerRunText, useInstallerRun } from './InstallNotice';
import { AppControls } from './AppControls';
import { TrashedChats } from './TrashedChats';
import { ParentPanel } from './ParentPanel';
import { AccessPanel } from './AccessPanel';
import { RemoteControlPanel } from './RemoteControlPanel';
import { TipsToggle } from './Tips';
import { NetworkSecurityPanel } from './NetworkSecurityPanel';
import React, { useEffect, useRef, useState } from 'react';
import { ApiError, nodeApi } from '../api';
import { errorText, techDetailsOn } from '../lib/humanError';
import { notifyError, ToastKind } from '../lib/notify';
import { SoftNotice } from './SoftNotice';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';
import {
  AppSettings,
  AudioDeviceOption,

  MobileNavLabelsMode,
  SectionId,
  UiDensityMode,
  WorkspaceWidthMode,
  ThemeId,
  GlassMode, ThemeTone,
  UiDepthMode,
  UiShell,
} from '../types';
import { THEMES, tr } from '../i18n';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';
import { SHELL_OPTIONS, ShellPreviewThumb } from './ShellSwitcher';
import { AmbientSettings } from './ambient/AmbientSettings';
import { APP_VERSION, BUILD_TIME } from '../data/seedData';
import { WhatsNew } from './WhatsNew';
import { AudioDevicesPanel } from './AudioDevicesPanel';
import { AccordionCard } from './settings/AccordionCard';
import { Segmented, choice, segment } from './settings/Segmented';
import { SETTINGS_SEARCH_ENTRIES, type SettingsBlock, type SettingsSearchEntry, type SettingsTab } from './settings/search';
import { getFontOption, resolveUiScalePercent } from '../data/fontCatalog';
import { FontAndScaleControls } from './FontAndScaleControls';
import { VideoSourcesPanel } from './VideoSourcesPanel';
import { ConverterOffer } from './cinema/ConverterOffer';
import { EngineSettings } from './cinema/EngineSettings';
import { applyUpdate, checkUpdate, UpdateInfo } from '../api';

interface SettingsSectionProps {
  settings: AppSettings;
  audioDevices: AudioDeviceOption[];
  eqBands: number[];
  eqPreset: string;
  bassBoost: boolean;
  normalizeAudio: boolean;
  onChangeEqBand: (index: number, value: number) => void;
  onSelectEqPreset: (preset: string) => void;
  onToggleBassBoost: () => void;
  onToggleNormalize: () => void;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onScanDevices: () => void;
  onTestSpeaker: (deviceId: string) => void;
  onNotify: (msg: string, kind?: ToastKind) => void;
  /** Простой вид сейчас включён (вручную или сам на телефоне). */
  effectiveSimpleView: boolean;
  /** С какой вкладки открыть (например, из «Кинотеатра» — «Источники видео»). */
  initialTab?: 'video' | 'about';
  /** Растёт при каждой просьбе открыть вкладку, когда настройки уже на экране. */
  tabRequest?: number;
  /** Оболочка, действующая сейчас (с учётом ширины экрана). */
  activeShell: UiShell;
  isPhone: boolean;
  onSelectShell: (shell: UiShell) => void;
  onOpenHome: () => void;
}

const HIDEABLE_SECTIONS: SectionId[] = ['media', 'cinema', 'files', 'explorer', 'workspace', 'backups', 'help'];

export const SettingsSection: React.FC<SettingsSectionProps> = ({
  settings,
  audioDevices,
  eqBands,
  eqPreset,
  bassBoost,
  normalizeAudio,
  onChangeEqBand,
  onSelectEqPreset,
  onToggleBassBoost,
  onToggleNormalize,
  onUpdate,
  onScanDevices,
  onTestSpeaker,
  onNotify,
  effectiveSimpleView,
  initialTab,
  tabRequest,
  activeShell,
  isPhone,
  onSelectShell,
  onOpenHome,
}) => {
  const { lang } = settings;
  const [tab, setTab] = useState<SettingsTab>(initialTab ?? 'devices');
  useEffect(() => {
    if (tabRequest && initialTab) setTab(initialTab);
  }, [tabRequest]);
  /** Детский профиль: обновление и прочее «взрослое» узел всё равно не выполнит, кнопку не показываем. */
  const childProfile = useDeviceRole().child;
  const [proxyDraft, setProxyDraft] = useState(settings.proxyUrl);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateError, setUpdateError] = useState<string>('');
  const [updateApplying, setUpdateApplying] = useState(false);
  const [shortcutsBusy, setShortcutsBusy] = useState(false);
  /** Установленная в Program Files программа обновляется установщиком: ждём ответа в окне UAC. */
  const { run: installerRun, watch: watchInstaller } = useInstallerRun();
  const installerText = installerRunText(installerRun, lang === 'ru');
  const installerBusy = installerRun?.state === 'waiting' || installerRun?.state === 'installing';
  /** Проверка обновлений ходит в интернет: при сбое спокойно объясняем причину, без кодов. */
  const updateMessage = (err: unknown): string => {
    if (err instanceof ApiError && err.status === 0) return errorText(err, 'update');
    const base =
      lang === 'ru'
        ? 'Не получилось проверить обновления. Возможно, нет интернета. Попробуйте позже'
        : 'Could not check for updates. There may be no internet connection. Try again later';
    return techDetailsOn() && err instanceof ApiError ? `${base} (HTTP ${err.status}${err.serverText ? ': ' + err.serverText : ''})` : base;
  };

  const lightThemes = THEMES.filter((t) => t.mode === 'light');
  const darkThemes = THEMES.filter((t) => t.mode === 'dark');
  const isDarkMode = darkThemes.some((t) => t.id === settings.theme);
  const glassMode: GlassMode = settings.glassMode ?? (settings.cardBlur ? 'frosted' : 'solid');
  const glassBlocked = resolveUiScalePercent(settings.uiScale, settings.scale) >= 150;
  // Выбор тем открывается на группе текущей темы.
  const [themeGroup, setThemeGroup] = useState<'light' | 'dark'>(isDarkMode ? 'dark' : 'light');
  useEffect(() => setThemeGroup(isDarkMode ? 'dark' : 'light'), [isDarkMode]);

  // Свёрнутые блоки: по умолчанию все закрыты.
  const [openBlocks, setOpenBlocks] = useState<Partial<Record<SettingsBlock, boolean>>>({});
  const toggleBlock = (key: SettingsBlock) => setOpenBlocks((prev) => ({ ...prev, [key]: !prev[key] }));
  const block = (key: SettingsBlock) => ({ open: Boolean(openBlocks[key]), onToggle: () => toggleBlock(key) });

  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    if (searchOpen) searchInputRef.current?.focus();
  }, [searchOpen]);
  const closeSearch = () => {
    setSearchQuery('');
    setSearchOpen(false);
  };
  const androidSettings = typeof window.__dppScanner?.openSettings === 'function';
  const query = searchQuery.trim().toLowerCase();
  const jumpToSetting = (entry: SettingsSearchEntry) => {
    setTab(entry.tab);
    if (entry.section) setOpenBlocks((prev) => ({ ...prev, [entry.section!]: true }));
    closeSearch();
  };

  const toggleHiddenSection = (sec: SectionId) => {
    const exists = settings.hiddenSections.includes(sec);
    const next = exists
      ? settings.hiddenSections.filter((s) => s !== sec)
      : [...settings.hiddenSections, sec];
    onUpdate({ hiddenSections: next });
  };

  const tabs: { id: SettingsTab; label: string }[] = [
    { id: 'devices', label: tr(lang, 'setDevices') },
    { id: 'video', label: lang === 'ru' ? 'Видео' : 'Video' },
    { id: 'appearance', label: tr(lang, 'setAppearance') },
    { id: 'typography', label: tr(lang, 'setTypography') },
    { id: 'security', label: tr(lang, 'setSecurity') },
    { id: 'general', label: tr(lang, 'setGeneral') },
    { id: 'advanced', label: tr(lang, 'setAdvanced') },
    { id: 'about', label: tr(lang, 'setAbout') },
  ];
  const tabLabel = (id: SettingsTab) => tabs.find((t) => t.id === id)?.label ?? '';

  const searchResults = query
    ? SETTINGS_SEARCH_ENTRIES.filter(
        (e) =>
          !(e.adultOnly && childProfile) &&
          !(e.androidOnly && !androidSettings) &&
          `${e.titleRu} ${e.titleEn} ${tabLabel(e.tab)} ${e.keywords}`.toLowerCase().includes(query),
      ).slice(0, 7)
    : [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-start sm:items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold text-[var(--text-primary)]">{tr(lang, 'setTitle')}</h1>
          <p className="text-sm text-[var(--text-secondary)]">{tr(lang, 'setDesc')}</p>
        </div>
        {!searchOpen && (
          <button
            type="button"
            data-testid="settings-search-toggle"
            onClick={() => setSearchOpen(true)}
            className="inline-flex items-center gap-2 px-3 py-1.5 min-h-[44px] sm:min-h-0 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:border-[var(--border-strong)] transition-colors cursor-pointer shrink-0"
          >
            <Icon name="search" size={14} className="text-[var(--text-muted)]" />
            <span>{lang === 'ru' ? 'Поиск по настройкам…' : 'Search settings…'}</span>
          </button>
        )}
      </div>
      <ChildModeNotice lang={lang} place="settings" />

      {searchOpen && (
        <div className="relative" data-testid="settings-search-panel">
          <div className="flex items-center gap-2 px-3 py-2 rounded-xl border border-[var(--accent)] bg-[var(--bg-surface)] shadow-sm">
            <Icon name="search" size={15} className="text-[var(--accent)] shrink-0" />
            <input
              ref={searchInputRef}
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') closeSearch();
                else if (e.key === 'Enter' && searchResults.length > 0) jumpToSetting(searchResults[0]);
              }}
              aria-label={lang === 'ru' ? 'Поиск по настройкам' : 'Search settings'}
              placeholder={lang === 'ru' ? 'Например: прокси, тема, декор, шрифт, 2FA…' : 'e.g. proxy, theme, decor, font, 2FA…'}
              className="flex-1 min-w-0 bg-transparent text-xs sm:text-sm text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
            />
            <button
              type="button"
              aria-label={lang === 'ru' ? 'Закрыть поиск' : 'Close search'}
              onClick={closeSearch}
              className="p-1 rounded-md text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer"
            >
              <Icon name="x" size={14} />
            </button>
          </div>
          {query && (
            <div className="mt-1.5 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] shadow-lg overflow-hidden divide-y divide-[var(--border-hairline)]">
              {searchResults.length > 0 ? (
                searchResults.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    data-settings-result={entry.id}
                    onClick={() => jumpToSetting(entry)}
                    className="w-full px-3.5 py-2.5 flex items-center justify-between gap-3 text-left hover:bg-[var(--bg-elevated)] transition-colors cursor-pointer"
                  >
                    <span className="text-xs font-medium text-[var(--text-primary)] min-w-0 break-words">
                      {lang === 'ru' ? entry.titleRu : entry.titleEn}
                    </span>
                    <span className="text-[11px] text-[var(--text-muted)] shrink-0">{tabLabel(entry.tab)}</span>
                  </button>
                ))
              ) : (
                <div className="px-3.5 py-2.5 text-xs text-[var(--text-muted)]">
                  {lang === 'ru' ? 'Ничего не найдено' : 'No matching settings'}
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* Internal Settings Navigation: с 768 px вкладки переносятся в строки */}
      <ScrollTabs lang={lang} wrapFrom="md">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            data-active={tab === t.id}
            onClick={() => setTab(t.id)}
            className={`px-3 py-2 rounded-lg text-xs font-medium transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              tab === t.id
                ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
            }`}
          >
            {t.label}
          </button>
        ))}
      </ScrollTabs>

      {/* TAB 0: AUDIO & VIDEO DEVICES + EQUALIZER */}
      {tab === 'devices' && (
        <AudioDevicesPanel
          settings={settings}
          audioDevices={audioDevices}
          eqBands={eqBands}
          eqPreset={eqPreset}
          bassBoost={bassBoost}
          normalizeAudio={normalizeAudio}
          onChangeEqBand={onChangeEqBand}
          onSelectEqPreset={onSelectEqPreset}
          onToggleBassBoost={onToggleBassBoost}
          onToggleNormalize={onToggleNormalize}
          onUpdate={onUpdate}
          onScanDevices={onScanDevices}
          onTestSpeaker={onTestSpeaker}
          onNotify={onNotify}
        />
      )}

      {/* TAB 1: APPEARANCE */}
      {tab === 'appearance' && (
        <div className="space-y-4">
          {/* Строка о шрифте: всё управление на вкладке «Шрифты» */}
          <button
            type="button"
            onClick={() => setTab('typography')}
            className="ms-card w-full px-5 py-3 flex items-center justify-between gap-3 text-left cursor-pointer hover:bg-[var(--bg-elevated)]/60 transition-colors"
            data-testid="font-summary-link"
          >
            <span className="flex items-center gap-2.5 min-w-0 text-xs">
              <Icon name="sliders" size={14} className="text-[var(--accent)] shrink-0" />
              <span className="font-medium text-[var(--text-primary)] break-words">
                {lang === 'ru'
                  ? `Шрифт: ${getFontOption(settings.fontFamily).nameRu} · ${resolveUiScalePercent(settings.uiScale, settings.scale)} %`
                  : `Font: ${getFontOption(settings.fontFamily).nameEn} · ${resolveUiScalePercent(settings.uiScale, settings.scale)}%`}
              </span>
              {effectiveSimpleView && (
                <span className="text-[11px] text-[var(--text-muted)] hidden sm:inline">
                  {lang === 'ru' ? '· Простой вид' : '· Simple view'}
                </span>
              )}
            </span>
            <span className="inline-flex items-center gap-1 text-xs font-medium text-[var(--accent)] shrink-0">
              <span>{lang === 'ru' ? 'Изменить' : 'Edit'}</span>
              <Icon name="chevron-right" size={14} />
            </span>
          </button>

          {/* Оболочка и компоновка одной карточкой */}
          <section className="ms-card p-5 space-y-4" data-testid="layout-settings">
            <div className="space-y-3" data-testid="shell-settings">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Оболочка и компоновка' : 'Shell & layout'}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {activeShell === 'launcher' && (
                    <button type="button" onClick={onOpenHome} className="ms-btn-secondary text-[11px] py-1 px-2.5">
                      <Icon name="grid" size={12} />
                      <span>{lang === 'ru' ? 'Открыть плитки' : 'Open tiles'}</span>
                    </button>
                  )}
                  <span className="text-[11px] text-[var(--text-muted)]">
                    {isPhone
                      ? lang === 'ru' ? 'Сохраняется отдельно для телефона' : 'Saved separately for phones'
                      : lang === 'ru' ? 'Переключается мгновенно' : 'Switches immediately'}
                  </span>
                </div>
              </div>
              <div role="group" aria-label={lang === 'ru' ? 'Оболочка интерфейса' : 'Interface layout'} className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                {SHELL_OPTIONS.map((opt) => {
                  const active = activeShell === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      data-testid={`shell-card-${opt.id}`}
                      aria-pressed={active}
                      onClick={() => onSelectShell(opt.id)}
                      className={`p-2.5 rounded-xl border text-left transition-colors cursor-pointer space-y-1.5 ${
                        active
                          ? 'border-[var(--accent)] bg-[var(--bg-active)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)]'
                      }`}
                    >
                      <ShellPreviewThumb mode={opt.id} active={active} />
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-semibold text-[var(--text-primary)]">{lang === 'ru' ? opt.labelRu : opt.labelEn}</span>
                        {active && <Icon name="check" size={14} className="text-[var(--accent)] shrink-0" />}
                      </div>
                      <p className="text-[11px] text-[var(--text-muted)] leading-snug">{lang === 'ru' ? opt.descRu : opt.descEn}</p>
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="pt-3 border-t border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-3 min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-medium text-[var(--text-secondary)]">{lang === 'ru' ? 'Плотность' : 'Density'}</span>
                  <Segmented
                    label={lang === 'ru' ? 'Плотность карточек' : 'Card density'}
                    value={settings.uiDensity ?? 'normal'}
                    onChange={(uiDensity: UiDensityMode) => onUpdate({ uiDensity })}
                    options={[
                      { id: 'compact', text: lang === 'ru' ? 'Плотная' : 'Compact' },
                      { id: 'normal', text: lang === 'ru' ? 'Обычная' : 'Normal' },
                      { id: 'comfortable', text: lang === 'ru' ? 'Просторно' : 'Spacious' },
                    ]}
                  />
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-medium text-[var(--text-secondary)]">{lang === 'ru' ? 'Объём' : 'Depth'}</span>
                  <Segmented
                    label={lang === 'ru' ? 'Объём' : 'Depth'}
                    value={settings.uiDepth ?? 'elevated'}
                    onChange={(uiDepth: UiDepthMode) => onUpdate({ uiDepth })}
                    optionAttr="data-depth-option"
                    options={[
                      { id: 'flat', text: lang === 'ru' ? 'Плоский' : 'Flat' },
                      { id: 'elevated', text: lang === 'ru' ? 'Объёмный' : 'Elevated' },
                      { id: 'expressive', text: lang === 'ru' ? 'Выраженный' : 'Expressive' },
                    ]}
                  />
                </div>
              </div>
              <button
                type="button"
                aria-expanded={Boolean(openBlocks.layoutExtra)}
                data-testid="layout-extra-toggle"
                onClick={() => toggleBlock('layoutExtra')}
                className="inline-flex items-center gap-1.5 min-h-[44px] sm:min-h-0 text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer self-start sm:self-auto shrink-0"
              >
                <span>{lang === 'ru' ? 'Дополнительно' : 'More options'}</span>
                <Icon name="chevron-down" size={14} className={`transition-transform duration-150 ${openBlocks.layoutExtra ? 'rotate-180' : ''}`} />
              </button>
            </div>

            {openBlocks.layoutExtra && (
              <div className="pt-3 border-t border-[var(--border-hairline)] grid grid-cols-1 md:grid-cols-2 gap-3.5">
                <div className="space-y-1.5">
                  <div className="text-xs text-[var(--text-secondary)]">{lang === 'ru' ? 'Оболочка для телефона (< 1024 px)' : 'Phone shell (< 1024 px)'}</div>
                  <div role="group" aria-label={lang === 'ru' ? 'Оболочка для телефона' : 'Phone shell'} className="grid grid-cols-3 gap-1.5">
                    {(
                      [
                        { id: 'same', ru: 'Как на ПК', en: 'Same as PC' },
                        { id: 'classic', ru: 'Классика', en: 'Classic' },
                        { id: 'launcher', ru: 'Плитки', en: 'Tiles' },
                      ] as const
                    ).map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        data-shell-option={m.id}
                        aria-pressed={settings.mobileUiShell === m.id}
                        onClick={() => onUpdate({ mobileUiShell: m.id })}
                        className={choice(settings.mobileUiShell === m.id)}
                      >
                        {lang === 'ru' ? m.ru : m.en}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="space-y-1.5">
                  <div className="text-xs text-[var(--text-secondary)]">{lang === 'ru' ? 'Рабочая область (ПК)' : 'Workspace width (desktop)'}</div>
                  <div className="grid grid-cols-2 gap-1.5">
                    {(
                      [
                        { id: 'normal', ru: 'Обычная (1280px)', en: 'Standard (1280px)' },
                        { id: 'wide', ru: 'Широкая (1720px)', en: 'Wide (1720px)' },
                      ] as { id: WorkspaceWidthMode; ru: string; en: string }[]
                    ).map((w) => (
                      <button
                        key={w.id}
                        type="button"
                        onClick={() => onUpdate({ workspaceWidth: w.id })}
                        aria-pressed={(settings.workspaceWidth ?? 'normal') === w.id}
                        className={choice((settings.workspaceWidth ?? 'normal') === w.id)}
                      >
                        {lang === 'ru' ? w.ru : w.en}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="space-y-1.5">
                  <div className="text-xs text-[var(--text-secondary)]">{lang === 'ru' ? 'Нижнее меню на телефоне' : 'Mobile bottom nav labels'}</div>
                  <div className="grid grid-cols-3 gap-1.5">
                    {(
                      [
                        { id: 'auto', ru: 'Авто', en: 'Auto' },
                        { id: 'show', ru: 'С подписью', en: 'Labels' },
                        { id: 'icons', ru: 'Иконки', en: 'Icons' },
                      ] as { id: MobileNavLabelsMode; ru: string; en: string }[]
                    ).map((l) => (
                      <button
                        key={l.id}
                        type="button"
                        onClick={() => onUpdate({ mobileNavLabels: l.id })}
                        aria-pressed={(settings.mobileNavLabels ?? 'auto') === l.id}
                        className={choice((settings.mobileNavLabels ?? 'auto') === l.id)}
                      >
                        {lang === 'ru' ? l.ru : l.en}
                      </button>
                    ))}
                  </div>
                </div>

                <label className="flex items-center justify-between gap-3 p-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] cursor-pointer">
                  <div className="min-w-0">
                    <div className="text-xs font-medium text-[var(--text-primary)]">{lang === 'ru' ? 'Компактная боковая панель' : 'Collapsed sidebar rail'}</div>
                    <div className="text-[11px] text-[var(--text-muted)]">{lang === 'ru' ? 'Узкая полоса иконок в «Классике»' : 'Narrow icon rail in Classic shell'}</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={Boolean(settings.sidebarCollapsed)}
                    onChange={(e) => onUpdate({ sidebarCollapsed: e.target.checked })}
                    className="accent-[var(--accent)] w-4 h-4 shrink-0"
                  />
                </label>
              </div>
            )}
          </section>

          {/* Только в приложении Android: настройки самой системы, которых нет в веб-интерфейсе */}
          {androidSettings && (
            <section className="ms-card p-5 space-y-3" data-testid="android-settings">
              <div>
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Настройки на этом телефоне' : 'Settings on this phone'}
                </div>
                <div className="text-xs text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Запуск после перезагрузки, батарея, мобильная сеть, папка для копий, разрешения и сканер.'
                    : 'Start after reboot, battery, mobile network, backup folder, permissions and scanner.'}
                </div>
              </div>
              <button type="button" className="ms-btn-secondary min-h-[44px]" onClick={() => window.__dppScanner?.openSettings?.()}>
                {lang === 'ru' ? 'Открыть настройки Android' : 'Open Android settings'}
              </button>
            </section>
          )}

          <AmbientSettings settings={settings} onUpdate={onUpdate} {...block('decor')} />

          {/* Язык и гамма */}
          <section className="ms-card p-5 space-y-4" data-testid="depth-settings">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <div className="text-sm font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Язык и гамма' : 'Language & tone'}</div>
                <div className="text-xs text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Язык интерфейса переключается мгновенно без перезагрузки.'
                    : 'Interface language switches immediately without reloading.'}
                </div>
              </div>
              <div className="self-start sm:self-auto">
                <Segmented
                  label={lang === 'ru' ? 'Язык интерфейса' : 'Interface language'}
                  value={lang}
                  onChange={(next: 'ru' | 'en') => onUpdate({ lang: next })}
                  options={[
                    { id: 'ru', text: 'Русский' },
                    { id: 'en', text: 'English' },
                  ]}
                />
              </div>
            </div>

            <div className="pt-4 border-t border-[var(--border-hairline)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <div className="text-xs font-semibold text-[var(--text-primary)] inline-flex items-center gap-1.5">
                  <Icon name={isDarkMode ? 'moon' : 'sun'} size={14} className="text-[var(--accent)]" />
                  <span>{lang === 'ru' ? 'Тон и контраст гаммы' : 'Palette tone & contrast'}</span>
                </div>
                <div className="text-xs text-[var(--text-muted)]">
                  {isDarkMode
                    ? lang === 'ru'
                      ? 'Слегка осветляет или углубляет тёмную тему и чёткость рамок.'
                      : 'Lightens or deepens dark themes along with border crispness.'
                    : lang === 'ru'
                      ? 'Регулирует сочность фона, карточек и чёткость текста в светлых темах.'
                      : 'Adjusts background richness, card lift and text crispness in light themes.'}
                </div>
              </div>
              <div className="self-start sm:self-auto">
                <Segmented
                  label={lang === 'ru' ? 'Тон и контраст гаммы' : 'Palette tone & contrast'}
                  value={settings.themeTone ?? 'balanced'}
                  onChange={(themeTone: ThemeTone) => onUpdate({ themeTone })}
                  optionAttr="data-tone-option"
                  options={
                    isDarkMode
                      ? [
                          { id: 'soft', text: lang === 'ru' ? 'Светлее' : 'Lighter' },
                          { id: 'balanced', text: lang === 'ru' ? 'Стандарт' : 'Standard' },
                          { id: 'rich', text: lang === 'ru' ? 'Глубокий' : 'Deep' },
                        ]
                      : [
                          { id: 'soft', text: lang === 'ru' ? 'Мягкий' : 'Soft' },
                          { id: 'balanced', text: lang === 'ru' ? 'Сочный' : 'Balanced' },
                          { id: 'rich', text: lang === 'ru' ? 'Контрастный' : 'Crisp' },
                        ]
                  }
                />
              </div>
            </div>

            <div className="p-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-2.5 min-w-0">
              <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                <div className="min-w-0">
                  <div className="text-xs font-medium text-[var(--text-primary)]">{lang === 'ru' ? 'Стекло и прозрачность' : 'Glass & translucency'}</div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Полупрозрачные карточки и панели с размытием. На слабом компьютере может тормозить.' : 'Translucent, blurred cards and panels. May slow down a weak computer.'}
                  </div>
                </div>
                <div className="inline-flex flex-wrap self-start sm:self-auto p-1 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)] max-w-full">
                  {(
                    [
                      { id: 'solid', ru: 'Плотный', en: 'Solid' },
                      { id: 'frosted', ru: 'Матовое', en: 'Frosted' },
                      { id: 'liquid', ru: 'Жидкое стекло', en: 'Liquid glass' },
                    ] as { id: GlassMode; ru: string; en: string }[]
                  ).map((g) => (
                    <button
                      key={g.id}
                      type="button"
                      data-testid={`glass-preset-${g.id}`}
                      aria-pressed={glassMode === g.id}
                      disabled={glassBlocked && g.id !== 'solid'}
                      onClick={() => onUpdate({ glassMode: g.id, cardBlur: false })}
                      className={`${segment(glassMode === g.id)} disabled:opacity-40 disabled:cursor-not-allowed`}
                    >
                      {lang === 'ru' ? g.ru : g.en}
                    </button>
                  ))}
                </div>
              </div>
              {glassBlocked ? (
                <div data-testid="glass-scale-notice" className="text-[11px] text-[var(--status-warn)]">
                  {lang === 'ru' ? 'При масштабе 150% и крупнее стекло выключается само, чтобы текст оставался чётким.' : 'At 150% scale and above glass is turned off to keep text crisp.'}
                </div>
              ) : (
                glassMode !== 'solid' && (
                  <label className="flex items-center gap-3 text-xs text-[var(--text-secondary)]">
                    <span className="shrink-0">{lang === 'ru' ? 'Сила эффекта' : 'Effect strength'}</span>
                    <input
                      type="range"
                      data-testid="glass-intensity-slider"
                      min={20}
                      max={100}
                      step={5}
                      value={settings.glassIntensity ?? 65}
                      onChange={(e) => onUpdate({ glassIntensity: Number(e.target.value) })}
                      className="flex-1 min-w-0 accent-[var(--accent)] cursor-pointer"
                    />
                    <span className="w-9 text-right tabular-nums font-semibold text-[var(--text-primary)]">{settings.glassIntensity ?? 65}%</span>
                  </label>
                )
              )}
              <div className="ms-glass-preview-canvas rounded-xl p-3 border border-[var(--border-hairline)]" data-testid="depth-tone-preview">
                <div className="ms-card p-3 space-y-2 max-w-sm">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Пример карточки' : 'Sample card'}</span>
                    <span className="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-[var(--accent-soft)] text-[var(--accent)]">{lang === 'ru' ? 'Активно' : 'Active'}</span>
                  </div>
                  <div className="ms-input !py-1.5 !text-[11px]">{lang === 'ru' ? 'Поле ввода…' : 'Input field…'}</div>
                  <span className="ms-btn-primary text-[11px]">{lang === 'ru' ? 'Кнопка' : 'Button'}</span>
                </div>
              </div>
            </div>
          </section>

          {/* Выбор темы: светлые и тёмные на одном месте */}
          <section className="ms-card p-5 space-y-3.5" data-testid="theme-picker-card">
            <div className="flex flex-wrap items-center justify-between gap-2.5">
              <div className="text-sm font-semibold text-[var(--text-primary)]">{lang === 'ru' ? 'Темы оформления' : 'Color themes'}</div>
              <div className="inline-flex p-1 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-hairline)]">
                {(
                  [
                    { id: 'light', icon: 'sun', text: lang === 'ru' ? `Светлые (${lightThemes.length})` : `Light (${lightThemes.length})` },
                    { id: 'dark', icon: 'moon', text: lang === 'ru' ? `Тёмные (${darkThemes.length})` : `Dark (${darkThemes.length})` },
                  ] as const
                ).map((g) => (
                  <button
                    key={g.id}
                    type="button"
                    data-testid={`theme-tab-${g.id}`}
                    aria-pressed={themeGroup === g.id}
                    onClick={() => setThemeGroup(g.id)}
                    className={`${segment(themeGroup === g.id)} inline-flex items-center gap-1.5`}
                  >
                    <Icon name={g.icon} size={13} />
                    <span>{g.text}</span>
                  </button>
                ))}
              </div>
            </div>

            <div className="grid grid-cols-2 sm:grid-cols-3 gap-2.5">
              {(themeGroup === 'light' ? lightThemes : darkThemes).map((th) => {
                const active = settings.theme === th.id;
                const light = themeGroup === 'light';
                return (
                  <button
                    key={th.id}
                    type="button"
                    data-theme-option={th.id}
                    aria-pressed={active}
                    onClick={() => onUpdate({ theme: th.id as ThemeId })}
                    className={`p-2.5 rounded-xl border text-left transition-all cursor-pointer space-y-2 min-w-0 ${
                      active ? 'border-[var(--accent)] ring-2 ring-[var(--accent-soft)]' : 'border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                    }`}
                    style={{ backgroundColor: th.canvas }}
                  >
                    <div
                      className="h-10 rounded-lg border px-2 py-1.5 flex items-center gap-2"
                      style={{ backgroundColor: th.surface, borderColor: light ? 'rgba(0,0,0,0.09)' : 'rgba(255,255,255,0.12)' }}
                    >
                      <div className="w-3 h-full rounded-sm shrink-0" style={{ backgroundColor: th.canvas }} />
                      <div className="space-y-1 flex-1 min-w-0">
                        <div className={`h-1.5 w-11 max-w-full rounded-full ${light ? 'bg-slate-800/75' : 'bg-slate-100/80'}`} />
                        <div className={`h-1 w-8 max-w-full rounded-full ${light ? 'bg-slate-500/45' : 'bg-slate-400/50'}`} />
                      </div>
                      <span className="w-5 h-5 rounded-md shrink-0" style={{ backgroundColor: th.accent }} />
                    </div>
                    <div className="flex items-center justify-between gap-1.5">
                      <span className={`text-[11px] font-semibold break-words min-w-0 ${light ? 'text-slate-900' : 'text-slate-100'}`}>
                        {lang === 'ru' ? th.nameRu : th.nameEn}
                      </span>
                      {active && <Icon name="check" size={13} className={`shrink-0 ${light ? 'text-slate-900' : 'text-slate-100'}`} />}
                    </div>
                  </button>
                );
              })}
            </div>
          </section>
        </div>
      )}

      {/* TAB 2: TYPOGRAPHY & SCALE */}
      {tab === 'typography' && (
        <div className="space-y-4">
        <FontAndScaleControls settings={settings} isPhone={isPhone} effectiveSimpleView={effectiveSimpleView} onUpdate={onUpdate} />
        <section className="ms-card p-6 space-y-6">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
              <div className="space-y-2">
                <div className="flex justify-between text-xs">
                  <span className="font-semibold text-[var(--text-primary)]">
                    {tr(lang, 'fontSizeLabel')}
                  </span>
                  <span className="tabular-nums text-[var(--accent)] font-semibold">
                    {settings.fontSize} px
                  </span>
                </div>
                <input
                  type="range"
                  min={13}
                  max={18}
                  step={1}
                  value={settings.fontSize}
                  onChange={(e) => onUpdate({ fontSize: Number(e.target.value) })}
                  className="ms-range w-full"
                />
              </div>

              <div className="space-y-2">
                <div className="text-xs font-semibold text-[var(--text-primary)]">
                  {tr(lang, 'lineHeightLabel')}
                </div>
                <div className="grid grid-cols-3 gap-2">
                  {[1.4, 1.55, 1.75].map((lh) => (
                    <button
                      key={lh}
                      type="button"
                      onClick={() => onUpdate({ lineHeight: lh })}
                      className={`py-2 rounded-lg text-xs font-medium tabular-nums cursor-pointer ${
                        settings.lineHeight === lh
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lh}
                    </button>
                  ))}
                </div>
              </div>

          </div>
        </section>
        </div>
      )}

      {/* TAB 3: SECURITY, 2FA & PROXY (свёрнутые блоки) */}
      {tab === 'security' && (
        <div className="space-y-3">
          <AccordionCard
            testId="sec-parent-accordion"
            icon="shield"
            title={lang === 'ru' ? 'Родительский контроль' : 'Parental controls'}
            subtitle={lang === 'ru' ? 'Профили детей и ограничения разделов' : 'Child profiles & section limits'}
            panel="hide-title"
            {...block('secParent')}
          >
            <ParentPanel lang={lang} onNotify={onNotify} />
          </AccordionCard>
          <AccordionCard
            testId="sec-remote-accordion"
            icon="device"
            title={lang === 'ru' ? 'Управление этим устройством' : 'Remote control of this device'}
            subtitle={lang === 'ru' ? 'Экран и ввод с устройств семьи' : 'Screen and input from family devices'}
            panel="hide-title"
            {...block('secRemote')}
          >
            <RemoteControlPanel lang={lang} onNotify={onNotify} />
          </AccordionCard>
          <AccordionCard
            testId="sec-net-accordion"
            icon="wifi"
            title={lang === 'ru' ? 'Сеть и безопасность' : 'Network & security'}
            subtitle={lang === 'ru' ? 'Доступ в сети и параметры защиты' : 'Network access & protection rules'}
            panel="keep-title"
            {...block('secNet')}
          >
            <NetworkSecurityPanel lang={lang} onNotify={onNotify} />
          </AccordionCard>
          <AccordionCard
            testId="sec-analytics-accordion"
            icon="sliders"
            title={lang === 'ru' ? 'Аналитика и статистика' : 'Analytics & usage'}
            subtitle={lang === 'ru' ? 'Сводка использования и диагностика' : 'Usage summary & diagnostics'}
            panel="keep-title"
            {...block('secAnalytics')}
          >
            <AnalyticsPanel lang={lang} onNotify={onNotify} />
          </AccordionCard>
          <AccordionCard
            testId="sec-logs-accordion"
            icon="list"
            title={lang === 'ru' ? 'Журнал приложения' : 'Application log'}
            subtitle={lang === 'ru' ? 'Последние события и ошибки' : 'Recent events & errors'}
            panel="hide-title"
            {...block('secLogs')}
          >
            <AppLogPanel lang={lang} onNotify={onNotify} />
          </AccordionCard>

          {/* Пароль и 2FA: общий компонент, два блока */}
          <AccessPanel
            lang={lang}
            onNotify={onNotify}
            onState={onUpdate}
            frame={(part, on, body) =>
              part === 'password' ? (
                <AccordionCard
                  testId="sec-password-accordion"
                  icon="lock"
                  title={lang === 'ru' ? 'Вход на этом устройстве' : 'Local device password'}
                  status={on ? (lang === 'ru' ? 'Включён' : 'Enabled') : lang === 'ru' ? 'Не задан' : 'Not set'}
                  statusColor={on ? 'var(--status-ok)' : 'var(--text-muted)'}
                  panel="hide-title"
                  {...block('secPassword')}
                >
                  {body}
                </AccordionCard>
              ) : (
                <AccordionCard
                  testId="sec-totp-accordion"
                  icon="key"
                  title={lang === 'ru' ? 'Двухфакторное подтверждение (2FA)' : 'Two-factor auth (2FA)'}
                  status={on ? (lang === 'ru' ? 'Активно' : 'Active') : lang === 'ru' ? 'Выключено' : 'Off'}
                  statusColor={on ? 'var(--status-ok)' : 'var(--text-muted)'}
                  panel="hide-title"
                  {...block('secTotp')}
                >
                  {body}
                </AccordionCard>
              )
            }
          />

          <TipsToggle lang={lang} />

          {/* Proxy Config */}
          <AccordionCard
            testId="sec-proxy-accordion"
            icon="globe"
            title={lang === 'ru' ? 'Прокси для внешних подключений' : 'External connection proxy'}
            status={lang === 'ru' ? 'Пока не используется' : 'Not used yet'}
            statusColor="var(--text-muted)"
            bodyClassName="space-y-3"
            {...block('secProxy')}
          >
            <p className="text-xs text-[var(--text-muted)]" data-testid="proxy-unused-note">
              {lang === 'ru'
                ? 'Подготовлено на будущее, пока не используется: адрес сохраняется, но узел через прокси пока не ходит.'
                : 'Prepared for the future and not used yet: the address is saved, but the node does not use a proxy yet.'}
            </p>
            <div className="flex flex-col sm:flex-row gap-2.5">
              <input
                type="text"
                value={proxyDraft}
                onChange={(e) => setProxyDraft(e.target.value)}
                aria-label={lang === 'ru' ? 'Адрес прокси' : 'Proxy address'}
                className="ms-input font-mono text-xs flex-1"
              />
              <button
                type="button"
                onClick={() => {
                  onUpdate({ proxyUrl: proxyDraft.trim() });
                  onNotify(lang === 'ru' ? 'Настройки прокси сохранены' : 'Proxy settings saved');
                }}
                className="ms-btn-primary text-xs"
              >
                {tr(lang, 'save')}
              </button>
            </div>
          </AccordionCard>
        </div>
      )}

      {/* TAB 3b: GENERAL (запуск, работа в фоне, выход) */}
      {tab === 'general' && (
        <div className="space-y-4">
          <AppControls lang={lang} />
          {!childProfile && (
            <div className="ms-card p-5 space-y-2.5" data-testid="desktop-shortcuts">
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? 'Ярлыки на рабочем столе' : 'Desktop shortcuts'}
              </div>
              <p className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru'
                  ? 'Создаст ярлыки «Фото», «Видео» и «Чаты»: они открывают сразу нужный раздел (только Windows).'
                  : 'Creates "Photos", "Videos" and "Chats" shortcuts that open the right section at once (Windows only).'}
              </p>
              <button
                type="button"
                data-testid="desktop-shortcuts-create"
                disabled={shortcutsBusy}
                className="ms-btn-secondary text-xs disabled:opacity-50"
                onClick={() => {
                  setShortcutsBusy(true);
                  nodeApi('/api/app/desktop-shortcuts', 'POST', {})
                    .then(() =>
                      onNotify(
                        lang === 'ru'
                          ? 'Ярлыки «Фото», «Видео» и «Чаты» созданы на рабочем столе'
                          : 'Photos, Videos and Chats shortcuts created on the desktop',
                      ),
                    )
                    .catch((e) => notifyError(e, 'generic'))
                    .finally(() => setShortcutsBusy(false));
                }}
              >
                {shortcutsBusy
                  ? lang === 'ru'
                    ? 'Создаём…'
                    : 'Creating…'
                  : lang === 'ru'
                    ? 'Создать ярлыки на рабочем столе'
                    : 'Create desktop shortcuts'}
              </button>
            </div>
          )}
          <div className="ms-card">
            <TrashedChats lang={lang} listKey="settings" onNotify={onNotify} />
          </div>
        </div>
      )}

      {tab === 'video' && (
        <div className="space-y-4">
          <VideoSourcesPanel lang={lang} />
          <EngineSettings lang={lang} />
          <ConverterOffer lang={lang} manage />
        </div>
      )}

      {/* TAB 4: ADVANCED MODE (HIDE SECTIONS + TECH DETAILS) */}
      {tab === 'advanced' && (
        <section className="ms-card p-6 space-y-5">
          <label className="flex items-start gap-3 cursor-pointer">
            <input
              type="checkbox"
              checked={settings.showTechDetails}
              onChange={(e) => onUpdate({ showTechDetails: e.target.checked })}
              className="mt-1 accent-[var(--accent)] w-4 h-4"
            />
            <div>
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {tr(lang, 'showTechDetails')}
              </div>
              <div className="text-xs text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Отображает UUID узлов, хеши SHA-256 файлов, активный транспорт в сообщениях и параметры протоколов.'
                  : 'Displays node UUIDs, file SHA-256 hashes, per-message transport labels, and protocol details.'}
              </div>
            </div>
          </label>

          <div className="pt-4 border-t border-[var(--border-hairline)] space-y-3">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'hideSectionsTitle')}
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {HIDEABLE_SECTIONS.map((sec) => {
                const isHidden = settings.hiddenSections.includes(sec);
                return (
                  <label
                    key={sec}
                    className="p-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex items-center justify-between gap-2 cursor-pointer text-xs"
                  >
                    <span className="text-[var(--text-primary)] font-medium">
                      {tr(lang, `nav_${sec}`)}
                    </span>
                    <input
                      type="checkbox"
                      checked={!isHidden}
                      onChange={() => toggleHiddenSection(sec)}
                      className="accent-[var(--accent)] w-4 h-4"
                    />
                  </label>
                );
              })}
            </div>
          </div>
        </section>
      )}

      {/* TAB 5: ABOUT & WHAT'S NEW (CHANGELOG) */}
      {tab === 'about' && (
        <section className="ms-card p-6 space-y-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <h2 className="text-lg font-semibold text-[var(--text-primary)]">
                MultiStation (DPP) · v{APP_VERSION}
              </h2>
              <ReleaseBadge lang={lang} />
              <p className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru'
                  ? 'Работает локально на этом устройстве · GPL-3.0'
                  : 'Local Rust + SQLite Node · Offline-First Architecture · GPL-3.0'}
              </p>
            </div>
            <span className="text-xs font-mono text-[var(--accent)]">
              {lang === 'ru' ? 'Сборка' : 'Build'} {BUILD_TIME}
            </span>
          </div>

          <InstallStatus lang={lang} />

          {!childProfile && <OfflineUpdate lang={lang} onNotify={onNotify} />}

          <div className="p-4 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? 'Обновление приложения' : 'Application update'}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={updateChecking || updateApplying}
                  onClick={() => {
                    setUpdateChecking(true);
                    setUpdateError('');
                    checkUpdate()
                      .then((info) => setUpdateInfo(info))
                      .catch((err) => setUpdateError(updateMessage(err)))
                      .finally(() => setUpdateChecking(false));
                  }}
                  className="ms-btn-secondary text-xs disabled:opacity-50"
                >
                  {updateChecking
                    ? lang === 'ru' ? 'Проверяем…' : 'Checking…'
                    : lang === 'ru' ? 'Проверить обновления' : 'Check for updates'}
                </button>
                {updateInfo?.available && !childProfile && (
                  <button
                    type="button"
                    disabled={updateApplying || installerBusy}
                    onClick={() => {
                      setUpdateApplying(true);
                      setUpdateError('');
                      applyUpdate()
                        .then((r) => {
                          if (r && r.installer) {
                            // Установщик ждёт подтверждения в окне UAC; отмена оставляет приложение работать.
                            setUpdateApplying(false);
                            watchInstaller();
                            return;
                          }
                          onNotify(
                            lang === 'ru'
                              ? 'Обновление загружено. Приложение перезапускается…'
                              : 'Update downloaded. Restarting the app…'
                          );
                        })
                        .catch((err) => {
                          setUpdateApplying(false);
                          setUpdateError(updateErrorText(err, lang === 'ru', 'install'));
                        });
                    }}
                    className="ms-btn-primary text-xs disabled:opacity-50"
                  >
                    {updateApplying
                      ? lang === 'ru' ? 'Загружаем и обновляем…' : 'Downloading & updating…'
                      : lang === 'ru'
                        ? `Обновить до v${updateInfo.latest}`
                        : `Update to v${updateInfo.latest}`}
                  </button>
                )}
              </div>
            </div>
            {updateInfo && (
              <p className="text-xs text-[var(--text-secondary)]">
                {updateInfo.available
                  ? updateInfo.via_installer
                    ? lang === 'ru'
                      ? `Доступна новая версия v${updateInfo.latest} (текущая v${updateInfo.current}). Нажмите «Обновить» — скачается установщик, Windows попросит подтверждение, потом приложение откроется снова.`
                      : `New version v${updateInfo.latest} is available (current v${updateInfo.current}). Click Update — the installer is downloaded, Windows asks for confirmation, then the app opens again.`
                    : lang === 'ru'
                    ? `Доступна новая версия v${updateInfo.latest} (текущая v${updateInfo.current}). Нажмите «Обновить» — файл скачается, приложение само перезапустится.`
                    : `New version v${updateInfo.latest} is available (current v${updateInfo.current}). Click Update — it downloads and restarts the app automatically.`
                  : lang === 'ru'
                    ? `У вас последняя версия (v${updateInfo.current}).`
                    : `You have the latest version (v${updateInfo.current}).`}
                {updateInfo.available && updateInfo.notes ? `\n${updateInfo.notes.slice(0, 400)}` : ''}
              </p>
            )}
            {installerText && <SoftNotice kind="info">{installerText}</SoftNotice>}
            {updateError && <SoftNotice>{updateError}</SoftNotice>}
          </div>

          <WhatsNew lang={lang} />
        </section>
      )}
    </div>
  );
};
