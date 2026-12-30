import { api } from './api';
import { createStore, remember, remembered } from './store';
import type { Sort } from './types/Sort';

/** What a tab shows. Names and places only: this is what is remembered. */
export type Spec =
  /** `inside`: the place of a file inside that file, and `name` is what it is called there. */
  | { kind: 'file'; path: string; inside?: number[]; name?: string }
  | { kind: 'watch'; path: string; name: string }
  /** `link`: for something from the internet instead of a file. Each has its own number. */
  | { kind: 'sandbox'; path: string; inside?: number[]; name: string; link?: number; initialLink?: string }
  | { kind: 'app'; app: string; name: string; icon: string | null }
  | { kind: 'recording'; recording: string; name: string }
  | { kind: 'install'; path: string | null; sort?: Sort }
  | { kind: 'compare'; left: string; right: string; name: string }
  | { kind: 'apps' } | { kind: 'past' } | { kind: 'rules' } | { kind: 'settings' } | { kind: 'setup' } | { kind: 'sandboxSetup' } | { kind: 'sandboxes' } | { kind: 'download' }
  /** `config`: the one to change, or null for a new one. */
  | { kind: 'config'; config: string | null };
export type Mark = 'busy' | 'live' | null;
/** `isAsleep`: from last time, and not looked at yet. `isFresh`: just opened by the person, so it may start by itself. */
export type Tab = Spec & { id: string; mark: Mark; isAsleep: boolean; isFresh: boolean };
interface Tabs { all: Tab[]; active: string | null; beside: string | null; closed: Spec[]; asking: string | null }

export function idOf(spec: Spec): string {
  switch (spec.kind) {
    case 'file': return `file:${spec.path}${spec.inside?.length ? `|${spec.inside.join('/')}` : ''}`;
    case 'watch': return `watch:${spec.path}`;
    case 'sandbox': return spec.link ? `sandbox:link:${spec.link}` : `sandbox:${spec.path}${spec.inside?.length ? `|${spec.inside.join('/')}` : ''}`;
    case 'app': return `app:${spec.app}`;
    case 'recording': return `recording:${spec.recording}`;
    case 'config': return `config:${spec.config ?? ''}`;
    case 'compare': return `compare:${spec.left}|${spec.right}`;
    default: return spec.kind;
  }
}
export function titleOf(spec: Spec): string {
  switch (spec.kind) {
    case 'file': return (spec.name ?? spec.path).split(/[\\/]/).pop()!;
    case 'watch': case 'app': case 'recording': case 'sandbox': case 'compare': return spec.name || 'Unnamed';
    case 'install': return 'New recording';
    case 'apps': return 'All apps';
    case 'past': return 'All recordings';
    case 'rules': return 'Rules';
    case 'settings': return 'Settings';
    case 'setup': return 'Set up';
    case 'sandboxSetup': return 'Sandbox setup';
    case 'sandboxes': return 'Sandbox';
    case 'download': return 'Windows download';
    case 'config': return spec.config ?? 'New config';
  }
}
/** A file inside of the one that is shown. */
export const insideOf = (spec: Spec & { kind: 'file' }, at: number[], name: string): Spec => ({ kind: 'file', path: spec.path, inside: [...spec.inside ?? [], ...at], name });
export const specOfTab = ({ id: _, mark: __, isAsleep: ___, isFresh: ____, ...spec }: Tab): Spec => spec as Spec;
const specOf = specOfTab;
const same = (a: string, b: string): boolean => a.toLowerCase() === b.toLowerCase();

function readPopped(): Spec | null {
  try {
    const raw = typeof location !== 'undefined' ? new URLSearchParams(location.search).get('pop') : null;
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Spec;
    return parsed && typeof parsed === 'object' && 'kind' in parsed ? parsed : null;
  } catch { return null; }
}
const poppedSpec = readPopped();
/** True when this window was torn off from another Residue window. */
export const isPopped = poppedSpec !== null;

