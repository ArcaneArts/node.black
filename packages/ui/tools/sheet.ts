// Puts pictures side by side, to look at many at once.
//   node tools/sheet.ts out.png 4 screen-mail-phone-dark screen-chat-phone-dark

import { readFile } from 'node:fs/promises';
import { chromium } from 'playwright';

const [out = 'sheet.png', across = '4', ...names] = process.argv.slice(2);
const folder = new URL('../pictures/', import.meta.url).pathname;
const pictures = await Promise.all(names.map(async (name) => `<figure><img src="data:image/png;base64,${await readFile(`${folder}${name}.png`, 'base64')}"><figcaption>${name}</figcaption></figure>`));
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 2000, height: 800 } });
await page.setContent(`<style>body{margin:0;background:#777;display:grid;grid-template-columns:repeat(${Number(across)},1fr);gap:12px;font:15px system-ui}figure{margin:0}img{width:100%;display:block}</style>${pictures.join('')}`);
await page.screenshot({ path: out, fullPage: true });
await browser.close();
