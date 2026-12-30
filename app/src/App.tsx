import { Activity, AppWindow, Box, ChevronDown, ChevronLeft, ChevronRight, CircleDot, Columns2, Download, ExternalLink, FileSearch, FolderSearch, GitCompare, Keyboard, LayoutDashboard, Palette as Colours, History, LayoutList, Link, Rocket, PanelLeft, Plus, Scale, Search, SlidersHorizontal, Settings as Gear, Terminal, Undo2, X, type LucideIcon } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { api, onFiles, type About, type Waiting } from './api';
import { arriving, making, refreshArriving, share } from './arrival';
import { AllApps, AppTab } from './AppTab';
import { offered, type Command } from './commands';
import { consoleOn, logAction, refreshConsole, toggleConsole } from './console';
import { pressed, spoken, useKeys, keysFor, actions } from './keys';
import { changeZoom, layouts, look, nextTheme, resetZoom, setLook, setShape, shapeOf, themes, toggleNames, usual, type Shape } from './look';
import { CompareTab } from './CompareTab';
import { DownloadTab } from './DownloadTab';
import { FileTab } from './FileTab';
import { ConfigTab } from './ConfigTab';
import { ContextMenu } from './ContextMenu';
import { Frame } from './Frame';
import icon from './icon.svg';
import { installed, recordings, refreshInstalled, refreshRecordings, refreshRunning, running } from './lists';
import { Loading } from './Loading';
import { Palette } from './Palette';
import { PastTab } from './PastTab';
import { NewRecording } from './NewRecording';
import type { Way } from './plans';
import { RecordingTab } from './RecordingTab';
import { RulesTab } from './RulesTab';
import { SandboxPage } from './SandboxPage';
import { awaitSandbox, SandboxSetup } from './SandboxSetup';
import { SandboxTab } from './SandboxTab';
import { openSettings, Settings } from './Settings';
import { SetupTab } from './SetupTab';
import { chooseFiles, Side, type SideName } from './Side';
import { remember, remembered, useStore } from './store';
import { activate, close, closeOthers, detach, drop, isForSandbox, isPopped, move, open, openFiles, openLink, reopen, specOfTab, splitSide, splitWith, stay, step, tabs, titleOf, unsplit, type Tab } from './tabs';
import { AppIcon, Button } from './ui';
import { WatchTab } from './WatchTab';
import { isWelcoming, Welcome, welcomeAgain } from './Welcome';
import { count, moment, size } from './words';

const sides: [SideName, string, LucideIcon][] = [['analyze', 'Analyze', FileSearch], ['apps', 'Apps', AppWindow], ['recordings', 'Recordings', CircleDot]];

