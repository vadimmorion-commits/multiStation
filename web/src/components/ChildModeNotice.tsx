import React from 'react';
import { Lang } from '../api';
import { useDeviceRole } from '../lib/deviceRole';
import { SoftNotice } from './SoftNotice';

/** Где показывается подсказка: у каждого раздела своя фраза о том, что меняет взрослый. */
export type ChildNoticePlace = 'settings' | 'network' | 'backups' | 'media' | 'cinema' | 'explorer';

/** Сеть, когда родитель разрешил подключать новые устройства. */
const NETWORK_WITH_DEVICES = {
  ru: 'Это детский профиль. Подключать новые устройства разрешено; остальное в сети меняет взрослый.',
  en: 'This is a child profile. Connecting new devices is allowed; an adult changes everything else here.',
};

const TEXT: Record<ChildNoticePlace, { ru: string; en: string }> = {
  settings: {
    ru: 'Это детский профиль. Оформление и звук можно настраивать; вход и защиту, обновление программы и подключения меняет взрослый (для этого он переключает роль в «Настройки» → «Безопасность» → «Родительский контроль»).',
    en: 'This is a child profile. You can change the look and sound; sign-in and protection, app updates and connections are changed by an adult (by switching the role in "Settings" → "Security" → "Parental controls").',
  },
  network: {
    ru: 'Это детский профиль. Создать семью, войти в другую и подключать новые устройства может взрослый.',
    en: 'This is a child profile. Creating a family, joining another one and connecting new devices is done by an adult.',
  },
  backups: {
    ru: 'Это детский профиль. Резервные копии создаёт и восстанавливает взрослый.',
    en: 'This is a child profile. Backups are created and restored by an adult.',
  },
  cinema: {
    ru: 'Это детский профиль. Раздел «Кинотеатр» и список источников видео открывает взрослый.',
    en: 'This is a child profile. Cinema and video sources are managed by an adult.',
  },
  explorer: {
    ru: 'Это детский профиль. Проводник по файлам устройств семьи открывает взрослый.',
    en: 'This is a child profile. The file explorer is opened by an adult.',
  },
  media: {
    ru: 'Это детский профиль. Папки для поиска музыки и видео выбирает взрослый.',
    en: 'This is a child profile. Folders for music and video are chosen by an adult.',
  },
};

/** Спокойная подсказка в детском профиле; у взрослого ничего не показывает. */
export const ChildModeNotice: React.FC<{ lang: Lang; place: ChildNoticePlace }> = ({ lang, place }) => {
  const role = useDeviceRole();
  if (!role.child) return null;
  const text = place === 'network' && role.restrictions.allowNewDevices ? NETWORK_WITH_DEVICES : TEXT[place];
  return (
    <SoftNotice kind="info" testId={`child-notice-${place}`}>
      {lang === 'ru' ? text.ru : text.en}
    </SoftNotice>
  );
};
