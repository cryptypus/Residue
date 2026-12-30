import { ArrowDown, ArrowUp, ChartNoAxesColumn, ChevronLeft, ChevronRight, Columns3, Copy, Download, Filter as Funnel, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { api } from './api';
import { useCommands, type Command } from './commands';
import { remember, remembered } from './store';
import type { Filter } from './types/Filter';
import type { List } from './types/List';
import type { Page } from './types/Page';
import type { Query } from './types/Query';
import type { Timeline } from './types/Timeline';
import { Button, Check, Find, IconButton, Menu } from './ui';
import { choiceName, clock, count, fieldNames, filterName, textOf } from './words';

export interface Column<T> { id: string; width: number; isNumber?: boolean; cell: (row: T) => ReactNode }
/** Picking that means something, such as what to remove. */
export interface Checks { isOn: (index: number) => boolean; can: (index: number) => boolean; set: (indexes: number[], on: boolean) => void }

const amounts: Record<string, string[]> = { score: ['>0', '>3', '>6'], steps: ['>1000', '>100000', '>1000000'], size: ['>1mb', '>10mb', '>100mb', '>1gb'], written: ['>0', '>1mb', '>10mb'], read: ['>0', '>1mb', '>10mb'], sent: ['>10kb', '>1mb', '>10mb'], received: ['>10kb', '>1mb', '>10mb'], reads: ['>10', '>100', '>1000'], files: ['>10', '>100', '>1000'] };
/** As in the app. */
export const pageSize = 200;
const same = (a: Filter, b: Filter): boolean => a.field === b.field && a.value === b.value;

interface Told<T> {
  source: string; list: List; name: string; columns: Column<T>[]; isOn: boolean; tick?: unknown; always?: Filter[]; checks?: Checks; actions?: (row: T, index: number) => ReactNode; left?: ReactNode;
  /** Always in its own order, such as by time. */
  fixed?: boolean; opened?: number | null; onOpen?: (index: number, row: T) => void;
  /** Next to the rows. The charts make room for it. */
  aside?: ReactNode;
  /** Little room, so no charts. */
  isNarrow?: boolean;
  /** The times are shown somewhere else already. */
  noTimes?: boolean;
  /** What it is searched for at first. */
  begin?: { search?: string; filters?: Filter[]; start?: number };
}
/** One table for everything. The rows stay in the app, and searching, filtering and sorting happen there over all of them. */
export const Table = <T,>(told: Told<T>) => <Rows key={told.list} {...told} />;
/** One list only. Another one starts anew, or its columns would meet the rows of the one before. */
function Rows<T>({ source, list, name, columns, isOn, tick, always = [], checks, actions, left, noTimes = false, isNarrow = false, fixed = false, opened, onOpen, aside, begin }: Told<T>) {
  const [search, setSearch] = useState(begin?.search ?? '');
  const [filters, setFilters] = useState<Filter[]>(begin?.filters ?? []);
  const [sort, setSort] = useState<{ id: string; down: boolean } | null>(null);
  const [start, setStart] = useState(begin?.start ?? 0);
  const [page, setPage] = useState<Page | null>(null);
  const [own, setOwn] = useState<ReadonlySet<number>>(new Set());
  const [hidden, setHidden] = useState(() => remembered<string[]>(`hidden:${list}`, []));
  const [widths, setWidths] = useState(() => remembered<Record<string, number>>(`widths:${list}`, {}));
  const [charts, setCharts] = useState(() => remembered('charts', true));
  const [said, setSaid] = useState<string | null>(null);
  const top = useRef<HTMLDivElement>(null);
  const asked = useRef(0);
  // What the rows were made from. A click on older ones could mean something else by now.
  const [from, setFrom] = useState<unknown>(undefined);

  const base = JSON.stringify(always);
  const query = useMemo((): Query => ({ search, filters: [...JSON.parse(base) as Filter[], ...filters], sort: sort?.id ?? null, descending: sort?.down ?? false, start }), [search, filters, base, sort, start]);
  const load = useCallback(async () => {
    const turn = ++asked.current;
    try {
      const found = await api.page({ source, list, query });
      if (turn === asked.current) { setPage(found); setFrom(tick); }
    } catch (problem) { if (turn === asked.current) setSaid(textOf(problem)); }
  }, [source, list, query, tick]);
  useEffect(() => {
    if (!isOn) return;
    const timer = setTimeout(() => void load(), 60);
    return () => clearTimeout(timer);
  }, [isOn, load]);
  useEffect(() => { if (!said) return; const timer = setTimeout(() => setSaid(null), 4000); return () => clearTimeout(timer); }, [said]);

  // The row it was opened for comes into sight, once.
  const isSought = useRef(begin?.start !== undefined);
  useEffect(() => { if (!isSought.current || !page) return; isSought.current = false; top.current?.querySelector('[data-opened]')?.scrollIntoView({ block: 'center' }); }, [page]);

  const change = (work: () => void): void => { work(); setStart(0); top.current?.scrollTo(0, 0); };
  const toggle = useCallback((filter: Filter): void => { setStart(0); setFilters(now => now.some(item => same(item, filter)) ? now.filter(item => !same(item, filter)) : [...now.filter(item => filter.field !== 'time' || item.field !== 'time'), filter]); }, []);
  const isChosen = (filter: Filter): boolean => filters.some(item => same(item, filter));
  const go = (to: number): void => { setStart(to); top.current?.scrollTo(0, 0); };

  const isPicked = (index: number): boolean => checks ? checks.isOn(index) : own.has(index);
  const canPick = (index: number): boolean => checks ? from === tick && checks.can(index) : true;
  const pick = (indexes: number[], on: boolean): void => {
    if (checks) checks.set(indexes, on);
    else setOwn(now => { const next = new Set(now); for (const index of indexes) if (on) next.add(index); else next.delete(index); return next; });
  };
  const rows = page?.rows ?? [];
  const pickable = rows.filter(row => canPick(row.index));
  const pickedHere = pickable.filter(row => isPicked(row.index)).length;
  const all = { source, list, query: { ...query, start: 0 } };
  const picked = checks ? [] : [...own];
  const copy = useCallback((): void => {
    api.text({ source, list, query: { ...query, start: 0 }, picked: checks ? [] : [...own] }).then(async text => { await navigator.clipboard.writeText(text); setSaid(`${count(text.split('\r\n').length - 1, 'row')} copied`); }).catch(problem => setSaid(textOf(problem)));
  }, [source, list, query, own, checks]);

  const facets = page?.facets.filter(facet => facet.choices.length > 0 && !always.some(filter => filter.field === facet.field)) ?? [];
  const fields = columns.filter(column => column.isNumber && amounts[column.id]);
  const shown = columns.filter(column => !hidden.includes(column.id));
  const grows = shown.find(column => column.id === 'target') ?? shown[0];
  const wide = (column: Column<T>): number => widths[column.id] ?? column.width;
  const resize = (id: string, width: number): void => setWidths(now => { const next = { ...now, [id]: Math.max(60, Math.round(width)) }; remember(`widths:${list}`, next); return next; });
  const hasCharts = !isNarrow && (Boolean(page?.timeline && page.timeline.bars.length > 1) || facets.some(facet => facet.choices.length > 1));

  const flipCharts = useCallback(() => setCharts(now => { remember('charts', !now); return !now; }), []);
  const commands = useMemo((): Command[] => [
    { id: 'table:copy', text: 'Copy rows', hint: name, icon: Copy, run: copy },
    { id: 'table:charts', text: charts ? 'Hide charts' : 'Show charts', hint: name, icon: ChartNoAxesColumn, run: flipCharts },
    ...(filters.length ? [{ id: 'table:clear', text: 'Clear filters', hint: name, icon: X, run: () => { setFilters([]); setStart(0); } }] : []),
    ...(page?.facets ?? []).flatMap(facet => facet.choices.slice(0, 20).map((choice): Command => ({ id: `filter:${facet.field}:${choice.value}`, text: `Filter ${filterName({ field: facet.field, value: choice.value })}`, hint: choice.count.toLocaleString(), icon: Funnel, run: () => toggle({ field: facet.field, value: choice.value }) }))),
  ], [name, copy, charts, flipCharts, filters.length, page?.facets, toggle]);
  useCommands(`table:${source}:${list}`, commands, isOn);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line px-(--pad) py-(--tool)">
        {left}
        <Find label="Search" value={search} onChange={value => change(() => setSearch(value))} className="max-w-60 min-w-44 flex-1" />
        <span className="flex items-center gap-1"><Menu icon={Funnel} label="Filter" badge={filters.length}>
          {facets.map(facet => (
            <fieldset key={facet.field} className="mb-3 last:mb-0"><legend className="mb-1 text-small font-semibold">{fieldNames[facet.field] ?? facet.field}</legend>
              <div className="max-h-44 overflow-y-auto">{facet.choices.map(choice => { const filter = { field: facet.field, value: choice.value }; return (
                <label key={choice.value} className="flex min-h-6 items-center gap-2"><Check label={filterName(filter)} checked={isChosen(filter)} onChange={() => toggle(filter)} /><span className="min-w-0 flex-1 truncate" title={choiceName(choice.value)}>{choiceName(choice.value)}</span><span className="num text-small text-quiet">{choice.count.toLocaleString()}</span></label>
              ); })}</div>
              {facet.different > facet.choices.length && <p className="text-small text-quiet">{(facet.different - facet.choices.length).toLocaleString()} more through the search</p>}
            </fieldset>
          ))}
          {fields.map(field => (
            <fieldset key={field.id} className="mb-3 last:mb-0"><legend className="mb-1 text-small font-semibold">{fieldNames[field.id]}</legend>
              <div className="flex flex-wrap gap-1">{amounts[field.id]!.map(value => { const filter = { field: field.id, value }; return (
                <button key={value} type="button" aria-pressed={isChosen(filter)} onClick={() => toggle(filter)} className={`num rounded border px-2 text-small ${isChosen(filter) ? 'border-accent bg-chosen' : 'border-line hover:bg-hover'}`}>{value}</button>
              ); })}</div>
            </fieldset>
          ))}
          {facets.length + fields.length === 0 && <p className="text-quiet">Nothing to filter</p>}
        </Menu>
        <Menu icon={Columns3} label="Columns">
          {columns.map((column, index) => (
            <label key={column.id} className="flex min-h-7 items-center gap-2"><input type="checkbox" disabled={index === 0} checked={!hidden.includes(column.id)} onChange={event => { const next = event.target.checked ? hidden.filter(id => id !== column.id) : [...hidden, column.id]; setHidden(next); remember(`hidden:${list}`, next); }} />{fieldNames[column.id] ?? column.id}</label>
          ))}
        </Menu>
        {hasCharts && <IconButton icon={ChartNoAxesColumn} label="Charts" aria-pressed={charts} className={`tight ${charts ? 'bg-chosen' : ''}`} onClick={flipCharts} />}</span>
        <span className="ml-auto flex items-center gap-1"><span role="status" className="num mr-1 text-small text-quiet">{said ?? (page ? page.fitting === 0 ? 'None' : page.fitting <= page.rows.length ? page.fitting === page.total ? page.total.toLocaleString() : `${page.fitting.toLocaleString()} of ${page.total.toLocaleString()}` : `${(page.start + 1).toLocaleString()}–${(page.start + page.rows.length).toLocaleString()} of ${page.fitting.toLocaleString()}` : '')}</span>
        {page && page.fitting > page.rows.length && <span className="flex">
          <IconButton icon={ChevronLeft} label="Previous page" disabled={page.start === 0} onClick={() => go(page.start - pageSize)} className="disabled:opacity-40" />
          <IconButton icon={ChevronRight} label="Next page" disabled={page.start + page.rows.length >= page.fitting} onClick={() => go(page.start + pageSize)} className="disabled:opacity-40" />
        </span>}
        <IconButton icon={Copy} label={picked.length ? `Copy ${picked.length} rows` : 'Copy all'} onClick={copy} />
        <IconButton icon={Download} label={picked.length ? `Export ${picked.length} rows` : 'Export all'} onClick={() => void api.export({ ...all, picked, name }).catch(problem => setSaid(textOf(problem)))} /></span>
      </div>
      {filters.length > 0 && <ul aria-label="Active filters" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-2">
        {filters.map(filter => <li key={`${filter.field}:${filter.value}`} className="flex items-center rounded-full border border-line bg-chosen pl-2.5 text-small">{filterName(filter)}<button type="button" aria-label={`Remove ${filterName(filter)}`} onClick={() => toggle(filter)} className="flex size-6 items-center justify-center rounded-full hover:bg-hover"><X aria-hidden className="size-3.5" /></button></li>)}
        <li><Button look="quiet" className="min-h-6! py-0! text-small" onClick={() => change(() => setFilters([]))}>Clear all</Button></li>
      </ul>}
      <div className="beside relative flex min-h-0 flex-1"><div ref={top} role="region" aria-label={name} tabIndex={0} className="inside min-h-0 min-w-0 flex-1 overflow-auto">
        {charts && !aside && hasCharts && page && <div className="tight grid grid-cols-[repeat(auto-fit,minmax(11.5rem,1fr))] gap-x-8 gap-y-5 border-b border-line px-(--pad) py-5">
          {!noTimes && page.timeline && page.timeline.bars.length > 1 && <Times timeline={page.timeline} filters={filters} onRange={value => toggle({ field: 'time', value })} />}
          {facets.filter(facet => facet.choices.length > 1).slice(0, page.timeline && !noTimes ? 2 : 3).map(facet => <Bars key={facet.field} field={facet.field} choices={facet.choices.slice(0, 5)} isChosen={value => isChosen({ field: facet.field, value })} onPick={value => toggle({ field: facet.field, value })} />)}
        </div>}
        {page && rows.length === 0 ? <p className="px-(--pad) py-4 text-quiet">None</p> : page && (
          <table className="w-full table-fixed border-collapse" style={{ minWidth: 92 + shown.reduce((sum, column) => sum + wide(column), 0) }}>
            <colgroup><col style={{ width: 'calc(var(--pad) + 1.5rem)' }} />{shown.map(column => <col key={column.id} style={column === grows && !widths[column.id] ? undefined : { width: wide(column) }} />)}{actions && <col style={{ width: 76 }} />}</colgroup>
            <thead><tr>
              <th scope="col" className="sticky top-0 z-10 border-b border-line bg-surface pl-(--pad) text-left leading-none"><Check label="All that fit" checked={pickedHere === 0 ? false : pickedHere === pickable.length ? true : 'some'} onChange={on => { if (!on && !checks) setOwn(new Set()); else void api.indexes(all).then(found => pick(found.filter(canPick), on), problem => setSaid(textOf(problem))); }} /></th>
              {shown.map(column => {
                const isSorted = sort?.id === column.id;
                return (
                  <th key={column.id} scope="col" aria-sort={isSorted ? sort.down ? 'descending' : 'ascending' : undefined} className={`sticky top-0 z-10 h-10 border-b border-line bg-surface p-0 text-small font-medium text-quiet ${column.isNumber ? 'text-right' : 'text-left'}`}>
                    <button type="button" disabled={fixed && column.id !== 'time'} onClick={() => change(() => setSort(isSorted ? sort.down === Boolean(column.isNumber) ? { id: column.id, down: !sort.down } : null : { id: column.id, down: Boolean(column.isNumber) }))} className={`inside inline-flex h-10 max-w-full items-center gap-1 px-2 hover:text-text ${isSorted ? 'text-text' : ''}`}>
                      <span className="truncate">{fieldNames[column.id] ?? column.id}</span>{isSorted && (sort.down ? <ArrowDown aria-hidden className="size-3.5" /> : <ArrowUp aria-hidden className="size-3.5" />)}
                    </button>
                    <span role="separator" aria-orientation="vertical" aria-label={`Width of ${fieldNames[column.id] ?? column.id}`} aria-valuenow={wide(column)} aria-valuemin={60} aria-valuemax={2000} tabIndex={0} className="inside absolute top-2 right-0 h-6 w-1.5 cursor-col-resize touch-none rounded hover:bg-edge"
                      onKeyDown={event => { const by = { ArrowLeft: -20, ArrowRight: 20 }[event.key]; if (by) { event.preventDefault(); resize(column.id, wide(column) + by); } }}
                      onPointerDown={event => {
                        const from = event.clientX, was = event.currentTarget.parentElement!.offsetWidth, handle = event.currentTarget;
                        handle.setPointerCapture(event.pointerId);
                        const move = (now: PointerEvent): void => resize(column.id, was + now.clientX - from);
                        handle.addEventListener('pointermove', move);
                        handle.addEventListener('pointerup', () => handle.removeEventListener('pointermove', move), { once: true });
                      }} />
                  </th>
                );
              })}
              {actions && <th scope="col" className="sticky top-0 z-10 border-b border-line bg-surface"><span className="sr-only">Actions</span></th>}
            </tr></thead>
            <tbody>{rows.map(row => (
              <tr key={row.index} data-opened={row.index === opened || undefined} className={`group h-(--row) border-b border-line/60 transition-colors duration-75 ${(!checks && isPicked(row.index)) || row.index === opened ? 'bg-chosen' : 'hover:bg-hover'} ${onOpen ? 'cursor-pointer' : ''}`} onClick={onOpen && (event => { if (!(event.target as HTMLElement).closest('button, input') && !getSelection()?.toString()) onOpen(row.index, row.data as T); })}>
                <td className="pl-(--pad) leading-none">{canPick(row.index) && <Check label={`Row ${row.index + 1}`} checked={isPicked(row.index)} onChange={on => pick([row.index], on)} />}</td>
                {shown.map(column => <td key={column.id} className={`truncate px-2 last:pr-(--pad) ${column.isNumber ? 'num text-right text-small' : ''}`}>{column.cell(row.data as T)}</td>)}
                {actions && <td className="pr-3"><span className="flex justify-end opacity-0 group-hover:opacity-100 focus-within:opacity-100">{actions(row.data as T, row.index)}</span></td>}
              </tr>
            ))}</tbody>
          </table>
        )}
      </div>{aside}</div>
    </div>
  );
}

