// Тексты предупреждения о полном выключении узла (без зависимостей: их читают и компонент, и e2e-тесты).

/** Предупреждение перед полным выключением узла: формулировка согласована в плане волны 5 (блок 23). */
export const SHUTDOWN_WARNING_RU =
  'Узел будет выключен. Пока он выключен, этот компьютер не получает сообщения, не синхронизируется и недоступен для других устройств семьи: взять с него файлы нельзя. Включить снова можно запуском приложения.';
export const SHUTDOWN_WARNING_EN =
  'The node will be shut down. While it is off, this computer does not receive messages, does not sync and is unreachable for other family devices: files cannot be fetched from it. To turn it on again, start the application.';