const nothing: { all: Spec[]; active: string | null } = { all: [], active: null };
const old = poppedSpec ? { all: [poppedSpec], active: idOf(poppedSpec) } : remembered('restore', true) ? remembered('tabs', nothing) : nothing;
export const tabs = createStore<Tabs>({ all: old.all.map(spec => ({ ...spec, id: idOf(spec), mark: null, isAsleep: !poppedSpec && idOf(spec) !== old.active, isFresh: false })), active: old.active ?? (old.all[0] ? idOf(old.all[0]) : null), beside: null, closed: [], asking: null });
tabs.subscribe(() => {
  if (isPopped) return;
  const { all, active } = tabs.get();
  remember('tabs', { all: all.filter(tab => tab.kind !== 'install' && tab.kind !== 'download').map(specOf), active });
});

export function open(spec: Spec, inBackground = false): void {
  const id = idOf(spec);
  tabs.set(now => {
    const known = now.all.find(tab => same(tab.id, id));
    const active = inBackground && now.active ? now.active : known?.id ?? id;
    if (known) return { ...now, active, all: now.all.map(tab => tab === known ? { ...tab, ...spec, isAsleep: false, isFresh: tab.isAsleep || spec.kind === 'install' } as Tab : tab) };
    const tab: Tab = { ...spec, id, mark: null, isAsleep: false, isFresh: true };
    const place = now.all.findIndex(item => item.id === now.active) + 1;
    return { ...now, active, all: [...now.all.slice(0, place), tab, ...now.all.slice(place)] };
  });
}
/** The step to show in a recording that is about to open. */
export const jumps = createStore<{ recording: string; step: number } | null>(null);
export const jump = (recording: string, step: number): void => jumps.set(() => ({ recording, step }));
/** A question to run in All recordings when opened from elsewhere. */
export const pendingQuestion = createStore<string | null>(null);
export const askAll = (text: string): void => { pendingQuestion.set(() => text); open({ kind: 'past' }); };
export const openLink = (): void => open({ kind: 'sandbox', path: '', name: 'Link', link: Date.now() });
export const openSandboxLink = (initialLink: string): void => open({ kind: 'sandbox', path: '', name: 'Link', link: Date.now(), initialLink });
export function openMany(specs: Spec[]): void {
  if (specs.length === 0) return;
  tabs.set(now => {
    let all = [...now.all];
    let insertAt = all.findIndex(item => item.id === now.active) + 1;
    let firstId: string | null = null;
    for (const spec of specs) {
      const id = idOf(spec);
      const known = all.find(tab => same(tab.id, id));
      if (!firstId) firstId = known?.id ?? id;
      if (known) {
        all = all.map(tab => tab === known ? { ...tab, ...spec, isAsleep: false, isFresh: tab.isAsleep || spec.kind === 'install' } as Tab : tab);
      } else {
        const tab: Tab = { ...spec, id, mark: null, isAsleep: false, isFresh: true };
        all.splice(insertAt++, 0, tab);
      }
    }
    return { ...now, active: firstId ?? now.active, all };
  });
}
export const openFiles = (paths: string[]): void => openMany(paths.map(path => ({ kind: 'file', path })));
export const openInSandbox = (paths: string[]): void => openMany(paths.map(path => ({ kind: 'sandbox', path, name: path.split(/[\\/]/).pop()! })));
/** What is dropped on the page of the sandbox is meant for it. */
export const isForSandbox = ({ all, active }: Tabs): boolean => all.find(tab => tab.id === active)?.kind === 'sandboxes';
export const drop = (paths: string[]): void => (isForSandbox(tabs.get()) ? openInSandbox : openFiles)(paths);
export const activate = (id: string): void => tabs.set(now => {
  if (now.beside === id && now.active && now.active !== id) {
    return { ...now, active: id, beside: now.active, all: now.all.map(tab => tab.id === id && tab.isAsleep ? { ...tab, isAsleep: false } : tab) };
  }
  return { ...now, active: id, all: now.all.map(tab => tab.id === id && tab.isAsleep ? { ...tab, isAsleep: false } : tab) };
});
export const splitWith = (id: string): void => tabs.set(now => {
  if (now.beside === id) return { ...now, beside: null };
  if (now.active === id) {
    const other = now.all.find(tab => tab.id !== id);
    if (!other) return now;
    return { ...now, beside: other.id, all: now.all.map(tab => tab.id === other.id ? { ...tab, isAsleep: false } : tab) };
  }
  if (!now.all.some(tab => tab.id === id)) return now;
  return { ...now, beside: id, all: now.all.map(tab => tab.id === id ? { ...tab, isAsleep: false } : tab) };
});
/** Places a dragged tab into the left or right split pane alongside another open tab. */
export const splitSide = (id: string, side: 'left' | 'right'): void => tabs.set(now => {
  if (now.all.length < 2 || !now.all.some(tab => tab.id === id)) return now;
  const other = id === now.active
    ? (now.beside && now.beside !== id ? now.beside : now.all.find(tab => tab.id !== id)!.id)
    : (now.active ?? now.all.find(tab => tab.id !== id)!.id);
  const nextActive = side === 'left' ? id : other;
  const nextBeside = side === 'left' ? other : id;
  return {
    ...now,
    active: nextActive,
    beside: nextBeside,
    all: now.all.map(tab => (tab.id === nextActive || tab.id === nextBeside) ? { ...tab, isAsleep: false } : tab),
  };
});
export const unsplit = (): void => tabs.set(now => now.beside ? { ...now, beside: null } : now);
/** Removes a tab from this window without closing its shared backend state (used when popping out into a new window). */
export function detach(id: string): void {
  tabs.set(now => {
    const place = now.all.findIndex(item => item.id === id);
    if (place < 0) return now;
    const all = now.all.filter(item => item.id !== id);
    let active = now.active, beside = now.beside;
    if (beside === id) beside = null;
    if (active === id) {
      if (beside) { active = beside; beside = null; }
      else active = all[Math.min(place, all.length - 1)]?.id ?? null;
    }
    return { ...now, active, beside, all: all.map(item => item.id === active ? { ...item, isAsleep: false } : item) };
  });
}
export function closeOthers(keepId: string): void {
  for (const tab of tabs.get().all) {
    if (tab.id !== keepId) close(tab.id);
  }
}
export const step = (by: number): void => {
  const { all, active } = tabs.get();
  if (all.length) activate(all[(all.findIndex(tab => tab.id === active) + by + all.length) % all.length]!.id);
};
export const setMark = (id: string, mark: Mark): void => tabs.set(now => now.all.some(tab => tab.id === id && tab.mark !== mark) ? { ...now, all: now.all.map(tab => tab.id === id ? { ...tab, mark } : tab) } : now);

