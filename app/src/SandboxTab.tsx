import { Box, Link, Plus, Square } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type FormEvent, type MouseEvent, type PointerEvent, type WheelEvent } from 'react';
import { api, type About } from './api';
import { Choices, kept, optionsFrom, Row, usual } from './Choices';
import { ConfigPicker } from './ConfigPicker';
import { hasMoved, inTurn, orderOf } from './input';
import { Ended } from './Ended';
import { changed } from './lists';
import { begin, goOn, over, runs, stages, useLive } from './runs';
import { openSettings } from './Settings';
import { remember, remembered, useStore } from './store';
import { close, open, setMark, type Spec } from './tabs';
import type { Options } from './types/Options';
import type { Sandboxes } from './types/Sandboxes';
import { AppIcon, Button, Choice, Head } from './ui';
import { clock, count, textOf } from './words';

export function SandboxTab({ id, spec, isOn, about }: { id: string; spec: Spec & { kind: 'sandbox' }; isOn: boolean; about: About | null }) {
  const { path, name } = spec, inside = spec.inside?.join('/') ?? '';
  const [there, setThere] = useState<Sandboxes | null>(null);
  const [options, setOptions] = useState<Options>(() => optionsFrom(remembered<Partial<Options>>('sandbox', {})));
  const isLink = spec.link !== undefined, [link, setLink] = useState(spec.initialLink ?? '');
  const [wrong, setWrong] = useState<string | null>(null);
  const [isBusy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  useEffect(() => { setMark(id, isBusy ? 'live' : null); }, [id, isBusy]);
  // It may have been set up in the meantime.
  useEffect(() => { if (isOn && !isBusy) api.sandboxes().then(setThere, problem); }, [isOn, isBusy]);
  const change = (part: Partial<Options>): void => setOptions(old => { const next = { ...old, ...part }; remember('sandbox', kept(next)); return next; });
  const network = there?.networks.includes(options.network) ? options.network : there?.networks.includes('simulated') ? 'simulated' : 'off';
  const asked = useMemo((): Options => ({ ...options, network, fetches: isLink && options.fetches, opensHttps: options.opensHttps && network !== 'off', machine: there?.machines.some(machine => machine.id === options.machine) ? options.machine : '', traffic: network === 'off' ? usual.traffic : { ...options.traffic, proxy: network === 'real' ? options.traffic.proxy : '' } }), [options, network, isLink, there]);
  // Said before anything starts.
  useEffect(() => {
    if (isBusy) return;
    let isOver = false;
    const timer = setTimeout(() => void api.check_options({ options: asked, link: isLink ? link || 'https://example.com' : null }).then(found => { if (!isOver) setWrong(found); }, () => {}), 250);
    return () => { isOver = true; clearTimeout(timer); };
  }, [asked, link, isLink, isBusy]);

  const start = async (event: FormEvent): Promise<void> => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    begin({ source: id, name: isLink ? hostOf(link) : name, most: asked.seconds });
    try {
      const made = await api.run_in_sandbox({ source: id, path, inside: inside ? inside.split('/').map(Number) : [], link: isLink ? link.trim() : null, name: isLink ? hostOf(link) : name, options: asked });
      changed();
      open({ kind: 'recording', recording: made.id, name: made.name });
      close(id, true);
    } catch (why) { problem(why); setBusy(false); }
    over(id);
  };

  // One that is old or over does not run anything.
  const machines = there?.machines ?? [], isOld = machines.length > 0 && machines.every(machine => machine.isOutdated || machine.isExpired) && there?.uses !== 'Windows Sandbox';
  const isReady = there?.uses && !isOld && !there.needsAdministrator;
  return (
    <div className="flex h-full flex-col">
      <Head icon={isLink ? <Link aria-hidden className="size-9 text-quiet" strokeWidth={1.25} /> : inside ? <Box aria-hidden className="size-9 text-quiet" strokeWidth={1.25} /> : <AppIcon path={path} className="size-9" />} title={isLink ? link ? hostOf(link) : 'Link' : name} hint={there?.uses ?? 'Sandbox'}>{!isBusy && there && <ConfigPicker options={options} onPick={found => { setOptions(found); remember('sandbox', kept(found)); }} />}</Head>
      {error && <p role="alert" className="px-(--pad) pt-4 text-warn">{error}</p>}
      {isBusy ? <Live source={id} isOn={isOn} onError={problem} /> : there && (
        <form onSubmit={event => void start(event)} className="min-h-0 flex-1 overflow-y-auto p-8">
          {!there.uses ? <p className="flex flex-wrap items-center gap-3">No sandbox yet.<Button look="main" onClick={() => openSettings('sandbox')}>Set up</Button></p>
            : isOld ? <p className="flex flex-wrap items-center gap-3">{machines.every(machine => machine.isExpired) ? 'The Windows in the machine has expired.' : 'The machine is from an older version.'}<Button look="main" onClick={() => openSettings('sandbox')}>{machines.every(machine => machine.isExpired) ? 'Add a new one' : 'Update'}</Button></p>
            : there.needsAdministrator && <p className="flex flex-wrap items-center gap-3 text-warn">Hyper-V needs administrator rights.<Button className="text-text" onClick={() => void api.restart_as_administrator(inside || isLink ? undefined : { what: 'sandbox', path }).catch(problem)}>Restart as administrator</Button></p>}
          <div className={`max-w-3xl space-y-5 ${isReady ? '' : 'mt-6'}`}>
            {isLink && <><Row text="Link"><input type="text" inputMode="url" aria-label="Link" value={link} spellCheck={false} autoFocus placeholder="https://" onChange={event => setLink(event.target.value)} className="h-8 min-w-48 flex-1 rounded-md border border-edge bg-bg px-3 font-mono text-small placeholder:text-quiet" /></Row>
              <Row text=""><Choice label="Link" value={options.fetches ? 'fetch' : 'open'} onChange={value => change({ fetches: value === 'fetch' })} options={[{ value: 'open', text: 'Open in browser' }, { value: 'fetch', text: 'Download and run' }]} /></Row></>}
            <Choices options={options} change={change} there={there} network={network} isLink={isLink} onError={problem} />
          </div>
          <div className="mt-6 flex flex-wrap items-center gap-4"><Button look="main" type="submit" icon={Box} disabled={!isReady || !about || wrong !== null || (isLink && !link.trim())}>Run</Button>{wrong && <span role="alert" className="text-warn">{wrong}</span>}</div>
        </form>)}
    </div>
  );
}