export function App() {
  const [about, setAbout] = useState<About | null>(null);
  const [loaded, setLoaded] = useState<string[]>([]), [isLoading, setLoading] = useState(!isPopped), isNew = useStore(isWelcoming), isCovered = isLoading || isNew;
  const gone = useCallback(() => setLoading(false), []);
  const [side, setSide] = useState<SideName | null>(() => isPopped ? null : remembered<SideName | null>('side', 'analyze'));
  const [isOver, setIsOver] = useState(false);
  const [palette, setPalette] = useState<string | null>(null);
  const { all, active, beside, asking } = useStore(tabs);
  const lookNow = useStore(look), shape = shapeOf(lookNow), isWide = useWide(), keys = useKeys();
  const splitBox = useRef<HTMLDivElement>(null);
  const [dropZone, setDropZone] = useState<'left' | 'right' | null>(null);
  const [zoomHud, setZoomHud] = useState<number | null>(null);
  const zoomTimer = useRef<number>(0);
  const flashZoom = useCallback((pct: number): void => {
    setZoomHud(pct);
    window.clearTimeout(zoomTimer.current);
    zoomTimer.current = window.setTimeout(() => setZoomHud(null), 1500);
  }, []);
  // Without a place of its own, the list pops up over the tabs.
  const [over, setOver] = useState<SideName | null>(null);
  const popsUp = shape.list === 'off', shown = popsUp ? over : side;
  const turnTo = (next: SideName | null): void => { if (popsUp) { setOver(next); if (!next) return; } remember('side', next); setSide(next); };
  const toggle = (name: SideName): void => turnTo(shown === name ? null : name);
  useEffect(() => setOver(null), [active, popsUp]);
  useEffect(() => {
    if (!over) return;
    const away = (event: PointerEvent): void => { if (!(event.target as Element).closest('[data-over], nav[aria-label="Pages"]')) setOver(null); };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  }, [over]);

  useEffect(() => {
    const here = (name: string) => (): void => setLoaded(now => [...now, name]);
    void api.about().then(setAbout, () => {}).finally(here('about'));
    void refreshConsole();
    // Popped-out windows start with no side panel; skip eager full-PC scans so tearing off a tab is instant.
    if (!isPopped) {
      void refreshInstalled().finally(here('installed'));
      void refreshRecordings().finally(here('recordings'));
    }
    let stop: (() => void) | undefined, isGone = false;
    void refreshArriving().then(() => {
      if (!isPopped && ['loading', 'waiting', 'making'].includes(arriving.get().step)) open({ kind: 'download' }, true);
      if (!isGone && !isPopped) stop = awaitSandbox();
    });
    const go = async ({ path, what }: Waiting): Promise<void> => {
      if (what === 'analyze') openFiles([path]);
      else if (what === 'install') { const last = remembered<Way>('recordLast', 'installer'); open({ kind: 'install', path, sort: last === 'hand' ? 'installer' : last }); }
      else if (what === 'sandbox') open({ kind: 'sandbox', path, name: path.split('\\').pop()! });
      else open({ kind: 'watch', path, name: (await api.running()).find(item => item.path.toLowerCase() === path.toLowerCase())?.name ?? path.split('\\').pop()! });
    };
    const fetch = (): void => void api.waiting_files().then(async files => { for (const file of files) await go(file); }, () => {});
    if (!isPopped) fetch();
    const end = onFiles(drop, fetch, setIsOver);
    return () => { isGone = true; stop?.(); end(); };
  }, []);

  // Closing the last tab in a popped-out window closes that window.
  useEffect(() => {
    if (!isPopped || all.length > 0) return;
    if ('__TAURI_INTERNALS__' in window) void import('@tauri-apps/api/window').then(({ getCurrentWindow }) => getCurrentWindow().close());
    else window.close();
  }, [all.length]);

  useEffect(() => {
    const shift = (by: number): void => { const now = tabs.get(), at = now.all.findIndex(tab => tab.id === now.active); if (now.active) move(now.active, at + by); };
    const work: Record<string, () => void> = {
      everything: () => setPalette(''), commands: () => setPalette('>'), open: chooseFiles, record: () => open({ kind: 'install', path: null }), close: () => { const now = tabs.get().active; if (now) close(now); }, reopen, next: () => step(1), previous: () => step(-1), earlier: () => shift(-1), later: () => shift(1),
      find: () => { const fields = [...document.querySelectorAll<HTMLInputElement>('[data-find]')].filter(field => field.offsetParent); (fields.find(field => field.closest('main')) ?? fields[0])?.select(); },
      analyze: () => toggle('analyze'), apps: () => toggle('apps'), recordings: () => toggle('recordings'), sandboxes: () => open({ kind: 'sandboxes' }), rules: () => open({ kind: 'rules' }), settings: () => open({ kind: 'settings' }), list: () => turnTo(shown ? null : side ?? 'analyze'), ...looks,
    };
    const press = (event: KeyboardEvent): void => {
      if (isCovered) return;
      if (event.ctrlKey && !event.altKey && !event.shiftKey) {
        if (event.key === '=' || event.key === '+') { event.preventDefault(); flashZoom(changeZoom(10)); return; }
        if (event.key === '-') { event.preventDefault(); flashZoom(changeZoom(-10)); return; }
        if (event.key === '0') { event.preventDefault(); resetZoom(); flashZoom(100); return; }
      }
      const now = pressed(event), found = now && actions.find(action => keysFor(action.id) === now);
      if (found) { event.preventDefault(); work[found.id]!(); }
    };
    const onWheel = (event: WheelEvent): void => {
      if (isCovered || event.defaultPrevented || !event.ctrlKey || event.deltaY === 0) return;
      event.preventDefault();
      flashZoom(changeZoom(event.deltaY < 0 ? 10 : -10));
    };
    window.addEventListener('keydown', press);
    window.addEventListener('wheel', onWheel, { passive: false });
    return () => { window.removeEventListener('keydown', press); window.removeEventListener('wheel', onWheel); };
  }, [side, shown, popsUp, isCovered, flashZoom]);

  const names = shape.names === 'beside' && !isWide && shape.menu !== 'top' ? 'below' : shape.names;
  const isAt = (kind: Tab['kind']): boolean => all.find(tab => tab.id === active)?.kind === kind;
  const isTop = shape.menu === 'top';
  const turn = (id: string, icon: LucideIcon, text: string, isOn: boolean, onClick: () => void) => <Turn key={id} icon={icon} text={text} names={isTop && names === 'below' ? 'beside' : names} isTop={isTop} keys={spoken(keys(id))} isOn={isOn} onClick={onClick} />;
  const menu = (
    <nav key="menu" aria-label="Pages" className={isTop ? 'flex shrink-0 items-center gap-1' : `menu flex shrink-0 flex-col gap-1 overflow-y-auto border-line p-2 ${shape.menu === 'right' ? 'border-l' : 'border-r'} ${names === 'beside' ? 'w-48' : names === 'below' ? 'w-20' : 'w-14'}`}>
      {sides.map(([name, text, Icon]) => turn(name, Icon, name === 'recordings' ? 'Record' : text, shown === name, () => toggle(name)))}
      {turn('sandboxes', Box, 'Sandbox', isAt('sandboxes'), () => open({ kind: 'sandboxes' }))}
      {!isTop && <span className="flex-1" />}{turn('rules', Scale, 'Rules', isAt('rules'), () => open({ kind: 'rules' }))}{turn('settings', Gear, 'Settings', isAt('settings'), () => open({ kind: 'settings' }))}
    </nav>
  );
  const list = !popsUp && side && <Side key="list" name={side} place={shape.list === 'right' ? 'right' : 'left'} />;
  return (<>
    <div inert={isCovered} aria-hidden={isCovered || undefined} className="flex h-full flex-col">
      <header data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-2.5 pl-4">
        <img src={icon} alt="" className="size-6 rounded" /><h1 data-tauri-drag-region className={`font-semibold ${isTop ? 'sr-only lg:not-sr-only lg:mr-3' : ''}`}>Residue</h1>{isTop && menu}
        <span data-tauri-drag-region className="flex min-w-0 flex-1 justify-center self-stretch"><button type="button" onClick={() => setPalette('')} className={`my-2 flex items-center gap-2 rounded-lg border border-line bg-surface px-3 text-small text-quiet transition-colors duration-100 hover:border-edge hover:bg-hover ${isTop ? 'ml-auto w-9 justify-center lg:w-56' : 'w-80'}`}><Search aria-hidden className="size-3.5 shrink-0" /><span className={`flex-1 text-left ${isTop ? 'sr-only lg:not-sr-only' : ''}`}>Commands</span>{' '}<kbd className={`keycap ${isTop ? 'sr-only lg:not-sr-only' : ''}`}>{spoken(keys('everything'))}</kbd></button></span>
        <Arriving /><span className={`text-small text-quiet ${isTop ? 'hidden lg:block' : ''}`}>{about?.onlyTests ? 'Test build' : ''}{about?.isAdministrator ? ' Administrator' : ''}</span>
        <Frame />
      </header>
      <div className="frame flex min-h-0 flex-1 border-t border-line">
        {shape.menu === 'left' && menu}{shape.list === 'left' && list}
        <main key="main" className="relative flex min-w-0 flex-1 flex-col bg-surface">
          {popsUp && over && <div data-over className={`arrive absolute inset-y-0 z-40 shadow-2xl ${shape.menu === 'right' ? 'right-0' : 'left-0'}`} onKeyDown={event => { if (event.key === 'Escape') { setOver(null); document.querySelector<HTMLElement>('nav[aria-label="Pages"] [aria-current]')?.focus(); } }}><Side name={over} place="over" /></div>}
          {all.length > 0 && <TabBar all={all} active={active} beside={beside} container={splitBox} onDropZone={setDropZone} />}
          {all.length === 0 && <Start />}
          {/* A tab keeps running while another one is open. When split, two tabs run side by side. */}
          {(() => {
            const splitTab = beside && beside !== active ? all.find(tab => tab.id === beside && !tab.isAsleep) ?? null : null;
            const live = all.filter(tab => !tab.isAsleep);
            return (
              <div ref={splitBox} className="relative flex min-h-0 flex-1">
                <div style={splitTab ? { width: `${lookNow.splitRatio}%` } : undefined} className={`flex min-h-0 min-w-0 flex-col ${splitTab ? 'shrink-0' : 'flex-1'}`}>
                  {live.filter(tab => tab !== splitTab).map(tab => <section key={tab.id} aria-label={titleOf(tab)} hidden={tab.id !== active} className="tab min-h-0 flex-1"><Body tab={tab} isOn={tab.id === active} about={about} /></section>)}
                </div>
                {splitTab && (
                  <>
                    <SplitGrip container={splitBox} />
                    <section key={splitTab.id} aria-label={`${titleOf(splitTab)} (split)`} className="tab flex min-h-0 min-w-0 flex-1 flex-col border-l border-line">
                      <div className="flex h-8 shrink-0 items-center gap-2 border-b border-line bg-bg px-3 text-small">
                        <span className="min-w-0 flex-1 truncate font-medium">{titleOf(splitTab)}</span>
                        <button type="button" title="Swap with left tab" onClick={() => activate(splitTab.id)} className="rounded px-1.5 py-0.5 text-xs text-quiet transition-colors duration-100 hover:bg-hover hover:text-text">Focus</button>
                        <button type="button" aria-label={`Close split ${titleOf(splitTab)}`} title="Close split" onClick={unsplit} className="flex size-6 items-center justify-center rounded text-quiet transition-colors duration-100 hover:bg-hover hover:text-text"><X aria-hidden className="size-3.5" /></button>
                      </div>
                      <div className="min-h-0 flex-1"><Body tab={splitTab} isOn={true} about={about} /></div>
                    </section>
                  </>
                )}
                {dropZone && (
                  <div aria-hidden className={`arrive pointer-events-none absolute inset-y-2 z-30 flex w-[calc(50%-0.75rem)] items-center justify-center rounded-xl border-2 border-dashed border-accent bg-chosen/45 backdrop-blur-[1px] ${dropZone === 'left' ? 'left-2' : 'right-2'}`}>
                    <span className="rounded-md border border-edge bg-bg px-3 py-1.5 text-small font-semibold shadow-lg">Drop to open side by side</span>
                  </div>
                )}
              </div>
            );
          })()}
          {isOver && <div className="pointer-events-none absolute inset-3 z-30 flex items-center justify-center rounded-lg border-2 border-dashed border-accent bg-surface/90 text-big font-semibold">{isForSandbox(tabs.get()) ? 'Drop into the sandbox' : 'Drop to analyze'}</div>}
        </main>
        {shape.list === 'right' && list}{shape.menu === 'right' && menu}
      </div>
      {asking && <Stop id={asking} />}
      {palette !== null && <Commands start={palette} onSide={turnTo} onZoom={flashZoom} onClose={() => setPalette(null)} />}
      <ContextMenu isDisabled={isCovered || palette !== null || asking !== null} onCommands={() => setPalette('')} />
      {zoomHud !== null && (
        <div role="status" className="arrive fixed top-14 left-1/2 z-50 flex -translate-x-1/2 items-center gap-2 rounded-full border border-edge bg-bg px-3.5 py-1 text-small shadow-xl">
          <span className="num font-semibold">Zoom {zoomHud}%</span>
          {zoomHud !== 100 && <button type="button" onClick={() => { resetZoom(); flashZoom(100); }} className="text-xs text-quiet hover:text-text hover:underline">Reset</button>}
        </div>
      )}
    </div>
    {!isPopped && isNew && !isLoading && <Welcome />}
    {isLoading && <Loading isFirst={isNew} onGone={gone} steps={[['Starting', loaded.includes('about')], ['Reading recordings', loaded.includes('recordings')], ['Reading installed apps', loaded.includes('installed')]]} />}
  </>);
}

