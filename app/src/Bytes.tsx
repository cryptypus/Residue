import { Search } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { api, type At } from './api';
import { chunksForRows, MAX_SCROLL_H, MINI_ROW_H, minimapLayout, PART, ROW_H, rowFromMinimapY, scrollHeightOf, scrollTopForRow, topRowFromScroll, totalRowsOf, wholeRows, WIDE } from './bytesView';
import { Find, IconButton } from './ui';
import { hex, textOf } from './words';

const two = (byte: number): string => byte.toString(16).padStart(2, '0');
const letter = (byte: number): string => byte > 31 && byte < 127 ? String.fromCharCode(byte) : '·';
const OVERSCAN = 12;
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

/** The entire file in one continuous virtualized view with a VS Code-style minimap on the side. */
export function Bytes({ at, isOn }: { at: At; isOn: boolean }) {
  const [all, setAll] = useState<number | null>(null);
  const [topRow, setTopRow] = useState(0);
  const [viewH, setViewH] = useState(500);
  const [mapH, setMapH] = useState(500);
  const [version, setVersion] = useState(0);
  const [mark, setMark] = useState<number | null>(null);
  const [search, setSearch] = useState('');
  const [said, setSaid] = useState<string | null>(null);
  const [scrubbing, setScrubbing] = useState(false);

  const chunks = useRef(new Map<number, Chunk>());
  const pending = useRef(new Set<number>());
  const scroller = useRef<HTMLDivElement>(null);
  const mapBox = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const atKey = `${at.path}|${at.inside.join('/')}`;
  const lastKey = useRef(atKey);
  /** Where the page was put by us. Its own rounding must not move us again. */
  const put = useRef(-1);

  // Reset caches if the underlying file changes.
  if (lastKey.current !== atKey) {
    lastKey.current = atKey;
    chunks.current.clear();
    pending.current.clear();
  }

  const totalRows = totalRowsOf(all ?? 0), hasBytes = totalRows > 0;
  const visibleRows = wholeRows(viewH);
  const layout = minimapLayout(topRow, visibleRows, totalRows, mapH);

  const requestChunks = useCallback((offsets: number[]): void => {
    for (const from of offsets) {
      if (chunks.current.has(from) || pending.current.has(from)) continue;
      pending.current.add(from);
      api.bytes({ ...at, from }).then(found => {
        pending.current.delete(from);
        if (lastKey.current !== atKey) return;
        const decoded = Uint8Array.from(atob(found.part), ch => ch.charCodeAt(0));
        chunks.current.set(from, { bytes: decoded, all: found.all });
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

  // Initial load + fetch chunks needed for the visible rows and minimap window.
  useEffect(() => {
    if (!isOn) return;
    if (all === null) {
      requestChunks([0]);
      return;
    }
    if (all === 0) return;
    const needed = new Set<number>();
    for (const c of chunksForRows(Math.max(0, topRow - OVERSCAN), Math.min(totalRows, topRow + visibleRows + OVERSCAN), all)) needed.add(c);
    for (const c of chunksForRows(layout.miniStartRow, layout.miniStartRow + layout.miniRowCount, all)) needed.add(c);
    requestChunks([...needed]);
  }, [isOn, all, topRow, visibleRows, totalRows, layout.miniStartRow, layout.miniRowCount, requestChunks]);

  // Observe viewport and minimap height.
  useEffect(() => {
    const el = scroller.current, mb = mapBox.current;
    if (!el && !mb) return;
    const measure = (): void => {
      if (el && el.clientHeight > 0) setViewH(el.clientHeight);
      if (mb && mb.clientHeight > 0) setMapH(mb.clientHeight);
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (el) observer.observe(el);
    if (mb) observer.observe(mb);
    return () => observer.disconnect();
    // The map is only there once something was read.
  }, [isOn, hasBytes]);

  const scrollToRow = useCallback((row: number): void => {
    const el = scroller.current;
    const clamped = Math.min(Math.max(0, totalRows - visibleRows), Math.max(0, row));
    setTopRow(clamped);
    if (el) { el.scrollTop = scrollTopForRow(clamped, totalRows, viewH); put.current = el.scrollTop; }
  }, [totalRows, visibleRows, viewH]);

  const onScroll = (): void => {
    const el = scroller.current;
    if (!el || totalRows === 0 || Math.abs(el.scrollTop - put.current) < 1) return;
    put.current = -1;
    setTopRow(topRowFromScroll(el.scrollTop, totalRows, viewH));
  };

  // The page of a huge file is shorter than all its rows, so there the wheel goes by rows. Over the map it always does.
  // React listens in a way that cannot stop the browser from scrolling as well.
  const wheel = useRef<(event: WheelEvent) => void>(() => {});
  wheel.current = event => {
    const isOnMap = mapBox.current?.contains(event.target as Node) ?? false;
    if (event.deltaY === 0 || event.ctrlKey || (!isOnMap && totalRows * ROW_H <= MAX_SCROLL_H)) return;
    event.preventDefault();
    scrollToRow(topRow + Math.sign(event.deltaY) * Math.max(1, Math.round(Math.abs(event.deltaY) / 30)));
  };
  const both = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = both.current, turn = (event: WheelEvent): void => wheel.current(event);
    box?.addEventListener('wheel', turn, { passive: false });
    return () => box?.removeEventListener('wheel', turn);
  }, []);
  const onKeyDown = (event: KeyboardEvent): void => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: visibleRows - 1, PageUp: 1 - visibleRows, Home: -totalRows, End: totalRows }[event.key];
    if (step === undefined || event.altKey || event.metaKey || (event.ctrlKey && event.key !== 'Home' && event.key !== 'End')) return;
    event.preventDefault();
    scrollToRow(topRow + step);
  };

  // Draw the VS Code-style byte minimap whenever bytes, scroll position, size, match, or theme change.
  useEffect(() => {
    const el = canvas.current;
    if (!el || !isOn || mapH <= 0) return;
    const width = 96;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    el.width = Math.round(width * dpr);
    el.height = Math.round(mapH * dpr);
    const ctx = el.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, mapH);
    if (!all || layout.miniRowCount === 0) return;

    const styles = getComputedStyle(document.documentElement);
    const textCol = styles.getPropertyValue('--text').trim() || '#ffffff';
    const quietCol = styles.getPropertyValue('--quiet').trim() || '#c4c6cb';
    const accentCol = styles.getPropertyValue('--accent').trim() || '#ffffff';
    const markRow = mark !== null ? Math.floor(mark / WIDE) : -1;

    for (let i = 0; i < layout.miniRowCount; i++) {
      const row = layout.miniStartRow + i;
      const y = i * MINI_ROW_H;
      const data = readRow(chunks.current, row * WIDE, all);
      if (!data) continue;
      // 16 hex bytes as miniature blocks (split into 2 groups of 8) + tiny ASCII strip on the right.
      for (let b = 0; b < data.length; b++) {
        const val = data[b]!;
        if (val === 0) continue;
        const isAscii = val > 31 && val < 127;
        const x = 6 + b * 4 + (b >= 8 ? 3 : 0);
        ctx.fillStyle = isAscii ? textCol : quietCol;
        ctx.globalAlpha = isAscii ? 0.65 : 0.22 + (val / 255) * 0.35;
        ctx.fillRect(x, y, 3, MINI_ROW_H - 0.5);
        if (isAscii) {
          ctx.globalAlpha = 0.5;
          ctx.fillRect(76 + b, y, 1, MINI_ROW_H - 0.5);
        }
      }
      if (row === markRow) {
        ctx.globalAlpha = 0.95;
        ctx.fillStyle = accentCol;
        ctx.fillRect(0, Math.max(0, y - 1), width, MINI_ROW_H + 2);
      }
    }
    ctx.globalAlpha = 1;
  }, [isOn, all, mapH, layout.miniStartRow, layout.miniRowCount, mark, version]);

  const seek = (): void => {
    const size = all ?? 0;
    const place = /^0x([0-9a-f]+)$/i.exec(search.trim());
    if (place) {
      const to = parseInt(place[1]!, 16);
      if (to < size) {
        setMark(to);
        setSaid(null);
        scrollToRow(Math.max(0, Math.floor(to / WIDE) - Math.floor(visibleRows / 3)));
      } else {
        setSaid('After the end');
      }
      return;
    }
    if (!search) return;
    setSaid('Searching…');
    api.find({ ...at, from: mark === null ? topRow * WIDE : mark + 1, text: search }).then(found => {
      setSaid(found === null ? 'No more' : null);
      setMark(found);
      if (found !== null) scrollToRow(Math.max(0, Math.floor(found / WIDE) - Math.floor(visibleRows / 3)));
    }, problem => setSaid(textOf(problem)));
  };

  const scrubToClientY = (clientY: number): void => {
    const box = mapBox.current?.getBoundingClientRect();
    if (!box) return;
    scrollToRow(rowFromMinimapY(clientY - box.top, layout, totalRows, mapH));
  };

  const firstVisible = Math.max(0, topRow - OVERSCAN);
  const lastVisible = Math.min(totalRows, topRow + visibleRows + OVERSCAN);
  const virtualH = scrollHeightOf(totalRows, viewH);
  const offsetY = totalRows * ROW_H <= MAX_SCROLL_H
    ? firstVisible * ROW_H
    : (scroller.current?.scrollTop ?? 0) - (topRow - firstVisible) * ROW_H;

  const firstShownByte = topRow * WIDE;
  const lastShownByte = all ? Math.min(all, (topRow + visibleRows) * WIDE) - 1 : 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <form className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line px-(--pad) py-(--tool)" onSubmit={event => { event.preventDefault(); seek(); }}>
        <Find label="Text, 4d 5a or 0x100" value={search} onChange={text => { setSearch(text); setMark(null); setSaid(null); }} className="w-56" />
        <IconButton icon={Search} type="submit" label="Next match" />
        <span role="status" className="num ml-auto text-small text-quiet">
          {said ?? (all ? `${hex(firstShownByte)}–${hex(Math.max(firstShownByte, lastShownByte))} of ${hex(all)}` : '')}
        </span>
      </form>
      <div ref={both} className="flex min-h-0 flex-1 overflow-hidden">
        <div ref={scroller} role="region" aria-label="Bytes" tabIndex={0} onScroll={onScroll} onKeyDown={onKeyDown} className="inside copy relative min-h-0 min-w-0 flex-1 overflow-auto font-mono text-small whitespace-pre">
          {all === null && !said && <p className="px-(--pad) py-(--tool) font-sans text-quiet">Reading…</p>}
          {all === 0 && <p className="px-(--pad) py-(--tool) font-sans text-quiet">Empty</p>}
          {all !== null && all > 0 && (
            <div style={{ height: virtualH }} className="relative overflow-clip">
              <div style={{ transform: `translateY(${offsetY}px)` }} className="px-(--pad)">
                {Array.from({ length: Math.max(0, lastVisible - firstVisible) }, (_, idx) => {
                  const row = firstVisible + idx;
                  const from = row * WIDE;
                  const own = readRow(chunks.current, from, all);
                  if (!own) {
                    return <div key={row} className="h-5 leading-5 text-quiet">{from.toString(16).padStart(8, '0')}  ··</div>;
                  }
                  const has = mark !== null && mark >= from && mark < from + own.length;
                  const cut = has ? mark - from : 0;
                  return (
                    <div key={row} className="h-5 leading-5 hover:bg-hover">
                      <span className="text-quiet">{from.toString(16).padStart(8, '0')}  </span>
                      {has ? (
                        <>
                          {[...own.subarray(0, cut)].map(two).join(' ')}
                          {cut > 0 && ' '}
                          <mark className="rounded-xs bg-accent text-on-accent">{two(own[cut]!)}</mark>
                          {cut + 1 < own.length && ' '}
                          {[...own.subarray(cut + 1)].map(two).join(' ')}
                        </>
                      ) : [...own].map(two).join(' ')}
                      {'   '.repeat(WIDE - own.length)}
                      <span className="text-quiet">  {[...own].map(letter).join('')}</span>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
        {all !== null && all > 0 && (
          <div
            ref={mapBox}
            role="slider"
            aria-label="Bytes overview"
            aria-orientation="vertical"
            aria-valuemin={0}
            aria-valuemax={layout.maxTopRow}
            aria-valuenow={topRow}
            aria-valuetext={hex(firstShownByte)}
            tabIndex={0}
            className="inside group relative w-24 shrink-0 cursor-pointer overflow-hidden border-l border-line bg-bg/50 select-none"
            onKeyDown={onKeyDown}
            onPointerDown={event => {
              if (event.button !== 0) return;
              event.preventDefault();
              const target = event.currentTarget;
              setScrubbing(true);
              try { target.setPointerCapture(event.pointerId); } catch { /* ignore */ }
              scrubToClientY(event.clientY);
              const move = (now: PointerEvent): void => scrubToClientY(now.clientY);
              const end = (): void => {
                target.removeEventListener('pointermove', move);
                target.removeEventListener('pointerup', end);
                target.removeEventListener('pointercancel', end);
                target.removeEventListener('lostpointercapture', end);
                try { target.releasePointerCapture(event.pointerId); } catch { /* ignore */ }
                setScrubbing(false);
              };
              target.addEventListener('pointermove', move);
              target.addEventListener('pointerup', end);
              target.addEventListener('pointercancel', end);
              target.addEventListener('lostpointercapture', end);
            }}
          >
            <canvas ref={canvas} aria-hidden className="block size-full" />
            <div
              aria-hidden
              style={{ transform: `translateY(${layout.sliderTop}px)`, height: layout.sliderH }}
              className={`pointer-events-none absolute inset-x-0 top-0 border-y border-accent/60 transition-colors duration-75 ${scrubbing ? 'bg-accent/25' : 'bg-accent/14 group-hover:bg-accent/20'}`}
            />
          </div>
        )}
      </div>
    </div>
  );
}
