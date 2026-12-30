import type { Block } from './types/Block';
import type { Way } from './types/Way';

/** Where a piece of a function is drawn. */
export interface Spot { block: Block; layer: number; x: number; y: number; width: number; height: number }
export interface Bend { from: Spot; to: Spot; way: Way; path: string; isBack: boolean }
export interface Flow { spots: Spot[]; bends: Bend[]; width: number; height: number }

export const row = 16, head = 20, mostRows = 14;
const letter = 7.25, gapX = 28, gapY = 44, edge = 24;
const words = (step: Block['steps'][number]): number => step.text.length + (step.note ? Math.min(step.note.length, 40) + 3 : 0);

/** From top to bottom, and the ways back at the side. */
export function layFlow(blocks: Block[]): Flow {
  const spots = new Map<number, Spot>(blocks.map(block => {
    const lines = block.steps.slice(0, mostRows);
    return [block.address, { block, layer: 0, x: 0, y: 0, width: Math.min(460, Math.max(120, ...lines.map(step => words(step) * letter + 20))), height: head + (lines.length + (block.steps.length > mostRows ? 1 : 0)) * row + 8 }];
  }));
  const next = (spot: Spot): [Way, Spot][] => spot.block.next.flatMap(([way, address]) => { const to = spots.get(address); return to ? [[way, to] as [Way, Spot]] : []; });

  // The ways that lead back to something that is still open. Without them there are no circles.
  const back = new Set<string>(), key = (from: Spot, to: Spot): string => `${from.block.address}>${to.block.address}`, state = new Map<Spot, 'open' | 'done'>(), order: Spot[] = [];
  for (const start of spots.values()) {
    if (state.has(start)) continue;
    const stack: { spot: Spot; ways: Spot[] }[] = [{ spot: start, ways: next(start).map(([, to]) => to) }];
    state.set(start, 'open');
    while (stack.length) {
      const top = stack.at(-1)!, to = top.ways.shift();
      if (!to) { state.set(top.spot, 'done'); order.push(top.spot); stack.pop(); }
      else if (state.get(to) === 'open') back.add(key(top.spot, to));
      else if (!state.has(to)) { state.set(to, 'open'); stack.push({ spot: to, ways: next(to).map(([, after]) => after) }); }
    }
  }
  for (const spot of order.reverse()) for (const [, to] of next(spot)) if (!back.has(key(spot, to))) to.layer = Math.max(to.layer, spot.layer + 1);

  const layers: Spot[][] = [], above = new Map<Spot, Spot[]>(), below = new Map<Spot, Spot[]>();
  for (const spot of spots.values()) (layers[spot.layer] ??= []).push(spot);
  for (const spot of spots.values()) for (const [, to] of next(spot)) if (!back.has(key(spot, to))) { above.set(to, [...above.get(to) ?? [], spot]); below.set(spot, [...below.get(spot) ?? [], to]); }

  const middle = (spot: Spot): number => spot.x + spot.width / 2;
  const mean = (near: Spot[] | undefined, otherwise: number): number => near?.length ? near.reduce((sum, spot) => sum + middle(spot), 0) / near.length : otherwise;
  const line = (layer: Spot[]): void => { let x = 0; for (const spot of layer) { spot.x = x; x += spot.width + gapX; } };
  layers.forEach(line);
  // Each one moves to the middle of what it belongs to, as far as its neighbours let it.
  const settle = (layer: Spot[], near: Map<Spot, Spot[]>): void => {
    const wish = new Map(layer.map(spot => [spot, mean(near.get(spot), middle(spot))]));
    layer.sort((a, b) => wish.get(a)! - wish.get(b)!);
    let least = -Infinity;
    for (const spot of layer) { spot.x = Math.max(least, wish.get(spot)! - spot.width / 2); least = spot.x + spot.width + gapX; }
    // Pushing goes to the right only, so half of it is taken back.
    const off = layer.reduce((sum, spot) => sum + middle(spot) - wish.get(spot)!, 0) / layer.length;
    for (const spot of layer) spot.x -= off;
  };
  for (let turn = 0; turn < 4; turn++) { layers.slice(1).forEach(layer => settle(layer, above)); [...layers].reverse().slice(1).forEach(layer => settle(layer, below)); }
  layers.slice(1).forEach(layer => settle(layer, above));

  const left = Math.min(...[...spots.values()].map(spot => spot.x), 0) - edge;
  let y = edge;
  for (const layer of layers) { for (const spot of layer) { spot.x -= left; spot.y = y; } y += Math.max(...layer.map(spot => spot.height)) + gapY; }
  const right = Math.max(0, ...[...spots.values()].map(spot => spot.x + spot.width));

  let lane = 0;
  const bends: Bend[] = [...spots.values()].flatMap(from => { const ways = next(from); return ways.map(([way, to], place): Bend => {
    const isBack = back.has(key(from, to)), x1 = from.x + from.width * (place + 1) / (ways.length + 1), y1 = from.y + from.height, x2 = middle(to), y2 = to.y;
    if (!isBack) { const bend = Math.min(60, (y2 - y1) / 2); return { from, to, way, isBack, path: `M${x1} ${y1}C${x1} ${y1 + bend} ${x2} ${y2 - bend} ${x2} ${y2}` }; }
    const out = right + 14 + lane++ % 12 * 8;
    return { from, to, way, isBack, path: `M${x1} ${y1}V${y1 + 12}H${out}V${y2 - 14}H${x2 + 10}V${y2}` };
  }); });
  return { spots: [...spots.values()], bends, width: right + (lane ? 14 + Math.min(lane, 12) * 8 : 0) + edge, height: Math.max(0, y - gapY) + edge };
}
