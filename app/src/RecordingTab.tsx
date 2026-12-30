import { Copy, FileDigit, FolderOpen, FolderTree, KeyRound, PackageOpen, ShieldCheck, Trash2, Undo2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { RecordingTools } from './About';
import { api, type About, type Seen as Now } from './api';
import { changes as changeColumns, searched } from './columns';
import { changed, recordings } from './lists';
import { RunView } from './RunView';
import { Seen } from './Seen';
import { useStore } from './store';
import { Table } from './Table';
import { close, jumps, setMark } from './tabs';
import type { Item } from './types/Item';
import type { Owner } from './types/Owner';
import type { Recording } from './types/Recording';
import type { Summary } from './types/Summary';
import { Button, Choice, Figure, Head, IconButton } from './ui';
import { canGo, clock, count, isForAll, isLeft, isUninstallEntry, moment, size, textOf } from './words';

/** Reading the PC takes about half a minute. The number shows that something happens. */
export function Reading() {
  const [read, setRead] = useState(0);
  useEffect(() => { const timer = setInterval(() => void api.progress().then(setRead, () => {}), 250); return () => clearInterval(timer); }, []);
  return (
    <div role="status" className="arrive mt-6 w-80">
      <div aria-hidden className="h-1 overflow-hidden rounded-full bg-line"><div className="sweep h-full w-1/4 rounded-full bg-accent" /></div>
      <p className="num mt-2 text-quiet">Reading this PC… {read > 0 && read.toLocaleString()}</p>
    </div>
  );
}

export function RecordingTab({ id, recording, about, isOn }: { id: string; recording: string; about: About | null; isOn: boolean }) {
  const all = useStore(recordings);
  const found = all?.find(item => item.id === recording);
  if (!all) return null;
  if (!found) return <div className="p-8"><h2 className="text-title font-semibold">Deleted</h2></div>;
  if (found.sandbox || found.isWatch && found.stage === 'finished') return <RunView key="sandbox" recording={found} tab={id} isOn={isOn} />;
  return found.stage === 'started' ? <Started key="started" tab={id} recording={found} isOn={isOn} /> : <Finished key="finished" recording={found} tab={id} about={about} isOn={isOn} />;
}

function Started({ tab, recording, isOn }: { tab: string; recording: Recording; isOn: boolean }) {
  const [now, setNow] = useState<Now | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const id = recording.id, isLive = now !== null && !now.progress?.isOver;
  useEffect(() => { setMark(tab, busy ? 'busy' : isLive ? 'live' : null); return () => setMark(tab, null); }, [tab, busy, isLive]);
  useEffect(() => {
    if (busy) return;
    let isAsked = false, isOver = false;
    const look = (): void => { if (isAsked) return; isAsked = true; api.seen({ source: id }).then(seen => { if (!isOver && seen) setNow(seen); }, () => {}).finally(() => { isAsked = false; }); };
    const timer = setInterval(look, isOn ? 1000 : 4000);
    look();
    return () => { isOver = true; clearInterval(timer); };
  }, [id, isOn, busy]);
  const run = async (work: () => Promise<unknown>, after?: () => void): Promise<void> => {
    setBusy(true);
    setError(null);
    try { await work(); changed(); after?.(); } catch (problem) { setError(textOf(problem)); setBusy(false); }
  };
  const plan = recording.plan, isOver = now?.progress?.isOver === true;
  // Once, so that a problem is not tried again and again.
  const wasFinished = useRef(false);
  useEffect(() => { if (!isOver || !plan?.finishes || wasFinished.current) return; wasFinished.current = true; void run(() => api.finish({ id })); });
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title={recording.name} hint={<span role="status" className="flex items-center gap-2"><span aria-hidden className="size-2 rounded-full bg-accent" />{isOver ? 'It has ended' : isLive && (plan?.sort ?? 'installer') === 'installer' ? 'Installing' : 'Recording'}{isLive && plan && plan.seconds > 0 && <span className="num">{clock(Math.max(0, plan.seconds - now.overview.seconds))} left</span>}</span>}>
        <Button look="quiet" disabled={busy} onClick={() => void run(() => api.forget({ id }), () => close(tab))}>Discard</Button>
        <Button look="main" disabled={busy} onClick={() => void run(() => api.finish({ id }))}>Finish</Button>
      </Head>
      {error && <p role="alert" className="px-(--pad) pt-4 text-warn">{error}</p>}
      {busy ? !recording.isWatch && <div className="px-(--pad)"><Reading /></div> : now ? <Seen source={id} name={recording.name} overview={now.overview} progress={now.progress} isOn={isOn} /> : <p className="p-5">Install it, open it once, then finish.</p>}
    </div>
  );
}

