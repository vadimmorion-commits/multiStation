import { AnalyticsPanel } from './AnalyticsPanel';
import { AppLogPanel } from './AppLogPanel';
import { ReleaseBadge } from './ReleaseBadge';
import { OfflineUpdate, updateError as updateErrorText } from './OfflineUpdate';
import { InstallStatus, installerRunText, useInstallerRun } from './InstallNotice';
import { AppControls } from './AppControls';
import { ParentPanel } from './ParentPanel';
import { NetworkSecurityPanel } from './NetworkSecurityPanel';
import React, { useState } from 'react';
import { ApiError } from '../api';
import { errorText, techDetailsOn } from '../lib/humanError';
import { notifyError, ToastKind } from '../lib/notify';
import { SoftNotice } from './SoftNotice';
import { ChildModeNotice } from './ChildModeNotice';
import { useDeviceRole } from '../lib/deviceRole';
import {
  AppSettings,
  AudioDeviceOption,
  FontFamilyId,
  ScaleMode,
  SectionId,
  ThemeId,
} from '../types';
import { THEMES, tr } from '../i18n';
import { Icon } from './Icons';
import { ScrollTabs } from './ScrollTabs';
import { AmbientSettings } from './ambient/AmbientSettings';
import { APP_VERSION, CHANGELOG_ENTRIES } from '../data/seedData';
import { AudioDevicesPanel } from './AudioDevicesPanel';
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
  onSetPassword: (newPassword: string) => Promise<void>;
  onDisablePassword: () => Promise<void>;
  onEnableTotp: (code: string) => Promise<void>;
  onDisableTotp: () => Promise<void>;
}

type SettingsTab =
  | 'appearance'
  | 'devices'
  | 'typography'
  | 'security'
  | 'general'
  | 'advanced'
  | 'about';

