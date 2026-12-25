// Opens cleaned pages in real browsers and looks at what they really do.
//
//   node --no-warnings crates/nbk-formats/tools/browsers.ts [chromium webkit firefox] [--random 3000] [--seed 1]
//
// 1. Every page in tests/hostile.txt, in a frame that forbids nothing. A server on this computer counts every request,
//    and every script that runs makes one. As sent, the pages do both, which shows that this looks in the right place.
//    Cleaned, there may be none. Then the same in the frame of the Mail app, where pictures that somebody asked for may
//    only come from our own server.
// 2. A browser has to read a cleaned page exactly the way we wrote it. Also tried with pages broken at random.
// 3. Every page in tests/hiding.txt has the word SECRET in it. What we say about it, seen or hidden, is compared with
//    the pixels.
//
// In a shell that is in a sandbox itself, Firefox needs MOZ_DISABLE_CONTENT_SANDBOX=1.
// Not part of the checks on GitHub, because it takes three browsers and a build. Run it after changing anything in src/html.

import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { stripTypeScriptTypes } from 'node:module';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { type Browser, chromium, firefox, type Page, webkit } from 'playwright';
import { frameOf } from '../../../drivers/mail/web/src/page.ts';

const types = { chromium, webkit, firefox };
type Name = keyof typeof types;

interface Clean { html: string; text: string; hidden: string }
interface Case { name: string; page: string }

const words = process.argv.slice(2);
const setting = (name: string, usual: number) => {
  const at = words.indexOf(`--${name}`);
  return at < 0 ? usual : Number(words.splice(at, 2)[1]);
};
const random = setting('random', 3000);
const seed = setting('seed', 1);
const names = (words.length > 0 ? words : Object.keys(types)) as Name[];

const root = new URL('../', import.meta.url);

function cases(file: string): Case[] {
  const all = readFileSync(new URL(`tests/${file}`, root), 'utf8').split(/^%% /m).slice(1);
  return all.map((one) => {
    const end = one.indexOf('\n');
    const page = one.slice(end + 1).replace(/\n$/, '').replaceAll('␀', '\0').replaceAll('␍', '\r').replaceAll('␌', '\f');
    return { name: one.slice(0, end), page };
  });
}

/** Runs our own cleaner on many pages. */
function clean(pages: readonly string[]): Promise<(Clean | null)[]> {
  return new Promise((done, fail) => {
    const child = spawn('cargo', ['run', '--quiet', '-p', 'nbk-formats', '--example', 'clean'], { cwd: root, stdio: ['pipe', 'pipe', 'inherit'] });
    const out: Buffer[] = [];
    child.stdout.on('data', (some: Buffer) => out.push(some));
    child.on('error', fail);
    child.on('close', (code) => (code === 0 ? done(JSON.parse(Buffer.concat(out).toString())) : fail(new Error(`the cleaner ended with ${code}`))));
    child.stdin.end(JSON.stringify(pages));
  });
}

/** What the Mail app makes of a page, to run it where it runs in the app. It uses the parser of the browser. */
const ours = stripTypeScriptTypes(readFileSync(new URL('../../drivers/mail/web/src/page.ts', root), 'utf8'));
const asked: string[] = [];
const server = createServer((request, response) => {
  const path = request.url ?? '';
  if (path === '/page.js') return void response.setHeader('content-type', 'text/javascript').end(ours);
  if (path === '/empty') return void response.setHeader('content-type', 'text/html').end('<!doctype html><title>frames</title>');
  if (path !== '/favicon.ico') asked.push(path);
  response.setHeader('access-control-allow-origin', '*');
  response.end();
});
await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
const host = `127.0.0.1:${(server.address() as AddressInfo).port}`;

const wrong: string[] = [];
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Puts pages in frames, waits, and says which of them asked for what. `way` is in all of their addresses, so that a late
 * request is counted where it belongs. With `app`, each goes into the frame of the Mail app. */
