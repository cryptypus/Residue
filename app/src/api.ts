import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Arriving } from './types/Arriving';
import type { Asked } from './types/Asked';
import type { Balance } from './types/Balance';
import type { Brief } from './types/Brief';
import type { Listed } from './types/Listed';
import type { Moment } from './types/Moment';
import type { Counts } from './types/Counts';
import type { Graph } from './types/Graph';
import type { Links } from './types/Links';
import type { Match } from './types/Match';
import type { Rule } from './types/Rule';
import type { Detail } from './types/Detail';
import type { Installed } from './types/Installed';
import type { Item } from './types/Item';
import type { List } from './types/List';
import type { Making } from './types/Making';
import type { Options } from './types/Options';
import type { Plan } from './types/Plan';
import type { Run } from './types/Run';
import type { RunStage } from './types/RunStage';
import type { RunState } from './types/RunState';
import type { Sandboxes } from './types/Sandboxes';
import type { Drawn } from './types/Drawn';
import type { Only } from './types/Only';
import type { CodePlace } from './types/CodePlace';
import type { CodeRows } from './types/CodeRows';
import type { Sheet } from './types/Sheet';
import type { Step } from './types/Step';
import type { Ties } from './types/Ties';
import type { Location } from './types/Location';
import type { Overview } from './types/Overview';
import type { Page } from './types/Page';
import type { Query } from './types/Query';
import type { Recording } from './types/Recording';
import type { Report } from './types/Report';
import type { Running } from './types/Running';
import type { Sort } from './types/Sort';
import type { Summary } from './types/Summary';

export interface About { supportsLiveWatch: boolean; sampledWatch: boolean; version: string; isAdministrator: boolean; onlyTests: boolean }
export type Signature = 'valid' | 'invalid' | 'unsigned' | 'unknown';
/** A file, and the place of the one inside it that is meant. */
export interface At { path: string; inside: number[] }
export interface Found { source: string; count: number; gaps: string[] }
/** `share`: 0 to 100. */
export interface Compared extends Found { share: number }
export interface Analysis { source: string; report: Report; counts: Counts; isLocked: boolean; signature: Signature; signer: string | null; matches: Match[] }
/** `score`: 0 to 10. The findings themselves are a list. */
export interface Verdict { score: number; findings: number; gaps: string[] }
export interface Chosen { name: string; signature: Signature; signer: string | null; sort: Sort }
/** `outside`: processes without the probe, and `reason` for the first of them. */
export interface Progress { steps: number; lost: number; isOver: boolean; isFull: boolean; isReadingMemory: boolean; processes: number; outside: number; reason: string | null; held: number; words: number }
/** Older recordings have no timeline and so no progress. */
export interface Seen { overview: Overview; progress: Progress | null }
export interface Waiting { path: string; what: 'analyze' | 'watch' | 'install' | 'sandbox' }
/** For the machine. Places go from 0 to 1 across its screen. */
export type Order = { move: { x: number; y: number } } | { click: { x: number; y: number; isRight: boolean } } | { double: { x: number; y: number } } | { scroll: { x: number; y: number; by: number } } | { key: number } | { keys: number[] } | { text: string } | { longer: number };
export type MenuEntry = 'analyze' | 'sandbox';
/** `folder`: where dropped files lie, as "dropped\3.bin". */
export interface Left { run: Run; folder: string; packets: boolean }

