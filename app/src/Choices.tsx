import { ChevronRight, Minus, Plus, X } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { api } from './api';
import { LONGEST, secondsOf, SHORTEST, stepped } from './times';
import type { Bait } from './types/Bait';
import type { Options } from './types/Options';
import type { Sandboxes } from './types/Sandboxes';
import type { Server } from './types/Server';
import type { Traffic } from './types/Traffic';
import { Button, Check, Choice, IconButton } from './ui';
import { clock, count } from './words';

export const baits: [Bait, string][] = [['documents', 'Documents'], ['browsers', 'Browser passwords'], ['wallets', 'Wallets'], ['keys', 'Keys'], ['accounts', 'Accounts']];
export const usual: Options = {
  seconds: 120, network: 'real', opensHttps: true, clicks: true, words: '', traffic: { speed: 0, delay: 0, loss: 0, block: [], only: false, answers: 'found', servers: [], proxy: '' },
  baits: baits.map(([bait]) => bait), own: [], region: '', date: null, fetches: false, machine: '',
};
/** What was remembered may be from another version. */
export const optionsFrom = (old: Partial<Options>): Options => ({ ...usual, ...old, traffic: { ...usual.traffic, ...old.traffic } });
/** Arguments and logins are never written down. */
export const kept = ({ words: _, ...options }: Options): Partial<Options> => ({ ...options, traffic: { ...options.traffic, proxy: '' } });

const times = [30, 60, 120, 300, 600, 1800, 3600, 0];
export const regions: [string, string][] = [['', 'As it is'], ['en-US', 'United States'], ['en-GB', 'United Kingdom'], ['de-DE', 'Germany'], ['fr-FR', 'France'], ['es-ES', 'Spain'], ['it-IT', 'Italy'], ['pl-PL', 'Poland'], ['ru-RU', 'Russia'], ['uk-UA', 'Ukraine'], ['tr-TR', 'Turkey'], ['pt-BR', 'Brazil'], ['hi-IN', 'India'], ['zh-CN', 'China'], ['ja-JP', 'Japan'], ['ko-KR', 'South Korea'], ['ar-SA', 'Saudi Arabia']];
const field = 'h-8 min-w-0 rounded-md border border-edge bg-bg px-3 text-small placeholder:text-quiet';
const mono = `${field} font-mono`;

export const Row = ({ text, children }: { text: string; children: ReactNode }) => <div className="flex flex-wrap items-center gap-x-3 gap-y-1"><span className="w-28 shrink-0 text-quiet">{text}</span>{children}</div>;

/** Opens on demand. What was changed in it is said next to its name. */
function Group({ title, about, children }: { title: string; about: string; children: ReactNode }) {
  const [isOpen, setOpen] = useState(false);
  return (
    <section aria-label={title} className="card p-0!"><h3><button type="button" aria-expanded={isOpen} onClick={() => setOpen(!isOpen)} className="inside flex h-11 w-full items-center gap-2 rounded-xl px-4 text-left hover:bg-hover"><ChevronRight aria-hidden className={`size-4 shrink-0 text-quiet ${isOpen ? 'rotate-90' : ''}`} /><span className="font-semibold">{title}</span><span className="num min-w-0 flex-1 truncate text-right text-small text-quiet">{about}</span></button></h3>
      {isOpen && <div className="space-y-4 border-t border-line px-4 py-4">{children}</div>}</section>
  );
}

function Amount({ label, unit, value, most, onChange }: { label: string; unit: string; value: number; most: number; onChange: (value: number) => void }) {
  return <span className="flex items-center gap-2"><input type="number" aria-label={label} min={0} max={most} value={value || ''} placeholder="0" onChange={event => onChange(Math.min(most, Math.max(0, Math.floor(Number(event.target.value) || 0))))} className={`${field} num w-24`} /><span className="text-quiet">{unit}</span></span>;
}

