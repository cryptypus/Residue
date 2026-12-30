import { Bookmark, X } from 'lucide-react';
import { useState } from 'react';
import { remember, remembered } from './store';
import { Button, IconButton, Menu } from './ui';

/** Settings under a name, for the next time. `usual`: what there is without any. */
export function Saved<T>({ place, value, usual, onPick }: { place: string; value: T; usual: T; onPick: (value: T) => void }) {
  const [all, setAll] = useState(() => remembered<Record<string, T>>(place, {}));
  const [name, setName] = useState('');
  const keep = (next: Record<string, T>): void => { remember(place, next); setAll(next); };
  return (
    <Menu icon={Bookmark} label="Saved settings"><ul aria-label="Saved settings">
      <li><button type="button" onClick={() => onPick(usual)} className="inside block h-8 w-full rounded px-2 text-left hover:bg-hover">Usual</button></li>
      {Object.entries(all).map(([title, old]) => <li key={title} className="flex items-center"><button type="button" onClick={() => onPick(old)} className="inside block h-8 min-w-0 flex-1 truncate rounded px-2 text-left hover:bg-hover">{title}</button><IconButton icon={X} label={`Forget ${title}`} onClick={() => keep(Object.fromEntries(Object.entries(all).filter(([other]) => other !== title)))} /></li>)}</ul>
      <form className="mt-2 flex gap-2 border-t border-line pt-3" onSubmit={event => { event.preventDefault(); event.stopPropagation(); if (name.trim()) { keep({ ...all, [name.trim()]: value }); setName(''); } }}><input type="text" aria-label="Name for these settings" placeholder="Save as" maxLength={40} value={name} spellCheck={false} onChange={event => setName(event.target.value)} className="h-8 min-w-0 flex-1 rounded-md border border-edge bg-surface px-2 placeholder:text-quiet" /><Button type="submit" disabled={!name.trim()}>Save</Button></form>
    </Menu>
  );
}
