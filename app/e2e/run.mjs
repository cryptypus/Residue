// The real app from start to undo, in a small place of its own: node e2e/run.mjs <residue-app.exe> [folder for pictures]
// A pretend installer writes a few files and registry values. Everything is named RSTest_.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { chromium } from 'playwright-core';

const [program, pictures] = process.argv.slice(2);
// Not in the temp folder: changes there count as background.
const target = resolve(import.meta.dirname, '../../target/e2e');
mkdirSync(target, { recursive: true });
const place = mkdtempSync(join(target, 'RSTest_App_'));
const key = `HKCU\\Software\\${basename(place)}`;
const apps = join(place, 'Apps');
const home = join(apps, 'RSTest_Fern');
const reg = (...args) => { try { return execFileSync('reg', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }); } catch { return null; } };
mkdirSync(join(apps, 'Other'), { recursive: true });
reg('add', key, '/v', 'old', '/d', 'x', '/f');

const menu = 'HKCU\\Software\\Classes\\*\\shell\\RSTest_Residue', menuSandbox = 'HKCU\\Software\\Classes\\*\\shell\\RSTest_ResidueSandbox';
// Stands in for Microsoft. Its Windows is 3 MB of nothing, and comes slowly.
const image = Buffer.alloc(3 << 20);
image.write('CD001', 0x8001);
const microsoft = createServer((request, answer) => {
  const from = Number(/bytes=(\d+)/.exec(request.headers.range ?? '')?.[1] ?? 0);
  answer.writeHead(from ? 206 : 200, { 'Content-Length': image.length - from, 'Accept-Ranges': 'bytes', ...(from ? { 'Content-Range': `bytes ${from}-${image.length - 1}/${image.length}` } : {}) });
  if (request.method === 'HEAD') return answer.end();
  let at = from;
  const timer = setInterval(() => { answer.write(image.subarray(at, at += 128 << 10)); if (at >= image.length) { clearInterval(timer); answer.end(); } }, 60);
  answer.on('close', () => clearInterval(timer));
});
await new Promise(done => microsoft.listen(0, '127.0.0.1', done));
// Copies, so that the files are certain to be named RSTest_. The first is only read, the second pretends to be an installer.
const sample = join(place, 'RSTest_Sample.exe'), bringer = join(place, 'RSTest_Bringer.exe'), launched = join(place, 'RSTest_Launched.exe'), unpacker = join(place, 'RSTest_Unpacker.exe');
for (const file of [sample, bringer, launched, unpacker]) copyFileSync(join(dirname(program), 'RSTest_Sample.exe'), file);
writeFileSync(join(place, 'RSTest_Bringer.txt'), `${home}\n${key}\\RSTest_Fern`);
writeFileSync(join(place, 'RSTest_Launched.txt'), `${join(apps, 'RSTest_Pine')}\n${key}\\RSTest_Pine`);

// An installed app that has lost its uninstaller.
const lost = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\RSTest_Lost', lostHome = join(apps, 'RSTest_Lost');
mkdirSync(lostHome);
writeFileSync(join(lostHome, 'part.txt'), 'library');
for (const [name, text] of [['DisplayName', 'RSTest_Lost'], ['InstallLocation', lostHome], ['UninstallString', `"${lostHome}\\gone.exe"`]]) reg('add', lost, '/v', name, '/d', text, '/f');

// Rules of the person: one about steps, one about files, and one that is broken.
mkdirSync(join(place, 'data', 'rules'), { recursive: true });
writeFileSync(join(place, 'data', 'rules', 'mine.yml'), "title: RSTest_Pine arrived\nlevel: high\nlogsource: {product: residue}\ndetection:\n  a: {action: [createdFile, wroteFile], target|endswith: '\\part.txt'}\n  condition: a\n");
writeFileSync(join(place, 'data', 'rules', 'mine.yar'), 'rule RSTest_Library { meta: level = "low" strings: $a = "library" condition: $a }\nrule RSTest_Program { strings: $a = "residue.example" condition: uint16(0) == 0x5A4D and $a }');
writeFileSync(join(place, 'data', 'rules', 'broken.yar'), 'rule broken { condition: nothing }');

