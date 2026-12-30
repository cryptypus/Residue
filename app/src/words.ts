import type { By } from './types/By';
import type { Item } from './types/Item';

export const count = (number: number, one: string, many = `${one}s`): string => `${number.toLocaleString()} ${number === 1 ? one : many}`;

export function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes / 1000, unit = 0;
  while (value >= 999.5 && unit < units.length - 1) { value /= 1000; unit++; }
  return `${value.toLocaleString(undefined, { maximumFractionDigits: value < 10 ? 1 : 0 })} ${units[unit]}`;
}

const time = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
const day = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'long' });
export function moment(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  return `${date.toDateString() === now.toDateString() ? 'Today' : day.format(date)}, ${time.format(date)}`;
}

/** The last part, and where it is. */
export function parts({ path, value }: Pick<Item, 'path' | 'value'>): { name: string; place: string } {
  if (value !== null) return { name: value || '(Default)', place: path };
  const cut = path.lastIndexOf('\\');
  return { name: path.slice(cut + 1), place: path.slice(0, cut) };
}

export const clock = (seconds: number): string => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;

/** Microseconds since the start. */
export const exact = (time: number): string => `${Math.floor(time / 60e6)}:${(time % 60e6 / 1e6).toFixed(3).padStart(6, '0')}`;
export const took = (time: number): string => time < 1000 ? `${time} µs` : `${(time / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} ms`;

export const hex = (number: number): string => `0x${number.toString(16)}`;

/** All of it: the key or file, the value in it, and the part of that value that is meant. */
export const fullPath = ({ path, value, entry }: Pick<Item, 'path' | 'value' | 'entry'>): string => value === null ? path : `${path}\\${value || '(Default)'}${entry === null ? '' : `: ${entry}`}`;
/** Places that everybody on this PC shares. Changing them needs administrator rights. */
export const isForAll = ({ path }: Pick<Item, 'path'>): boolean => /^HKLM\\|^.:\\(Program Files( \(x86\))?|ProgramData|Users\\Public)(\\|$)/i.test(path);

/** What still says "this program is installed". */
export const isUninstallEntry = ({ kind, path }: Pick<Item, 'kind' | 'path'>): boolean => kind === 'key' && /\\CurrentVersion\\Uninstall\\[^\\]+$/i.test(path);

export const textOf = (error: unknown): string => error instanceof Error ? error.message : String(error);

/** Something new can be removed, something changed can be set back. */
export const canGo = (item: Item): boolean => item.canRevert || (item.isStillThere && item.refused === null);
export const isLeft = (item: Item): boolean => item.canRevert || (item.isStillThere && !item.isBack);

