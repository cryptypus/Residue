import { Pause, Play, SkipBack } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { api } from './api';
import type { Step } from './columns';
import type { Finding } from './types/Finding';
import type { Moment } from './types/Moment';
import type { Timeline } from './types/Timeline';
import { AppIcon, Button, Choice, IconButton } from './ui';
import { choiceName, count, exact, textOf } from './words';

const speeds = ['1', '4', '16'] as const;

/** A recording as it went, at any moment of it. `picture`: the screen at that time, if there is one. */
export function Replay({ source, picture, onStep, onProcess, aside }: { source: string; picture?: (time: number) => ReactNode; onStep: (index: number) => void; onProcess: (name: string) => void; aside: ReactNode }) {
  const [time, setTime] = useState(0);
  const [now, setNow] = useState<Moment | null>(null);
  const [bars, setBars] = useState<Timeline | null>(null);
  const [marks, setMarks] = useState<Finding[]>([]);
  const [speed, setSpeed] = useState<typeof speeds[number]>('4');
  const [isPlaying, setIsPlaying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const wanted = useRef(0), isBusy = useRef(false);
  const query = { search: '', filters: [], sort: null, descending: false, start: 0 };
  const length = now?.length ?? 0;

  useEffect(() => {
    void api.page({ source, list: 'steps', query }).then(page => setBars(page.timeline), () => {});
    void api.page({ source: `findings:${source}`, list: 'findings', query }).then(page => setMarks(page.rows.map(row => row.data as Finding)), () => {});
  }, [source]);
  // Never two questions at once. While one is answered, only the last wish counts.
  useEffect(() => {
    wanted.current = time;
    if (isBusy.current) return;
    isBusy.current = true;
    void (async () => {
      try { for (let last = -1; last !== wanted.current;) { last = wanted.current; setNow(await api.moment({ source, time: Math.round(last) })); } } catch (problem) { setError(textOf(problem)); setIsPlaying(false); }
      isBusy.current = false;
    })();
  }, [source, time]);
  useEffect(() => {
    if (!isPlaying || !length) return;
    let last = performance.now();
    const timer = setInterval(() => {
      const next = performance.now(), by = (next - last) * 1000 * Number(speed);
      last = next;
      setTime(old => Math.min(length, old + by));
    }, 200);
    return () => clearInterval(timer);
  }, [isPlaying, speed, length]);
  useEffect(() => { if (length && time >= length) setIsPlaying(false); }, [time, length]);

  const most = Math.max(1, ...bars?.bars ?? []), at = length ? time / length * 100 : 0, scale = bars && length ? bars.step * 1e6 / length * 100 : 0;
  const near = marks.filter(finding => finding.first <= time).sort((a, b) => b.first - a.first)[0];
  const screen = picture?.(time);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {error && <p role="alert" className="px-(--pad) pt-3 text-warn">{error}</p>}
      <div className="shrink-0 border-b border-line px-(--pad) py-(--tool)">
        <div className="flex flex-wrap items-center gap-2">
          <IconButton icon={SkipBack} label="To the start" onClick={() => setTime(0)} />
          <Button look="main" icon={isPlaying ? Pause : Play} disabled={!length} onClick={() => { if (time >= length) setTime(0); setIsPlaying(!isPlaying); }}>{isPlaying ? 'Pause' : 'Play'}</Button>
          <Choice label="Speed" value={speed} onChange={setSpeed} options={speeds.map(value => ({ value, text: `${value}×` }))} />
          <span className="num ml-2 whitespace-nowrap">{exact(Math.round(time))} <span className="text-quiet">/ {exact(length)}</span></span>
          {near && <button type="button" onClick={() => onStep(near.step)} className="ml-auto min-w-0 truncate text-small hover:underline" title={near.description}>{near.title}</button>}
        </div>
        <div className="relative mt-3 h-16">
          <svg aria-hidden viewBox="0 0 100 100" preserveAspectRatio="none" className="absolute inset-x-0 bottom-0 h-12 w-full overflow-hidden border-b border-line">
            {bars?.bars.map((bar, place) => bar > 0 && <rect key={place} x={place * scale} width={scale * 0.8} y={100 - Math.max(3, Math.sqrt(bar / most) * 100)} height="100" className={place * scale <= at ? 'fill-accent' : 'fill-edge'} />)}
          </svg>
          {length > 0 && marks.map(finding => <button key={finding.id} type="button" aria-label={`${exact(finding.first)} ${finding.title}`} title={`${exact(finding.first)} ${finding.title}`} onClick={() => setTime(finding.first)} style={{ left: `${Math.min(100, finding.first / length * 100)}%` }} className={`absolute top-0 z-10 h-4 w-2 -translate-x-1/2 rounded-xs border border-surface ${finding.level === 'high' || finding.level === 'critical' ? 'bg-warn' : 'bg-text'}`} />)}
          <span aria-hidden className="absolute top-4 bottom-0 w-0.5 -translate-x-1/2 bg-text" style={{ left: `${at}%` }} />
          <input type="range" aria-label="Time" aria-valuetext={exact(Math.round(time))} min={0} max={Math.max(1, length)} step={Math.max(1, Math.floor(length / 1000))} value={time} onChange={event => { setIsPlaying(false); setTime(Number(event.target.value)); }} className="absolute inset-x-0 bottom-0 h-12 w-full cursor-pointer opacity-0" />
        </div>
      </div>
      <div className="beside relative flex min-h-0 flex-1">
        <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(10rem,1fr)_minmax(0,2.5fr)] divide-x divide-line">
          <section aria-label="Running then" className="flex min-h-0 flex-col">
            <h3 className="px-(--pad) pt-3 pb-1 text-small font-medium text-quiet">{now ? `${count(now.alive.length, 'process', 'processes')} running${now.ended ? `, ${now.ended} ended` : ''}` : ''}</h3>
            <ul tabIndex={0} aria-label="Processes" className="inside min-h-0 flex-1 overflow-y-auto pb-3">{now?.alive.map(({ name, path, busy }) => <li key={name}><button type="button" title={path} onClick={() => onProcess(name)} className="inside flex h-8 w-full items-center gap-2 px-(--pad) text-left hover:bg-hover"><AppIcon path={path} className="size-5" /><span className="min-w-0 flex-1 truncate">{name}</span>{busy > 0 && <span title="Steps in the last second" className="num text-small text-quiet">{busy.toLocaleString()}/s</span>}</button></li>)}</ul>
          </section>
          <section aria-label="Last steps" className="@container flex min-h-0 min-w-0 flex-col">
            {screen && <div className="flex h-1/2 shrink-0 justify-center border-b border-line bg-bg p-3">{screen}</div>}
            <h3 className="num px-(--pad) pt-3 pb-1 text-small font-medium text-quiet">{now ? count(now.steps, 'step') : ''}</h3>
            <ol tabIndex={0} aria-label="Last steps first" className="inside min-h-0 flex-1 overflow-y-auto pb-3">{now?.last.map(({ index, data }) => { const step = data as Step; return <li key={index}><button type="button" onClick={() => onStep(index)} className="inside grid h-7 w-full grid-cols-[4.5rem_6rem_1fr] items-center @lg:grid-cols-[4.5rem_8rem_8rem_1fr] gap-2 px-(--pad) text-left text-small hover:bg-hover"><span className="num text-quiet">{exact(step.time)}</span><span className="hidden truncate text-quiet @lg:block">{step.process}</span><span className={`truncate ${step.isOk ? '' : 'text-warn'}`}>{choiceName(step.action)}</span><span dir="rtl" title={step.target} className="truncate text-left font-mono"><bdi>{step.target}</bdi></span></button></li>; })}</ol>
          </section>
        </div>{aside}
      </div>
    </div>
  );
}
