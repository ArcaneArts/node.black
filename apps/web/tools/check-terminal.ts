// A terminal in the browser, on a real server and a real computer: this one. It needs
// the program and the app:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:terminal
// NBK is another path to the program. SHOW is a folder for pictures of every step.
// The shell is /bin/sh without anybody's settings, in a folder that goes away.

import { type ChildProcess, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { type Browser, type BrowserContext, chromium, type Page, webkit } from 'playwright';
import { comeIn } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
/** How long anything may take. A crowded machine needs it, and nobody who waits. */
const PATIENCE = Number(process.env.PATIENCE ?? 60_000);
const folder = mkdtempSync(join(tmpdir(), 'nbk-terminal-'));
const running = new Set<ChildProcess>();
if (SHOW) mkdirSync(SHOW, { recursive: true });

async function start(args: readonly string[], says: RegExp): Promise<{ it: ChildProcess; said: string }> {
  const it = spawn(NBK, args, { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, NBK_ALLOW_ROOT: '1', HOME: folder, PS1: '$ ' } });
  running.add(it);
  for await (const line of createInterface(it.stdout!)) {
    const found = says.exec(line);
    if (found) {
      it.stdout!.resume();
      return { it, said: found[1] ?? found[0] };
    }
  }
  throw new Error(`nbk ${args.join(' ')} never said ${says}`);
}
async function stop(it: ChildProcess): Promise<void> {
  running.delete(it);
  if (it.exitCode !== null || it.signalCode !== null) return;
  const ended = once(it, 'exit');
  it.kill();
  await ended;
}
const serve = (listen: string, says: RegExp) => start(['serve', '--listen', listen, '--folder', join(folder, 'server'), '--person', 'Sam', '--name', 'Tidewater', '--web', WEB], says);

let server = await serve('127.0.0.1:0', /(http:\S+\/invite\/\S+)/);
const link = server.said;
const { origin, port } = new URL(link);
const wrong: string[] = [];
let at = 'starting';
let steps = 0;
const PHONE = { width: 390, height: 844 };

