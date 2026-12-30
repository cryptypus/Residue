// Every shortcut and everything that can be set up, with sample data: node dev/setup.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
const server = await createServer({ logLevel: 'error' });
await server.listen();
const browser = await chromium.launch({ channel: 'msedge' });
const context = await browser.newContext({ viewport: { width: 1240, height: 780 }, reducedMotion: 'reduce' }), page = await context.newPage();
page.setDefaultTimeout(8000);
await page.addInitScript(() => localStorage.setItem('onboarded', 'true'));
const errors = [];
page.on('pageerror', error => errors.push(error.message));
const url = `${server.resolvedUrls.local[0]}?state=administrator`;
const key = keys => page.keyboard.press(keys), kept = name => page.evaluate(name => JSON.parse(localStorage.getItem(name)), name), data = name => page.evaluate(name => document.documentElement.dataset[name], name);
const menu = page.getByRole('navigation', { name: 'Pages' }), side = page.getByRole('complementary', { name: 'Analyze' }), tabs = page.getByRole('navigation', { name: 'Tabs' }).getByRole('listitem'), main = page.getByRole('main');
const count = async (what, number) => { await page.waitForFunction(([selector, number]) => document.querySelectorAll(selector).length === number, [what, number]); };
const view = name => main.getByRole('radio', { name }).filter({ visible: true });
try {
  await page.goto(url);
  await side.waitFor();
  assert.equal(await data('panels'), 'joined', 'Workbench comes first');
  // Tabs and pages, in Studio.
  await page.getByRole('list', { name: 'Running apps' }).getByRole('button', { name: /Notepad\+\+/ }).click();
  await key('Alt+2');
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('look'))?.layout === 'studio');
  await main.getByRole('region', { name: 'Overview' }).waitFor();
  await key('Control+o'); await count('[data-tab]', 2);
  await key('Control+n'); await count('[data-tab]', 3);
  await key('Control+4'); await key('Control+,'); await count('[data-tab]', 5);
  const active = () => page.locator('[data-tab] [aria-current=page]').innerText();
  assert.equal(await active(), 'Settings');
  await key('Control+w'); await count('[data-tab]', 4);
  await key('Control+Shift+T'); await count('[data-tab]', 5);
  const before = await active(); await key('Control+Tab'); assert.notEqual(await active(), before); await key('Control+Shift+Tab'); assert.equal(await active(), before);
  const order = () => tabs.allInnerTexts(), first = await order(); await key('Control+Shift+PageUp'); assert.notDeepEqual(await order(), first); await key('Control+Shift+PageDown'); assert.deepEqual(await order(), first);
  await key('Control+2'); await page.getByRole('complementary', { name: 'Apps' }).waitFor(); await key('Control+3'); await page.getByRole('complementary', { name: 'Recordings' }).waitFor(); await key('Control+1'); await side.waitFor();
  await key('Control+k'); await page.getByRole('combobox', { name: 'Command' }).waitFor(); await key('Escape'); await key('Control+Shift+P'); assert.equal(await page.getByRole('combobox', { name: 'Command' }).inputValue(), '>'); await key('Escape');
  // The look.
  await key('Control+b'); await side.waitFor({ state: 'hidden' }); await key('Control+b'); await side.waitFor();
  assert.equal(await menu.getByText('Analyze').count(), 0);
  await key('Control+Shift+B'); await menu.getByText('Analyze').waitFor(); assert.equal((await kept('look')).layout, 'free');
  await key('Control+Shift+B'); await menu.getByText('Analyze').waitFor({ state: 'hidden' }); assert.equal((await kept('look')).layout, 'studio');
  await tabs.filter({ hasText: 'Notepad++' }).getByRole('button').first().click();
  await view(/^Findings/).click();
  const bar = main.getByRole('region', { name: 'Activity', exact: true }).filter({ visible: true });
  await bar.waitFor(); await key('Control+j'); await bar.waitFor({ state: 'hidden' }); await key('Control+j'); await bar.waitFor();
  await key('Alt+v'); assert.equal(await data('views'), 'top'); await key('Alt+v'); assert.equal(await data('views'), 'side');
  await key('Alt+d'); assert.equal(await data('details'), 'bottom'); await key('Alt+d');
  for (const [index, name] of ['workbench', 'studio', 'dashboard', 'topdown', 'compact', 'free'].entries()) { await key(`Alt+${index + 1}`); assert.equal((await kept('look')).layout, name); }
  const seen = new Set(); for (let turn = 0; turn < 5; turn++) { seen.add(await data('theme')); await key('Alt+t'); } assert.equal(seen.size, 5); assert.equal(await data('theme'), 'graphite');
  // From the activity to the steps.
  await key('Alt+2'); await bar.getByRole('button', { name: 'Registry' }).click();
  await view(/^Timeline/).and(page.locator('[aria-checked=true]')).waitFor(); await main.getByRole('list', { name: 'Active filters' }).getByText('Registry').waitFor();
  // The list that pops up goes away again.
  await key('Alt+3'); await side.waitFor({ state: 'hidden' }); await menu.getByRole('button', { name: 'Analyze' }).click(); await side.waitFor();
  await key('Escape'); await main.locator('h2').filter({ visible: true }).first().click(); await side.waitFor({ state: 'hidden' });
  await key('Control+1'); await page.getByRole('list', { name: 'Running apps' }).getByRole('button', { name: /Discord/ }).click(); await side.waitFor({ state: 'hidden' });
  // Widths, by mouse and by keyboard.
  await key('Alt+1'); await side.waitFor();
  const grip = page.getByRole('separator', { name: 'Width of the list' }), box = await grip.boundingBox();
  await page.mouse.move(box.x + 2, 400); await page.mouse.down(); await page.mouse.move(box.x + 82, 400, { steps: 4 }); await page.mouse.up();
  assert.ok(Math.abs((await side.boundingBox()).width - 320) < 4);
  await grip.focus(); await key('ArrowLeft'); assert.ok(Math.abs((await side.boundingBox()).width - 296) < 4);
  // Shortcuts of one's own.
  await key('Control+,'); await view('Shortcuts').click();
  const row = name => main.getByRole('button', { name: new RegExp(`^${name}: `) });
  await row('Commands').click(); await key('Control+o'); await main.getByRole('alert').getByText('Ctrl O is Open file').waitFor(); const now = await tabs.count();
  await key('F2'); await main.getByRole('button', { name: 'Commands: F2' }).waitFor(); assert.equal(await tabs.count(), now, 'a refused shortcut does nothing');
  await key('Control+k'); assert.equal(await page.getByRole('combobox', { name: 'Command' }).count(), 0); await key('F2'); await page.getByRole('combobox', { name: 'Command' }).waitFor(); await key('Escape');
  await row('Next theme').click(); await key('Delete'); await main.getByRole('button', { name: 'Next theme: none' }).waitFor(); await key('Alt+t'); assert.equal(await data('theme'), 'graphite');
  // Pictures to click, and all of it is still there next time.
  await view('Appearance').click(); await main.getByRole('group', { name: 'Theme' }).getByRole('button', { name: 'Paper' }).click(); await main.getByRole('button', { name: 'Green' }).click(); await main.getByRole('radiogroup', { name: 'Menu', exact: true }).getByRole('radio', { name: 'Top' }).click();
  await page.reload(); await menu.waitFor();
  const { layout, theme, accent, own } = await kept('look'); assert.deepEqual([layout, theme, accent, own.menu, await data('theme'), await data('accent')], ['free', 'paper', 'green', 'top', 'paper', 'green']);
  assert.ok((await menu.boundingBox()).y < 40, 'the menu is on top'); await key('F2'); await page.getByRole('combobox', { name: 'Command' }).waitFor(); await key('Escape');
  await key('Control+,'); await view('Appearance').click(); await main.getByRole('button', { name: 'Reset', exact: true }).click(); assert.equal((await kept('look')).theme, 'graphite');
  await view('Shortcuts').click(); await main.getByRole('button', { name: 'Reset all' }).click(); assert.deepEqual(await kept('keys'), {});
  // What cannot be read does no harm.
  await page.evaluate(() => { localStorage.setItem('look', '{"layout":"x","own":5}'); localStorage.setItem('keys', '{'); }); await page.reload(); await menu.waitFor();
  assert.deepEqual(errors, []);
  console.log('Everything works');
} catch (error) { await page.screenshot({ path: 'dev/failed.png' }); console.log(error); process.exitCode = 1; }
await browser.close();
await server.close();
process.exit();
