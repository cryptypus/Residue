import { AppWindow, Box, Gamepad2, Hand, PackageOpen, SquareTerminal, type LucideIcon } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { api, type About, type Chosen } from './api';
import { Row } from './Choices';
import { changed, refreshRunning, running } from './lists';
import { keptPlan, misfit, outside, parts, planFrom, skipsWith, usual, type Way } from './plans';
import { Reading } from './RecordingTab';
import { Saved } from './Saved';
import { remember, remembered, useStore } from './store';
import { close, open, setMark, type Spec } from './tabs';
import type { Plan } from './types/Plan';
import type { Sort } from './types/Sort';
import { AppIcon, Button, Check, Choice, Signed } from './ui';
import { textOf } from './words';

const ways: [Way, LucideIcon, string, string][] = [
  ['installer', PackageOpen, 'Installer', 'What it leaves behind'], ['app', AppWindow, 'App', 'What it does while open'], ['game', Gamepad2, 'Game', 'Light, from outside'],
  ['script', SquareTerminal, 'Script', 'What it runs and changes'], ['hand', Hand, 'By hand', 'Any change on this PC'],
];
const limits: [number, string][] = [[0, 'No limit'], [60, '1 min'], [300, '5 min'], [900, '15 min'], [3600, '1 h']];
const same = (left: string, right: string): boolean => left.toLowerCase() === right.toLowerCase();

