import type { ReactNode } from 'react';
import type { Column } from './Table';
import type { Export } from './types/Export';
import type { Function as Own } from './types/Function';
import type { Import } from './types/Import';
import type { Pair } from './types/Pair';
import type { Resource } from './types/Resource';
import type { Section } from './types/Section';
import type { Text } from './types/Text';
import type { Bundle } from './types/Bundle';
import type { Difference } from './types/Difference';
import type { Hit } from './types/Hit';
import type { Listed } from './types/Listed';
import type { Contact } from './types/Contact';
import type { Dropped } from './types/Dropped';
import type { Clue } from './types/Clue';
import type { Trace } from './types/Trace';
import type { Touched } from './types/Touched';
import type { Request } from './types/Request';
import type { Entry } from './types/Entry';
import type { Fact } from './types/Fact';
import type { FileUse } from './types/FileUse';
import type { Installed } from './types/Installed';
import type { Item } from './types/Item';
import type { KeyUse } from './types/KeyUse';
import type { Line } from './types/Line';
import type { Location } from './types/Location';
import type { Action } from './types/Action';
import type { Origin } from './types/Origin';
import type { Participant } from './types/Participant';
import type { Held } from './types/Held';
import type { Word } from './types/Word';
import type { Finding } from './types/Finding';
import type { Rule } from './types/Rule';
import type { Technique } from './types/Technique';
import type { Tried } from './types/Tried';
import { AppIcon, kinds, Level } from './ui';
import { choiceName, clock, exact, fullPath, hex, isLeft, moment, size } from './words';

/** The end of a path tells more than its start. */
export const Path = ({ text }: { text: string }) => <span title={text} dir="rtl" className="copy block truncate text-left font-mono text-small"><bdi>{text}</bdi></span>;
const Plain = ({ text }: { text: string | null }) => <span title={text ?? ''} className="copy">{text}</span>;
const Mono = ({ text, isPlain = false }: { text: string; isPlain?: boolean }) => <span title={text} className={`copy font-mono text-small ${isPlain ? '' : 'text-quiet'}`}>{text}</span>;
/** 8 is as even as it gets: packed or encrypted. */
const Evenness = ({ value }: { value: number }) => <span className="flex items-center justify-end gap-2"><span aria-hidden className="h-1.5 w-16 rounded-full bg-line"><span className="block h-full rounded-full bg-accent" style={{ width: `${value / 8 * 100}%` }} /></span><span className={`w-8 ${value > 7.2 ? 'text-warn' : ''}`}>{value.toFixed(2)}</span></span>;
const amount = (bytes: number): string => bytes > 0 ? size(bytes) : '';
const end = (path: string): string => /[^\\/]\.(\w{1,10})$/.exec(path)?.[1]?.toLowerCase() ?? '';
const quiet = (text: ReactNode) => <span className="text-small text-quiet">{text}</span>;
const acts = ({ isNew, isDeleted }: { isNew: boolean; isDeleted: boolean }, isChanged: boolean, isRead: boolean): string => [isNew && 'New', isChanged && 'Changed', isDeleted && 'Deleted', isRead && !isNew && !isChanged && !isDeleted && 'Read'].filter(Boolean).join(', ');

