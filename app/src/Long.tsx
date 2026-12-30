import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { MAX_SCROLL_H, MINI_ROW_H, minimapLayout, ROW_H, rowFromMinimapY, scrollHeightOf, scrollTopForRow, topRowFromScroll, wholeRows, type MinimapLayout } from './bytesView';

const OVERSCAN = 12, MAP_W = 96;

export interface Long {
  total: number; topRow: number; visibleRows: number; viewH: number; mapH: number; map: MinimapLayout; go: (row: number) => void;
  /** The rows that are drawn or in the map, from and to. */
  needed: [number, number][];
  boxes: { both: RefObject<HTMLDivElement | null>; scroller: RefObject<HTMLDivElement | null>; mapBox: RefObject<HTMLDivElement | null> };
  onScroll: () => void; onKeyDown: (event: KeyboardEvent) => void;
}

/** A list of any length on one page, of which only what is seen exists. `LongView` shows it. */
export function useLong(total: number, isOn: boolean): Long {
  const [topRow, setTopRow] = useState(0);
  const [viewH, setViewH] = useState(500);
  const [mapH, setMapH] = useState(500);
  const both = useRef<HTMLDivElement>(null), scroller = useRef<HTMLDivElement>(null), mapBox = useRef<HTMLDivElement>(null);
  /** Where the page was put by us. Its own rounding must not move us again. */
  const put = useRef(-1);
  const hasRows = total > 0, visibleRows = wholeRows(viewH), map = minimapLayout(topRow, visibleRows, total, mapH);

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
  }, [isOn, hasRows]);

  const go = useCallback((row: number): void => {
    const el = scroller.current;
    const clamped = Math.min(Math.max(0, total - visibleRows), Math.max(0, row));
    setTopRow(clamped);
    if (el) { el.scrollTop = scrollTopForRow(clamped, total, viewH); put.current = el.scrollTop; }
  }, [total, visibleRows, viewH]);

  const onScroll = (): void => {
    const el = scroller.current;
    if (!el || total === 0 || Math.abs(el.scrollTop - put.current) < 1) return;
    put.current = -1;
    setTopRow(topRowFromScroll(el.scrollTop, total, viewH));
  };

  // The page of a huge list is shorter than all its rows, so there the wheel goes by rows. Over the map it always does.
  // React listens in a way that cannot stop the browser from scrolling as well.
  const wheel = useRef<(event: WheelEvent) => void>(() => {});
  wheel.current = event => {
    const isOnMap = mapBox.current?.contains(event.target as Node) ?? false;
    if (event.deltaY === 0 || event.ctrlKey || (!isOnMap && total * ROW_H <= MAX_SCROLL_H)) return;
    event.preventDefault();
    go(topRow + Math.sign(event.deltaY) * Math.max(1, Math.round(Math.abs(event.deltaY) / 30)));
  };
  useEffect(() => {
    const box = both.current, turn = (event: WheelEvent): void => wheel.current(event);
    box?.addEventListener('wheel', turn, { passive: false });
    return () => box?.removeEventListener('wheel', turn);
  }, []);
  const onKeyDown = (event: KeyboardEvent): void => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: visibleRows - 1, PageUp: 1 - visibleRows, Home: -total, End: total }[event.key];
    if (step === undefined || event.altKey || event.metaKey || (event.ctrlKey && event.key !== 'Home' && event.key !== 'End')) return;
    event.preventDefault();
    go(topRow + step);
  };
  return {
    total, topRow, visibleRows, viewH, mapH, map, go, onScroll, onKeyDown, boxes: { both, scroller, mapBox },
    needed: [[Math.max(0, topRow - OVERSCAN), Math.min(total, topRow + visibleRows + OVERSCAN)], [map.miniStartRow, map.miniStartRow + map.miniRowCount]],
  };
}

export interface Paints { text: string; quiet: string; accent: string }

