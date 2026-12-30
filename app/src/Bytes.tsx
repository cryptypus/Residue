import { ChevronLeft, ChevronRight, Search } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { api, type At } from './api';
import { Find, IconButton } from './ui';
import { hex, textOf } from './words';

/** As in the app: so many come at once. */
const part = 1 << 20, page = 4096, wide = 16;
const two = (byte: number): string => byte.toString(16).padStart(2, '0');
const letter = (byte: number): string => byte > 31 && byte < 127 ? String.fromCharCode(byte) : '·';

/** The file as it is. */
export function Bytes({ at, isOn }: { at: At; isOn: boolean }) {
  const [start, setStart] = useState(0);
  const [all, setAll] = useState(0);
  // Bytes stay with their place, so old ones are never shown under new numbers.
  const [shown, setShown] = useState<{ first: number; bytes: Uint8Array } | null>(null);
  const bytes = shown?.bytes;
  const [mark, setMark] = useState<number | null>(null);
  const [search, setSearch] = useState('');
  const [said, setSaid] = useState<string | null>(null);
  const known = useRef(new Map<number, Promise<{ bytes: Uint8Array; all: number }>>()), box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!isOn) return;
    let isOver = false;
    const from = Math.floor(start / part) * part;
    if (!known.current.has(from)) known.current.set(from, api.bytes({ ...at, from }).then(found => ({ bytes: Uint8Array.from(atob(found.part), text => text.charCodeAt(0)), all: found.all })));
    known.current.get(from)!.then(found => { if (!isOver) { setAll(found.all); setShown({ first: start, bytes: found.bytes.slice(start - from, start - from + page) }); } }, problem => { known.current.delete(from); if (!isOver) setSaid(textOf(problem)); });
    return () => { isOver = true; };
  }, [at, start, isOn]);
  useEffect(() => { if (mark !== null) box.current?.querySelector('mark')?.scrollIntoView({ block: 'center' }); }, [mark, bytes]);
  const go = (to: number): void => { setStart(Math.max(0, Math.floor(to / page) * page)); box.current?.scrollTo(0, 0); };
  const seek = (): void => {
    const place = /^0x([0-9a-f]+)$/i.exec(search.trim());
    if (place) { const to = parseInt(place[1]!, 16); if (to < all) { setMark(to); go(to); } else setSaid('After the end'); return; }
    if (!search) return;
    setSaid('Searching…');
    api.find({ ...at, from: mark === null ? start : mark + 1, text: search }).then(found => { setSaid(found === null ? 'No more' : null); setMark(found); if (found !== null) go(found); }, problem => setSaid(textOf(problem)));
  };
  const rows = bytes ? Array.from({ length: Math.ceil(bytes.length / wide) }, (_, index) => bytes.subarray(index * wide, (index + 1) * wide)) : [];
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <form className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-(--tool)" onSubmit={event => { event.preventDefault(); seek(); }}>
        <Find label="Text, 4d 5a or 0x100" value={search} onChange={text => { setSearch(text); setMark(null); setSaid(null); }} className="w-56" /><IconButton icon={Search} type="submit" label="Next match" />
        <span role="status" className="num ml-auto text-small text-quiet">{said ?? (all ? `${hex(start)}–${hex(Math.min(all, start + page) - 1)} of ${hex(all)}` : '')}</span>
        <IconButton icon={ChevronLeft} label="Previous page" disabled={start === 0} onClick={() => go(start - page)} className="disabled:opacity-40" /><IconButton icon={ChevronRight} label="Next page" disabled={start + page >= all} onClick={() => go(start + page)} className="disabled:opacity-40" />
      </form>
      <div ref={box} role="region" aria-label="Bytes" tabIndex={0} className="inside copy min-h-0 flex-1 overflow-auto px-(--pad) py-(--tool) font-mono text-small whitespace-pre">
        {bytes?.length === 0 && <p className="font-sans text-quiet">Empty</p>}
        {rows.map((own, index) => { const from = shown!.first + index * wide, has = mark !== null && mark >= from && mark < from + wide, cut = has ? mark - from : 0; return (
          <div key={from} className="hover:bg-hover"><span className="text-quiet">{from.toString(16).padStart(8, '0')}  </span>{has ? <>{[...own.subarray(0, cut)].map(two).join(' ')}{cut > 0 && ' '}<mark className="rounded-xs bg-accent text-on-accent">{two(own[cut]!)}</mark>{cut + 1 < own.length && ' '}{[...own.subarray(cut + 1)].map(two).join(' ')}</> : [...own].map(two).join(' ')}{'   '.repeat(wide - own.length)}<span className="text-quiet">  {[...own].map(letter).join('')}</span></div>
        ); })}
      </div>
    </div>
  );
}
