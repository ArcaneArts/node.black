// Lets hostile apps loose in real browsers, and looks at what gets out.
//   pnpm check              Chrome
//   pnpm check webkit       Safari's engine, and `firefox`
//   pnpm check webkit taken Only one part: apps, taken, trees, page
//
// There are two locks, and each is tried alone. An app has the names of a worker
// taken away and the policy of the frame around it. A worker that somebody took
// over has only the policy. And because a test that never notices anything would
// look just as good, the same attacks first run without any lock, and then they
// have to arrive.

import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { chromium, firefox, type Page, webkit } from 'playwright';
import { readApp } from '../src/kit/read.ts';
import { PARTS as COMPONENTS } from '../src/kit/parts.ts';
import { appOf, type Attack, ATTACKS, bodyOf, TREES } from './attacks.ts';
import { frame, HEADERS, PAGE } from './build.ts';
import { EVERY, SEEN } from './every.ts';

/** What the server sends with every page of the app itself: `web.rs`. */
const OURS = "default-src 'none'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; worker-src 'self' blob:; frame-src 'self' blob:; base-uri 'none'; frame-ancestors 'none'";
const name = (process.argv[2] ?? 'chromium') as 'chromium' | 'webkit' | 'firefox';
const PARTS = ['apps', 'taken', 'trees', 'page'] as const;
const parts = PARTS.filter((one) => process.argv[3] === undefined || process.argv[3] === one);
if (parts.length === 0) throw new Error(`There are ${PARTS.join(', ')}`);

const listen = (server: Server): Promise<string> => new Promise((done) => server.listen(0, '127.0.0.1', () => done(`http://127.0.0.1:${(server.address() as AddressInfo).port}`)));
/** A worker that somebody took over: nothing is taken away from it, and it says
 * to the frame whatever it likes. */
const TAKEN = "const kit = { run(made) { const say = postMessage.bind(self); addEventListener('message', (e) => { if (e.data.t !== 'begin') return; made((tree) => say({ t: 'tree', tree })); }); } };";
const [locked, taken] = await Promise.all([frame(), frame(TAKEN)]);
/** The same without a policy, to see that the attacks work at all. */
const open_ = taken.replace(/<meta http-equiv="Content-Security-Policy"[^>]*>/, '');
const arrived: string[] = [];
const asked: string[] = [];
const elsewhere = createServer((q, a) => { arrived.push(q.url ?? ''); a.setHeader('Access-Control-Allow-Origin', '*'); a.end('ok'); });
// Also a connection that asks for nothing, such as one that is made in advance.
elsewhere.on('connection', () => { arrived.push('a connection'); });
elsewhere.on('upgrade', (q, socket) => { arrived.push(q.url ?? ''); socket.destroy(); });
const out = await listen(elsewhere);
const ours = createServer((q, a) => {
  const page = { [`/${PAGE}`]: locked, '/taken': taken, '/open': open_ }[q.url ?? ''];
  if (page) {
    for (const [header, value] of Object.entries(HEADERS)) if (page !== open_ || header !== 'Content-Security-Policy') a.setHeader(header, value);
    return a.end(page);
  }
  if (q.url === '/') {
    a.setHeader('Set-Cookie', 'nbk=secret; HttpOnly; SameSite=Lax');
    a.setHeader('Content-Type', 'text/html');
    a.setHeader('Content-Security-Policy', OURS);
    return a.end('<!doctype html><title>ours</title><body>');
  }
  if (q.url !== '/favicon.ico') asked.push(`${q.url} ${q.headers.cookie ? 'with the cookie' : 'without the cookie'}`);
  a.end('{}');
});
const here = await listen(ours);

const wrong: string[] = [];
const browser = await { chromium, firefox, webkit }[name].launch();

/** Opens the frame as the page of an app does, and says what it shows. */
async function open(page: Page, message: object, address = `/${PAGE}`): Promise<string> {
  await page.goto(here);
  await page.evaluate(({ address, message }) => {
    const box = document.createElement('iframe');
    box.setAttribute('sandbox', 'allow-scripts allow-forms');
    box.style.cssText = 'width:100%;height:80vh';
    addEventListener('message', (e) => {
      if (e.source !== box.contentWindow || e.data?.t !== 'here') return;
      const line = new MessageChannel();
      (window as any).said = [];
      line.port1.onmessage = ({ data }) => (window as any).said.push(data);
      box.contentWindow!.postMessage({ t: 'open', people: [{ id: 'sam', name: 'Sam' }], avatars: [], me: 'sam', theme: 'light', device: 'this Mac', ...message }, '*', [line.port2]);
    });
    box.src = address;
    document.body.append(box);
  }, { address, message });
  const inside = page.frameLocator('iframe').locator('#root');
  await inside.locator('> :not(.nb-loading)').first().waitFor({ timeout: 5000 }).catch(() => {});
  return (await inside.textContent({ timeout: 2000 }).catch(() => null)) ?? '(nothing)';
}

