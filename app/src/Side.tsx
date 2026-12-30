import { FolderSearch, LayoutList, Link, Plus, RefreshCw } from 'lucide-react';
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react';
import { api } from './api';
import { installed, recordings, refreshInstalled, refreshRecordings, refreshRunning, running } from './lists';
import { look } from './look';
import { useStore } from './store';
import { idOf, open, openFiles, openLink, tabs, type Spec } from './tabs';
import { AppIcon, Button, Find, Grip, IconButton } from './ui';
import { count, moment } from './words';

export type SideName = 'analyze' | 'apps' | 'recordings';
export const chooseFiles = (): void => void api.pick_files().then(openFiles, () => {});
const fits = (search: string, text: string): boolean => search.toLowerCase().split(/\s+/).every(word => text.toLowerCase().includes(word));

/** The list beside the tabs. */
export function Side({ name, place }: { name: SideName; place: 'left' | 'right' | 'over' }) {
  const width = useStore(look).listWidth;
  return <aside aria-label={{ analyze: 'Analyze', apps: 'Apps', recordings: 'Recordings' }[name]} style={{ '--wide': `${width}px` } as CSSProperties} className={`list relative flex shrink-0 flex-col border-line bg-surface ${place === 'right' ? 'border-l' : 'border-r'} ${place === 'over' ? 'h-full' : 'panel'}`}>{place !== 'over' && <Grip of="listWidth" side={place === 'right' ? 'left' : 'right'} />}{name === 'analyze' ? <Analyze /> : name === 'apps' ? <Apps /> : <Recordings />}</aside>;
}

function Entry({ spec, icon, text, hint, isWarn = false }: { spec: Spec; icon: ReactNode; text: string; hint: string; isWarn?: boolean }) {
  const isOpen = useStore(tabs).active === idOf(spec);
  return (
    <li className="tall"><button type="button" aria-current={isOpen} title={text} onClick={() => open(spec)} className={`inside flex h-(--entry) w-full items-center gap-3 rounded-lg px-3 text-left transition-colors duration-100 ${isOpen ? 'bg-chosen' : 'hover:bg-hover'}`}>
      {icon}<span className="min-w-0"><span className="block truncate font-medium">{text}</span><span className={`num block truncate text-small ${isWarn ? 'text-warn' : 'text-quiet'}`}>{hint}</span></span></button></li>
  );
}

function Analyze() {
  const all = useStore(running);
  const [search, setSearch] = useState('');
  useEffect(() => { void refreshRunning(); }, []);
  return <>
    <div className="space-y-3 p-4"><Button icon={FolderSearch} look="main" className="w-full justify-center" onClick={chooseFiles}>Open file</Button><Button icon={Link} className="w-full justify-center" onClick={openLink}>Open link</Button>
      <div className="flex items-center gap-1"><Find label="Find running app" value={search} onChange={setSearch} className="flex-1" /><IconButton icon={RefreshCw} label="Refresh" onClick={() => void refreshRunning()} /></div></div>
    <ul aria-label="Running apps" className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">{all?.filter(app => fits(search, `${app.name} ${app.path}`)).map(app => <Entry key={app.path} spec={{ kind: 'watch', path: app.path, name: app.name }} icon={<AppIcon path={app.path} />} text={app.name} hint={count(app.processes, 'process', 'processes')} />)}</ul>
  </>;
}

function Apps() {
  const all = useStore(installed);
  const [search, setSearch] = useState('');
  useEffect(() => { void refreshInstalled(); }, []);
  return <>
    <div className="space-y-3 p-4"><Button icon={LayoutList} className="w-full justify-center" onClick={() => open({ kind: 'apps' })}>All apps</Button><Find label="Find app" value={search} onChange={setSearch} className="w-full" /></div>
    <ul aria-label="Installed apps" className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">{all?.filter(app => fits(search, `${app.name} ${app.maker ?? ''}`)).map(app => <Entry key={app.id} spec={{ kind: 'app', app: app.id, name: app.name, icon: app.icon }} icon={<AppIcon path={app.icon} />} text={app.name} hint={app.maker ?? (app.isStore ? 'Store' : '')} />)}</ul>
  </>;
}

function Recordings() {
  const all = useStore(recordings);
  useEffect(() => { void refreshRecordings(); }, []);
  return <>
    <div className="space-y-3 p-4"><Button icon={Plus} look="main" className="w-full justify-center" onClick={() => open({ kind: 'install', path: null })}>New recording</Button><Button icon={LayoutList} className="w-full justify-center" onClick={() => open({ kind: 'past' })}>All recordings</Button></div>
    <ul aria-label="Recordings" className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">{all?.map(item => <Entry key={item.id} spec={{ kind: 'recording', recording: item.id, name: item.name }} icon={null} text={item.name || 'Unnamed'} hint={item.stage === 'started' ? 'Recording' : moment(item.started)} isWarn={item.stage === 'started'} />)}</ul>
  </>;
}
