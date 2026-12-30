import { ChevronLeft, ChevronRight, Maximize2, Minus, Plus } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from './api';
import type { Shown } from './Code';
import { bend, frameAt, numbersOf, pathOf, type Frames } from './codeSheet';
import type { Drawn } from './types/Drawn';
import type { Step } from './types/Step';
import type { Ties } from './types/Ties';
import type { Way } from './types/Way';
import { IconButton } from './ui';
import { count, hex, textOf } from './words';

const HEAD = 20, ROW = 16, WIDE = 340, MOST_ROWS = 400, MOST_ZOOM = 2;
/** So many functions or boxes are asked for at once, and kept. */
const AT_ONCE = 300, MOST_DRAWN = 20_000, MOST_READ = 4000;
const dashes: Record<Way, number[]> = { always: [], yes: [], no: [5, 4], case: [1, 3] };

/** Functions with their pieces and the ways between them, on one sheet like a map. Very many come in parts. */
export function CodeGraph({ at, source, only, isOn, goal, went, chosen, here, onGo, onChoose, onOpen, onError }: Shown & { onOpen: (address: number) => void }) {
  const [frames, setFrames] = useState<(Frames & { part: number; parts: number }) | null>(null);
  /** Which part, or the one that a function is in. */
  const [asking, setAsking] = useState<{ part: number | null; holding: number | null }>(() => ({ part: null, holding: chosen ?? goal?.place.function ?? null }));
  const [error, setError] = useState<string | null>(null);
  const [percent, setPercent] = useState(0);
  const [ties, setTies] = useState<Ties | null>(null);
  const box = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null);
  const camera = useRef({ x: 0, y: 0, zoom: 0 }), size = useRef({ width: 0, height: 0 });
  const drawn = useRef(new Map<number, Drawn>()), read = useRef(new Map<string, Step[]>());
  const asked = useRef(new Set<string>()), waiting = useRef<ReturnType<typeof setTimeout>>(undefined), turn = useRef(0);
  const draw = useRef<() => void>(() => {});
  const plan = useCallback((): void => { if (!turn.current) turn.current = requestAnimationFrame(() => { turn.current = 0; draw.current(); }); }, []);
  useEffect(() => () => { cancelAnimationFrame(turn.current); turn.current = 0; clearTimeout(waiting.current); }, []);

  useEffect(() => { let isOver = false; api.code_sheet({ source, only, ...asking }).then(sheet => { if (isOver) return; camera.current = { x: 0, y: 0, zoom: 0 }; setFrames({ ...sheet, places: numbersOf(sheet.places) }); }, problem => { if (!isOver) setError(textOf(problem)); }); return () => { isOver = true; }; }, [source, only, asking]);
  useEffect(() => { let isOver = false; setTies(null); if (chosen !== null) api.code_ties({ source, function: chosen }).then(found => { if (!isOver) setTies(found); }, () => { /* Then there are no lines. */ }); return () => { isOver = true; }; }, [source, chosen]);
  useEffect(plan, [plan, isOn, frames, chosen, ties]);

  const fitting = (): number => frames && frames.width > 0 ? Math.min(MOST_ZOOM, (size.current.width - 24) / frames.width, (size.current.height - 24) / frames.height) : 1;
  const zoomTo = (zoom: number, x = size.current.width / 2, y = size.current.height / 2): void => {
    const now = camera.current, next = Math.min(MOST_ZOOM, Math.max(Math.min(1, fitting()) * 0.8, zoom));
    camera.current = { zoom: next, x: now.x + x / now.zoom - x / next, y: now.y + y / now.zoom - y / next };
    plan();
  };
  const fit = (): void => { if (!frames) return; const zoom = fitting(), { width, height } = size.current; camera.current = { zoom, x: (frames.width - width / zoom) / 2, y: (frames.height - height / zoom) / 2 }; plan(); };
  /** So that this place is in the upper middle and can be read. */
  const show = (x: number, y: number): void => { const zoom = Math.max(camera.current.zoom, 0.9), { width, height } = size.current; camera.current = { zoom, x: x - width / zoom / 2, y: y - height / zoom / 4 }; plan(); };

  // What is missing is asked for once nothing has moved for a moment.
  const ask = (functions: number[], blocks: [number, number][]): void => {
    clearTimeout(waiting.current);
    if (functions.length + blocks.length === 0) return;
    waiting.current = setTimeout(() => {
      const some = functions.filter(own => !asked.current.has(`${own}`)).slice(0, AT_ONCE), few = blocks.filter(own => !asked.current.has(own.join())).slice(0, AT_ONCE);
      const names = [...some.map(String), ...few.map(own => own.join())];
      for (const name of names) asked.current.add(name);
      const done = (list: string[]): void => { for (const name of list) asked.current.delete(name); plan(); };
      if (some.length) void api.code_drawn({ source, functions: some }).then(found => { if (drawn.current.size > MOST_DRAWN) drawn.current.clear(); for (const own of found) drawn.current.set(own.function, own); done(some.map(String)); }, onError);
      if (few.length) void api.code_steps({ ...at, source, blocks: few }).then(found => { if (read.current.size > MOST_READ) read.current.clear(); found.forEach((steps, index) => read.current.set(few[index]!.join(), steps)); done(few.map(own => own.join())); }, onError);
    }, 60);
  };

  draw.current = () => {
    const el = canvas.current, ctx = el?.getContext('2d'), { width, height } = size.current;
    if (!el || !ctx || !frames || !isOn || width === 0) return;
    if (camera.current.zoom === 0) { fit(); return; }
    const { x, y, zoom } = camera.current, dpr = window.devicePixelRatio || 1, { places } = frames;
    if (el.width !== Math.round(width * dpr) || el.height !== Math.round(height * dpr)) { el.width = Math.round(width * dpr); el.height = Math.round(height * dpr); }
    const styles = getComputedStyle(document.documentElement), colour = (name: string): string => styles.getPropertyValue(name).trim() || '#888';
    const [text, quiet, edge, line, bg, accent] = ['--text', '--quiet', '--edge', '--line', '--bg', '--accent'].map(colour) as [string, string, string, string, string, string];
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.setTransform(dpr * zoom, 0, 0, dpr * zoom, -x * zoom * dpr, -y * zoom * dpr);
    const right = x + width / zoom, bottom = y + height / zoom, thin = 1 / zoom, isReadable = zoom >= 0.5, font = `12px ${colour('--font-mono') || 'monospace'}`;
    const noFunctions: number[] = [], noBlocks: [number, number][] = [];
    ctx.textBaseline = 'middle';
    for (let place = 0; place < places.length; place += 5) {
      const own = places[place]!, fx = places[place + 1]!, fy = places[place + 2]!, fw = places[place + 3]!, fh = places[place + 4]!;
      if (fx > right || fy > bottom || fx + fw < x || fy + fh < y) continue;
      const isChosen = own === chosen, lines = drawn.current.get(own);
      ctx.fillStyle = bg;
      ctx.fillRect(fx, fy, fw, fh);
      ctx.strokeStyle = isChosen ? accent : line;
      ctx.lineWidth = isChosen ? Math.max(2, 2 * thin) : thin;
      ctx.strokeRect(fx, fy, fw, fh);
      if (!lines) { if (fh * zoom >= 6) noFunctions.push(own); else { ctx.fillStyle = quiet; ctx.globalAlpha = 0.4; ctx.fillRect(fx, fy, fw, fh); ctx.globalAlpha = 1; } continue; }
      if (zoom >= 0.3) { ctx.save(); ctx.beginPath(); ctx.rect(fx, fy, fw, 40); ctx.clip(); ctx.fillStyle = text; ctx.font = `600 ${font.replace('12px', '18px')}`; ctx.fillText(lines.name, fx + 16, fy + 21); ctx.restore(); }
      if (zoom >= 0.06) {
        for (const kind of ['always', 'yes', 'no', 'case'] as const) {
          ctx.beginPath();
          bend(lines, kind, fx, fy, ctx);
          ctx.setLineDash(dashes[kind]);
          ctx.strokeStyle = kind === 'always' ? edge : text;
          ctx.lineWidth = Math.max(1.25, thin * 0.6);
          ctx.stroke();
        }
        ctx.setLineDash([]);
      }
      lines.blocks.forEach(([bx, by, high, address, steps], block) => {
        const left = fx + bx, top = fy + by;
        if (left > right || top > bottom || left + WIDE < x || top + high < y) return;
        ctx.fillStyle = zoom < 0.06 ? quiet : isReadable ? bg : line;
        if (zoom < 0.06) ctx.globalAlpha = 0.55;
        ctx.fillRect(left, top, WIDE, high);
        ctx.globalAlpha = 1;
        if (zoom >= 0.06) { ctx.strokeStyle = edge; ctx.lineWidth = Math.max(1, thin * 0.7); ctx.strokeRect(left, top, WIDE, high); }
        if (!isReadable) return;
        const known = read.current.get(`${own},${block}`);
        if (!known) noBlocks.push([own, block]);
        ctx.save(); ctx.beginPath(); ctx.rect(left, top, WIDE - 4, high); ctx.clip();
        ctx.font = font; ctx.fillStyle = quiet; ctx.fillText(hex(address), left + 8, top + HEAD / 2 + 1);
        const first = Math.max(0, Math.floor((y - top - HEAD) / ROW)), last = Math.min(known?.length ?? 0, Math.ceil((bottom - top - HEAD) / ROW));
        for (let index = first; index < last; index++) {
          const step = known![index]!, middle = top + HEAD + index * ROW + ROW / 2, wide = ctx.measureText(step.text).width;
          ctx.fillStyle = text; ctx.fillText(step.text, left + 8, middle);
          if (step.target !== null) ctx.fillRect(left + 8, middle + 7, wide, 0.75);
          if (step.note) { ctx.fillStyle = quiet; ctx.fillText(` ; ${step.note}`, left + 8 + wide, middle); }
        }
        if (steps > MOST_ROWS && known) { ctx.fillStyle = quiet; ctx.fillText(count(steps - MOST_ROWS, 'more', 'more'), left + 8, top + HEAD + MOST_ROWS * ROW + ROW / 2); }
        ctx.restore();
      });
    }
    // From the chosen function to those that it calls, and from those that call it.
    const from = chosen === null ? null : frameAt(frames, chosen);
    if (from && ties) for (const [others, dash] of [[ties.calls, []], [ties.callers, [6 * thin, 5 * thin]]] as [Ties['calls'], number[]][]) {
      ctx.setLineDash(dash); ctx.strokeStyle = accent; ctx.lineWidth = 1.25 * thin; ctx.globalAlpha = 0.7; ctx.beginPath();
      for (const [other] of others) { const to = frameAt(frames, other); if (to) pathOf(from, to, ctx); }
      ctx.stroke(); ctx.setLineDash([]); ctx.globalAlpha = 1;
    }
    setPercent(Math.max(1, Math.round(zoom * 100)));
    ask(noFunctions, noBlocks);
  };

  /** What is at this place in the window. */
  const hit = (clientX: number, clientY: number): { own: number; address: number; step: Step | null } | null => {
    const around = canvas.current?.getBoundingClientRect(), { x, y, zoom } = camera.current;
    if (!around || !frames) return null;
    const px = x + (clientX - around.left) / zoom, py = y + (clientY - around.top) / zoom, { places } = frames;
    for (let place = 0; place < places.length; place += 5) {
      const fx = px - places[place + 1]!, fy = py - places[place + 2]!;
      if (fx < 0 || fy < 0 || fx > places[place + 3]! || fy > places[place + 4]!) continue;
      const own = places[place]!, blocks = drawn.current.get(own)?.blocks, index = blocks?.findIndex(([bx, by, high]) => fx >= bx && fx <= bx + WIDE && fy >= by && fy <= by + high) ?? -1, block = blocks?.[index];
      const step = block && zoom >= 0.5 ? read.current.get(`${own},${index}`)?.[Math.floor((fy - block[1] - HEAD) / ROW)] ?? null : null;
      return { own, address: step?.address ?? block?.[3] ?? blocks?.[0]?.[3] ?? 0, step };
    }
    return null;
  };

  const handlers = useRef({ wheel: (_: WheelEvent): void => {}, measure: (): void => {} });
  handlers.current = {
    wheel: event => { event.preventDefault(); const around = canvas.current!.getBoundingClientRect(); zoomTo(camera.current.zoom * 1.2 ** (-event.deltaY / 100), event.clientX - around.left, event.clientY - around.top); },
    measure: () => { const el = box.current; if (el && el.clientWidth > 0) { size.current = { width: el.clientWidth, height: el.clientHeight }; plan(); } },
  };
  useEffect(() => {
    const el = box.current!, wheel = (event: WheelEvent): void => handlers.current.wheel(event), observer = new ResizeObserver(() => handlers.current.measure());
    handlers.current.measure();
    el.addEventListener('wheel', wheel, { passive: false });
    observer.observe(el);
    return () => { el.removeEventListener('wheel', wheel); observer.disconnect(); };
  }, []);

  // It opens with everything in sight. Where the list was already, it does not go again.
  useEffect(() => {
    if (!frames || !goal || went.current === goal.turn) return;
    const { function: own, address } = goal.place, frame = frameAt(frames, own);
    // It is in another part.
    if (!frame) { if (asking.holding !== own) setAsking({ part: null, holding: own }); return; }
    went.current = goal.turn;
    here.current = { row: goal.place.row, address };
    const move = (): void => { const block = drawn.current.get(own)?.blocks.filter(([, , , start]) => start <= address).sort((a, b) => b[3] - a[3])[0]; show(frame.x + (block ? block[0] + WIDE / 2 : frame.width / 2), frame.y + (block && block[3] !== drawn.current.get(own)!.blocks[0]![3] ? block[1] : 0)); };
    if (drawn.current.has(own)) move(); else void api.code_drawn({ source, functions: [own] }).then(([found]) => { if (found) drawn.current.set(own, found); move(); }, onError);
  });

  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>): void => {
    if (event.button !== 0) return;
    const { clientX, clientY, currentTarget: el } = event, was = { ...camera.current };
    let isDrag = false;
    el.setPointerCapture(event.pointerId);
    const move = (now: PointerEvent): void => { const dx = now.clientX - clientX, dy = now.clientY - clientY; if (!isDrag && Math.hypot(dx, dy) < 4) return; isDrag = true; camera.current = { ...was, x: was.x - dx / was.zoom, y: was.y - dy / was.zoom }; plan(); };
    const end = (): void => {
      el.removeEventListener('pointermove', move);
      if (isDrag) return;
      const there = hit(clientX, clientY);
      if (there) here.current = { row: 0, address: there.address };
      if (there?.step && there.step.target !== null) onGo(there.step.target); else onChoose(there ? there.own : null);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('lostpointercapture', end, { once: true });
  };
  const onKeyDown = (event: React.KeyboardEvent): void => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const by = 80 / camera.current.zoom, step = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[event.key];
    if (step) { camera.current = { ...camera.current, x: camera.current.x + step[0]!, y: camera.current.y + step[1]! }; plan(); }
    else if (event.key === '+' || event.key === '-') zoomTo(camera.current.zoom * (event.key === '+' ? 1.3 : 1 / 1.3));
    else if (event.key === 'Home') fit();
    else if (event.key === 'Enter' && here.current) onOpen(here.current.address);
    else return;
    event.preventDefault();
  };
  return (
    <div className="relative min-h-0 flex-1 overflow-hidden">
      <div ref={box} role="application" aria-label="Graph" aria-description="Drag to move, wheel to zoom, double-click to open in the list" tabIndex={0} data-drawn={frames ? frames.places.length / 5 : undefined} className="inside absolute inset-0 cursor-grab touch-none select-none active:cursor-grabbing" onPointerDown={onPointerDown} onKeyDown={onKeyDown}
        onPointerMove={event => { if (event.buttons === 0) event.currentTarget.style.cursor = hit(event.clientX, event.clientY)?.step?.target != null ? 'pointer' : ''; }}
        onDoubleClick={event => { const there = hit(event.clientX, event.clientY); if (there && there.step?.target == null) onOpen(there.address); }}><canvas ref={canvas} aria-hidden className="block size-full" /></div>
      {error ? <p role="alert" className="absolute px-(--pad) py-4 text-warn">{error}</p> : !frames && <p className="absolute px-(--pad) py-4 text-quiet">Drawing…</p>}
      {frames && frames.parts > 1 && <div className="num absolute bottom-3 left-3 flex items-center rounded-lg border border-line bg-surface p-1 text-small"><IconButton icon={ChevronLeft} label="Previous part" disabled={frames.part === 0} onClick={() => setAsking({ part: frames.part - 1, holding: null })} className="disabled:opacity-40" /><span role="status">{(frames.part + 1).toLocaleString()} of {frames.parts.toLocaleString()}</span><IconButton icon={ChevronRight} label="Next part" disabled={frames.part + 1 >= frames.parts} onClick={() => setAsking({ part: frames.part + 1, holding: null })} className="disabled:opacity-40" /></div>}
      <div className="absolute right-3 bottom-3 flex items-center gap-1 rounded-lg border border-line bg-surface p-1 text-small">
        {(['yes', 'no', 'case'] as const).map(way => <span key={way} className="hidden items-center gap-1.5 px-1.5 @xl:flex"><svg aria-hidden width="22" height="8"><line x1="0" y1="4" x2="22" y2="4" stroke="var(--text)" strokeWidth="1.5" strokeDasharray={dashes[way].join(' ')} /></svg>{{ yes: 'Yes', no: 'No', case: 'Case' }[way]}</span>)}
        <IconButton icon={Minus} label="Smaller" onClick={() => zoomTo(camera.current.zoom / 1.5)} /><span role="status" className="num w-10 text-center text-quiet">{percent}%</span><IconButton icon={Plus} label="Larger" onClick={() => zoomTo(camera.current.zoom * 1.5)} /><IconButton icon={Maximize2} label="Show all" onClick={fit} />
      </div>
    </div>
  );
}