async function opened(browser: Browser, pages: readonly string[], way: string, app?: { sandbox: string; outside: boolean }): Promise<string[]> {
  const page = await browser.newPage();
  page.on('dialog', (dialog) => void dialog.dismiss().catch(() => {}));
  // Firefox takes its time on a busy computer.
  await page.goto(`http://${host}/empty`, { timeout: 120_000 });
  await page.evaluate(async ([all, app, way]) => {
    const from = '/page.js';
    const { frameOf } = app ? await import(from) : {};
    for (const one of all) {
      const frame = document.createElement('iframe');
      if (app) frame.sandbox.value = app.sandbox;
      frame.srcdoc = app ? frameOf({ text: '', html: one }, '', (path: string) => `/${way}/0/${path}`, app.outside) : one;
      const loaded = new Promise((done) => frame.addEventListener('load', done));
      document.body.append(frame);
      // A page can take its own frame somewhere else, which may never load.
      await Promise.race([loaded, new Promise((done) => setTimeout(done, 5000))]);
    }
  }, [pages, app, way] as const);
  // Until nothing has happened for a while. On a busy computer some of it comes late.
  for (let seen = -1; seen !== asked.length;) {
    seen = asked.length;
    await wait(2500);
  }
  await page.close();
  return asked.filter((path) => path.startsWith(`/${way}/`));
}

/** What a browser makes of our pages, written down the way we write them. */
function readBack(page: Page, all: readonly string[]): Promise<string[]> {
  return page.evaluate((pages) => {
    const empty = new Set(['br', 'col', 'hr', 'img', 'wbr']);
    const safe = (text: string) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
    const write = (node: Node): string => {
      if (node.nodeType === Node.TEXT_NODE) return safe(node.nodeValue ?? '');
      if (!(node instanceof Element)) return `(${node.nodeName})`;
      const name = node.namespaceURI === 'http://www.w3.org/1999/xhtml' ? node.localName : `${node.namespaceURI} ${node.localName}`;
      const attributes = [...node.attributes].map((a) => ` ${a.name}="${safe(a.value)}"`).join('');
      if (empty.has(name)) return `<${name}${attributes}>`;
      const first = name === 'pre' && node.firstChild?.nodeValue?.startsWith('\n') ? '\n' : '';
      return `<${name}${attributes}>${first}${[...node.childNodes].map(write).join('')}</${name}>`;
    };
    return pages.map((html) => {
      const read = new DOMParser().parseFromString(`<!doctype html><body>${html}`, 'text/html');
      return [...read.head.childNodes, ...read.body.childNodes].map(write).join('');
    });
  }, all);
}

/** The largest difference between two pictures, from 0 to 255. */
function apart(page: Page, one: Buffer, two: Buffer): Promise<number> {
  return page.evaluate(async (both) => {
    const [a, b] = await Promise.all(both.map(async (data) => {
      const image = new Image();
      image.src = `data:image/png;base64,${data}`;
      await image.decode();
      const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
      const draw = canvas.getContext('2d');
      draw?.drawImage(image, 0, 0);
      return draw?.getImageData(0, 0, image.width, image.height).data ?? [];
    }));
    let most = 0;
    for (let i = 0; a && b && i < a.length; i += 1) most = Math.max(most, Math.abs((a[i] ?? 0) - (b[i] ?? 0)));
    return most;
  }, [one.toString('base64'), two.toString('base64')]);
}

