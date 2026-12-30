import { FolderOpen, Play, RefreshCw } from 'lucide-react';
import { useEffect, useState } from 'react';
import { api } from './api';
import { rules as columns, tried } from './columns';
import { Table } from './Table';
import { open } from './tabs';
import type { Rule } from './types/Rule';
import type { Tried } from './types/Tried';
import { Button, Choice, Head } from './ui';
import { count, textOf } from './words';

/** What turns steps into findings. */
export function RulesTab({ isOn }: { isOn: boolean }) {
  const [rules, setRules] = useState<Rule[] | null>(null);
  const [view, setView] = useState<'rules' | 'tried'>('rules');
  const [found, setFound] = useState<{ turn: number; count: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async (work: () => Promise<unknown>): Promise<void> => {
    setBusy(true);
    setError(null);
    try { await work(); } catch (problem) { setError(textOf(problem)); }
    setBusy(false);
  };
  const load = async (again: boolean): Promise<void> => setRules(await api.rules({ again }));
  useEffect(() => { void run(() => load(false)); }, []);
  const set = (indexes: number[], on: boolean): void => void run(async () => {
    const ids = indexes.map(index => rules![index]!).filter(rule => rule.isOn !== on).map(rule => rule.id);
    if (!ids.length) return;
    await api.set_rules({ ids, on });
    await load(false);
  });
  const left = <Choice label="View" value={view} onChange={setView} options={[{ value: 'rules', text: <>Rules{rules && <span className="num font-normal text-quiet"> {rules.length}</span>}</> }, ...(found ? [{ value: 'tried' as const, text: <>In recordings<span className="num font-normal text-quiet"> {found.count.toLocaleString()}</span></> }] : [])]} />;
  const broken = rules?.filter(rule => rule.problem).length ?? 0;
  return (
    <div className="flex h-full flex-col">
      <Head icon={null} title="Rules" hint={rules ? <><span>{rules.filter(rule => rule.isOn && !rule.problem).length} on</span>{broken > 0 && <span className="text-warn">{count(broken, 'rule')} broken</span>}</> : ''}>
        <Button icon={FolderOpen} title="Sigma, YARA and your own" onClick={() => void run(() => api.show_rules())}>Your rules</Button>
        <Button icon={RefreshCw} disabled={busy} onClick={() => void run(() => load(true))}>Reload</Button>
        <Button icon={Play} look="main" disabled={busy} onClick={() => void run(async () => { const number = await api.try_rules(); setFound(now => ({ turn: (now?.turn ?? 0) + 1, count: number })); setView('tried'); })}>Test on recordings</Button>
      </Head>
      {error && <p role="alert" className="px-(--pad) py-(--tool) text-warn">{error}</p>}
      {rules && view === 'rules' && <Table key={view} source="rules" list="rules" name="Rules" columns={columns} isOn={isOn} tick={rules} left={left} checks={{ isOn: index => rules[index]?.isOn ?? false, can: () => !busy, set }} />}
      {found && view === 'tried' && <Table key={view} source="tried" list="tried" name="Rules in recordings" columns={tried} isOn={isOn} tick={found} left={left} onOpen={(_, row: Tried) => open({ kind: 'recording', recording: row.recording, name: row.name })} />}
    </div>
  );
}
