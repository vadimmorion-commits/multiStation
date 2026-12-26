// Рекомендации по программе: переключатель в настройках и список в колокольчике.
import React, { useEffect, useState } from 'react';
import { nodeApi } from '../api';
import { dismissTip, refreshTips, useTips } from '../lib/notify';
import type { Lang } from '../types';
import { Icon } from './Icons';

const TEXT: Record<string, [string, string]> = {
  no_password: [
    'Пароль на вход не задан. Если компьютером пользуются другие, задайте его: Настройки → Безопасность.',
    'No sign-in password is set. If others use this computer, set one: Settings → Security.',
  ],
  no_backup: [
    'Автоматические резервные копии выключены. Включить можно в разделе «Копии».',
    'Automatic backups are off. You can turn them on in Backups.',
  ],
  sync_off: [
    'Фоновая синхронизация с семьёй выключена: изменения придут только при ручной синхронизации.',
    'Background family sync is off: changes arrive only when you sync by hand.',
  ],
  few_recovery_codes: [
    'Резервных кодов почти не осталось. Выпустите новые: Настройки → Безопасность.',
    'Few recovery codes are left. Make new ones: Settings → Security.',
  ],
  battery: [
    'Телефон может усыплять приложение ради батареи, и фоновая синхронизация будет прерываться. Разрешить работу в фоне можно в настройках приложения.',
    'The phone may put the app to sleep to save battery, interrupting background sync. You can allow background work in the app settings.',
  ],
};

export const TipsList: React.FC<{ lang: Lang }> = ({ lang }) => {
  const tips = useTips();
  const ru = lang === 'ru';
  useEffect(() => {
    void refreshTips();
  }, []);
  const known = tips.filter((id) => TEXT[id]);
  if (!known.length) return null;
  return (
    <div className="space-y-2" data-testid="tip-list">
      <span className="text-[11px] font-semibold text-[var(--text-secondary)]">{ru ? 'Рекомендации' : 'Suggestions'}</span>
      <ul className="divide-y divide-[var(--border-hairline)]">
        {known.map((id) => (
          <li key={id} className="py-2 flex items-start gap-2">
            <Icon name="info" size={13} className="mt-0.5 shrink-0 text-[var(--text-secondary)]" />
            <div className="min-w-0 flex-1 text-xs text-[var(--text-primary)] break-words">{TEXT[id][ru ? 0 : 1]}</div>
            <button
              type="button"
              data-testid={`tip-dismiss-${id}`}
              onClick={() => dismissTip(id)}
              className="text-[11px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer shrink-0"
            >
              {ru ? 'Скрыть' : 'Dismiss'}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
};

export const TipsToggle: React.FC<{ lang: Lang }> = ({ lang }) => {
  const [enabled, setEnabled] = useState(false);
  useEffect(() => {
    nodeApi('/api/tips')
      .then((r) => setEnabled(!!r.enabled))
      .catch(() => {});
  }, []);
  return (
    <section className="ms-card p-6">
      <label className="flex items-start gap-2 text-sm text-[var(--text-primary)]">
        <input
          type="checkbox"
          data-testid="tips-toggle"
          checked={enabled}
          onChange={(e) => {
            const on = e.target.checked;
            setEnabled(on);
            nodeApi('/api/tips', 'POST', { enabled: on })
              .then(() => refreshTips())
              .catch(() => setEnabled(!on));
          }}
        />
        <span>
          {lang === 'ru'
            ? 'Показывать рекомендации по программе в уведомлениях'
            : 'Show suggestions about the app in notifications'}
        </span>
      </label>
    </section>
  );
};