const HIDEABLE_SECTIONS: SectionId[] = ['media', 'files', 'workspace', 'backups', 'help'];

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
  onSetPassword,
  onDisablePassword,
  onEnableTotp,
  onDisableTotp,
}) => {
  const { lang } = settings;
  const [tab, setTab] = useState<SettingsTab>('devices');
  /** Детский профиль: обновление и прочее «взрослое» узел всё равно не выполнит, кнопку не показываем. */
  const childProfile = useDeviceRole().child;
  const [proxyDraft, setProxyDraft] = useState(settings.proxyUrl);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateError, setUpdateError] = useState<string>('');
  const [updateApplying, setUpdateApplying] = useState(false);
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
  const [newPassword, setNewPassword] = useState('');
  const [totpCode, setTotpCode] = useState('');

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
      <ScrollTabs lang={lang} wrapFrom="md">
        {tabs.map((t) => (
          <button
            key={t.id}
            type="button"
            data-active={tab === t.id}
            onClick={() => setTab(t.id)}
            className={`px-3.5 py-2 rounded-lg text-xs font-medium transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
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
        <section className="ms-card p-6 space-y-6">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
            <div className="space-y-2">
              <label className="text-xs font-semibold text-[var(--text-primary)] block">
                {tr(lang, 'fontFamilyLabel')}
              </label>
              <p className="text-[11px] text-[var(--text-muted)]">
                {lang === 'ru'
                  ? 'Шрифты берутся напрямую из вашей ОС — интерфейс работает одинаково быстро даже без доступа в интернет.'
                  : 'Fonts load directly from your operating system so the interface stays fast with zero internet access.'}
              </p>
              <div className="space-y-2">
                {(
                  [
                    { id: 'sans', label: tr(lang, 'fontSans') },
                    { id: 'serif', label: tr(lang, 'fontSerif') },
                    { id: 'mono', label: tr(lang, 'fontMono') },
                  ] as { id: FontFamilyId; label: string }[]
                ).map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => onUpdate({ fontFamily: f.id })}
                    className={`w-full text-left px-4 py-2.5 rounded-lg border text-sm cursor-pointer transition-colors ${
                      settings.fontFamily === f.id
                        ? 'bg-[var(--bg-active)] border-[var(--accent)] text-[var(--text-primary)] font-medium'
                        : 'bg-[var(--bg-elevated)] border-[var(--border-hairline)] text-[var(--text-secondary)]'
                    }`}
                  >
                    {f.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-5">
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

              <div className="space-y-2">
                <div className="text-xs font-semibold text-[var(--text-primary)]">
                  {tr(lang, 'scaleLabel')}
                </div>
                <div className="grid grid-cols-3 gap-2">
                  {(
                    [
                      { id: 'compact', label: tr(lang, 'scaleCompact') },
                      { id: 'normal', label: tr(lang, 'scaleNormal') },
                      { id: 'large', label: tr(lang, 'scaleLarge') },
                    ] as { id: ScaleMode; label: string }[]
                  ).map((sc) => (
                    <button
                      key={sc.id}
                      type="button"
                      onClick={() => onUpdate({ scale: sc.id })}
                      className={`py-2 rounded-lg text-xs font-medium cursor-pointer ${
                        settings.scale === sc.id
                          ? 'bg-[var(--accent)] text-[var(--accent-ink)]'
                          : 'bg-[var(--bg-subtle)] text-[var(--text-secondary)]'
                      }`}
                    >
                      {sc.label}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </section>
      )}

      {/* TAB 3: SECURITY, 2FA & PROXY */}
      {tab === 'security' && (
        <div className="space-y-5">
          <ParentPanel lang={lang} onNotify={onNotify} />
          <NetworkSecurityPanel lang={lang} onNotify={onNotify} />
          <AnalyticsPanel lang={lang} onNotify={onNotify} />
          <AppLogPanel lang={lang} onNotify={onNotify} />
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
            {/* Password */}
            <section className="ms-card p-6 space-y-4">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Вход на этом устройстве' : 'Local Device Password'}
                </h2>
                <span
                  className="text-xs font-medium"
                  style={{
                    color: settings.passwordEnabled
                      ? 'var(--status-ok)'
                      : 'var(--text-muted)',
                  }}
                >
                  {settings.passwordEnabled
                    ? lang === 'ru'
                      ? 'Включён'
                      : 'Enabled'
                    : lang === 'ru'
                      ? 'Не задан'
                      : 'Disabled'}
                </span>
              </div>
              <input
                type="password"
                value={newPassword}
                onChange={(e) => setNewPassword(e.target.value)}
                placeholder={lang === 'ru' ? 'Новый пароль (мин. 8 символов)' : 'New password (min 8 chars)'}
                className="ms-input text-sm"
              />
              <div className="flex gap-2">
                <button
                  type="button"
                  onClick={() => {
                    if (newPassword.length < 8) {
                      onNotify(tr(lang, 'msg_pw_short'), 'warn');
                      return;
                    }
                    onSetPassword(newPassword)
                      .then(() => {
                        setNewPassword('');
                        onNotify(lang === 'ru' ? 'Пароль узла обновлён' : 'Node password updated');
                      })
                      .catch((err) => notifyError(err, 'password'));
                  }}
                  className="ms-btn-primary text-xs"
                >
                  <Icon name="lock" size={14} />
                  <span>{lang === 'ru' ? 'Сохранить пароль' : 'Set Password'}</span>
                </button>
                {settings.passwordEnabled && (
                  <button
                    type="button"
                    onClick={() =>
                    onDisablePassword()
                      .then(() => onNotify(lang === 'ru' ? 'Пароль узла отключён' : 'Node password disabled'))
                      .catch((err) => notifyError(err, 'password'))
                  }
                    className="ms-btn-secondary text-xs"
                  >
                    {lang === 'ru' ? 'Отключить' : 'Disable'}
                  </button>
                )}
              </div>
            </section>

            {/* 2FA TOTP */}
            <section className="ms-card p-6 space-y-4">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold text-[var(--text-primary)]">
                  {lang === 'ru' ? 'Двухфакторное подтверждение (2FA)' : 'Two-Factor Auth (TOTP)'}
                </h2>
                <span
                  className="text-xs font-medium"
                  style={{
                    color: settings.twoFactorEnabled
                      ? 'var(--status-ok)'
                      : 'var(--text-muted)',
                  }}
                >
                  {settings.twoFactorEnabled
                    ? lang === 'ru'
                      ? 'Активно'
                      : 'Active'
                    : lang === 'ru'
                      ? 'Выключено'
                      : 'Off'}
                </span>
              </div>
              <div className="text-xs text-[var(--text-secondary)]">
                {lang === 'ru'
                  ? 'Секрет TOTP: JBSW-Y3DP-EHPK-3PXP · 8 резервных кодов восстановления готовы.'
                  : 'TOTP Secret: JBSW-Y3DP-EHPK-3PXP · 8 recovery codes ready.'}
              </div>
              <div className="flex gap-2">
                <input
                  type="text"
                  value={totpCode}
                  onChange={(e) => setTotpCode(e.target.value)}
                  placeholder="123456"
                  className="ms-input text-sm font-mono w-36"
                />
                <button
                  type="button"
                  onClick={() => {
                    if (!settings.twoFactorEnabled && totpCode.trim().length !== 6) {
                      onNotify(tr(lang, 'msg_totp_len'), 'warn');
                      return;
                    }
                    const action = settings.twoFactorEnabled ? onDisableTotp() : onEnableTotp(totpCode.trim());
                    action
                      .then(() => {
                        setTotpCode('');
                        onNotify(
                          settings.twoFactorEnabled
                            ? lang === 'ru'
                              ? '2FA отключено'
                              : '2FA disabled'
                            : lang === 'ru'
                              ? '2FA (TOTP) подтверждено и включено'
                              : '2FA (TOTP) verified and enabled'
                        );
                      })
                      .catch((err) => notifyError(err, 'code'));
                  }}
                  className="ms-btn-primary text-xs"
                >
                  <Icon name="shield" size={14} />
                  <span>
                    {settings.twoFactorEnabled
                      ? lang === 'ru'
                        ? 'Выключить 2FA'
                        : 'Disable 2FA'
                      : lang === 'ru'
                        ? 'Подтвердить и включить'
                        : 'Verify & Enable'}
                  </span>
                </button>
              </div>
            </section>
          </div>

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
      {tab === 'general' && <AppControls lang={lang} />}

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
                  ? 'Локальный узел Rust + SQLite · Офлайн-первая архитектура · GPL-3.0'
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
