import { expect, test } from 'vitest';
import { fuzzy } from './commands';
import type { Item } from './types/Item';
import { canGo, count, filterName, isLeft, isUninstallEntry, moment, narrowed, parts, size } from './words';

test('sizes, counts and times read naturally', () => {
  expect([size(0), size(999), size(1000), size(1_500_000), size(999_600), size(24_600_000)]).toEqual(['0 B', '999 B', '1 KB', '1.5 MB', '1 MB', '25 MB']);
  expect([count(1, 'file'), count(2, 'file')]).toEqual(['1 file', '2 files']);
  expect(moment(new Date(2026, 4, 3, 9, 5).getTime() / 1000, new Date(2026, 4, 3, 20))).toMatch(/^Today, /);
});
test('a value is named by itself and placed in its key', () => {
  expect(parts({ path: 'HKCU\\Software\\Run', value: 'Fern' })).toEqual({ name: 'Fern', place: 'HKCU\\Software\\Run' });
  expect(parts({ path: 'HKCU\\Software\\Run', value: '' }).name).toBe('(Default)');
  expect(parts({ path: 'C:\\Apps\\Fern', value: null })).toEqual({ name: 'Fern', place: 'C:\\Apps' });
});
test('only a direct uninstall entry means that a program is installed', () => {
  expect(isUninstallEntry({ kind: 'key', path: 'HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Fern' })).toBe(true);
  expect(isUninstallEntry({ kind: 'key', path: 'HKCU\\Software\\Fern\\Uninstall' })).toBe(false);
});
test('changed settings can go back once, and new things can go', () => {
  const item: Item = { index: 0, kind: 'value', what: 'changed', path: 'HKCU\\Software', value: 'a', contents: 0, bytes: 0, owner: 'unsure', isStillThere: true, refused: 'It was there before', canRevert: true, isBack: false, role: null, certainty: null, entry: null };
  expect([canGo(item), isLeft(item)]).toEqual([true, true]);
  const back = { ...item, canRevert: false, isBack: true };
  expect([canGo(back), isLeft(back)]).toEqual([false, false]);
  expect(canGo({ ...item, what: 'added', canRevert: false, refused: null })).toBe(true);
});
test('a filter says what it does', () => {
  expect([filterName({ field: 'action', value: 'wroteFile' }), filterName({ field: 'time', value: '60-125' }), filterName({ field: 'size', value: '>1mb' })]).toEqual(['Action: Wrote', 'Time: 1:00–2:05', 'Size: >1mb']);
});
test('the command bar forgives missing letters and prefers the start of words', () => {
  expect(fuzzy('nwrec', 'New recording')).not.toBeNull();
  expect(fuzzy('xyz', 'New recording')).toBeNull();
  expect(fuzzy('app', 'All apps')!).toBeGreaterThan(fuzzy('app', 'Snapped')!);
});
test('a group becomes a narrower question', () => {
  expect(narrowed('action:write path:*.dll | group by folder | top 5', 'folder', 'C:\\Fern Notes')).toBe('action:write path:*.dll path:"C:\\Fern Notes\\*"');
  expect(narrowed('| group by type', 'type', 'dll')).toBe('path:*.dll');
  expect(narrowed('note:"a | b" | group by recording', 'recording', 'Say "hi"')).toBe('note:"a | b" recording:"Say hi"');
});