export const mentions = (id: 'url' | 'address' | 'path'): Column<string>[] => [
  { id, width: 420, cell: text => <Path text={text} /> },
  ...(id === 'url' ? [{ id: 'host', width: 240, cell: (url: string) => quiet(url.split('://')[1]?.split(/[/:?]/)[0]) }] : id === 'path' ? [{ id: 'type', width: 90, cell: (path: string) => quiet(end(path)) }] : []),
];
export const keys: Column<string>[] = [{ id: 'path', width: 420, cell: text => <Path text={text} /> }, { id: 'root', width: 130, cell: text => quiet(text.split('\\')[0]) }];
export const contents: Column<Entry>[] = [
  { id: 'path', width: 380, cell: entry => <span style={{ paddingLeft: Math.min(6, entry.at.length - 1) * 16 }} className={`flex ${entry.gap === null ? '' : 'text-quiet'}`}><Path text={entry.name} /></span> }, { id: 'format', width: 210, cell: entry => entry.gap === null ? quiet(<Plain text={entry.kind} />) : <span title={entry.gap} className="text-small text-warn">{entry.gap}</span> }, { id: 'size', width: 90, isNumber: true, cell: entry => size(entry.size) }, { id: 'sha256', width: 150, cell: entry => <Mono text={entry.sha256} /> },
];
export const sections: Column<Section>[] = [
  { id: 'name', width: 140, cell: section => <span className="font-mono">{section.name}</span> }, { id: 'evenness', width: 170, isNumber: true, cell: section => <Evenness value={section.evenness} /> }, { id: 'rights', width: 150, cell: section => <span className={section.write && section.run ? 'text-warn' : ''}>{[section.read && 'Read', section.write && 'Write', section.run && 'Run'].filter(Boolean).join(', ')}</span> },
  { id: 'size', width: 90, isNumber: true, cell: section => size(section.size) }, { id: 'stored', width: 90, isNumber: true, cell: section => size(section.stored) }, { id: 'address', width: 130, cell: section => <Mono text={hex(section.address)} /> },
];
export const imports: Column<Import>[] = [{ id: 'name', width: 320, cell: own => <Mono text={own.name} isPlain /> }, { id: 'library', width: 260, cell: own => quiet(<Plain text={own.library} />) }, { id: 'loaded', width: 110, cell: own => own.isLate ? 'When used' : quiet('At start') }, { id: 'address', width: 130, cell: own => <Mono text={hex(own.address)} /> }];
export const exports: Column<Export>[] = [{ id: 'name', width: 320, cell: own => <Mono text={own.name} isPlain /> }, { id: 'number', width: 80, isNumber: true, cell: own => own.number }, { id: 'address', width: 130, cell: own => <Mono text={hex(own.address)} /> }, { id: 'other', width: 260, cell: own => <Mono text={own.other ?? ''} /> }];
export const resources: Column<Resource>[] = [
  { id: 'name', width: 200, cell: own => <Plain text={own.name} /> }, { id: 'kind', width: 150, cell: own => own.kind }, { id: 'format', width: 200, cell: own => quiet(<Plain text={own.content} />) }, { id: 'size', width: 90, isNumber: true, cell: own => size(own.size) }, { id: 'evenness', width: 170, isNumber: true, cell: own => <Evenness value={own.evenness} /> }, { id: 'language', width: 90, cell: own => quiet(own.language || '') },
];
export const texts: Column<Text>[] = [{ id: 'text', width: 520, cell: own => <Mono text={own.value} isPlain /> }, { id: 'offset', width: 100, cell: own => <Mono text={hex(own.place)} /> }, { id: 'letters', width: 100, cell: own => quiet(own.isWide ? 'UTF-16' : 'UTF-8') }, { id: 'length', width: 80, isNumber: true, cell: own => own.value.length.toLocaleString() }];
export const rows: Column<string>[] = [{ id: 'text', width: 900, cell: own => <span title={own} className="copy font-mono text-small whitespace-pre">{own}</span> }];
export const functions: Column<Own>[] = [
  { id: 'name', width: 300, cell: own => <Mono text={own.name} isPlain /> }, { id: 'size', width: 80, isNumber: true, cell: own => own.size.toLocaleString() }, { id: 'blocks', width: 80, isNumber: true, cell: own => own.blocks.toLocaleString() }, { id: 'callers', width: 80, isNumber: true, cell: own => own.callers.toLocaleString() },
  { id: 'uses', width: 300, cell: own => <Mono text={own.uses.join(', ')} /> }, { id: 'address', width: 130, cell: own => <Mono text={hex(own.address)} /> },
];
export const alike: Column<Pair>[] = [{ id: 'name', width: 300, cell: pair => <Mono text={pair.one.name} isPlain /> }, { id: 'other', width: 300, cell: pair => <Mono text={pair.other.name} isPlain /> }, { id: 'alike', width: 80, isNumber: true, cell: pair => `${pair.alike}%` }, { id: 'size', width: 80, isNumber: true, cell: pair => pair.one.size.toLocaleString() }, { id: 'address', width: 130, cell: pair => <Mono text={hex(pair.one.address)} /> }];
export const installs: Column<Fact>[] = [{ id: 'name', width: 420, cell: fact => <Path text={fact.value} /> }, { id: 'type', width: 140, cell: fact => fact.name }];