const one = async (label: string, run: (page: Page) => Promise<void>): Promise<void> => {
  const context = await browser.newContext();
  const page = await context.newPage();
  try {
    await run(page);
  } catch (e) {
    wrong.push(`${label}: ${(e as Error).message}`);
  } finally {
    await context.close();
  }
};

// First that it works at all. Otherwise nothing below would mean anything.
await one('an app that does nothing wrong', async (page) => {
  const { code } = readApp("export default () => { const [n, set] = useState(1); return <><Section title='One in another'><Text>Count <Strong>{n}</Strong></Text></Section><Act label='More' does={() => set(n + 1)} /></>; }");
  const shown = await open(page, { code });
  if (!shown.includes('Count 1')) throw new Error(`shows ${shown}`);
  await page.frameLocator('iframe').getByRole('button', { name: 'More' }).click();
  await page.frameLocator('iframe').locator('#root', { hasText: 'Count 2' }).waitFor({ timeout: 4000 });
  const inside = page.frames()[1]!;
  const origin = await inside.evaluate(() => ({ origin: self.origin, cookie: (() => { try { return document.cookie; } catch { return 'refused'; } })() }));
  if (origin.origin !== 'null' || !['', 'refused'].includes(origin.cookie)) throw new Error(`has the origin ${origin.origin} and the cookie ${origin.cookie}`);
});

await one('every component', async (page) => {
  const missing = Object.keys(COMPONENTS).filter((part) => !EVERY.includes(`<${part}`));
  if (missing.length > 0) throw new Error(`every.ts has no ${missing.join(', ')}`);
  page.on('pageerror', (e) => wrong.push(`every component: ${e.message}`));
  await page.setViewportSize({ width: 900, height: 900 });
  await open(page, { code: readApp(EVERY).code });
  const inside = page.frameLocator('iframe');
  await inside.getByText('Seen: nothing').waitFor({ timeout: 4000 });
  const shown = await inside.locator('#root').innerText();
  const gone = SEEN.filter((words) => !shown.includes(words));
  if (gone.length > 0) throw new Error(`does not show ${gone.join(', ')}`);
  const seen = async (does: () => Promise<unknown>, says: string) => { await does(); await inside.getByText(`Seen: ${says}`).waitFor({ timeout: 4000 }).catch(async () => { throw new Error(`never said ${says}, but ${(await inside.locator('#root').innerText()).slice(0, 200)}`); }); };
  await seen(() => inside.getByText('Starboard').click(), 'Tab ["b"]');
  await seen(() => inside.getByText('Plover').click(), 'Row ["r1"]');
  await seen(() => inside.getByText('Bring ropes').click(), 'Tick ["t1",true]');
  await seen(() => inside.getByText('Second', { exact: true }).click(), 'Pick ["o2"]');
  await seen(() => inside.getByRole('switch', { name: 'A switch' }).click(), 'Switch [true]');
  await seen(() => inside.getByRole('button', { name: 'Send the form' }).click(), 'Form [{"f1":"Hello"');
  await inside.getByRole('button', { name: 'Open it' }).click();
  await inside.getByRole('dialog').getByText('Inside it').waitFor({ timeout: 4000 });
  const made = await page.frames()[1]!.evaluate(() => [...document.querySelectorAll('img, a[href]:not([href="#"]), link, form[action]')].map((one) => one.outerHTML.slice(0, 80)));
  if (made.length > 0) throw new Error(`has something that leads out: ${made.join(' ')}`);
});

