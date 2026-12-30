// Draws the icon in every size Windows wants: node dev/make-icon.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { chromium } from 'playwright-core';
const svg = readFileSync('../docs/images/icon.svg', 'utf8');
const browser = await chromium.launch({ channel: 'msedge' });
const pictures = new Map();
for (const size of [16, 24, 32, 48, 64, 128, 256]) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(`<style>*{margin:0}svg{display:block;width:${size}px;height:${size}px}</style>${svg}`);
  pictures.set(size, await page.screenshot({ omitBackground: true }));
  await page.close();
}
await browser.close();
writeFileSync('src-tauri/icons/32x32.png', pictures.get(32));
writeFileSync('src-tauri/icons/128x128.png', pictures.get(128));
// An .ico file is a small table followed by the pictures.
const head = Buffer.alloc(6 + 16 * pictures.size);
head.writeUInt16LE(1, 2); head.writeUInt16LE(pictures.size, 4);
let offset = head.length, row = 6;
for (const [size, data] of pictures) {
  head.writeUInt8(size % 256, row); head.writeUInt8(size % 256, row + 1); head.writeUInt16LE(1, row + 4); head.writeUInt16LE(32, row + 6); head.writeUInt32LE(data.length, row + 8); head.writeUInt32LE(offset, row + 12);
  offset += data.length; row += 16;
}
writeFileSync('src-tauri/icons/icon.ico', Buffer.concat([head, ...pictures.values()]));
process.exit(0);