// A file in an archive in an archive.
const packed = join(place, 'RSTest_Packed.zip'), tar = join(process.env.SystemRoot, 'System32', 'tar.exe');
execFileSync(tar, ['-a', '-c', '-f', join(place, 'inner.zip'), '-C', place, 'RSTest_Sample.exe']);
execFileSync(tar, ['-a', '-c', '-f', packed, '-C', place, 'inner.zip']);

let app, ended;
const shoot = async (page, name) => { if (pictures) { mkdirSync(pictures, { recursive: true }); await page.screenshot({ path: join(pictures, `${name}.png`) }); } };
const until = async (is, what) => { for (let attempt = 0; !is(); attempt++) { assert.ok(attempt < 100, what); await new Promise(done => setTimeout(done, 50)); } };
/** Starts the app, does the work and closes it by its own button. */
async function withApp(words, work) {
  const port = 9500 + Math.floor(Math.random() * 400);
  app = spawn(program, words, { stdio: 'ignore', env: { ...process.env, RESIDUE_PLACE: place, RESIDUE_WINDOWS: `http://127.0.0.1:${microsoft.address().port}/windows.iso`, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } });
  ended = new Promise(done => app.once('exit', done));
  let browser, page;
  for (let attempt = 0; !browser; attempt++) {
    if (attempt > 100 || app.exitCode !== null) throw new Error('The window did not open.');
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 2000 }).catch(() => new Promise(done => setTimeout(done, 100)));
  }
  while (!(page = browser.contexts()[0]?.pages()[0])) await new Promise(done => setTimeout(done, 50));
  page.setDefaultTimeout(10_000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  // The loading screen comes first, at every start.
  await page.getByRole('form', { name: 'Welcome' }).or(page.getByRole('navigation', { name: 'Pages' })).first().waitFor({ timeout: 20_000 });
  try { await work(page, (name, within = page) => within.getByRole('button', { name }).first().click()); } catch (error) { await shoot(page, 'failed'); console.error(errors.join('\n')); throw error; }
  assert.deepEqual(errors, []);
  await page.getByRole('button', { name: 'Close', exact: true }).click().catch(() => {});
  await Promise.race([ended, new Promise((_, fail) => setTimeout(() => fail(new Error('The window did not close.')), 5000))]);
}

