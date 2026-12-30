import { SlidersHorizontal } from 'lucide-react';
import { useState } from 'react';
import { api } from './api';
import { arriving } from './arrival';
import { useStore } from './store';
import { open } from './tabs';
import type { Machine as One } from './types/Machine';
import { Button } from './ui';
import { Arrives, HyperV, useSandboxes, useWindows, WindowsFields } from './Windows';
import { moment, textOf } from './words';

/** The machines that unknown files run in. */
export function Machine() {
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem), { step } = useStore(arriving), form = useWindows(problem);
  const [isAdding, setAdding] = useState(false);
  const isIdle = step === 'none', isFirst = there?.machines.length === 0;
  return (
    <section aria-label="Sandbox">
      <h3 className="mt-8 font-semibold">Sandbox</h3>
      {!there ? <p role="status" className="mt-2 text-quiet">Looking…</p> : <>
        <dl className="mt-3 grid w-fit grid-cols-[10rem_auto] items-center gap-y-2">
          <dt>Hyper-V</dt><dd><HyperV there={there} look={look} onError={problem} /></dd><dt>Windows Sandbox</dt><dd className="text-quiet">{{ on: 'On', off: 'Off', restart: 'Waits for a restart of Windows', missing: 'Not in this Windows' }[there.windowsSandbox]}</dd>
          {there.uses && <><dt>Used</dt><dd className="text-quiet">{there.uses}</dd></>}
        </dl>
        {there.uses && <Button className="mt-4" icon={SlidersHorizontal} onClick={() => open({ kind: 'sandboxes' })}>Files and configs</Button>}
        {there.missing.includes('wintun.dll') && <p className="mt-3 text-warn">wintun.dll is missing, so no network.</p>}
        {there.machines.length > 0 && <ul aria-label="Machines" className="mt-5 max-w-2xl space-y-3">{there.machines.map(machine => <Row key={machine.id} machine={machine} canChange={!there.needsAdministrator} onDone={look} onError={problem} />)}</ul>}
        <div className="mt-5"><Arrives there={there} onError={problem} /></div>
        {isIdle && there.hyperV !== 'missing' && (isFirst || isAdding ? <form className="mt-5 space-y-4" onSubmit={event => { event.preventDefault(); setError(null); form.start().then(() => setAdding(false), problem); }}>
          <WindowsFields form={form} onError={problem} />
          <div className="flex gap-2 pl-31"><Button look="main" type="submit" disabled={!form.isReady}>Set up</Button>{isAdding && <Button look="quiet" onClick={() => setAdding(false)}>Cancel</Button>}</div>
        </form> : <Button className="mt-5" onClick={() => setAdding(true)}>Add a machine…</Button>)}
      </>}
      {error && <p role="alert" className="mt-4 text-warn">{error}</p>}
    </section>
  );
}

function Row({ machine, canChange, onDone, onError }: { machine: One; canChange: boolean; onDone: () => void; onError: (problem: unknown) => void }) {
  const [isAsking, setAsking] = useState(false);
  const [doing, setDoing] = useState<string | null>(null);
  const work = (text: string, start: Promise<void>): void => { setAsking(false); setDoing(text); start.catch(onError).finally(() => { setDoing(null); onDone(); }); };
  return (
    <li className="card flex flex-wrap items-center gap-x-4 gap-y-2"><div className="min-w-48 flex-1"><span className="block font-medium">{machine.windows || machine.name}</span><span className="copy block truncate text-small text-quiet">{machine.folder}, {moment(machine.made)}</span>
      {machine.isExpired && <span className="block text-small text-warn">This Windows has expired. Delete it and add a new one</span>}{!machine.isReady && <span className="block text-small text-warn">Not finished</span>}</div>
      {doing ? <span role="status" className="flex items-center gap-2"><span aria-hidden className="pulse size-2 rounded-full bg-accent" />{doing}</span> : canChange && (isAsking ? <span className="flex gap-2"><Button autoFocus onClick={() => work('Deleting…', api.remove_machine({ id: machine.id }))}>Delete the machine</Button><Button look="quiet" onClick={() => setAsking(false)}>Keep</Button></span>
        : <span className="flex gap-2">{machine.isOutdated && <Button look="main" onClick={() => work('Updating…', api.update_machine({ id: machine.id }))}>Update</Button>}<Button onClick={() => setAsking(true)}>Delete…</Button></span>)}</li>
  );
}
