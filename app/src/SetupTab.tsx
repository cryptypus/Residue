import { useEffect, useState } from 'react';
import { api } from './api';
import { arriving } from './arrival';
import { look as looks, setLook, themes } from './look';
import { remembered, useStore } from './store';
import { close, open } from './tabs';
import { Button, Check, Choice, Head } from './ui';
import { Arrives, HyperV, Line, useSandboxes, useWindows, WindowsFields } from './Windows';
import { textOf } from './words';

/** What is asked once, at the first start. Everything here is in the settings too. */
export function SetupTab({ id }: { id: string }) {
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem), { step } = useStore(arriving), form = useWindows(problem);
  const [wants, setWants] = useState(true);
  const [isBusy, setBusy] = useState(false);
  const isThere = (there?.machines.length ?? 0) > 0, asks = wants && !isThere && step === 'none' && there?.hyperV !== 'missing';
  const goesOn = wants && (asks || isThere || step !== 'none') && !remembered('sandboxSet', false);
  const start = async (): Promise<void> => {
    setBusy(true);
    setError(null);
    try {
      if (asks) await form.start();
      // How files run can be said while Windows is still on its way.
      if (goesOn) open({ kind: 'sandboxSetup' });
      close(id);
    } catch (why) { problem(why); setBusy(false); }
  };
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title="Set up Residue" hint={null}><Button look="quiet" onClick={() => close(id)}>Later</Button><Button look="main" disabled={isBusy || !there || (asks && !form.isReady)} onClick={() => void start()}>{asks ? 'Set up' : goesOn ? 'Next' : 'Done'}</Button></Head>
      <div className="min-h-0 flex-1 overflow-y-auto px-(--pad) py-6"><div className="max-w-3xl space-y-5">
        <section aria-label="Sandbox" className="card space-y-4">
          <label className="flex items-center gap-3"><Check label="Sandbox" checked={wants} onChange={setWants} /><span className="text-title font-semibold">Sandbox</span></label>
          {wants && there && <><Line text="Hyper-V"><HyperV there={there} look={look} onError={problem} /></Line>
            {isThere ? <p className="text-quiet">The machine is ready.</p> : step !== 'none' ? <Arrives there={there} onError={problem} /> : asks && <WindowsFields form={form} onError={problem} />}</>}
        </section>
        <section aria-label="Right-click menu" className="card space-y-3"><h3 className="font-semibold">Right-click menu</h3><MenuEntries onError={problem} /></section>
        <section aria-label="Colours" className="card space-y-3"><h3 className="font-semibold">Colours</h3><Choice label="Theme" value={useStore(looks).theme} onChange={theme => setLook({ theme })} options={themes.map(([value, text]) => ({ value, text }))} /></section>
        {error && <p role="alert" className="text-warn">{error}</p>}
      </div></div>
    </div>
  );
}

const entries = [['analyze', 'Analyze with Residue'], ['sandbox', 'Run in sandbox']] as const;
/** What Residue adds when a file is clicked with the right button. */
export function MenuEntries({ onError }: { onError: (problem: unknown) => void }) {
  const [on, setOn] = useState<Partial<Record<'analyze' | 'sandbox', boolean>>>({});
  useEffect(() => { for (const [entry] of entries) api.menu_is_on({ entry }).then(is => setOn(now => ({ ...now, [entry]: is })), onError); }, []);
  return <>{entries.map(([entry, text]) => <label key={entry} className="flex w-fit items-center gap-3"><Check label={`${text} in the right-click menu`} checked={on[entry] ?? false} onChange={is => { api.set_menu({ entry, on: is }).then(() => setOn(now => ({ ...now, [entry]: is })), onError); }} />{text}</label>)}</>;
}
