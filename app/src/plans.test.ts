import { expect, test } from 'vitest';
import { keptPlan, misfit, parts, planFrom, skipsWith, usual } from './plans';

test('arguments are never kept', () => {
  expect(keptPlan({ ...usual.app, words: '--password x' })).not.toHaveProperty('words');
  expect(planFrom('script', { words: 'x', seconds: 60, sort: 'game' })).toMatchObject({ sort: 'script', words: '', seconds: 60, compares: true });
});
test('a part can be left out and taken back', () => {
  const [, groups] = parts.find(([name]) => name === 'Services and tasks')!;
  const without = skipsWith(['crypto'], groups, false);
  expect(without).toEqual(['crypto', ...groups]);
  expect(skipsWith(skipsWith(without, groups, false), groups, true)).toEqual(['crypto']);
});
test('a file has to fit', () => {
  expect(misfit('script', 'C:\\a.PS1')).toBeNull();
  expect(misfit('game', 'C:\\a.ps1')).not.toBeNull();
  expect(misfit('installer', 'C:\\a.msi')).toBeNull();
  expect(misfit('app', 'C:\\a.msi')).not.toBeNull();
});
