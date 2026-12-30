import { Search } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { api, type At } from './api';
import { chunksForRows, MINI_ROW_H, PART, totalRowsOf, WIDE } from './bytesView';
import { LongView, useLong, type Paints } from './Long';
import { Find, IconButton } from './ui';
import { hex, textOf } from './words';

const two = (byte: number): string => byte.toString(16).padStart(2, '0');
const letter = (byte: number): string => byte > 31 && byte < 127 ? String.fromCharCode(byte) : '·';
const MAX_CHUNKS = 16;

interface Chunk { bytes: Uint8Array; all: number }

/** Reads a slice `[offset, offset + len)` from cached 1 MB chunks, or null if not loaded yet. */
function readRow(chunks: Map<number, Chunk>, offset: number, all: number): Uint8Array | null {
  const len = Math.min(WIDE, all - offset);
  if (len <= 0) return null;
  const from = Math.floor(offset / PART) * PART;
  const chunk = chunks.get(from);
  if (!chunk) return null;
  const local = offset - from;
  if (local + len <= chunk.bytes.length) return chunk.bytes.subarray(local, local + len);
  const next = chunks.get(from + PART);
  if (!next) return null;
  const out = new Uint8Array(len);
  const firstLen = chunk.bytes.length - local;
  out.set(chunk.bytes.subarray(local), 0);
  out.set(next.bytes.subarray(0, len - firstLen), firstLen);
  return out;
}

/** The whole file on one page. */
export function Bytes({ at, isOn }: { at: At; isOn: boolean }) {
  const [all, setAll] = useState<number | null>(null);
  const [version, setVersion] = useState(0);
  const [mark, setMark] = useState<number | null>(null);
  const [search, setSearch] = useState('');
  const [said, setSaid] = useState<string | null>(null);
  const chunks = useRef(new Map<number, Chunk>()), pending = useRef(new Set<number>());
  const atKey = `${at.path}|${at.inside.join('/')}`, lastKey = useRef(atKey);
  // Another file starts anew.
  if (lastKey.current !== atKey) {
    lastKey.current = atKey;
    chunks.current.clear();
    pending.current.clear();
  }
  const long = useLong(totalRowsOf(all ?? 0), isOn), { topRow, visibleRows, needed } = long;

  const requestChunks = useCallback((offsets: number[]): void => {
    for (const from of offsets) {
      if (chunks.current.has(from) || pending.current.has(from)) continue;
      pending.current.add(from);
      api.bytes({ ...at, from }).then(found => {
        pending.current.delete(from);
        if (lastKey.current !== atKey) return;
        chunks.current.set(from, { bytes: Uint8Array.from(atob(found.part), ch => ch.charCodeAt(0)), all: found.all });
        while (chunks.current.size > MAX_CHUNKS) {
          const oldest = chunks.current.keys().next().value;
          if (oldest !== undefined && oldest !== from) chunks.current.delete(oldest); else break;
        }
        setAll(found.all);
        setVersion(v => v + 1);
      }, problem => {
        pending.current.delete(from);
        if (lastKey.current === atKey) setSaid(textOf(problem));
      });
    }
  }, [at, atKey]);
  const wanted = all === null ? '0' : [...new Set(needed.flatMap(([from, to]) => chunksForRows(from, to, all)))].join();
  useEffect(() => { if (isOn && wanted) requestChunks(wanted.split(',').map(Number)); }, [isOn, wanted, requestChunks]);

  const show = (to: number): void => { setMark(to); long.go(Math.floor(to / WIDE) - Math.floor(visibleRows / 3)); };
  const seek = (): void => {
    const place = /^0x([0-9a-f]+)$/i.exec(search.trim());
    if (place) {
      const to = parseInt(place[1]!, 16), isThere = to < (all ?? 0);
      setSaid(isThere ? null : 'After the end');
      if (isThere) show(to);
      return;
    }
    if (!search) return;
    setSaid('Searching…');
    api.find({ ...at, from: mark === null ? topRow * WIDE : mark + 1, text: search }).then(found => {
      setSaid(found === null ? 'No more' : null);
      if (found === null) setMark(null); else show(found);
    }, problem => setSaid(textOf(problem)));
  };

  // 16 bytes as small blocks in two groups, and their letters as a thin strip on the right.
  const paint = (ctx: CanvasRenderingContext2D, row: number, y: number, { text, quiet }: Paints): void => {
    const data = readRow(chunks.current, row * WIDE, all ?? 0);
    data?.forEach((value, place) => {
      if (value === 0) return;
      const isLetter = value > 31 && value < 127;
      ctx.fillStyle = isLetter ? text : quiet;
      ctx.globalAlpha = isLetter ? 0.65 : 0.22 + (value / 255) * 0.35;
      ctx.fillRect(6 + place * 4 + (place >= 8 ? 3 : 0), y, 3, MINI_ROW_H - 0.5);
      if (isLetter) { ctx.globalAlpha = 0.5; ctx.fillRect(76 + place, y, 1, MINI_ROW_H - 0.5); }
    });
  };
  const row = (row: number): ReactNode => {
    const from = row * WIDE, own = readRow(chunks.current, from, all ?? 0), where = from.toString(16).padStart(8, '0');
    if (!own) return <div key={row} className="h-5 leading-5 text-quiet">{where}  ··</div>;
    const cut = mark !== null && mark >= from && mark < from + own.length ? mark - from : null, bytes = [...own].map(two);
    return (
      <div key={row} className="h-5 leading-5 hover:bg-hover"><span className="text-quiet">{where}  </span>
        {cut === null ? bytes.join(' ') : <>{bytes.slice(0, cut).join(' ')}{cut > 0 && ' '}<mark className="rounded-xs bg-accent text-on-accent">{bytes[cut]}</mark>{cut + 1 < own.length && ' '}{bytes.slice(cut + 1).join(' ')}</>}
        {'   '.repeat(WIDE - own.length)}<span className="text-quiet">  {[...own].map(letter).join('')}</span></div>
    );
  };
  const first = topRow * WIDE, last = all ? Math.min(all, (topRow + visibleRows) * WIDE) - 1 : 0;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <form className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-(--tool)" onSubmit={event => { event.preventDefault(); seek(); }}>
        <Find label="Text, 4d 5a or 0x100" value={search} onChange={text => { setSearch(text); setMark(null); setSaid(null); }} className="w-56" />
        <IconButton icon={Search} type="submit" label="Next match" />
        <span role="status" className="num ml-auto text-small text-quiet">{said ?? (all ? `${hex(first)}–${hex(Math.max(first, last))} of ${hex(all)}` : '')}</span>
      </form>
      <LongView long={long} isOn={isOn} label="Bytes" place={hex(first)} row={row} paint={paint} mark={mark === null ? -1 : Math.floor(mark / WIDE)} version={version}>
        {all === null && !said && <p className="px-(--pad) py-(--tool) font-sans text-quiet">Reading…</p>}
        {all === 0 && <p className="px-(--pad) py-(--tool) font-sans text-quiet">Empty</p>}
      </LongView>
    </div>
  );
}
