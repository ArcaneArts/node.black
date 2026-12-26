// Connects folders on other servers in the real app, on a real server, with a small
// server for each protocol beside it on this computer. It needs both programs:
//   cargo build -p nbk-cli && cargo build -p nbk-mount --features stand-in --example servers
//   pnpm --dir apps/web check:mount
// NBK and OTHERS are other paths to them. SHOW keeps pictures of what matters, on a
// phone and a desktop, light and dark. BROWSER=webkit tries it as in Safari.

import { type ChildProcess, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { chromium, webkit } from 'playwright';
import { comeIn as acceptAs } from './come-in.ts';

const built = (name: string) => fileURLToPath(new URL(`../../../target/debug/${name}`, import.meta.url));
const NBK = process.env.NBK ?? built('nbk');
const OTHERS = process.env.OTHERS ?? built('examples/servers');
const { SHOW } = process.env;
const [USER, PASSWORD] = ['sam', 'correct horse battery'];
const FIRST = 20_000 + Math.floor(Math.random() * 20_000);
const [S3, DAV, SFTP] = [FIRST, FIRST + 1, FIRST + 2];

/** A program, and what it says. */
function run(path: string, args: string[]): { child: ChildProcess; said: readonly string[]; says: (what: RegExp) => Promise<string> } {
  const child = spawn(path, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  const said: string[] = [];
  createInterface({ input: child.stderr as NodeJS.ReadableStream }).on('line', (line) => { said.push(line); console.error(line); });
  createInterface({ input: child.stdout as NodeJS.ReadableStream }).on('line', (line) => said.push(line));
  return {
    child,
    said,
    async says(what) {
      for (const until = Date.now() + 60_000; Date.now() < until;) {
        const found = said.find((line) => what.test(line));
        if (found) return found;
        await new Promise((done) => setTimeout(done, 100));
      }
      throw new Error(`${path} never said ${what}`);
    },
  };
}
async function stop(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null || child.signalCode !== null) return;
  child.kill('SIGKILL');
  await once(child, 'exit');
}

const folder = mkdtempSync(join(tmpdir(), 'nbk-mount-'));
let others = run(OTHERS, [String(FIRST)]);
const nbk = run(NBK, ['serve', '--listen', '127.0.0.1:0', '--folder', folder, '--person', 'Dana', '--web', fileURLToPath(new URL('../dist', import.meta.url))]);
const browser = await (process.env.BROWSER === 'webkit' ? webkit : chromium).launch();
const wrong: string[] = [];
let at = 'starting';

/** Somebody else, who works on the WebDAV server without us. */
const there = async (method: string, path: string, body?: string): Promise<string> => {
  const got = await fetch(`http://127.0.0.1:${DAV}/remote/files/${path}`, { method, body: body ?? null, headers: { authorization: `Basic ${btoa(`${USER}:${PASSWORD}`)}` } });
  return got.ok ? got.text() : '';
};

try {
  const link = /http:\S+\/invite\/\S+/.exec(await nbk.says(/\/invite\//))?.[0] ?? '';
  await others.says(/^FTP/);
  const wide = { width: 1280, height: 800 };
  const page = await (await browser.newContext({ viewport: wide, reducedMotion: 'reduce' })).newPage();
  page.setDefaultTimeout(60_000);
  page.on('console', (m) => m.type() === 'error' && !/40[01349]|422|50[0-9]|net::ERR_|Failed to load|network connection was lost/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
  const step = async (name: string, does: () => Promise<unknown>) => {
    at = name;
    const start = Date.now();
    try {
      await does();
    } catch (e) {
      if (SHOW) await page.screenshot({ path: join(SHOW, 'wrong.png') }).catch(() => {});
      throw e;
    }
    console.log(` ok  ${name} (${Date.now() - start} ms)`);
  };
  /** Keeps how it looks now, in all four ways. */
  const show = async (name: string) => {
    if (!SHOW) return;
    for (const [size, viewport] of [['desktop', wide], ['phone', { width: 390, height: 844 }]] as const) {
      for (const colorScheme of ['light', 'dark'] as const) {
        await page.setViewportSize(viewport);
        await page.emulateMedia({ colorScheme });
        await page.waitForTimeout(350);
        await page.screenshot({ path: join(SHOW, `${name}-${size}-${colorScheme}.png`) });
      }
    }
    await page.setViewportSize(wide);
    await page.emulateMedia({ colorScheme: 'light' });
    await page.waitForTimeout(200);
  };
  const op = (id: string, input: unknown) => page.evaluate(async ([name, body]) => {
    const got = await fetch(`/v1/${name}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const it = await got.json();
    if (!got.ok) throw new Error(`${name}: ${JSON.stringify(it)}`);
    return it;
  }, [id, input] as const);
  const until = async (what: string, is: () => Promise<boolean>) => {
    for (const end = Date.now() + 60_000; !(await is());) {
      if (Date.now() > end) throw new Error(what);
      await page.waitForTimeout(100);
    }
  };
  const row = (name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  const ask = page.getByRole('dialog', { name: 'Connect a folder on another server' });
  const field = (name: string) => ask.getByLabel(name, { exact: true });
  const connect = () => ask.getByRole('button', { name: 'Connect', exact: true }).click();
  const begin = async (way: string) => {
    await button('Add').first().click();
    await page.getByRole('menuitem', { name: 'Folder on another server' }).click();
    await ask.waitFor();
    await ask.getByText(way, { exact: true }).click();
  };

  await step('Dana comes in', async () => {
    await page.goto(link);
    const first = page.getByRole('heading', { name: 'Make your organization' });
    await first.or(page.getByRole('heading', { name: 'Welcome, Dana' })).waitFor();
    if (await first.count()) {
      await page.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
      await button('Continue').click();
    }
    await acceptAs(page, 'Dana');
    await page.locator('.nb-shell').waitFor();
    await page.goto(new URL('/', link).href);
  });
  await step('a server at home has to be allowed first', async () => {
    await begin('S3');
    await show('1 connect s3');
    await field('Address').fill(`http://127.0.0.1:${S3}`);
    await field('Bucket').fill('harbor');
    await field('Access key').fill(USER);
    await field('Secret key').fill('not this one');
    await connect();
    await ask.getByText('private network').waitFor();
    await show('2 not allowed');
    await op('allow_servers', { servers: ['127.0.0.1'] });
  });
  await step('a wrong password says so, where it was typed', async () => {
    await connect();
    await ask.getByText(/secret does not belong/i).waitFor();
    await field('Secret key').fill(PASSWORD);
    await connect();
    await ask.waitFor({ state: 'detached' });
    await row('plans').waitFor();
    await page.getByRole('heading', { name: 'harbor' }).or(page.locator('.nb-bar', { hasText: 'harbor' })).first().waitFor();
  });
  await step('a folder on a WebDAV server opens', async () => {
    await page.goto(new URL('/', link).href);
    await begin('WebDAV');
    await field('Address').fill(`http://127.0.0.1:${DAV}/remote/files`);
    await field('Name').fill(USER);
    await field('Password').fill(PASSWORD);
    await field('What it is called here').fill('Cloud');
    await show('3 connect webdav');
    await connect();
    await ask.waitFor({ state: 'detached' });
    await row('plans').waitFor();
    await show('4 the folder');
  });
  await step('a file made here is there', async () => {
    await op('create', { in: '/Cloud', name: 'from here.txt', text: 'Hello' });
    await row('from here.txt').waitFor();
    await until('it never arrived', async () => (await there('GET', 'from%20here.txt')) === 'Hello');
  });
  await step('a file made there shows up by itself', async () => {
    await there('PUT', 'from%20there.txt', 'Hello yourself');
    await row('from there.txt').waitFor();
  });
  await step('its text is read and changed', async () => {
    await row('from there.txt').dblclick();
    await page.getByText('Hello yourself').waitFor();
    await page.getByText('Hello yourself').click();
    await page.keyboard.press('End');
    await page.keyboard.type(', and thanks');
    await until('it never arrived', async () => (await there('GET', 'from%20there.txt')).startsWith('Hello yourself, and thanks'));
    await show('5 a file');
  });
  await step('both change one file, and nobody loses anything', async () => {
    await page.goto(new URL('/at/Cloud', link).href);
    await row('read me.txt').waitFor();
    await op('read', { ref: '/Cloud/read me.txt' });
    await there('PUT', 'read%20me.txt', 'theirs');
    await op('write', { ref: '/Cloud/read me.txt', text: 'ours' });
    await row('read me (from Dana).txt').waitFor();
    await until('theirs is gone', async () => (await there('GET', 'read%20me.txt')) === 'theirs');
    await until('ours never arrived', async () => (await there('GET', 'read%20me%20(from%20Dana).txt')) === 'ours');
  });
  await step('it can be thrown away and put back', async () => {
    await op('trash', { ref: '/Cloud/from here.txt' });
    await until('it is still there', async () => (await there('GET', 'from%20here.txt')) === '');
    const { items } = await op('list_trash', {}) as { items: { ref: string }[] };
    await op('restore', { ref: items[0]?.ref });
    await until('it never came back', async () => (await there('GET', 'from%20here.txt')) === 'Hello');
  });
  await step('without room for a copy, it says so before', async () => {
    await op('set_settings', { ref: '/Cloud', own: { way: 'webdav', server: `http://127.0.0.1:${DAV}/remote/files`, user: USER, keep: 0 } });
    await page.goto(new URL('/at/Cloud/from%20here.txt', link).href);
    await page.getByText('cannot be taken back').waitFor();
    await show('6 no way back');
    await page.getByRole('main').getByRole('button', { name: /^More/ }).first().click();
    await page.getByRole('menuitem', { name: 'Delete for good' }).click();
    await page.getByRole('dialog', { name: 'Delete from here.txt for good?' }).waitFor();
    await show('7 for good');
    await button('Delete for good').click();
    await until('it is still there', async () => (await there('GET', 'from%20here.txt')) === '');
  });
  await step('a server that is gone holds nobody up', async () => {
    await page.goto(new URL('/at/Cloud', link).href);
    await row('plans').waitFor();
    await stop(others.child);
    await op('create', { in: '/Cloud', name: 'meanwhile.txt', text: 'Later' });
    await page.getByText('not answering').first().waitFor();
    await until('it does not say that it waits', async () => (await row('meanwhile.txt').getByText(/Only here so far|On its way/).count()) > 0);
    await show('8 gone');
  });
  await step('and goes on when it is back', async () => {
    others = run(OTHERS, [String(FIRST)]);
    await others.says(/^FTP/);
    await until('it never arrived', async () => (await there('GET', 'meanwhile.txt')) === 'Later');
  });
  await step('the connection can be changed, and shows no password', async () => {
    await page.goto(new URL('/at/Cloud', link).href);
    await row('plans').waitFor();
    await page.getByRole('main').getByRole('button', { name: /^More/ }).first().click();
    await page.getByRole('menuitem', { name: 'Connection' }).click();
    const again = page.getByRole('dialog', { name: 'How Cloud is connected' });
    await again.getByLabel('Password', { exact: true }).waitFor();
    if (await again.getByLabel('Password', { exact: true }).inputValue()) throw new Error('there is a password in the form');
    await again.getByText('More', { exact: true }).click();
    await again.getByLabel('Copies to take things back').fill('100');
    await show('9 change');
    await again.getByRole('button', { name: 'Save', exact: true }).click();
    await again.waitFor({ state: 'detached' });
    const { own } = await op('get_settings', { ref: '/Cloud' }) as { own: Record<string, unknown> };
    if (own.keep !== 100 || JSON.stringify(own).includes(PASSWORD)) throw new Error(JSON.stringify(own));
  });
  await step('it says nothing went wrong meanwhile', async () => {
    // What nobody should ever read in the log of the server.
    const bad = nbk.said.filter((line) => /missing|broken|panicked/.test(line));
    if (bad.length > 0) throw new Error(bad.join('\n'));
  });
  await step('SFTP works as well', async () => {
    await page.goto(new URL('/', link).href);
    await begin('SFTP');
    await field('Server').fill(`127.0.0.1:${SFTP}`);
    await field('Name').fill(USER);
    await field('Password').fill(PASSWORD);
    await field('Folder').fill('plans');
    await show('10 connect sftp');
    await connect();
    await ask.waitFor({ state: 'detached' });
    await row('spring.md').waitFor();
  });
  if (wrong.length > 0) throw new Error([...new Set(wrong)].join('\n'));
} finally {
  await browser.close();
  await stop(nbk.child);
  await stop(others.child);
  rmSync(folder, { recursive: true, force: true });
}
