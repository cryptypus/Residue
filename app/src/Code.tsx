import { ChevronLeft, GitFork, List as Lines, X } from 'lucide-react';
import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { api, type At } from './api';
import { functions } from './columns';
import { head, layFlow, mostRows, row, type Spot } from './flow';
import { Table } from './Table';
import type { Block } from './types/Block';
import type { Function as Own } from './types/Function';
import type { Listing } from './types/Listing';
import type { Way } from './types/Way';
import { Choice, Grip, IconButton } from './ui';
import { count, hex, textOf } from './words';
import { useZoom } from './Zoom';

const mostSteps = 2000, mostBlocks = 500;
const ways: Record<Way, { text: string; dash?: string }> = { always: { text: '' }, yes: { text: 'Yes' }, no: { text: 'No', dash: '5 4' }, case: { text: 'Case', dash: '1 3' } };

/** All functions, and the instructions of one of them next to it. */
export function Functions({ at, source, name, isOn }: { at: At; source: string; name: string; isOn: boolean }) {
  const [way, setWay] = useState<number[]>([]);
  const address = way.at(-1);
  // Starts where the program does, if there is room for both.
  useEffect(() => {
    if (!matchMedia('(min-width: 64rem)').matches) return;
    let isOver = false;
    const look = (search: string): Promise<Own[]> => api.page({ source, list: 'functions', query: { search, filters: [], sort: null, descending: false, start: 0 } }).then(page => page.rows.map(row => row.data as Own));
    void (async () => {
      const first = (await look('entry')).find(own => own.name === 'entry') ?? (await look(''))[0];
      if (first && !isOver) setWay(way => way.length ? way : [first.address]);
    })().catch(() => { /* The list says what is wrong. */ });
    return () => { isOver = true; };
  }, [source]);
  return <Table source={source} list="functions" name={name} columns={functions} isOn={isOn} onOpen={(_, own: Own) => setWay([own.address])}
    aside={address !== undefined && <Instructions key={address} at={at} address={address} onGo={next => setWay([...way, next])} onBack={way.length > 1 ? () => setWay(way.slice(0, -1)) : undefined} onClose={() => setWay([])} />} />;
}

export function Instructions({ at, address, onGo, onBack, onClose }: { at: At; address: number; onGo: (address: number) => void; onBack?: () => void; onClose: () => void }) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<'list' | 'graph'>('list');
  useEffect(() => {
    let isOver = false;
    api.listing({ ...at, address }).then(found => { if (!isOver) setListing(found); }, problem => { if (!isOver) setError(textOf(problem)); });
    return () => { isOver = true; };
  }, [at, address]);
  const callers = listing?.callers ?? [], name = listing?.function.name ?? hex(address);
  return (
    <aside aria-label="Function" className="code-pane absolute inset-0 z-10 flex min-w-0 flex-col border-line bg-surface @xl:relative @xl:shrink-0 @xl:border-l" onKeyDown={event => { if (event.key === 'Escape') onClose(); }}>
      <Grip of="codeWidth" side="left" className="hidden @xl:block" />
      <div className="flex h-12 shrink-0 items-center gap-2 border-b border-line pr-2 pl-4">{onBack && <IconButton icon={ChevronLeft} label="Back" className="-ml-2" onClick={onBack} />}<h3 className="min-w-0 flex-1 truncate font-mono font-semibold" title={name}>{name}</h3>
        <Choice label="Show as" value={view} onChange={setView} options={[{ value: 'list', text: <span className="flex h-full items-center gap-1.5"><Lines aria-hidden className="size-4" />List</span> }, { value: 'graph', text: <span className="flex h-full items-center gap-1.5"><GitFork aria-hidden className="size-4" />Graph</span> }]} /><IconButton icon={X} label="Close function" onClick={onClose} /></div>
      {error && <p role="alert" className="px-4 py-3 text-warn">{error}</p>}
      {!error && !listing && <p className="px-4 py-3 text-quiet">Reading…</p>}
      {listing && callers.length > 0 && <div className="max-h-20 shrink-0 overflow-y-auto border-b border-line px-4 py-1.5 text-small"><span className="text-quiet">Called by</span>{callers.slice(0, 100).map(([place, caller]) => <span key={place}> <Go text={caller} onClick={() => onGo(place)} /></span>)}{callers.length > 100 && <span className="text-quiet"> and {count(callers.length - 100, 'more', 'more')}</span>}</div>}
      {listing && view === 'list' && <Rows blocks={listing.blocks} onGo={onGo} />}
      {listing && view === 'graph' && <FlowView blocks={listing.blocks} onGo={onGo} />}
    </aside>
  );
}

const Go = ({ text, onClick }: { text: string; onClick: () => void }) => <button type="button" title={text} onClick={onClick} className="inside cursor-pointer rounded font-mono wrap-anywhere underline decoration-edge underline-offset-2 hover:decoration-accent">{text}</button>;
const Words = ({ step, onGo }: { step: Block['steps'][number]; onGo: (address: number) => void }) => <>{step.target === null ? step.text : <Go text={step.text} onClick={() => onGo(step.target!)} />}{step.note && <span className="text-quiet"> ; {step.note}</span>}</>;

