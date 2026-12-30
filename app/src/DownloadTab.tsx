import { Download, Minimize2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { api } from './api';
import { arriving, making, share } from './arrival';
import { useStore } from './store';
import { close, setMark } from './tabs';
import { Button, Head } from './ui';
import { Arrives, useSandboxes } from './Windows';
import { size, textOf } from './words';

/** Temporary tab shown while Windows is being downloaded or set up for the sandbox. Closes itself when done. */
export function DownloadTab({ id }: { id: string }) {
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there } = useSandboxes(problem), now = useStore(arriving), machine = useStore(making);
  const isBusy = now.step === 'loading' || now.step === 'waiting' || now.step === 'making';
  useEffect(() => { setMark(id, isBusy ? 'busy' : null); }, [id, isBusy]);
  useEffect(() => { if (now.step === 'none') close(id, true); }, [id, now.step]);

  const hint = now.step === 'loading' ? (now.all > 0 ? `${share(now)}% · ${size(now.done)} of ${size(now.all)}` : 'Downloading')
    : now.step === 'waiting' ? (now.done > 0 ? `Downloading in browser · ${size(now.done)}` : 'Waiting for download')
    : now.step === 'paused' ? 'Paused' : now.step === 'ready' ? 'Ready to create machine' : now.step === 'making' ? machine?.step ?? '' : now.step === 'failed' ? 'Needs attention' : '';
  return (
    <div className="flex h-full flex-col">
      <Head icon={<Download aria-hidden className="size-7 text-accent" strokeWidth={1.5} />} title={now.step === 'making' ? 'Sandbox machine' : 'Windows download'} hint={hint}>
        {isBusy && '__TAURI_INTERNALS__' in window && <Button icon={Minimize2} onClick={() => void api.hide_to_tray().catch(problem)}>Run in tray</Button>}
      </Head>
      <div role="region" aria-label="Windows download" tabIndex={0} className="inside min-h-0 flex-1 overflow-y-auto px-(--pad) py-6">
        <div className="max-w-2xl space-y-4">
          <Arrives there={there} onError={problem} />
          {isBusy && <p className="text-small text-quiet">Closing the window keeps this running in the hidden icons tray.</p>}
          {error && <p role="alert" className="text-warn">{error}</p>}
        </div>
      </div>
    </div>
  );
}
