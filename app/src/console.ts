import { api } from './api';
import { createStore } from './store';

export type LogLevel = 'info' | 'ok' | 'warn' | 'err' | 'cmd' | 'vm' | 'net' | 'ui';

/** Whether the live Windows console window is currently visible (hidden by default). */
export const consoleOn = createStore(false);

export async function refreshConsole(): Promise<void> {
  try {
    const on = await api.console_is_on();
    consoleOn.set(() => on);
  } catch { /* ignore in tests without backend */ }
}

export async function setConsole(on: boolean): Promise<boolean> {
  const next = await api.set_console({ on });
  consoleOn.set(() => next);
  return next;
}

export function toggleConsole(): Promise<boolean> {
  return setConsole(!consoleOn.get());
}

/** Sends a structured live log entry to the Residue console buffer (and live terminal if visible). */
export function logAction(level: LogLevel, scope: string, message: string, detail?: string): void {
  void api.console_log({ level, scope, message, detail: detail ?? null }).catch(() => {});
}
