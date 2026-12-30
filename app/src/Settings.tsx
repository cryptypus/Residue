import { useState } from 'react';
import type { About } from './api';
import { Appearance, Shortcuts } from './Appearance';
import { consoleOn, setConsole } from './console';
import { Machine } from './Machine';
import { MenuEntries } from './SetupTab';
import { createStore, remember, remembered, useStore } from './store';
import { open } from './tabs';
import { Button, Check, Views } from './ui';
import { welcomeAgain } from './Welcome';
import { textOf } from './words';

type Page = 'general' | 'look' | 'keys' | 'sandbox';
const page = createStore<Page>('general');
export const openSettings = (at: Page): void => { page.set(() => at); open({ kind: 'settings' }); };

export function Settings({ about }: { about: About | null }) {
  const at = useStore(page);
  const [restore, setRestore] = useState(() => remembered('restore', true)), [animates, setAnimates] = useState(() => remembered('animates', true));
  const isConsole = useStore(consoleOn);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="flex h-full flex-col">
      <div className="panel shrink-0 border-b border-line px-(--pad) py-4"><h2 className="text-title font-semibold">Settings</h2></div>
      <div className="split min-h-0 flex-1"><Views value={at} groups={[[{ value: 'general', text: 'General' }, { value: 'look', text: 'Appearance' }, { value: 'keys', text: 'Shortcuts' }, { value: 'sandbox', text: 'Sandbox' }]]} onChange={next => page.set(() => next)} />
        <div role="region" aria-label="Settings" tabIndex={0} className="panel inside min-h-0 min-w-0 flex-1 overflow-y-auto px-(--pad) py-6"><div className="max-w-5xl">
          {at === 'general' && <><div className="space-y-3">
            <h3 className="font-semibold">Right-click menu</h3><MenuEntries onError={problem => setError(textOf(problem))} /><h3 className="pt-4 font-semibold">Start</h3>
            <label className="flex items-center gap-3"><Check label="Reopen tabs" checked={restore} onChange={on => { remember('restore', on); setRestore(on); }} />Reopen tabs</label>
            <label className="flex w-fit items-center gap-3"><Check label="Animation at the start" checked={animates} onChange={on => { remember('animates', on); setAnimates(on); }} />Animation at the start</label>
            <h3 className="pt-4 font-semibold">Diagnostics</h3>
            <label className="flex w-fit items-center gap-3"><Check label="Show console" checked={isConsole} onChange={on => { void setConsole(on).catch(problem => setError(textOf(problem))); }} />Show console</label></div>
            <div className="mt-6"><Button onClick={welcomeAgain}>Start the setup again</Button></div>
            {error && <p role="alert" className="mt-4 text-warn">{error}</p>}
            {about && <p className="num mt-8 text-small text-quiet">Residue {about.version}</p>}</>}
          {at === 'look' && <Appearance />}
          {at === 'keys' && <Shortcuts />}
          {at === 'sandbox' && <div className="*:*:first:mt-0"><Machine /></div>}
        </div></div></div>
    </div>
  );
}