function Rows({ blocks, onGo }: { blocks: Block[]; onGo: (address: number) => void }) {
  const [most, setMost] = useState(mostSteps);
  const all = blocks.reduce((sum, block) => sum + block.steps.length, 0);
  let left = most;
  return (
    <div role="region" aria-label="Instructions" tabIndex={0} className="inside copy min-h-0 flex-1 overflow-auto py-2 font-mono text-small">
      {blocks.map(block => { const steps = block.steps.slice(0, Math.max(0, left)); left -= block.steps.length; return steps.length > 0 && (
        <div key={block.address} className="border-b border-line/60 py-1 [contain-intrinsic-height:auto_6rem] [content-visibility:auto]">{steps.map(step => (
          <div key={step.address} className="flex gap-4 px-4 hover:bg-hover"><span className="w-24 shrink-0 text-right text-quiet">{hex(step.address)}</span><span className="hidden w-36 shrink-0 truncate text-quiet @2xl:block" title={step.bytes}>{step.bytes}</span><span className="min-w-0 wrap-anywhere"><Words step={step} onGo={onGo} /></span></div>
        ))}{block.next.length > 0 && !(block.next.length === 1 && block.next[0]![0] === 'always') && <p className="px-4 pl-32 text-quiet">{block.next.slice(0, 40).map(([way, to]) => `${ways[way].text || 'Then'} → ${hex(to)}`).join('   ')}{block.next.length > 40 && ' …'}</p>}</div>
      ); })}
      {all > most && <button type="button" onClick={() => setMost(most * 2)} className="m-4 min-h-7 rounded-md border border-edge px-3 font-sans hover:bg-hover">{count(all - most, 'more', 'more')}</button>}
    </div>
  );
}

function FlowView({ blocks, onGo }: { blocks: Block[]; onGo: (address: number) => void }) {
  const flow = useMemo(() => blocks.length > mostBlocks ? null : layFlow(blocks), [blocks]);
  const { area, buttons, frame } = useZoom(flow);
  const [chosen, setChosen] = useState<number | null>(null);
  // It starts at its first block.
  useEffect(() => { const box = area.current, first = flow?.spots[0]; if (box && first) box.scrollLeft = first.x + first.width / 2 - box.clientWidth / 2; }, [area, flow]);
  if (!flow) return <p className="px-4 py-3 text-quiet">{count(blocks.length, 'block')} are too many to draw.</p>;
  const isNear = (from: Spot, to: Spot): boolean => chosen === null || from.block.address === chosen || to.block.address === chosen;
  const present = (Object.keys(ways) as Way[]).filter(way => ways[way].text && flow.bends.some(bend => bend.way === way));
  const box = ({ block, x, y, width, height }: Spot): ReactNode => (
    <li key={block.address} className="absolute" style={{ left: x, top: y }}><div onClick={() => setChosen(chosen === block.address ? null : block.address)} style={{ width, height }} className={`copy overflow-hidden rounded-md border px-2 ${chosen === block.address ? 'border-accent bg-chosen' : 'border-edge bg-bg'}`}>
      <div className="text-quiet" style={{ height: head, lineHeight: `${head}px` }}>{hex(block.address)}</div>
      {block.steps.slice(0, mostRows).map(step => <div key={step.address} title={`${step.text}${step.note ? ` ; ${step.note}` : ''}`} className="truncate" style={{ height: row, lineHeight: `${row}px` }}><Words step={step} onGo={onGo} /></div>)}
      {block.steps.length > mostRows && <div className="text-quiet" style={{ height: row, lineHeight: `${row}px` }}>{count(block.steps.length - mostRows, 'more', 'more')}</div>}
    </div></li>
  );
  return <>
    <div className="flex shrink-0 flex-wrap items-center gap-x-4 border-b border-line px-4 py-1 text-small">{present.map(way => <span key={way} className="flex items-center gap-2"><svg aria-hidden width="26" height="8"><line x1="0" y1="4" x2="26" y2="4" stroke="var(--text)" strokeWidth="1.5" strokeDasharray={ways[way].dash} /></svg>{ways[way].text}</span>)}<span className="ml-auto flex items-center gap-1">{buttons}</span></div>
    <div ref={area} role="region" aria-label="Flow" tabIndex={0} className="inside min-h-0 flex-1 overflow-auto font-mono text-[0.75rem]">{frame(<>
      <svg aria-hidden className="absolute inset-0" width={flow.width} height={flow.height} fill="none">
        <defs><marker id="flow-tip" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" markerUnits="userSpaceOnUse" orient="auto"><path d="M0 0 8 4 0 8z" fill="var(--text)" /></marker></defs>
        {flow.bends.map((bend, place) => <path key={place} d={bend.path} stroke={bend.way === 'always' ? 'var(--edge)' : 'var(--text)'} strokeWidth={isNear(bend.from, bend.to) && chosen !== null ? 2.5 : 1.5} strokeDasharray={ways[bend.way].dash} opacity={isNear(bend.from, bend.to) ? 1 : 0.3} markerEnd="url(#flow-tip)" />)}
      </svg>
      <ul aria-label="Blocks">{flow.spots.map(box)}</ul>
    </>)}</div>
  </>;
}