/** How far Windows is, for as long as it is on its way. */
function Arriving() {
  const now = useStore(arriving), machine = useStore(making);
  const text = {
    none: null,
    waiting: now.done > 0 ? `Windows ${size(now.done)}` : 'Waiting for Windows',
    loading: `Windows ${share(now)}%`,
    paused: 'Windows paused',
    ready: 'Windows is here',
    making: machine?.isBusy ? `Making the machine ${machine.percent}%` : 'Making the machine',
    failed: 'Sandbox needs you',
  }[now.step];
  return text && <button type="button" onClick={() => open({ kind: 'download' })} className={`num flex h-8 shrink-0 items-center gap-2 rounded-md px-2 text-small transition-colors duration-100 hover:bg-hover ${now.step === 'failed' ? 'text-warn' : 'text-quiet'}`}><span aria-hidden className={`size-2 rounded-full bg-current ${now.step === 'loading' || now.step === 'waiting' || now.step === 'making' ? 'pulse' : ''}`} />{text}</button>;
}

/** Wide enough for names beside the icons. */
function useWide(): boolean {
  const query = useMemo(() => matchMedia('(min-width: 64rem)'), []);
  return useSyncExternalStore(listener => { query.addEventListener('change', listener); return () => query.removeEventListener('change', listener); }, () => query.matches);
}

