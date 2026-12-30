import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { api, type MenuEntry } from './api';
import { Extras, LayoutCards, Parts, ThemeCards } from './Appearance';
import { arriving, share } from './arrival';
import { Frame } from './Frame';
import { Mark } from './Loading';
import { Question, questions, useRun, type Page } from './SandboxSetup';
import { createStore, remember, remembered, useStore } from './store';
import { isPopped } from './tabs';
import { Button, Check } from './ui';
import { HyperV, Line, useSandboxes, useWindows, WindowsFields } from './Windows';
import { textOf } from './words';

/** Asked once, at the first start, before anything else is seen. */
export const isWelcoming = createStore(!isPopped && !remembered('onboarded', false));
export const welcomeAgain = (): void => { remember('welcomeAt', 'hello'); isWelcoming.set(() => true); };

type Step = 'hello' | 'design' | 'colours' | 'feel' | 'menu' | 'sandbox' | Exclude<Page, 'ready'> | 'done';
const runs: Step[] = ['style', 'internet', 'run', 'disguise'];
const titles: Record<Step, string> = { hello: 'Welcome to Residue', design: 'Which design do you like?', colours: 'Which colours?', feel: 'How should it be?', menu: 'Right-click a file to…', sandbox: 'Set up a sandbox?', style: 'How thorough should a run be?', internet: questions.internet, run: questions.run, disguise: questions.disguise, done: 'All set' };
const entries: [MenuEntry, string, string][] = [['analyze', 'Analyze with Residue', 'Inspects the file’s contents, signature, links and clues without running it.'], ['sandbox', 'Run in sandbox', 'Opens the file in the sandbox to run and record what it does.']];

