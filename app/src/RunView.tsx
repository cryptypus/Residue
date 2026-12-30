import { Trash2 } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { RecordingTools } from './About';
import { api, type Left, type Seen as Now } from './api';
import { baits, dropped, made, requests, traces } from './columns';
import { changed } from './lists';
import { Seen, type Extra } from './Seen';
import { Table } from './Table';
import { close, open } from './tabs';
import type { Dropped } from './types/Dropped';
import type { Recording } from './types/Recording';
import type { Request } from './types/Request';
import type { Shot } from './types/Shot';
import { Button, Foreign, Head, IconButton, Pane } from './ui';
import { clock, count, exact, moment, size, textOf } from './words';

/** A recording from the sandbox, or of an app that was only watched. Paths from the sandbox are not looked for on this PC. */
export function RunView({ tab, recording, isOn }: { tab: string; recording: Recording; isOn: boolean }) {
  const [now, setNow] = useState<Now | null>(null);
  const [left, setLeft] = useState<Left | null>(null);
  const [changedThings, setChangedThings] = useState<number | null>(null);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { id, name } = recording, about = recording.sandbox;
  const problem = (why: unknown): void => setError(textOf(why));
  useEffect(() => {
    if (about) {
      api.sandbox_run({ id }).then(setLeft, problem);
      api.look({ id }).then(items => setChangedThings(items.length), problem);
    }
    if (recording.hasActivity) api.recorded({ id }).then(setNow, problem);
  }, [id, recording.hasActivity, about !== null]);

  /** The last one that was taken until then. */
  const screen = (time: number): ReactNode => { const next = left!.run.shots.findIndex(shot => shot.time > time); return next === 0 ? null : <Picture id={id} number={(next < 0 ? left!.run.shots.length : next) - 1} className="h-full w-full" />; };
  const more: Extra[] = left ? [
    { value: 'screens', text: 'Screens', count: left.run.shots.length, body: <Screens id={id} shots={left.run.shots} /> },
    ...(left.run.clues.length ? [{ value: 'clues' as const, text: 'Extracted', count: left.run.clues.length, body: <Table source={`run:${id}`} list="clues" name={`${name} extracted`} columns={traces} isOn={isOn} /> }] : []),
    ...(left.run.baits.length ? [{ value: 'baits' as const, text: 'Planted', count: left.run.baits.length, body: <Table source={`run:${id}`} list="baits" name={`${name} planted`} columns={baits} isOn={isOn} /> }] : []),
    { value: 'changes', text: 'Changes', count: changedThings, body: <Table source={`changes:${id}`} list="changes" name={`${name} changes`} columns={made} isOn={isOn && changedThings !== null} tick={changedThings} /> },
    { value: 'dropped', text: 'Dropped', count: left.run.dropped.length, body: <Table source={`run:${id}`} list="dropped" name={`${name} dropped`} columns={dropped} isOn={isOn} onOpen={(index, file: Dropped) => { if (file.isKept) open({ kind: 'file', path: `${left.folder}\\dropped\\${index}.bin`, name: file.path.split('\\').pop()! }); }} /> },
    { value: 'requests', text: 'Requests', count: left.run.requests.length, body: <Requests source={`run:${id}`} name={`${name} requests`} isOn={isOn} /> },
  ] : [];
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title={name} hint={<><span>{moment(recording.started)}</span>{about ? <><span>{about.machine}</span><span>{clock(about.seconds)}</span><span>Network {about.network.toLowerCase()}</span>{about.settings.length > 0 && <span title={about.settings.join('\n')}>{about.settings.length > 2 ? count(about.settings.length, 'setting') : about.settings.join(', ')}</span>}<span>{about.ended}</span>{about.gaps.length > 0 && <span className="text-warn" title={about.gaps.join('\n')}>{count(about.gaps.length, 'gap')}</span>}</> : <span>Watched {clock(now?.overview.seconds ?? 0)}</span>}</>}>
        {asking ? <span className="arrive flex gap-2"><Button autoFocus onClick={() => void api.forget({ id }).then(() => { changed(); close(tab); }, problem)}>Delete recording</Button><Button look="quiet" onClick={() => setAsking(false)}>Keep</Button></span> : <>
          <RecordingTools recording={recording} packets={left?.packets} onProblem={problem} />
          <IconButton icon={Trash2} label="Delete recording" onClick={() => setAsking(true)} /></>}
      </Head>
      {error && <p role="alert" className="px-(--pad) pt-3 text-warn">{error}</p>}
      {(left || !about) && <Foreign value={about !== null}><div data-foreign={about !== null ? '' : undefined} className="flex min-h-0 flex-1 flex-col"><Seen source={id} name={name} overview={now?.overview ?? null} progress={now?.progress ?? null} isOn={isOn} more={more} picture={left?.run.shots.length ? screen : undefined} /></div></Foreign>}
    </div>
  );
}

