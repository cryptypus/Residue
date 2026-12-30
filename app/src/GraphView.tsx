import { AppWindow, CircleHelp, Clock, Component, Cpu, Database, Settings2, type LucideIcon } from 'lucide-react';
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { api } from './api';
import { curve, high, layOut, wide, type Layout } from './graph';
import type { EdgeKind } from './types/EdgeKind';
import type { Graph } from './types/Graph';
import type { Node } from './types/Node';
import type { NodeKind } from './types/NodeKind';
import { AppIcon, Find } from './ui';
import { count, edgeNames, textOf } from './words';
import { useZoom } from './Zoom';

const looks: Record<EdgeKind, { dash?: string; width: number; colour: string }> = {
  started: { width: 1.5, colour: 'var(--edge)' }, handed: { width: 1.5, dash: '8 5', colour: 'var(--text)' }, injected: { width: 2.5, colour: 'var(--warn)' }, file: { width: 1.5, dash: '2 4', colour: 'var(--text)' }, pipe: { width: 1.5, dash: '10 4 2 4', colour: 'var(--text)' },
};
const glyphs: Record<Exclude<NodeKind, 'process'>, LucideIcon> = { unknown: CircleHelp, service: Settings2, task: Clock, wmi: Database, com: Component };
const kinds = Object.keys(looks) as EdgeKind[];

/** Who started, changed or used whom. */
export function GraphView({ source, tick, isOn, chosen, onPick, aside }: { source: string; tick: unknown; isOn: boolean; chosen: string | null; onPick: (node: Node, graph: Graph) => void; aside?: ReactNode }) {
  const [graph, setGraph] = useState<Graph | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hidden, setHidden] = useState<ReadonlySet<EdgeKind>>(new Set());
  const [opened, setOpened] = useState<ReadonlySet<string>>(new Set());
  const [search, setSearch] = useState('');
  const isBusy = useRef(false);
  useEffect(() => {
    if (!isOn || isBusy.current) return;
    let isOver = false;
    isBusy.current = true;
    // The same graph again changes nothing, so that nothing is drawn anew.
    api.graph({ source }).then(found => { if (!isOver) setGraph(now => JSON.stringify(now) === JSON.stringify(found) ? now : found); }, problem => { if (!isOver) setError(textOf(problem)); }).finally(() => { isBusy.current = false; });
    return () => { isOver = true; };
  }, [source, tick, isOn]);
  const layout = useMemo(() => graph && layOut(graph, hidden, opened), [graph, hidden, opened]);
  const { area, buttons, frame } = useZoom(layout);
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const fits = (node: Node): boolean => words.every(word => `${node.name} ${node.process ?? ''} ${node.path} ${node.line}`.toLowerCase().includes(word));
  const present = kinds.filter(kind => graph?.edges.some(edge => edge.kind === kind));
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-(--tool)">
        <Find label="Search" value={search} onChange={setSearch} className="w-44" />
        <ul aria-label="Lines" className="flex flex-wrap items-center gap-1">{present.map(kind => <li key={kind}><button type="button" aria-pressed={!hidden.has(kind)} onClick={() => setHidden(now => { const next = new Set(now); if (!next.delete(kind)) next.add(kind); return next; })} className={`flex h-7 items-center gap-2 rounded-md px-2 text-small hover:bg-hover ${hidden.has(kind) ? 'text-quiet line-through' : ''}`}>
          <svg aria-hidden width="26" height="8"><line x1="0" y1="4" x2="26" y2="4" stroke={looks[kind].colour} strokeWidth={looks[kind].width} strokeDasharray={looks[kind].dash} /></svg>{edgeNames[kind]}</button></li>)}</ul>
        <span className="ml-auto flex items-center gap-1">{graph && graph.leftOut > 0 && <span className="text-small text-warn">{count(graph.leftOut, 'more')} not shown</span>}
          {buttons}</span>
      </div>
      <div className="beside flex min-h-0 flex-1">
        <div ref={area} role="region" aria-label="Graph" tabIndex={0} className="inside min-h-0 min-w-0 flex-1 overflow-auto">
          {error && !graph && <p role="alert" className="px-(--pad) py-4 text-warn">{error}</p>}
          {layout && frame(<Drawing layout={layout} chosen={chosen} fits={fits} onPick={node => onPick(node, graph!)} onOpen={id => setOpened(now => new Set(now).add(id))} />)}
          {graph?.nodes.length === 0 && <p className="px-(--pad) py-4 text-quiet">None</p>}
        </div>{aside}
      </div>
    </div>
  );
}
const edgeKind = (kind: NodeKind): string => ({ process: 'Process', unknown: 'Not watched', service: 'Service', task: 'Task', wmi: 'WMI', com: 'COM' })[kind];

