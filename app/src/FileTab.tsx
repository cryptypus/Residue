import { Activity, Box, CircleDot, FolderOpen, Lock, PackageOpen, PackagePlus, Scale, ShieldAlert, Zap } from 'lucide-react';
import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { api, type Analysis, type At, type Compared, type Found } from './api';
import { Bytes } from './Bytes';
import { Disassembly } from './Code';
import * as columns from './columns';
import { running } from './lists';
import { isScript } from './plans';
import { Table, type Column } from './Table';
import { insideOf, open, setMark, type Spec } from './tabs';
import type { Counts } from './types/Counts';
import type { Entry } from './types/Entry';
import type { List } from './types/List';
import type { Report } from './types/Report';
import { AppIcon, Button, Head, IconButton, Level, Signed, Views } from './ui';
import { size, textOf } from './words';

type Deeper = 'texts' | 'functions' | 'rows';
type View = 'about' | 'bytes' | 'compare' | Deeper | keyof Counts;

/** What there is to look at, in groups. */
function viewsOf(report: Report, counts: Counts): { value: View; text: string; count?: number }[][] {
  const some = (value: keyof Counts, text: string) => counts[value] > 0 ? [{ value, text, count: counts[value] }] : [];
  const isProgram = report.family === 'program' || report.facts.some(fact => fact.name === 'Class');
  return [
    [{ value: 'about', text: 'About' }, ...some('contents', report.family === 'installer' ? 'Installs' : 'Contains'), ...some('installs', 'Creates'), ...some('clues', 'Extracted')],
    [...(isProgram ? [{ value: 'functions' as const, text: 'Disassembly' }, { value: 'compare' as const, text: 'Compare' }] : []), ...some('sections', 'Sections'), ...some('imports', 'Imports'), ...some('exports', 'Exports'), ...some('resources', 'Resources')],
    [...(report.family === 'script' || report.family === 'text' ? [{ value: 'rows' as const, text: 'Text' }] : [{ value: 'texts' as const, text: 'Strings' }]), { value: 'bytes', text: 'Bytes' }],
    [...some('urls', 'URLs'), ...some('addresses', 'IPs'), ...some('keys', 'Keys'), ...some('paths', 'Paths')],
  ].filter(group => group.length > 0) as { value: View; text: string; count?: number }[][];
}
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const tables: Partial<Record<View, Column<any>[]>> = {
  clues: columns.clues, urls: columns.mentions('url'), addresses: columns.mentions('address'), paths: columns.mentions('path'), keys: columns.keys, contents: columns.contents, installs: columns.installs, sections: columns.sections, imports: columns.imports, exports: columns.exports, resources: columns.resources,
};

