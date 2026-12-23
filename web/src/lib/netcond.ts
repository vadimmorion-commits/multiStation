// Состояние сети, которое определил узел (`network_condition` из проверки сети).
// Проверку запускают на экране «Помощь по локальной сети». Определённое узлом состояние хранится отдельно от ручного
// выбора в «Обзоре» (симулятор) и вместе со временем проверки: через DETECTED_TTL_MS оно считается устаревшим,
// и приложение возвращается к ручному выбору. Смысл ручного симулятора от этого не меняется.
import type { Lang, NetworkCondition } from '../types';

/** Сколько живёт определённое узлом состояние. Дольше этого проверке уже нельзя доверять (сеть могла измениться). */
export const DETECTED_TTL_MS = 5 * 60 * 1000;

export interface DetectedCondition {
  condition: NetworkCondition;
  /** Когда проверка получена, мс от начала эпохи. */
  at: number;
}

export interface ManualCondition {
  condition: NetworkCondition;
  /** Когда выбрано вручную; 0 — значение по умолчанию, пока пользователь ничего не выбирал. */
  at: number;
}

/** Откуда взято текущее состояние сети: ручной выбор или проверка сети на узле. */
export type ConditionSource = { kind: 'manual' } | { kind: 'detected'; at: number };

type Listener = (c: DetectedCondition | null) => void;

const listeners = new Set<Listener>();
let detected: DetectedCondition | null = null;

/** Последнее состояние, определённое узлом (или null). Свежесть проверяет вызывающий через `isDetectedFresh`. */
export const detectedCondition = (): DetectedCondition | null => detected;

/**
 * Сообщить результат проверки сети. `null` (узел не смог определить состояние) убирает прежнее определённое состояние:
 * оставлять старое после новой проверки без ответа нельзя.
 */
export function publishDetectedCondition(c: NetworkCondition | null | undefined, at: number = Date.now()): void {
  detected = c ? { condition: c, at } : null;
  listeners.forEach((l) => l(detected));
}

/** Подписка на изменения; возвращает функцию отписки. */
export function subscribeDetectedCondition(l: Listener): () => void {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

export const isDetectedFresh = (d: DetectedCondition | null, now: number): d is DetectedCondition =>
  !!d && now - d.at >= 0 && now - d.at < DETECTED_TTL_MS;

/**
 * Итоговое состояние: свежее определённое узлом побеждает ручной выбор, сделанный до проверки; ручной выбор,
 * сделанный после проверки, побеждает проверку; устаревшая проверка не учитывается.
 */
export function resolveCondition(
  manual: ManualCondition,
  d: DetectedCondition | null,
  now: number,
): { condition: NetworkCondition; source: ConditionSource } {
  if (isDetectedFresh(d, now) && d.at >= manual.at) {
    return { condition: d.condition, source: { kind: 'detected', at: d.at } };
  }
  return { condition: manual.condition, source: { kind: 'manual' } };
}

/**
 * Подпись состояния, определённого узлом. `restricted` от узла — «есть замечания», а не «блокировки / DPI»;
 * `lan_only` — «работает в своей сети», а не «без интернета» (доступ из интернета мог быть просто не настроен).
 */
export function detectedLabel(c: NetworkCondition, lang: Lang): string {
  const ru = lang === 'ru';
  switch (c) {
    case 'normal':
      return ru ? 'Сеть в порядке' : 'The network looks fine';
    case 'restricted':
      return ru ? 'Есть замечания по сети' : 'There are network issues to look at';
    case 'lan_only':
      return ru ? 'Работает в своей сети; доступ из интернета не настроен' : 'Works on your own network; access from the internet is not set up';
    case 'offline':
      return ru ? 'Нет сети' : 'No network';
  }
}

/** Время проверки для подписи (HH:MM). */
export function formatCheckTime(at: number, lang: Lang): string {
  return new Date(at).toLocaleTimeString(lang === 'ru' ? 'ru-RU' : 'en-GB', { hour: '2-digit', minute: '2-digit' });
}
