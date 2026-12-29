// Связь сцены «Шедевр» с панелью быстрого выбора: настроения и действия выбранной темы.
import { useSyncExternalStore } from 'react';

export interface SceneControl {
  labelRu: string;
  labelEn: string;
  run: () => void;
}

export interface SceneControls {
  titleRu: string;
  titleEn: string;
  moods: (SceneControl & { id: string; active: boolean })[];
  actions: SceneControl[];
}

let current: SceneControls | null = null;
const listeners = new Set<() => void>();

const set = (next: SceneControls | null) => {
  current = next;
  listeners.forEach((l) => l());
};

/** Вызывает сцена; возвращает снятие. */
export function publishControls(build: () => SceneControls): () => void {
  set(build());
  return () => set(null);
}

export function useSceneControls(): SceneControls | null {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => current,
  );
}
