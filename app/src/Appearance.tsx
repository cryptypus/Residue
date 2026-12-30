import { RotateCcw } from 'lucide-react';
import { useEffect, useState, type ReactNode } from 'react';
import { actions, changedKeys, pressed, setKeys, spoken, useKeys, whyNot, type Action } from './keys';
import { accents, layouts, look, setLook, setShape, shapeOf, shapes, themes, usual, type Look, type Shape } from './look';
import { useStore } from './store';
import { Button, Choice, IconButton } from './ui';

const Section = ({ title, children }: { title: string; children: ReactNode }) => <section aria-label={title} className="mt-8 first:mt-0"><h3 className="mb-3 text-title font-semibold">{title}</h3>{children}</section>;
const picked = (isOn: boolean): string => `rounded-lg border p-2 text-left transition-colors duration-100 ${isOn ? 'border-accent bg-chosen outline-1 outline-accent' : 'border-line hover:border-edge'}`;

/** The window as a small drawing. */
function Sketch({ menu, names, list, views, details, bar, panels, rows }: Shape) {
  const isApart = panels === 'apart', box = `rounded-xs ${isApart ? '' : 'border border-line'}`;
  const menuPart = <span key="menu" className={`flex shrink-0 gap-0.5 p-0.5 ${menu === 'top' ? 'h-2.5' : names === 'beside' ? 'w-6 flex-col' : names === 'below' ? 'w-3.5 flex-col' : 'w-2 flex-col'}`}>{[0, 1, 2].map(item => <span key={item} className={`rounded-xs ${item === 0 ? 'bg-accent' : 'bg-edge'} ${menu === 'top' ? names === 'off' ? 'w-1.5' : 'w-4' : 'h-1.5'}`} />)}</span>;
  const listPart = <span key="list" className={`${box} flex w-5 shrink-0 flex-col gap-0.5 bg-surface p-0.5`}>{[0, 1, 2, 3].map(item => <span key={item} className="h-1 rounded-xs bg-line" />)}</span>;
  const lines = rows === 'compact' ? 7 : rows === 'roomy' ? 3 : 5;
  const middle = <span key="middle" className={`flex min-w-0 flex-1 flex-col ${isApart ? 'gap-0.5' : ''}`}>
    <span className={`flex min-h-0 flex-1 ${views === 'side' ? '' : 'flex-col'} ${isApart ? 'gap-0.5' : ''}`}><span className={`${box} shrink-0 bg-surface p-0.5 ${views === 'side' ? 'flex w-3.5 flex-col gap-0.5' : 'flex h-2 gap-0.5'}`}>{[0, 1, 2].map(item => <span key={item} className={`rounded-xs bg-edge ${views === 'side' ? 'h-0.5' : 'w-2.5'}`} />)}</span>
      <span className={`flex min-h-0 min-w-0 flex-1 ${details === 'bottom' ? 'flex-col' : ''} ${box} bg-surface`}><span className="flex min-h-0 flex-1 flex-col justify-evenly p-0.5">{Array.from({ length: lines }, (_, item) => <span key={item} className="h-px bg-edge" />)}</span><span className={`border-line bg-hover ${details === 'bottom' ? 'h-3 border-t' : 'w-5 border-l'}`} /></span></span>
    {bar && <span className={`${box} flex h-3 items-end gap-px bg-surface px-0.5`}>{[3, 6, 9, 5, 2, 4, 8, 10, 6, 3, 2, 5].map((high, item) => <span key={item} className="flex-1 bg-accent" style={{ height: high }} />)}</span>}
  </span>;
  return <span aria-hidden className={`flex h-20 w-full overflow-hidden rounded-md border border-line p-0.5 ${isApart ? 'gap-0.5 bg-under' : 'bg-bg'} ${menu === 'top' ? 'flex-col' : ''}`}>{menu === 'right' ? null : menuPart}<span className={`flex min-h-0 min-w-0 flex-1 ${isApart ? 'gap-0.5' : ''}`}>{list === 'left' && listPart}{middle}{list === 'right' && listPart}</span>{menu === 'right' && menuPart}</span>;
}

