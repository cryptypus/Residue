import { Link, Plus, Square, Upload } from 'lucide-react';
import { useEffect, useState } from 'react';
import { api } from './api';
import { Times } from './Choices';
import { ConfigPicker } from './ConfigPicker';
import { recordings, refreshRecordings } from './lists';
import { goOn, runs, stages, useLive, type Run } from './runs';
import { useRun } from './SandboxSetup';
import { openSettings } from './Settings';
import { useStore } from './store';
import { activate, open, openInSandbox, openLink } from './tabs';
import { Button, Head } from './ui';
import { useSandboxes } from './Windows';
import { clock, moment, textOf } from './words';

/** Where files go to be tried out. Each one gets a tab of its own, and runs after a click there. */
export function SandboxPage({ isOn }: { isOn: boolean }) {
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem), past = useStore(recordings), now = useStore(runs), { options, change, network } = useRun(there, isOn);
  useEffect(() => { if (isOn) { look(); void refreshRecordings(); } }, [isOn, look]);
  const last = (past ?? []).filter(item => item.sandbox);
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title="Sandbox" hint={there?.uses ?? ''}><Button icon={Link} onClick={openLink}>Open link</Button></Head>
      <div role="region" aria-label="Sandbox" tabIndex={0} className="inside flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-(--pad)">
        {error && <p role="alert" className="text-warn">{error}</p>}
        {there && !there.uses && <p className="flex flex-wrap items-center gap-3">No sandbox yet.<Button look="main" onClick={() => openSettings('sandbox')}>Set up</Button></p>}
        {there?.uses && there.needsAdministrator && <p className="flex flex-wrap items-center gap-3 text-warn">Hyper-V needs administrator rights.<Button className="text-text" onClick={() => void api.restart_as_administrator().catch(problem)}>Restart as administrator</Button></p>}
        {there?.missing.includes('wintun.dll') && <p className="text-warn">wintun.dll is missing, so no network.</p>}
        {now.length > 0 && <section aria-label="Running now" className="shrink-0"><h3 className="mb-2 font-semibold">Running now</h3><ul className="grid grid-cols-[repeat(auto-fill,minmax(18rem,1fr))] gap-4">{now.map(run => <Running key={run.source} run={run} isOn={isOn} onError={problem} />)}</ul></section>}
        <section aria-label="Settings for the next run" className="card shrink-0 space-y-3"><div className="flex flex-wrap items-center gap-x-3 gap-y-1"><span className="w-28 shrink-0 text-quiet">Config</span><ConfigPicker options={options} onPick={change} /></div><Times options={options} change={change} />
          <div className="flex items-center gap-x-3"><span className="w-28 shrink-0 text-quiet">Network</span><span className={network === 'real' ? 'text-warn' : ''}>{{ off: 'Off', simulated: 'Simulated', real: 'Real' }[network]}</span></div></section>
        <button type="button" onClick={() => void api.pick_files().then(openInSandbox, problem)} className="inside flex min-h-40 flex-1 flex-col items-center justify-center rounded-xl border border-dashed border-edge bg-bg/40 transition-colors duration-150 hover:border-accent hover:bg-hover"><Upload aria-hidden className="size-9 text-accent" strokeWidth={1.5} /><span className="mt-3 text-title font-semibold">Drop files here</span></button>
        {last.length > 0 && <section aria-label="Last runs" className="card shrink-0"><h3 className="mb-2 font-semibold">Last runs</h3><ul className="-mx-2">{last.slice(0, 6).map(item => <li key={item.id}><button type="button" onClick={() => open({ kind: 'recording', recording: item.id, name: item.name })} className="flex h-9 w-full items-center gap-3 rounded-lg px-2 text-left transition-colors duration-100 hover:bg-hover"><span className="min-w-0 flex-1 truncate">{item.name || 'Unnamed'}</span><span className="text-small text-quiet">{item.sandbox!.network}</span><span className="num w-36 text-right text-small text-quiet">{moment(item.started)}</span></button></li>)}</ul></section>}
      </div>
    </div>
  );
}

/** A look at its screen. A click leads to the tab, where the mouse and the keyboard work too. */
function Running({ run, isOn, onError }: { run: Run; isOn: boolean; onError: (why: unknown) => void }) {
  const { now, screen } = useLive(run.source, isOn, 1000), [isStopping, setStopping] = useState(false);
  const isRunning = now?.stage === 'running' && !isStopping;
  return (
    <li className="card overflow-hidden p-0!">
      <button type="button" aria-label={`Watch ${run.name}`} onClick={() => activate(run.source)} className="inside flex aspect-video w-full items-center justify-center bg-bg hover:opacity-90">{screen ? <img src={screen} alt="" className="size-full object-contain" /> : <span className="text-quiet">{now?.stage === 'running' ? 'No picture yet' : stages[now?.stage ?? 'preparing']}</span>}</button>
      <div className="flex items-center gap-2 border-t border-line p-3"><span className="min-w-0 flex-1"><span className="block truncate font-medium">{run.name}</span><span className="num block text-small text-quiet">{isRunning && now.state.hasEnded && 'Program ended, '}{isRunning ? (run.most > 0 ? `${clock(now.state.seconds)} of ${clock(run.most)}` : clock(now.state.seconds)) : isStopping ? 'Stopping' : stages[now?.stage ?? 'preparing']}</span></span>
        {isRunning && run.most > 0 && <Button icon={Plus} aria-label={`1 min more for ${run.name}`} onClick={() => void goOn(run.source, 60).catch(onError)}>1 min</Button>}<Button icon={Square} aria-label={`Stop ${run.name}`} disabled={isStopping || now?.stage === 'closing'} onClick={() => { setStopping(true); void api.stop_sandbox({ source: run.source }).catch(why => { setStopping(false); onError(why); }); }}>Stop</Button></div>
    </li>
  );
}