/** Asks first if a watch would end. The watch of an installer belongs to its recording and goes on. */
export function close(id: string, isSure = false): void {
  const tab = tabs.get().all.find(item => item.id === id);
  if (!tab) return;
  if ((tab.kind === 'watch' || tab.kind === 'sandbox') && tab.mark === 'live' && !isSure) { tabs.set(now => ({ ...now, asking: id, active: id })); return; }
  tabs.set(now => {
    const place = now.all.indexOf(tab), all = now.all.filter(item => item !== tab);
    let beside = now.beside === id ? null : now.beside;
    let active = now.active;
    if (active === id) {
      if (beside) { active = beside; beside = null; }
      else active = all[Math.min(place, all.length - 1)]?.id ?? null;
    }
    return { closed: tab.kind === 'install' || tab.kind === 'download' ? now.closed : [...now.closed, specOf(tab)].slice(-20), asking: null, active, beside, all: all.map(item => item.id === active ? { ...item, isAsleep: false } : item) };
  });
  if (tab.kind === 'file' || tab.kind === 'watch' || tab.kind === 'sandbox' || tab.kind === 'compare') void api.close({ source: tab.id }).catch(() => {});
}
export const stay = (): void => tabs.set(now => ({ ...now, asking: null }));
export function reopen(): void {
  const spec = tabs.get().closed.at(-1);
  if (!spec) return;
  tabs.set(now => ({ ...now, closed: now.closed.slice(0, -1) }));
  open(spec);
}
export const move = (id: string, to: number): void => tabs.set(now => {
  const from = now.all.findIndex(tab => tab.id === id);
  if (from < 0 || to < 0 || to >= now.all.length || from === to) return now;
  const all = [...now.all];
  all.splice(to, 0, ...all.splice(from, 1));
  return { ...now, all };
});