export const lines: Column<Line>[] = [
  { id: 'name', width: 400, cell: line => <Path text={line.name} /> }, { id: 'action', width: 120, cell: line => choiceName(line.what) }, { id: 'process', width: 160, cell: line => quiet(line.process) }, { id: 'time', width: 80, isNumber: true, cell: line => clock(line.at) },
];
/** `time` in microseconds since the start. */
export interface Step { time: number; process: string; id: number; thread: number; kind: string; action: Action; target: string; note: string; size: number; isOk: boolean; source: Origin }
export const steps: Column<Step>[] = [
  { id: 'time', width: 90, cell: step => <span className="num text-small text-quiet">{exact(step.time)}</span> }, { id: 'process', width: 150, cell: step => quiet(step.process && <span title={`${step.process} ${step.id || ''}`}>{step.process} {step.id || ''}</span>) },
  { id: 'action', width: 140, cell: step => choiceName(step.action) }, { id: 'target', width: 380, cell: step => <Path text={step.target} /> }, { id: 'note', width: 200, cell: step => quiet(<Plain text={step.note} />) },
  { id: 'size', width: 80, isNumber: true, cell: step => amount(step.size) }, { id: 'result', width: 80, cell: step => step.isOk ? '' : <span className="text-warn">Failed</span> }, { id: 'source', width: 100, cell: step => quiet(choiceName(step.source)) },
];
export const participants: Column<Participant>[] = [
  { id: 'path', width: 380, cell: process => <span className="flex items-center gap-2"><AppIcon path={process.path} className="size-5" /><Path text={process.path || process.name} /></span> }, { id: 'id', width: 80, cell: process => <span className="num text-small text-quiet">{process.id || ''}</span> },
  { id: 'depth', width: 130, cell: ({ depth }) => typeof depth === 'string' ? choiceName(depth) : <span className="text-warn">From outside</span> }, { id: 'reason', width: 240, cell: ({ depth, unwatched }) => quiet(<Plain text={[typeof depth === 'string' ? '' : depth.outside, unwatched.length ? `Not watched: ${unwatched.join(', ')}` : ''].filter(Boolean).join('; ')} />) },
  { id: 'exit', width: 110, cell: process => <span className={`num text-small ${process.exit ? 'text-warn' : 'text-quiet'}`}>{process.exit === null ? 'Running' : process.exit > 0xffff ? `0x${process.exit.toString(16)}` : process.exit}</span> },
];
const hold = (held: Held): string => held.kind === 'changed' ? 'Changed file' : choiceName(held.kind);
export const held: Column<Held>[] = [
  { id: 'kind', width: 150, cell: held => <span className="font-medium">{hold(held)}</span> }, { id: 'process', width: 170, cell: held => quiet(<Plain text={held.process} />) }, { id: 'address', width: 150, cell: held => <Mono text={held.address} /> },
  { id: 'size', width: 90, isNumber: true, cell: held => size(held.size) }, { id: 'evenness', width: 80, isNumber: true, cell: held => held.evenness.toFixed(2) }, { id: 'rights', width: 90, cell: held => held.canWrite ? 'Writable' : quiet('Fixed') },
  { id: 'rule', width: 160, cell: held => <Plain text={held.rules.join(', ')} /> }, { id: 'source', width: 260, cell: held => <Path text={held.source} /> }, { id: 'time', width: 80, isNumber: true, cell: held => clock(held.time / 1e6) },
];
export const found: Column<Word>[] = [{ id: 'text', width: 480, cell: word => <Path text={word.text} /> }, { id: 'kind', width: 110, cell: word => choiceName(word.kind) }, { id: 'process', width: 180, cell: word => quiet(<Plain text={word.process} />) }];
const Techniques = ({ all }: { all: Technique[] }) => <span title={all.map(({ id, name, tactic }) => `${id} ${name}${tactic && ` (${tactic})`}`).join('\n')} className="font-mono text-small text-quiet">{all.map(technique => technique.id).join(', ')}</span>;
export const findings: Column<Finding>[] = [
  { id: 'title', width: 320, cell: finding => <span title={finding.description} className="font-medium">{finding.title}</span> }, { id: 'level', width: 110, cell: finding => <Level level={finding.level} /> }, { id: 'technique', width: 150, cell: finding => <Techniques all={finding.techniques} /> },
  { id: 'process', width: 150, cell: finding => quiet(<Plain text={finding.processes.join(', ')} />) }, { id: 'target', width: 260, cell: finding => <Path text={finding.targets[0] ?? ''} /> }, { id: 'count', width: 80, isNumber: true, cell: finding => finding.count.toLocaleString() }, { id: 'source', width: 90, cell: finding => quiet(choiceName(finding.source)) },
];
export const tried: Column<Tried>[] = [
  { ...findings[0]!, cell: row => findings[0]!.cell(row.finding) }, { id: 'recording', width: 200, cell: row => <Plain text={row.name} /> }, { id: 'score', width: 70, isNumber: true, cell: row => row.score }, ...findings.filter(column => column.id !== 'title').map(column => ({ ...column, cell: (row: Tried) => column.cell(row.finding) })),
];
export const rules: Column<Rule>[] = [
  { id: 'title', width: 320, cell: rule => <span title={rule.description} className={`font-medium ${rule.isOn ? '' : 'text-quiet'}`}>{rule.title}</span> }, { id: 'level', width: 110, cell: rule => <Level level={rule.level} /> }, { id: 'technique', width: 150, cell: rule => <Techniques all={rule.techniques} /> },
  { id: 'source', width: 90, cell: rule => quiet(choiceName(rule.source)) }, { id: 'state', width: 180, cell: rule => rule.problem ? <span title={rule.problem} className="text-warn">{rule.problem}</span> : rule.missing.length ? <span title={`Not known here: ${rule.missing.join(', ')}`} className="text-warn">Partly</span> : rule.isOn ? 'On' : quiet('Off') },
  { id: 'file', width: 180, cell: rule => quiet(<Plain text={rule.file} />) },
];
const risk = (score: number): 'info' | 'low' | 'medium' | 'high' => score >= 7 ? 'high' : score >= 4 ? 'medium' : score > 0 ? 'low' : 'info';
const stateOf = (item: Listed): string => item.stage === 'started' ? 'recording' : item.summary?.lost || item.sandbox?.gaps.length ? 'incomplete' : 'finished';
export const past: Column<Listed>[] = [
  { id: 'name', width: 240, cell: item => <span title={item.name} className="font-medium">{item.name || 'Unnamed'}</span> }, { id: 'state', width: 100, cell: item => { const state = stateOf(item); return <span title={item.sandbox?.gaps.join('\n')} className={state === 'finished' ? 'text-small text-quiet' : state === 'incomplete' ? 'text-warn' : ''}>{choiceName(state)}</span>; } },
  { id: 'kind', width: 90, cell: item => quiet(choiceName(item.sandbox ? 'sandbox' : item.plan?.sort === 'game' || item.plan?.sort === 'script' ? item.plan.sort : item.isWatch || item.plan?.sort === 'app' ? 'watch' : item.isByHand ? 'app' : 'install')) }, { id: 'score', width: 90, isNumber: true, cell: item => item.summary?.score == null ? '' : <Level level={risk(item.summary.score)} text={String(item.summary.score)} /> }, { id: 'findings', width: 80, isNumber: true, cell: item => item.summary?.findings || '' },
  { id: 'tag', width: 180, cell: item => { const all = [...new Set([...item.summary?.families ?? [], ...item.tags, ...item.summary?.labels ?? []])]; return <span title={all.join(', ')}>{all.map(tag => <span key={tag} className={`mr-1 rounded border border-line px-1.5 text-small ${item.summary?.families.includes(tag) ? 'font-semibold text-warn' : ''}`}>{tag}</span>)}</span>; } }, { id: 'started', width: 170, isNumber: true, cell: item => quiet(moment(item.started)) },
  { id: 'seconds', width: 80, isNumber: true, cell: item => item.summary?.seconds ? clock(item.summary.seconds) : '' }, { id: 'steps', width: 90, isNumber: true, cell: item => item.summary?.steps ? item.summary.steps.toLocaleString() : '' }, { id: 'size', width: 80, isNumber: true, cell: item => amount(item.summary?.size ?? 0) }, { id: 'note', width: 200, cell: item => quiet(<Plain text={item.note} />) },
];
export const hits: Column<Hit>[] = [
  { id: 'recording', width: 170, cell: hit => <Plain text={hit.name} /> }, { id: 'time', width: 90, isNumber: true, cell: hit => exact(hit.time) }, { id: 'process', width: 150, cell: hit => quiet(<Plain text={hit.process} />) }, { id: 'action', width: 130, cell: hit => choiceName(hit.action) },
  { id: 'target', width: 380, cell: hit => <Path text={hit.target} /> }, { id: 'note', width: 180, cell: hit => quiet(<Plain text={hit.note} />) }, { id: 'size', width: 80, isNumber: true, cell: hit => amount(hit.size) },
];
export const bundles: Column<Bundle>[] = [
  { id: 'name', width: 420, cell: bundle => <Path text={choiceName(bundle.name)} /> }, { id: 'steps', width: 100, isNumber: true, cell: bundle => bundle.steps.toLocaleString() }, { id: 'targets', width: 100, isNumber: true, cell: bundle => bundle.targets.toLocaleString() }, { id: 'size', width: 90, isNumber: true, cell: bundle => amount(bundle.size) }, { id: 'recordings', width: 110, isNumber: true, cell: bundle => <span title={bundle.recordings.join('\n')}>{bundle.recordings.length}</span> },
];
export const differences: Column<Difference>[] = [
  { id: 'target', width: 420, cell: row => row.action ? <Path text={row.target} /> : <span className="font-medium">{row.target}</span> }, { id: 'kind', width: 100, cell: row => quiet(choiceName(row.kind)) }, { id: 'action', width: 140, cell: row => row.action && choiceName(row.action) }, { id: 'process', width: 160, cell: row => quiet(<Plain text={row.process} />) },
  { id: 'left', width: 80, isNumber: true, cell: row => row.left.toLocaleString() }, { id: 'right', width: 80, isNumber: true, cell: row => row.right.toLocaleString() },
];
export const usedFiles: Column<FileUse>[] = [
  { id: 'path', width: 400, cell: file => <Path text={file.path} /> }, { id: 'action', width: 130, cell: file => acts(file, file.written > 0, file.read > 0) }, { id: 'place', width: 110, cell: file => quiet(file.place && choiceName(file.place)) },
  { id: 'written', width: 90, isNumber: true, cell: file => amount(file.written) }, { id: 'read', width: 90, isNumber: true, cell: file => amount(file.read) },
];
export const usedKeys: Column<KeyUse>[] = [
  { id: 'path', width: 400, cell: key => <Path text={key.path} /> }, { id: 'action', width: 130, cell: key => acts(key, key.changed.length > 0, key.reads > 0) }, { id: 'values', width: 200, cell: key => <Plain text={key.changed.join(', ')} /> },
  { id: 'reads', width: 80, isNumber: true, cell: key => key.reads > 0 ? key.reads.toLocaleString() : '' },
];
export const contacts: Column<Contact>[] = [
  { id: 'host', width: 260, cell: contact => contact.host ? <Plain text={contact.host} /> : quiet('No name') }, { id: 'address', width: 220, cell: contact => <span className="copy font-mono text-small" title={contact.address}>{contact.address}</span> },
  { id: 'port', width: 80, cell: contact => quiet(contact.port) }, { id: 'protocol', width: 90, cell: contact => quiet(contact.protocol) }, { id: 'sent', width: 90, isNumber: true, cell: contact => size(contact.sent) }, { id: 'received', width: 100, isNumber: true, cell: contact => size(contact.received) },
];
export const programs: Column<string>[] = [{ id: 'path', width: 420, cell: path => <span className="flex items-center gap-2"><AppIcon path={path} className="size-5" /><Path text={path} /></span> }];