/** What to record, and how. Nothing starts before the click. */
export function NewRecording({ id, spec, about }: { id: string; spec: Spec & { kind: 'install' }; about: About | null }) {
  const [way, setWay] = useState<Way>(() => spec.sort ?? remembered<Way>('recordLast', 'installer'));
  const [plans, setPlans] = useState(() => { const old = remembered<Partial<Record<Sort, Partial<Plan>>>>('plans', {}); return Object.fromEntries(Object.keys(usual).map(sort => [sort, planFrom(sort as Sort, old[sort as Sort] ?? {})])) as Record<Sort, Plan>; });
  const [path, setPath] = useState(spec.path);
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [joins, setJoins] = useState(true);
  const [name, setName] = useState('');
  /** A name from the person stays, even if the program tells its own later. So does the kind. */
  const isTyped = useRef(false), isPicked = useRef(spec.sort !== undefined);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const apps = useStore(running);
  const pickWay = (next: Way): void => { setWay(next); remember('recordLast', next); };
  useEffect(() => { void refreshRunning(); }, []);
  useEffect(() => { setPath(spec.path); if (spec.sort) { setWay(spec.sort); isPicked.current = true; } }, [spec.path, spec.sort]);
  useEffect(() => { setMark(id, busy ? 'busy' : null); }, [id, busy]);
  useEffect(() => {
    let isOver = false;
    setChosen(null);
    setError(null);
    if (path) api.program({ path }).then(found => {
      if (isOver) return;
      setChosen(found);
      setWay(now => isPicked.current && !misfit(now, path) ? now : found.sort);
      if (!isTyped.current) setName(found.name.slice(0, 80));
    }, problem => { if (!isOver) { setError(textOf(problem)); setPath(null); } });
    return () => { isOver = true; };
  }, [path]);

  const isHand = way === 'hand', plan = isHand ? null : plans[way];
  const put = (next: Plan): void => setPlans(old => { const all = { ...old, [next.sort]: next }; remember('plans', Object.fromEntries(Object.entries(all).map(([sort, plan]) => [sort, keptPlan(plan)]))); return all; });
  const change = (part: Partial<Plan>): void => { if (plan) put({ ...plan, ...part }); };
  const file = isHand ? null : path;
  const canJoin = way === 'app' || way === 'game', isRunning = canJoin && file !== null && (apps ?? []).some(app => same(app.path, file)), isJoined = isRunning && joins;
  const wrong = file ? misfit(way, file) : null;
  const isAdministrator = about?.isAdministrator !== false;
  /** Without rights and without the probe there is nothing to see. A comparison still finds something. */
  const isBlind = plan !== null && !plan.probe && !plan.compares && !isAdministrator;
  const wantsRights = plan && !isAdministrator ? !plan.probe ? 'Watching from outside needs administrator rights.' : way === 'installer' ? 'Installers with administrator rights are only seen with the same rights.' : null : null;

  const start = async (event: FormEvent): Promise<void> => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const made = plan && file ? await api.record({ path: file, name, plan: { ...plan, words: isJoined ? '' : plan.words.trim() }, isRunning: isJoined }) : await api.start({ name });
      changed();
      open({ kind: 'recording', recording: made.id, name: made.name });
      close(id);
    } catch (problem) { setError(textOf(problem)); setBusy(false); }
  };
  const step = (event: KeyboardEvent<HTMLElement>): void => {
    const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!by) return;
    event.preventDefault();
    const next = (ways.findIndex(([value]) => value === way) + by + ways.length) % ways.length;
    isPicked.current = true;
    pickWay(ways[next]![0]);
    (event.currentTarget.children[next] as HTMLElement).focus();
  };
  const tick = (text: string, checked: boolean, onChange: (on: boolean) => void): React.ReactNode => <label key={text} className="flex items-center gap-3"><Check label={text} checked={checked} onChange={onChange} />{text}</label>;

  return (
    <div className="h-full overflow-y-auto p-8">
      <div className="flex max-w-3xl items-center justify-between gap-4"><h2 className="text-big font-semibold">New recording</h2>{plan && !busy && <Saved key={plan.sort} place={`plans:${plan.sort}`} value={keptPlan(plan)} usual={keptPlan(usual[plan.sort])} onPick={found => put({ ...planFrom(plan.sort, found), words: plan.words })} />}</div>
      <fieldset disabled={busy} className="max-w-3xl">
        <div role="radiogroup" aria-label="What to record" onKeyDown={step} className="mt-5 grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-2">
          {ways.map(([value, Icon, text, hint]) => <button key={value} type="button" role="radio" aria-checked={way === value} aria-label={text} tabIndex={way === value ? 0 : -1} onClick={() => { isPicked.current = true; pickWay(value); }} className={`flex flex-col items-start rounded-xl border p-3 text-left ${way === value ? 'border-accent bg-chosen' : 'border-line bg-bg hover:border-edge'}`}><Icon aria-hidden className={`size-5 ${way === value ? 'text-accent' : 'text-quiet'}`} strokeWidth={1.5} /><span className="mt-2 block font-semibold">{text}</span><span className="block text-small text-quiet">{hint}</span></button>)}
        </div>
        <form onSubmit={event => void start(event)}>
          {!isHand && <div className="mt-5 flex flex-wrap items-center gap-3 rounded-md border border-line bg-bg px-4 py-3">
            <AppIcon path={file} className="size-8" />
            <span className="min-w-0 flex-1"><span className="block truncate font-medium" title={file ?? ''}>{file ? file.split('\\').pop() : 'Nothing chosen'}</span>{file && chosen && <span className="text-small"><Signed {...chosen} /></span>}</span>
            {canJoin && <select aria-label="Running" value={isRunning ? apps!.find(app => same(app.path, file!))!.path : ''} onChange={event => { if (event.target.value) { isPicked.current = true; isTyped.current = false; setJoins(true); setPath(event.target.value); } }} className="h-8 w-40 rounded-md border border-edge bg-bg px-2 text-small"><option value="">Running…</option>{(apps ?? []).map(app => <option key={app.path} value={app.path}>{app.name}</option>)}</select>}
            <Button onClick={() => void api.pick_program().then(found => { if (found) { isTyped.current = false; isPicked.current = false; setPath(found); } }, problem => setError(textOf(problem)))}>Choose…</Button>
            {file && <Button icon={Box} onClick={() => { open({ kind: 'sandbox', path: file, name: file.split('\\').pop()! }); close(id); }}>Run in sandbox</Button>}
          </div>}
          <div className="mt-3 flex gap-2">
            <input type="text" aria-label="Name" autoFocus value={name} maxLength={80} spellCheck={false} placeholder="Name" onChange={event => { isTyped.current = event.target.value !== ''; setName(event.target.value); }} className="h-9 w-80 min-w-0 rounded-md border border-edge bg-bg px-3 placeholder:text-quiet" />
            <Button look="main" type="submit" disabled={busy || !name.trim() || !isHand && (!file || !chosen || wrong !== null || isBlind)} className="h-9">{way === 'installer' ? 'Install' : isHand || isJoined ? 'Record' : 'Start'}</Button>
          </div>
          {wrong && <p role="alert" className="mt-4 text-warn">{wrong}</p>}
          {wantsRights && !busy && <p className="mt-4 flex flex-wrap items-center gap-3 text-warn">{wantsRights}<Button className="text-text" onClick={() => { remember('recordLast', way); void api.restart_as_administrator(file ? { what: 'install', path: file } : undefined).catch(problem => setError(textOf(problem))); }}>Restart as administrator</Button></p>}
          {way === 'script' && <p className="mt-4 text-warn">It really runs on this PC.</p>}
          {plan && !busy && <div className="mt-6 space-y-5 border-t border-line pt-6">
            {isRunning && <Row text="It is running"><Choice label="It is running" value={joins ? 'join' : 'new'} onChange={value => setJoins(value === 'join')} options={[{ value: 'join', text: 'Join it' }, { value: 'new', text: 'Start another' }]} /></Row>}
            <Row text="Watch"><Choice label="Watch" value={plan.probe ? 'inside' : 'outside'} onChange={value => change({ probe: value === 'inside' })} options={[{ value: 'inside', text: 'Inside the program' }, { value: 'outside', text: 'From outside' }]} /><span className="text-quiet">{plan.probe ? 'Sees every call' : 'Sees less, touches nothing'}</span></Row>
            <div className="flex gap-3"><span className="w-28 shrink-0 text-quiet">Record</span><div className="grid min-w-0 flex-1 grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-x-6 gap-y-2.5">
              {parts.filter(([, groups]) => plan.probe || groups.some(group => outside.includes(group))).map(([text, groups]) => tick(text, !groups.some(group => plan.skips.includes(group)), on => change({ skips: skipsWith(plan.skips, groups, on) })))}
              {tick('What is only read', plan.reads, reads => change({ reads }))}</div></div>
            <div className="flex gap-3"><span className="w-28 shrink-0 text-quiet">Also</span><div className="flex min-w-0 flex-1 flex-wrap gap-x-6 gap-y-2.5">
              {tick('Compare before and after', plan.compares, compares => change({ compares }))}
              {plan.probe && tick('Look for hidden code in memory', plan.memory, memory => change({ memory }))}</div></div>
            <Row text="Time"><Choice label="Time" value={String(plan.seconds)} onChange={value => change({ seconds: Number(value) })} options={limits.map(([seconds, text]) => ({ value: String(seconds), text }))} />{tick('Finish by itself', plan.finishes, finishes => change({ finishes }))}</Row>
            {!isJoined && !file?.toLowerCase().endsWith('.msi') && <Row text="Arguments"><input type="text" aria-label="Arguments" value={plan.words} spellCheck={false} onChange={event => change({ words: event.target.value })} className="h-8 w-80 min-w-0 rounded-md border border-edge bg-bg px-3 font-mono text-small" /></Row>}
          </div>}
        </form>
      </fieldset>
      {busy && (isHand || plan?.compares) && <Reading />}
      {error && <p role="alert" className="mt-4 text-warn">{error}</p>}
    </div>
  );
}
