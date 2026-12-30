import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Choices, kept, optionsFrom } from './Choices';
import { configOf, forgetConfig, saveConfig, whyNotNamed } from './configs';
import { useCheck } from './SandboxSetup';
import { remember, remembered } from './store';
import { close, open } from './tabs';
import type { Options } from './types/Options';
import { Button, Head } from './ui';
import { useSandboxes } from './Windows';
import { textOf } from './words';

/** Makes a config, starting from what is used now, or changes one. */
export function ConfigTab({ id, config, isOn }: { id: string; config: string | null; isOn: boolean }) {
  const [name, setName] = useState(config ?? ''), [isAsking, setAsking] = useState(false), [isTried, setTried] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem);
  useEffect(() => { if (isOn) look(); }, [isOn, look]);
  const [options, setOptions] = useState<Options>(() => optionsFrom((config !== null ? configOf(config) : null) ?? remembered<Partial<Options>>('sandbox', {})));
  const { network, wrong } = useCheck(options, there), whyNot = whyNotNamed(name, config);
  const field = useRef<HTMLInputElement>(null);
  const done = (): void => { close(id); open({ kind: 'sandboxes' }); };
  const save = (event: FormEvent): void => {
    event.preventDefault();
    if (whyNot) { setTried(true); field.current?.focus(); return; }
    saveConfig(name, options, config);
    remember('sandbox', kept(options));
    done();
  };
  return (
    <form onSubmit={save} aria-label="Config" className="flex h-full flex-col">
      <Head icon={null} title={config ?? 'New config'} hint="">{config !== null && (isAsking ? <><Button autoFocus onClick={() => { forgetConfig(config); done(); }}>Delete</Button><Button onClick={() => setAsking(false)}>Keep</Button></> : <Button onClick={() => setAsking(true)}>Delete…</Button>)}</Head>
      <div role="region" aria-label="Settings of the config" tabIndex={0} className="inside min-h-0 flex-1 overflow-y-auto px-(--pad) py-6"><div className="max-w-3xl space-y-5">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1"><label htmlFor={`${id}-name`} className="w-28 shrink-0 text-quiet">Name</label><input ref={field} id={`${id}-name`} type="text" value={name} maxLength={40} spellCheck={false} autoFocus={config === null} aria-invalid={isTried && whyNot !== null} onChange={event => setName(event.target.value)} className="h-8 w-80 max-w-full rounded-md border border-edge bg-bg px-3" />{whyNot && (isTried || name.trim()) && <span role="alert" className="text-warn">{whyNot}</span>}</div>
        {there && <Choices isConfig options={options} change={part => setOptions(old => ({ ...old, ...part }))} there={there} network={network} isLink={false} onError={problem} />}
        {error && <p role="alert" className="text-warn">{error}</p>}
      </div></div>
      <div className="flex shrink-0 items-center gap-2 border-t border-line px-(--pad) py-(--tool)">{wrong && <span role="alert" className="min-w-0 text-warn">{wrong}</span>}<span className="ml-auto flex gap-2"><Button onClick={() => close(id)}>Cancel</Button><Button look="main" type="submit" disabled={wrong !== null || !there}>Save</Button></span></div>
    </form>
  );
}