/** What was asked for, and what was said in both directions. */
function Requests({ source, name, isOn }: { source: string; name: string; isOn: boolean }) {
  const [shown, setShown] = useState<{ index: number; request: Request } | null>(null);
  const request = shown?.request;
  return <Table source={source} list="requests" name={name} columns={requests} isOn={isOn} opened={shown?.index ?? null} onOpen={(index, request: Request) => setShown({ index, request })}
    aside={request && <Pane title={request.host || request.address} onClose={() => setShown(null)}>
      <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1.5">{([['Time', exact(request.time)], ['Protocol', request.protocol.toUpperCase()], ['Address', `${request.address}:${request.port}`], ['Request', `${request.method} ${request.url}`.trim()], ['Answer', request.status ?? ''], ['Type', request.kind], ['Sent', request.sent ? size(request.sent) : ''], ['Received', request.received ? size(request.received) : ''], ['Program', request.agent], ['JA3', request.fingerprint], ['Details', request.note]] as const).filter(([, value]) => value !== '').map(([text, value]) => <div key={text} className="contents"><dt className="text-quiet">{text}</dt><dd className="min-w-0 wrap-anywhere">{value}</dd></div>)}</dl>
      {([['Asked', request.asked], ['Answered', request.answered]] as const).filter(([, lines]) => lines.length > 0).map(([text, lines]) => <section key={text} aria-label={text}><h4 className="mt-5 mb-1.5 font-semibold">{text}</h4><pre className="font-mono text-small wrap-anywhere whitespace-pre-wrap">{lines.join('\n')}</pre></section>)}
    </Pane>} />;
}

const known = new Map<string, Promise<string>>();
/** Pictures are large, so only the last ones stay. */
function picture(id: string, number: number): Promise<string> {
  const key = `${id}/${number}`;
  const found = known.get(key) ?? api.picture({ id, number });
  known.delete(key);
  known.set(key, found);
  if (known.size > 40) known.delete(known.keys().next().value!);
  return found;
}

/** Fetched when it comes into sight. */
function Picture({ id, number, className }: { id: string; number: number; className: string }) {
  const place = useRef<HTMLSpanElement>(null);
  const [image, setImage] = useState<string | null>(null);
  useEffect(() => {
    let isOver = false;
    setImage(null);
    const sight = new IntersectionObserver(entries => { if (!entries.some(entry => entry.isIntersecting)) return; sight.disconnect(); picture(id, number).then(found => { if (!isOver) setImage(found); }, () => {}); });
    sight.observe(place.current!);
    return () => { isOver = true; sight.disconnect(); };
  }, [id, number]);
  return <span ref={place} className={`flex items-center justify-center ${className}`}>{image && <img src={image} alt="" className="max-h-full max-w-full" />}</span>;
}

function Screens({ id, shots }: { id: string; shots: Shot[] }) {
  const [at, setAt] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const shot = shots[at];
  const step = (by: number): void => {
    const next = Math.max(0, Math.min(shots.length - 1, at + by));
    setAt(next);
    const button = list.current?.children[next]?.querySelector('button');
    button?.focus();
    button?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {shot && <p className="num shrink-0 border-b border-line px-(--pad) py-(--tool) text-quiet">{exact(shot.time)}{shot.pressed && `, pressed ${shot.pressed}`}</p>}
      {!shot ? <p className="p-5 text-quiet">None</p> : <>
        <div className="flex min-h-0 flex-1 bg-bg p-6"><Picture id={id} number={at} className="min-h-0 flex-1" /></div>
        <ul ref={list} aria-label="Screens" className="flex shrink-0 gap-3 overflow-x-auto border-t border-line px-(--pad) py-4" onKeyDown={event => { const by = { ArrowRight: 1, ArrowLeft: -1, End: shots.length, Home: -shots.length }[event.key]; if (by) { event.preventDefault(); step(by); } }}>
          {shots.map((item, index) => <li key={index} className="shrink-0"><button type="button" tabIndex={index === at ? 0 : -1} aria-pressed={index === at} aria-label={`${exact(item.time)}${item.pressed ? `, pressed ${item.pressed}` : ''}`} onClick={() => setAt(index)} className={`block w-32 rounded-md border p-1 ${index === at ? 'border-accent bg-chosen' : 'border-line hover:border-edge'}`}><Picture id={id} number={index} className="h-18" /><span className="num mt-1 block truncate text-small text-quiet">{item.pressed ?? exact(item.time)}</span></button></li>)}
        </ul></>}
    </div>
  );
}