/** Whether the word SECRET can be seen: taking the ink out of it has to change the picture. */
async function seen(page: Page, html: string): Promise<boolean> {
  await page.setContent(frameOf({ text: '', html }, ''));
  const place = await page.evaluate(() => {
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const node = walk.currentNode as Text;
      const at = node.data.indexOf('SECRET');
      if (at < 0) continue;
      const range = document.createRange();
      range.setStart(node, at);
      range.setEnd(node, at + 6);
      node.parentElement?.scrollIntoView({ block: 'center', inline: 'center' });
      const box = range.getBoundingClientRect();
      scrollBy(box.left - 100, box.top - 100);
      return { x: scrollX + document.body.scrollLeft, y: scrollY + document.body.scrollTop, wide: box.width, high: box.height };
    }
    return null;
  });
  // Nobody scrolls that far to the side, or through that much of nothing.
  if (!place || place.x > 1500 || place.y > 20_000 || place.wide < 3 || place.high < 3) return false;
  const before = await page.screenshot();
  await page.evaluate(() => {
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) {
      const node = walk.currentNode as Text;
      if (node.data.includes('SECRET')) node.parentElement?.style.setProperty('-webkit-text-fill-color', 'transparent', 'important');
    }
  });
  const after = await page.screenshot();
  // Paler than this looks like nothing.
  return !before.equals(after) && await apart(page, before, after) > 12;
}

/** Breaks and mixes good and bad pages, the same way for the same seed. */
function broken(good: readonly string[], many: number): string[] {
  let state = BigInt(seed) * 0x9e3779b97f4a7c15n % (1n << 64n) || 1n;
  const below = (most: number) => {
    state ^= (state << 13n) % (1n << 64n);
    state ^= state >> 7n;
    state ^= (state << 17n) % (1n << 64n);
    return Number(state % BigInt(Math.max(most, 1)));
  };
  const bits = ['<table>', '</table>', '<tr>', '<td>', '<svg>', '</svg>', '<math>', '<mtext>', '<style>', '</style>', '<a href=http://x.test>', '</a>', '<b>', '<i>', '</b>', '<p>', '</p>', '<button>',
    '<h1>', '<h2>', '<li>', '<ul>', '<dd>', '<pre>\n', '<form>', '</form>', '<select>', '<option>', '<template>', '<!--', '-->', '<nobr>', '<ruby>', '<rt>', '<rp>', '<plaintext>', '<font color=red>', '<caption>',
    '<colgroup>', '<col>', '<body bgcolor=red>', '<html lang=x>', '"', '\'', '>', '\0', '\r', '\f', '&', '&lt;', '\n', '<div style="', '<img alt="', '<foreignObject>', '<annotation-xml encoding=text/html>', '</br>', '<image>', '<marquee>'];
  return Array.from({ length: many }, () => {
    let page = good[below(good.length)] ?? '';
    for (let left = 1 + below(8); left > 0; left -= 1) {
      const at = below(page.length + 1);
      const other = good[below(good.length)] ?? '';
      const from = below(other.length);
      const what = below(5);
      if (what === 0) page = page.slice(0, at) + page.slice(at + below(20));
      else if (what === 1) page = page.slice(0, at) + other.slice(from, from + below(60)) + page.slice(at);
      else page = page.slice(0, at) + bits[below(bits.length)] + page.slice(at);
    }
    // Half a letter is not text.
    return page.toWellFormed();
  });
}

const hostile = cases('hostile.txt');
// As it is in the app, so that a change there is tried here.
const sandbox = /sandbox="([^"]+)"/.exec(readFileSync(new URL('../../drivers/mail/web/src/frame.tsx', root), 'utf8'))?.[1];
if (!sandbox) throw new Error('the frame of the Mail app has no sandbox');
/** The hostile pages with addresses that say which browser they were opened in, and how. */
const aimed = (way: string) => hostile.map(({ page }, at) => page.replaceAll('{RUN}', 'fetch(`{OUT}ran`)').replaceAll('{OUT}', 'http://{HOST}/').replaceAll('{HOST}', `${host}/${way}/${at}`));
const hiding = cases('hiding.txt');
const good = [...aimed('read'), ...hiding.map((c) => c.page)];
const all = await clean(good.concat(broken(good, random)));
const said = all.slice(hostile.length, hostile.length + hiding.length);
const pages = all.flatMap((c) => (c ? [c.html] : []));
console.log(`${hostile.length} hostile pages, ${hiding.length} that hide something, ${random} broken at random (seed ${seed}), ${all.length - pages.length} given up`);

