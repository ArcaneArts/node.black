// Computers and jobs on a real server, with a real computer: this one. It needs the
// program and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:computers
// NBK is another path to the program. SHOW is a folder for pictures of every step,
// on a desktop and a phone, light and dark.

import { type ChildProcess, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { type Browser, type BrowserContext, chromium, type Page, webkit } from 'playwright';
import { comeIn } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
const folder = mkdtempSync(join(tmpdir(), 'nbk-computers-'));
const running: ChildProcess[] = [];
if (SHOW) mkdirSync(SHOW, { recursive: true });

/** Starts the program, and gives it back once it says something. */
async function start(args: readonly string[], says: RegExp): Promise<string> {
  const it = spawn(NBK, args, { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, NBK_ALLOW_ROOT: '1' } });
  running.push(it);
  for await (const line of createInterface(it.stdout)) {
    const found = says.exec(line);
    if (found) {
      // Whatever it says later has to go somewhere, or it would wait forever.
      it.stdout.resume();
      return found[1] ?? found[0];
    }
  }
  throw new Error(`nbk ${args.join(' ')} never said ${says}`);
}

const link = await start(['serve', '--listen', '127.0.0.1:0', '--folder', join(folder, 'server'), '--person', 'Sam', '--name', 'Tidewater', '--web', WEB], /(http:\S+\/invite\/\S+)/);
const { origin } = new URL(link);
const wrong: string[] = [];
let at = 'starting';
let steps = 0;
let page = '';
const PHONE = { width: 390, height: 844 };
const DESKTOP = { width: 1280, height: 820 };

type Kept = Awaited<ReturnType<BrowserContext['storageState']>>;

/** Another browser. With what an earlier one kept, it is signed in like that one. */
async function open(browser: Browser, dark = false, phone = false, kept?: Kept): Promise<Page> {
  const context = await browser.newContext({ viewport: phone ? PHONE : DESKTOP, colorScheme: dark ? 'dark' : 'light', ...(phone && { hasTouch: true }), ...(kept && { storageState: kept }) });
  const page = await context.newPage();
  // It really writes to the disk. A crowded one takes seconds to rename a file.
  page.setDefaultTimeout(180_000);
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_|WebSocket/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
  page.on('pageerror', (e) => wrong.push(`${at}: ${e.message}`));
  await page.goto(kept ? `${origin}/` : link);
  if (!kept) {
    await page.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
    await page.getByRole('textbox', { name: 'What are you called?' }).fill('Sam');
    await page.getByRole('button', { name: 'Continue' }).click();
    await comeIn(page, 'Sam');
  }
  await page.getByRole('treegrid').or(page.getByText(/^Nothing in/)).first().waitFor();
  return page;
}

