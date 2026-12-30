import { ArrowLeft, ArrowRight, FileSearch, Gauge, Globe, GlobeLock, Hourglass, Scale, Unplug, type LucideIcon } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { api } from './api';
import { arriving } from './arrival';
import { baits, dayOf, kept, MachineFields, optionsFrom, PlantedFields, regions, Times, TrafficFields, usual } from './Choices';
import { MenuEntries } from './SetupTab';
import { remember, remembered, useStore } from './store';
import { close, open, openInSandbox, tabs } from './tabs';
import type { Network } from './types/Network';
import type { Options } from './types/Options';
import type { Sandboxes } from './types/Sandboxes';
import { Button, Check, Head, Views } from './ui';
import { Arrives, useSandboxes } from './Windows';
import { count, textOf } from './words';

export type Page = 'style' | 'internet' | 'run' | 'disguise' | 'ready';
const pages: [Page, string][] = [['style', 'Style'], ['internet', 'Internet'], ['run', 'Run'], ['disguise', 'Disguise'], ['ready', 'Ready']];

export const questions: Record<Exclude<Page, 'ready'>, string> = { style: 'What fits you best?', internet: 'Which internet do files see?', run: 'Run duration', disguise: 'What do they find in there?' };

/** Starting points. Each one changes only what it names. */
const styles: [string, string, LucideIcon, Partial<Options>][] = [
  ['Balanced', '2 minutes, real internet', Scale, { seconds: 120, network: 'real', opensHttps: true, clicks: true }], ['Quick', '30 seconds, real internet', Gauge, { seconds: 30, network: 'real', opensHttps: true, clicks: true }],
  ['Thorough', '10 minutes, real internet', Hourglass, { seconds: 600, network: 'real', opensHttps: true, clicks: true, baits: usual.baits }], ['Offline', '2 minutes, no internet', Unplug, { seconds: 120, network: 'off', clicks: true }],
];
const networks: Record<Network, [string, string, LucideIcon]> = { real: ['Real', 'Reaches the internet', Globe], simulated: ['Simulated', 'Nothing leaves the PC', GlobeLock], off: ['Off', 'No network', Unplug] };

/** Networks that will be available once Hyper-V is set up. */
function choicesFor(there: Sandboxes | null): Network[] {
  if (!there) return ['real', 'simulated', 'off'];
  const all = new Set<Network>(there.networks);
  if (!there.uses && there.hyperV !== 'missing' && !there.missing.includes('wintun.dll')) all.add('real');
  return (['real', 'simulated', 'off'] as const).filter(name => all.has(name));
}

/** Asks once how files should run, after Windows is there for them to run in. It opens by itself then. */
export function awaitSandbox(): () => void {
  let isAsking = false;
  const look = async (): Promise<void> => {
    if (isAsking || arriving.get().step !== 'none' || !remembered('sandboxWaits', false)) return;
    isAsking = true;
    try {
      const { machines } = await api.sandboxes();
      remember('sandboxWaits', false);
      const { all, active } = tabs.get();
      // Nobody is taken away from something that is running.
      if (machines.some(machine => machine.isReady) && !remembered('sandboxSet', false)) open({ kind: 'sandboxSetup' }, Boolean(all.find(tab => tab.id === active)?.mark));
    } catch { /* The next look tells more. */ }
    isAsking = false;
  };
  void look();
  return arriving.subscribe(() => void look());
}

export interface RunOptions { options: Options; change: (part: Partial<Options>) => void; network: Network; wrong: string | null }
/** Said before anything starts. `network`: the one that is possible, whatever was chosen. */
export function useCheck(options: Options, there: Sandboxes | null): { network: Network; wrong: string | null } {
  const [wrong, setWrong] = useState<string | null>(null);
  const allowed = choicesFor(there);
  const network = allowed.includes(options.network) ? options.network : allowed.includes('simulated') ? 'simulated' : 'off';
  useEffect(() => {
    let isOver = false;
    const traffic = network === 'off' ? usual.traffic : { ...options.traffic, proxy: network === 'real' ? options.traffic.proxy : '' };
    const timer = setTimeout(() => void api.check_options({ options: { ...options, network, fetches: false, opensHttps: options.opensHttps && network !== 'off', traffic }, link: null }).then(found => { if (!isOver) setWrong(found); }, () => {}), 250);
    return () => { isOver = true; clearTimeout(timer); };
  }, [options, network]);
  return { network, wrong };
}

