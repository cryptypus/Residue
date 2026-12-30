import type { Drawn } from './types/Drawn';
import type { Way } from './types/Way';

const WIDE = 340, LANES = 12;
/** Five numbers for each function: its own, x, y, width and height. */
export interface Frames { places: Int32Array; width: number; height: number }
export interface Frame { x: number; y: number; width: number; height: number }
type Lines = Pick<CanvasRenderingContext2D, 'moveTo' | 'lineTo' | 'bezierCurveTo'>;

export const numbersOf = (text: string): Int32Array => new Int32Array(Uint8Array.from(atob(text), letter => letter.charCodeAt(0)).buffer);

const orders = new WeakMap<Int32Array, Map<number, number>>();
/** Where this function is drawn, if it is shown. */
export function frameAt({ places }: Frames, own: number): Frame | null {
  let order = orders.get(places);
  if (!order) { order = new Map(); for (let place = 0; place < places.length; place += 5) order.set(places[place]!, place); orders.set(places, order); }
  const place = order.get(own);
  return place === undefined ? null : { x: places[place + 1]!, y: places[place + 2]!, width: places[place + 3]!, height: places[place + 4]! };
}

/** From the side of one function to the side of another, at their names. */
export function pathOf(from: Frame, to: Frame, lines: Lines): void {
  const isRight = to.x > from.x + from.width, isLeft = to.x + to.width < from.x, y1 = from.y + 20, y2 = to.y + 20;
  const x1 = isLeft ? from.x : from.x + from.width, x2 = isRight ? to.x : to.x + to.width, middle = isRight || isLeft ? (x1 + x2) / 2 : Math.max(x1, x2) + 48;
  lines.moveTo(x1, y1);
  lines.bezierCurveTo(middle, y1, middle, y2, x2, y2);
}

/** The ways of one kind in a function: down from below a piece to above the next, and back up at the side. */
export function bend({ blocks, ways }: Pick<Drawn, 'blocks' | 'ways'>, kind: Way, x: number, y: number, lines: Lines): void {
  const right = blocks.reduce((most, [left]) => Math.max(most, left + WIDE), 0), counts = new Map<number, number>(), places = new Map<number, number>();
  for (const [from] of ways) counts.set(from, (counts.get(from) ?? 0) + 1);
  let lane = 0;
  for (const [from, to, way, isBack] of ways) {
    const place = (places.get(from) ?? 0) + 1, own = isBack ? lane++ % LANES : 0;
    places.set(from, place);
    if (way !== kind) continue;
    const [left, top, high] = blocks[from]!, [other, below] = blocks[to]!;
    const x1 = x + left + WIDE * place / (counts.get(from)! + 1), y1 = y + top + high, x2 = x + other + WIDE / 2, y2 = y + below;
    lines.moveTo(x1, y1);
    if (!isBack) { const by = Math.min(60, (y2 - y1) / 2); lines.bezierCurveTo(x1, y1 + by, x2, y2 - by, x2, y2); lines.lineTo(x2 - 4, y2 - 6); lines.moveTo(x2, y2); lines.lineTo(x2 + 4, y2 - 6); continue; }
    const out = x + right + 14 + own * 8;
    lines.lineTo(x1, y1 + 12); lines.lineTo(out, y1 + 12); lines.lineTo(out, y2 - 14); lines.lineTo(x2 + 10, y2 - 14); lines.lineTo(x2 + 10, y2);
  }
}
