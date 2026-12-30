import { expect, test } from 'vitest';
import type { Order } from './api';
import { inTurn, orderOf } from './input';

const press = (key: string, keyCode = 0, more: object = {}): Order | null => orderOf({ key, keyCode, ctrlKey: false, altKey: false, shiftKey: false, isAltGraph: false, ...more });
test('keys mean the same inside', () => {
  expect(press('a', 65)).toEqual({ text: 'a' });
  expect(press('A', 65, { shiftKey: true })).toEqual({ text: 'A' });
  expect(press('c', 67, { ctrlKey: true })).toEqual({ keys: [17, 67] });
  expect(press('Tab', 9, { shiftKey: true })).toEqual({ keys: [16, 9] });
  expect(press('ArrowRight', 39, { ctrlKey: true, shiftKey: true })).toEqual({ keys: [17, 16, 39] });
  expect(press('F5', 116)).toEqual({ key: 116 });
  expect(press('@', 81, { ctrlKey: true, altKey: true, isAltGraph: true })).toEqual({ text: '@' });
  for (const key of ['Shift', 'Control', 'Dead', 'Meta']) expect(press(key), key).toBeNull();
});
test('orders keep their order, and old places are left out', async () => {
  const sent: Order[] = [], order = inTurn(async next => { await new Promise(done => setTimeout(done, sent.length ? 0 : 20)); sent.push(next); }, () => {});
  order({ text: 'a' }); order({ move: { x: 0.1, y: 0 } }); order({ move: { x: 0.2, y: 0 } }); order({ text: 'b' }); order({ move: { x: 0.3, y: 0 } });
  await new Promise(done => setTimeout(done, 120));
  expect(sent).toEqual([{ text: 'a' }, { move: { x: 0.2, y: 0 } }, { text: 'b' }, { move: { x: 0.3, y: 0 } }]);
});
test('after an error it goes on', async () => {
  const sent: Order[] = [], errors: unknown[] = [], order = inTurn(async next => { if ('key' in next) throw 'gone'; sent.push(next); }, why => errors.push(why));
  order({ key: 13 }); await Promise.resolve(); await new Promise(done => setTimeout(done, 5)); order({ text: 'a' }); await new Promise(done => setTimeout(done, 5));
  expect([sent, errors]).toEqual([[{ text: 'a' }], ['gone']]);
});
