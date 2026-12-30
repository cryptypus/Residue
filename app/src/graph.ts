import type { Edge } from './types/Edge';
import type { EdgeKind } from './types/EdgeKind';
import type { Graph } from './types/Graph';
import type { Node } from './types/Node';

/** One box: a node, or several alike that lead nowhere. */
export interface Box { id: string; nodes: Node[]; parent: string | null; x: number; y: number }
export interface Line { from: Box; to: Box; edges: Edge[]; kind: EdgeKind; isBranch: boolean }
export interface Layout { boxes: Box[]; lines: Line[]; width: number; height: number }

export const wide = 216, high = 44;
const across = wide + 72, down = high + 14, edge = 24;
/** What makes one thing the parent of another, the best first. */
const order: EdgeKind[] = ['started', 'handed', 'injected', 'pipe', 'file'];

/** A tree from left to right. Everything that is not part of it is drawn over it. */
export function layOut(graph: Graph, hidden: ReadonlySet<EdgeKind>, opened: ReadonlySet<string>): Layout {
  const nodes = new Map(graph.nodes.map(node => [node.id, node]));
  const edges = graph.edges.filter(({ kind, from, to }) => !hidden.has(kind) && from !== to && nodes.has(from) && nodes.has(to));
  const parents = new Map<string, string>();
  const isAbove = (id: string, below: string): boolean => { for (let now: string | undefined = below; now; now = parents.get(now)) if (now === id) return true; return false; };
  for (const { from, to } of [...edges].sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind) || a.step - b.step)) if (!parents.has(to) && !isAbove(to, from)) parents.set(to, from);

  const children = Map.groupBy(graph.nodes, node => parents.get(node.id) ?? '');
  const links = new Map<string, number>();
  for (const { from, to } of edges) for (const id of [from, to]) links.set(id, (links.get(id) ?? 0) + 1);
  const boxes: Box[] = [], boxOf = new Map<string, Box>();
  let row = 0;
  const place = (from: Node[], parent: string | null, depth: number): number[] => {
    // Many of the same kind that do nothing else become one.
    const groups = new Map<string, Node[]>();
    for (const node of from) {
      const isLeaf = !children.has(node.id) && (links.get(node.id) ?? 0) <= 1;
      const key = isLeaf ? `${parent}|${node.kind}|${node.name.toLowerCase()}` : node.id;
      groups.set(key, [...(groups.get(key) ?? []), node]);
    }
    return [...groups].flatMap(([key, alike]) => alike.length > 2 && !opened.has(key) ? [{ id: key, nodes: alike }] : alike.map(node => ({ id: node.id, nodes: [node] }))).map(({ id, nodes: own }) => {
      const box: Box = { id, nodes: own, parent, x: edge + depth * across, y: 0 };
      boxes.push(box);
      for (const node of own) boxOf.set(node.id, box);
      const below = own.length === 1 ? place(children.get(own[0]!.id) ?? [], own[0]!.id, depth + 1) : [];
      box.y = below.length ? (below[0]! + below.at(-1)!) / 2 : edge + row++ * down;
      return box.y;
    });
  };
  place(children.get('') ?? [], null, 0);

  const lines = new Map<string, Line>();
  for (const found of edges) {
    const from = boxOf.get(found.from)!, to = boxOf.get(found.to)!, key = `${from.id}>${to.id}>${found.kind}`;
    const known = lines.get(key);
    if (known) known.edges.push(found);
    else if (from !== to) lines.set(key, { from, to, edges: [found], kind: found.kind, isBranch: to.parent !== null && boxOf.get(to.parent) === from });
  }
  return { boxes, lines: [...lines.values()], width: Math.max(0, ...boxes.map(box => box.x + wide)) + edge, height: Math.max(0, ...boxes.map(box => box.y + high)) + edge };
}

/** Branches run from side to side. Others bend outwards, so that they are not taken for one. `shift` keeps several apart. */
export function curve({ from, to }: Line, shift: number): string {
  const y1 = from.y + high / 2 + shift, y2 = to.y + high / 2 + shift;
  if (to.x > from.x) { const x1 = from.x + wide, middle = (x1 + to.x) / 2; return `M${x1} ${y1}C${middle} ${y1} ${middle} ${y2} ${to.x} ${y2}`; }
  const x1 = from.x + wide, x2 = to.x + wide, out = Math.max(x1, x2) + 48;
  return `M${x1} ${y1}C${out} ${y1} ${out} ${y2} ${x2} ${y2}`;
}
