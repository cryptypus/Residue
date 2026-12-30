import { ArrowDownUp, Cpu, FilePen, FileText, KeyRound, Network, type LucideIcon } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { api, type Progress, type Verdict } from './api';
import { layOut } from './graph';
import { Drawing } from './GraphView';
import { Times } from './Table';
import type { Filter } from './types/Filter';
import type { Finding } from './types/Finding';
import type { Graph } from './types/Graph';
import type { Node } from './types/Node';
import type { Overview as Numbers } from './types/Overview';
import type { Timeline } from './types/Timeline';
import { Level } from './ui';
import { choiceName, clock, count, size } from './words';

const nothing = { search: '', filters: [] as Filter[], sort: null, descending: false, start: 0 };
export interface Activity { all: Timeline; kinds: { kind: string; count: number; bars: number[]; step: number }[] }
/** When how much happened, of everything and of each kind. While it goes on, it is asked for again every few seconds. */
export function useActivity(source: string, tick: unknown, isOn: boolean): Activity | null {
  const [found, setFound] = useState<Activity | null>(null);
  const last = useRef(-Infinity), isBusy = useRef(false);
  useEffect(() => {
    if (!isOn || isBusy.current) return;
    let isOver = false;
    const timer = setTimeout(() => {
      isBusy.current = true;
      last.current = performance.now();
      void (async () => {
        const page = await api.page({ source, list: 'steps', query: nothing });
        const kinds = (page.facets.find(facet => facet.field === 'kind')?.choices ?? []).slice(0, 4);
        const each = await Promise.all(kinds.map(({ value }) => api.page({ source, list: 'steps', query: { ...nothing, filters: [{ field: 'kind', value }] } })));
        if (!isOver && page.timeline) setFound({ all: page.timeline, kinds: kinds.map(({ value, count }, place) => ({ kind: value, count, bars: each[place]!.timeline?.bars ?? [], step: each[place]!.timeline?.step ?? 1 })) });
      })().catch(() => {}).finally(() => { isBusy.current = false; });
    }, Math.max(0, last.current + 3000 - performance.now()));
    return () => { clearTimeout(timer); if (!isBusy.current) isOver = true; };
  }, [source, tick, isOn]);
  return found;
}

/** One row for each kind. The lighter, the more happened. */
export function Heat({ activity: { kinds }, onPick }: { activity: Activity; onPick: (filters: Filter[]) => void }) {
  return (
    <table aria-label="Activity by kind" className="w-full table-fixed border-separate border-spacing-y-0.5"><tbody>{kinds.map(({ kind, count: all, bars, step }) => {
      const most = Math.max(1, ...bars);
      return <tr key={kind}><th scope="row" className="w-20 p-0 text-left text-small font-normal"><button type="button" onClick={() => onPick([{ field: 'kind', value: kind }])} className="max-w-full truncate text-quiet hover:text-text">{choiceName(kind)}</button></th>
        <td className="p-0"><div role="img" aria-label={`${count(all, 'step')}, most at ${clock(bars.indexOf(most) * step)}`} className="flex gap-px">{bars.map((bar, place) => <span key={place} title={`${clock(place * step)}: ${bar.toLocaleString()}`} onClick={() => { if (bar) onPick([{ field: 'kind', value: kind }, { field: 'time', value: `${place * step}-${(place + 1) * step - 1}` }]); }} className="h-3.5 min-w-0 flex-1 rounded-xs bg-hover"><span className="block h-full rounded-xs bg-accent" style={{ opacity: bar ? 0.15 + 0.85 * Math.sqrt(bar / most) : 0 }} /></span>)}</div></td></tr>;
    })}</tbody></table>
  );
}

/** Along the bottom of every view. */
export const ActivityBar = ({ activity, onPick }: { activity: Activity; onPick: (filters: Filter[]) => void }) => (
  <section aria-label="Activity" className="panel tight shrink-0 border-t border-line px-(--pad) py-3"><Times low timeline={activity.all} filters={[]} onRange={value => onPick([{ field: 'time', value }])} /><Heat activity={activity} onPick={onPick} /></section>
);

export const riskOf = (score: number): string => score >= 7 ? 'High' : score >= 4 ? 'Medium' : score > 0 ? 'Low' : 'None';
function Ring({ score }: { score: number }) {
  const around = 2 * Math.PI * 42;
  return <span className="relative flex size-24 shrink-0 items-center justify-center"><svg aria-hidden viewBox="0 0 96 96" className="absolute inset-0 -rotate-90"><circle cx="48" cy="48" r="42" fill="none" stroke="var(--line)" strokeWidth="8" />{score > 0 && <circle cx="48" cy="48" r="42" fill="none" stroke={score >= 7 ? 'var(--warn)' : 'var(--accent)'} strokeWidth="8" strokeLinecap="round" strokeDasharray={`${around * score / 10} ${around}`} className="transition-[stroke-dasharray] duration-300" />}</svg><span className="num text-center"><span className="block text-big font-semibold">{score}</span><span className="block text-small text-quiet">of 10</span></span></span>;
}

const Card = ({ title, more, onMore, className = '', children }: { title: string; more?: string; onMore?: () => void; className?: string; children: ReactNode }) => (
  <section aria-label={title} className={`card flex min-w-0 flex-col ${className}`}><div className="mb-3 flex items-baseline justify-between gap-3"><h3 className="font-semibold">{title}</h3>{more && <button type="button" onClick={onMore} className="num text-small text-quiet hover:text-text hover:underline">{more}</button>}</div>{children}</section>
);