const looks: Record<string, () => void> = {
  names: toggleNames, bar: () => setShape({ bar: !shapeOf(look.get()).bar }), views: () => setShape({ views: shapeOf(look.get()).views === 'side' ? 'top' : 'side' }), details: () => setShape({ details: shapeOf(look.get()).details === 'right' ? 'bottom' : 'right' }), theme: nextTheme,
  ...Object.fromEntries(layouts.map(([name]) => [`layout:${name}`, () => setLook({ layout: name })])),
};

function Turn({ icon: Icon, text, names, isTop, keys, isOn, onClick }: { icon: LucideIcon; text: string; names: Shape['names']; isTop: boolean; keys: string; isOn: boolean; onClick: () => void }) {
  const shape = names === 'beside' ? `h-10 gap-3 px-3 ${isTop ? 'h-9! gap-2!' : ''}` : names === 'below' ? 'h-14 flex-col justify-center gap-1.5 text-xs/3' : 'size-10 justify-center';
  return <button type="button" aria-label={names === 'off' ? text : undefined} title={[names === 'off' && text, keys].filter(Boolean).join('  ')} aria-current={isOn ? 'page' : undefined} onClick={onClick} className={`inside flex shrink-0 items-center rounded-lg transition-colors duration-100 ${shape} ${isOn ? 'bg-chosen font-medium text-text' : 'text-quiet hover:bg-hover hover:text-text'}`}><Icon aria-hidden className={isTop ? 'size-4.5' : 'size-5'} strokeWidth={1.5} />{names !== 'off' && <span className={isTop ? 'hidden lg:block' : ''}>{text}</span>}{isTop && names !== 'off' && <span className="sr-only lg:hidden">{text}</span>}</button>;
}

/** Nothing is open. */
function Start() {
  const past = useStore(recordings), apps = useStore(running);
  useEffect(() => { void refreshRunning(); }, []);
  const lists: [string, { id: string; text: string; hint: string; icon: ReactNode; go: () => void }[]][] = [
    ['Last recordings', (past ?? []).slice(0, 5).map(item => ({ id: item.id, text: item.name || 'Unnamed', hint: moment(item.started), icon: <CircleDot aria-hidden className="size-5 text-quiet" strokeWidth={1.5} />, go: () => open({ kind: 'recording', recording: item.id, name: item.name }) }))],
    ['Running', (apps ?? []).slice(0, 5).map(app => ({ id: app.path, text: app.name, hint: count(app.processes, 'process', 'processes'), icon: <AppIcon path={app.path} className="size-5" />, go: () => open({ kind: 'watch', path: app.path, name: app.name }) }))],
  ];
  return (
    <div className="tab flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-(--pad)"><h2 className="sr-only">Nothing open</h2>
      <button type="button" onClick={chooseFiles} className="flex min-h-36 flex-1 flex-col items-center justify-center rounded-xl border border-dashed border-edge bg-bg/40 transition-colors duration-150 hover:border-accent hover:bg-hover"><FileSearch aria-hidden className="size-9 text-accent" strokeWidth={1.5} /><span className="mt-3 text-title font-semibold">Drop files here</span></button>
      <div className="tight grid shrink-0 grid-cols-[repeat(auto-fit,minmax(16rem,1fr))] gap-4">{lists.filter(([, items]) => items.length > 0).map(([title, items]) => <section key={title} aria-label={title} className="card"><h3 className="mb-2 font-semibold">{title}</h3><ul className="-mx-2">{items.map(item => <li key={item.id}><button type="button" onClick={item.go} className="flex h-9 w-full items-center gap-3 rounded-md px-2 text-left transition-colors duration-100 hover:bg-hover">{item.icon}<span className="min-w-0 flex-1 truncate">{item.text}</span><span className="num shrink-0 text-small text-quiet">{item.hint}</span></button></li>)}</ul></section>)}</div>
    </div>
  );
}

function Body({ tab, isOn, about }: { tab: Tab; isOn: boolean; about: About | null }) {
  switch (tab.kind) {
    case 'file': return <FileTab id={tab.id} spec={tab} isOn={isOn} />;
    case 'watch': return <WatchTab id={tab.id} path={tab.path} name={tab.name} isFresh={tab.isFresh} isOn={isOn} about={about} />;
    case 'sandbox': return <SandboxTab id={tab.id} spec={tab} isOn={isOn} about={about} />;
    case 'app': return <AppTab app={tab.app} name={tab.name} icon={tab.icon} isOn={isOn} />;
    case 'recording': return <RecordingTab id={tab.id} recording={tab.recording} about={about} isOn={isOn} />;
    case 'install': return <NewRecording id={tab.id} spec={tab} about={about} />;
    case 'apps': return <AllApps isOn={isOn} />;
    case 'past': return <PastTab isOn={isOn} />;
    case 'compare': return <CompareTab id={tab.id} left={tab.left} right={tab.right} isOn={isOn} />;
    case 'rules': return <RulesTab isOn={isOn} />;
    case 'settings': return <Settings about={about} />;
    case 'setup': return <SetupTab id={tab.id} />;
    case 'config': return <ConfigTab id={tab.id} config={tab.config} isOn={isOn} />;
    case 'sandboxes': return <SandboxPage isOn={isOn} />;
    case 'sandboxSetup': return <SandboxSetup id={tab.id} isOn={isOn} />;
    case 'download': return <DownloadTab id={tab.id} />;
  }
}