/** Asks the server as whoever is signed in there. */
async function ask<T = Record<string, unknown>>(page: Page, op: string, input: object): Promise<T> {
  return page.evaluate(async ([to, body]) => {
    const answer = await fetch(`/v1/${to}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body });
    if (!answer.ok) throw new Error(`${to}: ${await answer.text()}`);
    return answer.json();
  }, [op, JSON.stringify(input)] as const);
}

async function step(name: string, page: Page, does: () => Promise<unknown>): Promise<void> {
  at = name;
  const began = Date.now();
  try {
    await does();
  } finally {
    steps += 1;
    if (SHOW) await page.screenshot({ path: join(SHOW, `${String(steps).padStart(2, '0')} ${name}.png`) }).catch(() => {});
  }
  console.log(` ok  ${name} (${Date.now() - began} ms)`);
}
const heading = (page: Page, name: string) => page.getByRole('heading', { name, level: 1 }).first().waitFor();

const chrome = await chromium.launch();
// Only for pictures.
const safari = SHOW ? await webkit.launch() : undefined;
try {
  const sam = await open(chrome);
  await step('a computer is added', sam, async () => {
    await sam.getByRole('button', { name: 'Add', exact: true }).click();
    await sam.getByRole('menuitem', { name: 'Computer', exact: true }).click();
    await sam.getByRole('textbox', { name: 'Name' }).fill('workshop');
    await sam.keyboard.press('Enter');
    // Beside the list, once the server has it. Before that there is nothing to open.
    await sam.getByText('Nothing joined yet').waitFor();
    await sam.locator('[role=row]:has(b:text-is("workshop"))').dblclick();
    await sam.getByText('No computer here yet').waitFor();
  });
  let typed = '';
  await step('a code lets it in', sam, async () => {
    await sam.getByRole('button', { name: 'Make a code' }).click();
    typed = (await sam.locator('.nb-copy code').innerText()).trim();
    if (!typed.startsWith(`nbk worker join ${origin} `)) throw new Error(`it says ${typed}`);
  });
  await step('it is there as soon as it has joined', sam, async () => {
    await start(['worker', '--folder', join(folder, 'worker'), 'join', origin, typed.split(' ').at(-1) ?? ''], /Connected/);
    await sam.getByText('Connected', { exact: true }).waitFor();
    await sam.getByText('Everybody with Write').first().waitFor();
  });
  await step('tags are changed', sam, async () => {
    await sam.keyboard.press('ControlOrMeta+K').catch(() => {});
    await sam.keyboard.press('Escape');
    await sam.getByRole('main').getByRole('button', { name: /^More/ }).first().click();
    await sam.getByRole('menuitem', { name: 'Change tags' }).click();
    await sam.getByRole('textbox', { name: 'Tags' }).fill('Bench, office');
    await sam.getByRole('button', { name: 'Save' }).click();
    await sam.getByText('bench', { exact: true }).waitFor();
  });
  const script = 'printf "\\033[32mbegun\\033[0m\\n"; for i in 1 2 3 4 5 6 7 8; do echo "line $i"; sleep 0.4; done; printf "\\033[1;31mred\\033[0m \\033]0;title\\007done\\n"';
  await step('a job is started, and what it prints comes at once', sam, async () => {
    await sam.getByRole('button', { name: 'Run something' }).click();
    await sam.getByRole('textbox', { name: 'What to run' }).fill(script);
    await sam.getByText('On the computer itself').click();
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 what to run.png') });
    await sam.getByRole('button', { name: 'Run it' }).click();
    const log = sam.getByRole('log', { name: 'What it printed' });
    await log.getByText('line 2').waitFor();
    if (await log.getByText('done').count()) throw new Error('all of it came in one piece');
    await sam.getByText(/^Running, /).waitFor();
  });
  await step('it ends, with its colors and nothing else', sam, async () => {
    const log = sam.getByRole('log', { name: 'What it printed' });
    await log.getByText('red', { exact: true }).waitFor();
    await sam.getByText(/^Done, /).waitFor();
    const text = await log.innerText();
    if (/\u001b|title/.test(text) || !text.trimEnd().endsWith('red done')) throw new Error(`it shows ${JSON.stringify(text)}`);
    await sam.getByRole('button', { name: 'Run again' }).waitFor();
  });
  await step('one that never ends is stopped', sam, async () => {
    const top = await ask<{ id: string }>(sam, 'start_job', { ref: '/workshop', run: 'echo waiting; sleep 600', title: 'Wait for the tide' });
    await sam.goto(`${origin}/apps/computers/job/${top.id}`);
    await sam.getByText('waiting', { exact: true }).waitFor();
    await sam.getByRole('button', { name: 'Stop' }).click();
    await sam.getByText('Sam stopped it.').waitFor();
  });
  await step('one that fails says why, and each try is there', sam, async () => {
    const it = await ask<{ id: string }>(sam, 'start_job', { ref: '/workshop', run: 'echo "try it"; exit 3', tries: 3, wait: 0, title: 'Tide tables' });
    await sam.goto(`${origin}/apps/computers/job/${it.id}`);
    await sam.getByText('It failed.').waitFor();
    await sam.getByText('It ended with 3.').waitFor();
    await sam.getByText('Try 1', { exact: true }).click();
    await sam.getByRole('log', { name: 'What it printed' }).getByText('try it').waitFor();
  });
  await ask(sam, 'start_job', { ref: `/avatars/sam`, run: 'true', tags: ['gpu'], title: 'Train the lighthouse to tell a very long story about every boat that ever came into the harbor, in all weathers, and back again' });
  await step('all jobs are in a list', sam, async () => {
    await sam.goto(`${origin}/apps/computers/jobs`);
    await sam.locator('[role=row]:has(b:text-is("Tide tables"))').first().waitFor();
    await sam.locator('[role=row]').filter({ hasText: 'Waiting' }).first().waitFor();
  });
  await step('and the computers in another', sam, async () => {
    await sam.getByRole('tab', { name: 'Computers' }).click();
    await sam.locator('[role=row]:has(b:text-is("workshop"))').filter({ hasText: 'Connected' }).waitFor();
  });
  await step('the page says when it is gone', sam, async () => {
    await sam.locator('[role=row]:has(b:text-is("workshop"))').dblclick();
    await heading(sam, 'workshop');
    page = new URL(sam.url()).pathname;
    running.at(-1)?.kill('SIGKILL');
    await sam.getByText('It is not connected.').waitFor();
  });
  if (safari) {
    // The same pages in the other looks. Safari is what iPhones use.
    const jobs = await ask<{ items: { id: string; title: string }[] }>(sam, 'jobs', {});
    const story = jobs.items.find((one) => one.title.startsWith('Train'))?.id;
    const tide = jobs.items.find((one) => one.title === 'Tide tables')?.id;
    for (const [name, browser, dark, phone] of [['dark', chrome, true, false], ['phone', safari, false, true], ['phone dark', safari, true, true]] as const) {
      const other = await open(browser, dark, phone, await sam.context().storageState());
      for (const [what, where] of [['computer', page], ['jobs', '/apps/computers/jobs'], ['computers', '/apps/computers'], ['failed', `/apps/computers/job/${tide}`], ['waiting', `/apps/computers/job/${story}`]] as const) {
        await other.goto(`${origin}${where}`);
        await other.waitForTimeout(1500);
        await other.screenshot({ path: join(SHOW ?? '', `${name}, ${what}.png`) });
      }
      const sideways = await other.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
      if (sideways) wrong.push(`${name}: it scrolls sideways`);
    }
  }
} finally {
  await Promise.all([chrome.close(), safari?.close()]);
  for (const one of running) {
    if (one.exitCode === null && one.signalCode === null) {
      const ended = once(one, 'exit');
      one.kill();
      await ended;
    }
  }
  rmSync(folder, { recursive: true, force: true });
}
if (wrong.length > 0) {
  console.error(wrong.join('\n'));
  process.exit(1);
}
console.log(`${steps} steps, all fine`);
