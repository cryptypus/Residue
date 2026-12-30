// Goes through the bytes of a small and a huge file like a person would: node dev/bytes.mjs
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
const server = await createServer({ logLevel: 'error' });
await server.listen();
await server.warmupRequest('/src/main.tsx');
const browser = await chromium.launch({ channel: 'msedge' });
try {
  for (const [state, all] of [['left', 9000], ['huge', 300_000_000]]) {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } }), wrong = [];
    page.on('pageerror', error => wrong.push(error.message));
    page.on('console', message => { if (message.type() === 'error' && !message.text().startsWith('Failed to load resource')) wrong.push(message.text()); });
    await page.addInitScript(() => { localStorage.setItem('onboarded', 'true'); });
    await page.goto(`${server.resolvedUrls.local[0]}?state=${state}`);
    await page.getByRole('button', { name: 'Open file' }).first().click();
    await page.getByText('SHA-256').waitFor();
    await page.getByRole('radio', { name: /Bytes/ }).first().click();
    const bytes = page.getByRole('region', { name: 'Bytes', exact: true }), map = page.getByRole('slider', { name: 'Bytes overview' });
    await map.waitFor();
    // The row at the top of what can be seen, and the last one at its bottom.
    const seen = () => bytes.evaluate(box => {
      const frame = box.getBoundingClientRect(), rows = [...box.querySelectorAll('.h-5')].filter(row => { const at = row.getBoundingClientRect(); return at.bottom > frame.top + 1 && at.top < frame.bottom - 1; });
      return { first: parseInt(rows[0].textContent.slice(0, 8), 16) / 16, last: parseInt(rows.at(-1).textContent.slice(0, 8), 16) / 16, count: rows.length };
    });
    const settle = () => page.waitForTimeout(250), rows = Math.ceil(all / 16), near = (now, wanted, by, what) => assert.ok(Math.abs(now - wanted) <= by, `${state}: ${what}: ${now} instead of ${wanted}`);
    near((await seen()).first, 0, 0, 'start');
    await bytes.focus();
    for (let turn = 0; turn < 10; turn++) await page.keyboard.press('ArrowDown');
    await settle();
    near((await seen()).first, 10, 1, 'ten rows down');
    const before = await seen();
    await page.keyboard.press('PageDown');
    await settle();
    near((await seen()).first, before.last, 3, 'a page down leaves nothing out');
    await page.keyboard.press('PageUp');
    await settle();
    near((await seen()).first, 10, 1, 'a page up goes back');
    await bytes.hover();
    await page.mouse.wheel(0, 300);
    await page.waitForTimeout(500);
    near((await seen()).first, 10 + 300 / 20, 6, 'the wheel');
    await page.keyboard.press('End');
    await settle();
    near((await seen()).last, rows - 1, 0, 'the end');
    await page.keyboard.press('Home');
    await settle();
    near((await seen()).first, 0, 0, 'the start again');
    // The map: a click goes there, and holding it scrolls.
    const box = await map.boundingBox(), high = Math.min(box.height, rows * 2);
    await page.mouse.move(box.x + 40, box.y + high / 2);
    await page.mouse.down();
    await settle();
    near((await seen()).first / rows, 0.5, 0.06, 'half of the map');
    await page.mouse.move(box.x + 40, box.y + high + 200, { steps: 5 });
    await settle();
    near((await seen()).last, rows - 1, 0, 'the end of the map');
    await page.mouse.up();
    assert.ok(await map.locator('canvas').evaluate(canvas => canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data.some(value => value > 0)), 'the map shows something');
    // An exact place, in the middle of everything.
    const place = Math.floor(all / 3);
    await page.getByLabel('Text, 4d 5a or 0x100').fill(`0x${place.toString(16)}`);
    await page.keyboard.press('Enter');
    await settle();
    const now = await seen();
    assert.ok(now.first <= place / 16 && now.last >= Math.floor(place / 16), `${state}: ${place / 16} is not between ${now.first} and ${now.last}`);
    await page.locator('main mark').waitFor();
    assert.deepEqual(wrong, [], state);
    console.log(`ok: ${state}, ${rows.toLocaleString()} rows`);
    await page.close();
  }
} finally { await browser.close(); await server.close(); }
