// Uses the Mail app on a real server, with a real mail server beside it on this
// computer. Nothing can leave through that one. It needs both programs:
//   cargo build -p nbk-cli && cargo build -p nbk-mail-testserver --example serve
//   pnpm --dir apps/web check:server-mail
// NBK and POST are other paths to them, and SHOW keeps pictures of every step.

import { type ChildProcess, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const built = (name: string) => fileURLToPath(new URL(`../../../target/debug/${name}`, import.meta.url));
const NBK = process.env.NBK ?? built('nbk');
const POST = process.env.POST ?? built('examples/serve');
const { SHOW } = process.env;
const SAM = 'sam@tidewater.example';
const DANA = 'dana@tidewater.example';
const PASSWORD = 'one two buckle';

/** A program, and what it says. */
function run(path: string, args: string[]): { child: ChildProcess; says: (what: RegExp) => Promise<string>; tell: (line: string) => void } {
  const child = spawn(path, args, { stdio: ['pipe', 'pipe', 'inherit'] });
  const said: string[] = [];
  let heard = () => {};
  createInterface({ input: child.stdout as NodeJS.ReadableStream }).on('line', (line) => { said.push(line); heard(); });
  return {
    child,
    tell: (line) => { child.stdin?.write(`${line}\n`); },
    async says(what) {
      const until = Date.now() + 60_000;
      for (;;) {
        const found = said.findIndex((line) => what.test(line));
        if (found >= 0) return said.splice(found, 1)[0] as string;
        if (Date.now() > until) throw new Error(`${path} never said ${what}`);
        await Promise.race([new Promise<void>((done) => { heard = done; }), new Promise((done) => setTimeout(done, 500))]);
      }
    },
  };
}
async function stop(child: ChildProcess): Promise<void> {
  if (child.exitCode !== null || child.signalCode !== null) return;
  child.kill('SIGKILL');
  await once(child, 'exit');
}

const folder = mkdtempSync(join(tmpdir(), 'nbk-mail-'));
// It keeps its mail, as a real one does when it is started again.
const letters = mkdtempSync(join(tmpdir(), 'nbk-post-'));
let post = run(POST, [letters, SAM, DANA]);
const nbk = run(NBK, ['serve', '--listen', '127.0.0.1:0', '--folder', folder, '--person', 'Sam', '--web', fileURLToPath(new URL('../dist', import.meta.url))]);
const browser = await chromium.launch();
const wrong: string[] = [];
let steps = 0;
let at = 'starting';

try {
  const [, imap, smtp] = /^imap (\d+) smtp (\d+)$/.exec(await post.says(/^imap/)) ?? [];
  const link = /http:\S+\/invite\/\S+/.exec(await nbk.says(/\/invite\//))?.[0] ?? '';
  const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
  page.setDefaultTimeout(60_000);
  page.on('console', (m) => m.type() === 'error' && !/40[01349]|422|net::ERR_/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
  const step = async (name: string, does: () => Promise<unknown>) => {
    at = name;
    const start = Date.now();
    try {
      await does();
    } finally {
      steps += 1;
      if (SHOW) await page.screenshot({ path: join(SHOW, `${String(steps).padStart(2, '0')} ${name}.png`) }).catch(() => {});
    }
    console.log(` ok  ${name} (${Date.now() - start} ms)`);
  };
  /** An operation, the way the app would do it. */
  const op = (id: string, input: unknown) => page.evaluate(async ([name, body]) => {
    const got = await fetch(`/v1/${name}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const it = await got.json();
    if (!got.ok) throw new Error(`${name}: ${JSON.stringify(it)}`);
    return it;
  }, [id, input] as const);
  const row = (name: string) => page.locator(`[role=row]:has(b:text-is("${name}"))`);
  const paper = page.locator('.nb-write');
  const button = (name: string) => page.getByRole('button', { name, exact: true });

  await step('Sam comes in', async () => {
    await page.goto(link);
    await page.getByRole('heading', { name: 'Welcome, Sam' }).waitFor();
    const other = page.getByRole('button', { name: 'Use a password instead' });
    if (await other.count()) await other.click();
    await page.locator('input[type=password]').fill('ropes and tide tables');
    await button('Start').click();
    await page.locator('.nb-shell').waitFor();
  });
  const origin = new URL(link).origin;
  const ask = page.getByRole('dialog', { name: 'Connect an inbox' });
  const field = (name: string) => ask.getByLabel(name, { exact: true });
  await step('a server at home has to be allowed first', async () => {
    post.tell(`${SAM} The roof`);
    post.tell(`${SAM} The crane`);
    await page.goto(`${origin}/apps/mail`);
    await button('Connect an inbox').click();
    await field('Address').fill(SAM);
    await field('Password').fill(PASSWORD);
    await ask.getByText('Type in the servers').click();
    for (const [name, port] of [['Incoming', imap], ['Outgoing', smtp]] as const) {
      await field(`${name} server`).fill('127.0.0.1');
      await field(`${name} port`).fill(port as string);
      await ask.getByRole('group', { name: `${name} protection` }).or(ask.getByRole('radiogroup', { name: `${name} protection` })).getByText('None').click();
    }
    await ask.getByRole('button', { name: 'Connect', exact: true }).click();
    await ask.getByText('private network').waitFor();
  });
  await step('an inbox is connected, and its mail is there', async () => {
    await op('allow_servers', { servers: [`127.0.0.1:${imap}`, `127.0.0.1:${smtp}`] });
    await ask.getByRole('button', { name: 'Connect', exact: true }).click();
    await ask.waitFor({ state: 'detached' });
    await row('The roof').waitFor();
    await row('The crane').waitFor();
  });
  await step('new mail shows up by itself', async () => {
    post.tell(`${SAM} The jetty`);
    await row('The jetty').waitFor();
  });
  await step('a mail is read and answered', async () => {
    await row('The roof').click();
    await page.getByRole('heading', { name: 'The roof', exact: true }).first().waitFor();
    await button('Reply').last().click();
    await paper.waitFor();
    await page.keyboard.type('Tomorrow at ten.');
    await paper.getByRole('button', { name: 'Send', exact: true }).click();
    await paper.waitFor({ state: 'detached' });
    await post.says(new RegExp(`^sent to ${DANA}: Re: The roof$`));
  });
  await step('a mail becomes a task', async () => {
    await op('create', { in: '/', name: 'to do', kind: 'table', input: { template: 'tasks' } });
    await page.goto(`${origin}/apps/mail`);
    await row('The crane').click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Make a task' }).click();
    const dialog = page.getByRole('dialog', { name: 'Make a task' });
    await dialog.getByRole('button', { name: 'Make the task' }).click();
    await dialog.waitFor({ state: 'detached' });
    const { items } = await op('query', { ref: '/to do', query: { kind: 'row', limit: 100 } }) as { items: { id: string; fields: Record<string, unknown> }[] };
    const task = items.find((one) => JSON.stringify(one.fields).includes('The crane'));
    if (!task) throw new Error(`there is no such task: ${JSON.stringify(items)}`);
  });
  await step('a mail becomes an event', async () => {
    await op('create', { in: '/', name: 'plans', kind: 'calendar' });
    await page.goto(`${origin}/apps/mail`);
    await row('The jetty').click({ button: 'right' });
    await page.getByRole('menuitem', { name: 'Make an event' }).click();
    const dialog = page.getByRole('dialog', { name: 'Make an event' });
    await dialog.getByRole('button', { name: 'Make the event' }).click();
    await dialog.waitFor({ state: 'detached' });
    const { items } = await op('query', { ref: '/plans', query: { kind: 'event', limit: 100 } }) as { items: { fields: Record<string, unknown> }[] };
    if (!items.some((one) => JSON.stringify(one.fields).includes('The jetty'))) throw new Error(`there is no such event: ${JSON.stringify(items)}`);
  });
  await step('without the mail server it says so, and everything else goes on', async () => {
    await stop(post.child);
    await page.getByText('127.0.0.1 is not answering').waitFor();
    await row('The crane').click();
    await page.getByRole('heading', { name: 'The crane', exact: true }).first().waitFor();
  });
  await step('when it is back, so is the mail', async () => {
    post = run(POST, [letters, imap as string, smtp as string]);
    await post.says(/^imap/);
    post.tell(`${SAM} Back again`);
    await row('Back again').waitFor();
    await page.getByText('127.0.0.1 is not answering').waitFor({ state: 'detached' });
  });
} catch (e) {
  wrong.push(`${at}: ${e instanceof Error ? e.message.split('\n').slice(0, 5).join('\n     ') : String(e)}`);
} finally {
  await browser.close();
  await stop(nbk.child);
  await stop(post.child);
  for (const one of [folder, letters]) rmSync(one, { recursive: true, force: true, maxRetries: 5 });
}
if (wrong.length > 0) {
  console.error(`FAIL ${[...new Set(wrong)].join('\nFAIL ')}`);
  process.exitCode = 1;
}
