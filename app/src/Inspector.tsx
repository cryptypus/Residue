import { ChevronLeft, ListTree, X } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { api } from './api';
import { FileActions } from './Actions';
import type { Detail } from './types/Detail';
import type { Filter } from './types/Filter';
import type { Finding } from './types/Finding';
import type { Graph } from './types/Graph';
import type { Links } from './types/Links';
import type { Node } from './types/Node';
import { Grip, IconButton, Level } from './ui';
import { choiceName, count, edgeNames, exact, size, textOf, took } from './words';

/** What the pane shows. One thing leads to the next, and the way back is kept. */
export type Shown = { step: number } | { name: string } | { node: string; graph: Graph } | { finding: Finding };
export interface Wish { search?: string; filters?: Filter[]; start?: number }

const Fact = ({ name, children }: { name: string; children: ReactNode }) => <div className="contents"><dt className="truncate text-quiet">{name}</dt><dd className="min-w-0 wrap-anywhere">{children}</dd></div>;
const Part = ({ title, children }: { title: string; children: ReactNode }) => <><h4 className="mt-4 mb-1 font-semibold">{title}</h4>{children}</>;
const isFile = (name: string): boolean => /^[a-z]:\\/i.test(name);
const most = 40;

export function Inspector({ source, shown, onGo, onBack, onClose, onSteps }: { source: string; shown: Shown; onGo: (next: Shown) => void; onBack?: () => void; onClose: () => void; onSteps: (wish: Wish) => void }) {
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const step = 'step' in shown ? shown.step : null;
  useEffect(() => {
    let isOver = false;
    setError(null);
    if (step === null) setDetail(null);
    else api.detail({ source, index: step }).then(found => { if (!isOver) setDetail(found); }, problem => { if (!isOver) { setDetail(null); setError(textOf(problem)); } });
    return () => { isOver = true; };
  }, [source, step]);
  const to = (name: string) => <Name text={name} onClick={() => onGo({ name })} />;
  const node = 'node' in shown ? shown.graph.nodes.find(item => item.id === shown.node) : undefined;
  const title = 'name' in shown ? shown.name.split('\\').pop()! : 'finding' in shown ? shown.finding.title : node ? node.name : detail?.call?.split('!')[1] ?? (detail ? choiceName(detail.action) : 'Details');
  return (
    <aside aria-label="Details" className="details relative flex shrink-0 flex-col border-l border-line" onKeyDown={event => { if (event.key === 'Escape') onClose(); }}><Grip of="detailsWidth" side="left" className="grip-v" /><Grip of="detailsHeight" side="top" className="grip-h hidden" />
      <div className="flex h-12 shrink-0 items-center gap-2 border-b border-line pr-3 pl-5">{onBack && <IconButton icon={ChevronLeft} label="Back" className="-ml-2" onClick={onBack} />}<h3 className={`min-w-0 flex-1 truncate font-semibold ${detail?.call ? 'font-mono text-small' : ''}`} title={title}>{title}</h3><IconButton icon={X} label="Close details" onClick={onClose} /></div>
      <div role="region" aria-label="About it" tabIndex={0} className="inside copy min-h-0 flex-1 overflow-y-auto px-5 py-4 text-small">
        {error && <p role="alert" className="text-warn">{error}</p>}
        {step !== null && detail && <>
          <dl className="grid grid-cols-[5rem_1fr] gap-x-3 gap-y-1">{detail.process && <Fact name="Process">{to(detail.process)}</Fact>}{detail.target && <Fact name="Target">{to(detail.target)}</Fact>}{detail.note && <Fact name="Details">{detail.note}</Fact>}{detail.data && <Fact name="Set to">{isFile(detail.data) ? to(detail.data) : detail.data}</Fact>}</dl>
          {!detail.call ? <p className="mt-3 text-quiet">Told by Windows, without the call.</p> : <Part title="Call"><dl className="grid grid-cols-[7rem_1fr] gap-x-3 gap-y-1 font-mono">{detail.args.map(([name, value]) => <Fact key={name} name={name}>{value}</Fact>)}{detail.result !== null && <Fact name="result">{detail.result}</Fact>}{detail.took !== null && <Fact name="took">{took(detail.took)}</Fact>}</dl></Part>}
          {detail.stack.length > 0 && <Part title="Called from"><ol className="font-mono">{detail.stack.map((frame, place) => <li key={place} className="wrap-anywhere">{frame}</li>)}</ol></Part>}
        </>}
        {'name' in shown && <Linked source={source} name={shown.name} to={to} onGo={onGo} onSteps={onSteps} />}
        {'node' in shown && node && <About node={node} graph={shown.graph} to={to} onGo={onGo} onSteps={onSteps} />}
        {'finding' in shown && <>
          <p className="flex items-center gap-2"><Level level={shown.finding.level} /><span className="text-quiet">{choiceName(shown.finding.source)}</span></p>
          {shown.finding.description && <p className="mt-2">{shown.finding.description}</p>}
          <Steps text={shown.finding.source === 'yara' ? 'Show what happened to it' : count(shown.finding.count, 'step')} onClick={() => onSteps({ search: shown.finding.search })} />
          {shown.finding.techniques.length > 0 && <Part title="ATT&CK"><ul>{shown.finding.techniques.map(technique => <li key={technique.id}><span className="font-mono">{technique.id}</span> {technique.name}{technique.tactic && <span className="text-quiet"> · {technique.tactic}</span>}</li>)}</ul></Part>}
          {shown.finding.processes.length > 0 && <Part title="By"><ul>{shown.finding.processes.map(name => <li key={name}>{to(name)}</li>)}</ul></Part>}
          {shown.finding.targets.length > 0 && <Part title="To"><ul>{shown.finding.targets.map(name => <li key={name}>{to(name)}</li>)}</ul></Part>}
        </>}
      </div>
    </aside>
  );
}