export interface Api {
  about(): Promise<About>;
  progress(): Promise<number>;
  recordings(): Promise<Recording[]>;
  start(args: { name: string }): Promise<Recording>;
  program(args: { path: string }): Promise<Chosen>;
  record(args: { path: string; name: string; plan: Plan; isRunning: boolean }): Promise<Recording>;
  finish(args: { id: string }): Promise<Recording>;
  look(args: { id: string }): Promise<Item[]>;
  recorded(args: { id: string }): Promise<Seen>;
  forget(args: { id: string }): Promise<void>;
  removals(): Promise<Summary[]>;
  remove(args: { id: string; indexes: number[] }): Promise<Summary>;
  restore(args: { id: string }): Promise<Summary>;
  discard(args: { id: string }): Promise<void>;
  analyze(args: At): Promise<Analysis>;
  deeper(args: At & { what: 'texts' | 'functions' | 'rows' }): Promise<Found>;
  code_rows(args: At & { source: string; only: Only; start: number; count: number }): Promise<CodeRows>;
  code_find(args: At & { source: string; only: Only; text: string; after: number | null }): Promise<CodePlace | null>;
  code_ties(args: { source: string; function: number }): Promise<Ties | null>;
  code_sheet(args: { source: string; only: Only; part: number | null; holding: number | null }): Promise<Sheet>;
  code_drawn(args: { source: string; functions: number[] }): Promise<Drawn[]>;
  code_steps(args: At & { source: string; blocks: [number, number][] }): Promise<Step[][]>;
  bytes(args: At & { from: number }): Promise<{ part: string; all: number }>;
  find(args: At & { from: number; text: string }): Promise<number | null>;
  compare(args: At & { other: string }): Promise<Compared>;
  unlock(args: { path: string; password: string }): Promise<void>;
  pick_files(): Promise<string[]>;
  pick_program(): Promise<string | null>;
  waiting_files(): Promise<Waiting[]>;
  icon(args: { path: string }): Promise<string | null>;
  show_path(args: { path: string }): Promise<void>;
  running(): Promise<Running[]>;
  watch(args: { source: string; path: string }): Promise<void>;
  launch(args: { source: string; path: string; words: string }): Promise<void>;
  read_memory(args: { source: string }): Promise<void>;
  trust(args: { path: string }): Promise<void>;
  detail(args: { source: string; index: number }): Promise<Detail>;
  graph(args: { source: string }): Promise<Graph>;
  links(args: { source: string; name: string }): Promise<Links>;
  findings(args: { source: string }): Promise<Verdict>;
  rules(args: { again: boolean }): Promise<Rule[]>;
  set_rules(args: { ids: string[]; on: boolean }): Promise<void>;
  try_rules(): Promise<number>;
  show_rules(): Promise<void>;
  seen(args: { source: string }): Promise<Seen | null>;
  stop(args: { source: string }): Promise<Seen | null>;
  installed(): Promise<Installed[]>;
  locations(args: { id: string }): Promise<Location[]>;
  uninstall(args: { id: string }): Promise<Recording>;
  uninstall_by_hand(args: { id: string }): Promise<Recording>;
  menu_is_on(args: { entry: MenuEntry }): Promise<boolean>;
  set_menu(args: { entry: MenuEntry; on: boolean }): Promise<void>;
  open_installed_apps(): Promise<void>;
  restart_as_administrator(args?: { what: 'watch' | 'install' | 'sandbox'; path: string }): Promise<void>;
  sandboxes(): Promise<Sandboxes>;
  making(): Promise<Making>;
  update_machine(args: { id: string }): Promise<void>;
  remove_machine(args: { id: string }): Promise<void>;
  arriving(): Promise<Arriving>;
  suggest_folder(): Promise<string>;
  set_up(args: { image: string | null; folder: string; agreed: boolean; mode?: 'normal' | 'load' | 'own' }): Promise<void>;
  open_windows_download(): Promise<void>;
  use_downloaded_image(args: { image: string }): Promise<void>;
  hide_to_tray(): Promise<void>;
  pause_setup(): Promise<void>;
  go_on_with_setup(): Promise<void>;
  cancel_setup(): Promise<void>;
  show_terms(): Promise<void>;
  turn_on_hyper_v(): Promise<void>;
  check_options(args: { options: Options; link: string | null }): Promise<string | null>;
  pick_image(): Promise<string | null>;
  pick_folder(): Promise<string | null>;
  run_in_sandbox(args: At & { source: string; link: string | null; name: string; options: Options }): Promise<Recording>;
  sandbox_now(args: { source: string }): Promise<{ stage: RunStage; state: RunState; picture: number } | null>;
  sandbox_screen(args: { source: string }): Promise<string | null>;
  sandbox_order(args: { source: string; order: Order }): Promise<void>;
  stop_sandbox(args: { source: string }): Promise<void>;
  sandbox_run(args: { id: string }): Promise<Left>;
  picture(args: { id: string; number: number }): Promise<string>;
  save_packets(args: { id: string; name: string }): Promise<boolean>;
  save_all(args: { id: string; name: string }): Promise<boolean>;
  page(args: { source: string; list: List; query: Query }): Promise<Page>;
  indexes(args: { source: string; list: List; query: Query }): Promise<number[]>;
  text(args: { source: string; list: List; query: Query; picked: number[] }): Promise<string>;
  export(args: { source: string; list: List; query: Query; picked: number[]; name: string }): Promise<boolean>;
  save(args: { source: string; name: string }): Promise<boolean>;
  all_recordings(): Promise<Listed[]>;
  summarize(args: { id: string }): Promise<Brief>;
  ask(args: { text: string }): Promise<Asked>;
  compare_runs(args: { source: string; left: string; right: string }): Promise<Balance>;
  describe(args: { id: string; name: string; tags: string[]; note: string }): Promise<Recording>;
  keep(args: { source: string; name: string }): Promise<Recording>;
  moment(args: { source: string; time: number }): Promise<Moment>;
  report(args: { id: string; name: string; format: 'html' | 'json' | 'stix' }): Promise<boolean>;
  close(args: { source: string }): Promise<void>;
  pop_out(args: { spec: string; title: string; x?: number; y?: number }): Promise<void>;
  console_is_on(): Promise<boolean>;
  set_console(args: { on: boolean }): Promise<boolean>;
  console_log(args: { level: string; scope: string; message: string; detail?: string | null }): Promise<void>;
}

