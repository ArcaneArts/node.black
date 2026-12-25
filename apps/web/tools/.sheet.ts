import { chromium } from 'playwright';
import { readFile } from 'node:fs/promises';
const dir = '/private/tmp/nbk-pictures-accounts';
const [out, width, ...names] = process.argv.slice(2);
const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1800, height: 600 } });
const imgs = await Promise.all(names.map(async (n) => `<figure style="margin:0"><img style="width:${width}px;display:block;border:1px solid #888" src="data:image/png;base64,${(await readFile(`${dir}/${n}.png`)).toString('base64')}"><figcaption style="font:12px sans-serif">${n}</figcaption></figure>`));
await p.setContent(`<body style="margin:8px;display:flex;flex-wrap:wrap;gap:8px;background:#ccc">${imgs.join('')}</body>`); await p.waitForTimeout(300);
await p.screenshot({ path: `${dir}/${out}.png`, fullPage: true }); await b.close();