function popOutTab(tab: Tab, x?: number, y?: number): void {
  const title = titleOf(tab);
  const spec = JSON.stringify(specOfTab(tab));
  logAction('ui', 'WIN', `Popped out tab ${title}`, `kind=${tab.kind}`);
  void api.pop_out({ spec, title, ...(x !== undefined && y !== undefined ? { x: Math.round(x), y: Math.round(y) } : {}) }).then(
    () => { if (tabs.get().all.length > 1 || !isPopped) detach(tab.id); },
    () => {},
  );
}

/** Draggable divider between two side-by-side split tabs. Double-click resets to 50/50. */
function SplitGrip({ container }: { container: React.RefObject<HTMLDivElement | null> }) {
  const ratio = useStore(look).splitRatio;
  const [isDragging, setDragging] = useState(false);
  const set = (next: number): void => setLook({ splitRatio: Math.round(Math.min(85, Math.max(15, next))) });
  return (
    <div role="separator" aria-orientation="vertical" aria-label="Split tab width" aria-valuenow={ratio} aria-valuemin={15} aria-valuemax={85} tabIndex={0} title="Drag to resize split tabs, double-click to reset"
      className={`grip relative z-20 w-1 shrink-0 cursor-col-resize touch-none transition-colors duration-100 focus-visible:bg-accent ${isDragging ? 'bg-accent' : 'bg-line hover:bg-edge'}`}
      onDoubleClick={() => setLook({ splitRatio: usual.splitRatio })}
      onKeyDown={event => { const step = { ArrowLeft: -5, ArrowRight: 5 }[event.key]; if (step) { event.preventDefault(); set(ratio + step); } }}
      onPointerDown={event => {
        event.preventDefault();
        const box = container.current?.getBoundingClientRect();
        if (!box || box.width <= 0) return;
        const handle = event.currentTarget;
        setDragging(true);
        document.body.style.cursor = 'col-resize';
        handle.setPointerCapture(event.pointerId);
        const drag = (now: PointerEvent): void => set(((now.clientX - box.left) / box.width) * 100);
        const end = (): void => { handle.removeEventListener('pointermove', drag); document.body.style.cursor = ''; setDragging(false); };
        handle.addEventListener('pointermove', drag);
        handle.addEventListener('lostpointercapture', end, { once: true });
      }} />
  );
}