/** What a file says about itself. It is read and never run. */
export function FileTab({ id, spec, isOn }: { id: string; spec: Spec & { kind: 'file' }; isOn: boolean }) {
  const { path } = spec, isInside = Boolean(spec.inside?.length), inside = spec.inside?.join('/') ?? '';
  const at = useMemo((): At => ({ path, inside: inside ? inside.split('/').map(Number) : [] }), [path, inside]);
  const [found, setFound] = useState<Analysis | null>(null);
  const [view, setView] = useState<View>('about');
  const [error, setError] = useState<string | null>(null);
  // Read again after a password.
  const [turn, setTurn] = useState(0);
  useEffect(() => {
    let isOver = false;
    setMark(id, 'busy');
    api.analyze(at).then(analysis => { if (!isOver) setFound(analysis); }, problem => { if (!isOver) setError(textOf(problem)); }).finally(() => setMark(id, null));
    return () => { isOver = true; };
  }, [id, at, turn]);

  const report = found?.report, name = (spec.name ?? report?.name)?.split(/[\\/]/).pop() || (spec.name ?? path).split(/[\\/]/).pop()!;
  const isSetup = report?.family === 'installer' || report?.facts.some(fact => fact.name === 'Installer');
  const showsSignature = found && !isInside && (found.signature === 'valid' || found.signature === 'invalid' || report?.family === 'program' || report?.family === 'installer');
  const own = { isOn, name: `${name} ${view}` };
  const list = tables[view];
  const openInner = (entry: Entry): void => { if (entry.gap === null) open(insideOf(spec, entry.at, entry.name)); };
  return (
    <div className="flex h-full flex-col">
      <Head icon={isInside ? <PackageOpen aria-hidden className="size-9 text-quiet" strokeWidth={1.25} /> : <AppIcon path={path} className="size-9" />} title={name} hint={report ? <><span>{report.kind}</span><span>{size(report.size)}</span>{showsSignature && <Signed {...found} />}{isInside && <span>In <button type="button" title={path} onClick={() => open({ kind: 'file', path })} className="cursor-pointer underline decoration-edge underline-offset-2 hover:decoration-accent">{path.split('\\').pop()}</button></span>}</> : error ? '' : 'Reading…'}>
        {report && <Button icon={Box} onClick={() => open({ kind: 'sandbox', path, name, ...(spec.inside?.length ? { inside: spec.inside } : {}) })}>Run in sandbox</Button>}
        {!isInside && <>
          {isSetup && <Button icon={PackagePlus} onClick={() => open({ kind: 'install', path, sort: 'installer' })}>Install and record</Button>}
          {isScript(path) && <Button icon={CircleDot} onClick={() => open({ kind: 'install', path, sort: 'script' })}>Record</Button>}
          {path.toLowerCase().endsWith('.exe') && !isSetup && <Button icon={Activity} look="main" onClick={() => open({ kind: 'watch', path, name: running.get()?.find(app => app.path.toLowerCase() === path.toLowerCase())?.name ?? name })}>Watch</Button>}
          <IconButton icon={FolderOpen} label="Show in Explorer" onClick={() => void api.show_path({ path }).catch(problem => setError(textOf(problem)))} />
        </>}
      </Head>
      {error && <p role="alert" className="px-(--pad) py-4 text-warn">{error}</p>}
      {found?.isLocked && <Unlock key={turn} path={path} isAgain={turn > 0} onDone={() => setTurn(turn + 1)} onError={problem => setError(textOf(problem))} />}
      {found && report && <div className="split min-h-0 flex-1">
        <Views value={view} groups={viewsOf(report, found.counts)} onChange={setView} />
        <div className="panel @container flex min-h-0 min-w-0 flex-1 flex-col">
          {view === 'about' && <Overview found={found} />}
          {list && <Table key={view} {...own} source={found.source} tick={found} list={view as List} columns={list} {...(view === 'contents' ? { onOpen: (_: number, entry: Entry) => openInner(entry) } : {})} />}
          {view === 'bytes' && <Bytes at={at} isOn={isOn} />}
          {(view === 'texts' || view === 'functions' || view === 'rows') && <DeeperView key={view} at={at} what={view} {...own} />}
          {view === 'compare' && <Compare at={at} {...own} />}
        </div>
      </div>}
    </div>
  );
}

/** The password stays in memory, and goes to nothing but the reader. */
function Unlock({ path, isAgain, onDone, onError }: { path: string; isAgain: boolean; onDone: () => void; onError: (problem: unknown) => void }) {
  const [password, setPassword] = useState('');
  const [isBusy, setBusy] = useState(false);
  const unlock = (event: FormEvent): void => { event.preventDefault(); setBusy(true); api.unlock({ path, password }).then(onDone, problem => { setBusy(false); onError(problem); }); };
  return <form onSubmit={unlock} className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line px-(--pad) py-(--tool)"><Lock aria-hidden className="size-4 text-quiet" strokeWidth={1.75} /><span className={isAgain ? 'text-warn' : ''}>{isAgain ? 'Still locked' : 'Locked'}</span><input type="text" aria-label="Password" placeholder="Password" value={password} spellCheck={false} autoComplete="off" onChange={event => setPassword(event.target.value)} className="h-8 w-56 rounded-md border border-edge bg-bg px-3 font-mono text-small placeholder:text-quiet" /><Button type="submit" disabled={!password || isBusy}>{isBusy ? 'Opening…' : 'Open'}</Button></form>;
}

