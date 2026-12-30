import { GitCompare, Play, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { Describe } from './About';
import { api } from './api';
import { bundles, hits, past } from './columns';
import { changed, recordings } from './lists';
import { remember, remembered, useStore } from './store';
import { Table } from './Table';
import { jump, open, pendingQuestion } from './tabs';
import type { Asked } from './types/Asked';
import type { Bundle } from './types/Bundle';
import type { Hit } from './types/Hit';
import type { Listed } from './types/Listed';
import { Button, Choice, Head, IconButton, Level, Pane } from './ui';
import { clock, count, moment, narrowed, size, textOf } from './words';

const example = 'process:setup.exe action:write path:*.dll | group by folder';

/** All recordings, and one question for all of them. */
export function PastTab({ isOn }: { isOn: boolean }) {
  const [all, setAll] = useState<Listed[] | null>(null);
  const [missing, setMissing] = useState(0);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [shown, setShown] = useState<string | null>(null);
  const [question, setQuestion] = useState('');
  const [old, setOld] = useState(() => remembered<string[]>('questions', []));
  const [asked, setAsked] = useState<{ turn: number; text: string; answer: Asked } | null>(null);
  const [view, setView] = useState<'recordings' | 'asked'>('recordings');
  const [busy, setBusy] = useState(false);
  const [isSure, setIsSure] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const known = useStore(recordings);
  const failed = useRef(new Set<string>());

  const load = useCallback(async () => { const found = await api.all_recordings(); setAll(found); return found; }, []);
  // What each one came to is worked out one after another, and shown as it comes.
  useEffect(() => {
    if (!isOn) return;
    let isOver = false;
    void (async () => {
      const waiting = (await load()).filter(item => !item.summary && item.stage === 'finished' && !failed.current.has(item.id));
      for (let place = 0, last = performance.now(); place < waiting.length && !isOver; place++) {
        setMissing(waiting.length - place);
        await api.summarize({ id: waiting[place]!.id }).catch(() => failed.current.add(waiting[place]!.id));
        if (!isOver && (place === waiting.length - 1 || performance.now() - last > 1000)) { await load(); last = performance.now(); }
      }
      if (!isOver) setMissing(0);
    })().catch(problem => { if (!isOver) setError(textOf(problem)); });
    return () => { isOver = true; };
  }, [isOn, known, load]);

  const ask = async (text: string): Promise<void> => {
    if (!text.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      const answer = await api.ask({ text });
      setAsked(now => ({ turn: (now?.turn ?? 0) + 1, text, answer }));
      setView('asked');
      setOld(now => { const next = [text, ...now.filter(item => item !== text)].slice(0, 20); remember('questions', next); return next; });
    } catch (problem) { setError(textOf(problem)); }
    setBusy(false);
  };
  const goRef = useRef((text: string) => { setQuestion(text); void ask(text); });
  goRef.current = (text: string): void => { setQuestion(text); void ask(text); };
  const go = (text: string): void => goRef.current(text);
  const queued = useStore(pendingQuestion);
  useEffect(() => {
    if (!isOn || !queued) return;
    pendingQuestion.set(() => null);
    goRef.current(queued);
  }, [isOn, queued]);
  const some = (all ?? []).filter(item => picked.has(item.id)), opened = all?.findIndex(item => item.id === shown) ?? -1, about = all?.[opened];
  const left = <Choice label="View" value={view} onChange={setView} options={[{ value: 'recordings', text: <>Recordings{all && <span className="num font-normal text-quiet"> {all.length.toLocaleString()}</span>}</> }, ...(asked ? [{ value: 'asked' as const, text: <>Found<span className="num font-normal text-quiet"> {asked.answer.steps.toLocaleString()}</span></> }] : [])]} />;
  const compare = (): void => { const [newer, older] = some as [Listed, Listed]; open({ kind: 'compare', left: older.id, right: newer.id, name: `${older.name} / ${newer.name}` }); };
  const remove = async (): Promise<void> => {
    setIsSure(false);
    try { for (const { id } of some) await api.forget({ id }); setPicked(new Set()); setShown(null); } catch (problem) { setError(textOf(problem)); }
    changed();
  };
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title="Recordings" hint={<span role="status">{missing > 0 ? `Reading ${count(missing, 'recording')}…` : all ? some.length ? `${some.length} picked` : `${size(all.reduce((sum, item) => sum + (item.summary?.size ?? 0), 0))}` : ''}</span>}>
        {isSure ? <span className="arrive flex gap-2"><Button autoFocus onClick={() => void remove()}>Delete {count(some.length, 'recording')}</Button><Button look="quiet" onClick={() => setIsSure(false)}>Keep</Button></span> : <>
          {some.length > 0 && <IconButton icon={Trash2} label={`Delete ${count(some.length, 'recording')}`} onClick={() => setIsSure(true)} />}
          <Button icon={GitCompare} disabled={some.length !== 2} title={some.length === 2 ? undefined : 'Pick two'} onClick={compare}>Compare</Button></>}
      </Head>
      <form onSubmit={(event: FormEvent) => { event.preventDefault(); void ask(question); }} className="flex shrink-0 items-center gap-2 border-b border-line px-(--pad) py-(--tool)">
        <input type="text" aria-label="Question for all recordings" list="questions" value={question} spellCheck={false} placeholder={example} onChange={event => setQuestion(event.target.value)} className="h-9 min-w-0 flex-1 rounded-md border border-edge bg-bg px-3 font-mono text-small placeholder:text-quiet" />
        <datalist id="questions">{[...old, example, 'kind:network | group by host', 'action:startedProcess | group by name', 'tag:installer result:failed', 'tag:stealer OR tag:ransomware', 'domain:example.com from:2026-01-01', 'score:>7 AND NOT in:pc'].filter((text, place, every) => every.indexOf(text) === place).map(text => <option key={text} value={text} />)}</datalist>
        <Button icon={Play} look="main" type="submit" disabled={busy || !question.trim()} className="h-9">{busy ? 'Asking…' : 'Ask'}</Button>
      </form>
      {error && <p role="alert" className="px-(--pad) py-(--tool) text-warn">{error}</p>}
      {view === 'asked' && asked && <p role="status" className="num flex shrink-0 flex-wrap gap-x-4 px-(--pad) pt-2 text-small text-quiet"><span>{count(asked.answer.steps, 'step')} in {asked.answer.fitting} of {count(asked.answer.searched, 'recording')}</span>{asked.answer.skipped > 0 && <span>{asked.answer.skipped} without a timeline</span>}{asked.answer.isCut && <span className="text-warn">Not all of them are listed</span>}</p>}
      {all && view === 'recordings' && <Table key={view} source="recordings" list="recordings" name="Recordings" columns={past} isOn={isOn} tick={all} left={left} opened={opened < 0 ? null : opened}
        checks={{ isOn: index => picked.has(all[index]?.id ?? ''), can: () => true, set: (indexes, on) => setPicked(now => { const next = new Set(now); for (const index of indexes) { const id = all[index]!.id; if (on) next.add(id); else next.delete(id); } return next; }) }}
        onOpen={(_, item: Listed) => setShown(item.id)} actions={(item: Listed) => <IconButton icon={Play} label={`Open ${item.name}`} className="size-7!" onClick={() => open({ kind: 'recording', recording: item.id, name: item.name })} />}
        aside={about && <Pane title={about.name || 'Unnamed'} onClose={() => setShown(null)}>
          <Button look="main" onClick={() => open({ kind: 'recording', recording: about.id, name: about.name })}>Open</Button>
          <dl className="num mt-4 grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1">
            {([['Risk', about.summary?.score != null && <Level level={about.summary.score >= 7 ? 'high' : about.summary.score >= 4 ? 'medium' : about.summary.score > 0 ? 'low' : 'info'} text={`${about.summary.score} / 10`} />], ['Started', moment(about.started)], ['Duration', about.summary && clock(about.summary.seconds)], ['Steps', about.summary?.steps.toLocaleString()], ['Lost', about.summary?.lost ? <span className="text-warn">{about.summary.lost.toLocaleString()}</span> : null], ['Processes', about.summary?.processes], ['Size', about.summary && size(about.summary.size)], ['Machine', about.sandbox?.machine], ['Network', about.sandbox?.network], ['SHA-256', about.sandbox && <span className="font-mono">{about.sandbox.sha256}</span>]] as const).map(([name, value]) => value ? <div key={name} className="contents"><dt className="text-quiet">{name}</dt><dd className="min-w-0 wrap-anywhere">{value}</dd></div> : null)}
          </dl>
          {about.summary && about.summary.techniques.length > 0 && <><h4 className="mt-4 mb-1 font-semibold">ATT&CK</h4><ul>{about.summary.techniques.map(name => <li key={name}>{name}</li>)}</ul></>}
          <div className="mt-4"><Describe key={`${about.id} ${about.name} ${about.tags} ${about.note}`} recording={about} /></div>
        </Pane>} />}
      {asked && view === 'asked' && (asked.answer.by
        ? <Table key={asked.turn} source="asked" list="bundles" name="Found" columns={bundles} isOn={isOn} tick={asked} left={left} onOpen={(_, bundle: Bundle) => go(narrowed(asked.text, asked.answer.by!, bundle.name))} />
        : <Table key={asked.turn} source="asked" list="hits" name="Found" columns={hits} isOn={isOn} tick={asked} left={left} onOpen={(_, hit: Hit) => { jump(hit.recording, hit.step); open({ kind: 'recording', recording: hit.recording, name: hit.name }); }} />)}
    </div>
  );
}