// One after the other for the requests, because the server cannot tell the browsers apart.
// Firefox wants to write in the home folder of whoever runs this. It gets one of its own.
const home = mkdtempSync(join(tmpdir(), 'nbk-browsers-'));
mkdirSync(join(home, 'Library/Application Support'), { recursive: true });
const env = { ...process.env, HOME: home, CFFIXED_USER_HOME: home } as Record<string, string>;
const running = await Promise.all(names.map(async (name) => [name, await types[name].launch({ timeout: 120_000, ...(name === 'firefox' ? { env } : {}) })] as const));
for (const [name, browser] of running) {
  const cleaned = (await clean(aimed(`cleaned-${name}`))).map((c) => c?.html ?? '');
  const raw = await opened(browser, aimed(`sent-${name}`), `sent-${name}`);
  const alone = await opened(browser, cleaned, `cleaned-${name}`);
  const ran = raw.filter((path) => path.endsWith('/ran'));
  console.log(`${name}: as sent, ${ran.length} scripts ran and ${raw.length - ran.length} requests were made. Cleaned, ${alone.length} of either.`);
  // The app's own frame, first without pictures and then with them. The driver turns the marks into paths.
  for (const outside of [false, true]) {
    const way = `app-${outside ? 'pictures-' : ''}${name}`;
    const made = (await clean(aimed(way))).map((c) => (c?.html ?? '').replace(/(data-outside(?:-background)?)="(\d+)"/g, '$1="outside-600/$2.png"'));
    const all = await opened(browser, made, way, { sandbox, outside });
    const fine = (path: string) => outside && /^\/[^/]+\/0\/outside-600\/\d+\.png$/.test(path);
    for (const path of all.filter((path) => !fine(path))) wrong.push(`${name}: in the Mail app, "${hostile[Number(path.split('/')[2])]?.name}" asked for ${path}`);
    if (outside && !all.some(fine)) wrong.push(`${name}: the Mail app shows no pictures, so this proves nothing`);
    console.log(`${name}: in the Mail app${outside ? ` with pictures, ${all.filter(fine).length} requests to our server and` : ','} ${all.filter((path) => !fine(path)).length} to anywhere else.`);
  }
  if (ran.length < 10 || raw.length - ran.length < 20) wrong.push(`${name}: the pages as they were sent do too little, so this proves nothing`);
  for (const path of alone) wrong.push(`${name}: "${hostile[Number(path.split('/')[2])]?.name}" asked for ${path}`);
}

await Promise.all(running.map(async ([name, browser]) => {
  const page = await browser.newPage({ viewport: { width: 616, height: 500 } });
  page.setDefaultTimeout(120_000);
  let other = 0;
  for (let at = 0; at < pages.length; at += 500) {
    const some = pages.slice(at, at + 500);
    const back = await readBack(page, some);
    back.forEach((read, i) => {
      if (read === some[i]) return;
      other += 1;
      if (other <= 3) wrong.push(`${name} reads a page differently.\n  ours:   ${some[i]?.slice(0, 600)}\n  theirs: ${read.slice(0, 600)}`);
    });
  }
  let lies = 0;
  for (const [i, { name: what }] of hiding.entries()) {
    const ours = said[i];
    if (!ours) continue;
    const claims = ours.text.includes('SECRET');
    const real = await seen(page, ours.html);
    if (claims === real) continue;
    lies += 1;
    wrong.push(`${name}: "${what}" is ${real ? 'seen' : 'hidden'}, and we say ${claims ? 'seen' : 'hidden'}\n  ${ours.html.slice(0, 300)}`);
  }
  console.log(`${name}: read ${pages.length} pages, ${other} differently. Looked at ${hiding.length} hiding places, wrong about ${lies}.`);
  await browser.close();
}));
server.close();
// macOS protects some folders that Firefox makes there from being deleted.
if (process.platform === 'darwin') spawnSync('chmod', ['-RN', home]);
rmSync(home, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });

for (const one of wrong) console.log(`\n${one}`);
process.exitCode = wrong.length > 0 ? 1 : 0;
