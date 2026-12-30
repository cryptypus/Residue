import { api } from './api';
import { createStore } from './store';
import type { Arriving } from './types/Arriving';
import type { Making } from './types/Making';

/** The Windows for the sandbox on its way here. */
export const arriving = createStore<Arriving>({ step: 'none', done: 0, all: 0, speed: 0, error: null });
/** The machine that is being made or changed. */
export const making = createStore<Making | null>(null);
export const refreshMaking = (): Promise<void> => api.making().then(next => making.set(() => next), () => { /* The next look tells more. */ });
let timer: ReturnType<typeof setTimeout> | undefined;
/** Asks again for as long as something happens. */
export async function refreshArriving(): Promise<void> {
  clearTimeout(timer);
  try {
    const next = await api.arriving();
    arriving.set(now => JSON.stringify(now) === JSON.stringify(next) ? now : next);
    if (next.step === 'making') void refreshMaking();
    if (['waiting', 'loading', 'making', 'ready'].includes(next.step)) timer = setTimeout(() => void refreshArriving(), next.step === 'ready' ? 4000 : 1000);
  } catch { /* The next look tells more. */ }
}
export const share = ({ done, all }: Arriving): number => all > 0 ? Math.min(100, Math.floor(done / all * 100)) : 0;