const QUIET = new Set(['progress', 'seen', 'sandbox_now', 'sandbox_screen', 'arriving', 'making', 'icon', 'console_is_on', 'console_log', 'page', 'indexes']);
function scopeOf(command: string): string {
  if (command.startsWith('sandbox') || ['sandboxes', 'making', 'update_machine', 'remove_machine', 'arriving', 'set_up', 'turn_on_hyper_v', 'check_options', 'run_in_sandbox', 'stop_sandbox', 'save_packets', 'save_all', 'open_windows_download', 'use_downloaded_image'].includes(command)) return 'SANDBOX';
  if (['analyze', 'deeper', 'code_rows', 'code_find', 'code_ties', 'code_sheet', 'code_drawn', 'code_steps', 'bytes', 'find', 'compare', 'unlock'].includes(command)) return 'FILE';
  if (['watch', 'launch', 'read_memory', 'trust', 'stop', 'running', 'detail', 'graph', 'links', 'findings'].includes(command)) return 'WATCH';
  if (['all_recordings', 'recordings', 'record', 'start', 'finish', 'summarize', 'ask', 'compare_runs', 'describe', 'keep', 'moment', 'report', 'forget'].includes(command)) return 'REC';
  if (['installed', 'locations', 'uninstall', 'uninstall_by_hand', 'remove', 'restore', 'discard', 'removals'].includes(command)) return 'APPS';
  if (['rules', 'set_rules', 'try_rules', 'show_rules'].includes(command)) return 'RULES';
  if (['pop_out', 'hide_to_tray', 'set_console'].includes(command)) return 'WIN';
  return 'IPC';
}
function briefArgs(args?: Record<string, unknown>): string {
  if (!args) return '';
  const parts: string[] = [];
  for (const [key, value] of Object.entries(args)) {
    if (value === undefined || value === null || value === '') continue;
    if (/password|secret|proxy/i.test(key)) { parts.push(`${key}=•••`); continue; }
    if (typeof value === 'string') parts.push(`${key}=${value.length > 90 ? `${value.slice(0, 90)}…` : value}`);
    else if (typeof value === 'number' || typeof value === 'boolean') parts.push(`${key}=${value}`);
    else if (Array.isArray(value)) parts.push(`${key}=[${value.length}]`);
    else if (typeof value === 'object') parts.push(`${key}={…}`);
  }
  return parts.join(' ');
}
function emitLog(level: string, scope: string, message: string, detail?: string): void {
  if ('__TAURI_INTERNALS__' in window) void invoke('console_log', { level, scope, message, detail: detail ?? null }).catch(() => {});
}

/** Every method is a command of the app with the same name. */
export let api: Api = new Proxy({} as Api, {
  get: (_, command: string) => (args?: Record<string, unknown>) => {
    if (QUIET.has(command)) return invoke(command, args);
    const scope = scopeOf(command), detail = briefArgs(args), begun = performance.now();
    emitLog('cmd', scope, command, detail || undefined);
    return invoke(command, args).then(
      result => {
        const ms = Math.round(performance.now() - begun);
        const extra = Array.isArray(result) ? `items=${result.length} ` : '';
        emitLog('ok', scope, `${command} completed`, `${extra}${ms}ms${detail ? ` · ${detail}` : ''}`);
        return result;
      },
      error => {
        const ms = Math.round(performance.now() - begun);
        emitLog('err', scope, `${command} failed`, `${String(error)} (${ms}ms)`);
        throw error;
      },
    );
  },
});
export const connect = (standIn: Api): void => { api = standIn; };

/** Files dropped on the window, and a sign that files from the right-click menu are waiting. */
export function onFiles(open: (paths: string[]) => void, waiting: () => void, hover: (on: boolean) => void): () => void {
  if (!('__TAURI_INTERNALS__' in window)) return () => {};
  const listeners = [
    listen('waiting', waiting),
    listen('tauri://drag-enter', () => hover(true)),
    listen('tauri://drag-leave', () => hover(false)),
    listen<{ paths: string[] }>('tauri://drag-drop', event => { hover(false); open(event.payload.paths); }),
  ];
  return () => { for (const listener of listeners) void listener.then(stop => stop()); };
}
