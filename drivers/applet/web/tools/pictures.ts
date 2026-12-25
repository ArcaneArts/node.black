// Pictures of the apps in the guide, in the locked frame, with made-up answers:
//   node tools/pictures.ts <folder>
import { mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join } from 'node:path';
import { chromium } from 'playwright';
import { LEND, WEEK } from '../src/kit/guide.ts';
import { readApp } from '../src/kit/read.ts';
import { frame, HEADERS } from './build.ts';

const to = process.argv[2] ?? 'pictures';
mkdirSync(to, { recursive: true });
const locked = await frame();
const server = createServer((q, a) => {
  if (q.url === '/frame') for (const [name, value] of Object.entries(HEADERS)) a.setHeader(name, value);
  else a.setHeader('Content-Type', 'text/html');
  a.end(q.url === '/frame' ? locked : '<!doctype html><meta name="viewport" content="width=device-width"><style>:root{color-scheme:light dark}body{margin:0;background:light-dark(#fbfbfa,#0e0e0f)}iframe{border:0;width:100vw;height:100vh;color-scheme:light dark}</style>');
});
await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
const here = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;

const DAY = 86_400_000;
const now = Date.now();
const day = (more: number) => { const at = new Date(now + more * DAY); return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`; };
const options = [{ id: 'lent', name: 'Lent' }, { id: 'here', name: 'Here' }];
const ANSWERS: Record<string, unknown> = {
  tools: { rows: [['Cordless drill', 'lent', 1], ['Japanese saw', 'here'], ['Long clamps, the red ones that Lee does not like to lend', 'lent', 5], ['Plane', 'here'], ['Spokeshave', 'here']].map(([title, status, back], i) => ({ id: `r${i}`, values: { title, status, ...(back !== undefined && { back: day(back as number) }) } })), fields: [{ id: 'status', name: 'Status', type: 'status', options }], count: 5 },
  shifts: { events: [{ id: 'e1', title: 'Lee opens', start: new Date().setHours(8, 0, 0, 0) }, { id: 'e2', title: 'Mika', start: new Date().setHours(12, 30, 0, 0) }, { id: 'e3', title: 'Stocktaking', start: day(0) }] },
  jobs: { rows: [['Sweep the floor', true], ['Order varnish', false], ['Call the sailmaker', false]].map(([title, done], i) => ({ id: `j${i}`, values: { title, done } })), fields: [], count: 3 },
};
const browser = await chromium.launch();
const errors: string[] = [];
await Promise.all((['light', 'dark'] as const).flatMap((scheme) => ([['desktop', 1100, 720], ['phone', 390, 760]] as const).map(async ([size, width, height]) => {
  const context = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, deviceScaleFactor: size === 'phone' ? 2 : 1, hasTouch: size === 'phone' });
  for (const [name, app, press] of [['lend', LEND, 'Lend'], ['week', WEEK, '']] as const) {
    const page = await context.newPage();
    page.on('console', (m) => m.type() === 'error' && errors.push(`${name} ${size}: ${m.text()}`)); page.on('pageerror', (e) => errors.push(`${name} ${size}: ${e.stack?.slice(0, 300)}`));
    await page.goto(here);
    await page.evaluate(({ code, answers, scheme }) => {
      const box = document.createElement('iframe');
      box.setAttribute('sandbox', 'allow-scripts');
      addEventListener('message', (e) => {
        if (e.data?.t !== 'here') return;
        const line = new MessageChannel();
        line.port1.onmessage = ({ data }) => { if (data.t === 'look') line.port1.postMessage({ t: 'answer', id: data.id, answer: { ok: answers[data.place] } }); };
        box.contentWindow!.postMessage({ t: 'open', code, people: [{ id: 'sam', name: 'Sam' }, { id: 'lee', name: 'Lee' }], avatars: [], me: 'sam', theme: scheme, device: 'this Mac' }, '*', [line.port2]);
      });
      box.src = '/frame';
      document.body.append(box);
    }, { code: readApp(app).code, answers: ANSWERS, scheme });
    const inside = page.frameLocator('iframe');
    const there = await inside.getByText(name === 'lend' ? 'Plane' : 'Sweep the floor', { exact: true }).waitFor({ timeout: 6000 }).then(() => true, () => false);
    if (!there) {
      errors.push(`${name} ${size}: shows ${(await inside.locator('body').innerText().catch((e: Error) => e.message)).slice(0, 300)}`);
      await page.screenshot({ path: join(to, `${name} ${size} ${scheme}.png`) });
      continue;
    }
    await page.waitForTimeout(500);
    await page.screenshot({ path: join(to, `${name} ${size} ${scheme}.png`) });
    const wide = await page.frames()[1]!.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    if (wide) errors.push(`${name} ${size}: scrolls sideways`);
    if (!press) continue;
    await inside.getByText('Plane', { exact: true }).click({ button: 'right' });
    await inside.getByRole('menuitem', { name: press }).click();
    await inside.getByRole('dialog').waitFor();
    await page.waitForTimeout(500);
    await page.screenshot({ path: join(to, `${name} dialog ${size} ${scheme}.png`) });
  }
  await context.close();
})));
await browser.close();
server.close();
if (errors.length > 0) { console.log([...new Set(errors)].join('\n')); process.exitCode = 1; }