type Part = { [Name in keyof Shape]: [Name, string, [Shape[Name], string][]] }[keyof Shape];
const parts: Part[] = [
  ['menu', 'Menu', [['left', 'Left'], ['right', 'Right'], ['top', 'Top']]], ['names', 'Menu names', [['beside', 'Beside'], ['below', 'Below'], ['off', 'Off']]], ['list', 'Side list', [['left', 'Left'], ['right', 'Right'], ['off', 'Pops up']]],
  ['views', 'Views', [['side', 'Beside'], ['top', 'Above']]], ['details', 'Details', [['right', 'Beside'], ['bottom', 'Below']]], ['bar', 'Activity bar', [[true, 'On'], [false, 'Off']]],
  ['panels', 'Panels', [['joined', 'Joined'], ['apart', 'Apart']]], ['rows', 'Rows', [['compact', 'Compact'], ['normal', 'Normal'], ['roomy', 'Roomy']]], ['first', 'Opens with', [['overview', 'Overview'], ['timeline', 'Timeline']]],
];

export function LayoutCards() {
  const now = useStore(look), keys = useKeys();
  return <div role="group" aria-label="Layout" className="grid grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3">{layouts.map(([name, text]) => <button key={name} type="button" aria-pressed={now.layout === name} onClick={() => setLook({ layout: name })} className={picked(now.layout === name)}><Sketch {...name === 'free' ? now.own : shapes[name]} /><span className="mt-2 flex items-center justify-between gap-2 px-1"><span className="font-medium">{text}</span>{' '}<kbd className="keycap">{spoken(keys(`layout:${name}`))}</kbd></span></button>)}</div>;
}
/** `only`: some of them. */
export function Parts({ only }: { only?: (keyof Shape)[] }) {
  const shape = shapeOf(useStore(look));
  return <dl className="mt-5 grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-x-10 gap-y-3">{parts.filter(([name]) => !only || only.includes(name)).map(([name, text, options]) => <div key={name} className="flex items-center justify-between gap-4"><dt>{text}</dt><dd><Choice label={text} value={String(shape[name])} onChange={value => setShape({ [name]: options.find(([option]) => String(option) === value)![0] })} options={options.map(([value, text]) => ({ value: String(value), text }))} /></dd></div>)}</dl>;
}
export function ThemeCards() {
  const now = useStore(look);
  return <div role="group" aria-label="Theme" className="grid grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3">{themes.map(([name, text]) => <button key={name} type="button" aria-pressed={now.theme === name} onClick={() => setLook({ theme: name })} className={picked(now.theme === name)}>
        <span aria-hidden data-theme={name} data-accent={now.accent} className="swatch flex h-14 gap-1 rounded-md border border-line bg-bg p-1.5"><span className="flex w-1/3 flex-col gap-1 rounded-sm bg-surface p-1"><span className="h-1 rounded-xs bg-text" /><span className="h-1 rounded-xs bg-quiet" /><span className="h-1 rounded-xs bg-line" /></span><span className="flex flex-1 items-end gap-0.5 rounded-sm bg-surface p-1">{[8, 16, 24, 12, 20].map((high, item) => <span key={item} className={`flex-1 rounded-t-xs ${item === 2 ? 'bg-warn' : 'bg-accent'}`} style={{ height: high }} />)}</span></span><span className="mt-2 block px-1 font-medium">{text}</span></button>)}</div>;
}
export function Extras() {
  const now = useStore(look);
  return <div className="mt-5 flex flex-wrap gap-x-10 gap-y-3"><span className="flex items-center gap-4"><span>Accent</span><span role="group" aria-label="Accent" className="flex gap-1">{accents.map(([name, text]) => <button key={name} type="button" aria-pressed={now.accent === name} aria-label={text} title={text} onClick={() => setLook({ accent: name })} className={`flex size-8 items-center justify-center rounded-full border ${now.accent === name ? 'border-accent bg-chosen' : 'border-transparent hover:border-edge'}`}><span data-theme={now.theme} data-accent={name} className="swatch size-5 rounded-full bg-accent forced-color-adjust-none" /></button>)}</span></span>
        <span className="flex items-center gap-4"><span>Text</span><Choice label="Text" value={now.size} onChange={size => setLook({ size })} options={[{ value: 'small', text: 'Small' }, { value: 'normal', text: 'Normal' }, { value: 'large', text: 'Large' }]} /></span></div>;
}