type Place = 'findings' | 'graph' | 'steps' | 'processes' | 'usedFiles' | 'usedKeys' | 'contacts';
/** The first look at something that was watched. */
export function Overview({ source, tick, now, progress, verdict, activity, isOn, notes, onView, onFinding, onNode, onSteps, aside }: {
  source: string; tick: unknown; now: Numbers; progress: Progress; verdict: Verdict | null; activity: Activity | null; isOn: boolean; notes: ReactNode;
  onView: (view: Place) => void; onFinding: (finding: Finding) => void; onNode: (node: Node, graph: Graph) => void; onSteps: (filters: Filter[]) => void; aside: ReactNode;
}) {
  const [found, setFound] = useState<Finding[] | null>(null);
  const [graph, setGraph] = useState<Graph | null>(null);
  const isBusy = useRef(false);
  useEffect(() => {
    if (!verdict) return;
    let isOver = false;
    void api.page({ source: `findings:${source}`, list: 'findings', query: nothing }).then(page => { if (!isOver) setFound(page.rows.slice(0, 6).map(row => row.data as Finding)); }, () => {});
    return () => { isOver = true; };
  }, [source, verdict]);
  useEffect(() => {
    if (!isOn || isBusy.current) return;
    isBusy.current = true;
    api.graph({ source }).then(next => setGraph(old => JSON.stringify(old) === JSON.stringify(next) ? old : next), () => {}).finally(() => { isBusy.current = false; });
  }, [source, tick, isOn]);
  const layout = useMemo(() => graph && layOut(graph, new Set(), new Set()), [graph]);
  const cards: [Place, LucideIcon, string, string][] = [
    ['usedFiles', FileText, now.files.toLocaleString(), 'files used'], ['usedFiles', FilePen, now.changedFiles.toLocaleString(), 'files changed'], ['usedKeys', KeyRound, now.changedKeys.toLocaleString(), 'keys changed'],
    ['contacts', Network, now.hosts.toLocaleString(), 'hosts'], ['contacts', ArrowDownUp, size(now.traffic), 'network'], ['processes', Cpu, progress.processes.toLocaleString(), 'processes'],
  ];
  return (
    <div className="beside flex min-h-0 flex-1"><div role="region" aria-label="Overview" tabIndex={0} className="inside @container min-h-0 min-w-0 flex-1 overflow-y-auto p-(--pad)"><div className="grid gap-4 @2xl:grid-cols-6">
      <section aria-label="Risk" className="card flex items-center gap-4 @2xl:col-span-2">{verdict ? <><Ring score={verdict.score} /><span><span className={`block text-title font-semibold ${verdict.score >= 7 ? 'text-warn' : ''}`}><span className="sr-only">Risk: </span>{riskOf(verdict.score)}</span><button type="button" onClick={() => onView('findings')} className="num whitespace-nowrap text-small text-quiet hover:text-text hover:underline">{count(verdict.findings, 'finding')}</button></span></> : <span role="status" className="text-quiet">Reading…</span>}</section>
      <Card title="Activity" more={count(progress.steps, 'step')} onMore={() => onView('steps')} className="@2xl:col-span-4">{activity && <Times low timeline={activity.all} filters={[]} onRange={value => onSteps([{ field: 'time', value }])} />}</Card>
      <ul aria-label="Summary" className="num grid grid-cols-2 gap-4 @xl:grid-cols-3 @2xl:col-span-6 @4xl:grid-cols-6">{cards.map(([place, Icon, value, text]) => (
        <li key={text}><button type="button" onClick={() => onView(place)} className="card flex h-full w-full items-center gap-3 text-left hover:border-edge"><Icon aria-hidden className="size-6 shrink-0 text-accent" strokeWidth={1.5} /><span className="min-w-0"><span className="block truncate text-title font-semibold">{value}</span><span className="block text-small text-quiet">{text}</span></span></button></li>
      ))}</ul>
      {notes && <div className="@2xl:col-span-6">{notes}</div>}
      <Card title="Findings" more={verdict && verdict.findings > 0 ? 'All' : undefined} onMore={() => onView('findings')} className="@2xl:col-span-3">{found?.length ? <ul className="-mx-2">{found.map(finding => <li key={finding.id}><button type="button" onClick={() => onFinding(finding)} className="flex min-h-9 w-full items-center gap-3 rounded-md px-2 text-left transition-colors duration-100 hover:bg-hover"><span className="w-24 shrink-0 text-small"><Level level={finding.level} /></span><span className="min-w-0 truncate">{finding.title}</span></button></li>)}</ul> : <p className="text-quiet">{found ? 'None' : 'Reading…'}</p>}</Card>
      <Card title="When" more="Timeline" onMore={() => onView('steps')} className="@2xl:col-span-3">{activity && <Heat activity={activity} onPick={onSteps} />}</Card>
      <Card title="Processes" more="Graph" onMore={() => onView('graph')} className="@2xl:col-span-6">{layout && graph && <div role="region" aria-label="Who started whom" tabIndex={0} className="inside -mx-2 max-h-80 overflow-auto"><div className="relative" style={{ width: layout.width, height: layout.height }}><Drawing layout={layout} onPick={node => onNode(node, graph)} onOpen={() => onView('graph')} /></div></div>}</Card>
    </div></div>{aside}</div>
  );
}