function Finished({ tab, recording, about, isOn }: { tab: string; recording: Recording; about: About | null; isOn: boolean }) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [removals, setRemovals] = useState<Summary[]>([]);
  const [live, setLive] = useState<Now | null>(null);
  const [view, setView] = useState<Owner | 'seen'>('program');
  const [skipped, setSkipped] = useState<ReadonlySet<number>>(new Set());
  const [extra, setExtra] = useState<ReadonlySet<number>>(new Set());
  const [asking, setAsking] = useState<'remove' | 'forget' | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const id = recording.id;

  const refresh = useCallback(async () => {
    const [found, past] = await Promise.all([api.look({ id }), api.removals()]);
    setItems(found);
    setRemovals(past.filter(item => item.recording === id && item.state !== 'restored'));
  }, [id]);
  // A script has no name that its files would share. What is there is shown first.
  const wasShown = useRef(false);
  useEffect(() => { if (!items || wasShown.current) return; wasShown.current = true; if (recording.plan && !items.some(item => item.owner === 'program') && items.some(item => item.owner === 'unsure')) setView('unsure'); }, [items, recording.plan]);
  useEffect(() => { refresh().catch(problem => setError(textOf(problem))); }, [refresh]);
  useEffect(() => { if (recording.hasActivity) api.recorded({ id }).then(setLive, () => {}); }, [id, recording.hasActivity]);
  const to = useStore(jumps);
  useEffect(() => { if (to?.recording === id && live) setView('seen'); }, [to, id, live]);
  // An uninstaller runs in its own window. Coming back is the moment to look again.
  useEffect(() => {
    if (!isOn) return;
    const look = (): void => void refresh().catch(() => {});
    window.addEventListener('focus', look);
    return () => window.removeEventListener('focus', look);
  }, [refresh, isOn]);
  useEffect(() => { setMark(tab, busy ? 'busy' : null); }, [tab, busy]);

  const mine = useMemo(() => (items ?? []).filter(item => item.owner === 'program'), [items]);
  /** The program's own things are chosen from the start, everything else only by hand. */
  const isPicked = useCallback((item: Item): boolean => canGo(item) && (item.owner === 'program' ? !skipped.has(item.index) : extra.has(item.index)), [skipped, extra]);
  const picked = useMemo(() => (items ?? []).filter(isPicked), [items, isPicked]);
  const pick = (indexes: number[], on: boolean): void => {
    const alter = (set: ReadonlySet<number>, add: boolean, owned: boolean): Set<number> => {
      const next = new Set(set);
      for (const index of indexes) if ((items![index]!.owner === 'program') === owned) { if (add) next.add(index); else next.delete(index); }
      return next;
    };
    setSkipped(set => alter(set, !on, true));
    setExtra(set => alter(set, on, false));
  };
  const run = async (work: () => Promise<unknown>): Promise<void> => {
    setBusy(true);
    setError(null);
    setAsking(null);
    try { await work(); await refresh(); changed(); } catch (problem) { setError(textOf(problem)); }
    setBusy(false);
  };

  if (!items) return error ? <p role="alert" className="p-6 text-warn">{error}</p> : null;
  const isInstalled = mine.some(item => isUninstallEntry(item) && item.isStillThere);
  const left = mine.filter(isLeft);
  const files = mine.filter(item => item.kind === 'folder' || item.kind === 'file'), keys = mine.filter(item => item.kind === 'key' || item.kind === 'value');
  const amount = (some: Item[]): number => some.reduce((sum, item) => sum + Math.max(1, item.contents), 0);
  const back = picked.filter(item => item.canRevert).length, gone = picked.length - back;
  const doing = [gone > 0 || back === 0 ? `Remove ${count(gone, recording.isByHand ? 'item' : 'leftover')}` : '', back > 0 ? `${gone > 0 ? 'revert' : 'Revert'} ${count(back, 'setting')}` : ''].filter(Boolean).join(', ');
  /** Half of an app is worse than all of it, so rights come first. */
  const waitsForRights = recording.isByHand && isInstalled && about?.isAdministrator === false && picked.some(isForAll);
  const wasSearched = items.some(item => item.certainty !== null);
  const needsRights = removals.some(item => item.problems.some(problem => problem.why.startsWith('Needs administrator')));
  const views = ([['program', recording.name || 'Program'], ['unsure', 'Unsure'], ['background', 'Background']] as const).filter(([value]) => value !== 'background' || !wasSearched).map(([value, text]): { value: Owner | 'seen'; text: React.ReactNode } => ({ value, text: <><span className="inline-block max-w-40 truncate align-bottom">{text}</span> <span className="num font-normal text-quiet">{items.filter(item => item.owner === value).length.toLocaleString()}</span></> }));
  if (live) views.push({ value: 'seen', text: 'Live' });
  const choice = <Choice label="Whose changes" value={view} onChange={setView} options={views} />;

  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title={recording.name || 'Unnamed'} hint={<><span>{moment(recording.started)}</span>{recording.unreadable > 0 && <span title="Residue could not look into these places">{count(recording.unreadable, 'place')} not readable</span>}</>}>
        {asking === 'remove' ? (
          <span className="arrive flex flex-wrap items-center gap-2"><span className={isInstalled ? 'text-warn' : ''}>{waitsForRights ? 'Needs administrator rights.' : isInstalled && !recording.isByHand ? `${recording.name} is still installed.` : `${doing}?`}</span>
            {waitsForRights && <Button autoFocus look="main" onClick={() => void api.restart_as_administrator().catch(problem => setError(textOf(problem)))}>Restart as administrator</Button>}
            <Button autoFocus={!waitsForRights} look={waitsForRights ? 'normal' : 'main'} onClick={() => void run(() => api.remove({ id, indexes: picked.map(item => item.index) }))}>{waitsForRights || isInstalled && !recording.isByHand ? 'Remove anyway' : gone > 0 ? 'Remove' : 'Revert'}</Button><Button onClick={() => setAsking(null)}>Cancel</Button></span>
        ) : asking === 'forget' ? <span className="arrive flex gap-2"><Button autoFocus onClick={() => void api.forget({ id }).then(() => { changed(); close(tab); }, problem => setError(textOf(problem)))}>Delete recording</Button><Button look="quiet" onClick={() => setAsking(null)}>Keep</Button></span>
        : <>{isInstalled && !recording.isByHand ? <>{picked.length > 0 && <Button look="quiet" disabled={busy} onClick={() => setAsking('remove')}>Remove {picked.length} by hand…</Button>}<Button look="main" onClick={() => void api.open_installed_apps()}>Uninstall in Settings</Button></>
          : left.length > 0 || picked.length > 0 ? <Button look="main" disabled={busy || picked.length === 0} onClick={() => setAsking('remove')}>{busy ? 'Working…' : `${doing}…`}</Button>
          : <p className="flex items-center gap-2"><ShieldCheck aria-hidden className="size-4" strokeWidth={1.75} />Nothing left</p>}
          <RecordingTools recording={recording} onProblem={problem => setError(textOf(problem))} />
          <IconButton icon={Trash2} label="Delete recording" onClick={() => setAsking('forget')} /></>}
      </Head>
      {error && <p role="alert" className="px-(--pad) pt-3 text-warn">{error}</p>}
      {(removals.length > 0) && <div className="max-h-40 shrink-0 overflow-y-auto px-(--pad)">
        {removals.map(removal => <Removed key={removal.id} removal={removal} busy={busy} onUndo={() => void run(() => api.restore({ id: removal.id }))} onDiscard={() => void run(() => api.discard({ id: removal.id }))} />)}
        {needsRights && !about?.isAdministrator && <Button className="mt-2" onClick={() => void api.restart_as_administrator().catch(problem => setError(textOf(problem)))}>Restart as administrator</Button>}
      </div>}
      {view === 'seen' ? <><div className="shrink-0 border-b border-line px-(--pad) py-(--tool)">{choice}</div><Seen source={id} name={recording.name} overview={live?.overview ?? null} progress={live?.progress ?? null} isOn={isOn} /></> : <>
        <ul aria-label="Summary" className="tight num flex shrink-0 flex-wrap gap-x-14 gap-y-4 border-b border-line px-(--pad) py-5">
          <Figure icon={FolderTree} value={amount(files).toLocaleString()} text="files" /><Figure icon={FileDigit} value={size(files.reduce((sum, item) => sum + item.bytes, 0))} text="size" />
          <Figure icon={KeyRound} value={amount(keys).toLocaleString()} text="registry" /><Figure icon={PackageOpen} value={`${left.length} of ${mine.length}`} text="still here" />
        </ul>
        <Table key={view} source={`changes:${id}`} list="changes" name={`${recording.name} changes`} columns={wasSearched ? searched : changeColumns} isOn={isOn} tick={items} always={[{ field: 'owner', value: view }]} left={choice}
          checks={{ isOn: index => isPicked(items[index]!), can: index => canGo(items[index]!), set: pick }}
          actions={(item: Item) => (item.kind === 'file' || item.kind === 'folder') && item.isStillThere && <IconButton icon={FolderOpen} label={`Show ${item.path} in Explorer`} className="size-7!" onClick={() => void api.show_path({ path: item.path }).catch(problem => setError(textOf(problem)))} />} />
      </>}
    </div>
  );
}

