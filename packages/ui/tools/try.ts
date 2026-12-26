import type { BrowserContextOptions, Page } from 'playwright';
import type { Site } from './site.ts';

export interface Check {
  name: string;
  /** `/sheet/ask` or `/screen/tree` */
  at: string;
  on: BrowserContextOptions;
  /** Throws if something is wrong. May return a measurement to print. */
  run: (page: Page) => Promise<string | void>;
  /** Runs by itself, so nothing else slows it down. */
  alone?: true;
  /** What the browser is expected to complain about. Anything else is wrong. */
  breaks?: RegExp;
}

export function must(ok: boolean, why: string): asserts ok {
  if (!ok) throw new Error(why);
}
export const same = <T>(got: T, want: T, what: string) =>
  must(JSON.stringify(got) === JSON.stringify(want), `${what}: got ${JSON.stringify(got)}, wanted ${JSON.stringify(want)}`);

/** One component in one state. */
export const part = (page: Page, name: string) => page.locator(`[data-specimen="${name}"]`);

/** Every entry of the open menu. Closes it again. */
export async function menu(page: Page): Promise<string[]> {
  await page.locator('[role=menu]').waitFor();
  const all = await page.locator('[role=menu] [role^=menuitem]').allInnerTexts();
  await page.keyboard.press('Escape');
  await page.locator('[role=menu]').waitFor({ state: 'detached' });
  return all.map((one) => one.split('\n')[0] ?? '');
}

/** Puts a finger down, moves it, and lifts it, all in one go: on a busy machine
 * a tap that takes its time would count as a hold. `first` waits before it
 * moves, and `hold` before it is lifted. */
export async function touch(page: Page, x: number, y: number, { hold = 0, dx = 0, dy = 0, first = 0 } = {}) {
  const client = await page.context().newCDPSession(page);
  const send = (type: 'touchStart' | 'touchMove' | 'touchEnd', at?: { x: number; y: number }) => client.send('Input.dispatchTouchEvent', { type, touchPoints: at ? [at] : [] });
  const sent: Promise<unknown>[] = [send('touchStart', { x, y })];
  const wait = async (ms: number) => {
    if (ms === 0) return;
    await Promise.all(sent);
    await page.waitForTimeout(ms);
  };
  await wait(first);
  for (let i = 1; i <= 10 && (dx !== 0 || dy !== 0); i++) sent.push(send('touchMove', { x: x + (dx * i) / 10, y: y + (dy * i) / 10 }));
  await wait(hold);
  sent.push(send('touchEnd'));
  await Promise.all(sent);
}

/** Once nothing is on its way any more. Playwright waits for that before a click, and
 * whoever moves the mouse to a place by hand has to do it too. */
export const rest = (page: Page) => page.evaluate(async () => {
  for (;;) {
    const all = document.getAnimations().filter((one) => one.playState === 'running' && one.effect?.getTiming().iterations === 1);
    if (all.length === 0) return;
    await Promise.allSettled(all.map((one) => one.finished));
  }
});

export async function boxOf(page: Page, selector: string) {
  await page.locator(selector).first().waitFor();
  await rest(page);
  const box = await page.locator(selector).first().boundingBox();
  must(box !== null, `there is no ${selector}`);
  return box;
}

/** Wheels through a page and measures the time between frames. */
export async function scrollFrames(page: Page, seconds = 3) {
  await page.evaluate(() => {
    const times: number[] = [];
    let last = performance.now();
    const tick = (now: number) => {
      times.push(now - last);
      last = now;
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    Object.assign(window, { times });
  });
  const end = Date.now() + seconds * 1000;
  while (Date.now() < end) await page.mouse.wheel(0, 900);
  const times = await page.evaluate(() => (window as unknown as { times: number[] }).times.slice(2));
  const sorted = times.toSorted((a, b) => a - b);
  const at = (share: number) => Math.round((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0) * 10) / 10;
  return { typical: at(0.5), slow: at(0.99), frames: times.length };
}

/** How it begins and how it ends: Playwright tells what it waited for first, and what was
 * in the way last. */
function short(message: string): string {
  const lines = message.split('\n').filter((one) => one.trim() !== '');
  return (lines.length > 16 ? [...lines.slice(0, 6), '…', ...lines.slice(-9)] : lines).join('\n     ');
}

/** Runs checks a few at a time, and the ones that measure something alone.
 * Words on the command line pick the ones that have them in their name. */
export async function runChecks(all: readonly Check[], site: Site): Promise<void> {
  const only = process.argv.slice(2).filter((one) => one !== '--');
  const checks = all.filter((one) => only.length === 0 || only.some((word) => one.name.includes(word)));
  let failed = 0;
  let left = 0;
  const run = async (check: Check) => {
    const wrong: string[] = [];
    let said: string | void = undefined;
    let page: Page | undefined;
    try {
      page = await site.open(check.at, check.on, wrong);
      // Our builder does many jobs at once, and slow is not broken there.
      page.setDefaultTimeout(process.env['CI'] ? 30_000 : 6000);
      // `SLOW=8` before a check in Chromium makes a fast computer as slow as a busy one.
      const slow = Number(process.env['SLOW'] ?? 1);
      if (slow > 1) await (await page.context().newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: slow });
      said = await check.run(page);
      await page.context().close();
      page = undefined;
      const { breaks } = check;
      if (breaks) wrong.splice(0, wrong.length, ...wrong.filter((one) => !breaks.test(one)));
    } catch (e) {
      // Only Chromium can be told where a finger is, and to give away the clipboard.
      if (['CDP session is only available in Chromium', 'Unknown permission'].some((one) => String(e).includes(one))) {
        console.log(`  -  ${check.name} (needs something that only Chromium has here)`);
        left += 1;
        return;
      }
      wrong.push(e instanceof Error ? short(e.message) : String(e));
    } finally {
      // One that failed would go on drawing, and slow down all that come after it.
      await page?.context().close().catch(() => undefined);
    }
    if (wrong.length > 0) failed += 1;
    console.log(`${wrong.length > 0 ? 'FAIL' : ' ok '} ${check.name}${said ? ` (${said})` : ''}${wrong.map((one) => `\n     ${one}`).join('')}`);
  };
  const queue = checks.filter((one) => !one.alone);
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let check = queue.shift(); check; check = queue.shift()) await run(check);
  }));
  for (const check of checks.filter((one) => one.alone)) await run(check);
  await site.close();
  console.log(`${checks.length - failed - left} of ${checks.length - left} work${left > 0 ? `, ${left} left out` : ''}`);
  if (failed > 0) process.exitCode = 1;
}
