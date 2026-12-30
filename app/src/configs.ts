import { kept, optionsFrom, usual } from './Choices';
import { createStore, remember, remembered } from './store';
import type { Options } from './types/Options';

type Config = Partial<Options>;
/** There from the start. They stay as they are, and a copy can be changed. */
export const ready: Record<string, Config> = {
  Balanced: kept(usual), Quick: kept({ ...usual, seconds: 30 }), Thorough: kept({ ...usual, seconds: 600 }), Offline: kept({ ...usual, network: 'off' }),
};
/** The ones the person made, by name. */
export const configs = createStore<Record<string, Config>>(remembered('runs', {}));
/** The one that was picked last. */
export const chosen = createStore<string>(remembered('config', 'Balanced'));
configs.subscribe(() => remember('runs', configs.get()));
chosen.subscribe(() => remember('config', chosen.get()));

export const isReady = (name: string): boolean => Object.hasOwn(ready, name);
export const configOf = (name: string, own = configs.get()): Config | null => isReady(name) ? ready[name]! : Object.hasOwn(own, name) ? own[name]! : null;
// In one order, wherever it came from.
const written = (options: Config): string => { const { traffic, ...rest } = kept(optionsFrom(options)); const sorted = (part: object): [string, unknown][] => Object.entries(part).sort(([a], [b]) => a < b ? -1 : 1); return JSON.stringify([sorted(rest), sorted(traffic!)]); };
export const isSame = (a: Config, b: Config): boolean => written(a) === written(b);

/** What the options are called, and whether they are still what that name means. */
export function named(options: Options, own: Record<string, Config>, last: string): { name: string; isChanged: boolean } {
  const names = [last, ...Object.keys(ready), ...Object.keys(own)], name = names.find(name => { const config = configOf(name, own); return config !== null && isSame(config, options); });
  return name !== undefined ? { name, isChanged: false } : { name: configOf(last, own) ? last : 'Balanced', isChanged: true };
}
/** Why it cannot be called that, or null. `old`: what it is called now. */
export function whyNotNamed(name: string, old: string | null, own = configs.get()): string | null {
  const same = (other: string): boolean => other.toLowerCase() === name.trim().toLowerCase();
  if (!name.trim()) return 'It needs a name';
  return Object.keys(ready).some(same) || Object.keys(own).some(other => other !== old && same(other)) ? 'There is one with this name' : null;
}
export function saveConfig(name: string, options: Options, old: string | null = null): void {
  configs.set(now => ({ ...Object.fromEntries(Object.entries(now).filter(([other]) => other !== old)), [name.trim()]: kept(options) }));
  chosen.set(() => name.trim());
}
export function forgetConfig(name: string): void {
  configs.set(now => Object.fromEntries(Object.entries(now).filter(([other]) => other !== name)));
  if (chosen.get() === name) chosen.set(() => 'Balanced');
}
