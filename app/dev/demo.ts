import type { Api, Seen } from '../src/api';
import type { Installed } from '../src/types/Installed';
import type { Item } from '../src/types/Item';
import type { Activity } from '../src/types/Activity';
import type { List } from '../src/types/List';
import type { Location } from '../src/types/Location';
import type { Step } from '../src/columns';
import type { Page } from '../src/types/Page';
import type { Participant } from '../src/types/Participant';
import type { Query } from '../src/types/Query';
import type { Recording } from '../src/types/Recording';
import type { Report } from '../src/types/Report';
import type { Running } from '../src/types/Running';
import type { Brief } from '../src/types/Brief';
import type { Bundle } from '../src/types/Bundle';
import type { Difference } from '../src/types/Difference';
import type { Hit } from '../src/types/Hit';
import type { Listed } from '../src/types/Listed';
import type { Edge } from '../src/types/Edge';
import type { Entry } from '../src/types/Entry';
import type { Function as Own } from '../src/types/Function';
import type { CodeRow } from '../src/types/CodeRow';
import type { Drawn } from '../src/types/Drawn';
import type { Only } from '../src/types/Only';
import type { Step as Instruction } from '../src/types/Step';
import type { Held } from '../src/types/Held';
import type { Word } from '../src/types/Word';
import type { Finding } from '../src/types/Finding';
import type { Graph } from '../src/types/Graph';
import type { Node } from '../src/types/Node';
import type { Rule } from '../src/types/Rule';
import type { Technique } from '../src/types/Technique';
import type { Tried } from '../src/types/Tried';
import type { Summary } from '../src/types/Summary';
import type { Run } from '../src/types/Run';
import type { Sandboxes } from '../src/types/Sandboxes';
import type { Clue } from '../src/types/Clue';
import type { ArrivalStep } from '../src/types/ArrivalStep';