function Bars({ field, choices, isChosen, onPick }: { field: string; choices: Page['facets'][number]['choices']; isChosen: (value: string) => boolean; onPick: (value: string) => void }) {
  const most = Math.max(...choices.map(choice => choice.count));
  const hasChosen = choices.some(choice => isChosen(choice.value));
  return (
    <div role="group" aria-label={fieldNames[field] ?? field} className="min-w-0 max-w-md"><h3 className="mb-2 text-small font-medium text-quiet">{fieldNames[field] ?? field}</h3>
      {choices.map(choice => (
        <button key={choice.value} type="button" aria-pressed={isChosen(choice.value)} title={`${choiceName(choice.value)}: ${choice.count.toLocaleString()}`} onClick={() => onPick(choice.value)} className="-mx-1.5 grid h-6 w-[calc(100%+0.75rem)] grid-cols-[minmax(0,5.5rem)_1fr_2.25rem] items-center gap-2 rounded-md px-1.5 text-left text-small transition-colors duration-100 hover:bg-hover">
          <span className="truncate">{choiceName(choice.value)}</span>
          <span aria-hidden className="h-2 overflow-hidden rounded-full bg-line/40"><span className={`block h-full min-w-0.5 rounded-full transition-[width] duration-200 ${hasChosen && !isChosen(choice.value) ? 'bg-edge' : 'bg-accent'}`} style={{ width: `${choice.count / most * 100}%` }} /></span>
          <span className="num text-right text-quiet">{choice.count.toLocaleString()}</span>
        </button>
      ))}
    </div>
  );
}

