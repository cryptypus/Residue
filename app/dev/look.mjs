// Pictures of every state with sample data, and an accessibility check: node dev/look.mjs <folder>
import { mkdirSync } from 'node:fs';
import axe from 'axe-core';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
const out = process.argv[2];
mkdirSync(out, { recursive: true });
const server = await createServer({ logLevel: 'error' });
await server.listen();
await server.warmupRequest('/src/main.tsx');
const browser = await chromium.launch({ channel: 'msedge' });
const press = (page, name, within = page) => within.getByRole('button', { name }).first().click();
const side = (page, name) => page.getByRole('navigation', { name: 'Pages' }).getByRole('button', { name }).click();
const pick = async (page, list, name) => { await page.getByRole('list', { name: list }).getByRole('button', { name }).click(); await page.waitForTimeout(350); };
const file = act => async page => { await press(page, 'Open file'); await page.getByText('SHA-256').waitFor(); await act?.(page); };
const view = name => page => page.getByRole('radio', { name }).first().click();
const watch = act => async page => { await pick(page, 'Running apps', /Notepad\+\+/); await page.getByText('Watching').first().waitFor(); await act?.(page); };
const app = act => async page => { await side(page, 'Apps'); await pick(page, 'Installed apps', /Firefox/); await act?.(page); };
const record = act => async page => { await side(page, 'Record'); await pick(page, 'Recordings', /Notepad\+\+/); await act?.(page); };
const fresh = act => async page => { await side(page, 'Record'); await press(page, 'New recording'); await act?.(page); };
const light = act => async page => { await page.evaluate(() => { document.documentElement.dataset.theme = 'light'; }); await act(page); };
const key = keys => page => page.keyboard.press(keys);
const both = (...acts) => async page => { for (const act of acts) { await act(page); await page.waitForTimeout(250); } };
const boxed = async page => { await press(page, 'Run in sandbox'); await press(page, 'Run', page.getByRole('main')); await page.getByText('Running', { exact: true }).waitFor(); await page.getByRole('button', { name: 'Sandbox screen' }).waitFor(); };
const ran = act => async page => { await side(page, 'Record'); await pick(page, 'Recordings', /Invoice Setup/); await act?.(page); };
const allOf = act => async page => { await side(page, 'Record'); await press(page, 'All recordings'); await page.getByRole('main').getByText('Steam').first().waitFor(); await act?.(page); };
const question = async (page, text) => { await page.getByLabel('Question for all recordings').fill(text); await press(page, 'Ask'); await page.waitForTimeout(500); };
const pickTwo = async page => { await page.getByLabel('Row 1').check(); await page.getByLabel('Row 2').check(); };
const watchedOne = act => async page => { await side(page, 'Record'); await page.getByRole('list', { name: 'Recordings' }).getByRole('button').first().click(); await page.waitForTimeout(350); await act(page); };
const replay = async page => { await view(/Replay/)(page); await page.getByRole('slider', { name: 'Time' }).fill('40000000'); await page.waitForTimeout(300); };
const opened = async page => {
  for (const name of [/^Traffic/, /^Planted files/, /^Machine/]) await page.getByRole('button', { name }).click();
  await page.getByLabel('Speed').fill('512'); await page.getByLabel('Blocked').fill('example.com\n:25'); await press(page, 'Add server'); await page.getByLabel('Address').fill('*.invoice.example'); await page.getByLabel('Answer').fill('<h1>Hello</h1>'); await press(page, 'Add files…');
};
const small = { width: 760, height: 480 };
const removing = async page => { await press(page, /^Remove \d/); await page.getByRole('button', { name: 'Remove', exact: true }).click(); await page.getByRole('button', { name: 'Undo' }).waitFor(); };
const settings = name => async page => { await side(page, 'Settings'); await view(name)(page); };
// Where the list only pops up when it is asked for.
const popped = act => async page => { await side(page, 'Analyze'); await act(page); };
const setUp = async page => { await key('Control+k')(page); await page.keyboard.type('Set up'); await page.keyboard.press('Enter'); await page.getByRole('heading', { name: 'Set up Residue' }).waitFor(); };
const welcome = ['hello', 'design', 'colours', 'feel', 'menu', 'sandbox', 'style', 'internet', 'run', 'disguise', 'done'];
/** As far as that step. */
const greet = (name, isWithout = false) => async page => { const next = page.getByRole('form', { name: 'Welcome' }).locator('[type=submit]'); for (const step of welcome.filter(step => !isWithout || !['style', 'internet', 'run', 'disguise'].includes(step))) { if (step === name) return page.waitForTimeout(300); if (step === 'sandbox' && isWithout) await page.getByRole('button', { name: /^Not now/ }).click(); else if (step === 'sandbox' && await next.isDisabled()) await page.getByLabel(/licence terms/).check(); await next.click(); } };
const newConfig = both(key('Control+5'), page => press(page, 'New config'), page => page.getByLabel('Name', { exact: true }).waitFor());
const liveRun = both(file(both(page => press(page, 'Run in sandbox'), page => page.getByRole('button', { name: 'Run', exact: true }).click(), page => page.getByRole('button', { name: '1 min' }).first().waitFor())), key('Control+5'), page => page.getByRole('button', { name: /^Watch / }).locator('img').waitFor());
const tune = name => async page => { await key('Control+k')(page); await page.keyboard.type('Set up sandbox'); await page.keyboard.press('Enter'); await page.getByRole('radio', { name: new RegExp(name) }).click(); };
/** Everything of it is drawn. */
const graph = async page => { await page.locator('[data-drawn]').waitFor(); await page.waitForTimeout(700); };
const shots = [
  ['empty', 'left'], ['empty-small', 'left', () => {}, small],
  ['file', 'left', file()], ['file-urls', 'left', file(view(/URLs/))], ['file-contents', 'left', file(view(/Contains/))], ['file-light', 'left', light(file(view(/URLs/)))], ['file-small', 'left', file(view(/URLs/)), small],
  ['file-sections', 'left', file(view(/Sections/))], ['file-imports', 'left', file(view(/Imports/))], ['file-resources', 'left', file(view(/Resources/))], ['file-strings', 'left', file(view(/Strings/))],
  ['file-code', 'left', file(view(/Disassembly/))], ['file-code-near', 'left', file(both(view(/Disassembly/), page => page.getByRole('button', { name: 'save_note' }).first().click(), page => page.getByText('Called by').waitFor()))], ['file-code-light', 'left', light(file(view(/Disassembly/)))], ['file-code-small', 'left', file(view(/Disassembly/)), small],
  ['file-code-picked', 'left', file(both(view(/Disassembly/), page => press(page, 'Functions'), page => page.getByLabel('Row 3', { exact: true }).check(), page => page.getByLabel('Row 9', { exact: true }).check(), page => page.getByText('2 picked').waitFor()))], ['file-code-pages', 'left', file(both(view(/Disassembly/), page => press(page, 'Pages'), page => press(page, 'Next page'), page => page.getByText('2 of 7').waitFor()))],
  ['file-graph', 'left', file(both(view(/Disassembly/), view(/^Graph/), graph))], ['file-graph-near', 'left', file(both(view(/Disassembly/), view(/^Graph/), graph, page => page.getByLabel('Function or address').fill('open_page'), key('Enter'), page => page.getByText('Called by').waitFor(), page => page.waitForTimeout(500)))], ['file-graph-light', 'left', light(file(both(view(/Disassembly/), view(/^Graph/), graph)))], ['file-graph-small', 'left', file(both(view(/Disassembly/), view(/^Graph/), graph)), small],
  ['file-bytes', 'left', file(view(/Bytes/))], ['file-bytes-huge', 'huge', file(both(view(/Bytes/), page => page.getByRole('slider', { name: 'Bytes overview' }).click()))], ['file-bytes-found', 'left', file(both(view(/Bytes/), page => page.getByLabel('Text, 4d 5a or 0x100').fill('4d 5a'), key('Enter')))], ['file-compare', 'left', file(both(view(/Compare/), page => press(page, 'Choose program…'), page => page.getByText('84% shared').waitFor()))],
  ['file-inner', 'left', file(both(view(/Contains/), page => page.getByText('part-4.dll', { exact: true }).first().click(), page => page.getByText(/^In /).filter({ visible: true }).first().waitFor()))],
  ['file-page-2', 'left', file(both(view(/URLs/), page => press(page, 'Next page')))], ['file-missing', 'left&file=C:\\missing.exe', page => page.getByRole('alert').waitFor()], ['files-many', 'left&file=C:\\one.exe&file=C:\\slow.exe&file=C:\\three.exe', page => page.getByText('SHA-256').filter({ visible: true }).waitFor()],
  ['watch-refused', 'left', page => pick(page, 'Running apps', /Notepad\+\+/)],
  ['watch', 'administrator', watch()], ['watch-details', 'administrator', watch(async page => { await page.getByRole('main').getByText('notes.db').first().click(); await page.getByText('Called from').waitFor(); })], ['watch-processes', 'administrator', watch(view(/Processes/))], ['watch-files', 'administrator', watch(view(/Files/))], ['watch-registry', 'administrator', watch(view(/Registry/))], ['watch-network', 'administrator', watch(view(/Network/))], ['watch-programs', 'administrator', watch(view(/Programs/))],
  ['findings', 'administrator', watch(view(/Findings/))], ['finding', 'administrator', watch(both(view(/Findings/), page => page.getByText('Added itself to startup').click()))], ['findings-light', 'administrator', light(watch(view(/Findings/)))],
  ['memory', 'administrator', watch(view(/^Memory/))], ['memory-words', 'administrator', watch(view(/^Words/))], ['memory-light', 'administrator', light(watch(view(/^Memory/)))],
  ['graph', 'administrator', watch(view(/Graph/))], ['graph-node', 'administrator', watch(both(view(/Graph/), page => press(page, /^helper\.exe/, page.getByRole('list', { name: 'Processes' }))))], ['graph-open', 'administrator', watch(both(view(/Graph/), page => press(page, /worker\.exe/), page => press(page, 'Fit')))], ['graph-light', 'administrator', light(watch(view(/Graph/)))], ['graph-small', 'administrator', watch(view(/Graph/)), small],
  ['links', 'administrator', watch(both(page => page.getByRole('main').getByText('notes.db').first().click(), page => press(page, /notes\.db$/, page.getByRole('complementary', { name: 'Details' })), page => page.getByText('Used by').waitFor()))], ['finding-steps', 'administrator', watch(both(view(/Findings/), page => page.getByText('Added itself to startup').click(), page => press(page, /2 steps/)))],
  ['rules', 'left', page => press(page, 'Rules')], ['rules-tried', 'left', both(page => press(page, 'Rules'), page => press(page, 'Test on recordings'))], ['rules-small', 'left', page => press(page, 'Rules'), small],
  ['watch-filtered', 'administrator', watch(async page => { await press(page, /^Wrote/); await page.waitForTimeout(200); await page.getByRole('group', { name: 'Time' }).getByRole('button').nth(44).click(); })],
  ['watch-filter-menu', 'administrator', watch(page => press(page, 'Filter'))], ['watch-columns', 'administrator', watch(page => press(page, 'Columns'))],
  ['watch-ended', 'administrator', watch(page => press(page, 'Stop'))], ['watch-close', 'administrator', watch(key('Control+w'))], ['watch-small', 'administrator', watch(view(/Files/)), small], ['watch-light', 'administrator', light(watch())],
  ['app', 'left', app()], ['app-asking', 'left', app(page => press(page, 'Uninstall…'))], ['app-missing', 'left', async page => { await side(page, 'Apps'); await pick(page, 'Installed apps', /Discord/); }], ['all-apps', 'left', async page => { await side(page, 'Apps'); await press(page, 'All apps'); }],
  ['by-hand', 'byhand', record()], ['by-hand-asking', 'byhand', record(page => press(page, /^Remove \d/))], ['by-hand-unsure', 'byhand', record(view(/Unsure/))], ['by-hand-small', 'byhand', record(), small],
  ['setup', 'setup', setUp], ['setup-small', 'setup', setUp, small], ['setup-off', 'off', setUp], ['setup-light', 'setup', light(setUp)], ['setup-eval', 'setup', both(setUp, view('Evaluation'))], ['setup-own', 'setup', both(setUp, view('Own image'))], ['setup-begun', 'setup', both(setUp, view('Evaluation'), page => page.getByLabel(/licence terms/).check(), page => page.getByRole('main').getByRole('button', { name: 'Set up', exact: true }).last().click(), page => page.getByRole('button', { name: /^Windows \d+%/ }).waitFor())], ['setup-contrast', 'setup', setUp, undefined, true],
  ['download-making', 'making', page => page.getByRole('list', { name: 'Steps' }).waitFor()], ['download-making-small', 'making', page => page.getByRole('list', { name: 'Steps' }).waitFor(), small], ['download-loading', 'loading', page => page.getByRole('heading', { name: 'Windows download' }).waitFor()], ['download-waiting', 'browser', page => page.getByRole('heading', { name: 'Windows download' }).waitFor()],
  ['box', 'boxed', key('Control+5')], ['box-none', 'left', key('Control+5')], ['box-small', 'boxed', key('Control+5'), small], ['box-light', 'boxed', light(key('Control+5'))], ['box-studio', 'boxed', key('Control+5'), undefined, false, { layout: 'studio' }], ['box-top', 'boxed', key('Control+5'), undefined, false, { layout: 'topdown' }], ['box-contrast', 'boxed', key('Control+5'), undefined, true],
  ...['Style', 'Internet', 'Run', 'Disguise', 'Ready'].map(page => [`tune-${page.toLowerCase()}`, 'boxed', tune(page)]), ['tune-small', 'boxed', tune('Internet'), small], ['tune-light', 'boxed', light(tune('Internet'))], ['tune-studio', 'boxed', tune('Ready'), undefined, false, { layout: 'studio' }], ['tune-loading', 'loading', tune('Ready')], ['tune-none', 'left', tune('Ready')], ['tune-contrast', 'boxed', tune('Style'), undefined, true],
  ...welcome.map(name => [`welcome-${name}`, 'setup', greet(name), undefined, false, { isNew: true }]), ...['design', 'sandbox', 'internet'].map(name => [`welcome-${name}-small`, 'setup', greet(name), small, false, { isNew: true }]), ['welcome-light', 'setup', greet('menu'), undefined, false, { isNew: true, theme: 'light' }], ['welcome-off', 'off', async page => { for (let turn = 0; turn < 5; turn++) await page.locator('[type=submit]').last().click(); }, undefined, false, { isNew: true }], ['welcome-without', 'left', greet('done', true), undefined, false, { isNew: true }], ['welcome-contrast', 'setup', greet('design'), undefined, true, { isNew: true }],
  ['settings-loading', 'loading', settings('Sandbox')], ['settings-paused', 'paused', settings('Sandbox')], ['settings-failed', 'failed', settings('Sandbox')], ['settings-add', 'boxed', both(settings('Sandbox'), page => press(page, 'Add a machine…'))],
  ['sandbox-all', 'boxed', file(both(page => press(page, 'Run in sandbox'), opened))], ['sandbox-all-small', 'boxed', file(both(page => press(page, 'Run in sandbox'), opened)), small], ['sandbox-all-light', 'boxed', light(file(both(page => press(page, 'Run in sandbox'), opened)))], ['sandbox-changed', 'boxed', file(both(page => press(page, 'Run in sandbox'), page => page.getByRole('button', { name: 'More time' }).click()))],
  ['config', 'boxed', newConfig], ['config-small', 'boxed', newConfig, small], ['config-light', 'boxed', light(newConfig)], ['config-wrong', 'boxed', both(newConfig, page => page.getByLabel('Name', { exact: true }).fill('Quick'))], ['config-contrast', 'boxed', newConfig, undefined, true],
  ...[['', undefined, false], ['-small', small, false], ['-contrast', undefined, true]].map(([name, size, contrast]) => [`live${name}`, 'boxed', liveRun, size, contrast]), ['live-light', 'boxed', light(liveRun)], ['live-tab', 'boxed', both(liveRun, page => page.getByRole('button', { name: /^Watch / }).click())],
  ['sandbox-link', 'boxed', both(page => press(page, 'Open link'), page => page.getByRole('main').getByRole('textbox', { name: 'Link' }).fill('https://invoice.example/a'))], ['sandbox-wrong', 'boxed', file(both(page => press(page, 'Run in sandbox'), page => page.getByRole('button', { name: /^Traffic/ }).click(), page => page.getByLabel('Blocked').fill('?'), page => page.getByRole('main').getByRole('alert').waitFor()))],
  ['file-locked', 'locked', file(page => page.getByLabel('Password').fill('invoice'))], ['file-extracted', 'left', file(view(/Extracted/))], ['run-extracted', 'boxed', ran(view(/Extracted/))], ['run-planted', 'boxed', ran(view(/Planted/))], ['run-request', 'boxed', ran(both(view(/Requests/), page => page.getByRole('main').locator('tbody tr').filter({ visible: true }).nth(1).click(), page => page.getByText('Answered').waitFor()))],
  ['settings', 'left', page => side(page, 'Settings')], ['settings-waiting', 'waiting', settings('Sandbox')], ['settings-machine', 'boxed', settings('Sandbox')], ['settings-making', 'making', settings('Sandbox')],
  ['sandbox-none', 'left', file(page => press(page, 'Run in sandbox'))], ['sandbox', 'boxed', file(page => press(page, 'Run in sandbox'))], ['sandbox-small', 'boxed', file(page => press(page, 'Run in sandbox')), small], ['sandbox-live', 'boxed', file(boxed)], ['sandbox-ended', 'boxed&ended', file(both(boxed, page => page.getByRole('dialog', { name: 'Program ended' }).waitFor()))], ['sandbox-kept', 'boxed&ended', file(both(boxed, page => page.getByRole('dialog', { name: 'Program ended' }).waitFor(), key('Enter'), page => page.getByRole('dialog').waitFor({ state: 'detached' }), page => page.getByText('Program ended').waitFor(), page => page.getByRole('button', { name: 'No limit' }).waitFor({ state: 'detached' })))], ['sandbox-live-small', 'boxed', file(boxed), small], ['sandbox-live-light', 'boxed', light(file(boxed))],
  ['run', 'boxed', ran()], ['run-screens', 'boxed', ran(both(view(/Screens/), page => press(page, /pressed Install/)))], ['run-changes', 'boxed', ran(view(/Changes/))], ['run-dropped', 'boxed', ran(view(/Dropped/))], ['run-requests', 'boxed', ran(view(/Requests/))], ['run-files', 'boxed', ran(view(/^Files/))], ['run-small', 'boxed', ran(view(/Screens/)), small], ['run-light', 'boxed', light(ran(view(/Screens/)))],
  ['left', 'left', record()], ['installed', 'installed', record()], ['clean', 'clean', record()], ['started', 'started', record()], ['new', 'new', fresh()],
  ['plan-app', 'left', fresh(page => page.getByRole('radio', { name: 'App', exact: true }).click())],
  ['plan-game', 'left', fresh(page => page.getByRole('radio', { name: 'Game', exact: true }).click())],
  ['plan-game-admin', 'administrator', fresh(page => page.getByRole('radio', { name: 'Game', exact: true }).click())],
  ['plan-script', 'left', fresh(page => page.getByRole('radio', { name: 'Script', exact: true }).click())],
  ['plan-hand', 'left', fresh(page => page.getByRole('radio', { name: 'By hand', exact: true }).click())],
  ['installer', 'left', fresh(both(page => press(page, 'Choose…'), page => page.getByText('Signed by').waitFor()))],
  ['installing', 'administrator', fresh(both(page => press(page, 'Choose…'), page => press(page, 'Install'), page => page.getByText('Installing').waitFor()))],
  ['new-busy', 'new', fresh(async page => { await page.getByRole('radio', { name: 'By hand', exact: true }).click(); await page.getByLabel('Name').fill('Notepad++'); await press(page, 'Record'); await page.waitForTimeout(400); })],
  ['asking', 'left', record(page => press(page, /^Remove \d/))], ['removed', 'left', record(removing)], ['unsure', 'left', record(view(/Unsure/))], ['recorded-live', 'left', record(view(/Live/))], ['left-small', 'left', record(), small],
  ['past', 'past', allOf()], ['past-small', 'past', allOf(), small], ['past-light', 'past', light(allOf())], ['past-details', 'past', allOf(page => page.getByRole('main').getByText('Notepad++', { exact: true }).first().click())], ['past-delete', 'past', allOf(async page => { await page.getByLabel('Row 1').check(); await press(page, 'Delete 1 recording'); })],
  ['asked', 'past', allOf(page => question(page, 'action:write path:*.dll'))], ['asked-groups', 'past', allOf(page => question(page, 'action:write path:*.dll | group by folder'))], ['asked-wrong', 'past', allOf(page => question(page, 'a | group by moon'))],
  ['compare', 'past', allOf(both(pickTwo, page => press(page, 'Compare')))], ['compare-both', 'past', allOf(both(pickTwo, page => press(page, 'Compare'), page => page.getByRole('radio', { name: /^Both/ }).click()))], ['compare-small', 'past', allOf(both(pickTwo, page => press(page, 'Compare'))), small],
  ['jump', 'past', allOf(both(page => question(page, 'x'), page => press(page, 'Next page'), page => page.getByRole('main').locator('tbody tr').filter({ visible: true }).nth(40).click(), page => page.getByText('Called from').waitFor()))],
  ['replay', 'past', watchedOne(replay)], ['replay-light', 'past', light(watchedOne(replay))], ['replay-small', 'past', watchedOne(replay), small], ['replay-screens', 'boxed', ran(replay)], ['tags', 'past', watchedOne(page => press(page, 'Tags and note'))], ['report-menu', 'boxed', ran(page => press(page, 'Report'))],
  ['palette', 'left', key('Control+k')], ['palette-search', 'left', both(key('Control+k'), page => page.keyboard.type('npp'))], ['palette-commands', 'administrator', watch(both(key('Control+Shift+P'), page => page.keyboard.type('filter')))],
  ['contrast', 'left', record(), undefined, true], ['contrast-settings', 'left', settings('Appearance'), undefined, true],
  ['settings-look', 'left', settings('Appearance')], ['settings-look-small', 'left', settings('Appearance'), small], ['settings-keys', 'left', settings('Shortcuts')], ['settings-keys-taken', 'left', both(settings('Shortcuts'), page => press(page, /^Open file: Ctrl/), key('Control+k'))],
  // Every way it can be set up.
  ...['studio', 'dashboard', 'topdown', 'compact', 'free'].flatMap(layout => {
    const own = { layout, ...(layout === 'free' ? { own: { menu: 'right', names: 'beside', list: 'right', views: 'side', details: 'bottom', bar: true, panels: 'apart', rows: 'normal', first: 'overview' } } : {}) };
    const go = act => layout === 'dashboard' || layout === 'topdown' ? popped(act) : act;
    const goRecord = layout === 'dashboard' || layout === 'topdown' ? async page => { await side(page, 'Record'); await pick(page, 'Recordings', /Notepad\+\+/); } : record();
    return [[layout, 'administrator', go(watch(view(/^Overview/)))], [`${layout}-steps`, 'administrator', go(watch(async page => { await view(/^Timeline/)(page); await page.getByRole('main').getByText('notes.db').first().click(); await page.getByText('Called from').waitFor(); }))], [`${layout}-graph`, 'administrator', go(watch(view(/^Graph/)))],
      [`${layout}-file`, 'left', go(file())], [`${layout}-recording`, 'left', goRecord], [`${layout}-empty`, 'left', () => {}], [`${layout}-small`, 'administrator', go(watch(view(/^Overview/))), small]].map(([name, state, act, size]) => [name, state, act, size, false, own]);
  }),
  ['popped', 'left', page => side(page, 'Apps'), undefined, false, { layout: 'dashboard' }],
  ...['graphite', 'midnight', 'slate', 'light', 'paper'].flatMap((theme, place) => [[`theme-${theme}`, 'administrator', watch(view(/^Overview/)), undefined, false, { theme, layout: 'studio', accent: ['plain', 'blue', 'green', 'violet', 'rose'][place] }], [`theme-${theme}-findings`, 'administrator', watch(view(/Findings/)), undefined, false, { theme, layout: 'workbench', accent: ['rose', 'violet', 'blue', 'green', 'blue'][place], size: place % 2 ? 'large' : 'small' }], [`theme-${theme}-settings`, 'left', settings('Appearance'), undefined, false, { theme, layout: 'workbench' }]]),
];
let problems = 0;
const look = async ([name, state, act, viewport = { width: 1240, height: 780 }, contrast, own = { layout: 'workbench' }]) => {
  const page = await browser.newPage({ viewport, reducedMotion: 'reduce', forcedColors: contrast ? 'active' : 'none' });
  page.setDefaultTimeout(8000);
  await page.addInitScript(([own, state]) => { localStorage.setItem('onboarded', String(!own.isNew)); if (!localStorage.getItem('look')) localStorage.setItem('look', JSON.stringify(own)); }, [own, state]);
  page.on('pageerror', error => { problems++; console.log(name, error.message); });
  await page.goto(`${server.resolvedUrls.local[0]}?state=${state}`);
  await (own.isNew ? page.getByRole('form', { name: 'Welcome' }) : page.getByRole('navigation', { name: 'Pages' })).waitFor();
  await page.waitForTimeout(250);
  await Promise.resolve(act?.(page)).catch(error => { problems++; console.log(name, error.message.slice(0, 300)); });
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${out}/${name}.png` });
  if (contrast) return page.close();
  await page.evaluate(axe.source);
  for (const { id, nodes } of (await page.evaluate(() => window.axe.run({ runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] }))).violations) { problems++; console.log(`${name}: ${id}: ${nodes[0].html.slice(0, 150)}`); }
  await page.close();
};
// A few at a time. All at once would only make each of them slow.
const only = process.argv[3]?.split(',');
const waiting = shots.filter(([name]) => !only || only.some(start => start.endsWith('$') ? name === start.slice(0, -1) : name.startsWith(start)));
await Promise.all(Array.from({ length: 4 }, async () => { for (let shot; (shot = waiting.shift());) await look(shot); }));
await browser.close();
await server.close();
console.log(`${only ? 'Some' : shots.length} states, ${problems} problems`);
process.exit(problems ? 1 : 0);
