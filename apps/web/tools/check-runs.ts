// Workflows of a repository on a real server, on a real computer: this one. It needs the
// program and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:runs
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
const folder = mkdtempSync(join(tmpdir(), 'nbk-runs-'));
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
  page.setDefaultTimeout(Number(process.env.PATIENCE ?? 180_000));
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

const CI = `name: CI
on: { push: { branches: [main, 'fix/*'] }, pull_request: }
jobs:
  build:
    runs-on: self-hosted
    steps:
      - uses: actions/checkout@v4
      - name: Say hello
        run: |
          echo "hello from \${GITHUB_REF_NAME}"
          for i in 1 2 3 4 5 6; do echo "line $i"; sleep 0.5; done
          echo "token [\${{ secrets.NPM_TOKEN }}]"
      - name: Look at the README
        run: |
          if ! grep -q harbor README.md; then
            echo "::error file=README.md,line=1,title=It says nothing about the harbor::Add a line"
            exit 1
          fi
          echo '## All is well' >> "$GITHUB_STEP_SUMMARY"
  after:
    needs: build
    runs-on: self-hosted
    strategy: { matrix: { tide: [high, low] } }
    steps: [{ run: 'echo at \${{ matrix.tide }} tide' }]
`;
const BY_HAND = `name: Deploy
on:
  workflow_dispatch:
    inputs:
      where: { description: Where to, type: choice, options: [harbor, jetty], default: jetty }
      dry: { description: Only try it, type: boolean, default: true }
jobs: { go: { runs-on: self-hosted, steps: [{ run: 'echo to \${{ inputs.where }}, dry \${{ inputs.dry }}' }] } }
`;
const BROKEN = 'name: Release\non: push\njobs:\n  ship:\n    runs-on: ubuntu-latest\n    container: { image: alpine, options: --privileged }\n    steps: [{ run: ship }]\n';

