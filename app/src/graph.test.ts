import { expect, test } from 'vitest';
import { curve, layOut } from './graph';
import type { Edge } from './types/Edge';
import type { Graph } from './types/Graph';
import type { Node } from './types/Node';

const node = (id: string, name = id, more: Partial<Node> = {}): Node => ({ id, kind: 'process', name, process: 1, path: '', line: '', depth: 'whole', exit: null, began: 0, ended: null, steps: 1, kinds: [], ...more });
const edge = (from: string, to: string, kind: Edge['kind'] = 'started', step = 0): Edge => ({ from, to, kind, count: 1, examples: [], step });
const graph: Graph = {
  nodes: [node('a'), node('b'), node('c'), ...Array.from({ length: 240 }, (_, index) => node(`h${index}`, 'helper.exe'))],
  edges: [edge('a', 'b'), edge('b', 'c', 'injected', 1), edge('c', 'a', 'file', 2), edge('a', 'c', 'pipe', 3), ...Array.from({ length: 240 }, (_, index) => edge('b', `h${index}`))], leftOut: 0,
};
const none = new Set<never>();

test('the tree follows who started whom, and many alike are one', () => {
  const { boxes, lines } = layOut(graph, none, none);
  expect(boxes).toHaveLength(4);
  const [a, b, c] = ['a', 'b', 'c'].map(id => boxes.find(box => box.id === id)!);
  const many = boxes.find(box => box.nodes.length === 240)!;
  expect([a!.x < b!.x, b!.x < c!.x, many.x === c!.x, many.y !== c!.y]).toEqual([true, true, true, true]);
  expect(lines.map(line => line.isBranch).filter(Boolean)).toHaveLength(3);
  expect(lines.find(line => line.to === many)!.edges).toHaveLength(240);
  for (const line of lines) expect(curve(line, 0)).toMatch(/^M[\d. C]+$/);
});

test('nothing covers anything else, and a group opens', () => {
  const { boxes } = layOut(graph, none, new Set(['b|process|helper.exe']));
  expect(boxes).toHaveLength(243);
  expect(new Set(boxes.map(box => `${box.x} ${box.y}`)).size).toBe(243);
});

test('circles and hidden kinds do no harm', () => {
  const round: Graph = { nodes: [node('a'), node('b')], edges: [edge('a', 'b'), edge('b', 'a')], leftOut: 0 };
  expect(layOut(round, none, none).lines).toHaveLength(2);
  expect(layOut(round, new Set(['started'] as const), none)).toMatchObject({ lines: [], boxes: [{ id: 'a' }, { id: 'b' }] });
  expect(layOut({ nodes: [], edges: [], leftOut: 0 }, none, none).boxes).toEqual([]);
});