/** The boxes and what runs between them. */
export function Drawing({ layout, chosen = null, fits, onPick, onOpen }: { layout: Layout; chosen?: string | null; fits?: (node: Node) => boolean; onPick: (node: Node) => void; onOpen: (id: string) => void }) {
  // Several can be in the window, and a tip in a hidden one is not drawn.
  const own = useId();
  return <>
            <svg aria-hidden className="absolute inset-0" width={layout.width} height={layout.height} fill="none">
              <defs>{(['var(--edge)', 'var(--text)', 'var(--warn)'] as const).map(colour => <marker key={colour} id={`${own}-${colour.slice(6, -1)}`} viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" markerUnits="userSpaceOnUse" orient="auto"><path d="M0 0 8 4 0 8z" fill={colour} /></marker>)}</defs>
              {layout.lines.map(line => { const { dash, width, colour } = looks[line.kind]; const isNear = chosen !== null && [line.from, line.to].some(box => box.nodes.some(node => node.id === chosen)); return <path key={`${line.from.id}>${line.to.id}>${line.kind}`} d={curve(line, line.kind === 'started' ? 0 : (kinds.indexOf(line.kind) - 1.5) * 6)} stroke={colour} strokeWidth={width + (isNear ? 1 : 0)} strokeDasharray={dash} opacity={chosen !== null && !isNear ? 0.35 : 1} markerEnd={`url(#${own}-${colour.slice(6, -1)})`} />; })}
            </svg>
            <ul aria-label="Processes">{layout.boxes.map(({ id, nodes, x, y }) => {
              const node = nodes[0]!, isMany = nodes.length > 1, isPicked = nodes.some(one => one.id === chosen), isFound = (!fits || nodes.some(fits)), Icon = node.kind === 'process' ? AppWindow : glyphs[node.kind];
              const isOutside = node.kind === 'process' && typeof node.depth === 'object' && node.depth !== null;
              return (
                <li key={id} className="absolute" style={{ left: x, top: y }}><button type="button" aria-pressed={isPicked} title={isMany ? `${nodes.length} × ${node.name}` : node.line || node.path || node.name} onClick={() => isMany ? onOpen(id) : onPick(node)} style={{ width: wide, height: high }}
                  className={`flex items-center gap-2 rounded-md border px-2 text-left ${isPicked ? 'border-accent bg-chosen' : 'border-line bg-bg hover:border-edge'} ${isOutside ? 'border-dashed' : ''} ${isMany ? 'shadow-[3px_3px_0_-1px_var(--surface),3px_3px_0_0_var(--line)]' : ''} ${isFound ? '' : 'opacity-30'}`}>
                  {node.kind === 'process' && node.path ? <AppIcon path={node.path} className="size-5" /> : <Icon aria-hidden className="size-5 shrink-0 text-quiet" strokeWidth={1.5} />}
                  <span className="min-w-0 flex-1"><span className="block truncate font-medium">{node.name}</span><span className="num flex items-center gap-2 text-small text-quiet">{isMany ? `× ${nodes.length}` : node.process ?? edgeKind(node.kind)}{!isMany && node.steps > 0 && <span className="flex items-center gap-1"><Cpu aria-hidden className="size-3" />{node.steps.toLocaleString()}</span>}{!isMany && !!node.exit && <span className="text-warn">Exit {node.exit > 0xffff ? `0x${node.exit.toString(16)}` : node.exit}</span>}</span></span>
                </button></li>
              );
            })}</ul>
  </>;
}
