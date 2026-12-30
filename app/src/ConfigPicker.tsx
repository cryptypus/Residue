import { Pencil, Plus, Save } from 'lucide-react';
import { chosen, configOf, configs, isReady, named, ready, saveConfig } from './configs';
import { optionsFrom } from './Choices';
import { useStore } from './store';
import { open } from './tabs';
import type { Options } from './types/Options';
import { Button, IconButton } from './ui';

/** Which config is used, and the way to make one. What was typed for this one run stays. */
export function ConfigPicker({ options, onPick }: { options: Options; onPick: (options: Options) => void }) {
  const own = useStore(configs), { name, isChanged } = named(options, own, useStore(chosen));
  const pick = (next: string): void => { const config = configOf(next); if (config) { chosen.set(() => next); onPick({ ...optionsFrom(config), words: options.words }); } };
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-2">
      <select aria-label="Config" value={isChanged ? '' : name} onChange={event => pick(event.target.value)} className="h-8 max-w-56 min-w-36 rounded-md border border-edge bg-bg px-2">
        {isChanged && <option value="">{name}, changed</option>}
        {Object.keys(ready).map(name => <option key={name}>{name}</option>)}
        {Object.keys(own).length > 0 && <optgroup label="Your own">{Object.keys(own).map(name => <option key={name}>{name}</option>)}</optgroup>}
      </select>
      {!isReady(name) && (isChanged ? <Button icon={Save} onClick={() => saveConfig(name, options, name)}>Save</Button> : <IconButton icon={Pencil} label={`Edit ${name}`} onClick={() => open({ kind: 'config', config: name })} />)}
      <Button icon={Plus} onClick={() => open({ kind: 'config', config: null })}>{isChanged ? 'Save as new…' : 'New config'}</Button>
    </span>
  );
}
