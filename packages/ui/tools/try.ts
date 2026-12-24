import type { BrowserContextOptions, Page } from 'playwright';

export interface Check {
  name: string;
  /** `/sheet/ask` or `/screen/tree` */
  at: string;
  on: BrowserContextOptions;
  /** Throws if something is wrong. May return a measurement to print. */
  run: (page: Page) => Promise<string | void>;
  /** Runs by itself, so nothing else slows it down. */
  alone?: true;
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

/** Puts a finger down, moves it, waits, and lifts it. */
export async function touch(page: Page, x: number, y: number, { hold = 60, dx = 0, dy = 0, first = 0 } = {}) {
  const client = await page.context().newCDPSession(page);
  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  await page.waitForTimeout(first);
  for (let i = 1; i <= 10 && (dx !== 0 || dy !== 0); i++) {
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: x + (dx * i) / 10, y: y + (dy * i) / 10 }] });
    await page.waitForTimeout(16);
  }
  await page.waitForTimeout(hold);
  await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}

export async function boxOf(page: Page, selector: string) {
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