const Name = ({ text, onClick }: { text: string; onClick: () => void }) => <button type="button" title={text} onClick={onClick} className="inside max-w-full cursor-pointer rounded text-left wrap-anywhere underline decoration-edge underline-offset-2 hover:decoration-accent">{text}</button>;
const Steps = ({ text, onClick }: { text: string; onClick: () => void }) => <button type="button" onClick={onClick} className="mt-2 inline-flex min-h-7 items-center gap-2 rounded-md border border-edge px-2 hover:bg-hover"><ListTree aria-hidden className="size-4" strokeWidth={1.75} />{text}</button>;

/** A file, key, host or process: who used it, and what came of it. */
function Linked({ source, name, to, onGo, onSteps }: { source: string; name: string; to: (name: string) => ReactNode; onGo: (next: Shown) => void; onSteps: (wish: Wish) => void }) {
  const [links, setLinks] = useState<Links | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let isOver = false;
    setLinks(null);
    setError(null);
    api.links({ source, name }).then(found => { if (!isOver) setLinks(found); }, problem => { if (!isOver) setError(textOf(problem)); });
    return () => { isOver = true; };
  }, [source, name]);
  const file = isFile(name) ? name : null;
  return <>
    <p className="wrap-anywhere text-quiet">{name}</p>
    <div className="mt-1 flex items-center gap-1"><Steps text="Steps" onClick={() => onSteps({ search: / \d+$/.test(name) && !file ? `process:"${name}"` : `target:"${name}"` })} />{file && <span className="mt-2 flex"><FileActions path={file} /></span>}</div>
    {error && <p role="alert" className="mt-2 text-warn">{error}</p>}
    {links && <>
      {links.also.length > 0 && <Part title={file ? 'Also named' : 'Also'}><ul>{links.also.map(other => <li key={other}>{to(other)}</li>)}</ul></Part>}
      {links.uses.length > 0 && <Part title="Used by"><ul className="space-y-1">{links.uses.slice(0, most).map((use, place) => <li key={place} className="grid grid-cols-[1fr_auto] gap-x-2"><span className="min-w-0">{to(use.process)}</span><button type="button" title={`At ${exact(use.first)}`} onClick={() => onGo({ step: use.step })} className="num self-start rounded text-quiet hover:text-text hover:underline">{choiceName(use.action)}{use.count > 1 && ` × ${use.count.toLocaleString()}`}{use.bytes > 0 && `, ${size(use.bytes)}`}</button></li>)}</ul></Part>}
      {links.ranAs.length > 0 && <Part title="Ran as"><ul>{links.ranAs.map(other => <li key={other}>{to(other)}</li>)}</ul></Part>}
      {links.ledTo.length > 0 && <Part title="Then"><ul className="space-y-1">{links.ledTo.slice(0, most).map((link, place) => <li key={place}><span className="text-quiet">{choiceName(link.action)}{link.count > 1 && ` × ${link.count.toLocaleString()}`}</span> {to(link.target)}</li>)}</ul></Part>}
      {[links.uses, links.ledTo].some(list => list.length > most) && <p className="mt-2 text-quiet">More in the steps</p>}
      {links.uses.length + links.ranAs.length + links.ledTo.length + links.also.length === 0 && <p className="mt-3 text-quiet">Nothing else is known.</p>}
    </>}
  </>;
}