/** Stands in for the app in a browser. ?state=installed, setup, loading, paused, making, failed, off, left, clean, started, new, huge or administrator */
const state = new URLSearchParams(location.search).get('state') ?? 'left';
const wait = (time: number): Promise<void> => new Promise(done => setTimeout(done, time));
const now = Math.floor(Date.now() / 1000);
const plain = { isWatch: false, tags: [] as string[], note: '', isByHand: false };
let list: Recording[] = state === 'new' ? [] : [
  ...(state === 'past' ? [{ ...plain, id: '5', name: 'Notepad++', stage: 'finished' as const, started: now - 300, finished: now - 100, unreadable: 0, hasActivity: true, isWatch: true, tags: ['notes', 'after update'], note: 'Opened a note, then closed it', sandbox: null, plan: null }] : []),
  ...(state === 'boxed' || state === 'past' ? [{ id: '4', name: 'Invoice Setup.exe', stage: 'finished' as const, started: now - 600, finished: now - 400, unreadable: 0, hasActivity: true, isByHand: false, isWatch: false, tags: [], note: '', sandbox: { file: 'Invoice Setup.exe', sha256: '9f2c'.repeat(16), machine: 'Hyper-V', network: 'Simulated', seconds: 118, ended: 'Everything had ended', settings: ['512 kbit/s', '3 blocked'], gaps: ['A file was too large to bring along'] }, plan: null }] : []),
  { id: '3', name: 'Notepad++', stage: state === 'started' ? 'started' : 'finished', started: now - 3600, finished: now - 3000, unreadable: state === 'byhand' ? 0 : 758, hasActivity: state !== 'byhand', isByHand: state === 'byhand', isWatch: false, tags: [], note: '', sandbox: null, plan: null },
  { id: '2', name: 'Steam', stage: 'finished', started: now - 90_000, finished: now - 89_000, unreadable: 758, hasActivity: false, isByHand: false, isWatch: false, tags: [], note: '', sandbox: null, plan: null },
  { id: '1', name: 'Discord', stage: 'finished', started: now - 900_000, finished: now - 899_000, unreadable: 0, hasActivity: false, isByHand: false, isWatch: false, tags: [], note: '', sandbox: null, plan: null },
];
const row = (kind: Item['kind'], path: string, more: Partial<Item> = {}): Omit<Item, 'index'> => ({ kind, path, value: null, what: 'added', contents: 0, bytes: 0, owner: 'program', isStillThere: state !== 'clean', refused: null, canRevert: false, isBack: false, role: null, certainty: null, entry: null, ...more });
const gone = state === 'left' ? { isStillThere: false } : {};
const byHand = [
  row('folder', 'C:\\Program Files\\Notepad++', { contents: 412, bytes: 186_000_000, certainty: 'named' }),
  row('file', 'C:\\Users\\Sam\\Desktop\\Notepad++.lnk', { bytes: 1_204, certainty: 'named', role: 'Shortcut' }),
  row('key', 'HKLM\\SYSTEM\\CurrentControlSet\\Services\\NppUpdate', { certainty: 'named', role: 'Service' }),
  row('key', 'HKLM\\SYSTEM\\CurrentControlSet\\Services\\nppdisk', { certainty: 'uninstaller', role: 'Driver', owner: 'unsure', refused: 'Drivers are only shown' }),
  row('key', 'HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Schedule\\TaskCache\\Tree\\Npp Update', { certainty: 'named', role: 'Task' }),
  row('value', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', { value: 'Notepad++', certainty: 'named', role: 'Starts with Windows' }),
  row('key', 'HKLM\\SOFTWARE\\Classes\\Npp.Note', { certainty: 'named', role: 'File type' }),
  row('key', 'HKLM\\SOFTWARE\\Classes\\Directory\\shell\\Npp', { certainty: 'named', role: 'Right-click menu' }),
  row('value', 'HKLM\\SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\FirewallRules', { value: '{28ECB7C6}', certainty: 'named', role: 'Firewall rule', refused: 'Firewall rules are only shown' }),
  row('value', 'HKCU\\Environment', { value: 'Path', entry: 'C:\\Program Files\\Notepad++\\bin', certainty: 'named', role: 'PATH' }),
  row('key', 'HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Notepad++', { certainty: 'named' }),
  row('folder', 'C:\\Users\\Sam\\AppData\\Roaming\\Notepad++', { contents: 38, bytes: 24_600_000, owner: 'unsure', certainty: 'byName' }),
  row('folder', 'C:\\Program Files\\Common Files\\Npp', { contents: 9, bytes: 4_100_000, owner: 'unsure', certainty: 'shared' }),
];
let items: Item[] = (state === 'byhand' ? byHand : [
  row('folder', 'C:\\Program Files\\Notepad++', { contents: 412, bytes: 186_000_000, ...gone }),
  row('folder', 'C:\\Users\\Sam\\AppData\\Roaming\\Notepad++', { contents: 38, bytes: 24_600_000 }),
  row('folder', 'C:\\Users\\Sam\\AppData\\Local\\notepad++-updater', { contents: 3, bytes: 91_200_000 }),
  row('folder', 'C:\\ProgramData\\Npp', { contents: 2, bytes: 1_840 }),
  row('file', 'C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs\\Notepad++.lnk', { bytes: 1_204, ...gone }),
  row('file', 'C:\\Users\\Sam\\Desktop\\Notepad++.lnk', { bytes: 1_204, ...gone }),
  row('key', 'HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Notepad++', { contents: 11, ...gone }),
  row('key', 'HKCU\\Software\\Notepad++', { contents: 7 }),
  row('key', 'HKCU\\Software\\Classes\\.npp', { contents: 2 }),
  row('value', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', { value: 'Notepad++' }),
  row('key', 'HKLM\\SYSTEM\\CurrentControlSet\\Services\\NppUpdate', { contents: 6, refused: 'Services are only shown' }),
  row('file', 'C:\\Users\\Sam\\AppData\\Local\\Mozilla\\settings.json', { owner: 'unsure', what: 'changed', bytes: 8_100, refused: 'It was there before' }),
  row('value', 'HKCU\\Software\\Classes\\.txt', { value: '', what: 'changed', refused: 'It was there before', ...(state === 'clean' ? { isStillThere: true, isBack: true } : { canRevert: true }) }),
  row('file', 'C:\\Users\\Sam\\AppData\\Local\\Mozilla\\session-4.log', { owner: 'unsure', bytes: 22_000 }),
  ...Array.from({ length: 46 }, (_, index) => row('file', `C:\\Users\\Sam\\AppData\\Local\\Temp\\a${index}.tmp`, { owner: 'background', bytes: 400 * index })),
]).map((item, index) => ({ ...item, index }));
let removals: Summary[] = [];

const running: Running[] = ['Firefox', 'Discord', 'Notepad++', 'Steam', 'VLC'].map((name, index) => ({ id: 100 + index, name, path: `C:\\Program Files\\${name}\\${name.split(' ')[0]!.toLowerCase()}.exe`, processes: [14, 6, 1, 3, 1][index]! }));
const clues: Clue[] = [{ kind: 'wallet', value: '1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa', note: 'Bitcoin' }, { kind: 'paste', value: 'https://paste.example/raw/a81f', note: '' }, { kind: 'mail', value: 'help@invoice.example', note: '' }, { kind: 'server', value: 'https://api.invoice.example/v1/install?id=•••', note: '' }, { kind: 'ransom', value: 'All your files are locked. Send 0.1 to get them back', note: 'READ ME.txt' }];
const report: Report = {
  name: 'notepad++.exe', size: 18_400_000, sha256: '9f2c'.repeat(16), sha1: '51be'.repeat(10), md5: 'c07a'.repeat(8), family: 'program', kind: 'Windows program, 64-bit',
  facts: [{ name: 'Description', value: 'Notepad++' }, { name: 'Version', value: '4.2.0' }, { name: 'Built', value: '3 May 2026' }],
  sections: [['.text', 6.42, 5, 9_100_000], ['.rdata', 5.1, 4, 2_400_000], ['.data', 3.2, 6, 80_000], ['.npp', 7.98, 7, 6_200_000]].map(([name, evenness, rights, size], index) => ({ name: String(name), address: 0x140001000 + index * 0x400000, size: Number(size), stored: Number(size) - 200, place: 1024, evenness: Number(evenness), read: true, write: (Number(rights) & 2) > 0, run: (Number(rights) & 1) > 0 })),
  imports: Array.from({ length: 160 }, (_, index) => ({ library: ['KERNEL32.dll', 'WINHTTP.dll', 'ADVAPI32.dll'][index % 3]!, name: ['CreateFileW', 'WinHttpConnect', 'RegSetValueExW'][index % 3]! + (index > 2 ? index : ''), address: 0x14000a000 + index * 8, isLate: index % 11 === 0 })),
  exports: Array.from({ length: 24 }, (_, index) => ({ name: `npp_${index}`, number: index + 1, address: 0x140001000 + index * 64, other: index === 3 ? 'npp2.npp_3' : null })),
  resources: Array.from({ length: 9 }, (_, index) => ({ kind: index ? 'Icon' : 'Data', name: String(index + 1), language: 1033, content: index ? 'PNG picture' : 'Windows program, 64-bit', size: 4_000 * (index + 1), place: 90_000, evenness: index ? 7.6 : 6.1 })),
  abilities: [{ title: 'Use the internet', because: ['WinHttpConnect', 'WinHttpSendRequest'] }, { title: 'Change the registry', because: ['RegSetValueExW', 'RegCreateKeyExW'] }, { title: 'Start other programs', because: ['CreateProcessW'] }],
  mentions: { urls: Array.from({ length: 1240 }, (_, index) => `https://${['api', 'cdn', 'docs'][index % 3]}.npp.example/v2/${index}`), addresses: ['192.0.2.10', '10.0.0.4'], keys: ['HKCU\\Software\\Notepad++'], paths: ['%APPDATA%\\Notepad++\\notes.db', 'C:\\Windows\\win.ini'] },
  contents: Array.from({ length: 420 }, (_, index): Entry => ({ name: index % 6 === 1 ? `part-${index - 1}.dll\\config.json` : `part-${index}.${index % 4 ? 'bin' : 'dll'}`, size: index * 700, family: index % 4 ? 'other' : 'program', kind: index % 4 ? 'Data' : 'Windows library, 64-bit', sha256: index % 9 ? 'a41c'.repeat(16) : '', at: index % 6 === 1 ? [index - 1, 0] : [index], gap: index % 9 ? null : 'Needs a password' })), installs: [{ name: 'Service', value: 'NppUpdate' }], clues: clues.slice(0, 3), gaps: ['Part of its code is packed'],
};
const own = (index: number): Own => ({ name: ['save_note', 'open_page', 'WinMain', 'sub_140002a10'][index] ?? `sub_14000${(0x3000 + index * 64).toString(16)}`, address: 0x140001000 + index * 64, size: 60 + index % 40 * 9, blocks: 1 + index % 17, steps: 14 + index % 90, ways: 1 + index % 23, callers: index % 6, uses: index % 3 ? [] : ['KERNEL32.dll!CreateFileW', 'KERNEL32.dll!WriteFile'] });
const functionsOf: Own[] = Array.from({ length: 640 }, (_, index) => own(index));
const code: [string, string, string | null][] = [['48 89 5c 24 08', 'mov [rsp+8], rbx', null], ['48 83 ec 20', 'sub rsp, 20h', null], ['48 8d 0d 1a 2f 00 00', 'lea rcx, [140004F30h]', '"notes.db"'], ['ff 15 22 10 00 00', 'call [CreateFileW]', 'KERNEL32.dll!CreateFileW'], ['48 83 f8 ff', 'cmp rax, 0FFFFFFFFFFFFFFFFh', null], ['74 1c', 'je 140001060h', null]];
/** The pieces of a sample function: a branch, a loop and an end, more of them for larger ones. */
const piecesOf = (own: number): { address: number; steps: number; next: Drawn['ways'] }[] => { const many = 1 + own % 9; return Array.from({ length: many }, (_, index) => ({ address: functionsOf[own]!.address + index * 7, steps: 2 + (own + index * 3) % 7, next: index + 1 >= many ? [] : own % 9 === 8 && index === 0 ? [[0, 1, 'case', false], [0, 2, 'case', false], [0, 3, 'case', false]] : index % 3 === 1 && index + 2 < many ? [[index, index + 1, 'no', false], [index, index + 2, 'yes', false]] : index % 4 === 3 ? [[index, index - 1, 'yes', true], [index, index + 1, 'no', false]] : [[index, index + 1, 'always', false]] })); };
const stepsOf = (address: number, count: number): Instruction[] => Array.from({ length: count }, (_, index) => { const [bytes, text, note] = code[(address + index) % 6]!; return { address: address + index, bytes, text, note, target: text.startsWith('je') ? 0x140001080 : null }; });
const codeOf = (own: number): CodeRow[] => [{ kind: 'head', function: own, name: functionsOf[own]!.name, address: functionsOf[own]!.address, callers: functionsOf[own]!.callers }, ...piecesOf(own).flatMap((piece): CodeRow[] => [...stepsOf(piece.address, piece.steps).map((step, index): CodeRow => ({ kind: 'step', step, isFirst: index === 0 })), ...(piece.next.some(([, , way]) => way === 'case') ? [{ kind: 'cases' as const, to: piece.next.map(([, to]) => functionsOf[own]!.address + to * 7) }] : [])]), { kind: 'space' }];
const shownOf = ({ picked, page }: Only): number[] => { const all = picked.length ? [...picked].sort((a, b) => a - b) : functionsOf.map((_, index) => index); return page === null ? all : all.slice(page * 100, page * 100 + 100); };
const drawnOf = (own: number): Drawn => { let y = 40; const pieces = piecesOf(own); return { function: own, name: functionsOf[own]!.name, blocks: pieces.map(({ address, steps }, index) => { const high = 28 + steps * 16, block: Drawn['blocks'][number] = [16 + index % 2 * 60, y, high, address, steps]; y += high + 44; return block; }), ways: pieces.flatMap(piece => piece.next) }; };
const began = performance.now();
const ended = new Set<string>(), watched = new Map<string, number>();
const acts = ['wroteFile', 'changedValue', 'contacted', 'createdFile', 'startedProgram'] as const;
const activity: Activity = {
  seconds: 95, unnamed: 48_000, lost: 12, programs: ['C:\\Program Files\\Notepad++\\helper.exe'],
  files: [
    { path: 'C:\\Users\\Sam\\AppData\\Roaming\\Notepad++\\notes.db', place: 'own', read: 2_400_000, written: 81_000, isNew: false, isDeleted: false },
    { path: 'C:\\Users\\Sam\\Documents\\list.txt', place: 'personal', read: 4_100, written: 0, isNew: false, isDeleted: false },
    { path: 'C:\\Windows\\Fonts\\segoeui.ttf', place: 'windows', read: 950_000, written: 0, isNew: false, isDeleted: false },
    { path: 'C:\\Users\\Sam\\AppData\\Local\\Temp\\npp-1.tmp', place: 'temporary', read: 0, written: 0, isNew: true, isDeleted: true },
  ],
  keys: [{ path: 'HKCU\\Software\\Notepad++', reads: 31, changed: ['LastOpened', ''], isNew: false, isDeleted: false }, { path: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography', reads: 4, changed: [], isNew: false, isDeleted: false }],
  contacts: [{ host: 'api.npp.example', address: '192.0.2.10', port: 443, protocol: 'TCP', sent: 12_000, received: 940_000 }, { host: null, address: '2001:db8::7', port: 443, protocol: 'UDP', sent: 900, received: 1_400 }],
  lines: Array.from({ length: 160 }, (_, index) => ({ at: Math.floor(95 - index * index / 270), what: acts[index % 7 % 5]!, name: index % 7 % 5 === 2 ? 'api.npp.example' : `C:\\Users\\Sam\\AppData\\Roaming\\Notepad++\\page-${index}.db`, process: index % 5 ? 'notepad++.exe' : 'helper.exe' })),
};
const paths = 'C:\\Users\\Sam\\AppData\\Roaming\\Notepad++';
const kindsOf: [Step['kind'], Step['action'], string, string, number][] = [
  ['files', 'wroteFile', `${paths}\\notes.db`, '', 4096], ['registry', 'setValue', 'HKCU\\Software\\Notepad++', 'LastOpened', 8], ['network', 'connected', '192.0.2.10:443', 'TCP', 0], ['files', 'readFile', 'C:\\Windows\\Fonts\\segoeui.ttf', '', 65_536],
  ['modules', 'loaded', 'C:\\Windows\\System32\\winhttp.dll', '', 1_200_000], ['network', 'lookedUp', 'api.npp.example', '192.0.2.10', 0], ['processes', 'startedProcess', 'C:\\Program Files\\Notepad++\\helper.exe', '--token •••', 0], ['crypto', 'choseAlgorithm', 'AES', '', 0],
];
const steps: Step[] = Array.from({ length: 1200 }, (_, index) => { const [kind, action, target, note, size] = kindsOf[index * index % 11 % 8]!; return { time: index * 79_000 + 312, process: index % 5 ? 'notepad++.exe' : 'helper.exe', id: index % 5 ? 102 : 4188, thread: 7000 + index % 4, kind, action, target, note, size, isOk: index % 9 !== 4, source: index % 6 === 5 ? 'windows' : 'app' }; });
const participants: Participant[] = [
  { id: 102, parent: 8, name: 'notepad++.exe', path: 'C:\\Program Files\\Notepad++\\notepad++.exe', depth: 'whole', unwatched: [], exit: null, via: null }, { id: 4188, parent: 102, name: 'helper.exe', path: 'C:\\Program Files\\Notepad++\\helper.exe', depth: 'whole', unwatched: [], exit: 0, via: null },
  { id: 5120, parent: 102, name: 'update.exe', path: 'C:\\Program Files\\Notepad++\\update.exe', depth: { outside: 'It has administrator rights' }, unwatched: [], exit: null, via: null },
];
const folder = 'C:\\Program Files\\Notepad++\\';
const node = (id: string, name: string, process: number | null, more: Partial<Node> = {}): Node => ({ id, kind: 'process', name, process, path: process ? folder + name : '', line: process ? `${name} --quiet` : '', depth: process ? 'whole' : null, exit: null, began: 400_000, ended: null, steps: process ? 900 : 0, kinds: process ? [['files', 612], ['registry', 201], ['network', 87]] : [], ...more });
const edge = (from: string, to: string, kind: Edge['kind'], examples: string[] = [], count = 1): Edge => ({ from, to, kind, count, examples, step: 1 });
const graph: Graph = {
  nodes: [node('p0', 'npp Setup.exe', 101, { steps: 48_211, began: 0 }), node('p1', 'notepad++.exe', 102, { steps: 21_004 }), node('p2', 'helper.exe', 4188, { exit: 3 }), node('p3', 'update.exe', 5120, { depth: { outside: 'It has administrator rights' }, steps: 12 }), node('p4', 'msiexec.exe', 6024), node('p5', 'crash.exe', 6100), node('s1', 'NppUpdate', null, { kind: 'service' }), node('t1', 'Npp Update', null, { kind: 'task' }),
    ...Array.from({ length: 24 }, (_, index) => node(`w${index}`, 'worker.exe', 7000 + index))],
  edges: [edge('p0', 'p1', 'started'), edge('p1', 'p2', 'started'), edge('p1', 'p5', 'started'), edge('p0', 'p4', 'started'), edge('p0', 's1', 'handed', ['NppUpdate']), edge('s1', 'p3', 'handed'), edge('p0', 't1', 'handed'), edge('p2', 'p5', 'injected', ['Wrote 4 KB'], 3), edge('p1', 'p2', 'pipe', ['\\\\.\\pipe\\npp']), edge('p4', 'p1', 'file', [`${folder}notes.dll`], 2), ...Array.from({ length: 24 }, (_, index) => edge('p2', `w${index}`, 'started'))], leftOut: 0,
};
const run: Technique = { id: 'T1547.001', name: 'Registry Run Keys / Startup Folder', tactic: 'Persistence' };
const finding = (id: string, title: string, level: Finding['level'], techniques: Technique[], target: string, count: number, source: Finding['source'] = 'residue'): Finding => ({ id, title, description: `${title}, seen in the steps`, source, level, techniques, labels: [], family: '', count, step: 1, first: 2_400_000, processes: ['notepad++.exe 102'], targets: [target], search: 'notes.db' });
const found: Finding[] = [
  finding('injected', 'Injected code into another program', 'high', [{ id: 'T1055', name: 'Process Injection', tactic: 'Defense Evasion' }], 'crash.exe 6100', 3), finding('yara:SamplePacker', 'SamplePacker', 'high', [], `${folder}notes.dll`, 1, 'yara'),
  finding('startup-run', 'Added itself to startup', 'medium', [run], 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', 2), finding('wrote-and-ran', 'Wrote and ran a new program', 'medium', [], `${folder}helper.exe`, 1),
  finding('service', 'Made a service', 'low', [{ id: 'T1543.003', name: 'Windows Service', tactic: 'Persistence' }], 'NppUpdate', 1, 'sigma'), finding('connected', 'Connected to the internet', 'info', [], 'api.npp.example', 41),
];
let rules: Rule[] = [...found.map(({ id, title, description, source, level, techniques }): Rule => ({ id, title, description, source, level, techniques, labels: [], file: source === 'residue' ? '' : source === 'yara' ? 'mine.yar' : 'services.yml', isOn: id !== 'connected', problem: null, missing: source === 'sigma' ? ['IntegrityLevel'] : [] })),
  { id: 'bad', title: 'My rule', description: '', source: 'yours', file: 'mine.yml', level: 'medium', techniques: [], labels: [], isOn: true, problem: 'Line 4: unknown field "tarket"', missing: [] }];
const tried: Tried[] = found.slice(0, 4).map((finding, index) => ({ recording: String(3 - index % 2), name: index % 2 ? 'Steam' : 'Notepad++', score: index % 2 ? 4 : 8, finding }));
const kept = (kind: Held['kind'], address: string, size: number, more: Partial<Held> = {}): Held => ({ process: 'notepad++.exe 102', time: 4_200_000, address, size, kind, canWrite: false, source: '', path: `C:\\ProgramData\\Residue\\memory\\notepad++.exe 102 ${address}.mapped`, evenness: 6.21, rules: [], ...more });
const held: Held[] = [kept('program', '0x1f40000', 184_320, { rules: ['SamplePacker'] }), kept('changed', '0x140000000', 1_204_224, { source: `${folder}notepad++.exe`, evenness: 7.61, canWrite: true }), kept('code', '0x2e0000', 4096, { canWrite: true, evenness: 3.02 }), kept('copy', '0x9b5b80', 31_744, { process: 'helper.exe 4188' }), kept('hooks', '0x7ffa8a920000', 65_536, { source: 'C:\\Program Files\\Tweaker\\tweaker.dll', evenness: 0.62 })];
const words: Word[] = [['url', 'https://api.npp.example/v2/sync?•••'], ['url', 'https://updates.npp.example/latest.json'], ['address', '192.0.2.10'], ['key', 'HKCU\\Software\\Notepad++\\Sync'], ['path', `${paths}\\cache\\pages.bin`]].map(([kind, text]) => ({ kind: kind as Word['kind'], text: text!, process: 'notepad++.exe 102' }));
const overview = { seconds: 95, unnamed: 48_000, lost: 12, lines: 160, files: 4, changedFiles: 2, keys: 2, changedKeys: 1, contacts: 2, hosts: 2, traffic: 954_300, programs: 1 };
const seen = (isOver: boolean): Seen => ({ progress: { steps: steps.length, lost: 12, isOver, isFull: false, isReadingMemory: false, processes: 3, outside: 1, reason: 'It has administrator rights', held: held.length, words: words.length }, overview: { ...overview, seconds: overview.seconds + Math.floor((performance.now() - began) / 1000) } });
const installed: Installed[] = running.map((app, index) => ({ id: `HKLM\\Uninstall\\${app.name}`, name: app.name, maker: index === 4 ? null : `${app.name.split(' ')[0]} Software`, version: `${index + 1}.2.0`, bytes: 90_000_000 * (index + 1), folder: `C:\\Program Files\\${app.name}`, icon: app.path, isStore: index === 4, uninstaller: (['own', 'missing', 'own', 'windows', 'store'] as const)[index]! }));
const places = (name: string): Location[] => [
  { kind: 'folder', role: null, path: `C:\\Program Files\\${name}`, value: null, entry: null, certainty: 'named', files: 412, bytes: 186_000_000 },
  { kind: 'value', role: 'Starts with Windows', path: 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', value: name, entry: null, certainty: 'named', files: 0, bytes: 0 },
  { kind: 'folder', role: null, path: `C:\\Users\\Sam\\AppData\\Roaming\\${name}`, value: null, entry: null, certainty: 'recorded', files: 38, bytes: 24_600_000 },
  { kind: 'key', role: null, path: `HKCU\\Software\\${name}`, value: null, entry: null, certainty: 'byName', files: 0, bytes: 0 },
];
const ran: Run = {
  seconds: 118, ended: 'Everything had ended', gaps: [],
  clues: clues.map((clue, index) => ({ ...clue, from: index % 2 ? ['Memory of invoice.exe 4120'] : ['Invoice Setup.exe', 'C:\\Program Files\\Invoice\\invoice.dll'] })),
  baits: ['Documents\\Rental agreement.docx', 'Desktop\\passwords.txt', 'AppData\\Local\\Google\\Chrome\\User Data\\Default\\Login Data', '.ssh\\id_ed25519'].map((path, index) => ({ path: `C:\\Users\\Sam\\${path}`, kind: ['documents', 'documents', 'browsers', 'keys'][index]!, acts: [['read', 'changed'], ['read', 'sent'], ['opened'], []][index]!, by: index < 3 ? ['invoice.exe 4120'] : [] })),
  shots: Array.from({ length: 14 }, (_, index) => ({ time: 900_000 + index * 8_300_000, pressed: [null, 'I accept', 'Next >', 'Install', null, 'Finish'][index] ?? null })),
  dropped: ['Program Files\\Invoice\\invoice.exe', 'Program Files\\Invoice\\invoice.dll', 'Users\\Residue\\AppData\\Local\\Temp\\setup.log', 'Program Files\\Invoice\\data.pak'].map((path, index) => ({ path: `C:\\${path}`, size: 48_000 * (index * 90 + 1), isKept: index < 3 })),
  requests: Array.from({ length: 60 }, (_, index) => ({ time: 4_000_000 + index * 1_700_000, protocol: (['dns', 'https', 'http', 'tcp'] as const)[index % 4]!, host: ['api.invoice.example', 'api.invoice.example', 'cdn.invoice.example', ''][index % 4]!, address: '198.18.0.7', port: [53, 443, 80, 4444][index % 4]!, method: ['A', 'POST', 'GET', ''][index % 4]!, url: ['', 'https://api.invoice.example/v1/install?id=•••', 'http://cdn.invoice.example/pack.bin', ''][index % 4]!, agent: index % 4 === 1 ? 'InvoiceSetup/2.1' : '', status: [null, 200, 200, null][index % 4]!, sent: index * 40, received: index * 900, note: index === 5 ? 'Certificate not accepted' : '', kind: index % 4 === 1 ? 'application/json' : '', asked: index % 4 === 1 ? ['Host: api.invoice.example', 'Content-Type: application/json', 'Cookie: •••'] : [], answered: index % 4 === 1 ? ['Server: invoice', 'Content-Length: 900'] : [], fingerprint: index % 4 === 1 ? 'a0e9f5d64349fb13191bc781f81f42e1' : '' })),
};
const sandboxes: Sandboxes = { hyperV: state === 'waiting' ? 'restart' : state === 'off' ? 'off' : 'on', windowsSandbox: 'off', machines: state === 'boxed' ? [{ id: '1', name: 'Residue Sandbox', made: now - 90_000, isOutdated: false, isExpired: false, folder: 'D:\\Residue Sandbox', windows: 'Windows 11 Enterprise Evaluation', version: 2, isReady: true }, { id: '2', name: 'Residue Sandbox 2', made: now - 900_000, isOutdated: true, isExpired: false, folder: 'D:\\Residue Sandbox 2', windows: 'Windows 11 Pro', version: 1, isReady: true }] : [], uses: state === 'boxed' ? 'Hyper-V' : null, needsAdministrator: false, missing: [], networks: ['off', 'simulated', 'real'] };
const begunRuns = new Map<string, number>();
/** Something like a screen with a window on it. */
function drawn(turn: number): string {
  const canvas = document.createElement('canvas'), draw = canvas.getContext('2d')!;
  [canvas.width, canvas.height] = [1280, 720];
  draw.fillStyle = '#4a5a6a'; draw.fillRect(0, 0, 1280, 720);
  draw.fillStyle = '#e8e8ea'; draw.fillRect(400, 200, 480, 320);
  draw.fillStyle = '#222326'; draw.font = '24px sans-serif'; draw.fillText('Invoice Setup', 424, 244); draw.fillRect(424, 420, 30 + turn % 14 * 28, 12);
  return canvas.toDataURL();
}
const brief = (id: string): Brief => ({ labels: id === '4' ? ['stealer', 'persistence'] : [], families: id === '4' ? ['Sample'] : [], score: [8, 5, 2, 0][Number(id) % 4]!, findings: 6 - Number(id), techniques: ['T1547.001 Registry Run Keys / Startup Folder', 'T1055 Process Injection'], steps: 48_211 * Number(id), processes: 3, lost: id === '4' ? 12 : 0, seconds: 95 + Number(id), size: 9_400_000 });
const listed = (): Listed[] => list.map(item => ({ ...item, summary: brief(item.id) }));
const asked: Hit[] = steps.slice(0, 400).map((step, index) => ({ recording: '3', name: 'Notepad++', step: index, time: step.time, process: step.process, action: step.action, target: step.target, note: step.note, size: step.size }));
const piles: Bundle[] = Array.from({ length: 12 }, (_, index) => ({ name: `${folder}part-${index}`, steps: 900 - index * 60, targets: 40 - index, size: 5_000_000 - index * 300_000, recordings: ['Notepad++', 'Invoice Setup.exe'].slice(index % 2) }));
const differences: Difference[] = Array.from({ length: 90 }, (_, index) => { const whose = (['left', 'right', 'both'] as const)[index % 3]!; return { whose, kind: index < 6 ? 'finding' : 'files', action: index < 6 ? null : 'wroteFile', target: index < 6 ? 'Added itself to startup' : `C:\\Users\\*\\AppData\\Local\\Npp\\part-${index}.dll`, process: 'notepad++.exe', left: whose === 'right' ? 0 : index + 1, right: whose === 'left' ? 0 : index * 2 + 1, leftStep: whose === 'right' ? null : 220, rightStep: whose === 'left' ? null : 230 }; });
let isLocked = state === 'locked';
const menu = { analyze: true, sandbox: false };
let arrival: ArrivalStep = state === 'browser' ? 'waiting' : (['loading', 'paused', 'making', 'failed'] as const).find(step => step === state) ?? 'none', lastPlaces: Location[] = [];

// A small copy of what the app does with tables, good enough to look at.
type Cells = Record<string, string | string[] | number>;
const end = (path: string): string[] => /\.(\w+)$/.exec(path)?.slice(1, 2) ?? [];
const did = (is: { isNew: boolean; isDeleted: boolean }, changed: boolean, read: boolean): string[] => [...(is.isNew ? ['new'] : []), ...(changed ? ['changed'] : []), ...(is.isDeleted ? ['deleted'] : []), ...(read && !changed && !is.isNew && !is.isDeleted ? ['read'] : [])];
const findingCells = (finding: Finding): Cells => ({ title: finding.title, level: [finding.level], technique: finding.techniques.map(({ id, name }) => `${id} ${name}`), tactic: finding.techniques.map(({ tactic }) => tactic), process: finding.processes, target: finding.targets.join(), count: finding.count, source: [finding.source] });
function rowsOf(list: List): [unknown, Cells][] {
  const make = <T,>(items: T[], cells: (item: T) => Cells): [unknown, Cells][] => items.map(item => [item, cells(item)]);
  switch (list) {
    case 'urls': return make(report.mentions.urls, url => ({ url, host: [new URL(url).host], type: ['https'] }));
    case 'addresses': return make(report.mentions.addresses, address => ({ address, type: [address.startsWith('10.') ? 'private' : 'public'] }));
    case 'keys': return make(report.mentions.keys, path => ({ path, root: [path.split('\\')[0]!] }));
    case 'paths': return make(report.mentions.paths, path => ({ path, type: end(path) }));
    case 'contents': return make(report.contents, entry => ({ path: entry.name, type: end(entry.name), size: entry.size }));
    case 'sections': return make(report.sections, section => ({ name: section.name, size: section.size, evenness: section.evenness, rights: [...(section.read ? ['read'] : []), ...(section.write ? ['write'] : []), ...(section.run ? ['run'] : [])] }));
    case 'imports': return make(report.imports, item => ({ name: item.name, library: [item.library], loaded: [item.isLate ? 'late' : 'atStart'] }));
    case 'exports': return make(report.exports, item => ({ name: item.name, number: item.number }));
    case 'resources': return make(report.resources, item => ({ name: item.name, kind: [item.kind], size: item.size }));
    case 'texts': return make(Array.from({ length: 900 }, (_, index) => ({ place: 4096 + index * 24, value: ['Could not open the page', 'https://api.npp.example/v2', 'SELECT * FROM notes', 'notepad++-main'][index % 4]!, isWide: index % 3 === 0 })), text => ({ text: text.value, letters: [text.isWide ? 'wide' : 'narrow'], length: text.value.length }));
    case 'functions': return make(functionsOf, item => ({ name: item.name, size: item.size, blocks: item.blocks, uses: item.uses }));
    case 'rows': return make(['Set-Location $PSScriptRoot', '$page = Get-Content notes.txt', '# done'], text => ({ text }));
    case 'alike': return make(functionsOf.slice(0, 90).map((one, index) => ({ one, other: own(index + 3), alike: 100 - index % 30 })), pair => ({ name: pair.one.name, alike: pair.alike }));
    case 'installs': return make(report.installs, fact => ({ name: fact.value, type: [fact.name] }));
    case 'lines': return make(activity.lines, line => ({ name: line.name, action: [line.what], process: [line.process], time: line.at }));
    case 'usedFiles': return make(activity.files, file => ({ path: file.path, action: did(file, file.written > 0, file.read > 0), place: [file.place!], type: end(file.path), written: file.written, read: file.read }));
    case 'usedKeys': return make(activity.keys, key => ({ path: key.path, action: did(key, key.changed.length > 0, key.reads > 0), values: key.changed.join(', '), root: [key.path.split('\\')[0]!], reads: key.reads }));
    case 'contacts': return make(activity.contacts, contact => ({ host: contact.host ? [contact.host] : [], address: contact.address, port: [String(contact.port)], protocol: [contact.protocol], sent: contact.sent, received: contact.received }));
    case 'programs': return make(activity.programs, path => ({ path }));
    case 'changes': return make(items, item => ({ path: item.path, owner: [item.owner], kind: [item.kind], state: [item.isBack ? 'reverted' : !item.isStillThere ? 'gone' : item.what === 'changed' ? 'changed' : 'here'], role: item.role ? [item.role] : [], certainty: item.certainty ? [item.certainty] : [], files: item.contents, size: item.bytes }));
    case 'apps': return make(installed, app => ({ name: app.name, maker: app.maker ? [app.maker] : [], version: app.version!, source: [app.isStore ? 'store' : 'desktop'], size: app.bytes! }));
    case 'steps': return make(steps, step => ({ target: step.target, note: step.note, kind: [step.kind], action: [step.action], process: [`${step.process} ${step.id}`], source: [step.source], result: [step.isOk ? 'ok' : 'failed'], size: step.size, time: Math.floor(step.time / 1e6) }));
    case 'findings': return make(found, findingCells);
    case 'tried': return make(tried, row => ({ ...findingCells(row.finding), recording: [row.name], score: row.score }));
    case 'rules': return make(rules, rule => ({ title: rule.title, level: [rule.level], source: [rule.source], state: [rule.problem ? 'broken' : !rule.isOn ? 'off' : rule.missing.length ? 'partly' : 'on'], file: rule.file, technique: rule.techniques.map(({ id, name }) => `${id} ${name}`), tactic: rule.techniques.map(({ tactic }) => tactic) }));
    case 'held': return make(held, piece => ({ process: [piece.process], address: piece.address, kind: [piece.kind], size: piece.size, evenness: piece.evenness, rights: [piece.canWrite ? 'writable' : 'fixed'], source: piece.source, rule: piece.rules, time: Math.floor(piece.time / 1e6) }));
    case 'requests': return make(ran.requests, request => ({ protocol: [request.protocol], host: [request.host || request.address], port: [String(request.port)], method: [request.method], url: request.url, status: request.status === null ? [] : [String(request.status)], sent: request.sent, received: request.received, agent: request.agent, note: request.note, time: Math.floor(request.time / 1e6) }));
    case 'clues': return make(ran.clues, clue => ({ kind: [clue.kind], text: clue.value, note: [clue.note], source: clue.from }));
    case 'baits': return make(ran.baits, bait => ({ path: bait.path, kind: [bait.kind], action: bait.acts.length ? bait.acts : ['untouched'], process: bait.by }));
    case 'dropped': return make(ran.dropped, file => ({ path: file.path, type: end(file.path), size: file.size, state: [file.isKept ? 'kept' : 'notKept'] }));
    case 'words': return make(words, word => ({ kind: [word.kind], text: word.text, process: [word.process] }));
    case 'processes': return make(participants, process => ({ path: process.path, depth: [typeof process.depth === 'string' ? process.depth : 'outside'], reason: typeof process.depth === 'string' ? [] : [process.depth.outside] }));
    case 'recordings': return make(listed(), item => ({ name: item.name, state: [item.stage === 'started' ? 'recording' : item.sandbox ? 'incomplete' : 'finished'], kind: [item.sandbox ? 'sandbox' : item.isWatch ? 'watch' : 'install'], tag: item.tags, score: item.summary?.score ?? 0, started: item.started, steps: item.summary?.steps ?? 0 }));
    case 'hits': return make(asked, hit => ({ recording: [hit.name], process: [hit.process], action: [hit.action], target: hit.target, time: Math.floor(hit.time / 1e6), size: hit.size }));
    case 'bundles': return make(piles, bundle => ({ name: bundle.name, steps: bundle.steps, targets: bundle.targets, size: bundle.size, recordings: bundle.recordings.length }));
    case 'differences': return make(differences, row => ({ whose: [row.whose], kind: [row.kind], action: row.action ? [row.action] : [], target: row.target, process: [row.process], left: row.left, right: row.right }));
    case 'places': return make(lastPlaces, place => ({ path: place.path, kind: [place.kind], role: place.role ? [place.role] : [], certainty: [place.certainty], files: place.files, size: place.bytes }));
  }
}
function pageOf(list: List, query: Query): Page & { order: number[] } {
  const rows = rowsOf(list).map(([data, cells], index) => ({ data, cells, index }));
  const fits = (cells: Cells, except?: string): boolean => {
    const text = Object.values(cells).flat().join(' ').toLowerCase();
    const fields = [...new Set(query.filters.map(filter => filter.field))].filter(field => field !== except);
    return query.search.toLowerCase().split(/\s+/).every(word => text.includes(word)) && fields.every(field => query.filters.some(({ field: other, value }) => {
      const cell = cells[field], [from, to] = value.split('-').map(Number);
      return other === field && (Array.isArray(cell) ? cell.includes(value) : typeof cell === 'number' && (value.startsWith('>') ? cell > parseFloat(value.slice(1)) * (value.endsWith('mb') ? 1e6 : 1) : cell >= from! && cell <= to!));
    }));
  };
  const chosen = rows.filter(row => fits(row.cells));
  const { sort, descending } = query;
  if (sort) chosen.sort((a, b) => { const [x, y] = [a.cells[sort]!, b.cells[sort]!]; return (typeof x === 'number' ? x - (y as number) : String(x).localeCompare(String(y))) * (descending ? -1 : 1); });
  const fields = Object.keys(rows[0]?.cells ?? {});
  const facets = fields.filter(field => Array.isArray(rows[0]!.cells[field])).map(field => {
    const counts = new Map<string, number>();
    for (const row of rows) if (fits(row.cells, field)) for (const value of row.cells[field] as string[]) counts.set(value, (counts.get(value) ?? 0) + 1);
    return { field, different: counts.size, choices: [...counts].map(([value, count]) => ({ value, count })).sort((a, b) => b.count - a.count) };
  });
  let timeline = null;
  if (fields.includes('time')) {
    const bars = Array.from({ length: 48 }, () => 0);
    for (const row of rows) if (fits(row.cells, 'time')) bars[Math.floor(row.cells.time as number / 2)]!++;
    timeline = { step: 2, bars };
  }
  return { total: rows.length, fitting: chosen.length, start: query.start, rows: chosen.slice(query.start, query.start + 200).map(({ index, data }) => ({ index, data })), facets, timeline, order: chosen.map(row => row.index) };
}

export const demo: Api = {
  all_recordings: async () => listed(), summarize: async ({ id }) => brief(id), report: async () => true,
  ask: async ({ text }) => { await wait(100); if (text.includes('moon')) throw 'Steps cannot be grouped by moon'; return { steps: 5_280, searched: 3, fitting: 2, skipped: 1, by: text.includes('group') ? 'folder' : null, isCut: false }; },
  compare_runs: async () => ({ left: 30, right: 30, both: 30, leftScore: 5, rightScore: 8, isCut: false }),
  describe: async ({ id, name, tags, note }) => { list = list.map(item => item.id === id ? { ...item, name, tags: tags.map(tag => tag.trim()).filter(Boolean), note } : item); return list.find(item => item.id === id)!; }, keep: async () => list[0]!,
  moment: async ({ time }) => { const until = steps.filter(step => step.time <= time).length; return { length: steps.at(-1)!.time, steps: until, ended: 1, alive: [{ name: 'npp Setup.exe 101', path: `${folder}npp Setup.exe`, busy: 0 }, { name: 'notepad++.exe 102', path: `${folder}notepad++.exe`, busy: 214 }], last: steps.slice(Math.max(0, until - 30), until).map((data, index) => ({ index: Math.max(0, until - 30) + index, data })).reverse() }; },
  about: async () => ({ supportsLiveWatch: true, sampledWatch: false, version: '0.1.0', isAdministrator: state === 'administrator', onlyTests: false }),
  progress: async () => Math.floor(performance.now() * 90),
  recordings: async () => list,
  start: async ({ name }) => { await wait(1500); const made: Recording = { id: '9', name, stage: 'started', started: now, finished: null, unreadable: 0, hasActivity: false, isByHand: false, isWatch: false, tags: [], note: '', sandbox: null, plan: null }; list = [made, ...list]; return made; },
  finish: async ({ id }) => { await wait(1500); list = list.map(item => item.id === id ? { ...item, stage: 'finished' } : item); return list.find(item => item.id === id)!; },
  look: async () => items,
  forget: async ({ id }) => { list = list.filter(item => item.id !== id); },
  removals: async () => removals,
  remove: async ({ id, indexes }) => {
    await wait(200);
    items = items.map(item => indexes.includes(item.index) && item.contents !== 3 ? { ...item, isStillThere: false } : item);
    const made: Summary = { id: '1', recording: id, at: now, state: 'removed', files: 43, values: 10, problems: [{ path: 'C:\\Users\\Sam\\AppData\\Local\\notepad++-updater\\update.exe', why: 'In use' }] };
    removals = [made];
    return made;
  },
  restore: async () => { items = items.map(item => ({ ...item, isStillThere: true })); removals = [{ ...removals[0]!, state: 'restored' }]; return removals[0]!; },
  discard: async () => { removals = []; },
  open_installed_apps: async () => {}, restart_as_administrator: async () => {},
  program: async ({ path }) => ({ sort: path.endsWith('.ps1') ? 'script' as const : path.includes('Setup') ? 'installer' as const : 'app' as const, name: path.split('\\').pop()!.replace(/\.\w+$/, ''), signature: 'valid', signer: 'Notepad++' }),
  record: async ({ name, plan }) => { await wait(800); const made: Recording = { id: '9', name, stage: 'started', started: now, finished: null, unreadable: 0, hasActivity: false, isByHand: false, isWatch: !plan.compares, tags: [], note: '', sandbox: null, plan: { ...plan, words: '' } }; list = [made, ...list]; watched.set('9', 1); return made; },
  recorded: async () => seen(true),
  deeper: async ({ path, inside, what }) => { await wait(50); return { source: `${what}:file:${path}|${inside.join('/')}`, count: 640, gaps: what === 'functions' ? ['12 KB of code is packed'] : [] }; }, code_rows: async ({ only, start, count }) => { await wait(20); const all = shownOf({ ...only, page: null }).length, rows = shownOf(only).flatMap(codeOf); return { rows: rows.slice(start, start + count), all: rows.length, functions: all, pages: Math.ceil(all / 100) }; },
  code_find: async ({ only, text, after }) => {
    const word = text.toLowerCase() === 'entry' ? 'WinMain' : text, order = shownOf({ ...only, page: null }), begins: number[] = []; let row = 0;
    order.forEach((own, index) => { if (only.page !== null && index % 100 === 0) row = 0; begins.push(row); row += codeOf(own).length; });
    const fits = (own: number): boolean => word.startsWith('0x') ? functionsOf[own]!.address <= Number(word) && Number(word) < functionsOf[own]!.address + 64 : functionsOf[own]!.name.toLowerCase().includes(word.toLowerCase());
    const found = order.findIndex((own, index) => fits(own) && (after === null || word.startsWith('0x') || begins[index]! > after)), place = found < 0 ? order.findIndex(fits) : found;
    return place < 0 ? null : { row: begins[place]!, page: Math.floor(place / 100), function: order[place]!, address: functionsOf[order[place]!]!.address };
  },
  code_ties: async ({ function: own }) => ({ name: functionsOf[own]!.name, address: functionsOf[own]!.address, callers: [1, 7, 30].map(other => [other, functionsOf[other]!.address, functionsOf[other]!.name]), calls: [3, 12, 200, 310].map(other => [other, functionsOf[other]!.address, functionsOf[other]!.name]) }),
  code_sheet: async ({ only, part, holding }) => {
    const places: number[] = []; let x = 0, y = 0, height = 0;
    const all = shownOf(only), at = Math.min(part ?? Math.max(0, Math.floor(all.indexOf(holding ?? -1) / 400)), Math.ceil(all.length / 400) - 1);
    for (const own of all.slice(at * 400, at * 400 + 400)) { const last = drawnOf(own).blocks.at(-1)!, high = last[1] + last[2] + 16; if (y > 0 && y + high > 12_000) { x += 540; y = 0; } places.push(own, x, y, 476, high); height = Math.max(height, y + high); y += high + 64; }
    return { places: btoa(String.fromCharCode(...new Uint8Array(Int32Array.from(places).buffer))), width: x + 476, height, part: at, parts: Math.ceil(all.length / 400) };
  },
  code_drawn: async ({ functions }) => { await wait(20); return functions.map(drawnOf); },
  code_steps: async ({ blocks }) => { await wait(20); return blocks.map(([own, block]) => { const piece = piecesOf(own)[block]!; return stepsOf(piece.address, piece.steps); }); },
  bytes: async ({ from }) => {
    const all = state === 'huge' ? 300_000_000 : 9000, part = Uint8Array.from({ length: Math.min(1 << 20, all - from) }, (_, index) => state === 'huge' && (from + index) % 65_536 < 20_000 ? 0 : (from + index) * index * 7 % 253);
    let text = '';
    for (let at = 0; at < part.length; at += 8192) text += String.fromCharCode(...part.subarray(at, at + 8192));
    return { part: btoa(text), all };
  }, find: async ({ from }) => from < 5000 ? 5123 : null, compare: async () => { await wait(300); return { source: 'alike:x', count: 90, share: 84, gaps: [] }; },
  analyze: async ({ path, inside }) => { await wait(path.includes('slow') ? 60_000 : 50); if (path.includes('missing')) throw 'The file does not exist'; return { source: `file:${path}${inside.length ? `|${inside.join('/')}` : ''}`, isLocked, signature: 'valid', signer: 'Notepad++', matches: [{ inside: 'app\\part-4.dll', rule: { name: 'SamplePacker', file: 'mine.yar', description: 'Packed with the Npp packer', level: 'high', techniques: [], family: '', labels: ['packed'] }, places: [['$a', 4096, 'FERN0'], ['$b', 9120, 'unpack']] }], report: { ...report, ...(inside.length ? { name: 'part-4.dll' } : {}), mentions: { urls: [], addresses: [], keys: [], paths: [] }, contents: [], installs: [] }, counts: { urls: 1240, addresses: 2, keys: 1, paths: 2, contents: 420, installs: 1, sections: 4, imports: 160, exports: 24, resources: 9, clues: 3 } }; },
  pick_files: async () => [running[2]!.path], pick_program: async () => 'C:\\Users\\Sam\\Downloads\\npp Setup.exe', icon: async () => null, show_path: async () => {},
  waiting_files: async () => { const files = new URLSearchParams(location.search).getAll('file'); return files.map(path => ({ path, what: 'analyze' as const })); },
  running: async () => running, trust: async () => {}, read_memory: async () => {}, launch: async ({ source, path }) => { if (path.includes('VLC') || state === 'refused') throw 'Needs administrator rights: It crashed with the probe'; watched.set(source, 1); ended.delete(source); },
  detail: async () => ({ call: 'ntdll.dll!NtWriteFile', args: [['file', '0x2a4'], ['length', '4096']], result: '0', took: 38, stack: ['KERNELBASE.dll!WriteFile+0x6a', 'notepad++.exe!save_note+0x41', 'notepad++.exe+0x2ae62', 'KERNEL32.DLL!BaseThreadInitThunk+0x17'], data: null, action: 'wroteFile', process: 'notepad++.exe 102', target: `${paths}\\notes.db`, note: '' }),
  graph: async () => graph, findings: async () => ({ score: 8, findings: found.length, gaps: [] }), rules: async () => rules, set_rules: async ({ ids, on }) => { rules = rules.map(rule => ids.includes(rule.id) ? { ...rule, isOn: on } : rule); }, try_rules: async () => tried.length, show_rules: async () => {},
  links: async ({ name }) => ({ name, also: [], uses: [{ process: 'notepad++.exe 102', path: `${folder}notepad++.exe`, action: 'wroteFile', count: 12, bytes: 81_000, first: 2_400_000, step: 1 }, { process: 'helper.exe 4188', path: `${folder}helper.exe`, action: 'readFile', count: 1, bytes: 4_096, first: 9_400_000, step: 2 }], ranAs: name.endsWith('.exe') ? ['helper.exe 4188'] : [], ledTo: [{ action: 'connected', target: '192.0.2.10:443', count: 3 }] }),
  watch: async ({ source }) => { watched.set(source, 1); ended.delete(source); }, seen: async ({ source }) => watched.has(source) && !ended.has(source) ? seen(false) : null, stop: async ({ source }) => { ended.add(source); return seen(true); },
  installed: async () => installed, locations: async ({ id }) => lastPlaces = places(id.split('\\').pop()!), uninstall: async () => list[0]!, uninstall_by_hand: async () => list[0]!, menu_is_on: async ({ entry }) => menu[entry], set_menu: async ({ entry, on }) => { menu[entry] = on; },
  sandboxes: async () => sandboxes, making: async () => ({ isBusy: arrival === 'making', step: 'Unpacking Windows', detail: '7.1 of 16.4 GB', percent: 14, seconds: 214, at: 2, error: null, steps: [['Opening the Windows image', 9], ['Creating the disk', 6], ['Unpacking Windows', 199], ...['Making the disk start and adding Residue', 'Creating the machine', 'First start: Windows finds its devices', 'Windows sets itself up', 'Restarting and signing in', 'Waiting until Windows is quiet', 'Reading the clean state', 'Saving the clean state'].map((name): [string, number] => [name, 0])].map(([name, seconds]) => ({ name: name as string, seconds: seconds as number })) }), arriving: async () => ({ step: arrival, done: arrival === 'none' ? 0 : arrival === 'waiting' ? 2_400_000_000 : 3_400_000_000 + (arrival === 'loading' ? performance.now() * 24_000 : 0), all: arrival === 'none' || arrival === 'waiting' ? 0 : 8_225_329_152, speed: arrival === 'loading' || arrival === 'waiting' ? 24_000_000 : 0, error: arrival === 'failed' ? 'Microsoft does not answer: no connection' : null }), suggest_folder: async () => 'D:\\Residue Sandbox', set_up: async ({ mode }) => { arrival = mode === 'normal' ? 'waiting' : 'loading'; }, open_windows_download: async () => {}, use_downloaded_image: async () => { arrival = 'ready'; }, hide_to_tray: async () => {}, pause_setup: async () => { arrival = 'paused'; }, go_on_with_setup: async () => { arrival = 'loading'; }, cancel_setup: async () => { arrival = 'none'; }, show_terms: async () => {}, turn_on_hyper_v: async () => {}, check_options: async ({ options }) => options.traffic.block.includes('?') ? '“?” is no address' : null, unlock: async () => { isLocked = false; }, save_all: async () => true,
  update_machine: async () => {}, remove_machine: async () => {}, pick_image: async () => 'D:\\Windows11.iso', pick_folder: async () => 'D:\\Residue machine',
  run_in_sandbox: async ({ source }) => { begunRuns.set(source, performance.now()); await wait(60_000); return list[0]!; }, stop_sandbox: async () => {}, sandbox_order: async () => {}, sandbox_screen: async () => drawn(5), picture: async ({ number }) => drawn(number), save_packets: async () => true, sandbox_run: async () => ({ run: ran, folder: 'C:\\ProgramData\\Residue\\4', packets: true }),
  sandbox_now: async ({ source }) => { const time = (performance.now() - (begunRuns.get(source) ?? 0)) / 1000; return { stage: time < 0.3 ? 'preparing' : 'running', picture: Math.floor(time) + 1, state: { seconds: Math.floor(time), steps: Math.floor(time * 4100), lost: 0, processes: 3, requests: 12, clicks: 2, hasEnded: time > 1 && new URLSearchParams(location.search).has('ended') } }; },
  page: async ({ list, query }) => pageOf(list, query), indexes: async ({ list, query }) => pageOf(list, query).order, text: async ({ list, query }) => pageOf(list, query).order.join('\r\n'), export: async () => true, save: async () => true, close: async ({ source }) => { watched.delete(source); },
  pop_out: async ({ spec }) => {
    const url = new URL(location.href);
    url.searchParams.set('pop', spec);
    window.open(url.toString(), '_blank', 'width=1080,height=720');
  },
  console_is_on: async () => demoConsole,
  set_console: async ({ on }) => { demoConsole = on; return demoConsole; },
  console_log: async ({ level, scope, message, detail }) => { if (demoConsole) console.info(`[${level.toUpperCase()}] [${scope}] ${message}`, detail ?? ''); },
};
let demoConsole = false;