export function Welcome() {
  const [step, setStep] = useState<Step>(() => { const old = remembered<Step>('welcomeAt', 'hello'); return old in titles ? old : 'hello'; });
  const [way, setWay] = useState(1), [error, setError] = useState<string | null>(null), [isBusy, setBusy] = useState(false);
  const problem = (why: unknown): void => setError(textOf(why));
  const { there, look } = useSandboxes(problem), now = useStore(arriving), form = useWindows(problem), run = useRun(there, true);
  const [wants, setWants] = useState(() => remembered('wantsSandbox', true));
  const [menu, setMenu] = useState<Record<MenuEntry, boolean>>({ analyze: true, sandbox: true });
  // Both at first. Asked again, it starts from what is there.
  const [isAgain] = useState(() => remembered('onboarded', false));
  useEffect(() => { if (isAgain) void Promise.all(entries.map(([entry]) => api.menu_is_on({ entry }))).then(([analyze, sandbox]) => setMenu({ analyze: analyze!, sandbox: sandbox! }), () => {}); }, [isAgain]);
  const [reopens, setReopens] = useState(() => remembered('restore', true)), [animates, setAnimates] = useState(() => remembered('animates', true));
  const isThere = (there?.machines.length ?? 0) > 0 || now.step !== 'none' || there?.uses === 'Windows Sandbox', canHave = isThere || there?.hyperV !== 'missing', has = wants && canHave, asks = has && !isThere;
  const steps = useMemo((): Step[] => ['hello', 'design', 'colours', 'feel', 'menu', 'sandbox', ...(has ? runs : []), 'done'], [has]), at = Math.max(0, steps.indexOf(step));
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), [step]);

  // Restarted for administrator rights, it goes on where it was.
  const go = (next: Step, by: number): void => { remember('welcomeAt', next); setError(null); setWay(by); setStep(next); };
  const end = async (): Promise<void> => {
    // What could not be written is still in the settings.
    if (step !== 'done' && !isAgain) await setEntries().catch(() => {});
    remember('onboarded', true);
    isWelcoming.set(() => false);
  };
  const setEntries = (): Promise<unknown> => Promise.all(entries.map(([entry]) => api.set_menu({ entry, on: menu[entry] })));
  const next = async (): Promise<void> => {
    setBusy(true);
    try {
      if (step === 'menu') await setEntries();
      if (step === 'sandbox' && asks) await form.start();
      if (step === 'disguise') remember('sandboxSet', true);
      if (step === 'done') await end(); else go(steps[at + 1]!, 1);
    } catch (why) { problem(why); }
    setBusy(false);
  };
  const isHeld = isBusy || step === 'sandbox' && (!there || asks && !form.isReady) || runs.includes(step) && run.wrong !== null;
  return (
    <div className="welcome fixed inset-0 z-40 flex flex-col bg-bg">
      <div data-tauri-drag-region className="flex h-12 shrink-0 items-center justify-end">{at > 0 && step !== 'done' && <span className="mr-auto pl-3"><Button look="quiet" onClick={() => void end()}>Skip</Button></span>}<Frame /></div>
      <form aria-label="Welcome" className="flex min-h-0 flex-1 flex-col" onSubmit={event => { event.preventDefault(); if (!isHeld) void next(); }}>
        <div role="region" aria-label={titles[step]} tabIndex={0} className="inside flex min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-8"><div key={step} style={{ '--way': `${way * 2.5}rem` } as CSSProperties} className={`step m-auto w-full py-6 ${step === 'hello' || step === 'done' ? 'max-w-lg text-center' : 'max-w-3xl'}`}>
          {(step === 'hello' || step === 'done') && <Mark isClean={step === 'done'} className="mx-auto mb-8 size-28" />}
          <h2 ref={heading} tabIndex={-1} className="text-big font-semibold outline-none!">{titles[step]}</h2>
          {step === 'done' && <p role="status" className="mt-3 text-title text-quiet">{now.step === 'loading' ? `Windows for the sandbox is on its way, ${share(now)}%` : now.step === 'waiting' ? 'Waiting for Windows download — will auto detect when it completes' : now.step !== 'none' ? 'Windows for the sandbox goes on in the settings' : 'Everything can be changed in the settings'}</p>}
          {step !== 'hello' && step !== 'done' && <div className="quietly mt-7 space-y-5">
            {step === 'design' && <LayoutCards />}
            {step === 'colours' && <><ThemeCards /><Extras /></>}
            {step === 'feel' && <><Parts only={['names', 'list', 'details', 'rows', 'bar', 'first']} />
              <div className="flex flex-wrap gap-x-10 gap-y-3"><label className="flex items-center gap-3"><Check label="Reopen tabs" checked={reopens} onChange={on => { remember('restore', on); setReopens(on); }} />Reopen tabs</label><label className="flex items-center gap-3"><Check label="Animation at the start" checked={animates} onChange={on => { remember('animates', on); setAnimates(on); }} />Animation at the start</label></div></>}
            {step === 'menu' && <div className="space-y-4">
              <p className="text-quiet">Adds the checked options to your right-click context menu when clicking a file.</p>
              <div className="grid gap-3 sm:grid-cols-2">{entries.map(([entry, text, about]) => (
                <label key={entry} className={`flex cursor-pointer items-start gap-3.5 rounded-xl border p-5 text-left transition-colors duration-100 ${menu[entry] ? 'border-accent bg-chosen outline-1 outline-accent' : 'border-line bg-surface hover:border-edge'}`}>
                  <span className="pt-0.5"><Check label={text} checked={menu[entry]} onChange={on => setMenu(old => ({ ...old, [entry]: on }))} /></span>
                  <span><span className="block text-title font-semibold">{text}</span><span className="mt-1 block text-quiet">{about}</span></span>
                </label>
              ))}</div>
            </div>}
            {step === 'sandbox' && (!there ? <p role="status" className="text-quiet">Looking…</p> : <>
              <div className="grid gap-3 sm:grid-cols-2"><Pickable text="Yes" about={isThere ? 'Already here' : canHave ? 'Set it up now' : 'This Windows cannot do it'} isOn={has} isOff={!canHave} onClick={() => { remember('wantsSandbox', true); setWants(true); }} /><Pickable text="Not now" about="Later in the settings" isOn={!has} onClick={() => { remember('wantsSandbox', false); setWants(false); }} /></div>
              {asks && <div className="card space-y-4"><Line text="Hyper-V"><HyperV there={there} look={look} onError={problem} /></Line><WindowsFields form={form} onError={problem} /></div>}</>)}
            {runs.includes(step) && <Question page={step as Page} run={run} there={there} onError={problem} />}
            {error && <p role="alert" className="text-warn">{error}</p>}{runs.includes(step) && run.wrong && <p role="alert" className="text-warn">{run.wrong}</p>}
          </div>}
        </div></div>
        <div className="flex h-20 shrink-0 items-center gap-3 px-8"><span className="flex-1">{at > 0 && <Button className="min-h-10! px-5!" disabled={isBusy} onClick={() => go(steps[at - 1]!, -1)}>Back</Button>}</span>
          <span role="img" aria-label={`Step ${at + 1} of ${steps.length}`} className="flex gap-1.5">{steps.map((name, place) => <span key={name} className={`h-1.5 rounded-full transition-all duration-300 ${place === at ? 'w-6 bg-accent' : place < at ? 'w-1.5 bg-edge' : 'w-1.5 bg-line'}`} />)}</span>
          <span className="flex flex-1 justify-end"><Button look="main" type="submit" disabled={isHeld} className="min-h-10! px-6!">{step === 'hello' ? 'Get started' : step === 'done' ? 'Open Residue' : isBusy ? 'One moment…' : 'Next'}</Button></span></div>
      </form>
    </div>
  );
}

const Pickable = ({ text, about = '', isOn, isOff = false, onClick }: { text: string; about?: string; isOn: boolean; isOff?: boolean; onClick: () => void }) => (
  <button type="button" aria-pressed={isOn} disabled={isOff} onClick={onClick} className={`rounded-xl border p-5 text-left transition-colors duration-100 disabled:opacity-60 ${isOn ? 'border-accent bg-chosen outline-1 outline-accent' : 'border-line bg-surface hover:border-edge'}`}><span className="block text-title font-semibold">{text}</span>{about && <>{' '}<span className="mt-1 block text-quiet">{about}</span></>}</button>
);