/** What happened when. Click a bar, or drag over several. */
/** Drag over it to choose a time. */
export function Times({ timeline: { step, bars }, filters, onRange, low = false }: { low?: boolean; timeline: Timeline; filters: Filter[]; onRange: (value: string) => void }) {
  const [from, setFrom] = useState<number | null>(null);
  const [at, setAt] = useState(0);
  const most = Math.max(1, ...bars);
  const range = filters.find(filter => filter.field === 'time')?.value.split('-').map(Number);
  const isIn = (index: number): boolean => from !== null ? index >= Math.min(from, at) && index <= Math.max(from, at) : !range || (index * step >= range[0]! && index * step <= range[1]!);
  const pick = (first: number, last: number): void => onRange(`${Math.min(first, last) * step}-${(Math.max(first, last) + 1) * step - 1}`);
  const say = (index: number): string => `${clock(index * step)}: ${count(bars[index]!, 'event')}`;
  return (
    <div role="group" aria-label="Time" className="min-w-0"><h3 className={`flex text-small font-medium text-quiet ${low ? 'mb-1 justify-end' : 'mb-2 justify-between'}`}><span className={low ? 'sr-only' : ''}>Time</span><span className="num font-normal">{bars[at] !== undefined ? say(at) : ''}</span></h3>
      <div className={`flex ${low ? 'h-14' : 'h-24'} items-stretch gap-0.5 border-b border-line`} onPointerUp={() => { if (from !== null) pick(from, at); setFrom(null); }} onPointerLeave={() => setFrom(null)}
        onKeyDown={event => { const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key]; if (!by) return; event.preventDefault(); const next = Math.min(bars.length - 1, Math.max(0, at + by)); setAt(next); (event.currentTarget.children[next] as HTMLElement).focus(); }}>
        {bars.map((bar, index) => (
          <button key={index} type="button" aria-label={say(index)} title={say(index)} tabIndex={index === Math.min(at, bars.length - 1) ? 0 : -1} onPointerDown={() => { setAt(index); setFrom(index); }} onPointerEnter={() => setAt(index)} onKeyUp={event => { if (event.key === 'Enter') pick(index, index); }}
            className="inside flex min-w-0 flex-1 items-end hover:bg-hover"><span className={`w-full rounded-t-xs ${isIn(index) ? 'bg-accent' : 'bg-edge'}`} style={{ height: bar ? `max(2px, ${bar / most * 100}%)` : 0 }} /></button>
        ))}
      </div>
      <div aria-hidden className="num mt-0.5 flex justify-between text-small text-quiet"><span>0:00</span><span>{clock(bars.length * step)}</span></div>
    </div>
  );
}