let failed = null;
try {
  await withApp(['--analyze', sample], async (page, press) => {
    const pages = page.getByRole('navigation', { name: 'Pages' }), main = page.getByRole('main');
    // The first start asks everything, in front of the file from the right-click menu.
    const tabs = page.getByRole('navigation', { name: 'Tabs' });
    const form = page.getByRole('form', { name: 'Welcome' }), next = () => form.locator('[type=submit]').click(), title = name => form.getByRole('heading', { name }).waitFor();
    await title('Welcome to Residue');
    for (const name of ['Which design do you like?', 'Which colours?', 'How should it be?', 'Right-click a file to…']) { await next(); await title(name); }
    assert.deepEqual([reg('query', menu), reg('query', menuSandbox)], [null, null], 'a test build adds nothing by itself');
    await next();
    await title('Set up a sandbox?');
    await form.getByRole('radio', { name: 'Evaluation' }).click();
    await form.getByLabel('Folder', { exact: true }).fill(join(place, 'Machine'));
    assert.ok(await form.locator('[type=submit]').isDisabled(), 'the licence comes first');
    assert.equal(existsSync(join(place, 'Machine download')), false, 'nothing is loaded before the click');
    await form.getByLabel(/licence terms/).check();
    await shoot(page, 'setup');
    await next();
    // How files run is asked while Windows is on its way.
    await title('How thorough should a run be?');
    await form.getByRole('button', { name: /^Quick/ }).click();
    for (const name of ['Which internet do files see?', 'Run duration', 'What do they find in there?', 'All set']) { await next(); await title(name); }
    await shoot(page, 'guide');
    await next();
    await form.waitFor({ state: 'detached' });
    // It goes on behind everything else.
    await page.getByRole('button', { name: /^Windows [1-9]\d*%/ }).click();
    const windows = page.getByRole('group', { name: 'Windows for the sandbox' });
    await press('Pause', windows);
    await windows.getByText('Paused').waitFor();
    await shoot(page, 'loading');
    await press('Go on', windows);
    await windows.getByText('Windows is here').waitFor({ timeout: 20_000 });
    assert.ok(readFileSync(join(place, 'Machine download', 'windows.iso')).equals(image), 'every byte arrived');
    await press('Cancel', windows);
    await press('Delete what is here', windows);
    await windows.waitFor({ state: 'detached' });
    assert.equal(existsSync(join(place, 'Machine download')), false);
    await tabs.getByRole('button', { name: 'RSTest_Sample.exe', exact: true }).click();
    await page.getByRole('heading', { name: 'RSTest_Sample.exe' }).waitFor();
    // The layout that begins with the timeline. It is remembered for every later start.
    await page.keyboard.press('Alt+1');
    await page.getByText('Not signed').waitFor();
    await page.getByRole('heading', { name: 'Fits rules' }).waitFor();
    await main.getByText('RSTest_Program').waitFor();
    // Its functions, one of them, and how it flows.
    const views = page.getByRole('radiogroup', { name: 'View' }).filter({ visible: true }), look = name => views.getByRole('radio', { name }).click();
    await look(/Sections/);
    await main.getByText('.text', { exact: true }).waitFor();
    await look(/Disassembly/);
    const code = main.getByRole('region', { name: 'Instructions' }), near = main.getByRole('region', { name: 'Calls' });
    await code.getByRole('button', { name: 'entry', exact: true }).waitFor({ timeout: 30_000 });
    await code.getByText(/^(push|sub|mov) /).first().waitFor();
    // A call leads to its function, and back.
    await code.getByRole('button', { name: /^call sub_/ }).first().click();
    await near.getByText('Called by').waitFor();
    await press('Back', main);
    await code.press('End');
    await page.waitForFunction(() => { const map = document.querySelector('[aria-label="Instructions overview"]'); return map.ariaValueNow === map.ariaValueMax && Number(map.ariaValueNow) > 5000; });
    await main.getByLabel('Function or address').fill('CreateFileW');
    await page.keyboard.press('Enter');
    await code.getByText(/CreateFileW/).first().waitFor();
    await shoot(page, 'function');
    await main.getByRole('radio', { name: 'Graph' }).click();
    await main.locator('[data-drawn]').waitFor();
    await page.waitForTimeout(1000);
    await shoot(page, 'flow');
    await main.getByLabel('Function or address').fill('entry');
    await page.keyboard.press('Enter');
    await near.getByRole('heading', { name: 'entry' }).waitFor();
    await page.waitForTimeout(800);
    await shoot(page, 'flow-near');
    await press('Pages', main);
    await main.getByText(/^1 of \d+$/).waitFor();
    await press('Pages', main);
    await look(/Strings/);
    await main.getByLabel('Search').fill('residue.example');
    await main.getByText(/residue\.example/).first().waitFor();
    await look(/Bytes/);
    await main.getByText('4d 5a').first().waitFor();
    await main.getByLabel('Text, 4d 5a or 0x100').fill('residue.example');
    await press('Next match', main);
    assert.equal(await main.locator('mark').innerText(), '72');
    await look(/URLs/);
    await main.getByLabel('Search').fill('host:nowhere');
    await main.getByRole('status').getByText('None').waitFor();
    await main.getByLabel('Search').fill('host:residue SAMPLE');
    await main.getByText('https://residue.example/sample').waitFor();
    await shoot(page, 'file');

    // Real apps are listed, never touched.
    const apps = page.getByRole('list', { name: 'Running apps' }).getByRole('button');
    await apps.first().waitFor();
    assert.ok(await apps.count() > 1);
    // The one that runs this test. Others could end meanwhile.
    await apps.filter({ hasText: /^node/i }).first().click();
    // A test build never goes into one.
    await page.getByText(/Test build: only RSTest_ programs|Watching \d/).first().waitFor();
    await press('Apps', pages);
    await press('All apps');
    await main.getByRole('columnheader', { name: 'Maker' }).waitFor();
    await main.getByRole('button', { name: 'Name' }).click();
    await main.getByRole('columnheader', { name: 'Name' }).and(page.locator('[aria-sort=ascending]')).waitFor();
    await page.getByRole('list', { name: 'Installed apps' }).getByRole('button').first().click();
    await main.getByRole('columnheader', { name: 'Match' }).waitFor({ timeout: 30_000 });
    await shoot(page, 'app');

    // The command bar, and tabs from the keyboard.
    await page.keyboard.press('Control+k');
    await page.keyboard.type('settings');
    await page.keyboard.press('Enter');
    await page.getByRole('heading', { name: 'Settings' }).waitFor();
    await main.getByRole('radio', { name: 'General' }).click();
    for (const [entry, key, option] of [[/^Analyze with Residue in/, menu, 'analyze'], [/^Run in sandbox in/, menuSandbox, 'sandbox']]) {
      // The first start put them there.
      await until(() => reg('query', `${key}\\command`, '/ve') !== null, `no menu entry to ${option}`);
      assert.match(reg('query', `${key}\\command`, '/ve'), new RegExp(`residue-app\\.exe" --${option} "%1"`, 'i'));
      await page.getByLabel(entry).click();
      await until(() => reg('query', key) === null, 'the menu entry stayed');
    }
    const open = page.getByRole('navigation', { name: 'Tabs' }).getByRole('listitem');
    const before = await open.count();
    await page.keyboard.press('Control+w');
    assert.equal(await open.count(), before - 1);
    await page.keyboard.press('Control+Shift+T');
    assert.equal(await open.count(), before);
    assert.equal(await page.evaluate(() => fetch('https://example.com').then(() => 'reached', () => 'blocked')), 'blocked');
  });

  await withApp(['--analyze', launched], async (page, press) => {
    const main = page.getByRole('main');
    await page.getByRole('heading', { name: 'RSTest_Launched.exe' }).waitFor();
    await press('Watch', main);
    await page.getByRole('button', { name: 'Start and watch' }).waitFor();
    assert.equal(existsSync(join(apps, 'RSTest_Pine')), false, 'nothing starts before the click');
    await press('Start and watch');
    await page.getByText(/Stopped after/).waitFor();
    assert.ok(existsSync(join(apps, 'RSTest_Pine')));
    await main.getByLabel('Search').fill('action:wroteFile target:part.txt');
    await main.getByRole('cell', { name: 'Wrote' }).first().click();
    await main.getByRole('heading', { name: 'NtWriteFile' }).waitFor();
    await main.getByText(/RSTest_Launched\.exe\+0x/).first().waitFor();
    await shoot(page, 'timeline');
    await page.getByRole('radio', { name: /Processes 1/ }).click();
    await main.getByText('From the start').first().waitFor();

    // What it means, and from there back to the steps.
    await page.getByRole('radio', { name: /Findings \d/ }).click();
    await main.getByRole('region', { name: /findings$/ }).getByText('RSTest_Library').waitFor();
    await main.getByText('RSTest_Pine arrived').click();
    await press(/\d+ steps?$/);
    await main.getByRole('cell', { name: 'New file' }).first().waitFor();
    assert.match(await main.getByLabel('Search').inputValue(), /^finding:/);
    await shoot(page, 'finding');
    await page.getByRole('radio', { name: 'Graph' }).click();
    await page.getByRole('list', { name: 'Processes' }).getByRole('button', { name: /RSTest_Launched/ }).click();
    await main.getByRole('complementary', { name: 'Details' }).getByText('Did', { exact: true }).waitFor();
    await shoot(page, 'graph');
    await press(/^Everything/);
    await main.getByLabel('Active filters').getByText(/Process: RSTest_Launched/).waitFor();

    // Rules are switched off and read again without a restart.
    await press('Rules', page.getByRole('navigation', { name: 'Pages' }));
    await main.getByText('1 rule broken').waitFor();
    await main.getByLabel('Search').last().fill('source:yours');
    await main.getByRole('row', { name: /RSTest_Pine arrived/ }).getByRole('checkbox').click();
    await main.getByRole('row', { name: /RSTest_Pine arrived.*Off/ }).waitFor();
    rmSync(join(place, 'data', 'rules', 'broken.yar'));
    await press('Reload');
    await main.getByText('1 rule broken').waitFor({ state: 'detached' });
    await main.getByRole('row', { name: /RSTest_Pine arrived.*Off/ }).getByRole('checkbox').click();
    await main.getByRole('row', { name: /RSTest_Pine arrived.*On/ }).waitFor();
    await shoot(page, 'rules');
  });

  await withApp(['--analyze', unpacker], async (page, press) => {
    const main = page.getByRole('main');
    await page.getByRole('heading', { name: 'RSTest_Unpacker.exe' }).waitFor();
    await press('Watch', main);
    await press('Start and watch');
    await press('Read memory');
    await page.getByRole('radio', { name: /^Memory \d/ }).click({ timeout: 20_000 });
    await main.getByRole('cell', { name: 'Changed file' }).waitFor();
    await page.getByRole('radio', { name: /^Words \d/ }).click();
    await main.getByLabel('Search').filter({ visible: true }).fill('unpacked.residue');
    await main.getByText(/RSTest_gate\?•••/).first().waitFor();
    await page.getByText(/Stopped after/).waitFor({ timeout: 30_000 });
    await page.getByRole('radio', { name: /Findings \d/ }).click();
    await main.getByText('Ran a program that is only in memory').waitFor();
    await page.getByRole('radio', { name: /^Memory \d/ }).click();
    await shoot(page, 'memory');
    // A piece opens like a file.
    await main.getByRole('cell', { name: 'Program', exact: true }).first().click();
    await main.getByRole('radio', { name: /Disassembly/ }).click();
    await main.getByText(/^(sub_|entry|start|[A-Z]\w+)/).first().waitFor({ timeout: 30_000 });
    await shoot(page, 'memory-file');
    // What was watched can be kept, like everything else.
    await page.getByRole('navigation', { name: 'Tabs' }).getByRole('button', { name: 'RSTest_Unpacker.exe', exact: true }).nth(1).click();
    await press('Save recording', main);
    await main.getByText(/^Watched \d/).filter({ visible: true }).waitFor();
    await press('Tags and note', main);
    await main.getByRole('textbox', { name: 'Tags' }).filter({ visible: true }).fill('memory, first');
    await press('Save', main);
    await page.keyboard.press('Escape');
  });

  await withApp(['--install', bringer], async (page, press) => {
    const main = page.getByRole('main');
    await page.getByText('RSTest_Bringer.exe').first().waitFor();
    assert.ok(await page.getByRole('navigation', { name: 'Tabs' }).getByRole('listitem').count() > 1, 'tabs are remembered');
    await page.getByLabel('Name').fill('Fern <b>Notes</b>');
    assert.equal(existsSync(home), false, 'nothing starts before the click');
    await page.getByRole('button', { name: 'Install', exact: true }).click();
    await page.getByRole('heading', { name: 'Fern <b>Notes</b>' }).waitFor();
    await until(() => reg('query', `${key}\\RSTest_Fern`) !== null, 'the installer did not run');
    writeFileSync(join(apps, 'Other', 'log.txt'), 'another app');
    await press('Finish');
    await page.getByRole('radio', { name: /Unsure 1/ }).waitFor();
    await main.getByText('2 of 2').waitFor();
    await shoot(page, 'recording');
    await page.getByRole('radio', { name: 'Live' }).click();
    await page.getByRole('radio', { name: /Timeline \d/ }).waitFor();
    await main.getByText('RSTest_Bringer.exe').first().waitFor();
    await page.getByRole('radio', { name: /^Fern/ }).click();

    await press('Remove 2 leftovers…');
    assert.ok(existsSync(home), 'asking removes nothing');
    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    await page.getByText('Nothing left').waitFor();
    assert.equal(existsSync(home), false);
    assert.equal(reg('query', `${key}\\RSTest_Fern`), null);
    assert.equal(readFileSync(join(apps, 'Other', 'log.txt'), 'utf8'), 'another app', 'other apps keep their files');
    await press('Undo');
    await page.getByRole('button', { name: 'Remove 2 leftovers…' }).waitFor();
    assert.equal(readFileSync(join(home, 'bin', 'part.txt'), 'utf8'), 'library');
    assert.match(reg('query', `${key}\\RSTest_Fern`, '/v', 'Path'), /RSTest_Fern/);
  });

  // A script is told apart from an installer, and finishes by itself.
  const script = join(place, 'RSTest_Script.cmd'), secret = 'RSTest_secret_argument';
  writeFileSync(script, '@echo %~1> Apps\\Other\\RSTest_scripted.txt\r\n');
  await withApp(['--install', script], async page => {
    const main = page.getByRole('main');
    await main.getByText('RSTest_Script.cmd').waitFor();
    await main.getByRole('radio', { name: 'Script', exact: true, checked: true }).waitFor();
    await main.getByRole('textbox', { name: 'Arguments' }).fill(secret);
    await shoot(page, 'record-script');
    await main.getByRole('button', { name: 'Start', exact: true }).click();
    await main.getByRole('radio', { name: /Unsure \d/ }).waitFor();
    assert.equal(readFileSync(join(apps, 'Other', 'RSTest_scripted.txt'), 'utf8').trim(), secret, 'it works in its own folder, with its arguments');
    assert.ok(!JSON.stringify(await page.evaluate(() => ({ ...localStorage }))).includes(secret), 'arguments are not remembered');
    await shoot(page, 'recorded-script');
  });
  // An app, with what the person chose. The choice is still there the next time.
  await withApp(['--install', sample], async page => {
    const main = page.getByRole('main');
    await main.getByText('RSTest_Sample.exe').first().waitFor();
    await main.getByRole('radio', { name: 'App', exact: true }).click();
    await main.getByRole('checkbox', { name: 'Registry' }).click();
    await main.getByRole('textbox', { name: 'Arguments' }).fill(`calls "${join(place, 'RSTest_Calls')}"`);
    mkdirSync(join(place, 'RSTest_Calls'));
    await main.getByRole('button', { name: 'Start', exact: true }).click();
    await main.getByText(/^Watched \d/).filter({ visible: true }).waitFor({ timeout: 30_000 });
    await main.getByRole('radio', { name: /^Timeline \d/ }).click();
    await main.getByText('RSTest_notes.txt').first().waitFor();
    await shoot(page, 'recorded-app');
    await page.getByRole('navigation', { name: 'Pages' }).getByRole('button', { name: 'Record' }).click();
    await page.getByRole('button', { name: 'New recording' }).first().click();
    await main.getByRole('radio', { name: 'App', exact: true, checked: true }).waitFor();
    assert.equal(await main.getByRole('checkbox', { name: 'Registry' }).isChecked(), false, 'the choice is remembered');
  });
  await withApp([], async (page, press) => {
    const main = page.getByRole('main');
    await main.waitFor();
    await press('Rules', page.getByRole('navigation', { name: 'Pages' }));
    await press('Test on recordings');
    await page.getByRole('radio', { name: /In recordings \d/ }).waitFor();
    await main.getByRole('row', { name: /RSTest_Pine arrived.*Fern <b>/ }).waitFor();
    // The side list is as it was left. A click on the open page would hide it.
    await main.waitFor();
    if (!await page.getByLabel('Find app').isVisible()) await press('Apps', page.getByRole('navigation', { name: 'Pages' }));
    await page.getByLabel('Find app').fill('RSTest_Lost');
    await page.getByRole('list', { name: 'Installed apps' }).getByRole('button', { name: /RSTest_Lost/ }).click();
    await main.getByText('Certain').first().waitFor();
    await press('Uninstall…');
    await page.getByRole('button', { name: 'Remove 2 items…' }).waitFor({ timeout: 20_000 });
    await shoot(page, 'by-hand');
    assert.ok(existsSync(lostHome), 'listing removes nothing');
    await press('Remove 2 items…');
    await page.getByRole('button', { name: 'Remove', exact: true }).click();
    await page.getByText('Nothing left').waitFor();
    assert.ok(!existsSync(lostHome) && reg('query', lost) === null);
    await press('Undo');
    await page.getByRole('button', { name: 'Remove 2 items…' }).waitFor();
    assert.equal(readFileSync(join(lostHome, 'part.txt'), 'utf8'), 'library');
    assert.match(reg('query', lost, '/v', 'DisplayName'), /RSTest_Lost/);
  });
  await withApp(['--analyze', packed], async page => {
    const main = page.getByRole('main');
    await page.getByRole('radio', { name: /Contains/ }).click();
    await main.getByText('RSTest_Sample.exe').first().click();
    await page.getByRole('heading', { name: 'RSTest_Sample.exe' }).waitFor();
    await page.getByRole('radio', { name: /Imports/ }).filter({ visible: true }).click();
    await main.getByText(/KERNEL32/i).filter({ visible: true }).first().waitFor();
    await shoot(page, 'inner');
  });
  // The inside of the machine runs next to the app here, and takes nothing but the sample.
  await withApp(['--sandbox', sample], async (page, press) => {
    const main = page.getByRole('main');
    await page.getByRole('heading', { name: 'RSTest_Sample.exe' }).waitFor();
    await main.getByLabel('Arguments').fill(`wizard "${join(apps, 'RSTest_Boxed')}"`);
    assert.equal(existsSync(join(apps, 'RSTest_Boxed')), false, 'nothing starts before the click');
    // A wrong rule is said before anything starts.
    await main.getByRole('button', { name: /^Machine/ }).click();
    await main.getByLabel('Region').selectOption('de-DE');
    await press(/^Planted files/, main);
    await main.getByLabel('Wallets').uncheck();
    const tabs = page.getByRole('navigation', { name: 'Tabs' }).getByRole('button', { name: /^RSTest_Sample\.exe/ });
    await press('Save as new…', main);
    const config = main.getByRole('form', { name: 'Config' });
    await config.getByLabel('Name', { exact: true }).fill('German');
    await config.getByRole('button', { name: 'Save', exact: true }).click();
    await config.waitFor({ state: 'detached' });
    const region = main.getByLabel('Region').filter({ visible: true }), picker = main.getByLabel('Config', { exact: true }).filter({ visible: true });
    // The file itself is open in a tab of the same name.
    for (const tab of await tabs.all()) if (!await region.count()) await tab.click();
    await region.selectOption('');
    await picker.selectOption('Quick');
    await picker.selectOption('German');
    assert.equal(await region.inputValue(), 'de-DE', 'a config brings its settings back');
    assert.match(await main.getByLabel('Arguments').filter({ visible: true }).inputValue(), /^wizard /, 'and leaves the arguments');
    await region.selectOption('');
    await shoot(page, 'choices');
    await main.getByRole('button', { name: 'Run', exact: true }).click();
    await main.getByRole('radio', { name: /Screens \d/ }).waitFor({ timeout: 60_000 });
    await shoot(page, 'sandboxed');
    await main.getByRole('radio', { name: /Dropped [1-9]/ }).click();
    await main.getByRole('cell', { name: /RSTest_installed\.txt/ }).first().waitFor();
    await main.getByRole('radio', { name: /Planted [1-9]/ }).click();
    await main.getByRole('cell', { name: /passwords\.txt/ }).first().waitFor();
    await shoot(page, 'planted');
    await main.getByRole('radio', { name: /Findings/ }).click();
    await main.getByRole('radio', { name: /Timeline \d/ }).click();
    await main.getByLabel('Search').filter({ visible: true }).fill('action:wroteFile');
    await main.getByRole('cell', { name: 'Wrote' }).first().waitFor();
    assert.equal(await main.getByRole('button', { name: /Remove/ }).count(), 0, 'nothing of it is on this PC');
    await shoot(page, 'sandboxed-timeline');
  });
  // All recordings: tags, one question for all of them, two side by side, a replay and a report.
  await withApp([], async (page, press) => {
    const main = page.getByRole('main'), tabs = page.getByRole('navigation', { name: 'Tabs' });
    await main.waitFor();
    await press('Record', page.getByRole('navigation', { name: 'Pages' }));
    await press('All recordings');
    await main.getByRole('row', { name: /RSTest_Unpacker.*Watched.*memory.*first/ }).waitFor();
    await main.getByRole('row', { name: /RSTest_Sample.*Sandbox/ }).waitFor();
    await main.getByRole('row', { name: /Fern <b>Notes<\/b>.*Installed/ }).waitFor();
    await main.getByText(/^Reading/).waitFor({ state: 'detached', timeout: 60_000 });
    await shoot(page, 'recordings');

    await main.getByLabel('Question for all recordings').fill('action:write path:*.txt | group by recording');
    await press('Ask', main);
    await main.getByRole('columnheader', { name: 'Targets' }).waitFor();
    await main.getByRole('cell', { name: 'Fern <b>Notes</b>', exact: true }).click();
    await main.getByRole('cell', { name: 'Wrote' }).first().waitFor();
    assert.match(await main.getByLabel('Question for all recordings').inputValue(), /recording:"Fern <b>Notes<\/b>"$/);
    await shoot(page, 'found');
    await main.getByRole('cell', { name: /part\.txt/ }).first().click();
    await page.getByRole('heading', { name: 'Fern <b>Notes</b>' }).waitFor();
    await main.getByRole('complementary', { name: 'Details' }).filter({ visible: true }).getByText('part.txt').first().waitFor();
    await shoot(page, 'jumped');

    await tabs.getByRole('button', { name: /^All recordings/ }).first().click();
    await main.getByRole('radio', { name: /^Recordings/ }).click();
    for (const name of [/RSTest_Unpacker/, /RSTest_Sample.*Sandbox/]) await main.getByRole('row', { name }).getByRole('checkbox').click();
    await press('Compare', main);
    await main.getByRole('radio', { name: /Both [1-9]/ }).click();
    await main.getByRole('cell', { name: 'Finding' }).filter({ visible: true }).first().waitFor();
    await main.getByRole('radio', { name: /Only right [1-9]/ }).click();
    await main.getByRole('cell', { name: 'Wrote' }).filter({ visible: true }).first().waitFor();
    await shoot(page, 'compared');

    await page.getByRole('list', { name: 'Recordings' }).getByRole('button', { name: /RSTest_Sample\.exe/ }).click();
    await main.getByRole('radio', { name: 'Replay' }).filter({ visible: true }).click();
    const time = main.getByRole('slider', { name: 'Time' });
    await main.getByText(/^0 processes running|^1 process running/).waitFor();
    await press('Play', main);
    await main.getByText(/^[1-9][\d,]* steps?$/).filter({ visible: true }).waitFor();
    await time.fill(String(Math.floor(Number(await time.getAttribute('max')) / 2)));
    await main.getByRole('list', { name: 'Last steps first' }).getByRole('button').first().waitFor();
    await shoot(page, 'replay');
    for (const [format, file] of [['HTML', 'RSTest_Sample.exe.html'], ['JSON', 'RSTest_Sample.exe.json'], ['STIX 2.1', 'RSTest_Sample.exe.stix.json']]) {
      await press('Report', main);
      await press(format, main);
      await until(() => existsSync(join(place, file)) && readFileSync(join(place, file)).length > 1000, `no ${format} report`);
      const text = readFileSync(join(place, file), 'utf8');
      assert.match(text, /RSTest_installed\.txt/);
      if (format !== 'HTML') JSON.parse(text);
      await page.keyboard.press('Escape');
    }
    // All of it in one locked file, which Residue opens again by itself.
    await press('Report', main);
    await press(/^Everything/, main);
    await until(() => existsSync(join(place, 'RSTest_Sample.exe.zip')), 'no ZIP');
    await page.keyboard.press('Escape');
    if (pictures) copyFileSync(join(place, 'RSTest_Sample.exe.html'), join(pictures, 'report.html'));
  });
  await withApp(['--analyze', join(place, 'RSTest_Sample.exe.zip')], async page => {
    const main = page.getByRole('main');
    await main.getByRole('radio', { name: /Contains/ }).filter({ visible: true }).click();
    await main.getByText('report.html').first().waitFor();
    assert.equal(await main.getByLabel('Password').count(), 0, 'the usual password is known');
  });
  console.log('ok: set up, loaded, menus, planted, packed, kept, asked, compared, replayed, reported, sandboxed, analysed, searched, listed, started and watched, tabs, commands, installed, recorded, removed, undone, uninstalled by hand, closed, file in a file in a file');
} catch (error) { failed = error; } finally {
  app.kill();
  await ended;
  reg('delete', key, '/f');
  reg('delete', lost, '/f');
  reg('delete', menu, '/f');
  reg('delete', menuSandbox, '/f');
  microsoft.close();
  for (let attempt = 0; attempt < 40; attempt++) { try { rmSync(place, { recursive: true, force: true }); break; } catch { await new Promise(done => setTimeout(done, 250)); } }
}
if (failed) console.error(failed);
process.exit(failed ? 1 : 0);
