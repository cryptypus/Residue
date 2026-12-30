import type { Group } from './types/Group';
import type { Plan } from './types/Plan';
import type { Sort } from './types/Sort';

/** `hand`: nothing is started, only the PC is read before and after. */
export type Way = Sort | 'hand';

const all: Omit<Plan, 'sort'> = { compares: false, probe: true, memory: true, reads: true, skips: [], words: '', seconds: 0, finishes: true };
export const usual: Record<Sort, Plan> = {
  // It is opened once after it was installed, so only the person knows when it is over.
  installer: { ...all, sort: 'installer', compares: true, finishes: false },
  app: { ...all, sort: 'app' },
  // Games read all the time, and some take a probe for a cheat.
  game: { ...all, sort: 'game', probe: false, memory: false, reads: false, skips: ['threads', 'memory', 'modules', 'injection', 'crypto', 'locks'] },
  script: { ...all, sort: 'script', compares: true, memory: false },
};
/** What was remembered may be from another version. */
export const planFrom = (sort: Sort, old: Partial<Plan>): Plan => ({ ...usual[sort], ...old, sort, words: '' });
/** Arguments are never written down. */
export const keptPlan = ({ words: _, ...plan }: Plan): Partial<Plan> => plan;

/** Processes are always recorded, because everything else hangs on them. */
export const parts: [string, Group[]][] = [
  ['Files', ['files']], ['Registry', ['registry']], ['Network', ['network']], ['Services and tasks', ['services', 'tasks', 'com', 'wmi']],
  ['Memory and code', ['threads', 'memory', 'modules', 'injection']], ['Screen and input', ['clipboard', 'screen', 'input']], ['Encryption', ['crypto']], ['Locks', ['locks']],
];
/** What Windows itself tells about a program. */
export const outside: Group[] = ['files', 'registry', 'network', 'tasks'];
export const skipsWith = (skips: Group[], groups: Group[], isOn: boolean): Group[] => [...skips.filter(group => !groups.includes(group)), ...(isOn ? [] : groups)];

const scripts = ['ps1', 'bat', 'cmd', 'js', 'jse', 'vbs', 'vbe', 'wsf', 'py', 'pyw'];
export const isScript = (path: string): boolean => scripts.includes(path.split('.').pop()!.toLowerCase());
/** Why a file cannot be recorded like this. */
export function misfit(way: Way, path: string): string | null {
  const ending = path.split('.').pop()!.toLowerCase();
  if (way === 'hand') return null;
  if (way === 'script') return isScript(path) ? null : 'This is not a script.';
  if (way === 'installer') return ending === 'exe' || ending === 'msi' ? null : 'This is not an installer.';
  return ending === 'exe' ? null : 'Only .exe files can be recorded as this.';
}