function Removed({ removal, busy, onUndo, onDiscard }: { removal: Summary; busy: boolean; onUndo: () => void; onDiscard: () => void }) {
  const [asking, setAsking] = useState(false);
  return (
    <div role="status" className="arrive mt-3 rounded-md border border-line bg-bg px-4 py-2">
      <div className="flex flex-wrap items-center gap-2"><Copy aria-hidden className="size-4 text-quiet" strokeWidth={1.75} />
        <span className="num flex-1">{removal.state === 'removing' ? 'Interrupted' : 'Removed'} {moment(removal.at).replace('Today', 'today')}: {count(removal.files, 'file')}, {count(removal.values, 'registry value')}</span>
        {asking ? <><Button disabled={busy} onClick={onDiscard}>Delete for good</Button><Button look="quiet" onClick={() => setAsking(false)}>Keep</Button></>
          : <><Button icon={Undo2} disabled={busy} onClick={onUndo}>Undo</Button><IconButton icon={Trash2} label="Delete the backup" onClick={() => setAsking(true)} /></>}
      </div>
      {removal.problems.length > 0 && <ul className="mt-1 text-small text-warn">{removal.problems.map(problem => <li key={problem.path} className="truncate" title={problem.path}>{problem.path.split('\\').pop()}: {problem.why}</li>)}</ul>}
    </div>
  );
}