type Changes = { options: Options; change: (part: Partial<Options>) => void };
/** Any time up to an hour, or no limit (0), typed, in steps or picked. */
export function Times({ options: { seconds }, change }: Changes) {
  const [text, setText] = useState<string | null>(null);
  const take = (): void => { const found = text === null ? null : secondsOf(text); if (found !== null) change({ seconds: found }); setText(null); };
  const step = (up: boolean): number => up && seconds >= LONGEST ? 0 : stepped(seconds, up);
  return <Row text="Time"><span className="inline-flex items-center rounded-md border border-edge bg-bg"><IconButton icon={Minus} label="Less time" disabled={seconds > 0 && seconds <= SHORTEST} onClick={() => change({ seconds: step(false) })} className="disabled:opacity-40" />
    <input type="text" aria-label="Run time" title="Minutes, such as 2:30 or 10, or 0 for no limit" value={text ?? (seconds === 0 ? 'No limit' : clock(seconds))} onChange={event => setText(event.target.value)} onBlur={take} onKeyDown={event => { if (event.key === 'Enter') { event.preventDefault(); take(); } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') { event.preventDefault(); setText(null); change({ seconds: step(event.key === 'ArrowUp') }); } }} className="num h-7.5 w-20 border-x border-line bg-transparent text-center" />
    <IconButton icon={Plus} label="More time" disabled={seconds === 0} onClick={() => change({ seconds: step(true) })} className="disabled:opacity-40" /></span>
    <Choice label="Time" value={String(seconds)} onChange={value => { setText(null); change({ seconds: Number(value) }); }} options={times.map(seconds => ({ value: String(seconds), text: seconds === 0 ? 'No limit' : seconds < 60 ? `${seconds} s` : seconds < 3600 ? `${seconds / 60} min` : '1 h' }))} /></Row>;
}

export function TrafficFields({ options: { traffic }, change, network, isConfig = false, onError }: Changes & { isConfig?: boolean; network: Options['network']; onError: (problem: unknown) => void }) {
  const flow = (part: Partial<Traffic>): void => change({ traffic: { ...traffic, ...part } });
  // As it is typed, with its empty lines.
  const [block, setBlock] = useState(() => traffic.block.join('\n'));
  useEffect(() => { setBlock(now => lines(now).join() === traffic.block.join() ? now : traffic.block.join('\n')); }, [traffic.block]);
  return <>
        <Row text="Speed"><Amount label="Speed" unit="kbit/s" value={traffic.speed} most={10_000_000} onChange={speed => flow({ speed })} /><Amount label="Delay" unit="ms" value={traffic.delay} most={60_000} onChange={delay => flow({ delay })} /><Amount label="Loss" unit="% lost" value={traffic.loss} most={100} onChange={loss => flow({ loss })} /></Row>
        <div className="flex gap-3"><span className="w-28 shrink-0 pt-1 text-quiet">Rules</span><div className="min-w-0 flex-1 space-y-2"><Choice label="Rules" value={traffic.only ? 'only' : 'block'} onChange={value => flow({ only: value === 'only' })} options={[{ value: 'block', text: 'Block' }, { value: 'only', text: 'Allow only' }]} />
          <textarea aria-label={traffic.only ? 'Allowed' : 'Blocked'} rows={4} value={block} spellCheck={false} placeholder={'example.com\n10.0.0.0/8\n:25\nudp, smtp, tor'} onChange={event => { setBlock(event.target.value); flow({ block: lines(event.target.value) }); }} className={`${mono} block h-auto w-full max-w-xl resize-y py-2 select-text`} /></div></div>
        {network === 'simulated' && <Row text="Pages"><Choice label="Pages" value={traffic.answers} onChange={answers => flow({ answers })} options={[{ value: 'found', text: 'All exist' }, { value: 'notFound', text: 'Not found' }, { value: 'noNames', text: 'No names' }]} /></Row>}
        <div className="flex gap-3"><span className="w-28 shrink-0 pt-1 text-quiet">Own servers</span><div className="min-w-0 flex-1 space-y-2">
          {traffic.servers.map((server, place) => <Served key={place} server={server} onError={onError} onChange={part => flow({ servers: traffic.servers.map((item, at) => at === place ? { ...item, ...part } : item) })} onRemove={() => flow({ servers: traffic.servers.filter((_, at) => at !== place) })} />)}
          <Button icon={Plus} onClick={() => flow({ servers: [...traffic.servers, { address: '', path: '', status: 200, kind: 'text/html', text: '', file: '' }] })}>Add server</Button></div></div>
        {network === 'real' && !isConfig && <Row text="Proxy"><input type="text" aria-label="Proxy" value={traffic.proxy} spellCheck={false} placeholder="name:password@1.2.3.4:1080" onChange={event => flow({ proxy: event.target.value })} className={`${mono} w-80`} /><span className="text-quiet">SOCKS5</span></Row>}
  </>;
}

export const PlantedFields = ({ options, change, onError }: Changes & { onError: (problem: unknown) => void }) => <>
        <div className="flex flex-wrap gap-x-6 gap-y-2">{baits.map(([bait, text]) => <label key={bait} className="flex items-center gap-3"><Check label={text} checked={options.baits.includes(bait)} onChange={on => change({ baits: baits.map(([item]) => item).filter(item => item === bait ? on : options.baits.includes(item)) })} />{text}</label>)}</div>
        {options.own.map((own, place) => <div key={place} className="flex flex-wrap items-center gap-2"><span title={own.file} className="w-56 truncate font-mono text-small">{own.file.split('\\').pop()}</span><input type="text" aria-label={`Folder for ${own.file.split('\\').pop()}`} value={own.to} spellCheck={false} placeholder="Next to the file" list="folders" onChange={event => change({ own: options.own.map((item, at) => at === place ? { ...item, to: event.target.value } : item) })} className={`${mono} w-64`} /><IconButton icon={X} label={`Remove ${own.file.split('\\').pop()}`} onClick={() => change({ own: options.own.filter((_, at) => at !== place) })} /></div>)}
        <datalist id="folders">{['Documents', 'Desktop', 'Downloads', 'Pictures'].map(name => <option key={name} value={name} />)}</datalist>
        <Button icon={Plus} onClick={() => void api.pick_files().then(files => change({ own: [...options.own, ...files.map(file => ({ file, to: 'Documents' }))] }), onError)}>Add files…</Button>
</>;

export function MachineFields({ options, change, there }: Changes & { there: Sandboxes }) {
  const machines = there.machines.filter(machine => machine.isReady);
  return <>
        {machines.length > 1 && <Row text="Machine"><select aria-label="Machine" value={options.machine} onChange={event => change({ machine: event.target.value })} className={field}><option value="">First free one</option>{machines.map(machine => <option key={machine.id} value={machine.id}>{machine.windows}, {machine.folder}</option>)}</select></Row>}
        <Row text="Region"><select aria-label="Region" value={options.region} onChange={event => change({ region: event.target.value })} className={field}>{regions.map(([region, text]) => <option key={region} value={region}>{text}</option>)}</select></Row>
        <Row text="Date"><input type="date" aria-label="Date" value={options.date === null ? '' : dayOf(options.date)} min="2000-01-01" max="2090-12-31" onChange={event => { const time = Date.parse(`${event.target.value}T12:00:00Z`); change({ date: Number.isNaN(time) ? null : time / 1000 }); }} className={`${field} num`} /></Row>
  </>;
}

/** Everything about a run. `isConfig`: only what may be written down.
 * `network`: the one that is possible, whatever was chosen. */
export function Choices({ options, change, there, network, isLink, isConfig = false, onError }: { isConfig?: boolean; options: Options; change: (part: Partial<Options>) => void; there: Sandboxes; network: Options['network']; isLink: boolean; onError: (problem: unknown) => void }) {
  const { traffic } = options, isOnline = network !== 'off';
  const said = [traffic.speed > 0 && `${traffic.speed} kbit/s`, traffic.delay > 0 && `${traffic.delay} ms`, traffic.loss > 0 && `${traffic.loss}% lost`, traffic.block.length > 0 && (traffic.only ? `Only ${traffic.block.length} allowed` : `${traffic.block.length} blocked`), traffic.servers.length > 0 && count(traffic.servers.length, 'server'), traffic.proxy && network === 'real' && 'Proxy'].filter(Boolean).join(', ');
  const machines = there.machines.filter(machine => machine.isReady);
  return (
    <div className="space-y-5">
      <Row text="Network"><Choice label="Network" value={network} onChange={value => change({ network: value })} options={there.networks.map(value => ({ value, text: { off: 'Off', simulated: 'Simulated', real: 'Real' }[value] }))} />{network === 'real' && <span className="text-warn">{isLink ? 'The link is really opened.' : 'The file can reach the internet.'}</span>}</Row>
      <Times options={options} change={change} />
      {!isConfig && (!isLink || options.fetches) && <Row text="Arguments"><input type="text" aria-label="Arguments" value={options.words} spellCheck={false} onChange={event => change({ words: event.target.value })} className={`${mono} w-80`} /></Row>}
      <Row text=""><span className="flex flex-wrap gap-x-6 gap-y-2"><label className="flex items-center gap-3"><Check label="Click through installers" checked={options.clicks} onChange={clicks => change({ clicks })} />Click through installers</label>
        {isOnline && <label className="flex items-center gap-3"><Check label="Decrypt HTTPS" checked={options.opensHttps} onChange={opensHttps => change({ opensHttps })} />Decrypt HTTPS</label>}</span></Row>
      <div className="space-y-2">
        {isOnline && <Group title="Traffic" about={said || 'As usual'}>
          <TrafficFields isConfig={isConfig} options={options} change={change} network={network} onError={onError} />
        </Group>}
        <Group title="Planted files" about={[options.baits.length > 0 && baits.filter(([bait]) => options.baits.includes(bait)).map(([, text]) => text).join(', '), options.own.length > 0 && count(options.own.length, 'own file')].filter(Boolean).join(', ') || 'None'}>
          <PlantedFields options={options} change={change} onError={onError} />
        </Group>
        <Group title="Machine" about={[machines.length > 1 && (machines.find(machine => machine.id === options.machine) ?? machines[0])?.windows, regions.find(([region]) => region === options.region && region)?.[1], options.date !== null && dayOf(options.date)].filter(Boolean).join(', ') || 'As it is'}>
          <MachineFields options={options} change={change} there={there} />
        </Group>
      </div>
    </div>
  );
}

const lines = (text: string): string[] => text.split(/[\n,]+/).map(line => line.trim()).filter(Boolean);
export const dayOf = (seconds: number): string => new Date(seconds * 1000).toISOString().slice(0, 10);

function Served({ server, onChange, onRemove, onError }: { server: Server; onChange: (part: Partial<Server>) => void; onRemove: () => void; onError: (problem: unknown) => void }) {
  const isRaw = server.status === 0;
  return (
    <div role="group" aria-label={`Server ${server.address}`} className="max-w-xl space-y-2 rounded-lg border border-line p-3">
      <div className="flex flex-wrap items-center gap-2"><input type="text" aria-label="Address" value={server.address} spellCheck={false} placeholder="*.example.com or 1.2.3.4:8080" onChange={event => onChange({ address: event.target.value })} className={`${mono} min-w-48 flex-1`} />
        <Choice label="Talks" value={isRaw ? 'raw' : 'http'} onChange={value => onChange({ status: value === 'raw' ? 0 : 200 })} options={[{ value: 'http', text: 'HTTP' }, { value: 'raw', text: 'Plain TCP' }]} /><IconButton icon={X} label="Remove server" onClick={onRemove} /></div>
      {!isRaw && <div className="flex flex-wrap items-center gap-2"><input type="text" aria-label="Path" value={server.path} spellCheck={false} placeholder="/path/* or all" onChange={event => onChange({ path: event.target.value })} className={`${mono} min-w-32 flex-1`} /><input type="number" aria-label="Status" min={100} max={599} value={server.status} onChange={event => onChange({ status: Math.min(599, Math.max(1, Number(event.target.value) || 200)) })} className={`${field} num w-20`} /><input type="text" aria-label="Type" value={server.kind} spellCheck={false} onChange={event => onChange({ kind: event.target.value })} className={`${mono} w-36`} /></div>}
      {server.file ? <div className="flex items-center gap-2"><span title={server.file} className="min-w-0 flex-1 truncate font-mono text-small">{server.file.split('\\').pop()}</span><IconButton icon={X} label="Use text instead" onClick={() => onChange({ file: '' })} /></div>
        : <div className="flex items-start gap-2"><textarea aria-label="Answer" rows={2} value={server.text} spellCheck={false} onChange={event => onChange({ text: event.target.value })} className={`${mono} h-auto flex-1 resize-y py-1.5 select-text`} /><Button onClick={() => void api.pick_files().then(([file]) => { if (file) onChange({ file }); }, onError)}>File…</Button></div>}
    </div>
  );
}