export function Appearance() {
  const now = useStore(look);
  const isUsual = (Object.keys(usual) as (keyof Look)[]).every(name => name === 'own' || now[name] === usual[name]);
  return <>
    <Section title="Layout">
      <LayoutCards />
      <Parts />
    </Section>
    <Section title="Theme">
      <ThemeCards />
      <Extras />
    </Section>
    <Button icon={RotateCcw} className="mt-8" disabled={isUsual} onClick={() => look.set(old => ({ ...usual, own: old.own }))}>Reset</Button>
  </>;
}

export function Shortcuts() {
  const changed = useStore(changedKeys), [asking, setAsking] = useState<string | null>(null), [problem, setProblem] = useState<string | null>(null);
  return <>
    <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-x-12">{(['General', 'Tabs', 'Pages', 'Look'] as const).map(group => <section key={group} aria-label={group} className="mb-8"><h3 className="mb-2 text-title font-semibold">{group}</h3>
      <ul>{actions.filter(action => action.group === group).map(action => <Row key={action.id} action={action} isAsking={asking === action.id} problem={asking === action.id ? problem : null} isChanged={action.id in changed} onAsk={on => { setAsking(on ? action.id : null); setProblem(null); }} onProblem={setProblem} />)}</ul></section>)}</div>
    <Button icon={RotateCcw} disabled={Object.keys(changed).length === 0} onClick={() => { changedKeys.set(() => ({})); setAsking(null); }}>Reset all</Button>
  </>;
}
function Row({ action: { id, text }, isAsking, problem, isChanged, onAsk, onProblem }: { action: Action; isAsking: boolean; problem: string | null; isChanged: boolean; onAsk: (on: boolean) => void; onProblem: (problem: string | null) => void }) {
  const keys = useKeys()(id), name = id.startsWith('layout:') ? `Layout ${text}` : text;
  // Before the window sees them, or the old shortcut would run.
  useEffect(() => {
    if (!isAsking) return;
    const listen = (event: KeyboardEvent): void => {
      if (event.key === 'Tab' && !event.ctrlKey && !event.altKey) { onAsk(false); return; }
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') { onAsk(false); return; }
      if (event.key === 'Backspace' || event.key === 'Delete') { setKeys(id, ''); onAsk(false); return; }
      const next = pressed(event);
      if (!next) return;
      const why = whyNot(id, next);
      if (why) onProblem(why); else { setKeys(id, next); onAsk(false); }
    };
    window.addEventListener('keydown', listen, true);
    return () => window.removeEventListener('keydown', listen, true);
  }, [isAsking, id, onAsk, onProblem]);
  return (
    <li className="border-b border-line py-1"><span className="flex min-h-9 items-center gap-2"><span className="min-w-0 flex-1 truncate">{name}</span>{isChanged && <IconButton icon={RotateCcw} label={`Reset ${name}`} onClick={() => { const first = actions.find(action => action.id === id)!.keys, why = whyNot(id, first); if (why) { onAsk(true); onProblem(why); } else setKeys(id, null); }} />}
      <button type="button" aria-label={`${name}: ${isAsking ? 'press keys' : keys ? spoken(keys) : 'none'}`} title="Click, then press keys. Delete removes them." onClick={() => onAsk(!isAsking)} onBlur={() => { if (isAsking) onAsk(false); }} className={`num min-w-28 rounded-md border px-3 py-1 text-small ${isAsking ? 'border-accent bg-chosen' : 'border-edge hover:bg-hover'}`}>{isAsking ? 'Press keys' : keys ? spoken(keys) : 'None'}</button></span>
      {problem && <p role="alert" className="pb-1 text-right text-small text-warn">{problem}</p>}</li>
  );
}
