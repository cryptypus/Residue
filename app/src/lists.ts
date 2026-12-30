import { api } from './api';
import { createStore } from './store';
import type { Installed } from './types/Installed';
import type { Recording } from './types/Recording';
import type { Running } from './types/Running';

/** What the side lists show. Tabs look here too. */
export const running = createStore<Running[] | null>(null);
export const installed = createStore<Installed[] | null>(null);
export const recordings = createStore<Recording[] | null>(null);
export const refreshRunning = (): Promise<void> => api.running().then(found => running.set(() => found), () => {});
export const refreshInstalled = (): Promise<void> => api.installed().then(found => installed.set(() => found), () => {});
export const refreshRecordings = (): Promise<void> => api.recordings().then(found => recordings.set(() => found), () => {});
/** After something was installed, removed or recorded. */
export const changed = (): void => { void refreshInstalled(); void refreshRecordings(); };
