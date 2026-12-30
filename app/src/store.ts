import { useSyncExternalStore } from 'react';

export interface Store<T> { get: () => T; set: (change: (now: T) => T) => void; subscribe: (listener: () => void) => () => void }

export function createStore<T>(start: T): Store<T> {
  let value = start;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set: change => { const next = change(value); if (next !== value) { value = next; listeners.forEach(listener => listener()); } },
    subscribe: listener => { listeners.add(listener); return () => { listeners.delete(listener); }; },
  };
}
export const useStore = <T,>(store: Store<T>): T => useSyncExternalStore(store.subscribe, store.get);

/** A small choice that is still there tomorrow. */
export function remembered<T>(name: string, start: T): T {
  try { const text = localStorage.getItem(name); return text === null ? start : JSON.parse(text) as T; } catch { return start; }
}
export const remember = (name: string, value: unknown): void => { localStorage.setItem(name, JSON.stringify(value)); };
