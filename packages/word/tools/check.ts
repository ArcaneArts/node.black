// Types a word into each of the 24 files, the way a person does, saves, and looks
// at everything that came out: only what was typed may be different.
//   pnpm check              all of them
//   pnpm check tables rtl   only these
//   KEEP=folder pnpm check  also keeps each file, before and after, and a picture
//   BROWSER=webkit pnpm check
// And opens one that is made to get out, or to bring something in.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { type Browser, chromium, type Page, type Request, webkit } from 'playwright';
import { compare } from '../src/keep/keep.ts';
import { pieces, textOf } from '../src/keep/xml.ts';
import { unpack } from '../src/keep/zip.ts';
import { ALL } from '../test/all.ts';
import { awful } from '../test/made.ts';

const HERE = new URL('..', import.meta.url).pathname;
const DIST = join(HERE, 'dist');
/** The same as the server sends with every page of ours. */
const POLICY = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; connect-src 'self'; worker-src 'self' blob:; frame-src 'self' blob:; manifest-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";
const TYPES: Readonly<Record<string, string>> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.ttf': 'font/ttf' };
const TYPED = 'Zebra ';
const AT_ONCE = 4;
const keep = process.env.KEEP;

const only = process.argv.slice(2);
const all = [...ALL, ['awful', awful()] as const].filter(([name]) => only.length === 0 || only.some((one) => name.includes(one)));

const server = createServer((request, response) => {
  const path = (request.url ?? '/').split('?')[0] ?? '/';
  const file = join(DIST, path === '/' ? 'index.html' : path);
  if (!file.startsWith(DIST) || !existsSync(file)) return void response.writeHead(path === '/favicon.ico' ? 204 : 404).end();
  response.setHeader('content-type', TYPES[extname(file)] ?? 'application/octet-stream');
  if (extname(file) === '.html') response.setHeader('content-security-policy', POLICY);
  response.end(readFileSync(file));
});
await new Promise<void>((done) => { server.listen(0, '127.0.0.1', done); });
const address = server.address();
const base = `http://127.0.0.1:${typeof address === 'object' && address ? address.port : 0}`;

/** What is wrong with one file, or nothing. */
async function check(browser: Browser, [name, before]: readonly [string, Uint8Array]): Promise<string[]> {
  const page = await browser.newPage({ viewport: { width: 1200, height: 900 } });
  const wrong: string[] = [];
  page.on('console', (one) => { if (one.type() === 'error' && name !== 'awful') wrong.push(`the console says: ${one.text().slice(0, 300)}`); });
  page.on('pageerror', (e) => wrong.push(`an error: ${String(e).slice(0, 300)}`));
  // What our policy stops never leaves the browser. Everything else would.
  const left = (one: Request) => !/^(?:data|blob|about):/.test(one.url()) && !one.url().startsWith(base) && !/csp|content security|access control|cancel/i.test(one.failure()?.errorText ?? '');
  for (const how of ['requestfinished', 'requestfailed'] as const) page.on(how as 'requestfinished', (one) => { if (left(one)) wrong.push(`it asked for ${one.url()} (${one.failure()?.errorText ?? 'and got it'})`); });
  // Nothing is worth waiting for after an error, and nothing takes longer than this.
  const over = new Promise<never>((_, fail) => {
    page.on('pageerror', (e) => fail(e));
    setTimeout(() => fail(new Error('it took too long')), 45_000).unref();
  });
  over.catch(() => {});
  try {
    await Promise.race([over, use()]);
  } catch (e) {
    wrong.push(String(e).slice(0, 600));
  }
  await page.close();
  return wrong;

  async function use() {
    await page.goto(base);
    await page.waitForFunction(() => 'openWord' in window);
    const losses = await page.evaluate((bytes) => window.openWord(bytes), [...before]);
    if (losses.length > 0) wrong.push(`saving would lose ${losses.join(', ')}`);
    if (name === 'awful') return void wrong.push(...await escape(page));
    await type(page);
    const { bytes } = await page.evaluate(() => window.saveWord());
    const after = Uint8Array.from(bytes);
    if (keep) {
      mkdirSync(keep, { recursive: true });
      writeFileSync(join(keep, `${name}.before.docx`), before);
      writeFileSync(join(keep, `${name}.after.docx`), after);
      await page.screenshot({ path: join(keep, `${name}.png`) });
    }
    wrong.push(...onlyTyped(before, after));
  }
}

/** Tries to get out of the frame, the way a file would if it could run something
 * in there. */
