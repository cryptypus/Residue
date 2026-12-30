// From the first start to a sandbox that is set up, with sample data: node dev/sandbox-setup.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
const server = await createServer({ logLevel: 'error' });
await server.listen();
await server.warmupRequest('/src/main.tsx');
const browser = await chromium.launch({ channel: 'msedge' });
const errors = [];
const begin = async (state = 'setup', isNew = false) => {
  const page = await (await browser.newContext({ viewport: { width: 1240, height: 780 }, reducedMotion: 'reduce' })).newPage();
  page.setDefaultTimeout(15_000);
  page.on('pageerror', error => errors.push(error.message));
  if (!isNew) await page.addInitScript(() => localStorage.setItem('onboarded', 'true'));
  await page.goto(`${server.resolvedUrls.local[0]}?state=${state}`);
  const main = page.getByRole('main');
  return { page, main, kept: name => page.evaluate(name => JSON.parse(localStorage.getItem(name)), name), go: name => main.getByRole('button', { name, exact: true }).filter({ visible: true }).last().click(), title: name => main.getByRole('heading', { name }).filter({ visible: true }).waitFor(),
    // Windows is there and the machine is made.
    arrive: () => page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); const old = await demo.sandboxes(); demo.arriving = async () => ({ step: 'none', done: 0, all: 0, speed: 0, error: null }); demo.sandboxes = async () => ({ ...old, uses: 'Hyper-V', machines: [{ id: '1', name: 'Residue Sandbox', made: 1, isOutdated: false, isExpired: false, folder: 'D:\\Residue Sandbox', windows: 'Windows 11 Enterprise Evaluation', version: 2, isReady: true }] }); }) };
};
let page;
const install = async one => { await one.page.getByRole('navigation', { name: 'Pages' }).waitFor(); await one.page.keyboard.press('Control+k'); await one.page.keyboard.type('Set up'); await one.page.keyboard.press('Enter'); await one.title('Set up Residue'); await one.main.getByLabel(/licence terms/).check(); await one.go('Set up'); await one.title('Set up your sandbox'); };
try {
  await Promise.all([
    // Step by step while Windows loads, and then it is ready.
    (async () => {
      const one = await begin(); page = one.page;
      const { main, go, title, kept } = one;
      await install(one);
      await main.getByRole('button', { name: /^Thorough/ }).click(); await go('Next');
      await title('Which internet do files see?'); assert.equal(await one.page.evaluate(() => document.activeElement.tagName), 'H3', 'the new step is read out');
      await main.getByLabel('Decrypt HTTPS').uncheck(); await main.getByLabel('Speed').fill('5000'); await main.getByLabel('Blocked').fill('smtp\nexample.com'); await go('Next');
      await title('Run duration'); assert.equal(await main.getByRole('radio', { name: '10 min' }).getAttribute('aria-checked'), 'true'); await main.getByLabel('Click through installers').uncheck(); await go('Next');
      await title('What do they find in there?'); await main.getByLabel('Wallets').uncheck(); await main.getByLabel('Region').selectOption('de-DE'); await go('Back'); await go('Next'); assert.equal(await main.getByLabel('Region').inputValue(), 'de-DE'); await go('Next');
      await title('Your settings are saved'); await main.getByText('Downloading in browser', { exact: true }).filter({ visible: true }).waitFor();
      for (const text of ['Real, 2 blocked', '10 minutes', 'Left alone', 'Documents, Browser passwords, Keys, Accounts', 'Germany']) await main.getByText(text, { exact: true }).waitFor();
      await main.getByRole('button', { name: 'Change time' }).click(); await title('Run duration'); await main.getByRole('radio', { name: 'Ready' }).click();
      await one.arrive(); await title('Your sandbox is ready');
      const { seconds, network, clicks, opensHttps, region, baits, traffic, words } = await kept('sandbox');
      assert.deepEqual([seconds, network, clicks, opensHttps, region, baits, traffic.speed, traffic.block, words], [600, 'real', false, false, 'de-DE', ['documents', 'browsers', 'keys', 'accounts'], 5000, ['smtp', 'example.com'], undefined]);
      // The first run begins with them, and nothing runs before the click there.
      await go('Run a file…'); await main.getByRole('radio', { name: '10 min' }).filter({ visible: true }).and(main.locator('[aria-checked=true]')).waitFor(); await main.getByRole('button', { name: 'Run', exact: true }).waitFor();
      assert.equal(await kept('sandboxSet'), true);
      assert.equal(await one.page.locator('[data-tab]').filter({ hasText: 'Sandbox setup' }).count(), 0);
    })(),
    // Put off, it comes back once when Windows is there.
    (async () => {
      const one = await begin();
      await install(one); await one.go('Later'); await one.page.locator('[data-tab]').filter({ hasText: 'Sandbox setup' }).waitFor({ state: 'detached' });
      await one.arrive(); await one.title('Set up your sandbox'); assert.equal(await one.kept('sandboxWaits'), false);
      await one.go('Later'); await one.page.waitForTimeout(1500); assert.equal(await one.main.getByRole('heading', { name: 'Set up your sandbox' }).count(), 0, 'it asks only once');
      // Settings lead to it as well.
      await one.page.keyboard.press('Control+,'); await one.main.getByRole('radio', { name: 'Sandbox' }).click(); await one.go('Files and configs'); await one.title('Sandbox');
    })(),
    // Ready while the app was closed: it comes at the next start.
    (async () => {
      const one = await begin('boxed');
      await one.page.evaluate(() => { localStorage.clear(); localStorage.setItem('onboarded', 'true'); localStorage.setItem('sandboxWaits', 'true'); }); await one.page.reload(); await one.title('Set up your sandbox');
    })(),
    // The first start: everything is asked, and nothing else is there until it is over.
    (async () => {
      const { page, kept, arrive } = await begin('setup', true), form = page.getByRole('form', { name: 'Welcome' }), next = () => form.locator('[type=submit]').click(), title = name => form.getByRole('heading', { name }).waitFor();
      const written = []; await page.exposeFunction('written', (entry, on) => { written.push([entry, on]); }); await page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); demo.set_menu = async ({ entry, on }) => window.written(entry, on); });
      await title('Welcome to Residue'); assert.equal(await page.getByRole('navigation').count(), 0, 'nothing but the welcome');
      await page.keyboard.press('Control+k'); assert.equal(await page.getByRole('combobox').count(), 0); assert.equal(await page.locator('.quietly .lucide:not(:only-child)').filter({ visible: true }).count(), 0);
      await next(); await title('Which design do you like?'); await form.getByRole('button', { name: /^Dashboard/ }).click(); assert.equal((await kept('look')).layout, 'dashboard');
      await next(); await title('Which colours?'); await form.getByRole('button', { name: 'Slate' }).click(); assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), 'slate');
      await next(); await title('How should it be?'); await form.getByRole('radio', { name: 'Compact' }).click(); await form.getByLabel('Reopen tabs').uncheck(); assert.equal((await kept('look')).own.rows, 'compact');
      await next(); await title('Right-click a file to…'); for (const name of [/^Analyze/, /^Run in/]) assert.equal(await form.getByRole('checkbox', { name }).isChecked(), true, 'both are on at first'); assert.deepEqual(written, [], 'nothing is written before the click');
      await next(); await title('Set up a sandbox?'); assert.deepEqual(written.sort(), [['analyze', true], ['sandbox', true]]);
      assert.ok(await form.locator('[type=submit]').isDisabled(), 'the licence comes first'); 
      // Restarted in between, it goes on from here.
      await page.reload(); await title('Set up a sandbox?'); await form.getByLabel(/licence terms/).check();
      await next(); await title('How thorough should a run be?'); await form.getByRole('button', { name: /^Quick/ }).click(); await next(); await title('Which internet do files see?'); await form.getByRole('button', { name: /^Off/ }).click(); await next(); await next(); await title('What do they find in there?'); await next();
      await title('All set'); await form.getByText(/^Waiting for Windows download/).waitFor(); await next();
      await page.getByRole('navigation', { name: 'Pages' }).waitFor(); assert.equal(await form.count(), 0); assert.deepEqual([await kept('onboarded'), await kept('sandboxSet'), await kept('restore'), (await kept('sandbox')).seconds, (await kept('sandbox')).network], [true, true, false, 30, 'off']);
      await arrive(); await page.waitForTimeout(1500); assert.equal(await page.getByText('Set up your sandbox').count(), 0, 'it was asked already');
      await page.reload(); await page.getByRole('navigation', { name: 'Pages' }).waitFor(); assert.equal(await form.count(), 0, 'asked once');
      await page.keyboard.press('Control+,'); await page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); demo.menu_is_on = async ({ entry }) => entry === 'analyze'; demo.set_menu = async ({ entry, on }) => window.written(entry, on); }); written.length = 0;
      await page.getByRole('button', { name: 'Start the setup again' }).click(); await title('Welcome to Residue'); for (let turn = 0; turn < 4; turn++) await next(); await title('Right-click a file to…'); assert.equal(await form.getByRole('checkbox', { name: /^Run in/ }).isChecked(), false, 'what was switched off stays off');
      await page.getByRole('button', { name: 'Skip' }).click(); await page.getByRole('navigation', { name: 'Pages' }).waitFor(); assert.deepEqual(written, []);
    })(),
    // Skipped, the right-click menu is on all the same.
    (async () => {
      const { page } = await begin('left', true), form = page.getByRole('form', { name: 'Welcome' }), written = [];
      await form.waitFor(); await page.exposeFunction('written', entry => { written.push(entry); }); await page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); demo.set_menu = async ({ entry, on }) => { if (on) window.written(entry); }; });
      await form.locator('[type=submit]').click(); await page.getByRole('button', { name: 'Skip' }).click(); await page.getByRole('navigation', { name: 'Pages' }).waitFor(); assert.deepEqual(written.sort(), ['analyze', 'sandbox']);
    })(),
    // With all its movement: the icon first, then the window.
    (async () => {
      const page = await (await browser.newContext({ viewport: { width: 1240, height: 780 } })).newPage(); page.on('pageerror', error => errors.push(error.message));
      await page.addInitScript(() => localStorage.setItem('onboarded', 'true')); await page.goto(`${server.resolvedUrls.local[0]}?state=left`);
      const bar = page.getByRole('progressbar', { name: 'Loading' }); await bar.waitFor(); assert.equal(await page.getByRole('navigation').count(), 0); const from = Date.now(); await bar.waitFor({ state: 'detached' }); assert.ok(Date.now() - from < 3000, 'it does not keep anybody waiting'); await page.getByRole('navigation', { name: 'Pages' }).waitFor();
    })(),
    // The page of the sandbox: files go there, and wait for a click.
    (async () => {
      const { page, main } = await begin('boxed'); await page.getByRole('navigation', { name: 'Pages' }).getByRole('button', { name: 'Sandbox' }).click(); await main.getByRole('heading', { name: 'Sandbox', exact: true }).waitFor();
      const ran = []; await page.exposeFunction('ran', path => { ran.push(path); }); await page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); demo.pick_files = async () => ['C:\\Files\\one.exe', 'C:\\Files\\two.pdf']; const run = demo.run_in_sandbox; demo.run_in_sandbox = asked => { window.ran(asked.path); return run(asked); }; });
      await main.getByRole('button', { name: /^Drop files here/ }).click(); const all = page.locator('[data-tab]'); await all.filter({ hasText: 'one.exe' }).waitFor(); await all.filter({ hasText: 'two.pdf' }).waitFor(); await main.getByRole('button', { name: 'Run', exact: true }).filter({ visible: true }).waitFor(); assert.deepEqual(ran, [], 'nothing runs by itself');
      // Dropped there, and dropped anywhere else.
      const dropped = path => page.evaluate(async path => { const { drop } = await import('/src/tabs.ts'); drop([path]); }, path), kinds = () => page.evaluate(async () => (await import('/src/tabs.ts')).tabs.get().all.map(tab => tab.id));
      await page.keyboard.press('Control+5'); await dropped('C:\\Files\\three.exe'); await dropped('C:\\Files\\four.exe'); const now = await kinds(); assert.ok(now.includes('sandbox:C:\\Files\\three.exe') && now.includes('file:C:\\Files\\four.exe'), now.join()); assert.deepEqual(ran, []);
    })(),
    // A config from its first save to its end, and a run that uses it and is watched.
    (async () => {
      const { page, main, kept, title } = await begin('boxed'), seen = name => main.getByRole('button', { name }).filter({ visible: true }), config = main.getByLabel('Config', { exact: true }).and(main.locator('select')).filter({ visible: true }), time = main.getByLabel('Run time').filter({ visible: true });
      const orders = []; await page.exposeFunction('told', what => { orders.push(what); }); await page.evaluate(async () => { const { demo } = await import('/dev/demo.ts'); const run = demo.run_in_sandbox; demo.pick_files = async () => ['C:\\Files\\one.exe']; demo.run_in_sandbox = asked => { window.told(['run', asked.options.seconds, asked.options.traffic.delay]); return run(asked); }; demo.sandbox_order = async ({ order }) => window.told(order); demo.stop_sandbox = async () => window.told('stop'); });
      await page.keyboard.press('Control+5'); await title('Sandbox'); assert.equal(await config.inputValue(), 'Balanced');
      await config.selectOption('Quick'); assert.equal(await time.inputValue(), '0:30'); await seen('More time').click(); assert.equal(await time.inputValue(), '1:00'); await main.getByText('Quick, changed').waitFor({ state: 'attached' });
      await time.fill('7:30'); await time.press('Enter'); assert.equal((await kept('sandbox')).seconds, 450); await time.fill('nonsense'); await time.press('Tab'); assert.equal(await time.inputValue(), '7:30');
      // What is used now is where a new one begins.
      await seen('Save as new…').click(); await title('New config'); assert.equal(await time.inputValue(), '7:30'); assert.equal(await main.getByLabel('Arguments').filter({ visible: true }).count(), 0);
      await seen('Save').click(); await main.getByText('It needs a name').waitFor(); await main.getByLabel('Name', { exact: true }).fill('quick'); await main.getByText('There is one with this name').waitFor(); await seen('Save').click(); assert.deepEqual(await kept('runs') ?? {}, {}, 'nothing is replaced');
      await main.getByLabel('Name', { exact: true }).fill('Slow'); await main.getByRole('button', { name: /^Traffic/ }).filter({ visible: true }).click(); await main.getByLabel('Delay').fill('200'); await page.waitForTimeout(400); await seen('Save').click();
      await title('Sandbox'); assert.equal(await config.inputValue(), 'Slow'); assert.equal((await kept('runs')).Slow.traffic.delay, 200);
      // Renamed and longer.
      await seen('Edit Slow').click(); await title('Slow'); await main.getByLabel('Name', { exact: true }).fill('Slower'); await seen('More time').click(); await page.waitForTimeout(400); await seen('Save').click(); await title('Sandbox'); assert.deepEqual(Object.keys(await kept('runs')), ['Slower']); assert.equal((await kept('runs')).Slower.seconds, 480);
      // A run takes it, and is seen on the page and in its tab.
      await main.getByRole('button', { name: /^Drop files here/ }).filter({ visible: true }).click(); await seen(/^Run$/).waitFor(); assert.equal(await config.inputValue(), 'Slower'); assert.deepEqual(orders, []); await page.waitForTimeout(400); await seen(/^Run$/).click();
      await main.getByText('of 8:00').filter({ visible: true }).waitFor(); assert.deepEqual(orders, [['run', 480, 200]]); await seen('5 min').click(); await main.getByText('of 13:00').filter({ visible: true }).waitFor(); assert.deepEqual(orders.at(-1), { longer: 300 });
      await page.keyboard.press('Control+5'); await main.getByRole('button', { name: 'Watch one.exe' }).locator('img').waitFor(); await main.getByText(/^\d:\d\d of 13:00$/).filter({ visible: true }).waitFor(); await seen('1 min more for one.exe').click(); await main.getByText('of 14:00').filter({ visible: true }).waitFor(); assert.deepEqual(orders.at(-1), { longer: 60 });
      await seen('Stop one.exe').click(); await page.waitForTimeout(100); assert.equal(orders.at(-1), 'stop'); await seen('Watch one.exe').click(); await main.getByRole('button', { name: /^Sandbox screen/ }).waitFor();
      await page.waitForTimeout(300); assert.equal(await main.getByRole('button', { name: 'Sandbox screen, in use' }).count(), 0, 'it only appeared under the mouse');
      // The mouse and the keys go in with the pointer, and come out with it.
      const picture = main.getByRole('button', { name: /^Sandbox screen/ }).locator('img'), box = await picture.boundingBox(), told = () => orders.splice(0), at = (x, y) => page.mouse.move(box.x + box.width * x, box.y + box.height * y);
      await page.mouse.move(box.x + box.width / 2, box.y - 40); told(); await page.keyboard.press('a'); await page.waitForTimeout(80); assert.deepEqual(told(), [], 'nothing goes in from outside');
      await at(0.5, 0.5); await main.getByRole('button', { name: 'Sandbox screen, in use' }).waitFor(); await page.waitForTimeout(60); await at(0.25, 0.75); await page.waitForTimeout(100); const place = told().at(-1).move; assert.ok(Math.abs(place.x - 0.25) < 0.01 && Math.abs(place.y - 0.75) < 0.01, JSON.stringify(place));
      await page.keyboard.type('Hi @1'); for (const keys of ['Control+c', 'Control+k', 'Control+w', 'Control+5', 'Shift+Tab', 'F5', 'Enter']) await page.keyboard.press(keys); await page.waitForTimeout(100);
      assert.deepEqual(told().filter(order => !order.move), [...'Hi @1'].map(text => ({ text })).concat([{ keys: [17, 67] }, { keys: [17, 75] }, { keys: [17, 87] }, { keys: [17, 53] }, { keys: [16, 9] }, { key: 116 }, { key: 13 }]));
      assert.equal(await page.getByRole('combobox', { name: /command|search/i }).filter({ visible: true }).count(), 0); await picture.waitFor();
      await page.mouse.down(); await page.mouse.up(); await page.waitForTimeout(80); const clicked = told().at(-1).click; assert.ok(clicked && !clicked.isRight && Math.abs(clicked.x - 0.25) < 0.01);
      // Another window has the focus now.
      await page.evaluate(() => { document.hasFocus = () => false; window.dispatchEvent(new Event('blur')); }); await main.getByRole('button', { name: 'Sandbox screen', exact: true }).waitFor(); await page.keyboard.press('b'); await page.waitForTimeout(80); assert.deepEqual(told(), [], 'only while the window has the focus');
      await page.evaluate(() => { delete document.hasFocus; window.dispatchEvent(new Event('focus')); }); await main.getByRole('button', { name: 'Sandbox screen, in use' }).waitFor();
      await page.mouse.move(box.x + box.width / 2, box.y - 40); await main.getByRole('button', { name: 'Sandbox screen', exact: true }).waitFor(); told(); await page.keyboard.press('Enter'); await page.keyboard.press('c'); await page.waitForTimeout(80); assert.deepEqual(told(), [], 'out again');
      // Without a mouse: Enter goes in, Shift and Tab come out.
      await picture.locator('..').focus(); await page.keyboard.press('Enter'); await main.getByRole('button', { name: 'Sandbox screen, in use' }).waitFor(); told(); await page.keyboard.press('x'); await page.waitForTimeout(80); assert.deepEqual(told(), [{ text: 'x' }]); await page.keyboard.press('Shift+Tab'); await main.getByRole('button', { name: 'Sandbox screen', exact: true }).waitFor();
      // Gone after a second click only, and what is used now stays.
      await page.keyboard.press('Control+5'); await seen('Edit Slower').click(); await seen('Delete…').click(); assert.equal(Object.keys(await kept('runs')).length, 1); await seen('Delete').click(); await title('Sandbox'); assert.deepEqual(await kept('runs'), {}); assert.equal((await kept('sandbox')).seconds, 480);
    })(),
  ]);
  assert.deepEqual(errors, []);
  console.log('Everything works');
} catch (error) { console.log(error); process.exitCode = 1; }
await browser.close();
await server.close();
process.exit();
