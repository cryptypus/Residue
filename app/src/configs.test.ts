import { beforeEach, expect, test, vi } from 'vitest';
import { kept, optionsFrom, usual } from './Choices';
import { chosen, configs, forgetConfig, isSame, named, ready, saveConfig, whyNotNamed } from './configs';
import { secondsOf, stepped } from './times';

vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
beforeEach(() => { configs.set(() => ({})); chosen.set(() => 'Balanced'); });

test('a config is found again, and a change is seen', () => {
  const slow = { ...usual, seconds: 900, words: '/secret', traffic: { ...usual.traffic, delay: 200, proxy: 'me:secret@1.2.3.4:1080' } };
  saveConfig(' Slow ', slow);
  expect(Object.keys(configs.get())).toEqual(['Slow']);
  expect(JSON.stringify(configs.get())).not.toContain('secret');
  expect(named(slow, configs.get(), chosen.get())).toEqual({ name: 'Slow', isChanged: false });
  expect(named({ ...slow, seconds: 60 }, configs.get(), chosen.get())).toEqual({ name: 'Slow', isChanged: true });
  expect(named(optionsFrom(ready.Quick!), configs.get(), 'Slow')).toEqual({ name: 'Quick', isChanged: false });
  saveConfig('Slower', { ...slow, seconds: 1800 }, 'Slow');
  expect(Object.keys(configs.get())).toEqual(['Slower']);
  forgetConfig('Slower');
  expect([configs.get(), chosen.get()]).toEqual([{}, 'Balanced']);
});

test('names are not used twice', () => {
  saveConfig('Slow', usual);
  expect(whyNotNamed('slow', null)).not.toBeNull();
  expect(whyNotNamed('slow', 'Slow')).toBeNull();
  expect(whyNotNamed('quick', null)).not.toBeNull();
  expect(whyNotNamed('  ', null)).not.toBeNull();
  expect(whyNotNamed('constructor', null)).toBeNull();
  expect(named(usual, configs.get(), 'constructor').name).toBe('Balanced');
});

test('the order of what was saved does not matter', () => {
  expect(isSame(Object.fromEntries(Object.entries(kept(usual)).reverse()), usual)).toBe(true);
});

test('times are read as they are written', () => {
  for (const [text, seconds] of [['2:30', 150], ['5', 300], ['30 s', 30], ['1,5 min', 90], ['1h', 3600], ['99', 3600], ['1s', 5], ['0', 0], ['no limit', 0], ['Unlimited', 0], ['∞', 0]] as const) expect(secondsOf(text), text).toBe(seconds);
  for (const text of ['', 'soon', '-5', '1:2']) expect(secondsOf(text), text).toBeNull();
});

test('steps up and down meet again', () => {
  const up = [5]; while (up.at(-1)! < 3600) up.push(stepped(up.at(-1)!, true));
  expect(up.slice(0, 7)).toEqual([5, 30, 60, 90, 120, 180, 240]);
  const down = [3600]; while (down.at(-1)! > 5) down.push(stepped(down.at(-1)!, false));
  expect(down).toEqual(up.reverse());
  expect(stepped(150, false)).toBe(120);
  expect([stepped(0, false), stepped(0, true)]).toEqual([3600, 0]);
});