const hostOf = (link: string): string => { try { return new URL(link.trim()).hostname || 'Link'; } catch { return 'Link'; } };

function Live({ source, isOn, onError }: { source: string; isOn: boolean; onError: (why: unknown) => void }) {
  const { now, screen } = useLive(source, isOn), run = useStore(runs).find(run => run.source === source), most = run?.most;
  // Who has the mouse and the keyboard: the machine, for as long as the mouse is on its screen or somebody pressed Enter there.
  const [isInside, setInside] = useState(false), [isEntered, setEntered] = useState(false), [isFocused, setFocused] = useState(() => document.hasFocus());
  const [isStopping, setStopping] = useState(false);
  const isRunning = now?.stage === 'running' && !isStopping;
  const send = useMemo(() => inTurn(order => api.sandbox_order({ source, order }), onError), [source, onError]);
  // Asked once each time everything has ended.
  const [isKept, setKept] = useState(false), hasEnded = isRunning && now.state.hasEnded, isAsking = hasEnded && !isKept;
  useEffect(() => { if (now && !now.state.hasEnded) setKept(false); }, [now]);
  const stop = (): void => { setStopping(true); void api.stop_sandbox({ source }).catch(why => { setStopping(false); onError(why); }); };
  const isTaken = isOn && isRunning && !isAsking && isFocused && (isInside || isEntered);
  const click = (event: MouseEvent<HTMLElement>, isRight: boolean): void => {
    event.preventDefault();
    if (!isRunning) return;
    const box = event.currentTarget.firstElementChild!.getBoundingClientRect();
    // Pressed from the keyboard, it has no place.
    if (event.detail === 0 && !isRight) { setEntered(true); return; }
    const [x, y] = [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height];
    if (x >= 0 && x <= 1 && y >= 0 && y <= 1) send(event.detail === 2 && !isRight ? { double: { x, y } } : { click: { x, y, isRight } });
  };
  // Many small turns of the wheel become one.
  const turned = useRef({ by: 0, x: 0, y: 0, timer: 0 });
  const roll = (event: WheelEvent<HTMLElement>): void => {
    if (!isRunning || event.deltaY === 0) return;
    const box = event.currentTarget.firstElementChild!.getBoundingClientRect(), wheel = turned.current;
    [wheel.x, wheel.y, wheel.by] = [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height, wheel.by - event.deltaY / 40];
    if (wheel.x < 0 || wheel.x > 1 || wheel.y < 0 || wheel.y > 1) return;
    wheel.timer ||= window.setTimeout(() => { const by = Math.round(wheel.by) || Math.sign(wheel.by); [wheel.by, wheel.timer] = [0, 0]; send({ scroll: { x: wheel.x, y: wheel.y, by: Math.max(-30, Math.min(30, by)) } }); }, 120);
  };
  const moved = useRef(0);
  const from = useRef<[number, number]>([0, 0]);
  const move = (event: PointerEvent<HTMLElement>): void => {
    if (event.screenX !== from.current[0] || event.screenY !== from.current[1]) setInside(true);
    if (!isTaken || event.timeStamp - moved.current < 40) return;
    moved.current = event.timeStamp;
    const box = event.currentTarget.getBoundingClientRect();
    send({ move: { x: Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)), y: Math.min(1, Math.max(0, (event.clientY - box.top) / box.height)) } });
  };
  useEffect(() => {
    const look = (): void => { setFocused(document.hasFocus()); if (!document.hasFocus()) setEntered(false); };
    window.addEventListener('focus', look);
    window.addEventListener('blur', look);
    return () => { window.removeEventListener('focus', look); window.removeEventListener('blur', look); };
  }, []);
  // Before anything else in the window hears of a key.
  useEffect(() => {
    if (!isTaken) return;
    const press = (event: KeyboardEvent): void => {
      // Windows closes the window with it, and never the machine.
      if (event.altKey && event.key === 'F4') return;
      // Without a mouse this is the way out.
      if (isEntered && !isInside && event.key === 'Tab' && event.shiftKey) { setEntered(false); return; }
      event.preventDefault();
      event.stopImmediatePropagation();
      const order = orderOf({ key: event.key, keyCode: event.keyCode, ctrlKey: event.ctrlKey, altKey: event.altKey, shiftKey: event.shiftKey, isAltGraph: event.getModifierState('AltGraph') });
      if (order) send(order);
    };
    // A button outside would be pressed when Space or Enter is let go.
    const lift = (event: KeyboardEvent): void => { event.preventDefault(); event.stopImmediatePropagation(); };
    window.addEventListener('keydown', press, true);
    window.addEventListener('keyup', lift, true);
    return () => { window.removeEventListener('keydown', press, true); window.removeEventListener('keyup', lift, true); };
  }, [isTaken, isEntered, isInside, send]);
  const state = now?.state;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {isAsking && <Ended name={run?.name ?? 'The program'} onKeep={() => { setKept(true); if (most) void goOn(source, 0).catch(onError); }} onEnd={stop} />}
      <div className="num flex shrink-0 flex-wrap items-center gap-x-6 gap-y-2 border-b border-line px-(--pad) py-2">
        <span role="status" className="flex items-center gap-2 font-semibold"><span aria-hidden className={`size-2 rounded-full bg-accent ${isRunning ? '' : 'pulse'}`} />{hasEnded ? 'Program ended' : stages[now?.stage ?? 'preparing']}</span>
        {state && now.stage !== 'preparing' && now.stage !== 'waiting' && <><span>{clock(state.seconds)}{most !== undefined && most > 0 && <span className="text-quiet"> of {clock(most)}</span>}</span><span className="text-quiet">{count(state.steps, 'step')}</span><span className="text-quiet">{count(state.processes, 'process', 'processes')}</span><span className="text-quiet">{count(state.requests, 'request')}</span>{state.clicks > 0 && <span className="text-quiet">{count(state.clicks, 'click')}</span>}{state.lost > 0 && <span className="text-warn">{count(state.lost, 'event')} lost</span>}</>}
        <span className="ml-auto flex gap-2">
          {isRunning && most !== 0 && <>{[1, 5].map(minutes => <Button key={minutes} icon={Plus} onClick={() => void goOn(source, minutes * 60).catch(onError)}>{minutes} min</Button>)}<Button onClick={() => void goOn(source, 0).catch(onError)}>No limit</Button></>}
          <Button look="main" icon={Square} disabled={isStopping || now?.stage === 'closing'} onClick={stop}>Stop</Button>
        </span>
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center bg-bg p-4">
        {screen ? <button type="button" aria-label={isTaken ? 'Sandbox screen, in use' : 'Sandbox screen'} onClick={event => click(event, false)} onContextMenu={event => click(event, true)} onWheel={roll} onBlur={() => setEntered(false)} className="flex size-full cursor-default items-center justify-center"><img src={screen} alt="" draggable={false} onPointerEnter={event => { from.current = [event.screenX, event.screenY]; if (hasMoved(event)) setInside(true); }} onPointerMove={move} onPointerLeave={event => { setInside(false); event.currentTarget.parentElement!.blur(); }} className={`max-h-full max-w-full border-2 ${isTaken ? 'border-accent' : 'border-line'}`} /></button>
          : <p className="text-quiet">{now?.stage === 'running' ? 'No picture yet' : 'This takes a moment'}</p>}
      </div>
    </div>
  );
}