const chrome = await chromium.launch();
// Only for pictures.
const safari = SHOW ? await webkit.launch() : undefined;
try {
  const sam = await open(chrome);
  let ref = '';
  const push = (branch: string, files: Record<string, string>) => ask(sam, 'call', { ref, action: 'write_files', input: { branch, files: Object.entries(files).map(([path, text]) => ({ path, text })) } });
  const row = (name: string | RegExp) => sam.getByRole('row').or(sam.getByRole('listitem')).filter({ hasText: name }).first();
  /** Waits until a step has printed exactly this line. */
  const prints = (line: string) => sam.waitForFunction((wanted) => [...document.querySelectorAll('[role=log]')].some((one) => (one.textContent ?? '').split('\n').includes(wanted)), line);
  await step('a computer joins', sam, async () => {
    const made = await ask<{ entry: { ref: string } }>(sam, 'create', { in: '/', name: 'workshop', kind: 'computer' });
    const { code } = await ask<{ code: string }>(sam, 'join_code', { ref: made.entry.ref });
    await start(['worker', '--folder', join(folder, 'worker'), 'join', origin, code], /Connected/);
  });
  await step('nothing runs before somebody turns it on', sam, async () => {
    const made = await ask<{ entry: { ref: string } }>(sam, 'create', { in: '/', name: 'boat', kind: 'repository', input: { readme: true } });
    ref = made.entry.ref;
    await push('main', { '.github/workflows/ci.yml': CI, '.github/workflows/deploy.yml': BY_HAND, '.node.black/workflows/release.yml': BROKEN });
    await sam.goto(`${origin}/at/boat?show=runs`);
    await sam.getByText(/^Workflows do not run here/).waitFor();
    await sam.getByText('Cannot run').waitFor();
    await sam.getByText('Release', { exact: true }).click();
    await sam.getByText(/a container cannot have --privileged here/).waitFor();
  });
  await step('it is turned on', sam, async () => {
    await sam.getByRole('button', { name: 'Turn on' }).click();
    await sam.getByRole('dialog').getByText('Run workflows').waitFor();
    await sam.waitForTimeout(500);
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 how they run.png') });
    await sam.getByRole('button', { name: 'Save' }).click();
    await sam.getByText('Nothing ran yet').waitFor();
    await sam.getByText('Release cannot run.').waitFor();
  });
  await step('a push starts a run', sam, async () => {
    await push('main', { 'a.txt': 'one' });
    await row(/Change a\.txt.*CI/s).waitFor();
    if (SHOW) await sam.screenshot({ path: join(SHOW, '04 the runs.png') });
    // Two workflows wait for a push, and the other one cannot run.
    await sam.locator('[role=row]').filter({ hasText: /CI/ }).first().getByText('Change a.txt').click();
    await heading(sam, 'Change a.txt');
  });
  await step('what a step prints comes while it runs', sam, async () => {
    const log = sam.getByRole('log', { name: 'What Say hello printed' });
    await log.getByText('hello from main').waitFor();
    if (await log.getByText('line 6').count()) throw new Error('all of it came in one piece');
    await sam.getByText(/CI is running since/).waitFor();
  });
  await step('a failure says where', sam, async () => {
    await sam.getByText(/CI failed after/).waitFor();
    await sam.getByText('It says nothing about the harbor').first().waitFor();
    await sam.getByText('README.md, line 1').waitFor();
    await sam.getByText('Build did not pass.').or(sam.getByText('build did not pass.')).first().waitFor();
    await sam.getByText(/NPM_TOKEN was empty here/).waitFor();
  });
  await step('a secret is set, and never shown', sam, async () => {
    await sam.goto(`${origin}/at/boat?show=runs&part=setup`);
    await sam.getByRole('button', { name: 'Add', exact: true }).first().click();
    await sam.getByRole('textbox', { name: 'Name' }).fill('npm_token');
    await sam.getByLabel('Value').fill('sesame-open');
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 a secret.png') });
    await sam.getByRole('button', { name: 'Save' }).click();
    await sam.getByText('NPM_TOKEN', { exact: true }).waitFor();
    await sam.getByText('For main').waitFor();
    if ((await sam.locator('body').innerText()).includes('sesame')) throw new Error('it is on the page');
  });
  await step('it passes, with everything after it', sam, async () => {
    await push('main', { 'README.md': '# The harbor\n' });
    await sam.goto(`${origin}/at/boat?show=runs`);
    await sam.locator('[role=row]').filter({ hasText: /Change README.*CI/s }).first().getByText('Change README.md').click();
    await sam.getByText(/CI passed after/).waitFor();
    await sam.getByText('All is well').waitFor();
    await sam.getByText('after (low)').first().click();
    await sam.getByText('Run echo at low tide').click();
    await prints('at low tide');
    await sam.getByRole('listitem').filter({ hasText: 'build' }).first().click();
    await sam.getByText('Say hello').click();
    await prints('token [***]');
  });
  await step('one is run by hand', sam, async () => {
    await sam.goto(`${origin}/at/boat?show=runs`);
    await sam.getByRole('button', { name: 'Run one' }).click();
    await sam.getByText('harbor', { exact: true }).click();
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 by hand.png') });
    await sam.getByRole('button', { name: 'Run', exact: true }).click();
    await sam.getByText(/Deploy passed after/).waitFor();
    await sam.getByText('Run echo to').click();
    await prints('to harbor, dry true');
  });
  await step('a pull request waits for its checks', sam, async () => {
    await ask(sam, 'call', { ref, action: 'add_rule', input: { branches: 'main', through_pull: true, checks: ['build'] } });
    await ask(sam, 'call', { ref, action: 'make_branch', input: { name: 'fix/tide' } });
    await push('fix/tide', { 'README.md': '# The jetty\n' });
    const { reply } = await ask<{ reply: { id: string } }>(sam, 'call', { ref, action: 'open_pull', input: { title: 'Move to the jetty', from: 'fix/tide', into: 'main' } });
    await sam.goto(`${origin}/at/boat?on=pull/${reply.id}`);
    await sam.getByText('Before it goes in').waitFor();
    await sam.getByText(/Build failed/).first().waitFor();
    await sam.getByRole('link', { name: /build/ }).first().click();
    await sam.getByText('It says nothing about the harbor').first().waitFor();
  });
  const kept = await sam.context().storageState();
  const failed = sam.url();
  if (safari) {
    for (const [name, dark, phone] of [['phone', false, true], ['phone, dark', true, true], ['dark', true, false]] as const) {
      const it = await open(safari, dark, phone, kept);
      for (const [what, to] of [['runs', `${origin}/at/boat?show=runs`], ['a run', failed], ['set up', `${origin}/at/boat?show=runs&part=setup`]] as const) {
        await step(`${what}, ${name}`, it, async () => {
          await it.goto(to);
          await it.getByText(what === 'a run' ? 'What it says about the code' : what === 'runs' ? 'Run one' : 'Secrets').first().waitFor();
          await it.waitForTimeout(700);
        });
      }
    }
  }
  if (wrong.length > 0) throw new Error(wrong.join('\n'));
  console.log(`${steps} steps are fine`);
} catch (e) {
  if (SHOW) for (const one of chrome.contexts()) for (const it of one.pages()) await it.screenshot({ path: join(SHOW, 'broken.png') }).catch(() => {});
  console.error(`${at}:`, e);
  process.exitCode = 1;
} finally {
  await chrome.close();
  await safari?.close();
  for (const it of running.reverse()) {
    it.kill('SIGTERM');
    await Promise.race([once(it, 'exit'), new Promise((done) => { setTimeout(done, 10_000).unref(); })]);
  }
  rmSync(folder, { recursive: true, force: true });
}