function Overview({ found: { report, matches } }: { found: Analysis }) {
  return (
    <div role="region" aria-label="About" tabIndex={0} className="inside min-h-0 flex-1 overflow-y-auto px-(--pad) pb-8">
      {matches.length > 0 && <><h3 className="mt-6 mb-3 flex items-center gap-2 font-semibold"><Scale aria-hidden className="size-4 text-accent" strokeWidth={1.75} />Fits rules</h3>
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-3">{matches.slice(0, 200).map(({ rule, places, inside }, index) => (
          <li key={index} title={rule.description} className="rounded-lg border border-line px-4 py-3"><span className="flex items-center justify-between gap-2"><span className="truncate font-medium">{rule.name}</span><Level level={rule.level} /></span>{inside && <span title={inside} className="copy block truncate text-small">In {inside.split(/[\\/]/).pop()}</span>}<span title={places.map(([name, at, text]) => `${name} at 0x${at.toString(16)}: ${text}`).join('\n')} className="copy block truncate font-mono text-small text-quiet">{places.map(([, , text]) => text).join(', ') || rule.file}</span></li>
        ))}</ul></>}
      {report.abilities.length > 0 && <><h3 className="mt-6 mb-3 flex items-center gap-2 font-semibold"><Zap aria-hidden className="size-4 text-accent" strokeWidth={1.75} />Able to</h3>
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-3">{report.abilities.map(ability => (
          <li key={ability.title} className="rounded-lg border border-line px-4 py-3"><span className="block font-medium">{ability.title}</span><span title={ability.because.join(', ')} className="copy block truncate font-mono text-small text-quiet">{ability.because.join(', ')}</span></li>
        ))}</ul></>}
      {report.gaps.length > 0 && <><h3 className="mt-6 mb-3 flex items-center gap-2 font-semibold"><ShieldAlert aria-hidden className="size-4 text-accent" strokeWidth={1.75} />Not seen</h3><ul className="text-warn">{report.gaps.map(gap => <li key={gap}>{gap}</li>)}</ul></>}
      <dl className="copy mt-6 grid grid-cols-[8rem_1fr] gap-x-6 gap-y-2">{[...report.facts, { name: 'SHA-256', value: report.sha256 }, { name: 'SHA-1', value: report.sha1 }, { name: 'MD5', value: report.md5 }].map((fact, index) => <div key={index} className="contents"><dt className="text-quiet">{fact.name}</dt><dd className="min-w-0 wrap-anywhere">{fact.value}</dd></div>)}</dl>
    </div>
  );
}

const Gaps = ({ all }: { all: string[] }) => all.length > 0 && <p className="shrink-0 border-b border-line px-(--pad) py-1.5 text-small text-warn">{all.join('. ')}</p>;

/** Lists that are only made when somebody looks at them. */
function DeeperView({ at, what, isOn, name }: { at: At; what: Deeper; isOn: boolean; name: string }) {
  const [found, setFound] = useState<Found | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let isOver = false;
    api.deeper({ ...at, what }).then(made => { if (!isOver) setFound(made); }, problem => { if (!isOver) setError(textOf(problem)); });
    return () => { isOver = true; };
  }, [at, what]);
  if (error) return <p role="alert" className="px-(--pad) py-4 text-warn">{error}</p>;
  if (!found) return <p className="px-(--pad) py-4 text-quiet">Reading…</p>;
  const own = { source: found.source, name, isOn };
  return <><Gaps all={found.gaps} />{what === 'functions' ? <Disassembly at={at} {...own} /> : what === 'texts' ? <Table {...own} list="texts" columns={columns.texts} /> : <Table {...own} list="rows" columns={columns.rows} />}</>;
}

/** The functions that another program has too. */
function Compare({ at, isOn, name }: { at: At; isOn: boolean; name: string }) {
  const [found, setFound] = useState<(Compared & { other: string }) | null>(null);
  const [state, setState] = useState<{ isBusy: boolean; error: string | null }>({ isBusy: false, error: null });
  const choose = async (): Promise<void> => {
    try {
      const [other] = await api.pick_files();
      if (!other) return;
      setState({ isBusy: true, error: null });
      setFound(null);
      setFound({ ...await api.compare({ ...at, other }), other });
      setState({ isBusy: false, error: null });
    } catch (problem) { setState({ isBusy: false, error: textOf(problem) }); }
  };
  return <>
    <div className="flex shrink-0 flex-wrap items-center gap-3 border-b border-line px-(--pad) py-2"><Button disabled={state.isBusy} onClick={() => void choose()}>{state.isBusy ? 'Comparing…' : 'Choose program…'}</Button>
      {found && <><span title={found.other} className="min-w-0 truncate">{found.other.split('\\').pop()}</span><span role="status" className="num font-semibold">{found.share}% shared</span></>}</div>
    {state.error && <p role="alert" className="px-(--pad) py-4 text-warn">{state.error}</p>}
    {found && <><Gaps all={found.gaps} /><Table key={found.other} source={found.source} tick={found} list="alike" name={name} isOn={isOn} columns={columns.alike} /></>}
  </>;
}
