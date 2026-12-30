// Pictures for the README from the real app: node dev/pictures.mjs <residue-app.exe> <program to show> <name in the list of apps> [words that must not appear]
// The program is only read. The name of the person at this PC is replaced.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { hostname, userInfo } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium } from 'playwright-core';
const [program, file, name, ...others] = process.argv.slice(2);
const leftOut = others.length > 0 ? new RegExp(others.join('|'), 'i') : /^\b$/;
const target = resolve(import.meta.dirname, '../../target/e2e');
mkdirSync(target, { recursive: true });
const place = mkdtempSync(join(target, 'RSTest_Pictures_'));
const port = 9500 + Math.floor(Math.random() * 400);
const app = spawn(program, ['--analyze', file], { stdio: 'ignore', env: { ...process.env, RESIDUE_DATA: place, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` } });
const ended = new Promise(done => app.once('exit', done));
let failed = null;
try {
  let browser, page;
  for (let attempt = 0; !browser && attempt < 100; attempt++) browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { timeout: 2000 }).catch(() => new Promise(done => setTimeout(done, 100)));
  while (!(page = browser.contexts()[0]?.pages()[0])) await new Promise(done => setTimeout(done, 50));
  page.setDefaultTimeout(30_000);
  const shoot = async picture => {
    await page.waitForTimeout(400);
    await page.evaluate(person => {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let node; (node = walker.nextNode());) node.data = node.data.replaceAll(new RegExp(person, 'gi'), 'you').replace('Test build', '');
    }, userInfo().username);
    // A picture with something private in it is not taken at all. Titles count too, but only what is on the screen can be seen.
    const text = await page.evaluate(() => [...document.querySelectorAll('body *')].filter(item => item.checkVisibility()).flatMap(item => [item.value ?? '', ...[...item.childNodes].filter(node => node.nodeType === 3).map(node => node.data)]).join('\n'));
    for (const [what, wanted] of [['the user name', userInfo().username], ['the name of this PC', hostname()], ['an account number', /S-1-5-21-\d/], ['an email address', /[\w.+-]+@[\w-]+\.\w/], ['a personal folder', /\\(Documents|Downloads|Pictures|OneDrive)\b/i], ['a name you left out', leftOut]]) {
      if (typeof wanted === 'string' ? text.toLowerCase().includes(wanted.toLowerCase()) : wanted.test(text)) throw new Error(`${picture} would show ${what}`);
    }
    await page.screenshot({ path: `../docs/images/${picture}.png` });
  };
  // The questions of the first start.
  await page.getByRole('button', { name: 'Get started' }).click();
  await page.getByRole('button', { name: 'Skip' }).click();
  // Only the program to show. What else runs or is installed on this PC is nobody's business.
  await page.getByText('SHA-256').waitFor();
  await page.keyboard.press('Control+b');
  await page.getByRole('list', { name: 'Running apps' }).waitFor({ state: 'hidden' });
  await page.getByRole('radio', { name: /URLs/ }).click();
  await page.getByRole('main').getByLabel('Search').fill('github');
  await page.getByRole('main').getByRole('status').getByText(/ of 1,/).waitFor();
  await page.getByRole('main').getByRole('row', { name: /github/ }).nth(3).waitFor();
  await shoot('file');
  await page.getByRole('radio', { name: /Disassembly/ }).click();
  await page.getByRole('main').getByRole('button', { name: 'entry', exact: true }).waitFor({ timeout: 90_000 });
  await page.getByRole('main').getByRole('radio', { name: 'Graph' }).click();
  await page.locator('[data-drawn]').waitFor({ timeout: 90_000 });
  await page.getByRole('main').getByLabel('Function or address').fill('CreateFileW');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(3000);
  await shoot('function');
  await page.getByRole('navigation', { name: 'Pages' }).getByRole('button', { name: 'Apps' }).click();
  await page.getByLabel('Find app').fill(name);
  await page.getByRole('list', { name: 'Installed apps' }).getByRole('button', { name }).first().click();
  await page.getByRole('main').getByText('Certain').first().waitFor();
  await page.waitForFunction(() => document.querySelector('main img, aside img, nav img'));
  await page.getByRole('main').getByRole('button', { name: /^Certain/ }).first().click();
  await page.getByText('Match: Certain').waitFor();
  await shoot('apps');
  await page.getByRole('button', { name: 'Close', exact: true }).click().catch(() => {});
} catch (error) { failed = error; } finally {
  setTimeout(() => app.kill(), 3000).unref();
  await ended;
  // Skipping puts both entries into the right-click menu, under test names.
  for (const entry of ['RSTest_Residue', 'RSTest_ResidueSandbox']) spawnSync('reg', ['delete', `HKCU\\Software\\Classes\\*\\shell\\${entry}`, '/f'], { stdio: 'ignore' });
  for (let attempt = 0; attempt < 40; attempt++) { try { rmSync(place, { recursive: true, force: true }); break; } catch { await new Promise(done => setTimeout(done, 250)); } }
}
if (failed) console.error(failed);
process.exit(failed ? 1 : 0);
