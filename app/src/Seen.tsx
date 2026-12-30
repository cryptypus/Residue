import { ArrowDownUp, FilePen, FileText, Gauge, KeyRound, ListTree, Network, PanelRight, ShieldAlert } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { FileActions } from './Actions';
import { api, type Progress, type Verdict } from './api';
import { contacts, findings, found as inMemory, held, lines, participants, programs, steps, usedFiles, usedKeys, type Step } from './columns';
import { GraphView } from './GraphView';
import { Inspector, type Shown, type Wish } from './Inspector';
import { look, shapeOf } from './look';
import { ActivityBar, Overview, useActivity } from './Overview';
import { Replay } from './Replay';
import { useStore } from './store';
import { pageSize, Table } from './Table';
import { jumps, open } from './tabs';
import type { FileUse } from './types/FileUse';
import type { Held } from './types/Held';
import type { Finding } from './types/Finding';
import type { Filter } from './types/Filter';
import type { Overview as Numbers } from './types/Overview';
import type { Participant } from './types/Participant';
import { Figure, IconButton, Views } from './ui';
import { count, size } from './words';

type View = Extra['value'] | 'overview' | 'held' | 'words' | 'replay' | 'findings' | 'graph' | 'steps' | 'processes' | 'lines' | 'usedFiles' | 'usedKeys' | 'contacts' | 'programs';

/** A view that only some recordings have. */
export interface Extra { value: 'screens' | 'clues' | 'baits' | 'changes' | 'dropped' | 'requests'; text: string; count: number | null; body: ReactNode }