/** How files run from now on, kept as soon as it is changed. */
export function useRun(there: Sandboxes | null, isOn: boolean): RunOptions {
  const [options, setOptions] = useState<Options>(() => optionsFrom(remembered<Partial<Options>>('sandbox', {})));
  const change = (part: Partial<Options>): void => setOptions(old => { const next = { ...old, ...part }; remember('sandbox', kept(next)); return next; });
  // It may have been changed elsewhere.
  useEffect(() => { if (isOn) setOptions(optionsFrom(remembered<Partial<Options>>('sandbox', {}))); }, [isOn]);
  return { options, change, ...useCheck(options, there) };
}

export function Question({ page, run: { options, change, network }, there, onError }: { page: Page; run: RunOptions; there: Sandboxes | null; onError: (problem: unknown) => void }) {
  const own = { options, change, network, onError }, allowed = choicesFor(there);
  return <>
     {page === 'style' && <Cards label="Style">{styles.map(([name, about, icon, part]) => <Card key={name} name={name} about={about} icon={icon} isOn={(Object.keys(part) as (keyof Options)[]).every(field => JSON.stringify(field === 'network' ? network : options[field]) === JSON.stringify(field === 'network' && part.network === 'real' && !allowed.includes('real') && allowed.includes('simulated') ? 'simulated' : part[field]))} isOff={Boolean(there && part.network && !allowed.includes(part.network) && !(part.network === 'real' && allowed.includes('simulated')))} onClick={() => change(part)} />)}</Cards>}
     {page === 'internet' && <><Cards label="Internet">{(allowed.length ? allowed : [network]).map(name => { const [text, about, icon] = networks[name]; return <Card key={name} name={text} about={about} icon={icon} isWarn={name === 'real'} isOn={network === name} onClick={() => change({ network: name })} />; })}</Cards>
       {there?.missing.includes('wintun.dll') && <p className="text-warn">wintun.dll is missing, so no network.</p>}
       {network !== 'off' && <><Tick label="Decrypt HTTPS" checked={options.opensHttps} onChange={opensHttps => change({ opensHttps })} /><Part title="Traffic"><TrafficFields {...own} /></Part></>}</>}
     {page === 'run' && <><Times options={options} change={change} /><Tick label="Click through installers" checked={options.clicks} onChange={clicks => change({ clicks })} /></>}
     {page === 'disguise' && <><Part title="Planted files"><PlantedFields {...own} /></Part>{there && <Part title="Machine"><MachineFields {...own} there={there} /></Part>}</>}
  </>;
}

export function SandboxSetup({ id, isOn }: { id: string; isOn: boolean }) {
  const [page, setPage] = useState<Page>('style');
  const [error, setError] = useState<string | null>(null);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem), { step } = useStore(arriving), run = useRun(there, isOn), { options, network, wrong } = run;
  const heading = useRef<HTMLHeadingElement>(null), hasTurned = useRef(false);
  useEffect(() => { if (hasTurned.current) heading.current?.focus(); hasTurned.current = false; }, [page]);
  useEffect(() => { if (isOn) look(); }, [isOn, look]);

  const at = pages.findIndex(([name]) => name === page);
  const turn = (by: number): void => { hasTurned.current = true; setPage(pages[at + by]![0]); };
  const finish = (): void => { remember('sandboxSet', true); close(id); };
  const runFile = async (): Promise<void> => {
    try { const paths = await api.pick_files(); if (paths.length) { finish(); openInSandbox(paths); } } catch (why) { problem(why); }
  };
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title="Set up your sandbox" hint="">{page !== 'ready' && <Button look="quiet" onClick={() => close(id)}>Later</Button>}</Head>
      <div className="split min-h-0 flex-1"><Views value={page} groups={[pages.map(([value, text], place) => ({ value, text: `${place + 1}  ${text}` }))]} onChange={setPage} />
        <div className="panel flex min-h-0 min-w-0 flex-1 flex-col">
          <div role="region" aria-label="Sandbox setup" tabIndex={0} className="inside min-h-0 flex-1 overflow-y-auto px-(--pad) py-6"><div className="max-w-3xl space-y-5">
            <h3 ref={heading} tabIndex={-1} className="text-title font-semibold">{page !== 'ready' ? questions[page] : step === 'none' && there?.uses ? 'Your sandbox is ready' : 'Your settings are saved'}</h3>
            {page !== 'ready' && <Question page={page} run={run} there={there} onError={problem} />}
            {page === 'ready' && <>
              <dl className="card grid grid-cols-[7rem_1fr] gap-x-4 gap-y-2">{summary(options, network).map(([name, value, where]) => <div key={name} className="contents"><dt className="text-quiet">{name}</dt><dd className="flex min-w-0 items-baseline justify-between gap-3"><span className="min-w-0">{value}</span><button type="button" aria-label={`Change ${name.toLowerCase()}`} onClick={() => setPage(where)} className="text-small text-quiet hover:text-text hover:underline">Change</button></dd></div>)}</dl>
              <Arrives there={there} onError={problem} />
              {there && !there.uses && step === 'none' && <p className="text-warn">No Windows yet.</p>}
              <Part title="Right-click menu"><MenuEntries onError={problem} /></Part></>}
            {error && <p role="alert" className="text-warn">{error}</p>}
          </div></div>
          <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-line px-(--pad) py-(--tool)">{at > 0 && <Button icon={ArrowLeft} onClick={() => turn(-1)}>Back</Button>}{wrong && <span role="alert" className="min-w-0 text-warn">{wrong}</span>}
            <span className="ml-auto flex gap-2">{page !== 'ready' ? <Button look="main" icon={ArrowRight} onClick={() => turn(1)}>Next</Button> : there?.uses && !there.needsAdministrator && step === 'none' ? <><Button onClick={finish}>Done</Button><Button look="main" icon={FileSearch} disabled={wrong !== null} onClick={() => void runFile()}>Run a file…</Button></>
              : there && !there.uses && step === 'none' ? <><Button onClick={finish}>Done</Button><Button look="main" onClick={() => { close(id); open({ kind: 'setup' }); }}>Get Windows</Button></> : <Button look="main" onClick={finish}>Done</Button>}</span></div>
        </div></div>
    </div>
  );
}