function About({ node, graph, to, onGo, onSteps }: { node: Node; graph: Graph; to: (name: string) => ReactNode; onGo: (next: Shown) => void; onSteps: (wish: Wish) => void }) {
  const label = node.process === null ? node.name : `${node.name} ${node.process}`, by = { field: 'process', value: label };
  const around = graph.edges.filter(edge => edge.from === node.id || edge.to === node.id);
  return <>
    <dl className="grid grid-cols-[5rem_1fr] gap-x-3 gap-y-1">
      {node.path && <Fact name="Path">{to(node.path)}</Fact>}{node.line && <Fact name="Command">{node.line}</Fact>}{node.process !== null && <Fact name="ID">{node.process}</Fact>}
      {node.began > 0 && <Fact name="Began">{exact(node.began)}</Fact>}{node.exit !== null && <Fact name="Exit code">{node.exit > 0xffff ? `0x${node.exit.toString(16)}` : node.exit}</Fact>}
      {node.depth && <Fact name="Watched">{typeof node.depth === 'string' ? choiceName(node.depth) : `From outside: ${node.depth.outside}`}</Fact>}
    </dl>
    {node.kinds.length > 0 && <Part title="Did"><ul>
      <li><button type="button" onClick={() => onSteps({ filters: [by] })} className="flex min-h-6 w-full items-center justify-between rounded px-1 hover:bg-hover">Everything<span className="num text-quiet">{node.steps.toLocaleString()}</span></button></li>
      {node.kinds.map(([kind, number]) => <li key={kind}><button type="button" onClick={() => onSteps({ filters: [by, { field: 'kind', value: kind }] })} className="flex min-h-6 w-full items-center justify-between rounded px-1 hover:bg-hover">{choiceName(kind)}<span className="num text-quiet">{number.toLocaleString()}</span></button></li>)}
    </ul></Part>}
    {around.length > 0 && <Part title="Connected"><ul className="space-y-2">{around.slice(0, most).map((edge, place) => {
      const isOut = edge.from === node.id, other = graph.nodes.find(item => item.id === (isOut ? edge.to : edge.from));
      return other && <li key={place}><span className="text-quiet">{edgeNames[edge.kind]} {isOut ? 'to' : 'from'}</span> <Name text={other.process === null ? other.name : `${other.name} ${other.process}`} onClick={() => onGo({ node: other.id, graph })} />
        {(edge.kind === 'file' || edge.kind === 'pipe') && edge.examples.map(example => <span key={example} className="block pl-3">{to(example)}</span>)}</li>;
    })}</ul>{around.length > most && <p className="mt-2 text-quiet">{count(around.length - most, 'more')}</p>}</Part>}
  </>;
}