/** Everything that was seen of a running app or an installer. */
export function Seen({ source, name, overview: now, progress, isOn, more = [], picture }: { source: string; name: string; overview: Numbers | null; progress: Progress | null; isOn: boolean; more?: Extra[]; picture?: (time: number) => ReactNode }) {
  const shape = shapeOf(useStore(look));
  const [picked, setView] = useState<View | null>(null);
  const [way, setWay] = useState<Shown[]>([]);
  const [wish, setWish] = useState<Wish & { turn: number }>({ turn: 0 });
  const [verdict, setVerdict] = useState<Verdict | null>(null);
  const hasSteps = progress !== null, inside = `steps:${source}`, isBusy = useRef(false);
  useEffect(() => {
    if (!hasSteps || !isOn || isBusy.current) return;
    let isOver = false;
    isBusy.current = true;
    api.findings({ source: inside }).then(found => { if (!isOver) setVerdict(found); }, () => {}).finally(() => { isBusy.current = false; });
    return () => { isOver = true; };
  }, [hasSteps, inside, isOn, now]);
  const to = useStore(jumps);
  useEffect(() => {
    if (to?.recording !== source || !hasSteps) return;
    jumps.set(() => null);
    setView('steps');
    setWay([{ step: to.step }]);
    setWish(({ turn }) => ({ start: Math.floor(to.step / pageSize) * pageSize, turn: turn + 1 }));
  }, [to, source, hasSteps]);
  // Older recordings only have the list of what stood out.
  const view = picked ?? (!progress && now ? 'lines' : shape.first === 'overview' ? 'overview' : 'steps');
  const own: readonly (readonly [View, string, number | null | undefined])[] = [...(progress || !now ? [['overview', 'Overview', null], ['findings', 'Findings', verdict?.findings], ['graph', 'Graph', null], ['steps', 'Timeline', progress?.steps], ['processes', 'Processes', progress?.processes], ...(progress?.isOver ? [['replay', 'Replay', null] as const] : [])] as const : [['lines', 'Live', null]] as const), ['usedFiles', 'Files', now?.files], ['usedKeys', 'Registry', now?.keys], ['contacts', 'Network', now?.contacts], ['programs', 'Programs', now?.programs], ...(progress?.held ? [['held', 'Memory', progress.held] as const] : []), ...(progress?.words ? [['words', 'Words', progress.words] as const] : [])];
  // What needs no steps comes after the first views.
  const early = progress?.isOver ? 6 : progress || !now ? 5 : 1;
  const groups = [own.slice(0, early), more.map(item => [item.value, item.text, item.count] as const), own.slice(early)].filter(group => group.length > 0).map(group => group.map(([value, text, count]) => ({ value, text, count })));
  const turnTo = (next: View): void => { setView(next); setWay([]); setWish(({ turn }) => ({ turn: turn + 1 })); };
  const both = { source, isOn: isOn && now !== null, tick: now, name: `${name} ${view}` };
  const lost = progress?.lost ?? now?.lost ?? 0;
  const hasNotes = lost > 0 || progress?.isFull || (progress?.outside ?? 0) > 0 || (verdict?.gaps.length ?? 0) > 0;
  const shown = way.at(-1), step = shown && 'step' in shown ? shown.step : null;
  const go = (next: Shown): void => setWay(old => [...old, next].slice(-50));
  const aside = shown && <Inspector source={inside} shown={shown} onGo={go} onBack={way.length > 1 ? () => setWay(old => old.slice(0, -1)) : undefined} onClose={() => setWay([])} onSteps={next => { setView('steps'); setWish(({ turn }) => ({ ...next, turn: turn + 1 })); }} />;
  const notes = hasNotes && <p className="flex flex-wrap gap-x-6 gap-y-1 text-small text-warn">
    {lost > 0 && <span className="inline-flex items-center gap-1"><ShieldAlert aria-hidden className="size-4" strokeWidth={1.75} />{count(lost, 'event')} lost</span>}
    {progress?.isFull && <span>Disk almost full, no longer recording</span>}
    {progress && progress.outside > 0 && <button type="button" title={progress.reason ?? ''} onClick={() => turnTo('processes')} className="hover:underline">{count(progress.outside, 'process', 'processes')} only from outside</button>}
    {verdict && verdict.gaps.length > 0 && <span title={verdict.gaps.join('\n')}>{count(verdict.gaps.length, 'file check')} incomplete</span>}
  </p>;
  const showSteps = (filters: Filter[]): void => { setView('steps'); setWay([]); setWish(({ turn }) => ({ filters, turn: turn + 1 })); };
  const activity = useActivity(inside, now, hasSteps && isOn && (view === 'overview' || shape.bar)), hasBar = shape.bar && activity !== null && view !== 'overview' && view !== 'replay';
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {(shape.first === 'timeline' && view !== 'overview' || !progress) && <ul aria-label="Summary" className="panel tight num grid shrink-0 grid-cols-[repeat(auto-fit,minmax(7.5rem,1fr))] gap-x-1 gap-y-4 border-b border-line px-(--pad) py-4">
        {verdict && <Figure icon={Gauge} value={`${verdict.score} / 10`} text="risk" isWarn={verdict.score >= 7} />}
        <Figure icon={FileText} value={(now?.files ?? 0).toLocaleString()} text="files used" />
        <Figure icon={FilePen} value={(now?.changedFiles ?? 0).toLocaleString()} text="files changed" />
        <Figure icon={KeyRound} value={(now?.changedKeys ?? 0).toLocaleString()} text="keys changed" />
        <Figure icon={Network} value={(now?.hosts ?? 0).toLocaleString()} text="hosts" />
        <Figure icon={ArrowDownUp} value={size(now?.traffic ?? 0)} text="network" />
        {progress && <Figure icon={ListTree} value={progress.steps.toLocaleString()} text="steps" />}
        {notes && <li className="col-span-full">{notes}</li>}
      </ul>}
      <div className="split min-h-0 flex-1"><Views value={view} groups={groups} onChange={turnTo} /><div className="panel flex min-h-0 min-w-0 flex-1 flex-col">
      {view === 'overview' && now && progress && <Overview source={inside} tick={now} now={now} progress={progress} verdict={verdict} activity={activity} isOn={isOn} notes={notes} onView={turnTo} onFinding={finding => setWay([{ finding }])} onNode={(node, graph) => setWay([{ node: node.id, graph }])} onSteps={showSteps} aside={aside} />}
      {view === 'findings' && (verdict ? <Table key={view} {...both} source={`findings:${inside}`} list={view} columns={findings} tick={verdict} aside={aside} onOpen={(_, finding: Finding) => setWay([{ finding }])} actions={(finding: Finding) => <IconButton icon={PanelRight} label={`Details of ${finding.title}`} className="size-7!" onClick={() => setWay([{ finding }])} />} /> : <p className="px-(--pad) py-4 text-quiet">Reading…</p>)}
      {view === 'graph' && <GraphView key={view} source={inside} tick={now} isOn={isOn} chosen={shown && 'node' in shown ? shown.node : null} onPick={(node, graph) => setWay([{ node: node.id, graph }])} aside={aside} />}
      {view === 'steps' && <Table key={`${view} ${wish.turn}`} begin={wish} {...both} source={inside} list={view} columns={steps} noTimes={hasBar} fixed opened={step} onOpen={index => setWay([{ step: index }])} actions={(step: Step, index) => <IconButton icon={PanelRight} label={`Details of ${step.target || step.action}`} className="size-7!" onClick={() => setWay([{ step: index }])} />} aside={aside} />}
      {view === 'replay' && <Replay key={view} source={inside} picture={picture} onStep={index => setWay([{ step: index }])} onProcess={name => setWay([{ name }])} aside={aside} />}
      {view === 'processes' && <Table key={view} {...both} source={inside} list={view} columns={participants} aside={aside} onOpen={(_, process: Participant) => setWay([{ name: `${process.name} ${process.id}` }])} actions={(process: Participant) => process.path && <FileActions path={process.path} />} />}
      {view === 'lines' && <Table key={view} {...both} list={view} columns={lines} />}
      {view === 'usedFiles' && <Table key={view} {...both} list={view} columns={usedFiles} aside={aside} onOpen={hasSteps ? (_, file: FileUse) => setWay([{ name: file.path }]) : undefined} actions={(file: FileUse) => <FileActions path={file.path} />} />}
      {view === 'usedKeys' && <Table key={view} {...both} list={view} columns={usedKeys} />}
      {view === 'contacts' && <Table key={view} {...both} list={view} columns={contacts} />}
      {view === 'programs' && <Table key={view} {...both} list={view} columns={programs} actions={(path: string) => <FileActions path={path} />} />}
      {more.find(item => item.value === view)?.body}
      {view === 'held' && <Table key={view} {...both} source={inside} list={view} columns={held} onOpen={(_, piece: Held) => open({ kind: 'file', path: piece.path })} />}
      {view === 'words' && <Table key={view} {...both} source={inside} list={view} columns={inMemory} />}
      </div></div>
      {hasBar && <ActivityBar activity={activity} onPick={showSteps} />}
    </div>
  );
}