const Cards = ({ label, children }: { label: string; children: ReactNode }) => <div role="group" aria-label={label} className="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-3">{children}</div>;
const Card = ({ name, about, icon: Icon, isOn, isWarn = false, isOff = false, onClick }: { name: string; about: string; icon: LucideIcon; isOn: boolean; isWarn?: boolean; isOff?: boolean; onClick: () => void }) => (
  <button type="button" aria-pressed={isOn} disabled={isOff} onClick={onClick} className={`flex items-start gap-3 rounded-xl border p-4 text-left transition-colors duration-100 disabled:opacity-60 ${isOn ? 'border-accent bg-chosen outline-1 outline-accent' : 'border-line bg-bg hover:border-edge'}`}><Icon aria-hidden className="mt-0.5 size-6 shrink-0 text-accent" strokeWidth={1.5} /><span><span className="block font-semibold">{name}</span>{' '}<span className={`block text-small ${isWarn ? 'text-warn' : 'text-quiet'}`}>{about}</span></span></button>
);
const Part = ({ title, children }: { title: string; children: ReactNode }) => <section aria-label={title} className="card space-y-4"><h4 className="font-semibold">{title}</h4>{children}</section>;
const Tick = ({ label, checked, onChange }: { label: string; checked: boolean; onChange: (on: boolean) => void }) => <label className="flex w-fit items-center gap-3"><Check label={label} checked={checked} onChange={onChange} />{label}</label>;

function summary(options: Options, network: Network): [string, string, Page][] {
  const { traffic, seconds, own } = options, isOnline = network !== 'off';
  const planted = [...baits.filter(([bait]) => options.baits.includes(bait)).map(([, text]) => text), ...(own.length ? [count(own.length, 'own file')] : [])].join(', ');
  const rules = traffic.block.length > 0 ? traffic.only ? `only ${traffic.block.length} allowed` : `${traffic.block.length} blocked` : '';
  return [
    ['Internet', [networks[network][0], isOnline && options.opensHttps && 'HTTPS decrypted', isOnline && rules].filter(Boolean).join(', '), 'internet'], ['Time', seconds === 0 ? 'No limit' : seconds < 60 ? `${seconds} seconds` : seconds < 3600 ? count(seconds / 60, 'minute') : '1 hour', 'run'], ['Installers', options.clicks ? 'Clicked through' : 'Left alone', 'run'],
    ['Planted files', planted || 'None', 'disguise'], ['Region', regions.find(([region]) => region === options.region)?.[1] ?? 'As it is', 'disguise'], ['Date', options.date === null ? 'Today' : dayOf(options.date), 'disguise'],
  ];
}