const glyphs: Record<Tab['kind'], LucideIcon> = { file: FileSearch, watch: Activity, sandbox: Box, app: AppWindow, recording: CircleDot, install: Plus, apps: LayoutList, past: History, compare: GitCompare, rules: Scale, settings: Gear, setup: Rocket, sandboxSetup: Box, sandboxes: Box, download: Download, config: SlidersHorizontal };
function TabBar({ all, active, beside, container, onDropZone }: { all: Tab[]; active: string | null; beside: string | null; container: React.RefObject<HTMLDivElement | null>; onDropZone: (zone: 'left' | 'right' | null) => void }) {
  const bar = useRef<HTMLUListElement>(null);
  const menuBox = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ left: false, right: false });
  const [isOpen, setIsOpen] = useState(false);
  const [tearing, setTearing] = useState<string | null>(null);
  const [tabMenu, setTabMenu] = useState<{ tab: Tab; x: number; y: number } | null>(null);
  const didDrag = useRef(false);

  const measure = useCallback((): void => {
    const el = bar.current;
    if (!el) return;
    const left = el.scrollLeft > 2;
    const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 2;
    setScroll(now => now.left === left && now.right === right ? now : { left, right });
  }, []);

  useEffect(() => {
    bar.current?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    measure();
  }, [active, all.length, measure]);

  useEffect(() => {
    const el = bar.current;
    if (!el) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    el.addEventListener('scroll', measure, { passive: true });
    return () => { observer.disconnect(); el.removeEventListener('scroll', measure); };
  }, [measure]);

  useEffect(() => {
    if (!isOpen && !tabMenu) return;
    const away = (event: Event): void => {
      const target = event.target as Node;
      if (isOpen && !menuBox.current?.contains(target)) setIsOpen(false);
      if (tabMenu && !(target as Element | null)?.closest?.('[data-tab-menu]')) setTabMenu(null);
    };
    const onKey = (event: KeyboardEvent): void => { if (event.key === 'Escape') { setIsOpen(false); setTabMenu(null); } };
    document.addEventListener('pointerdown', away);
    document.addEventListener('keydown', onKey);
    return () => { document.removeEventListener('pointerdown', away); document.removeEventListener('keydown', onKey); };
  }, [isOpen, tabMenu]);

  const hasOverflow = scroll.left || scroll.right;
  const nudge = (by: number): void => { bar.current?.scrollBy({ left: by, behavior: 'smooth' }); };

  return (
    <nav aria-label="Tabs" className="tabs relative flex shrink-0 items-center border-b border-line bg-bg">
      <ul ref={bar} onWheel={event => { if (!event.ctrlKey && hasOverflow && event.deltaY !== 0) { event.preventDefault(); bar.current?.scrollBy({ left: event.deltaY }); } }} className="flex min-w-0 flex-1 overflow-x-auto [scrollbar-width:none]">{all.map((tab, index) => {
        const title = titleOf(tab), Icon = glyphs[tab.kind], image = tab.kind === 'watch' || (tab.kind === 'file' && !tab.inside?.length) ? tab.path : tab.kind === 'app' ? tab.icon : null;
        const isSplit = beside === tab.id;
        return (
          <li key={tab.id} data-tab
            onContextMenu={event => { event.preventDefault(); setTabMenu({ tab, x: Math.min(event.clientX, window.innerWidth - 220), y: Math.min(event.clientY, window.innerHeight - 180) }); }}
            className={`group flex h-10 max-w-56 min-w-32 shrink-0 items-center border-r border-t-2 border-r-line pr-2 transition-colors duration-100 ${tab.id === active ? 'on border-t-accent bg-surface' : isSplit ? 'border-t-edge bg-surface/60 text-text' : 'border-t-transparent text-quiet hover:text-text'} ${tearing === tab.id ? 'opacity-50' : ''}`}
            onAuxClick={event => { if (event.button === 1) { event.preventDefault(); close(tab.id); } }}>
            <button type="button" aria-current={tab.id === active ? 'page' : undefined} title={tab.kind === 'file' ? tab.path : title} onClick={() => { if (didDrag.current) { didDrag.current = false; return; } activate(tab.id); }} className="inside flex h-full min-w-0 flex-1 touch-none items-center gap-2.5 pl-4 text-left"
              onPointerDown={event => {
                if (event.button !== 0) return;
                const button = event.currentTarget, fromX = event.clientX, fromY = event.clientY;
                didDrag.current = false;
                let captured = false, mode: 'bar' | 'left' | 'right' | 'outside' = 'bar';
                const setMode = (next: typeof mode): void => {
                  if (next === mode) return;
                  mode = next;
                  setTearing(next === 'outside' ? tab.id : null);
                  onDropZone(next === 'left' || next === 'right' ? next : null);
                };
                const drag = (now: PointerEvent): void => {
                  const dx = Math.abs(now.clientX - fromX), dy = Math.abs(now.clientY - fromY);
                  if (!captured && (dx >= 8 || dy >= 8)) {
                    captured = true;
                    didDrag.current = true;
                    try { button.setPointerCapture(event.pointerId); } catch { /* ignore */ }
                  }
                  if (!captured) return;
                  const outside = now.clientX < -12 || now.clientX > window.innerWidth + 12 || now.clientY < -12 || now.clientY > window.innerHeight + 12;
                  if (outside) { setMode('outside'); return; }
                  const mainBox = container.current?.getBoundingClientRect();
                  const inMain = mainBox && now.clientY > mainBox.top + 16 && now.clientX >= mainBox.left && now.clientX <= mainBox.right && now.clientY <= mainBox.bottom;
                  if (inMain && tabs.get().all.length > 1) {
                    setMode(now.clientX < mainBox.left + mainBox.width / 2 ? 'left' : 'right');
                    return;
                  }
                  setMode('bar');
                  if (bar.current) {
                    const to = [...bar.current.children].findIndex(item => { const box = item.getBoundingClientRect(); return now.clientX >= box.left && now.clientX < box.right; });
                    if (to >= 0 && to !== tabs.get().all.findIndex(item => item.id === tab.id)) move(tab.id, to);
                  }
                };
                const cleanup = (): void => {
                  window.removeEventListener('pointermove', drag);
                  window.removeEventListener('pointerup', end);
                  window.removeEventListener('pointercancel', cancel);
                  button.removeEventListener('lostpointercapture', cancel);
                  if (captured) {
                    captured = false;
                    try { button.releasePointerCapture(event.pointerId); } catch { /* ignore */ }
                  }
                  setTearing(null);
                  onDropZone(null);
                  if (didDrag.current) setTimeout(() => { didDrag.current = false; }, 0);
                };
                const end = (now: PointerEvent): void => {
                  const finalMode = mode;
                  cleanup();
                  if (finalMode === 'outside') popOutTab(tab, now.screenX, now.screenY);
                  else if (finalMode === 'left' || finalMode === 'right') splitSide(tab.id, finalMode);
                };
                const cancel = (): void => { cleanup(); };
                window.addEventListener('pointermove', drag);
                window.addEventListener('pointerup', end);
                window.addEventListener('pointercancel', cancel);
                button.addEventListener('lostpointercapture', cancel);
                button.focus();
              }}>
              {image ? <AppIcon path={image} className="size-4" /> : <Icon aria-hidden className="size-4 shrink-0" strokeWidth={1.75} />}<span className="truncate">{title}</span>
              {tab.mark && <span className="shrink-0"><span aria-hidden className={`block size-2 rounded-full bg-accent ${tab.mark === 'busy' ? 'pulse' : ''}`} /><span className="sr-only">{tab.mark === 'live' ? 'Watching' : 'Working'}</span></span>}
            </button>
            <button type="button" aria-label={`Close ${title}`} data-place={index} onClick={() => close(tab.id)} className={`flex size-6 items-center justify-center rounded hover:bg-hover focus-visible:opacity-100 ${tab.id === active ? '' : 'opacity-0 group-hover:opacity-100'}`}><X aria-hidden className="size-3.5" /></button>
          </li>
        );
      })}</ul>
      {all.length > 1 && (
        <button type="button" aria-label={beside ? 'Close split view' : 'Split side by side'} title={beside ? 'Close split view' : 'Open next tab side by side'} onClick={() => beside ? unsplit() : active && splitWith(active)} className={`mr-1 flex size-7 shrink-0 items-center justify-center rounded-md transition-colors duration-100 hover:bg-hover ${beside ? 'bg-chosen text-text' : 'text-quiet hover:text-text'}`}>
          <Columns2 aria-hidden className="size-4" strokeWidth={1.75} />
        </button>
      )}
      {hasOverflow && (
        <div ref={menuBox} className="relative flex shrink-0 items-center gap-0.5 border-l border-line px-1.5">
          <button type="button" aria-label="Scroll tabs left" title="Scroll tabs left" disabled={!scroll.left} onClick={() => nudge(-240)} className="flex size-7 items-center justify-center rounded-md transition-colors duration-100 hover:bg-hover disabled:pointer-events-none disabled:opacity-35"><ChevronLeft aria-hidden className="size-4" strokeWidth={1.75} /></button>
          <button type="button" aria-label="Scroll tabs right" title="Scroll tabs right" disabled={!scroll.right} onClick={() => nudge(240)} className="flex size-7 items-center justify-center rounded-md transition-colors duration-100 hover:bg-hover disabled:pointer-events-none disabled:opacity-35"><ChevronRight aria-hidden className="size-4" strokeWidth={1.75} /></button>
          <button type="button" aria-label={`${all.length} open tabs`} title="All open tabs" aria-expanded={isOpen} onClick={() => setIsOpen(open => !open)} className={`flex h-7 items-center gap-1 rounded-md px-2 text-xs transition-colors duration-100 hover:bg-hover ${isOpen ? 'bg-chosen text-text' : 'text-quiet hover:text-text'}`}>
            <span className="num font-medium">{all.length}</span><ChevronDown aria-hidden className="size-3.5" strokeWidth={1.75} />
          </button>
          {isOpen && (
            <div role="region" aria-label="Open tabs" className="arrive absolute top-9 right-1 z-40 max-h-80 w-72 overflow-y-auto rounded-lg border border-edge bg-bg p-1.5 shadow-2xl">
              {all.map(tab => {
                const title = titleOf(tab), Icon = glyphs[tab.kind], image = tab.kind === 'watch' || (tab.kind === 'file' && !tab.inside?.length) ? tab.path : tab.kind === 'app' ? tab.icon : null;
                return (
                  <div key={tab.id} className={`group flex min-h-8 items-center gap-1 rounded-md pr-1 transition-colors duration-75 ${tab.id === active ? 'bg-chosen text-text' : 'hover:bg-hover'}`}>
                    <button type="button" onClick={() => { activate(tab.id); setIsOpen(false); }} className="flex min-h-8 min-w-0 flex-1 items-center gap-2.5 px-2.5 text-left text-small">
                      {image ? <AppIcon path={image} className="size-4" /> : <Icon aria-hidden className="size-4 shrink-0 text-quiet" strokeWidth={1.75} />}
                      <span className="min-w-0 flex-1 truncate">{title}</span>
                      {tab.mark && <span aria-hidden className={`size-2 shrink-0 rounded-full bg-accent ${tab.mark === 'busy' ? 'pulse' : ''}`} />}
                    </button>
                    {all.length > 1 && <button type="button" aria-label={`Split ${title} side by side`} title="Open side by side" onClick={() => { splitWith(tab.id); setIsOpen(false); }} className="flex size-6 shrink-0 items-center justify-center rounded opacity-60 hover:bg-hover hover:opacity-100"><Columns2 aria-hidden className="size-3.5" /></button>}
                    <button type="button" aria-label={`Pop out ${title}`} title="Open in new window" onClick={() => { setIsOpen(false); popOutTab(tab); }} className="flex size-6 shrink-0 items-center justify-center rounded opacity-60 hover:bg-hover hover:opacity-100"><ExternalLink aria-hidden className="size-3.5" /></button>
                    <button type="button" aria-label={`Close ${title} from list`} onClick={() => close(tab.id)} className="flex size-6 shrink-0 items-center justify-center rounded opacity-60 hover:bg-hover hover:opacity-100"><X aria-hidden className="size-3.5" /></button>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}
      {tearing && (
        <div role="status" className="arrive pointer-events-none fixed top-14 left-1/2 z-50 -translate-x-1/2 rounded-full border border-accent bg-bg px-3.5 py-1 text-small font-medium shadow-xl">
          Release to open in new window
        </div>
      )}
      {tabMenu && (
        <div data-tab-menu role="menu" aria-label={`${titleOf(tabMenu.tab)} tab options`} style={{ left: tabMenu.x, top: tabMenu.y }} className="arrive fixed z-50 min-w-48 rounded-lg border border-edge bg-bg p-1.5 text-text shadow-2xl">
          {all.length > 1 && <button type="button" role="menuitem" onClick={() => { splitWith(tabMenu.tab.id); setTabMenu(null); }} className="flex min-h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-small hover:bg-hover"><Columns2 aria-hidden className="size-4 text-quiet" />{beside === tabMenu.tab.id ? 'Close split' : 'Open side by side'}</button>}
          <button type="button" role="menuitem" onClick={() => { const t = tabMenu.tab, sx = window.screenX + tabMenu.x, sy = window.screenY + tabMenu.y; setTabMenu(null); popOutTab(t, sx, sy); }} className="flex min-h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-small hover:bg-hover"><ExternalLink aria-hidden className="size-4 text-quiet" />Open in new window</button>
          <div role="separator" className="my-1 border-t border-line" />
          <button type="button" role="menuitem" onClick={() => { close(tabMenu.tab.id); setTabMenu(null); }} className="flex min-h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-small hover:bg-hover"><X aria-hidden className="size-4 text-quiet" />Close</button>
          {all.length > 1 && <button type="button" role="menuitem" onClick={() => { closeOthers(tabMenu.tab.id); setTabMenu(null); }} className="flex min-h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-left text-small hover:bg-hover"><X aria-hidden className="size-4 text-quiet" />Close other tabs</button>}
        </div>
      )}
    </nav>
  );
}

function Stop({ id }: { id: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const tab = tabs.get().all.find(item => item.id === id), isRun = tab?.kind === 'sandbox';
  useEffect(() => { dialog.current?.showModal(); }, []);
  return (
    <dialog ref={dialog} aria-label="Close tab" onClose={stay} className="arrive m-auto rounded-xl border border-edge bg-bg p-5 text-text shadow-2xl backdrop:bg-black/55 backdrop:backdrop-blur-[2px]"><p className="font-semibold">Stop {isRun ? '' : 'watching '}{tab ? titleOf(tab) : ''}?</p>
      <div className="mt-4 flex justify-end gap-2"><Button autoFocus onClick={() => dialog.current?.close()}>{isRun ? 'Keep running' : 'Keep watching'}</Button><Button look="main" onClick={() => close(id, true)}>Stop and close</Button></div></dialog>
  );
}

function Commands({ start, onSide, onZoom, onClose }: { start: string; onSide: (side: SideName | null) => void; onZoom: (pct: number) => void; onClose: () => void }) {
  const here = useStore(offered), apps = useStore(running), programs = useStore(installed), past = useStore(recordings), { all, active, beside, closed } = useStore(tabs);
  const isConsole = useStore(consoleOn);
  useEffect(() => { void refreshRunning(); }, []);
  const shape = shapeOf(useStore(look)), keys = useKeys(), at = (id: string): string => spoken(keys(id));
  const commands = useMemo((): Command[] => [
    { id: 'open', text: 'Open file', keys: at('open'), icon: FolderSearch, run: chooseFiles },
    { id: 'link', text: 'Open link in sandbox', icon: Link, run: openLink },
    { id: 'record', text: 'New recording', keys: at('record'), icon: Plus, run: () => open({ kind: 'install', path: null }) },
    ...[...here.values()].flat(),
    ...sides.map(([name, text, Icon]): Command => ({ id: `side:${name}`, text: `Show ${text}`, keys: at(name), icon: Icon, run: () => onSide(name) })),
    { id: 'apps', text: 'All apps', icon: LayoutList, run: () => open({ kind: 'apps' }) },
    { id: 'past', text: 'All recordings', icon: History, run: () => open({ kind: 'past' }) },
    { id: 'rules', text: 'Rules', keys: at('rules'), icon: Scale, run: () => open({ kind: 'rules' }) },
    { id: 'settings', text: 'Settings', keys: at('settings'), icon: Gear, run: () => openSettings('general') },
    { id: 'console', text: isConsole ? 'Hide console' : 'Show console', icon: Terminal, run: () => { void toggleConsole().catch(() => {}); } },
    { id: 'zoom:in', text: 'Zoom in', keys: 'Ctrl +', icon: Plus, run: () => onZoom(changeZoom(10)) },
    { id: 'zoom:out', text: 'Zoom out', keys: 'Ctrl -', icon: Search, run: () => onZoom(changeZoom(-10)) },
    { id: 'zoom:reset', text: 'Reset zoom', keys: 'Ctrl 0', icon: Undo2, run: () => { resetZoom(); onZoom(100); } },
    ...(all.length > 1 ? [{ id: 'split', text: beside ? 'Close split view' : 'Split tabs side by side', icon: Columns2, run: () => { if (beside) unsplit(); else if (active) splitWith(active); } }] : []),
    ...(active ? [{ id: 'popout', text: 'Open current tab in new window', icon: ExternalLink, run: () => { const tab = tabs.get().all.find(item => item.id === active); if (tab) popOutTab(tab); } }] : []),
    { id: 'sandboxSetup', text: 'Set up sandbox', icon: Box, run: () => open({ kind: 'sandboxSetup' }) },
    { id: 'welcome', text: 'Welcome', hint: 'Asks everything again', icon: Rocket, run: welcomeAgain },
    { id: 'setup', text: 'Set up', icon: Rocket, run: () => open({ kind: 'setup' }) },
    { id: 'sandboxes', text: 'Sandbox', keys: at('sandboxes'), icon: Box, run: () => open({ kind: 'sandboxes' }) },
    { id: 'config', text: 'New config', hint: 'Sandbox', icon: SlidersHorizontal, run: () => open({ kind: 'config', config: null }) },
    { id: 'sandbox', text: 'Sandbox settings', hint: 'Settings', icon: Box, run: () => openSettings('sandbox') },
    { id: 'look', text: 'Appearance', hint: 'Settings', icon: Colours, run: () => openSettings('look') },
    { id: 'keys', text: 'Shortcuts', hint: 'Settings', icon: Keyboard, run: () => openSettings('keys') },
    { id: 'side', text: 'Hide side list', keys: at('list'), icon: PanelLeft, run: () => onSide(null) },
    { id: 'names', text: `${shape.names === 'off' ? 'Show' : 'Hide'} menu names`, keys: at('names'), icon: PanelLeft, run: looks.names! },
    { id: 'bar', text: `${shape.bar ? 'Hide' : 'Show'} activity bar`, keys: at('bar'), icon: Activity, run: looks.bar! },
    ...(closed.length ? [{ id: 'reopen', text: 'Reopen closed tab', keys: at('reopen'), icon: Undo2, run: reopen }] : []),
    ...(all.length ? [{ id: 'close', text: 'Close tab', keys: at('close'), icon: X, run: () => { const now = tabs.get().active; if (now) close(now); } }] : []),
    ...layouts.map(([name, text]): Command => ({ id: `layout:${name}`, text: `${text} layout`, keys: at(`layout:${name}`), icon: LayoutDashboard, run: looks[`layout:${name}`]! })),
    ...themes.map(([name, text]): Command => ({ id: `theme:${name}`, text: `${text} theme`, icon: Colours, run: () => setLook({ theme: name }) })),
  ], [here, closed.length, all.length, active, beside, isConsole, onSide, onZoom, shape, keys]);
  const things = useMemo((): Command[] => [
    ...all.map((tab): Command => ({ id: `tab:${tab.id}`, text: titleOf(tab), hint: 'Open tab', icon: glyphs[tab.kind], run: () => activate(tab.id) })),
    ...(apps ?? []).map((app): Command => ({ id: `run:${app.path}`, text: app.name, hint: 'Watch', image: app.path, run: () => open({ kind: 'watch', path: app.path, name: app.name }) })),
    ...(past ?? []).map((item): Command => ({ id: `rec:${item.id}`, text: item.name || 'Unnamed', hint: 'Recording', icon: CircleDot, run: () => open({ kind: 'recording', recording: item.id, name: item.name }) })),
    ...(programs ?? []).map((app): Command => ({ id: `app:${app.id}`, text: app.name, hint: 'App', image: app.icon, run: () => open({ kind: 'app', app: app.id, name: app.name, icon: app.icon }) })),
  ], [all, apps, programs, past]);
  return <Palette start={start} commands={commands} things={things} onClose={onClose} />;
}
