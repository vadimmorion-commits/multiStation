// Общее для настроек и «Кинотеатра»: необязательный модуль внешнего торрент-движка (узел, `src/engine.rs`).
import { errorText } from '../../lib/humanError';
import { Lang } from '../../types';

export interface EngineConfig {
  enabled: boolean;
  torrserver_url: string;
  acestream_url: string;
}

const ERRORS: Record<string, [string, string]> = {
  engine_bad_address: [
    'Движок должен стоять на этом компьютере или в домашней сети: адрес вида http://127.0.0.1:8090.',
    'The engine must be on this computer or in the home network: an address like http://127.0.0.1:8090.',
  ],
  engine_unreachable: ['Движок не отвечает. Проверьте, что он установлен и запущен.', 'The engine does not answer. Check that it is installed and running.'],
  engine_auth: ['Движок просит пароль. Вход по паролю программа пока не поддерживает.', 'The engine asks for a password. Signing in is not supported yet.'],
  engine_bad_link: ['Вставьте ссылку, которая начинается с magnet: или acestream://.', 'Paste a link that starts with magnet: or acestream://.'],
  engine_not_set: ['Для такой ссылки в настройках не указан адрес движка.', 'No engine address is set in settings for this kind of link.'],
  engine_refused: ['Движок не смог открыть эту ссылку.', 'The engine could not open this link.'],
  engine_no_session: ['Ссылка уже закрыта. Откройте её ещё раз.', 'The link is closed. Open it again.'],
  engine_off: ['Модуль выключен в настройках.', 'The module is turned off in settings.'],
};

export function engineError(e: any, lang: Lang): string {
  const known = ERRORS[e?.code as string];
  return known ? known[lang === 'ru' ? 0 : 1] : errorText(e, 'load');
}
