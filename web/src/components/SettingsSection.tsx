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
import React, { useState } from 'react';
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
  ThemeTone,
  UiDepthMode,
  UiShell,
} from '../types';
import { THEMES, tr } from '../i18n';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';
import { SHELL_OPTIONS, ShellPreviewThumb } from './ShellSwitcher';
import { AmbientSettings } from './ambient/AmbientSettings';
import { APP_VERSION, CHANGELOG_ENTRIES } from '../data/seedData';
import { AudioDevicesPanel } from './AudioDevicesPanel';
import { FontAndScaleControls } from './FontAndScaleControls';
import { VideoSourcesPanel } from './VideoSourcesPanel';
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
  initialTab?: 'video';
  /** Оболочка, действующая сейчас (с учётом ширины экрана). */
  activeShell: UiShell;
  isPhone: boolean;
  onSelectShell: (shell: UiShell) => void;
  onOpenHome: () => void;
}

type SettingsTab =
  | 'appearance'
  | 'devices'
  | 'typography'
  | 'security'
  | 'general'
  | 'video'
  | 'advanced'
  | 'about';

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
  activeShell,
  isPhone,
  onSelectShell,
  onOpenHome,
}) => {
  const { lang } = settings;
  const [tab, setTab] = useState<SettingsTab>(initialTab ?? 'devices');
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

  const toggleHiddenSection = (sec: SectionId) => {
    const exists = settings.hiddenSections.includes(sec);
    const next = exists
      ? settings.hiddenSections.filter((s) => s !== sec)
      : [...settings.hiddenSections, sec];
    onUpdate({ hiddenSections: next });
  };

  const tabs: { id: SettingsTab; label: string }[] = [
    { id: 'devices', label: tr(lang, 'setDevices') },
    { id: 'appearance', label: tr(lang, 'setAppearance') },
    { id: 'typography', label: tr(lang, 'setTypography') },
    { id: 'security', label: tr(lang, 'setSecurity') },
    { id: 'general', label: tr(lang, 'setGeneral') },
    { id: 'video', label: lang === 'ru' ? 'Источники видео' : 'Video sources' },
    { id: 'advanced', label: tr(lang, 'setAdvanced') },
    { id: 'about', label: tr(lang, 'setAbout') },
  ];

  return (
    <div className="space-y-5">
      <div>
        <h1 className="text-xl font-semibold text-[var(--text-primary)]">
          {tr(lang, 'setTitle')}
        </h1>
        <p className="text-sm text-[var(--text-secondary)]">
          {tr(lang, 'setDesc')}
        </p>
      </div>
      <ChildModeNotice lang={lang} place="settings" />

      {/* Internal Settings Navigation */}
      <ScrollTabs lang={lang}>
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

      {/* TAB 1: APPEARANCE & 6 THEMES + LANGUAGE */}
      {tab === 'appearance' && (
        <div className="space-y-5">
          {/* Language & Notifications */}
          <section className="ms-card p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-4">
            <div>
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? 'Язык интерфейса' : 'Interface Language'}
              </div>
              <div className="text-xs text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Переключается мгновенно без перезагрузки страницы, сохраняется на устройстве.'
                  : 'Switches immediately without reloading; stored locally on this device.'}
              </div>
            </div>
            <div className="flex items-center gap-1.5 p-1 rounded-lg bg-[var(--bg-subtle)] self-start sm:self-auto">
              <button
                type="button"
                onClick={() => onUpdate({ lang: 'ru' })}
                className={`px-3.5 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
                  lang === 'ru'
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)]'
                }`}
              >
                Русский
              </button>
              <button
                type="button"
                onClick={() => onUpdate({ lang: 'en' })}
                className={`px-3.5 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
                  lang === 'en'
                    ? 'bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-sm'
                    : 'text-[var(--text-secondary)]'
                }`}
              >
                English
              </button>
            </div>
          </section>

          {/* Оболочка: три карточки для этой ширины экрана и отдельный выбор для телефона */}
          <section className="ms-card p-5 space-y-4" data-testid="shell-settings">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="min-w-0">
                <div className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Оболочка интерфейса' : 'Interface layout'}
                </div>
                <div className="text-xs text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Все разделы, плееры, звонки и декор работают в каждой оболочке одинаково. Выбор сохраняется на этом устройстве.'
                    : 'Every section, player, call and decor works the same in every layout. The choice is stored on this device.'}
                </div>
                <div className="text-xs text-[var(--text-muted)]">
                  {isPhone
                    ? lang === 'ru' ? 'Карточки меняют вид на телефоне и в узком окне.' : 'The cards change the phone and narrow-window layout.'
                    : lang === 'ru' ? 'Карточки меняют вид на широком экране.' : 'The cards change the wide-screen layout.'}
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {activeShell === 'launcher' && (
                  <button type="button" onClick={onOpenHome} className="ms-btn-secondary text-[11px] py-1 px-2.5">
                    <Icon name="grid" size={12} />
                    <span>{lang === 'ru' ? 'Открыть плитки' : 'Open tiles'}</span>
                  </button>
                )}
                <span className="text-[11px] font-medium px-2 py-0.5 rounded-md bg-[var(--bg-subtle)] text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Мгновенное переключение' : 'Instant switch'}
                </span>
              </div>
            </div>

            <div role="group" aria-label={lang === 'ru' ? 'Оболочка интерфейса' : 'Interface layout'} className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              {SHELL_OPTIONS.map((opt) => {
                const active = activeShell === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    data-testid={`shell-card-${opt.id}`}
                    aria-pressed={active}
                    onClick={() => onSelectShell(opt.id)}
                    className={`p-3 rounded-xl border text-left transition-colors cursor-pointer space-y-2.5 ${
                      active
                        ? 'border-[var(--accent)] bg-[var(--bg-active)]'
                        : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:border-[var(--border-strong)]'
                    }`}
                  >
                    <ShellPreviewThumb mode={opt.id} active={active} />
                    <div className="space-y-0.5">
                      <div className="flex flex-wrap items-center justify-between gap-1.5">
                        <span className="text-xs font-semibold text-[var(--text-primary)] inline-flex items-center gap-1">
                          {lang === 'ru' ? opt.labelRu : opt.labelEn}
                          {active && <Icon name="check" size={13} className="text-[var(--accent)]" />}
                        </span>
                        {opt.badgeRu && (
                          <span className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-[var(--bg-subtle)] text-[var(--text-secondary)] whitespace-nowrap">
                            {lang === 'ru' ? opt.badgeRu : opt.badgeEn}
                          </span>
                        )}
                      </div>
                      <p className="text-[11px] text-[var(--text-muted)] leading-snug">{lang === 'ru' ? opt.descRu : opt.descEn}</p>
                    </div>
                  </button>
                );
              })}
            </div>

            <div className="pt-3 border-t border-[var(--border-hairline)] space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Отдельный вид для телефона' : 'Dedicated phone layout'}
                </div>
                <span className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru' ? 'Рекомендуем «Домашний экран» (плитки)' : 'Recommended: Tile Home'}
                </span>
              </div>
              <div
                role="group"
                aria-label={lang === 'ru' ? 'Отдельный вид для телефона' : 'Dedicated phone layout'}
                className="grid grid-cols-1 sm:grid-cols-3 gap-2"
              >
                {(
                  [
                    { id: 'same', label: lang === 'ru' ? 'Как на ПК' : 'Same as desktop' },
                    { id: 'classic', label: lang === 'ru' ? 'Классика' : 'Classic' },
                    { id: 'launcher', label: lang === 'ru' ? 'Домашний экран (плитки)' : 'Tile Home' },
                  ] as const
                ).map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    data-shell-option={m.id}
                    aria-pressed={settings.mobileUiShell === m.id}
                    onClick={() => onUpdate({ mobileUiShell: m.id })}
                    className={`px-3 py-2 min-h-[44px] sm:min-h-0 rounded-lg border text-xs font-medium cursor-pointer transition-colors ${
                      settings.mobileUiShell === m.id
                        ? 'bg-[var(--bg-active)] border-[var(--accent)] text-[var(--accent)]'
                        : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]'
                    }`}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
            </div>
          </section>

          <section className="ms-card p-5 space-y-4" data-testid="layout-settings">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              {lang === 'ru' ? 'Компоновка и удобство' : 'Layout & responsiveness'}
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Плотность карточек' : 'Card density'}
                </div>
                <div className="grid grid-cols-3 gap-1.5">
                  {(
                    [
                      { id: 'compact', ru: 'Плотная', en: 'Compact' },
                      { id: 'normal', ru: 'Обычная', en: 'Normal' },
                      { id: 'comfortable', ru: 'Просторно', en: 'Spacious' },
                    ] as { id: UiDensityMode; ru: string; en: string }[]
                  ).map((d) => (
                    <button
                      key={d.id}
                      type="button"
                      onClick={() => onUpdate({ uiDensity: d.id })}
                      aria-pressed={(settings.uiDensity ?? 'normal') === d.id}
                      className={`min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer ${
                        (settings.uiDensity ?? 'normal') === d.id
                          ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? d.ru : d.en}
                    </button>
                  ))}
                </div>
              </div>

              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Рабочая область (ПК)' : 'Workspace width (desktop)'}
                </div>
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
                      className={`min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer ${
                        (settings.workspaceWidth ?? 'normal') === w.id
                          ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? w.ru : w.en}
                    </button>
                  ))}
                </div>
              </div>

              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">
                  {lang === 'ru' ? 'Нижнее меню на телефоне' : 'Mobile bottom nav labels'}
                </div>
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
                      className={`min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer ${
                        (settings.mobileNavLabels ?? 'auto') === l.id
                          ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? l.ru : l.en}
                    </button>
                  ))}
                </div>
              </div>

              <label className="flex items-center justify-between gap-3 p-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] cursor-pointer">
                <div className="min-w-0">
                  <div className="text-xs font-medium text-[var(--text-primary)]">
                    {lang === 'ru' ? 'Компактная боковая панель' : 'Collapsed sidebar rail'}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {lang === 'ru' ? 'Узкая полоса иконок в режиме «Классика»' : 'Narrow icon rail in Classic shell'}
                  </div>
                </div>
                <input
                  type="checkbox"
                  checked={Boolean(settings.sidebarCollapsed)}
                  onChange={(e) => onUpdate({ sidebarCollapsed: e.target.checked })}
                  className="accent-[var(--accent)] w-4 h-4 shrink-0"
                />
              </label>
            </div>
          </section>

          {/* Только в приложении Android: настройки самой системы, которых нет в веб-интерфейсе */}
          {typeof window.__dppScanner?.openSettings === 'function' && (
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

          <section className="ms-card p-5 space-y-4" data-testid="depth-settings">
            <div>
              <div className="text-sm font-semibold text-[var(--text-primary)]">
                {lang === 'ru' ? 'Объём и тон' : 'Depth & tone'}
              </div>
              <div className="text-xs text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Тени карточек, сочность и контраст темы. Сохраняется на этом устройстве.'
                  : 'Card shadows, theme richness and contrast. Stored on this device.'}
              </div>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">{lang === 'ru' ? 'Объём' : 'Depth'}</div>
                <div role="group" aria-label={lang === 'ru' ? 'Объём' : 'Depth'} className="grid grid-cols-3 gap-1.5">
                  {(
                    [
                      { id: 'flat', ru: 'Плоско', en: 'Flat' },
                      { id: 'elevated', ru: 'Приподнято', en: 'Elevated' },
                      { id: 'expressive', ru: 'Выразительно', en: 'Expressive' },
                    ] as { id: UiDepthMode; ru: string; en: string }[]
                  ).map((d) => (
                    <button
                      key={d.id}
                      type="button"
                      data-depth-option={d.id}
                      onClick={() => onUpdate({ uiDepth: d.id })}
                      aria-pressed={(settings.uiDepth ?? 'elevated') === d.id}
                      className={`min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer ${
                        (settings.uiDepth ?? 'elevated') === d.id
                          ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {lang === 'ru' ? d.ru : d.en}
                    </button>
                  ))}
                </div>
              </div>
              <div className="space-y-1.5">
                <div className="text-xs text-[var(--text-secondary)]">{lang === 'ru' ? 'Тон и контраст гаммы' : 'Palette tone & contrast'}</div>
                <div role="group" aria-label={lang === 'ru' ? 'Тон и контраст гаммы' : 'Palette tone & contrast'} className="grid grid-cols-3 gap-1.5">
                  {(
                    [
                      { id: 'soft', light: ['Мягкий', 'Soft'], dark: ['Светлее', 'Lighter'] },
                      { id: 'balanced', light: ['Средний', 'Medium'], dark: ['Средний', 'Medium'] },
                      { id: 'rich', light: ['Насыщенный', 'Rich'], dark: ['Глубокий', 'Deep'] },
                    ] as { id: ThemeTone; light: string[]; dark: string[] }[]
                  ).map((o) => (
                    <button
                      key={o.id}
                      type="button"
                      data-tone-option={o.id}
                      onClick={() => onUpdate({ themeTone: o.id })}
                      aria-pressed={(settings.themeTone ?? 'balanced') === o.id}
                      className={`min-h-[44px] sm:min-h-0 py-1.5 px-2 rounded-lg text-[11px] font-medium border cursor-pointer ${
                        (settings.themeTone ?? 'balanced') === o.id
                          ? 'border-[var(--accent)] bg-[var(--bg-active)] text-[var(--text-primary)]'
                          : 'border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {(darkThemes.some((th) => th.id === settings.theme) ? o.dark : o.light)[lang === 'ru' ? 0 : 1]}
                    </button>
                  ))}
                </div>
              </div>
            </div>
            <label className="flex items-center justify-between gap-3 p-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] cursor-pointer">
              <div className="min-w-0">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Матовое стекло карточек' : 'Frosted glass cards'}
                </div>
                <div className="text-[11px] text-[var(--text-muted)]">
                  {lang === 'ru'
                    ? 'Размытие декора под карточками. Видно на широком экране при включённом декоре; на слабом компьютере может тормозить.'
                    : 'Blurs the decor behind cards. Visible on wide screens with decor on; may slow down a weak computer.'}
                </div>
              </div>
              <input
                type="checkbox"
                data-testid="card-blur"
                checked={Boolean(settings.cardBlur)}
                onChange={(e) => onUpdate({ cardBlur: e.target.checked })}
                className="accent-[var(--accent)] w-4 h-4 shrink-0"
              />
            </label>
          </section>

          <AmbientSettings settings={settings} onUpdate={onUpdate} />

          {/* 6 Light Themes */}
          <section className="ms-card p-6 space-y-4">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
                <Icon name="sun" size={16} className="text-[var(--accent)]" />
                <span>{tr(lang, 'lightThemes')}</span>
              </div>
              <span className="text-xs text-[var(--text-muted)] tabular-nums">
                {lightThemes.length}
              </span>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
              {lightThemes.map((th) => {
                const active = settings.theme === th.id;
                return (
                  <button
                    key={th.id}
                    type="button"
                    onClick={() => onUpdate({ theme: th.id as ThemeId })}
                    className={`p-3.5 rounded-xl border text-left transition-all cursor-pointer space-y-2.5 ${
                      active
                        ? 'border-[var(--accent)] ring-2 ring-[var(--accent-soft)]'
                        : 'border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                    }`}
                    style={{ backgroundColor: th.canvas }}
                  >
                    <div
                      className="h-14 rounded-lg border p-2 flex items-center gap-2"
                      style={{
                        backgroundColor: th.surface,
                        borderColor: 'rgba(0,0,0,0.09)',
                      }}
                    >
                      <div
                        className="w-4 h-full rounded-sm shrink-0"
                        style={{ backgroundColor: th.canvas }}
                      />
                      <div className="space-y-1.5 flex-1">
                        <div className="h-2 w-16 rounded-full bg-slate-800/75" />
                        <div className="h-1.5 w-11 rounded-full bg-slate-500/45" />
                      </div>
                      <span
                        className="w-7 h-7 rounded-lg shrink-0"
                        style={{ backgroundColor: th.accent }}
                      />
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-slate-900">
                        {lang === 'ru' ? th.nameRu : th.nameEn}
                      </span>
                      {active && (
                        <Icon name="check" size={15} className="text-slate-900" />
                      )}
                    </div>
                  </button>
                );
              })}
            </div>
          </section>

          {/* 6 Dark Themes */}
          <section className="ms-card p-6 space-y-4">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-[var(--text-primary)]">
                <Icon name="moon" size={16} className="text-[var(--accent)]" />
                <span>{tr(lang, 'darkThemes')}</span>
              </div>
              <span className="text-xs text-[var(--text-muted)] tabular-nums">
                {darkThemes.length}
              </span>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3.5">
              {darkThemes.map((th) => {
                const active = settings.theme === th.id;
                return (
                  <button
                    key={th.id}
                    type="button"
                    onClick={() => onUpdate({ theme: th.id as ThemeId })}
                    className={`p-3.5 rounded-xl border text-left transition-all cursor-pointer space-y-2.5 ${
                      active
                        ? 'border-[var(--accent)] ring-2 ring-[var(--accent-soft)]'
                        : 'border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                    }`}
                    style={{ backgroundColor: th.canvas }}
                  >
                    <div
                      className="h-14 rounded-lg border p-2 flex items-center gap-2"
                      style={{
                        backgroundColor: th.surface,
                        borderColor: 'rgba(255,255,255,0.12)',
                      }}
                    >
                      <div
                        className="w-4 h-full rounded-sm shrink-0"
                        style={{ backgroundColor: th.canvas }}
                      />
                      <div className="space-y-1.5 flex-1">
                        <div className="h-2 w-16 rounded-full bg-slate-100/80" />
                        <div className="h-1.5 w-11 rounded-full bg-slate-400/50" />
                      </div>
                      <span
                        className="w-7 h-7 rounded-lg shrink-0"
                        style={{ backgroundColor: th.accent }}
                      />
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-slate-100">
                        {lang === 'ru' ? th.nameRu : th.nameEn}
                      </span>
                      {active && (
                        <Icon name="check" size={15} className="text-slate-100" />
                      )}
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
        <div className="space-y-5">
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

      {/* TAB 3: SECURITY, 2FA & PROXY */}
      {tab === 'security' && (
        <div className="space-y-5">
          <ParentPanel lang={lang} onNotify={onNotify} />
          <RemoteControlPanel lang={lang} onNotify={onNotify} />
          <NetworkSecurityPanel lang={lang} onNotify={onNotify} />
          <AnalyticsPanel lang={lang} onNotify={onNotify} />
          <AppLogPanel lang={lang} onNotify={onNotify} />
          <AccessPanel lang={lang} onNotify={onNotify} onState={onUpdate} />
          <TipsToggle lang={lang} />

          {/* Proxy Config */}
          <section className="ms-card p-6 space-y-3">
            <h2 className="text-sm font-semibold text-[var(--text-primary)]">
              {lang === 'ru' ? 'Прокси для внешних подключений' : 'External Connection Proxy'}
            </h2>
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
                className="ms-input font-mono text-xs flex-1"
              />
              <button
                type="button"
                onClick={() => {
                  onUpdate({ proxyUrl: proxyDraft.trim() });
                  onNotify(
                    lang === 'ru'
                      ? 'Настройки прокси сохранены'
                      : 'Proxy settings saved'
                  );
                }}
                className="ms-btn-primary text-xs"
              >
                {tr(lang, 'save')}
              </button>
            </div>
          </section>
        </div>
      )}

      {/* TAB 3b: GENERAL (запуск, работа в фоне, выход) */}
      {tab === 'general' && (
        <>
          <AppControls lang={lang} />
          {!childProfile && (
            <div className="ms-card p-4 space-y-2" data-testid="desktop-shortcuts">
              <div className="text-sm font-medium text-[var(--text-primary)]">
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
        </>
      )}

      {tab === 'video' && <VideoSourcesPanel lang={lang} />}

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
              Cargo.toml · v{APP_VERSION}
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

          <div className="pt-4 border-t border-[var(--border-hairline)] space-y-4">
            <div className="text-sm font-semibold text-[var(--text-primary)]">
              {tr(lang, 'whatsNew')} (CHANGELOG.md)
            </div>
            {CHANGELOG_ENTRIES.map((entry) => (
              <div key={entry.version} className="space-y-2">
                <div className="text-xs font-semibold text-[var(--accent)] tabular-nums">
                  v{entry.version} — {entry.date} ·{' '}
                  {lang === 'ru' ? entry.titleRu : entry.titleEn}
                </div>
                <ul className="space-y-1.5 text-xs text-[var(--text-secondary)] list-disc pl-5 leading-relaxed">
                  {(lang === 'ru' ? entry.itemsRu : entry.itemsEn).map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
};
