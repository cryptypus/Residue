import { expect, test } from 'vitest';
import { layFlow } from './flow';
import type { Block } from './types/Block';

const block = (address: number, ...next: Block['next']): Block => ({ address, next, steps: [{ address, bytes: '90', text: 'nop', note: null, target: null }] });

test('a loop goes down once and back at the side', () => {
  const { spots, bends, width, height } = layFlow([block(1, ['always', 2]), block(2, ['yes', 3], ['no', 4]), block(3, ['always', 2]), block(4)]);
  expect(spots.map(spot => spot.layer)).toEqual([0, 1, 2, 2]);
  expect(bends.filter(bend => bend.isBack).map(({ from, to }) => [from.block.address, to.block.address])).toEqual([[3, 2]]);
  expect(spots.every(spot => spot.x >= 0 && spot.y >= 0 && spot.x + spot.width <= width && spot.y + spot.height <= height)).toBe(true);
});

test('nothing lies on something else, and it is quick', () => {
  const many = Array.from({ length: 400 }, (_, at) => block(at, ...([at * 2 + 1, at * 2 + 2, at % 7 ? -1 : at >> 2].filter(to => to >= 0 && to < 400).map(to => ['case', to]) as Block['next'])));
  const began = performance.now(), { spots } = layFlow(many);
  expect(performance.now() - began).toBeLessThan(500);
  for (const a of spots) for (const b of spots) if (a !== b && a.layer === b.layer) expect(a.x + a.width <= b.x || b.x + b.width <= a.x).toBe(true);
});
