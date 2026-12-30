import { FileSearch, FolderOpen, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { api } from './api';
import { apps as appColumns, places as placeColumns } from './columns';
import { changed, installed } from './lists';
import { useStore } from './store';
import { Table } from './Table';
import { open } from './tabs';
import type { Installed } from './types/Installed';
import type { Location } from './types/Location';
import { AppIcon, Button, Head, IconButton } from './ui';
import { size, textOf } from './words';

/** One installed app, and everywhere it keeps something. */
export function AppTab({ app: id, name, icon, isOn }: { app: string; name: string; icon: string | null; isOn: boolean }) {
  const app = useStore(installed)?.find(item => item.id === id);
  const [places, setPlaces] = useState<Location[] | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const failed = (problem: unknown): void => { setError(textOf(problem)); setBusy(false); };
  useEffect(() => {
    let isOver = false;
    api.locations({ id }).then(found => { if (!isOver) setPlaces(found); }, problem => { if (!isOver) setError(textOf(problem)); });
    return () => { isOver = true; };
  }, [id]);
  const program = app?.icon?.toLowerCase().endsWith('.exe') ? app.icon : null;
  const uninstall = (by: 'uninstall' | 'uninstall_by_hand'): void => {
    setBusy(true);
    setError(null);
    api[by]({ id }).then(made => { changed(); setBusy(false); setAsking(false); open({ kind: 'recording', recording: made.id, name: made.name }); }, failed);
  };
  return (
    <div className="flex h-full flex-col">
      <Head icon={<AppIcon path={app?.icon ?? icon} className="size-9" />} title={app?.name ?? name} hint={<span>{[app?.version, app?.maker, places && size(places.reduce((sum, place) => sum + place.bytes, 0))].filter(Boolean).join(' · ')}</span>}>
        {asking ? <span className="arrive flex flex-wrap items-center gap-2"><span role="status">{busy ? 'Listing everything…' : 'Uninstall with'}</span>
          <Button autoFocus look="main" disabled={busy} title="Recommended" onClick={() => uninstall('uninstall')}>{app?.uninstaller === 'windows' ? 'Windows' : 'Its own uninstaller'}</Button>
          {app?.uninstaller === 'own' && <Button disabled={busy} onClick={() => uninstall('uninstall_by_hand')}>Residue</Button>}<Button look="quiet" disabled={busy} onClick={() => setAsking(false)}>Cancel</Button></span> : <>
          {program && <Button icon={FileSearch} onClick={() => open({ kind: 'file', path: program })}>Analyze</Button>}
          {app?.uninstaller === 'missing' ? <Button icon={Trash2} disabled={busy} title="Its own uninstaller is missing" onClick={() => uninstall('uninstall_by_hand')}>{busy ? 'Listing everything…' : 'Uninstall…'}</Button>
            : app?.uninstaller === 'own' || app?.uninstaller === 'windows' ? <Button icon={Trash2} onClick={() => setAsking(true)}>Uninstall…</Button> : app && <Button onClick={() => void api.open_installed_apps().catch(failed)}>Uninstall in Settings</Button>}</>}
      </Head>
      {error && <p role="alert" className="px-(--pad) py-4 text-warn">{error}</p>}
      {places ? <Table source={`places:${id}`} list="places" name={`${name} places`} columns={placeColumns} isOn={isOn}
        actions={(place: Location) => (place.kind === 'file' || place.kind === 'folder') && <IconButton icon={FolderOpen} label={`Show ${place.path} in Explorer`} className="size-7!" onClick={() => void api.show_path({ path: place.path }).catch(failed)} />} /> : !error && <p className="px-(--pad) py-4 text-quiet">Looking…</p>}
    </div>
  );
}

export function AllApps({ isOn }: { isOn: boolean }) {
  const all = useStore(installed);
  return (
    <div className="flex h-full flex-col"><h2 className="sr-only">All apps</h2>
      {all && <Table source="apps" list="apps" name="Apps" columns={appColumns} isOn={isOn} tick={all} onOpen={(_, app: Installed) => open({ kind: 'app', app: app.id, name: app.name, icon: app.icon })} actions={(app: Installed) => <Button look="quiet" className="min-h-7! text-small" onClick={() => open({ kind: 'app', app: app.id, name: app.name, icon: app.icon })}>Open</Button>} />}
    </div>
  );
}