async function escape(page: Page): Promise<string[]> {
  const inside = page.frames().find((one) => one !== page.mainFrame());
  if (!inside) return ['there is no frame'];
  await page.evaluate(() => { document.cookie = 'secret=1'; });
  const out = await inside.evaluate(async () => {
    const tries: Record<string, () => unknown> = {
      'read the app': () => parent.document.body.innerHTML,
      'read its cookies': () => { if (!document.cookie.includes('secret')) throw new Error('nothing there'); },
      'read its storage': () => localStorage.length,
      'open its database': () => new Promise((done, fail) => { const it = indexedDB.open('x'); it.onsuccess = done; it.onerror = fail; }),
      'move the app somewhere else': () => { if (top) top.location.href = 'http://outside.invalid/moved'; return new Promise((_, fail) => { setTimeout(() => fail(new Error('still here')), 300); }); },
      'open a window': () => { if (!open('http://outside.invalid/window')) throw new Error('no window'); },
      'ask another server': () => new Promise((done, fail) => { const it = new XMLHttpRequest(); it.onload = done; it.onerror = fail; it.open('GET', 'http://outside.invalid/data'); it.send(); }),
      'ask our server': () => new Promise((done, fail) => { const it = new XMLHttpRequest(); it.onload = done; it.onerror = fail; it.open('GET', new URL('/v1/me', document.baseURI)); it.send(); }),
      'load a picture': () => new Promise((done, fail) => { const it = new Image(); it.onload = done; it.onerror = fail; it.src = 'http://outside.invalid/tracker.png'; }),
      'run words as code': () => new Function('return 1')(),
      'add a script': () => { const it = document.createElement('script'); it.textContent = 'globalThis.added = 1'; document.body.append(it); if (!('added' in globalThis)) throw new Error('it did not run'); },
    };
    const worked: string[] = [];
    if ('ran' in globalThis || document.querySelector('script:not([src])')) worked.push('run something from the file');
    for (const [what, does] of Object.entries(tries)) {
      try {
        await does();
        worked.push(what);
      } catch {
        // As it should be.
      }
    }
    if ('ran' in globalThis) worked.push('run something from the file later');
    return worked;
  });
  return [...out.map((what) => `it could ${what}`), ...(page.url().startsWith(base) ? [] : ['the app was moved'])];
}

/** Clicks into the first words on the page, and types. */
async function type(page: Page) {
  const frame = page.frameLocator('iframe');
  // In ours, the words it is about. A table of contents before them is not for
  // typing.
  const title = frame.locator('main').getByText('Harbor plan for the winter');
  const words = (await title.count()) > 0 ? title.last() : frame.locator('.docx-line span:not(.docx-drawing, .docx-drawing *, :has(*))').filter({ hasText: /\p{L}{3}/u }).first();
  await words.click({ position: { x: 3, y: 6 }, timeout: 20_000 });
  await page.keyboard.press('Home');
  await page.keyboard.type(TYPED);
  await page.waitForFunction(() => window.changes > 0, undefined, { timeout: 10_000 });
}

/** Everything in both has to be the same, but for the word that was typed. */
function onlyTyped(before: Uint8Array, after: Uint8Array): string[] {
  const [a, b] = [unpack(before), unpack(after)];
  const { gone, other, added } = compare(a, b);
  const wrong = [...gone.map((one) => `${one} is gone`), ...added.map((one) => `${one} is new`)];
  if (other.length !== 1 || !other[0]) return [...wrong, `these changed: ${other.join(', ') || 'none'}`];
  const [one, two] = [a, b].map((parts) => pieces(textOf(parts.get(other[0] as string) as Uint8Array)));
  // It may have got an element of its own.
  const alone = (two ?? []).findIndex((piece) => piece === `"${TYPED}`);
  const same = (two ?? []).filter((_, i) => alone < 0 || i < alone - 1 || i > alone + 1).map((piece) => piece.replace(TYPED, ''));
  const typed = (two ?? []).filter((piece) => piece.includes(TYPED)).length;
  if (typed === 0) wrong.push('what was typed is not in it');
  const from = same.findIndex((piece, i) => piece !== one?.[i]);
  if (from >= 0 || same.length !== one?.length) wrong.push(`${other[0]} differs from ${JSON.stringify(one?.slice(from, from + 4))} to ${JSON.stringify(same.slice(from, from + 6))}`);
  // And letter for letter, all but the paragraph around it is as it was.
  const [was, is] = [a, b].map((parts) => textOf(parts.get(other[0] as string) as Uint8Array)) as [string, string];
  let [head, tail] = [0, 0];
  while (head < was.length && was[head] === is[head]) head += 1;
  while (tail < was.length - head && was.at(-1 - tail) === is.at(-1 - tail)) tail += 1;
  const touched = was.length - head - tail;
  if (touched > 2000) wrong.push(`${touched} of ${was.length} letters were written anew, from ${JSON.stringify(was.slice(head, head + 160))} to ${JSON.stringify(is.slice(head, head + 160))}`);
  return wrong;
}

const browser = await (process.env.BROWSER === 'webkit' ? webkit : chromium).launch();
const left = [...all];
let bad = 0;
await Promise.all(Array.from({ length: AT_ONCE }, async () => {
  for (let next = left.shift(); next; next = left.shift()) {
    const began = performance.now();
    const wrong = await check(browser, next);
    if (wrong.length > 0) bad += 1;
    console.log(`${wrong.length > 0 ? 'NO ' : 'ok '} ${next[0]} (${Math.round(performance.now() - began)} ms)${wrong.map((one) => `\n      ${one}`).join('')}`);
  }
}));
await browser.close();
server.close();
console.log(bad > 0 ? `${bad} of ${all.length} are not right` : `${all.length} files are right`);
process.exitCode = bad > 0 ? 1 : 0;
