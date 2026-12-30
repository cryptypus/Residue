import { Download, Tag } from 'lucide-react';
import { useState, type FormEvent } from 'react';
import { api } from './api';
import { changed } from './lists';
import type { Recording } from './types/Recording';
import { Button, Menu } from './ui';
import { textOf } from './words';

const field = 'w-full rounded-md border border-edge bg-bg px-2 placeholder:text-quiet';

/** The name, tags and note of a recording. */
export function Describe({ recording, onDone }: { recording: Recording; onDone?: () => void }) {
  const [name, setName] = useState(recording.name);
  const [tags, setTags] = useState(recording.tags.join(', '));
  const [note, setNote] = useState(recording.note);
  const [error, setError] = useState<string | null>(null);
  const isSame = name === recording.name && tags === recording.tags.join(', ') && note === recording.note;
  const save = (event: FormEvent): void => {
    event.preventDefault();
    setError(null);
    api.describe({ id: recording.id, name, tags: tags.split(','), note }).then(() => { changed(); onDone?.(); }, problem => setError(textOf(problem)));
  };
  return (
    <form onSubmit={save} className="space-y-2">
      <label className="block"><span className="text-small text-quiet">Name</span><input type="text" value={name} maxLength={80} spellCheck={false} onChange={event => setName(event.target.value)} className={`${field} h-8`} /></label>
      <label className="block"><span className="text-small text-quiet">Tags</span><input type="text" value={tags} spellCheck={false} placeholder="installer, old" onChange={event => setTags(event.target.value)} className={`${field} h-8`} /></label>
      <label className="block"><span className="text-small text-quiet">Note</span><textarea value={note} maxLength={4000} rows={4} onChange={event => setNote(event.target.value)} className={`${field} block resize-y py-1 select-text`} /></label>
      {error && <p role="alert" className="text-warn">{error}</p>}
      <Button type="submit" disabled={isSame || !name.trim()}>Save</Button>
    </form>
  );
}

/** What every finished recording can do. */
export function RecordingTools({ recording, packets = false, onProblem }: { recording: Recording; packets?: boolean; onProblem: (problem: unknown) => void }) {
  const { id, name } = recording;
  const save = (work: Promise<unknown>): void => void work.catch(onProblem);
  return <>
    <Menu icon={Tag} label="Tags and note"><Describe key={`${name} ${recording.tags} ${recording.note}`} recording={recording} /></Menu>
    <Menu icon={Download} label="Report">
      {([['html', 'HTML'], ['json', 'JSON'], ['stix', 'STIX 2.1']] as const).map(([format, text]) => <button key={format} type="button" onClick={() => save(api.report({ id, name: name || 'Unnamed', format }))} className="inside block h-8 w-full rounded px-2 text-left hover:bg-hover">{text}</button>)}
      <button type="button" onClick={() => save(api.save_all({ id, name: name || 'Unnamed' }))} className="inside block w-full rounded px-2 py-1.5 text-left hover:bg-hover">Everything<span className="block text-small text-quiet">ZIP, password “infected”</span></button>
      {packets && <button type="button" onClick={() => save(api.save_packets({ id, name }))} className="inside block h-8 w-full rounded px-2 text-left hover:bg-hover">PCAP</button>}
    </Menu>
  </>;
}
