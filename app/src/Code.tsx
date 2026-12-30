import { ArrowDown, ChevronLeft, ChevronRight, GitFork, List as Lines, ListChecks, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { api, type At } from './api';
import { MINI_ROW_H } from './bytesView';
import { CodeGraph } from './CodeGraph';
import { functions } from './columns';
import { LongView, useLong, type Paints } from './Long';
import { remember, remembered } from './store';
import { Table } from './Table';
import type { Function as Own } from './types/Function';
import type { Only } from './types/Only';
import type { CodePlace } from './types/CodePlace';
import type { CodeRow } from './types/CodeRow';
import type { CodeRows } from './types/CodeRows';
import type { Ties } from './types/Ties';
import { Button, Choice, Find, Grip, IconButton } from './ui';
import { count, hex, textOf } from './words';

const PART = 2000, MOST_PARTS = 24;
/** A place to go to. The turn makes the same one count again. */
export interface Goal { place: CodePlace; turn: number }

/** The whole code of a program, as one list or one drawing. */
export function Disassembly({ at, source, name, isOn }: { at: At; source: string; name: string; isOn: boolean }) {
  const [view, setView] = useState<'list' | 'graph'>('list');
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const [page, setPage] = useState<number | null>(null);
  const [isPicking, setPicking] = useState(() => remembered('functions', false));
  const [chosen, setChosen] = useState<number | null>(null);
  const [goal, setGoal] = useState<Goal | null>(null);
  const [trail, setTrail] = useState<string[]>([]);
  const [search, setSearch] = useState('');
  const [said, setSaid] = useState<string | null>(null);
  const [found, setFound] = useState<{ functions: number; pages: number } | null>(null);
  /** How often it was gone somewhere, and up to which time that has happened. */
  const asked = useRef(0), went = useRef(0);
  /** The row and address that one looks at. */
  const here = useRef<{ row: number; address: number } | null>(null);
  const only = useMemo((): Only => ({ picked: [...picked], page }), [picked, page]);
  // Other functions are another list, which starts anew.
  const turns = useRef(0), key = useMemo(() => { void only; return `${source}:${++turns.current}`; }, [source, only]);
  const fail = useCallback((problem: unknown) => setSaid(textOf(problem)), []);

  const go = useCallback(async (text: string, { after = null, isBack = false }: { after?: number | null; isBack?: boolean } = {}): Promise<void> => {
    const from = here.current;
    setSaid(null);
    try {
      let place = await api.code_find({ ...at, source, only, text, after });
      // What is not among the picked ones is shown with all of them.
      if (!place && only.picked.length) { place = await api.code_find({ ...at, source, only: { picked: [], page: only.page }, text, after: null }); if (place) setPicked(new Set()); }
      if (!place) { setSaid('None'); return; }
      const { page: on } = place;
      setPage(now => now === null ? null : on);
      setChosen(place.function);
      setGoal({ place, turn: ++asked.current });
      if (!isBack && from) setTrail(all => [...all.slice(-99), hex(from.address)]);
    } catch (problem) { fail(problem); }
  }, [at, source, only, fail]);
  // It opens where the program starts.
  const isNew = useRef(true);
  useEffect(() => { if (!isNew.current) return; isNew.current = false; void api.code_find({ ...at, source, only: { picked: [], page: null }, text: 'entry', after: null }).then(place => { if (place && asked.current === 0) setGoal({ place, turn: ++asked.current }); }, fail); }, [at, source, fail]);
  const back = (): void => { const to = trail.at(-1); setTrail(trail.slice(0, -1)); if (to) void go(to, { isBack: true }); };
  // The rows are counted anew.
  const turnTo = (page: number | null): void => { setGoal(null); setPage(page); };
  const pick = (indexes: number[], on: boolean): void => { turnTo(page && 0); setPicked(now => { const next = new Set(now); for (const index of indexes) if (on) next.add(index); else next.delete(index); return next; }); };
  const flip = (): void => { remember('functions', !isPicking); setPicking(!isPicking); };
  const own = { at, source, only, isOn, goal, went, chosen, onGo: (address: number) => void go(hex(address)), onChoose: setChosen, onError: fail };
  return (
    <div className="relative flex min-h-0 flex-1">
      {isPicking && <aside aria-label="Functions" className="code-pane absolute inset-0 z-10 flex min-w-0 flex-col border-line bg-surface @xl:relative @xl:shrink-0 @xl:border-r"><Grip of="codeWidth" side="right" className="hidden @xl:block" />
        <Table source={source} list="functions" name={name} columns={functions} isOn={isOn} isNarrow opened={chosen} left={<IconButton icon={X} label="Close functions" className="-mr-2 @xl:hidden" onClick={flip} />} checks={{ isOn: index => picked.has(index), can: () => true, set: pick }} onOpen={(_, row: Own) => void go(hex(row.address))} />
      </aside>}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <form className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-(--tool)" onSubmit={event => { event.preventDefault(); if (search.trim()) void go(search, { after: here.current?.row ?? null }); }}>
          <Button icon={ListChecks} aria-pressed={isPicking} className={isPicking ? 'bg-chosen' : ''} onClick={flip}>Functions{found && <span className="num text-quiet">{found.functions.toLocaleString()}</span>}</Button>
          {picked.size > 0 && <Button look="quiet" icon={X} title="Show all" onClick={() => { setPicked(new Set()); turnTo(page && 0); }}>{picked.size.toLocaleString()} picked</Button>}
          <span className="flex items-center"><Find label="Function or address" value={search} onChange={text => { setSearch(text); setSaid(null); }} className="w-44" /><IconButton icon={ArrowDown} type="submit" label="Next match" /><IconButton icon={ChevronLeft} label="Back" disabled={trail.length === 0} onClick={back} className="disabled:opacity-40" /></span>
          <span role="status" className="num ml-auto text-small text-quiet">{said}</span>
          {page !== null && found && <span className="num flex items-center text-small"><IconButton icon={ChevronLeft} label="Previous page" disabled={page === 0} onClick={() => turnTo(page - 1)} className="disabled:opacity-40" />{(page + 1).toLocaleString()} of {found.pages.toLocaleString()}<IconButton icon={ChevronRight} label="Next page" disabled={page + 1 >= found.pages} onClick={() => turnTo(page + 1)} className="disabled:opacity-40" /></span>}
          <Button aria-pressed={page !== null} title="100 functions at a time" className={page !== null ? 'bg-chosen' : ''} onClick={() => turnTo(page === null ? 0 : null)}>Pages</Button>
          <Choice label="Show as" value={view} onChange={setView} options={[{ value: 'list', text: <span className="flex h-full items-center gap-1.5"><Lines aria-hidden className="size-4" />List</span> }, { value: 'graph', text: <span className="flex h-full items-center gap-1.5"><GitFork aria-hidden className="size-4" />Graph</span> }]} />
        </form>
        {view === 'list' ? <Listing key={key} {...own} here={here} onFound={setFound} /> : <CodeGraph key={key} {...own} here={here} onOpen={address => { setView('list'); void go(hex(address)); }} />}
        {chosen !== null && <Near key={chosen} source={source} function={chosen} onGo={own.onGo} onClose={() => setChosen(null)} />}
      </div>
    </div>
  );
}

const Go = ({ text, onClick }: { text: string; onClick: () => void }) => <button type="button" title={text} onClick={onClick} className="inside cursor-pointer rounded font-mono underline decoration-edge underline-offset-2 hover:decoration-accent">{text}</button>;

export interface Shown { at: At; source: string; only: Only; isOn: boolean; goal: Goal | null; went: { current: number }; chosen: number | null; here: { current: { row: number; address: number } | null }; onGo: (address: number) => void; onChoose: (function_: number | null) => void; onError: (problem: unknown) => void }

function Listing({ at, source, only, isOn, goal, went, chosen, here, onGo, onChoose, onError, onFound }: Shown & { onFound: (found: CodeRows) => void }) {
  const parts = useRef(new Map<number, CodeRow[]>()), pending = useRef(new Set<number>());
  const [all, setAll] = useState<number | null>(null);
  const [version, setVersion] = useState(0);
  const long = useLong(all ?? 0, isOn), { topRow, visibleRows, needed, go } = long;
  const wanted = all === null ? '0' : [...new Set(needed.flatMap(([from, to]) => to > from ? Array.from({ length: Math.floor((to - 1) / PART) - Math.floor(from / PART) + 1 }, (_, index) => Math.floor(from / PART) + index) : []))].join();
  // While somebody drags through everything, only the place where they stop is read.
  useEffect(() => {
    if (!isOn || !wanted) return;
    const timer = setTimeout(() => {
      for (const part of wanted.split(',').map(Number)) {
        if (parts.current.has(part) || pending.current.has(part)) continue;
        pending.current.add(part);
        api.code_rows({ ...at, source, only, start: part * PART, count: PART }).then(found => {
          parts.current.set(part, found.rows);
          for (const old of parts.current.keys()) if (parts.current.size > MOST_PARTS && old !== part) parts.current.delete(old);
          setAll(found.all);
          setVersion(now => now + 1);
          onFound(found);
        }, onError).finally(() => pending.current.delete(part));
      }
    }, all === null ? 0 : 40);
    return () => clearTimeout(timer);
  }, [at, source, only, isOn, wanted, all, onError, onFound]);

  const rowAt = (row: number): CodeRow | undefined => parts.current.get(Math.floor(row / PART))?.[row % PART];
  const mark = goal && goal.place.row < (all ?? 0) ? goal.place.row : -1;
  const isReady = all !== null, own = useRef(0);
  useEffect(() => { if (!isReady || !goal || own.current === goal.turn) return; own.current = went.current = goal.turn; go(goal.place.row - Math.floor(visibleRows / 5)); }, [isReady, goal, went, go, visibleRows]);

  const addressOf = (row: CodeRow | undefined): number | null => row?.kind === 'head' ? row.address : row?.kind === 'step' ? row.step.address : null;
  const isMarkSeen = mark >= topRow && mark < topRow + visibleRows;
  const seen = isMarkSeen ? mark : [topRow, topRow + 1].find(row => addressOf(rowAt(row)) !== null) ?? topRow, address = addressOf(rowAt(seen));
  useEffect(() => { if (address !== null) here.current = { row: seen, address }; }, [here, seen, address]);

  const paint = (ctx: CanvasRenderingContext2D, place: number, y: number, { text, quiet, accent }: Paints): void => {
    const row = rowAt(place);
    if (row?.kind === 'head') { ctx.fillStyle = accent; ctx.globalAlpha = 0.95; ctx.fillRect(4, y, Math.min(88, 12 + row.name.length * 1.5), MINI_ROW_H); }
    if (row?.kind !== 'step') return;
    const [word = ''] = row.step.text.split(' ', 1), start = 10 + word.length * 1.5, rest = (row.step.text.length - word.length) * 1.1;
    ctx.fillStyle = text; ctx.globalAlpha = 0.6; ctx.fillRect(10, y, start - 11, MINI_ROW_H - 0.5);
    ctx.fillStyle = quiet; ctx.globalAlpha = 0.4; ctx.fillRect(start + 1, y, Math.min(rest, 82 - start), MINI_ROW_H - 0.5);
  };
  const row = (place: number): ReactNode => {
    const row = rowAt(place), look = `flex h-5 min-w-max gap-4 leading-5 ${place === mark ? 'bg-chosen' : 'hover:bg-hover'}`;
    if (!row) return <div key={place} className="h-5 leading-5 text-quiet">··</div>;
    if (row.kind === 'space') return <div key={place} className="h-5" />;
    if (row.kind === 'cases') return <div key={place} className={look}><span className="w-27 shrink-0 text-right text-quiet">Cases</span>{row.to.slice(0, 40).map((to, index) => <Go key={index} text={hex(to)} onClick={() => onGo(to)} />)}{row.to.length > 40 && <span className="text-quiet">{count(row.to.length - 40, 'more', 'more')}</span>}</div>;
    if (row.kind === 'head') return <div key={place} className={`${look} font-semibold ${chosen === row.function ? 'bg-chosen' : ''}`}><button type="button" aria-pressed={chosen === row.function} title="Who calls it" onClick={() => onChoose(chosen === row.function ? null : row.function)} className="inside cursor-pointer rounded underline-offset-2 hover:underline">{row.name}</button>{row.callers > 0 && <span className="font-normal text-quiet">{count(row.callers, 'caller')}</span>}</div>;
    const { step } = row;
    return (
      <div key={place} className={`${look} ${row.isFirst ? 'shadow-[inset_0_1px_0_var(--line)]' : ''}`}><span className="w-27 shrink-0 text-right text-quiet">{hex(step.address)}</span><span className="hidden w-40 shrink-0 truncate text-quiet @3xl:block" title={step.bytes}>{step.bytes}</span>
        <span>{step.target === null ? step.text : <Go text={step.text} onClick={() => onGo(step.target!)} />}{step.note && <span className="text-quiet"> ; {step.note}</span>}</span></div>
    );
  };
  return <LongView long={long} isOn={isOn} label="Instructions" place={address === null ? '' : hex(address)} row={row} paint={paint} mark={mark} version={version}>
    {all === null && <p className="px-(--pad) py-(--tool) font-sans text-quiet">Reading…</p>}{all === 0 && <p className="px-(--pad) py-(--tool) font-sans text-quiet">None</p>}
  </LongView>;
}

/** Who calls the chosen function, and what it calls. */
function Near({ source, function: own, onGo, onClose }: { source: string; function: number; onGo: (address: number) => void; onClose: () => void }) {
  const [ties, setTies] = useState<Ties | null>(null);
  useEffect(() => { let isOver = false; api.code_ties({ source, function: own }).then(found => { if (!isOver) setTies(found); }, () => { /* It is only an extra. */ }); return () => { isOver = true; }; }, [source, own]);
  if (!ties) return null;
  const all = (text: string, others: Ties['calls']): ReactNode => others.length > 0 && <p><span className="font-sans text-quiet">{text}</span>{others.map(([other, address, name]) => <span key={other}> <Go text={name} onClick={() => onGo(address)} /></span>)}</p>;
  return (
    <section aria-label="Function" className="flex shrink-0 items-start gap-3 border-t border-line py-1.5 pr-2 pl-(--pad) text-small">
      <div role="region" aria-label="Calls" tabIndex={0} className="inside max-h-24 min-w-0 flex-1 overflow-y-auto font-mono wrap-anywhere"><h3 className="font-semibold">{ties.name}</h3>{all('Called by', ties.callers)}{all('Calls', ties.calls)}</div>
      <IconButton icon={X} label="Close function" onClick={onClose} />
    </section>
  );
}