const Kind = ({ kind }: { kind: keyof typeof kinds }) => { const Icon = kinds[kind]; return <Icon aria-hidden className="size-4 shrink-0 text-quiet" strokeWidth={1.75} />; };
export const changes: Column<Item>[] = [
  { id: 'path', width: 420, cell: item => <span className={`flex items-center gap-2 ${isLeft(item) ? '' : 'text-quiet'}`}><Kind kind={item.kind} /><Path text={fullPath(item)} /></span> },
  { id: 'kind', width: 90, cell: item => quiet(choiceName(item.kind)) },
  { id: 'state', width: 110, cell: item => <span title={item.refused ?? ''}>{item.isBack ? 'Reverted' : !item.isStillThere ? quiet('Gone') : item.what === 'changed' ? 'Changed' : item.refused && item.certainty ? quiet(item.refused.replace(/^.* only shown$/, 'Only shown')) : 'Here'}</span> },
  { id: 'files', width: 80, isNumber: true, cell: item => item.contents > 0 ? item.contents.toLocaleString() : '' }, { id: 'size', width: 90, isNumber: true, cell: item => amount(item.bytes) },
];
/** The same for the sandbox, where nothing is looked for again. */
export const made: Column<Item>[] = [{ id: 'path', width: 420, cell: item => <span className="flex items-center gap-2"><Kind kind={item.kind} /><Path text={fullPath(item)} /></span> }, changes[1]!, { id: 'action', width: 90, cell: item => ({ added: 'New', changed: 'Changed', removed: 'Deleted' })[item.what] }, { id: 'owner', width: 110, cell: item => quiet(item.owner === 'program' ? 'Program' : choiceName(item.owner)) }, ...changes.slice(3)];
export const dropped: Column<Dropped>[] = [{ id: 'path', width: 460, cell: file => <Path text={file.path} /> }, { id: 'type', width: 80, cell: file => quiet(end(file.path)) }, { id: 'size', width: 90, isNumber: true, cell: file => size(file.size) }, { id: 'state', width: 120, cell: file => file.isKept ? '' : quiet('Not kept') }];
export const clues: Column<Clue>[] = [{ id: 'kind', width: 130, cell: clue => <span className="font-medium">{choiceName(clue.kind)}</span> }, { id: 'text', width: 520, cell: clue => <Mono text={clue.value} isPlain /> }, { id: 'note', width: 180, cell: clue => quiet(<Plain text={clue.note} />) }];
export const traces: Column<Trace>[] = [...clues as unknown as Column<Trace>[], { id: 'source', width: 320, cell: trace => <Path text={trace.from.join(', ')} /> }];
export const baits: Column<Touched>[] = [
  { id: 'path', width: 420, cell: bait => <Path text={bait.path} /> }, { id: 'action', width: 180, cell: bait => bait.acts.length ? <span className={bait.acts.some(act => act !== 'opened') ? 'text-warn' : ''}>{bait.acts.map(choiceName).join(', ')}</span> : quiet('Untouched') }, { id: 'process', width: 240, cell: bait => <Plain text={bait.by.join(', ')} /> }, { id: 'kind', width: 130, cell: bait => quiet(choiceName(bait.kind)) },
];
export const requests: Column<Request>[] = [
  { id: 'time', width: 80, isNumber: true, cell: request => exact(request.time) }, { id: 'protocol', width: 80, cell: request => request.protocol.toUpperCase() }, { id: 'host', width: 220, cell: request => <Plain text={request.host || request.address} /> }, { id: 'port', width: 60, isNumber: true, cell: request => quiet(request.port) },
  { id: 'method', width: 80, cell: request => quiet(request.method) }, { id: 'url', width: 340, cell: request => <Mono text={request.url} isPlain /> }, { id: 'status', width: 70, isNumber: true, cell: request => request.status }, { id: 'sent', width: 80, isNumber: true, cell: request => amount(request.sent) }, { id: 'received', width: 90, isNumber: true, cell: request => amount(request.received) },
  { id: 'format', width: 120, cell: request => quiet(<Plain text={request.kind} />) }, { id: 'agent', width: 200, cell: request => quiet(<Plain text={request.agent} />) }, { id: 'fingerprint', width: 150, cell: request => <Mono text={request.fingerprint} /> }, { id: 'note', width: 220, cell: request => <Plain text={request.note} /> },
];
const match = (certainty: Location['certainty'] | null) => certainty && <span className={certainty === 'named' || certainty === 'recorded' ? '' : 'text-warn'}>{choiceName(certainty)}</span>;
/** The same for something that was searched for and not recorded. */
export const searched: Column<Item>[] = [{ ...changes[0]!, width: 360 }, { id: 'role', width: 150, cell: item => quiet(item.role) }, { id: 'certainty', width: 110, cell: item => match(item.certainty) }, { ...changes[2]!, width: 120 }, ...changes.slice(3)];
export const places: Column<Location>[] = [
  { id: 'path', width: 420, cell: place => <span className="flex items-center gap-2"><Kind kind={place.kind} /><Path text={fullPath(place)} /></span> },
  { id: 'role', width: 150, cell: place => quiet(place.role) }, { id: 'certainty', width: 110, cell: place => match(place.certainty) },
  { id: 'files', width: 80, isNumber: true, cell: place => place.files > 0 ? place.files.toLocaleString() : '' }, { id: 'size', width: 90, isNumber: true, cell: place => amount(place.bytes) },
];
export const apps: Column<Installed>[] = [
  { id: 'name', width: 300, cell: app => <span className="flex items-center gap-2"><AppIcon path={app.icon} className="size-5" /><span className="truncate font-medium" title={app.name}>{app.name}</span></span> },
  { id: 'maker', width: 200, cell: app => quiet(app.maker) }, { id: 'version', width: 120, cell: app => quiet(app.version) }, { id: 'source', width: 90, cell: app => quiet(app.isStore ? 'Store' : 'Desktop') }, { id: 'size', width: 90, isNumber: true, cell: app => amount(app.bytes ?? 0) },
];