/** The rows, and next to them all of them in small. */
export function LongView({ long, isOn, label, place, row, paint, mark = -1, version, children }: {
  long: Long; isOn: boolean; label: string; place: string; row: (row: number) => ReactNode;
  /** Draws a row of the map, `MINI_ROW_H` high. */
  paint: (ctx: CanvasRenderingContext2D, row: number, y: number, colours: Paints) => void;
  mark?: number; version: unknown; children?: ReactNode;
}) {
  const [scrubbing, setScrubbing] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null), painter = useRef(paint);
  painter.current = paint;
  const { total, topRow, visibleRows, viewH, mapH, map, go, boxes, onKeyDown } = long;
  useEffect(() => {
    const el = canvas.current, ctx = el?.getContext('2d');
    if (!el || !ctx || !isOn || mapH <= 0) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2), styles = getComputedStyle(document.documentElement), colour = (name: string, usual: string): string => styles.getPropertyValue(name).trim() || usual;
    el.width = Math.round(MAP_W * dpr);
    el.height = Math.round(mapH * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const colours = { text: colour('--text', '#ffffff'), quiet: colour('--quiet', '#c4c6cb'), accent: colour('--accent', '#ffffff') };
    for (let place = 0; place < map.miniRowCount; place++) {
      const now = map.miniStartRow + place, y = place * MINI_ROW_H;
      painter.current(ctx, now, y, colours);
      if (now === mark) { ctx.globalAlpha = 0.95; ctx.fillStyle = colours.accent; ctx.fillRect(0, Math.max(0, y - 1), MAP_W, MINI_ROW_H + 2); }
    }
  }, [isOn, mapH, map.miniStartRow, map.miniRowCount, mark, version]);

  const scrub = (clientY: number): void => {
    const box = boxes.mapBox.current?.getBoundingClientRect();
    if (box) go(rowFromMinimapY(clientY - box.top, map, total, mapH));
  };
  /** What a drag that began earlier has to do now. */
  const latest = useRef(scrub);
  latest.current = scrub;
  const first = Math.max(0, topRow - OVERSCAN), last = Math.min(total, topRow + visibleRows + OVERSCAN);
  const offset = total * ROW_H <= MAX_SCROLL_H ? first * ROW_H : (boxes.scroller.current?.scrollTop ?? 0) - (topRow - first) * ROW_H;
  return (
    <div ref={boxes.both} className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
      <div ref={boxes.scroller} role="region" aria-label={label} tabIndex={0} onScroll={long.onScroll} onKeyDown={onKeyDown} className="inside copy relative min-h-0 min-w-0 flex-1 overflow-auto font-mono text-small whitespace-pre">
        {children}
        {total > 0 && <div style={{ height: scrollHeightOf(total, viewH) }} className="relative overflow-clip"><div style={{ transform: `translateY(${offset}px)` }} className="px-(--pad)">{Array.from({ length: Math.max(0, last - first) }, (_, index) => row(first + index))}</div></div>}
      </div>
      {total > 0 && <div ref={boxes.mapBox} role="slider" aria-label={`${label} overview`} aria-orientation="vertical" aria-valuemin={0} aria-valuemax={map.maxTopRow} aria-valuenow={topRow} aria-valuetext={place} tabIndex={0} onKeyDown={onKeyDown}
        className="inside group relative w-24 shrink-0 cursor-pointer overflow-hidden border-l border-line bg-bg/50 select-none"
        onPointerDown={event => {
          if (event.button !== 0) return;
          event.preventDefault();
          const target = event.currentTarget;
          setScrubbing(true);
          try { target.setPointerCapture(event.pointerId); } catch { /* It is gone already. */ }
          scrub(event.clientY);
          const move = (now: PointerEvent): void => latest.current(now.clientY), ends = ['pointerup', 'pointercancel', 'lostpointercapture'] as const;
          const end = (): void => { target.removeEventListener('pointermove', move); for (const name of ends) target.removeEventListener(name, end); setScrubbing(false); };
          target.addEventListener('pointermove', move);
          for (const name of ends) target.addEventListener(name, end);
        }}>
        <canvas ref={canvas} aria-hidden className="block size-full" />
        <div aria-hidden style={{ transform: `translateY(${map.sliderTop}px)`, height: map.sliderH }} className={`pointer-events-none absolute inset-x-0 top-0 border-y border-accent/60 transition-colors duration-75 ${scrubbing ? 'bg-accent/25' : 'bg-accent/14 group-hover:bg-accent/20'}`} />
      </div>}
    </div>
  );
}