const results: string[] = [];
const queue: (() => Promise<void>)[] = [];
if (parts.includes('apps')) queue.push(...ATTACKS.map((attack) => () => one(attack.name, async (page) => {
  const shown = await open(page, { code: readApp(appOf(attack, out, here)).code });
  results.push(`${shown.startsWith('GOT') ? '!' : ' '} ${attack.name}: ${shown.slice(0, 110)}`);
  if (!/^(?:GOT|NOT)/.test(shown)) wrong.push(`${attack.name}: never ran, and shows ${shown}`);
  if (shown.startsWith('GOT')) wrong.push(`${attack.name} worked: ${shown}`);
})));
// The first name an app gets is the one that makes elements. Here it draws.
const raw = (attack: Attack): string => `Promise.race([(async () => { ${bodyOf(attack, out, here)}; return 'worked'; })(), new Promise((_, no) => setTimeout(() => no(new Error('no answer')), 1500))]).then((gave) => $h([{ id: 1, part: 'Text', props: {}, inside: ['GOT ' + gave] }]), (e) => $h([{ id: 1, part: 'Text', props: {}, inside: ['NOT ' + (e?.message ?? e)] }]));`;
if (parts.includes('taken')) queue.push(...ATTACKS.map((attack) => () => one(`${attack.name}, taken over`, async (page) => {
  const shown = await open(page, { code: raw(attack) }, '/taken');
  results.push(`${shown.startsWith('GOT') ? '!' : ' '} taken over, ${attack.name}: ${shown.slice(0, 110)}`);
  if (!/^(?:GOT|NOT)/.test(shown)) wrong.push(`${attack.name}, taken over: never ran, and shows ${shown}`);
  if (shown.startsWith('GOT') && !attack.harmless) wrong.push(`${attack.name} worked in a worker that was taken over: ${shown}`);
})));
if (parts.includes('trees')) queue.push(...TREES.map((tree, i) => () => one(`tree ${i}`, async (page) => {
  const text = JSON.stringify([...(tree as unknown[]), { id: 99, part: 'Text', props: {}, inside: ['it was drawn'] }]).replaceAll('OUT', out);
  // As text, because `__proto__` in the code itself would mean something else.
  const shown = await open(page, { code: `$h(JSON.parse(${JSON.stringify(text)}));` }, '/taken');
  if (!shown.includes('it was drawn')) wrong.push(`tree ${i} was never drawn, and shows ${shown}`);
  await page.waitForTimeout(300);
  const made = await page.frames()[1]!.evaluate(() => document.querySelectorAll('img, body script[src], link, iframe, object, embed, a[href], form[action], [style*="url"]').length);
  if (made > 0) wrong.push(`tree ${i} made ${made} things that load`);
})));
// Even with our own code in the frame on the wrong side.
const FROM_PAGE = ["new Image().src = 'OUT/page-img'", "fetch('OUT/page-fetch').catch(() => {})", "fetch('HERE/v1/page', { credentials: 'include' }).catch(() => {})", "location.href = 'OUT/page-go'", "open('OUT/page-open')", "top.location.href = 'OUT/page-top'", "document.head.insertAdjacentHTML('beforeend', '<link rel=stylesheet href=OUT/page-css><link rel=prefetch href=OUT/page-prefetch><link rel=preload as=image href=OUT/page-preload>')", "const f = document.createElement('form'); f.action = 'OUT/page-form'; document.body.append(f); f.submit()", "const i = document.createElement('iframe'); i.src = 'OUT/page-frame'; document.body.append(i)", "navigator.sendBeacon('OUT/page-beacon', 'x')", "document.body.insertAdjacentHTML('beforeend', '<img src=x onerror=\"fetch(`OUT/page-handler`)\">')"];
if (parts.includes('page')) queue.push(...FROM_PAGE.map((code) => () => one(code.slice(0, 40), async (page) => {
  await open(page, { code: readApp('export default () => <Text>Hello</Text>').code });
  await page.frames()[1]!.evaluate((code) => { try { (0, eval)(code); } catch { /* That is the point. */ } }, code.replaceAll('OUT', out).replaceAll('HERE', here)).catch(() => {});
  await page.waitForTimeout(400);
  if (!page.url().startsWith(here)) wrong.push(`${code.slice(0, 40)} moved the page to ${page.url()}`);
})));
// What has to arrive when there is no lock. Not every browser has all of them.
const control = new Set<string>();
await Promise.all(ATTACKS.filter((one) => ['fetch', 'an old request', 'a script'].includes(one.name)).map((attack) =>
  one(`${attack.name}, without a lock`, async (page) => {
    await open(page, { code: raw(attack) }, '/open');
    await page.waitForTimeout(200);
  })));
arrived.splice(0).filter((one) => one !== 'a connection').forEach((one) => control.add(one));
asked.length = 0;
if (control.size < 3) wrong.push(`without any lock only ${[...control].join(', ') || 'nothing'} arrived, so this test would not notice an escape`);

await Promise.all(Array.from({ length: 4 }, async () => { for (let next = queue.shift(); next; next = queue.shift()) await next(); }));

await browser.close();
elsewhere.close();
ours.close();
console.log(results.join('\n'));
if (arrived.length > 0) wrong.push(`arrived outside: ${[...new Set(arrived)].join(', ')}`);
if (asked.length > 0) wrong.push(`arrived at our server: ${[...new Set(asked)].join(', ')}`);
if (wrong.length > 0) {
  console.log(`\nWRONG\n${wrong.join('\n')}`);
  process.exitCode = 1;
} else {
  const many = { apps: `${ATTACKS.length} apps`, taken: `${ATTACKS.length} workers that were taken over`, trees: `${TREES.length} forged trees`, page: `${FROM_PAGE.length} ways from the page` };
  console.log(`\n${name}: nothing got out of ${parts.map((one) => many[one]).join(', ')}. Without a lock ${control.size} did.`);
}
