import { layouts } from './look';
import { createStore, remember, remembered, useStore } from './store';

export interface Action { id: string; text: string; keys: string; group: 'General' | 'Tabs' | 'Pages' | 'Look' }
/** Everything that can have a shortcut, and the one it has at first. */
export const actions: Action[] = [
  { id: 'everything', text: 'Commands', keys: 'Ctrl+K', group: 'General' }, { id: 'commands', text: 'Only commands', keys: 'Ctrl+Shift+P', group: 'General' }, { id: 'find', text: 'Search', keys: 'Ctrl+F', group: 'General' },
  { id: 'open', text: 'Open file', keys: 'Ctrl+O', group: 'General' }, { id: 'record', text: 'New recording', keys: 'Ctrl+N', group: 'General' },
  { id: 'close', text: 'Close tab', keys: 'Ctrl+W', group: 'Tabs' }, { id: 'reopen', text: 'Reopen closed tab', keys: 'Ctrl+Shift+T', group: 'Tabs' }, { id: 'next', text: 'Next tab', keys: 'Ctrl+Tab', group: 'Tabs' }, { id: 'previous', text: 'Previous tab', keys: 'Ctrl+Shift+Tab', group: 'Tabs' },
  { id: 'earlier', text: 'Move tab left', keys: 'Ctrl+Shift+PageUp', group: 'Tabs' }, { id: 'later', text: 'Move tab right', keys: 'Ctrl+Shift+PageDown', group: 'Tabs' },
  { id: 'analyze', text: 'Analyze', keys: 'Ctrl+1', group: 'Pages' }, { id: 'apps', text: 'Apps', keys: 'Ctrl+2', group: 'Pages' }, { id: 'recordings', text: 'Record', keys: 'Ctrl+3', group: 'Pages' }, { id: 'sandboxes', text: 'Sandbox', keys: 'Ctrl+5', group: 'Pages' }, { id: 'rules', text: 'Rules', keys: 'Ctrl+4', group: 'Pages' }, { id: 'settings', text: 'Settings', keys: 'Ctrl+,', group: 'Pages' },
  { id: 'list', text: 'Side list', keys: 'Ctrl+B', group: 'Look' }, { id: 'names', text: 'Menu names', keys: 'Ctrl+Shift+B', group: 'Look' }, { id: 'bar', text: 'Activity bar', keys: 'Ctrl+J', group: 'Look' }, { id: 'views', text: 'Views beside or above', keys: 'Alt+V', group: 'Look' }, { id: 'details', text: 'Details beside or below', keys: 'Alt+D', group: 'Look' }, { id: 'theme', text: 'Next theme', keys: 'Alt+T', group: 'Look' },
  ...layouts.map(([name, text], index): Action => ({ id: `layout:${name}`, text, keys: `Alt+${index + 1}`, group: 'Look' })),
];

/** Only what the person changed. An empty text means none. */
export const changedKeys = createStore<Record<string, string>>(remembered('keys', {}));
changedKeys.subscribe(() => remember('keys', changedKeys.get()));
export const keysFor = (id: string, changed = changedKeys.get()): string => changed[id] ?? actions.find(action => action.id === id)?.keys ?? '';
export const useKeys = (): ((id: string) => string) => { const changed = useStore(changedKeys); return id => keysFor(id, changed); };
export const spoken = (keys: string): string => keys.replaceAll('+', ' ').replace('PageUp', 'Page Up').replace('PageDown', 'Page Down');

type Press = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>;
/** "Ctrl+Shift+T", or null while only Ctrl, Shift or Alt is down. */
export function pressed({ key, code, ctrlKey, altKey, shiftKey, metaKey }: Press): string | null {
  if (metaKey || ['Control', 'Shift', 'Alt', 'AltGraph', 'Dead', 'Process'].includes(key)) return null;
  // Digits by their place, because Shift and other keyboards turn them into signs.
  const name = /^Digit\d$/.test(code) ? code.slice(5) : key === ' ' ? 'Space' : key.length === 1 ? key.toUpperCase() : key;
  return [ctrlKey && 'Ctrl', altKey && 'Alt', shiftKey && 'Shift', name].filter(Boolean).join('+');
}
const taken = ['Ctrl+C', 'Ctrl+V', 'Ctrl+X', 'Ctrl+A', 'Ctrl+Z', 'Ctrl+Y', 'Alt+F4', 'Alt+Tab', 'Alt+Space', 'Ctrl+Enter'];
/** Why these keys cannot be used for it, or null. */
export function whyNot(id: string, keys: string, changed = changedKeys.get()): string | null {
  if (!/^(Ctrl|Alt)\+/.test(keys) && !/^(Shift\+)?F([1-9]|1[0-2])$/.test(keys)) return 'Use Ctrl, Alt or F1 to F12';
  // On many keyboards both together write signs such as @.
  if (keys.startsWith('Ctrl+Alt+')) return 'Ctrl and Alt together write signs';
  if (taken.includes(keys)) return `${spoken(keys)} belongs to Windows`;
  const other = actions.find(action => action.id !== id && keysFor(action.id, changed) === keys);
  return other ? `${spoken(keys)} is ${other.text}` : null;
}
export const setKeys = (id: string, keys: string | null): void => changedKeys.set(now => { const next = { ...now }; if (keys === null || keys === actions.find(action => action.id === id)?.keys) delete next[id]; else next[id] = keys; return next; });
