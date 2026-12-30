import { PanelLeft, PanelRight } from 'lucide-react';
import { useEffect, useState } from 'react';
import { api } from './api';
import { differences } from './columns';
import { recordings } from './lists';
import { useStore } from './store';
import { Table } from './Table';
import { jump, open } from './tabs';
import type { Balance } from './types/Balance';
import type { Brief } from './types/Brief';
import type { Difference } from './types/Difference';
import type { Recording } from './types/Recording';
import { Choice, IconButton } from './ui';
import { clock, count, moment, textOf } from './words';

/** Two recordings side by side. */
export function CompareTab({ id, left, right, isOn }: { id: string; left: string; right: string; isOn: boolean }) {
  const [balance, setBalance] = useState<Balance | null>(null);
  const [briefs, setBriefs] = useState<(Brief | null)[]>([null, null]);
  const [whose, setWhose] = useState<'left' | 'right' | 'both'>('right');
  const [error, setError] = useState<string | null>(null);
  const all = useStore(recordings);
  useEffect(() => {
    let isOver = false;
    api.compare_runs({ source: id, left, right }).then(found => { if (!isOver) { setBalance(found); setWhose(found.right ? 'right' : found.left ? 'left' : 'both'); } }, problem => { if (!isOver) setError(textOf(problem)); });
    void Promise.all([left, right].map(id => api.summarize({ id }).catch(() => null))).then(found => { if (!isOver) setBriefs(found); });
    return () => { isOver = true; };
  }, [id, left, right]);
  const sides = [left, right].map(id => all?.find(item => item.id === id));
  const go = (recording: Recording | undefined, step: number | null): void => { if (!recording || step === null) return; jump(recording.id, step); open({ kind: 'recording', recording: recording.id, name: recording.name }); };
  const names = { left: 'Only left', right: 'Only right', both: 'Both' };
  return (
    <div className="flex h-full flex-col">
      <div className="grid shrink-0 grid-cols-2 divide-x divide-line border-b border-line">{sides.map((recording, place) => (
        <section key={place} aria-label={place ? 'Right' : 'Left'} className="min-w-0 px-(--pad) py-(--tool)">
          <h2 className="truncate text-title font-semibold" title={recording?.name}>{recording?.name || (all ? 'Deleted' : '')}</h2>
          <p className="num flex flex-wrap gap-x-4 text-quiet">{recording && <span>{moment(recording.started)}</span>}{briefs[place] && <><span>{clock(briefs[place].seconds)}</span><span>{count(briefs[place].steps, 'step')}</span><span>{count(briefs[place].processes, 'process', 'processes')}</span></>}{balance && <span className="text-text">Risk {place ? balance.rightScore : balance.leftScore} / 10</span>}</p>
        </section>
      ))}</div>
      {error ? <p role="alert" className="px-(--pad) py-(--tool) text-warn">{error}</p> : !balance ? <p role="status" className="px-(--pad) py-(--tool) text-quiet">Comparing…</p> : <>
        {balance.isCut && <p className="px-(--pad) pt-2 text-small text-warn">Too many different things, not all are compared</p>}
        <Table key={whose} source={id} list="differences" name="Differences" columns={differences.filter(column => whose === 'both' || column.id !== (whose === 'left' ? 'right' : 'left'))} isOn={isOn} tick={balance} always={[{ field: 'whose', value: whose }]}
          left={<Choice label="Whose" value={whose} onChange={setWhose} options={(['left', 'right', 'both'] as const).map(value => ({ value, text: <>{names[value]}<span className="num font-normal text-quiet"> {balance[value].toLocaleString()}</span></> }))} />}
          onOpen={(_, row: Difference) => go(sides[row.rightStep === null ? 0 : 1], row.rightStep ?? row.leftStep)}
          actions={(row: Difference) => <>{row.leftStep !== null && <IconButton icon={PanelLeft} label="Show in the left one" className="size-7!" onClick={() => go(sides[0], row.leftStep)} />}{row.rightStep !== null && <IconButton icon={PanelRight} label="Show in the right one" className="size-7!" onClick={() => go(sides[1], row.rightStep)} />}</>} />
      </>}
    </div>
  );
}