/** Names of fields and choices, as people say them. Anything else is shown as it is. */
export const fieldNames: Record<string, string> = {
  started: 'Started', seconds: 'Duration', steps: 'Steps', findings: 'Findings', tag: 'Tag', targets: 'Targets', recordings: 'Recordings', whose: 'Whose', left: 'Left', right: 'Right',
  url: 'URL', host: 'Host', type: 'Type', address: 'Address', path: 'Path', root: 'Root', size: 'Size', name: 'Name', time: 'Time', action: 'Action', process: 'Process', place: 'Place', written: 'Written', read: 'Read', values: 'Values', reads: 'Reads',
  port: 'Port', protocol: 'Protocol', sent: 'Sent', received: 'Received', owner: 'Whose', kind: 'Kind', state: 'State', files: 'Files', maker: 'Maker', version: 'Version', source: 'Source', folder: 'Folder', role: 'Role', certainty: 'Match',
  target: 'Target', note: 'Details', thread: 'Thread', result: 'Result', id: 'ID', depth: 'Watched', reason: 'Reason', exit: 'Exit code', title: 'Title', level: 'Level', technique: 'Technique', tactic: 'Tactic', count: 'Steps', file: 'File', recording: 'Recording', score: 'Risk',
  method: 'Method', status: 'Answer', agent: 'Program', fingerprint: 'JA3', malware: 'Malware', family: 'Kind', format: 'Format', layer: 'Layer', sha256: 'SHA-256', stored: 'In file', evenness: 'Entropy', rights: 'Rights', library: 'Library', loaded: 'Loaded', number: 'Number', other: 'Other', language: 'Language', offset: 'Offset', text: 'Text', letters: 'Encoding', length: 'Length', blocks: 'Blocks', ways: 'Paths', callers: 'Callers', uses: 'Uses', alike: 'Alike', rule: 'YARA rule',
};
export const choiceNames: Record<string, string> = {
  finished: 'Finished', incomplete: 'Incomplete', recording: 'Recording', sandbox: 'Sandbox', watch: 'Watched', install: 'Installed', game: 'Game', finding: 'Finding', left: 'Left', right: 'Right', both: 'Both',
  changedValue: 'Set value', contacted: 'Contacted', startedProgram: 'Started',
  openedFile: 'Opened', createdFile: 'New file', readFile: 'Read', wroteFile: 'Wrote', deletedFile: 'Deleted', renamedFile: 'Renamed', linkedFile: 'Linked', createdPipe: 'New pipe',
  openedKey: 'Opened key', createdKey: 'New key', readValue: 'Read value', setValue: 'Set value', deletedValue: 'Deleted value', deletedKey: 'Deleted key', renamedKey: 'Renamed key', lookedUp: 'Looked up',
  connected: 'Connected', accepted: 'Accepted', listened: 'Listened', sent: 'Sent', received: 'Received', openedAddress: 'Opened address', startedProcess: 'Started', preparedProcess: 'Prepared',
  openedProcess: 'Opened process', stoppedProcess: 'Stopped process', ended: 'Crashed', startedThread: 'New thread', openedThread: 'Opened thread', pausedThread: 'Paused thread', queuedCall: 'Queued call', changedThread: 'Changed thread',
  code: 'Code', copy: 'Program, not laid out', hooks: 'Hooks of a tool', writable: 'Writable', fixed: 'Fixed', url: 'URL', address: 'Address', path: 'Path', madeRunnable: 'Made memory runnable', heldCode: 'Code only in memory', heldProgram: 'Program only in memory', changedCode: 'Changed its own code', loaded: 'Loaded', loadedDriver: 'Loaded driver', createdService: 'New service', openedService: 'Opened service', startedService: 'Started service', controlledService: 'Controlled service', changedService: 'Changed service',
  deletedService: 'Deleted service', usedTasks: 'Used tasks', createdTask: 'New task', changedTask: 'Changed task', deletedTask: 'Deleted task', usedObject: 'Used object', usedWmi: 'Used WMI', askedWmi: 'Asked WMI',
  openedClipboard: 'Opened clipboard', readClipboard: 'Read clipboard', wroteClipboard: 'Wrote clipboard', emptiedClipboard: 'Emptied clipboard', readScreen: 'Read screen', readWindow: 'Read window', watchedInput: 'Watches input', sentInput: 'Sent input',
  choseAlgorithm: 'Chose algorithm', encrypted: 'Encrypted', decrypted: 'Decrypted', signed: 'Signed', protectedData: 'Protected data', unprotectedData: 'Unprotected data', wroteMemory: 'Wrote into process', readMemory: 'Read from process',
  changedMemory: 'Changed memory in process', startedThreadThere: 'Started thread in process', queuedCallThere: 'Queued call in process', createdLock: 'New lock', files: 'Files', registry: 'Registry', network: 'Network', processes: 'Processes',
  threads: 'Threads', memory: 'Memory', modules: 'Modules', services: 'Services', tasks: 'Tasks', com: 'COM', wmi: 'WMI', clipboard: 'Clipboard',
  screen: 'Screen', input: 'Input', crypto: 'Crypto', injection: 'Injection', locks: 'Locks', app: 'App', snapshot: 'Comparison', ok: 'OK',
  failed: 'Failed', whole: 'From the start', joined: 'Joined later', outside: 'From outside',
  new: 'New', changed: 'Changed', deleted: 'Deleted', read: 'Read', own: 'Its own', windows: 'Windows', personal: 'Your files', temporary: 'Temporary', other: 'Other', public: 'Public', private: 'Private', thisPc: 'This PC',
  file: 'File', folder: 'Folder', key: 'Key', value: 'Value', program: 'Program', unsure: 'Unsure', background: 'Background', here: 'Here', gone: 'Gone', reverted: 'Reverted',
  recorded: 'Recorded', named: 'Certain', byName: 'Name fits', uninstaller: 'In uninstaller', shared: 'Shared', store: 'Store', desktop: 'Desktop',
  installer: 'Installer', script: 'Script', shortcut: 'Shortcut', archive: 'Archive', document: 'Document', picture: 'Picture', media: 'Media', text: 'Text', write: 'Write', run: 'Run', atStart: 'At start', late: 'When used', narrow: 'UTF-8', wide: 'UTF-16',
  info: 'Info', low: 'Low', medium: 'Medium', high: 'High', critical: 'Critical', residue: 'Built in', yours: 'Yours', sigma: 'Sigma', yara: 'YARA', on: 'On', off: 'Off', partly: 'Partly', broken: 'Broken',
  family: 'Malware', ransom: 'Ransom note', server: 'Server', wallet: 'Wallet', onion: 'Tor address', bot: 'Bot', paste: 'Paste', mail: 'Mail address', login: 'Login', opened: 'Opened', untouched: 'Untouched', documents: 'Documents', browsers: 'Browsers', wallets: 'Wallets', keys: 'Keys', accounts: 'Accounts', dns: 'DNS', http: 'HTTP', https: 'HTTPS', tls: 'TLS', tcp: 'TCP', udp: 'UDP', smtp: 'SMTP', ftp: 'FTP', kept: 'Kept', notKept: 'Not kept',
};
/** The same question without its groups, and only for one of them. */
export function narrowed(question: string, by: By, name: string): string {
  const start = /^(?:[^|"]|"[^"]*(?:"|$))*/.exec(question)![0].trim(), plain = name.replaceAll('"', '');
  const part = { folder: `path:"${plain}\\*"`, path: `path:"${plain}"`, name: `path:"*\\${plain}"`, type: `path:*.${plain}`, process: `process:"${plain}"`, action: `action:${plain}`, kind: `kind:${plain}`, host: `kind:network path:"${plain}"`, recording: `recording:"${plain}"` }[by];
  return `${start} ${part}`.trim();
}
/** What connects two processes. */
export const edgeNames = { started: 'Started', handed: 'Handed over', injected: 'Injected', file: 'File', pipe: 'Pipe' };
export const choiceName = (value: string): string => choiceNames[value] ?? value;
export function filterName({ field, value }: { field: string; value: string }): string {
  const range = field === 'time' ? value.split('-').map(Number) : null;
  return `${fieldNames[field] ?? field}: ${range ? `${clock(range[0]!)}–${clock(range[1] ?? range[0]!)}` : choiceName(value)}`;
}
