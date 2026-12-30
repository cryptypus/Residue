import { beforeEach, expect, test, vi } from 'vitest';

vi.hoisted(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal('localStorage', { getItem: (name: string) => kept.get(name) ?? null, setItem: (name: string, value: string) => { kept.set(name, value); } });
  vi.stubGlobal('document', { documentElement: { dataset: {}, style: { fontSize: '', setProperty: () => {} } } });
});
const { changeZoom, look, nextTheme, readLook, resetZoom, setLook, setShape, shapeOf, shapes, themes, toggleNames, usual } = await import('./look');
const { actions, changedKeys, keysFor, pressed, setKeys, whyNot } = await import('./keys');
beforeEach(() => { look.set(() => usual); changedKeys.set(() => ({})); });

test('a changed layout becomes the own one, and a known one again when changed back', () => {
  setShape({ menu: 'right' });
  expect(look.get().layout).toBe('free');
  expect(shapeOf(look.get())).toEqual({ ...shapes.workbench, menu: 'right' });
  setShape({ menu: 'left' });
  expect(look.get().layout).toBe('workbench');
  setLook({ layout: 'free' });
  expect(shapeOf(look.get()).menu).toBe('right');
});
test('names come and go', () => {
  toggleNames();
  expect(shapeOf(look.get()).names).toBe('off');
  toggleNames();
  expect(look.get().layout).toBe('workbench');
});
test('themes go round', () => { for (const _ of themes) nextTheme(); expect(look.get().theme).toBe('graphite'); });
test('zoom stays in bounds and scales the root font size', () => {
  expect(changeZoom(10)).toBe(110);
  expect(document.documentElement.style.fontSize).toBe('17.60px');
  expect(changeZoom(200)).toBe(180);
  expect(changeZoom(-200)).toBe(60);
  resetZoom();
  expect(look.get().zoom).toBe(100);
  expect(document.documentElement.style.fontSize).toBe('');
  expect(readLook({ zoom: 500 }).zoom).toBe(100);
  expect(readLook({ zoom: 125 }).zoom).toBe(125);
});
test('nothing unknown is taken from what was remembered', () => {
  const read = readLook({ layout: 'x', theme: 1, listWidth: 9000, own: { menu: 'right', names: 'x' } } as never);
  expect(read).toEqual({ ...usual, own: { ...shapes.workbench, menu: 'right' } });
  expect(readLook({}, true).theme).toBe('light');
  expect(readLook(JSON.parse(JSON.stringify({ ...usual, layout: 'free', own: { ...shapes.topdown, list: 'right' } })) as never).own).toEqual({ ...shapes.topdown, list: 'right' });
});
test('no two actions begin with the same keys, and all of them are allowed', () => {
  expect(new Set(actions.map(action => action.keys)).size).toBe(actions.length);
  for (const { id, keys } of actions) expect(whyNot(id, keys)).toBeNull();
});
test('keys are read, changed and refused', () => {
  const press = (key: string, code: string, more = {}) => pressed({ key, code, ctrlKey: true, altKey: false, shiftKey: false, metaKey: false, ...more });
  expect(press('t', 'KeyT', { shiftKey: true })).toBe('Ctrl+Shift+T');
  expect(press('!', 'Digit1', { shiftKey: true })).toBe('Ctrl+Shift+1');
  expect(press('Control', 'ControlLeft')).toBeNull();
  expect(whyNot('open', 'Ctrl+K')).toBe('Ctrl K is Commands');
  expect(whyNot('open', 'G')).not.toBeNull();
  expect(whyNot('open', 'Ctrl+C')).not.toBeNull();
  setKeys('everything', 'F2');
  expect(keysFor('everything')).toBe('F2');
  expect(whyNot('open', 'Ctrl+K')).toBeNull();
  setKeys('everything', 'Ctrl+K');
  expect(changedKeys.get()).toEqual({});
});
