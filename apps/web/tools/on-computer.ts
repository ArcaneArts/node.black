// A real server and a real computer for the checks in the browser: this one. NBK is
// another path to the program, SHOW a folder for pictures of every step, and PATIENCE
// how many milliseconds anything may take. The shell of the computer has nobody's
// settings, and its home is a folder that goes away.

import { type ChildProcess, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import type { Browser, BrowserContext, Page } from 'playwright';
import { comeIn } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
export const { SHOW } = process.env;
/** How long anything may take. A crowded machine needs it, and nobody who waits. */
export const PATIENCE = Number(process.env.PATIENCE ?? 60_000);
export const folder = mkdtempSync(join(tmpdir(), 'nbk-computer-'));
const running = new Set<ChildProcess>();
if (SHOW) mkdirSync(SHOW, { recursive: true });

export async function start(args: readonly string[], says: RegExp): Promise<{ it: ChildProcess; said: string }> {
  const it = spawn(NBK, args, { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, NBK_ALLOW_ROOT: '1', NBK_SCREEN_STAND_IN: '1', HOME: folder, PS1: '$ ' } });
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
export async function stop(it: ChildProcess): Promise<void> {
  running.delete(it);
  if (it.exitCode !== null || it.signalCode !== null) return;
  const ended = once(it, 'exit');
  it.kill();
  await ended;
}
export const serve = (listen: string, says: RegExp) => start(['serve', '--listen', listen, '--folder', join(folder, 'server'), '--person', 'Sam', '--name', 'Tidewater', '--web', WEB], says);

export const server = await serve('127.0.0.1:0', /(http:\S+\/invite\/\S+)/);
const link = server.said;
export const { origin, port } = new URL(link);
export const wrong: string[] = [];
export let at = 'starting';
export let steps = 0;
const PHONE = { width: 390, height: 844 };

type Kept = Awaited<ReturnType<BrowserContext['storageState']>>;
export async function open(browser: Browser, phone = false, dark = false, kept?: Kept): Promise<Page> {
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
export async function ask<T>(page: Page, op: string, input: object): Promise<T> {
  return page.evaluate(async ([to, body]) => {
    const answer = await fetch(`/v1/${to}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body });
    if (!answer.ok) throw new Error(`${to}: ${await answer.text()}`);
    return answer.json();
  }, [op, JSON.stringify(input)] as const);
}
export async function step(name: string, page: Page, does: () => Promise<unknown>): Promise<void> {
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
export function sure(fine: boolean, what: string): void {
  if (!fine) throw new Error(`${at}: ${what}`);
}

/** Adds a computer called workshop, which is this one, with these settings. */
export async function joins(page: Page, settings: string): Promise<{ ref: string; it: ChildProcess }> {
  const made = await ask<{ entry: { ref: string } }>(page, 'create', { in: '/', name: 'workshop', kind: 'computer' });
  const { code } = await ask<{ code: string }>(page, 'join_code', { ref: made.entry.ref });
  mkdirSync(join(folder, 'worker'), { recursive: true });
  writeFileSync(join(folder, 'worker/settings.toml'), settings);
  const { it } = await start(['worker', '--folder', join(folder, 'worker'), 'join', origin, code], /Connected/);
  return { ref: made.entry.ref, it };
}

/** Ends everything, and says how it went. */
export async function end(browsers: readonly Browser[]): Promise<void> {
  await Promise.all(browsers.map((one) => one.close()));
  await Promise.all([...running].map(stop));
  rmSync(folder, { recursive: true, force: true });
}
export function finish(): void {
  if (wrong.length > 0) {
    console.error(wrong.join('\n'));
    process.exit(1);
  }
  console.log(`${steps} steps, all fine`);
}
