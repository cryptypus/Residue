import { ChevronRight } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { fuzzy, type Command } from './commands';
import { remember, remembered } from './store';
import { AppIcon } from './ui';

/** Ctrl+K finds everything. Starting with ">" shows only commands, as in an editor. */
export function Palette({ start, commands, things, onClose }: { start: string; commands: Command[]; things: Command[]; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [text, setText] = useState(start);
  const [place, setPlace] = useState(0);
  const recent = useMemo(() => remembered<string[]>('commands', []), []);
  useEffect(() => { dialog.current?.showModal(); }, []);

  const found = useMemo((): Command[] => {
    const isOnly = text.startsWith('>'), search = (isOnly ? text.slice(1) : text).trim();
    const lately = (command: Command): number => { const at = recent.indexOf(command.id); return at < 0 ? 0 : 20 - at; };
    if (!search) return [...commands].sort((a, b) => lately(b) - lately(a)).concat(isOnly ? [] : things).slice(0, 100);
    return (isOnly ? commands : [...commands, ...things]).map(command => ({ command, score: fuzzy(search, command.text) })).filter(item => item.score !== null)
      .sort((a, b) => b.score! + lately(b.command) - a.score! - lately(a.command)).slice(0, 100).map(item => item.command);
  }, [text, commands, things, recent]);
  const active = Math.min(place, found.length - 1);
  useEffect(() => { list.current?.children[active]?.scrollIntoView({ block: 'nearest' }); }, [active]);
  const run = (command: Command | undefined): void => {
    if (!command) return;
    // Only fixed commands are remembered, never files or apps.
    if (commands.includes(command) && !command.id.startsWith('filter:')) remember('commands', [command.id, ...recent.filter(id => id !== command.id)].slice(0, 10));
    dialog.current?.close();
    command.run();
  };
  return (
    <dialog ref={dialog} aria-label="Commands" onClose={onClose} onClick={event => { if (event.target === event.currentTarget) event.currentTarget.close(); }} className="arrive mx-auto mt-14 w-140 max-w-[calc(100vw-2rem)] rounded-xl border border-edge bg-bg p-0 text-text shadow-2xl backdrop:bg-black/55 backdrop:backdrop-blur-[2px]">
      <input type="text" role="combobox" aria-label="Command" aria-expanded aria-controls="commands" aria-activedescendant={found.length ? `command-${active}` : undefined} autoFocus spellCheck={false} placeholder="Commands, apps and tabs" value={text}
        onChange={event => { setText(event.target.value); setPlace(0); }}
        onKeyDown={event => {
          const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
          if (step && found.length) { event.preventDefault(); setPlace((active + step + found.length) % found.length); } else if (event.key === 'Enter') { event.preventDefault(); run(found[active]); }
        }} className="h-12 w-full border-b border-line bg-transparent px-4 outline-none! placeholder:text-quiet" />
      <ul ref={list} id="commands" role="listbox" aria-label="Results" className="max-h-[min(24rem,calc(100vh-10rem))] overflow-y-auto p-1.5">
        {found.map((command, index) => { const Icon = command.icon ?? ChevronRight; return (
          <li key={command.id} id={`command-${index}`} role="option" aria-selected={index === active} onClick={() => run(command)} onPointerMove={() => { if (index !== active) setPlace(index); }} className={`flex min-h-8.5 items-center gap-3 rounded-md px-3 transition-colors duration-75 ${index === active ? 'bg-chosen' : ''}`}>
            {command.image !== undefined ? <AppIcon path={command.image} className="size-4" /> : <Icon aria-hidden className="size-4 shrink-0 text-quiet" strokeWidth={1.75} />}
            <span className="min-w-0 flex-1 truncate">{command.text}</span>{command.hint && <span className="max-w-48 shrink-0 truncate text-small text-quiet">{command.hint}</span>}{command.keys && <kbd className="keycap shrink-0">{command.keys}</kbd>}
          </li>
        ); })}
      </ul>
      {found.length === 0 && <p role="status" className="px-4 pb-3 pt-2 text-quiet">None</p>}
    </dialog>
  );
}
