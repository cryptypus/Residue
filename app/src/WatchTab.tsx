import { Activity, Box, CircleDot, FileSearch, MemoryStick, Play, Square } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { api, type About, type Seen as Now } from './api';
import { changed, refreshRunning, running } from './lists';
import { Seen } from './Seen';
import { useStore } from './store';
import { open, setMark } from './tabs';
import { AppIcon, Button, Head } from './ui';
import { clock, textOf } from './words';

export function WatchTab({ id, path, name, isFresh, isOn, about }: { id: string; path: string; name: string; isFresh: boolean; isOn: boolean; about: About | null }) {
  const [stage, setStage] = useState<'idle' | 'starting' | 'watching' | 'ended'>('idle');
  const [now, setNow] = useState<Now | null>(null);
  const [error, setError] = useState<string | null>(null);
  const all = useStore(running);
  const isRunning = all?.some(app => app.path.toLowerCase() === path.toLowerCase());
  const crashed = 'crashed with the probe';

  const start = useCallback(async (how: 'join' | 'launch') => {
    setStage('starting');
    setNow(null);
    setError(null);
    try { await (how === 'join' ? api.watch({ source: id, path }) : api.launch({ source: id, path, words: '' })); setStage('watching'); } catch (problem) { setError(textOf(problem)); setStage('idle'); }
  }, [id, path]);
  const stop = useCallback(async () => {
    setStage('ended');
    try { const last = await api.stop({ source: id }); if (last) setNow(last); } catch (problem) { setError(textOf(problem)); }
  }, [id]);
  // The command only asks for it. The watch says when it is done.
  const [isAsked, setAsked] = useState(false);
  const isReading = isAsked || now?.progress?.isReadingMemory === true;
  const readMemory = async (): Promise<void> => {
    setAsked(true);
    try { await api.read_memory({ source: id }); const seen = await api.seen({ source: id }); if (seen) setNow(seen); } catch (problem) { setError(textOf(problem)); }
    setAsked(false);
  };
  const keep = async (): Promise<void> => {
    try { const made = await api.keep({ source: id, name }); changed(); open({ kind: 'recording', recording: made.id, name: made.name }); } catch (problem) { setError(textOf(problem)); }
  };
  useEffect(() => { void refreshRunning(); }, []);
  // Only what was just opened is joined by itself. A tab from last time waits, and nothing is ever started without a click.
  const [isNew, setIsNew] = useState(isFresh);
  useEffect(() => { if (!isNew || isRunning === undefined) return; setIsNew(false); if (isRunning) void start('join'); }, [isNew, isRunning, start]);
  useEffect(() => { setMark(id, stage === 'watching' ? 'live' : stage === 'starting' ? 'busy' : null); }, [id, stage]);
  useEffect(() => {
    if (stage !== 'watching') return;
    let isBusy = false, isOver = false;
    const look = async (): Promise<void> => {
      if (isBusy) return;
      isBusy = true;
      try { const seen = await api.seen({ source: id }); if (!isOver && seen) { setNow(seen); if (seen.progress?.isOver) void stop(); } } catch (problem) { if (!isOver) setError(textOf(problem)); }
      isBusy = false;
    };
    const timer = setInterval(() => void look(), isOn ? 1000 : 4000);
    void look();
    return () => { isOver = true; clearInterval(timer); };
  }, [stage, id, isOn, stop]);

  const time = clock(now?.overview.seconds ?? 0);
  return (
    <div className="flex h-full flex-col">
      <Head icon={<AppIcon path={path} className="size-9" />} title={name} hint={<span role="status" className="flex items-center gap-2">{stage === 'watching' ? <><span aria-hidden className="size-2 rounded-full bg-accent" />Watching {time}</> : stage === 'starting' ? 'Starting…' : stage === 'ended' ? `Stopped after ${time}` : 'Not watched'}</span>}>
        <Button icon={FileSearch} onClick={() => open({ kind: 'file', path })}>Analyze</Button>
        {(stage === 'idle' || stage === 'ended') && <Button icon={Box} onClick={() => open({ kind: 'sandbox', path, name: path.split('\\').pop()! })}>Run in sandbox</Button>}
        {stage === 'watching' && <Button icon={MemoryStick} disabled={isReading} onClick={() => void readMemory()}>{isReading ? 'Reading memory…' : 'Read memory'}</Button>}
        {now && stage === 'ended' && <Button icon={CircleDot} onClick={() => void keep()}>Save recording</Button>}
        {stage === 'watching' || stage === 'starting' ? <Button look="main" icon={Square} disabled={stage === 'starting'} onClick={() => void stop()}>Stop</Button>
          : isRunning ? <Button look="main" icon={Activity} onClick={() => void start('join')}>Watch</Button> : <Button look="main" icon={Play} onClick={() => void start('launch')}>Start and watch</Button>}
      </Head>
      {error && <div role="alert" className="flex flex-wrap items-center gap-3 px-(--pad) pt-4 text-warn"><p>{error}</p>{error.includes(crashed) && <Button className="text-text" onClick={() => void api.trust({ path }).then(() => start(isRunning ? 'join' : 'launch'), problem => setError(textOf(problem)))}>Try again with the probe</Button>}</div>}
      {about && !about.isAdministrator && <p className="flex flex-wrap items-center gap-3 px-(--pad) pt-3 text-quiet">Without administrator rights, only what the app itself does is seen.<Button onClick={() => void api.restart_as_administrator({ what: 'watch', path }).catch(problem => setError(textOf(problem)))}>Restart as administrator</Button></p>}
      {now && <Seen source={id} name={name} overview={now.overview} progress={now.progress} isOn={isOn} />}
    </div>
  );
}