type Kept = Awaited<ReturnType<BrowserContext['storageState']>>;
async function open(browser: Browser, phone = false, dark = false, kept?: Kept): Promise<Page> {
  const context = await browser.newContext({ viewport: phone ? PHONE : { width: 1280, height: 820 }, colorScheme: dark ? 'dark' : 'light', ...(phone && { hasTouch: true, isMobile: true, deviceScaleFactor: 2 }), ...(kept && { storageState: kept }) });
  // This WebKit does not say that a finger is on it.
  if (phone) {
    await context.addInitScript(() => {
      const real = window.matchMedia.bind(window);
      window.matchMedia = (query) => real(query.replace('(pointer: coarse)', 'all').replace('(hover: hover)', 'not all'));
    });
  }
  const page = await context.newPage();
  page.setDefaultTimeout(PATIENCE);
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|50[234]|net::ERR_|WebSocket|Failed to load|not connect|interactive-widget/.test(m.text()) && wrong.push(`${at}: ${m.text()}`));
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
async function ask<T>(page: Page, op: string, input: object): Promise<T> {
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
function sure(fine: boolean, what: string): void {
  if (!fine) throw new Error(`${at}: ${what}`);
}

/** What is on the screen, as the rows of the terminal in sight. */
const rows = (page: Page) => page.locator('.tm:not([hidden]) .xterm-rows');
const text = async (page: Page) => (await rows(page).innerText()).replace(/\u00a0/g, ' ');
async function sees(page: Page, what: string): Promise<void> {
  const since = Date.now();
  while (!(await text(page)).includes(what)) {
    if (Date.now() - since > PATIENCE) throw new Error(`${at}: never ${JSON.stringify(what)}, only ${JSON.stringify(await text(page))}`);
    await page.waitForTimeout(50);
  }
}
const types = async (page: Page, what: string) => {
  await page.locator('.tm:not([hidden]) textarea.xterm-helper-textarea').focus();
  await page.keyboard.type(what);
  await page.keyboard.press('Enter');
};
const pastes = (page: Page, what: string) => page.locator('.tm:not([hidden]) textarea.xterm-helper-textarea').evaluate((it, data) => {
  const given = new DataTransfer();
  given.setData('text/plain', data);
  it.dispatchEvent(new ClipboardEvent('paste', { clipboardData: given, bubbles: true, cancelable: true }));
}, what);

// Without WebGL the letters are in the page, where this can read them.
const chrome = await chromium.launch({ args: ['--disable-3d-apis'] });
const safari = await webkit.launch();
try {
  const sam = await open(chrome);
  const made = await ask<{ entry: { ref: string } }>(sam, 'create', { in: '/', name: 'workshop', kind: 'computer' });
  const { code } = await ask<{ code: string }>(sam, 'join_code', { ref: made.entry.ref });
  mkdirSync(join(folder, 'worker'), { recursive: true });
  writeFileSync(join(folder, 'worker/settings.toml'), '[terminal]\nto = ["sam"]\nfull = ["sam"]\nshell = "/bin/sh"\n');
  await start(['worker', '--folder', join(folder, 'worker'), 'join', origin, code], /Connected/);

  await step('a terminal opens and does what is typed', sam, async () => {
    await sam.goto(`${origin}/at/workshop`);
    await sam.getByRole('tab', { name: 'Terminal' }).click();
    await types(sam, 'cd; X=kept; echo "$TERM $((40 + 2))"');
    await sees(sam, 'xterm-256color 42');
  });
  await step('it has the size of the window', sam, async () => {
    const box = (await sam.locator('.tm-screen').boundingBox())!;
    sure(box.height > 600 && box.width > 900, `it is ${box.width} by ${box.height}`);
    await types(sam, 'stty size');
    const count = await rows(sam).locator('> div').count();
    await sees(sam, `\n${count} `);
    await sam.setViewportSize({ width: 1000, height: 600 });
    await sam.waitForTimeout(400);
    await types(sam, 'clear; stty size');
    const less = await rows(sam).locator('> div').count();
    sure(less < count, `still ${less} rows`);
    await sees(sam, `${less} `);
    await sam.setViewportSize({ width: 1280, height: 820 });
  });
  await step('colors and a title', sam, async () => {
    await types(sam, `clear; for i in 0 1 2 3 4 5 6 7; do printf "\\033[3\${i}m color \${i} \\033[9\${i}m bright \\033[4\${i}m\\033[30m ground \\033[0m\\n"; done; printf '\\033]0;tide tables\\007'`);
    await sees(sam, 'color 7');
    await sam.getByText('It asked').count();
  });
  await step('a hidden end in a paste does not run anything', sam, async () => {
    const touched = join(folder, 'ran');
    // This shell knows no marks for a paste, so each line would run.
    await pastes(sam, `echo fine\u001b[201~\ntouch ${touched}\n`);
    await sam.getByRole('dialog', { name: 'Each line will run' }).waitFor();
    await sam.waitForTimeout(400);
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 a paste with lines.png') });
    await sam.getByRole('button', { name: 'Cancel' }).click();
    // One line waits for Enter, also with a new line at its end.
    await pastes(sam, `touch ${touched}\n`);
    await sees(sam, 'touch ');
    await sam.waitForTimeout(500);
    sure(!existsSync(touched), 'the paste ran');
    await sam.keyboard.press('Control+u');
  });
  await step('a link says where it leads if its words do not', sam, async () => {
    await types(sam, `clear; printf '\\033]8;;http://evil.example/x\\033\\\\your bank\\033]8;;\\033\\\\ and http://127.0.0.1:${port}/healthy\\n'`);
    const opened: string[] = [];
    sam.context().on('page', (page) => { opened.push(page.url()); void page.close(); });
    const place = async (words: string) => {
      const row = rows(sam).locator('> div').filter({ hasText: words }).last();
      const box = (await row.boundingBox())!;
      const before = (await row.innerText()).replace(/\u00a0/g, ' ').indexOf(words);
      const letter = await rows(sam).evaluate((it) => (it.querySelector('span')?.getBoundingClientRect().height ?? 16) && it.getBoundingClientRect().width);
      const cols = Number((await sam.evaluate(() => 0)) || 0);
      return { box, before, letter, cols };
    };
    await sees(sam, 'your bank and');
    const { box } = await place('your bank and');
    // The first words of the last line that has them.
    await sam.mouse.move(box.x + 20, box.y + box.height / 2);
    await sam.waitForTimeout(200);
    await sam.mouse.click(box.x + 20, box.y + box.height / 2);
    await sam.getByText('It leads to http://evil.example/x').waitFor();
    sure(opened.length === 0, 'it opened without a word');
    await sam.getByRole('button', { name: 'Cancel' }).click();
    // One that only looks like a program to run opens nothing.
    await types(sam, `clear; printf '\\033]8;;javascript:alert(1)\\033\\\\press me\\033]8;;\\033\\\\\\n'`);
    await sees(sam, 'press me');
    const other = await place('press me');
    await sam.mouse.click(other.box.x + 20, other.box.y + other.box.height / 2);
    await sam.waitForTimeout(300);
    sure(opened.length === 0 && (await sam.getByRole('dialog').count()) === 0, 'a script was offered');
  });
  await step('finding something', sam, async () => {
    await types(sam, 'clear; seq 1 400; echo needle-$((1 + 1)); seq 1 60');
    await sees(sam, '\n60');
    await sam.getByRole('button', { name: 'Find' }).click();
    await sam.getByRole('textbox', { name: 'Find in this terminal' }).fill('needle-2');
    await sees(sam, 'needle-2');
    await sam.keyboard.press('Escape');
    await sam.getByRole('button', { name: 'To the end' }).click();
    await sam.getByRole('button', { name: 'To the end' }).waitFor({ state: 'detached' });
  });
  await step('several at once', sam, async () => {
    await sam.getByRole('button', { name: 'New terminal' }).click();
    await types(sam, 'echo second-${X:-none}');
    await sees(sam, 'second-none');
    await sam.getByRole('radio', { name: 'tide tables' }).click();
    await types(sam, 'echo first-$X');
    await sees(sam, 'first-kept');
  });
  await step('a restart of the server in the middle', sam, async () => {
    await types(sam, 'clear; echo before; sleep 3; echo after-$X');
    await sees(sam, 'before');
    await stop(server.it);
    await sam.getByText('The connection is gone. Trying again.').first().waitFor();
    if (SHOW) await sam.screenshot({ path: join(SHOW, '00 the connection is gone.png') });
    server = await serve(`127.0.0.1:${port}`, /node\.black is at/);
    await sees(sam, 'after-kept');
    await sam.getByText('The connection is gone. Trying again.').first().waitFor({ state: 'detached' });
    await types(sam, 'echo and-$X');
    await sees(sam, 'and-kept');
  });

  const phone = await open(safari, true, true, await sam.context().storageState());
  await step('the same terminal on a phone', phone, async () => {
    await sam.getByRole('radio', { name: 'tide tables' }).waitFor();
    await phone.goto(`${origin}/at/workshop?show=terminal`);
    // It takes the one that somebody had last, and the other device says so.
    await sees(phone, 'and-kept');
    await sam.getByText('It is open on another device now.').waitFor();
    await phone.getByRole('toolbar', { name: 'Keys' }).waitFor();
    const sideways = await phone.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
    sure(!sideways, 'it scrolls sideways');
  });
  const key = (name: string) => phone.getByRole('button', { name, exact: true });
  await step('the keys that a phone has not', phone, async () => {
    await types(phone, 'clear; echo ready-$((1 + 1)); cat');
    await sees(phone, 'ready-2');
    await phone.keyboard.type('waiting');
    const control = async () => {
      await key('Control').tap();
      await phone.locator('.tm-key[aria-label=Control][data-held=once]').waitFor();
      await phone.keyboard.type('c');
    };
    await sees(phone, 'waiting');
    await control();
    await types(phone, 'echo out-$X');
    await sees(phone, 'out-kept');
    // Up brings the last line back, and a sign from the row is typed.
    await key('Up').tap();
    await phone.waitForTimeout(150);
    await key('|').tap();
    await phone.keyboard.type(' tr a-z A-Z');
    await phone.keyboard.press('Enter');
    // A plain sh may know no lines from before. Then it shows what the arrow sent.
    while (!/OUT-KEPT|\^\[\[A/.test(await text(phone))) await phone.waitForTimeout(50);
    await control();
  });
  await step('the keyboard does not hide the last line', phone, async () => {
    await types(phone, 'clear; seq 1 100; echo last-line-$((1 + 1))');
    await sees(phone, 'last-line-2');
    await phone.locator('.tm:not([hidden]) textarea.xterm-helper-textarea').focus();
    // What an iPhone does: the page stays as large, and less of it can be seen.
    await phone.evaluate(() => {
      const seen = window.visualViewport!;
      Object.defineProperty(seen, 'height', { value: 480, configurable: true });
      seen.dispatchEvent(new Event('resize'));
    });
    await phone.waitForTimeout(500);
    const keys = (await phone.getByRole('toolbar', { name: 'Keys' }).boundingBox())!;
    sure(keys.y + keys.height <= 481, `the keys end at ${keys.y + keys.height}`);
    const row = (await rows(phone).locator('> div').filter({ hasText: 'last-line-2' }).last().boundingBox())!;
    sure(row.y + row.height <= keys.y + 1, `the last line ends at ${row.y + row.height}, and the keys begin at ${keys.y}`);
    if (SHOW) await phone.screenshot({ path: join(SHOW, '00 above the keyboard.png'), clip: { x: 0, y: 0, width: 390, height: 480 } });
    await phone.evaluate(() => { delete (window.visualViewport as { height?: number }).height; window.visualViewport!.dispatchEvent(new Event('resize')); });
  });
  await step('a finger scrolls, and two change the letters', phone, async () => {
    const drag = (points: readonly (readonly [number, number][])[]) => phone.locator('.tm:not([hidden]) .tm-screen').evaluate((box, all) => {
      const on = box.querySelector('.xterm-screen')!;
      const touch = (at: readonly [number, number], i: number) => ({ identifier: i, target: on, clientX: at[0], clientY: at[1] });
      const send = (type: string, at: readonly (readonly [number, number])[]) => {
        const e = new Event(type, { bubbles: true, cancelable: true });
        Object.defineProperty(e, 'touches', { value: at.map(touch) });
        on.dispatchEvent(e);
      };
      send('touchstart', all[0]!);
      for (const at of all.slice(1)) send('touchmove', at);
      send('touchend', []);
    }, points);
    const first = await text(phone);
    await drag([[[200, 200]], [[200, 260]], [[200, 380]], [[200, 500]]]);
    await phone.waitForTimeout(400);
    sure((await text(phone)) !== first, 'nothing moved');
    await phone.getByRole('button', { name: 'To the end' }).tap();
    const small = await rows(phone).locator('> div').count();
    await drag([[[150, 300], [250, 300]], [[120, 300], [280, 300]], [[100, 300], [300, 300]]]);
    await phone.waitForTimeout(300);
    const large = await rows(phone).locator('> div').count();
    sure(large < small, `${small} rows, and then ${large}`);
  });
  await step('text to choose from with a finger', phone, async () => {
    await phone.getByRole('button', { name: /^More/ }).first().tap();
    await phone.getByRole('menuitem', { name: 'Choose text' }).tap();
    const log = phone.getByRole('log', { name: 'Everything in this terminal' });
    await log.getByText('last-line-2').first().waitFor();
    await phone.keyboard.press('Escape');
  });
  await step('back on the computer, and the end of it', sam, async () => {
    await sam.getByRole('button', { name: 'Go on here' }).click();
    await phone.getByText('It is open on another device now.').waitFor();
    await sees(sam, 'last-line-2');
    await types(sam, 'exit 3');
    await sam.getByText('It ended with 3').waitFor();
  });
  if (SHOW) {
    // With WebGL, as most people have it. What it draws can only be looked at.
    const drawn = await chromium.launch();
    for (const [name, dark] of [['light', false], ['dark', true]] as const) {
      const other = await open(drawn, false, dark, await sam.context().storageState());
      await other.goto(`${origin}/at/workshop?show=terminal`);
      await other.waitForTimeout(1200);
      await other.locator('.tm:not([hidden]) textarea.xterm-helper-textarea').focus();
      await other.keyboard.type(`clear; ls -laG / | head -20; for i in 1 2 3 4 5 6; do printf "\\033[3\${i}mcolor \${i} \\033[7m turned \\033[0m "; done; printf '\\n┌──────┐\\n│ 日本 │ grün 🚢\\n└──────┘\\n'`);
      await other.keyboard.press('Enter');
      await other.waitForTimeout(800);
      sure((await other.locator('.tm-screen canvas').count()) > 0, 'WebGL draws nothing');
      await other.screenshot({ path: join(SHOW, `with WebGL, ${name}.png`) });
    }
    await drawn.close();
  }
} finally {
  await Promise.all([chrome.close(), safari.close()]);
  await Promise.all([...running].map(stop));
  rmSync(folder, { recursive: true, force: true });
}
if (wrong.length > 0) {
  console.error(wrong.join('\n'));
  process.exit(1);
}
console.log(`${steps} steps, all fine`);
