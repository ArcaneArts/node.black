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
import { chromium, type Page } from 'playwright';
import { comeIn as acceptAs } from './come-in.ts';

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
  const open = async () => {
    const page = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
    page.setDefaultTimeout(60_000);
    page.on('console', (m) => m.type() === 'error' && !/40[01349]|422|net::ERR_/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
    page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
    return page;
  };
  const page = await open();
  const lee = await open();
  const step = async (name: string, does: () => Promise<unknown>, seen: Page = page) => {
    at = name;
    const start = Date.now();
    try {
      await does();
    } finally {
      steps += 1;
      if (SHOW) await (at === 'a mail is given to somebody, who is told' ? page : seen).screenshot({ path: join(SHOW, `${String(steps).padStart(2, '0')} ${name}.png`) }).catch(() => {});
    }
    console.log(` ok  ${name} (${Date.now() - start} ms)`);
  };
  /** An operation, the way the app would do it. */
  const op = (id: string, input: unknown, who: Page = page) => who.evaluate(async ([name, body]) => {
    const got = await fetch(`/v1/${name}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    const it = await got.json();
    if (!got.ok) throw new Error(`${name}: ${JSON.stringify(it)}`);
    return it;
  }, [id, input] as const);
  const row = (name: string, who: Page = page) => who.locator(`[role=row]:has(b:text-is("${name}"))`);
  const until = async (what: string, is: () => Promise<boolean>) => {
    for (const end = Date.now() + 60_000; !(await is());) {
      if (Date.now() > end) throw new Error(what);
      await page.waitForTimeout(100);
    }
  };
  const comeIn = async (who: Page, address: string, name: string) => {
    await who.goto(address);
    const first = who.getByRole('heading', { name: 'Make your organization' });
    await first.or(who.getByRole('heading', { name: `Welcome, ${name}` })).waitFor();
    if (await first.count()) {
      await who.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
      await who.getByRole('button', { name: 'Continue' }).click();
    }
    await acceptAs(who, name);
    await who.locator('.nb-shell').waitFor();
  };
  const paper = page.locator('.nb-write');
  const button = (name: string) => page.getByRole('button', { name, exact: true });

  await step('Sam comes in', () => comeIn(page, link, 'Sam'));
  const origin = new URL(link).origin;
  const ask = page.getByRole('dialog', { name: 'New inbox' });
  const field = (name: string) => ask.getByLabel(name, { exact: true });
  await step('a server at home has to be allowed first', async () => {
    post.tell(`${SAM} The roof`);
    post.tell(`${SAM} The crane`);
    await page.goto(`${origin}/apps/mail`);
    await button('Make an inbox').click();
    // There is no domain here, so this is the only way and chosen already.
    await field('Password').waitFor();
    await field('Address').fill(SAM);
    await field('Password').fill(PASSWORD);
    await ask.getByText('Type in the servers').click();
    for (const [name, port] of [['Incoming', imap], ['Outgoing', smtp]] as const) {
      await field(`${name} server`).fill('127.0.0.1');
      await field(`${name} port`).fill(port as string);
      await ask.getByRole('group', { name: `${name} protection` }).or(ask.getByRole('radiogroup', { name: `${name} protection` })).getByText('None').click();
    }
    await ask.getByRole('button', { name: 'Make the inbox', exact: true }).click();
    await ask.getByText('private network').waitFor();
  });
  await step('an inbox is connected, and its mail is there', async () => {
    await op('allow_servers', { servers: [`127.0.0.1:${imap}`, `127.0.0.1:${smtp}`] });
    await ask.getByRole('button', { name: 'Make the inbox', exact: true }).click();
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
  await step('an inbox is shared, and both see the same mail', async () => {
    const { items } = await op('find', { kind: 'inbox' }) as { items: { ref: string }[] };
    const inbox = items[0]?.ref ?? '';
    await op('add_avatar', { name: 'Lee' });
    const { code } = await op('invite', { user: 'lee' }) as { code: string };
    await comeIn(lee, `${origin}/invite/${code}`, 'Lee');
    await op('share', { ref: inbox, user: 'lee', level: 'write' });
    await lee.goto(`${origin}/apps/mail`);
    await row('The jetty', lee).waitFor();
  }, lee);
  await step('a mail is given to somebody, who is told', async () => {
    await page.goto(`${origin}/apps/mail`);
    await row('The jetty').click({ button: 'right' });
    await page.getByRole('menuitem', { name: /^Assign/ }).click();
    await page.getByRole('dialog', { name: 'Who answers this?' }).getByText('Lee').click();
    await row('The jetty', lee).getByText('for Lee').waitFor();
    await lee.locator('.nb-side').getByRole('link', { name: /Notices/ }).click();
    await lee.getByText('The jetty is yours to answer').waitFor();
  }, lee);
  await step('they talk about it, and nothing of that is sent', async () => {
    await lee.goto(`${origin}/apps/mail`);
    await row('The jetty', lee).click();
    await lee.locator('.nb-compose [contenteditable=true]').click();
    await lee.keyboard.type('Do we have planks for it?');
    await lee.keyboard.press('Enter');
    await row('The jetty').click();
    await page.locator('.nb-talk', { hasText: 'Do we have planks for it?' }).waitFor();
  });
  await step('what one does shows up at the other', async () => {
    await lee.getByRole('button', { name: 'Archive', exact: true }).first().click();
    await row('The jetty').waitFor({ state: 'detached' });
  });
  await step('a rule sorts what comes in', async () => {
    await page.goto(`${origin}/apps/mail/settings`);
    await button('Add rule').click();
    const rule = page.getByRole('dialog', { name: 'New rule' });
    await rule.getByLabel('Name', { exact: true }).fill('Bills');
    await rule.getByLabel('Subject has', { exact: true }).fill('invoice, bill');
    await rule.getByText('Star', { exact: true }).click();
    await rule.getByRole('button', { name: /^Give to/ }).click();
    await page.getByRole('option', { name: 'Lee' }).or(page.getByRole('dialog').last().getByText('Lee')).first().click();
    await rule.getByRole('button', { name: 'Save', exact: true }).click();
    await rule.waitFor({ state: 'detached' });
    post.tell(`${SAM} Invoice for the ropes`);
    post.tell(`${SAM} Only a greeting`);
    await page.goto(`${origin}/apps/mail`);
    await row('Invoice for the ropes').getByText('for Lee').waitFor();
    await row('Only a greeting').waitFor();
    if (await row('Only a greeting').getByText('for Lee').count()) throw new Error('the rule took a mail it is not about');
    const { items } = await op('find', { kind: 'inbox' }) as { items: { ref: string }[] };
    await until('it has no star', async () => {
      const found = await op('query', { ref: items[0]?.ref, query: { kind: 'message', limit: 100 } }) as { items: { fields: Record<string, unknown> }[] };
      return found.items.some((one) => one.fields.subject === 'Invoice for the ropes' && one.fields.starred === true);
    });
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
